use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// Identifier binding deployment state to one game installation.
///
/// Contract (`docs/PORT_SPEC.md` §4): `hex(sha256(utf8(canonical_path)))[:20]`.
/// It is deliberately opaque: constructing one requires either a canonical path
/// string or a filesystem lookup, never a caller-supplied literal.
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TargetId(String);

impl TargetId {
    /// Hash an already-canonical path string.
    pub fn from_canonical(canonical: &str) -> Self {
        let digest = Sha256::digest(canonical.as_bytes());
        let mut hex = String::with_capacity(64);
        for byte in digest {
            hex.push_str(&format!("{byte:02x}"));
        }
        Self(hex[..20].to_string())
    }

    /// Hash a path on disk, canonicalising it first.
    pub fn of_path(dat: &Path) -> io::Result<Self> {
        Ok(Self::from_canonical(&canonical_dat_path(dat)?))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TargetId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl fmt::Debug for TargetId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "TargetId({})", self.0)
    }
}

/// Canonical path of the game data directory, comparable with Python's
/// `Path.resolve()` on the same machine.
///
/// Windows trap: `std::fs::canonicalize` returns a `\\?\` (verbatim) path, which
/// would change the hash and break compatibility with existing journals and
/// libraries. The prefix is stripped here; verify against the Python build on
/// both platforms before trusting a migrated library.
pub fn canonical_dat_path(dat: &Path) -> io::Result<String> {
    let canonical = std::fs::canonicalize(dat)?;
    Ok(strip_verbatim(&canonical).to_string_lossy().into_owned())
}

fn strip_verbatim(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frozen contract vector: Python's
    /// `hashlib.sha256(b"/fixture/game/Persistent/dat").hexdigest()[:20]`.
    #[test]
    fn matches_the_python_contract_vector() {
        assert_eq!(
            TargetId::from_canonical("/fixture/game/Persistent/dat").as_str(),
            "6372e5015373c3558c7f"
        );
    }

    #[test]
    fn is_stable_across_calls() {
        let first = TargetId::from_canonical("/a/b/c");
        let second = TargetId::from_canonical("/a/b/c");
        assert_eq!(first, second);
        assert_ne!(first, TargetId::from_canonical("/a/b/d"));
    }

    #[test]
    fn canonicalises_a_real_directory_without_verbatim_prefix() {
        let dir = std::env::temp_dir().join(format!("umml-target-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let canonical = canonical_dat_path(&dir).expect("canonicalise");
        assert!(!canonical.starts_with(r"\\?\"), "got {canonical}");
        assert_eq!(
            TargetId::of_path(&dir).expect("target id").as_str(),
            TargetId::from_canonical(&canonical).as_str()
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
