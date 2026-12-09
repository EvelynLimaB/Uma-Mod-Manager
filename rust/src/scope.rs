//! Which installation, at which game version.
//!
//! A `DeploymentScope` is the pair `(target_id, metadata_fingerprint)`. It can
//! only be obtained by reading a real installation, so "stale" and "wrong
//! installation" stop being checks someone can forget: a baseline captured
//! under one scope cannot be restored under another without a distinct,
//! named error.

use crate::baseline::Sha256Hex;
use crate::safety::sha256_file;
use crate::target::TargetId;
use std::fmt;
use std::io;
use std::path::Path;

#[derive(Debug)]
pub enum ScopeError {
    Io(io::Error),
    /// A digest produced by this crate was rejected by this crate. Unreachable
    /// unless there is a bug here; it is an error rather than a panic because a
    /// panicking library is a worse neighbour.
    Invariant(String),
}

impl fmt::Display for ScopeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Invariant(message) => write!(formatter, "internal invariant violated: {message}"),
        }
    }
}

impl std::error::Error for ScopeError {}

impl From<io::Error> for ScopeError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Target installation plus the version of the game's metadata database.
#[derive(Clone, PartialEq, Eq)]
pub struct DeploymentScope {
    target: TargetId,
    metadata: Sha256Hex,
}

impl DeploymentScope {
    /// The only constructor. It reads both facts from disk, so a scope cannot be
    /// fabricated for a version of the game that is not installed.
    pub fn current(dat: &Path, metadata: &Path) -> Result<Self, ScopeError> {
        let target = TargetId::of_path(dat)?;
        let digest = sha256_file(metadata)?;
        let metadata =
            Sha256Hex::parse(&digest).map_err(|error| ScopeError::Invariant(error.to_string()))?;
        Ok(Self { target, metadata })
    }

    pub fn target(&self) -> &TargetId {
        &self.target
    }

    pub fn metadata(&self) -> &Sha256Hex {
        &self.metadata
    }

    /// Rebuild a scope recorded in a stored document.
    ///
    /// Crate-private on purpose: external callers can only obtain a scope by
    /// reading the installation, so they cannot fabricate a "live" scope that
    /// matches a stale baseline.
    pub(crate) fn from_stored(target: TargetId, metadata: Sha256Hex) -> Self {
        Self { target, metadata }
    }
}

impl fmt::Debug for DeploymentScope {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "DeploymentScope({}, {})",
            self.target, self.metadata
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    struct Layout {
        root: PathBuf,
        dat: PathBuf,
        meta: PathBuf,
    }

    impl Layout {
        fn new(name: &str, metadata: &[u8]) -> Self {
            let root =
                std::env::temp_dir().join(format!("umml-scope-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let dat = root.join("game").join("Persistent").join("dat");
            let meta = root.join("meta");
            fs::create_dir_all(&dat).expect("dat");
            fs::write(&meta, metadata).expect("meta");
            Self { root, dat, meta }
        }
    }

    impl Drop for Layout {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn reads_both_facts_from_the_installation() {
        let layout = Layout::new("current", b"meta-v1");
        let scope = DeploymentScope::current(&layout.dat, &layout.meta).expect("scope");
        assert_eq!(scope.target().as_str().len(), 20);
        assert_eq!(
            scope.metadata().as_str(),
            sha256_file(&layout.meta).expect("hash")
        );
    }

    #[test]
    fn equal_inputs_produce_equal_scopes() {
        let layout = Layout::new("equal", b"meta-v1");
        let first = DeploymentScope::current(&layout.dat, &layout.meta).expect("scope");
        let second = DeploymentScope::current(&layout.dat, &layout.meta).expect("scope");
        assert_eq!(first, second);
    }

    #[test]
    fn a_game_update_changes_the_scope() {
        let layout = Layout::new("update", b"meta-v1");
        let before = DeploymentScope::current(&layout.dat, &layout.meta).expect("scope");
        fs::write(&layout.meta, b"meta-v2-after-patch").expect("patch the metadata");
        let after = DeploymentScope::current(&layout.dat, &layout.meta).expect("scope");
        assert_ne!(before, after);
        assert_eq!(before.target(), after.target());
        assert_ne!(before.metadata(), after.metadata());
    }

    #[test]
    fn refuses_to_build_a_scope_without_metadata() {
        let layout = Layout::new("missing", b"meta-v1");
        fs::remove_file(&layout.meta).expect("remove metadata");
        assert!(DeploymentScope::current(&layout.dat, &layout.meta).is_err());
    }
}
