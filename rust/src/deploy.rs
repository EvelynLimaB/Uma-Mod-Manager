//! Capturing and restoring vanilla baselines on disk.
//!
//! Layout matches the reference implementation, plus the game version:
//!
//! ```text
//! <manager>/baseline/<relative>                  vanilla bytes
//! <manager>/baseline/<relative>.umml-sha256      document: digest + scope
//! <manager>/baseline/<relative>.umml-missing     document: "absent in vanilla"
//! ```
//!
//! The document records `target_id` and `metadata_fingerprint`. The reference
//! implementation ignores unknown keys, so this stays readable there; a baseline
//! written by the old build has no fingerprint and is refused (fail closed)
//! until it is refreshed explicitly.

use crate::baseline::{restore as restore_verified, Baseline, Sha256Hex, StaleBaseline};
use crate::safety::{atomic_copy_file, atomic_write, path_under, sha256_file, SafetyError};
use crate::scope::DeploymentScope;
use crate::target::TargetId;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const BASELINE_DOCUMENT_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
pub struct BaselineDocument {
    pub version: u32,
    pub sha256: Sha256Hex,
    pub captured_at: String,
    pub target_id: TargetId,
    pub metadata_fingerprint: Sha256Hex,
}

#[derive(Debug)]
pub enum DeployError {
    Io(io::Error),
    Safety(SafetyError),
    /// The stored baseline was captured for another installation or game version.
    Stale(StaleBaseline),
    /// The digest document exists but is not a valid baseline document.
    InvalidDocument(String),
    /// No payload and no missing-marker for this path.
    MissingBaseline(String),
    /// The file on disk is not what the manager installed, so undoing would
    /// overwrite something else.
    ChangedOutside {
        relative: String,
        expected: String,
        found: String,
    },
}

impl fmt::Display for DeployError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Safety(error) => write!(formatter, "{error}"),
            Self::Stale(error) => write!(formatter, "{error}"),
            Self::InvalidDocument(message) => {
                write!(formatter, "invalid baseline document: {message}")
            }
            Self::MissingBaseline(relative) => {
                write!(formatter, "no vanilla baseline exists for {relative}")
            }
            Self::ChangedOutside { relative, expected, found } => write!(
                formatter,
                "{relative} changed outside the manager: expected the installed {expected}, found {found}"
            ),
        }
    }
}

impl std::error::Error for DeployError {}

impl From<io::Error> for DeployError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<SafetyError> for DeployError {
    fn from(error: SafetyError) -> Self {
        Self::Safety(error)
    }
}

impl From<StaleBaseline> for DeployError {
    fn from(error: StaleBaseline) -> Self {
        Self::Stale(error)
    }
}

impl From<serde_json::Error> for DeployError {
    fn from(error: serde_json::Error) -> Self {
        Self::InvalidDocument(error.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaselineOutcome {
    Captured,
    AlreadyPresent,
    Restored,
    Removed,
}

pub struct BaselinePaths {
    pub payload: PathBuf,
    pub digest: PathBuf,
    pub marker: PathBuf,
}

pub fn paths(manager: &Path, relative: &str) -> Result<BaselinePaths, DeployError> {
    let payload = path_under(&manager.join("baseline"), relative)?;
    let name = payload
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "baseline".to_string());
    let digest = payload.with_file_name(format!("{name}.umml-sha256"));
    let marker = payload.with_file_name(format!("{name}.umml-missing"));
    Ok(BaselinePaths {
        payload,
        digest,
        marker,
    })
}

/// Capture the vanilla bytes of `relative` once. Never overwrites an existing
/// baseline: refreshing is an explicit operation, not a side effect of applying.
pub fn capture(
    manager: &Path,
    scope: &DeploymentScope,
    relative: &str,
    target: &Path,
) -> Result<BaselineOutcome, DeployError> {
    let baseline = paths(manager, relative)?;
    if baseline.payload.is_file() || baseline.marker.is_file() || baseline.digest.is_file() {
        return Ok(BaselineOutcome::AlreadyPresent);
    }

    if target.is_file() {
        atomic_copy_file(target, &baseline.payload)?;
        let digest = sha256_file(&baseline.payload)?;
        let document = BaselineDocument {
            version: BASELINE_DOCUMENT_VERSION,
            sha256: Sha256Hex::parse(&digest)
                .map_err(|error| DeployError::InvalidDocument(error.to_string()))?,
            captured_at: stamp(),
            target_id: scope.target().clone(),
            metadata_fingerprint: scope.metadata().clone(),
        };
        atomic_write(&baseline.digest, &serde_json::to_vec_pretty(&document)?)?;
        return Ok(BaselineOutcome::Captured);
    }

    if target.exists() {
        return Err(DeployError::InvalidDocument(format!(
            "cannot capture a non-file baseline: {}",
            target.display()
        )));
    }

    let marker = json!({
        "version": BASELINE_DOCUMENT_VERSION,
        "missing": true,
        "captured_at": stamp(),
    });
    atomic_write(&baseline.marker, &serde_json::to_vec_pretty(&marker)?)?;
    Ok(BaselineOutcome::Captured)
}

/// Restore a baseline, refusing one captured for another installation or game
/// version. The scope check happens before any byte is written.
pub fn restore(
    manager: &Path,
    target_scope: &TargetId,
    relative: &str,
    live_file: &Path,
    installed_sha: Option<&str>,
) -> Result<BaselineOutcome, DeployError> {
    let baseline = paths(manager, relative)?;

    if baseline.payload.is_file() {
        let text = fs::read_to_string(&baseline.digest)
            .map_err(|_| DeployError::MissingBaseline(relative.to_string()))?;
        let document: BaselineDocument = serde_json::from_str(&text)?;
        if let Some(expected) = installed_sha {
            let found = if live_file.is_file() {
                Some(sha256_file(live_file)?)
            } else {
                None
            };
            if found.as_deref() != Some(expected) {
                return Err(DeployError::ChangedOutside {
                    relative: relative.to_string(),
                    expected: expected.to_string(),
                    found: found.unwrap_or_else(|| "absent".to_string()),
                });
            }
        }
        let captured =
            DeploymentScope::from_stored(document.target_id, document.metadata_fingerprint);
        let stored = Baseline::capture(captured, document.sha256, baseline.payload);
        let verified = stored.verify_target(target_scope)?;
        restore_verified(verified, live_file)?;
        return Ok(BaselineOutcome::Restored);
    }

    if baseline.marker.is_file() {
        if live_file.exists() {
            if !live_file.is_file() {
                return Err(DeployError::InvalidDocument(format!(
                    "cannot remove a non-file managed target: {}",
                    live_file.display()
                )));
            }
            fs::remove_file(live_file)?;
        }
        return Ok(BaselineOutcome::Removed);
    }

    Err(DeployError::MissingBaseline(relative.to_string()))
}

fn stamp() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos().to_string())
        .unwrap_or_else(|_| "0".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Layout {
        root: PathBuf,
        manager: PathBuf,
        dat: PathBuf,
        meta: PathBuf,
    }

    impl Layout {
        fn new(name: &str, metadata: &[u8]) -> Self {
            let root =
                std::env::temp_dir().join(format!("umml-deploy-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let manager = root.join("manager");
            let dat = root.join("game").join("Persistent").join("dat");
            let meta = root.join("meta");
            fs::create_dir_all(&manager).expect("manager");
            fs::create_dir_all(&dat).expect("dat");
            fs::write(&meta, metadata).expect("meta");
            Self {
                root,
                manager,
                dat,
                meta,
            }
        }

        fn scope(&self) -> DeploymentScope {
            DeploymentScope::current(&self.dat, &self.meta).expect("scope")
        }
    }

    impl Drop for Layout {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn captures_once_and_never_overwrites() {
        let layout = Layout::new("capture", b"meta-v1");
        let scope = layout.scope();
        let target = layout.dat.join("dd").join("recover");
        fs::create_dir_all(target.parent().expect("parent")).expect("dir");
        fs::write(&target, b"vanilla").expect("target");

        assert_eq!(
            capture(&layout.manager, &scope, "dd/recover", &target).expect("capture"),
            BaselineOutcome::Captured
        );
        fs::write(&target, b"modified-by-a-mod").expect("target");
        assert_eq!(
            capture(&layout.manager, &scope, "dd/recover", &target).expect("capture"),
            BaselineOutcome::AlreadyPresent
        );

        let stored = fs::read(layout.manager.join("baseline/dd/recover")).expect("payload");
        assert_eq!(stored, b"vanilla");
    }

    #[test]
    fn restores_within_the_same_scope() {
        let layout = Layout::new("restore", b"meta-v1");
        let scope = layout.scope();
        let target = layout.dat.join("dd").join("recover");
        fs::create_dir_all(target.parent().expect("parent")).expect("dir");
        fs::write(&target, b"vanilla").expect("target");
        capture(&layout.manager, &scope, "dd/recover", &target).expect("capture");

        fs::write(&target, b"modified").expect("mod");
        assert_eq!(
            restore(&layout.manager, scope.target(), "dd/recover", &target, None).expect("restore"),
            BaselineOutcome::Restored
        );
        assert_eq!(fs::read(&target).expect("read"), b"vanilla");
    }

    #[test]
    fn refuses_to_restore_a_file_the_game_changed() {
        let layout = Layout::new("stale", b"meta-v1");
        let captured = layout.scope();
        let target = layout.dat.join("dd").join("recover");
        fs::create_dir_all(target.parent().expect("parent")).expect("dir");
        fs::write(&target, b"vanilla").expect("target");
        capture(&layout.manager, &captured, "dd/recover", &target).expect("capture");

        // We installed these bytes; the game then replaced the file with a new
        // vanilla. Undoing here would overwrite something we do not own.
        fs::write(&target, b"mod-bytes-we-installed").expect("install");
        let installed = sha256_file(&target).expect("hash of what we installed");
        fs::write(&target, b"new-vanilla-after-patch").expect("patch the asset");

        let error = restore(
            &layout.manager,
            captured.target(),
            "dd/recover",
            &target,
            Some(&installed),
        )
        .expect_err("must refuse");
        assert!(
            error.to_string().contains("changed outside the manager"),
            "got {error}"
        );
        assert_eq!(
            fs::read(&target).expect("read"),
            b"new-vanilla-after-patch",
            "a refused restore must not touch the file"
        );
    }

    #[test]
    fn undo_still_works_after_the_metadata_changes() {
        let layout = Layout::new("undo-after-meta", b"meta-v1");
        let captured = layout.scope();
        let target = layout.dat.join("dd").join("recover");
        fs::create_dir_all(target.parent().expect("parent")).expect("dir");
        fs::write(&target, b"vanilla").expect("target");
        capture(&layout.manager, &captured, "dd/recover", &target).expect("capture");

        fs::write(&target, b"mod-bytes").expect("install");
        let installed = sha256_file(&target).expect("hash");

        // The game rewrites `meta` on launch; that must not block an undo.
        fs::write(&layout.meta, b"meta-v2-after-launch").expect("meta drift");

        assert_eq!(
            restore(
                &layout.manager,
                captured.target(),
                "dd/recover",
                &target,
                Some(&installed)
            )
            .expect("undo must not be gated on the metadata fingerprint"),
            BaselineOutcome::Restored
        );
        assert_eq!(fs::read(&target).expect("read"), b"vanilla");
    }

    #[test]
    fn refuses_a_baseline_without_a_fingerprint() {
        let layout = Layout::new("legacy", b"meta-v1");
        let target = layout.dat.join("dd").join("recover");
        fs::create_dir_all(target.parent().expect("parent")).expect("dir");
        fs::write(&target, b"new-vanilla").expect("target");

        let payload = layout.manager.join("baseline/dd/recover");
        fs::create_dir_all(payload.parent().expect("parent")).expect("dir");
        fs::write(&payload, b"old-vanilla").expect("payload");
        let legacy = json!({"version": 1, "sha256": "79d9cd726d03ccab8bbcf7ad591f69fcf99c8895e834a82d1153615e950d0511"});
        fs::write(
            payload.with_file_name("recover.umml-sha256"),
            legacy.to_string(),
        )
        .expect("digest");

        let scope = layout.scope();
        let error = restore(&layout.manager, scope.target(), "dd/recover", &target, None)
            .expect_err("must refuse a legacy baseline");
        assert!(
            matches!(error, DeployError::InvalidDocument(_)),
            "got {error}"
        );
    }

    #[test]
    fn removes_a_file_that_was_absent_in_vanilla() {
        let layout = Layout::new("missing", b"meta-v1");
        let scope = layout.scope();
        let target = layout.dat.join("dd").join("recover");
        fs::create_dir_all(target.parent().expect("parent")).expect("dir");

        capture(&layout.manager, &scope, "dd/recover", &target).expect("capture marker");
        fs::write(&target, b"created-by-mod").expect("mod");

        assert_eq!(
            restore(&layout.manager, scope.target(), "dd/recover", &target, None).expect("restore"),
            BaselineOutcome::Removed
        );
        assert!(!target.exists());
    }
}
