//! Recovery of an interrupted deployment.
//!
//! This is the behaviour the `interrupted-recovery` fixture freezes: a journal
//! left in `applying` must be rolled back from its snapshots before anything
//! else happens, and the transaction directory must be gone afterwards.

use crate::journal::{Journal, JournalPhase};
use crate::safety::{atomic_copy_file, path_under, sha256_file, target_path};
use crate::target::TargetId;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum RecoveryError {
    Io(io::Error),
    /// The journal is missing, unreadable, invalid, or belongs to another target.
    Journal {
        path: PathBuf,
        message: String,
    },
    /// A snapshot no longer matches the digest the journal recorded.
    SnapshotMismatch {
        relative: String,
        expected: String,
        found: String,
    },
    /// The restored bytes do not match the digest the journal recorded.
    TargetMismatch {
        relative: String,
        expected: String,
    },
    /// The active state exists but cannot be read, so recovery is unsafe.
    StateUnreadable {
        path: PathBuf,
        message: String,
    },
}

impl fmt::Display for RecoveryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Journal { path, message } => {
                write!(
                    formatter,
                    "unreadable journal {}: {message}",
                    path.display()
                )
            }
            Self::SnapshotMismatch {
                relative,
                expected,
                found,
            } => write!(
                formatter,
                "recovery snapshot hash mismatch for {relative}: expected {expected}, found {found}"
            ),
            Self::TargetMismatch { relative, expected } => write!(
                formatter,
                "recovery target verification failed for {relative}: expected {expected}"
            ),
            Self::StateUnreadable { path, message } => {
                write!(
                    formatter,
                    "unreadable active state {}: {message}",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for RecoveryError {}

impl From<io::Error> for RecoveryError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<crate::safety::SafetyError> for RecoveryError {
    fn from(error: crate::safety::SafetyError) -> Self {
        Self::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            error.to_string(),
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoveryReport {
    pub recovered: usize,
}

/// Roll back every interrupted transaction that belongs to `target`.
///
/// Order of operations, mirroring the reference implementation:
/// 1. A transaction in `snapshotting` cannot have touched the game; delete it.
/// 2. A transaction already recorded in the active state was committed; delete
///    it without touching files.
/// 3. Anything else is rolled back from its snapshots, then deleted.
pub fn recover_incomplete_transactions(
    transactions: &Path,
    state: &Path,
    dat: &Path,
    target: &TargetId,
) -> Result<RecoveryReport, RecoveryError> {
    if !transactions.is_dir() {
        return Ok(RecoveryReport { recovered: 0 });
    }

    let prefix = format!("apply-{}-", target.as_str());
    let mut pending: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(transactions)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(&prefix) {
            pending.push(path);
        }
    }
    pending.sort();

    let mut recovered = 0usize;
    for transaction in pending {
        let journal_path = transaction.join("journal.json");
        let text = fs::read_to_string(&journal_path).map_err(|error| RecoveryError::Journal {
            path: journal_path.clone(),
            message: error.to_string(),
        })?;
        let journal: Journal =
            serde_json::from_str(&text).map_err(|error| RecoveryError::Journal {
                path: journal_path.clone(),
                message: error.to_string(),
            })?;

        if !journal.belongs_to(target) {
            return Err(RecoveryError::Journal {
                path: journal_path,
                message: format!("records target {}, not {}", journal.target_id, target),
            });
        }
        if !journal.supports_this_build() {
            return Err(RecoveryError::Journal {
                path: journal_path,
                message: format!("unsupported schema version {}", journal.version),
            });
        }

        if journal.phase == JournalPhase::Snapshotting {
            fs::remove_dir_all(&transaction)?;
            recovered += 1;
            continue;
        }

        if active_state_records(state, &transaction)? {
            fs::remove_dir_all(&transaction)?;
            recovered += 1;
            continue;
        }

        if journal.phase.may_have_mutated() {
            rollback(&transaction.join("snapshots"), dat, &journal)?;
        }
        fs::remove_dir_all(&transaction)?;
        recovered += 1;
    }

    Ok(RecoveryReport { recovered })
}

/// Whether the active state already names this transaction as committed.
fn active_state_records(state: &Path, transaction: &Path) -> Result<bool, RecoveryError> {
    if !state.is_file() {
        return Ok(false);
    }
    let text = fs::read_to_string(state).map_err(|error| RecoveryError::StateUnreadable {
        path: state.to_path_buf(),
        message: error.to_string(),
    })?;
    let document: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| RecoveryError::StateUnreadable {
            path: state.to_path_buf(),
            message: error.to_string(),
        })?;
    let name = transaction
        .file_name()
        .map(|value| value.to_string_lossy().into_owned());
    let recorded = document
        .get("transaction_id")
        .and_then(|value| value.as_str())
        .map(|value| value.to_string());
    Ok(name.is_some() && name == recorded)
}

/// Restore every entry the journal recorded, verifying both the snapshot and
/// the restored file.
fn rollback(snapshots: &Path, dat: &Path, journal: &Journal) -> Result<(), RecoveryError> {
    for (relative, entry) in &journal.manifest {
        let target = target_path(dat, relative)?;
        let Some(expected) = entry
            .sha256
            .as_ref()
            .map(|digest| digest.as_str().to_string())
        else {
            return Err(RecoveryError::Journal {
                path: snapshots.to_path_buf(),
                message: format!("snapshot entry for {relative} records no digest"),
            });
        };

        if !entry.existed {
            if target.exists() {
                fs::remove_file(&target)?;
            }
            continue;
        }

        let snapshot = path_under(snapshots, relative)?;
        let found = sha256_file(&snapshot)?;
        if found != expected {
            return Err(RecoveryError::SnapshotMismatch {
                relative: relative.clone(),
                expected,
                found,
            });
        }

        atomic_copy_file(&snapshot, &target)?;

        let restored = sha256_file(&target)?;
        if restored != expected {
            return Err(RecoveryError::TargetMismatch {
                relative: relative.clone(),
                expected,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::baseline::Sha256Hex;
    use crate::journal::{SnapshotEntry, JOURNAL_VERSION};
    use std::collections::BTreeMap;

    struct Layout {
        root: PathBuf,
        dat: PathBuf,
        transactions: PathBuf,
        state: PathBuf,
        target: TargetId,
    }

    impl Layout {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("umml-recovery-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let dat = root.join("game").join("Persistent").join("dat");
            let transactions = root.join("manager").join("transactions");
            let state = root.join("manager").join("active.json");
            fs::create_dir_all(&dat).expect("dat");
            fs::create_dir_all(&transactions).expect("transactions");
            let target = TargetId::from_canonical(&dat.to_string_lossy());
            Self {
                root,
                dat,
                transactions,
                state,
                target,
            }
        }

        fn transaction(
            &self,
            phase: JournalPhase,
            entries: BTreeMap<String, SnapshotEntry>,
            snapshots: &[(&str, &[u8])],
        ) -> PathBuf {
            let name = format!("apply-{}-interrupted", self.target.as_str());
            let directory = self.transactions.join(&name);
            fs::create_dir_all(&directory).expect("transaction");
            for (relative, payload) in snapshots {
                let path = directory
                    .join("snapshots")
                    .join(relative.replace('/', std::path::MAIN_SEPARATOR_STR));
                fs::create_dir_all(path.parent().expect("parent")).expect("snapshot dir");
                fs::write(&path, payload).expect("snapshot");
            }
            let journal = Journal {
                version: JOURNAL_VERSION,
                transaction_id: name,
                target_id: self.target.clone(),
                dat_path: self.dat.to_string_lossy().into_owned(),
                phase,
                manifest: entries,
                updated_at: String::new(),
            };
            fs::write(
                directory.join("journal.json"),
                serde_json::to_vec_pretty(&journal).expect("serialise"),
            )
            .expect("journal");
            directory
        }
    }

    impl Drop for Layout {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn entry(existed: bool, digest: &str) -> SnapshotEntry {
        SnapshotEntry {
            existed,
            sha256: Some(Sha256Hex::parse(digest).expect("digest")),
        }
    }

    const BEFORE: &str = "before-apply";
    const BEFORE_SHA: &str = "79d9cd726d03ccab8bbcf7ad591f69fcf99c8895e834a82d1153615e950d0511";

    #[test]
    fn rolls_back_an_applying_transaction() {
        let layout = Layout::new("applying");
        let target_file = layout.dat.join("dd").join("recover");
        fs::create_dir_all(target_file.parent().expect("parent")).expect("dir");
        fs::write(&target_file, b"partially-applied").expect("target");

        let mut manifest = BTreeMap::new();
        manifest.insert("dd/recover".to_string(), entry(true, BEFORE_SHA));
        let directory = layout.transaction(
            JournalPhase::Applying,
            manifest,
            &[("dd/recover", BEFORE.as_bytes())],
        );

        let report = recover_incomplete_transactions(
            &layout.transactions,
            &layout.state,
            &layout.dat,
            &layout.target,
        )
        .expect("recovery");

        assert_eq!(report.recovered, 1);
        assert_eq!(fs::read(&target_file).expect("read"), BEFORE.as_bytes());
        assert!(!directory.exists(), "transaction was not cleaned up");
    }

    #[test]
    fn deletes_a_snapshotting_transaction_without_touching_files() {
        let layout = Layout::new("snapshotting");
        let target_file = layout.dat.join("dd").join("recover");
        fs::create_dir_all(target_file.parent().expect("parent")).expect("dir");
        fs::write(&target_file, b"untouched").expect("target");

        let directory = layout.transaction(JournalPhase::Snapshotting, BTreeMap::new(), &[]);

        let report = recover_incomplete_transactions(
            &layout.transactions,
            &layout.state,
            &layout.dat,
            &layout.target,
        )
        .expect("recovery");

        assert_eq!(report.recovered, 1);
        assert_eq!(fs::read(&target_file).expect("read"), b"untouched");
        assert!(!directory.exists());
    }

    #[test]
    fn refuses_a_journal_that_claims_another_target() {
        let layout = Layout::new("foreign");
        let foreign = TargetId::from_canonical("/somewhere/else");
        let name = format!("apply-{}-interrupted", layout.target.as_str());
        let directory = layout.transactions.join(&name);
        fs::create_dir_all(directory.join("snapshots")).expect("dir");

        let mut manifest = BTreeMap::new();
        manifest.insert("dd/recover".to_string(), entry(true, BEFORE_SHA));
        let journal = Journal {
            version: JOURNAL_VERSION,
            transaction_id: name,
            target_id: foreign,
            dat_path: "/somewhere/else".to_string(),
            phase: JournalPhase::Applying,
            manifest,
            updated_at: String::new(),
        };
        fs::write(
            directory.join("journal.json"),
            serde_json::to_vec_pretty(&journal).expect("serialise"),
        )
        .expect("journal");

        let result = recover_incomplete_transactions(
            &layout.transactions,
            &layout.state,
            &layout.dat,
            &layout.target,
        );

        assert!(matches!(result, Err(RecoveryError::Journal { .. })));
    }

    #[test]
    fn leaves_a_transaction_belonging_to_another_target_alone() {
        let layout = Layout::new("other-prefix");
        let foreign = TargetId::from_canonical("/somewhere/else");
        let directory = layout
            .transactions
            .join(format!("apply-{}-interrupted", foreign.as_str()));
        fs::create_dir_all(&directory).expect("dir");

        let report = recover_incomplete_transactions(
            &layout.transactions,
            &layout.state,
            &layout.dat,
            &layout.target,
        )
        .expect("recovery");

        assert_eq!(report.recovered, 0);
        assert!(
            directory.exists(),
            "another target's transaction was removed"
        );
    }

    #[test]
    fn refuses_a_tampered_snapshot() {
        let layout = Layout::new("tampered");
        let mut manifest = BTreeMap::new();
        manifest.insert("dd/recover".to_string(), entry(true, BEFORE_SHA));
        layout.transaction(
            JournalPhase::Applying,
            manifest,
            &[("dd/recover", b"tampered")],
        );

        let result = recover_incomplete_transactions(
            &layout.transactions,
            &layout.state,
            &layout.dat,
            &layout.target,
        );

        assert!(matches!(
            result,
            Err(RecoveryError::SnapshotMismatch { .. })
        ));
    }

    #[test]
    fn refuses_an_unreadable_journal() {
        let layout = Layout::new("unreadable");
        let directory = layout
            .transactions
            .join(format!("apply-{}-broken", layout.target.as_str()));
        fs::create_dir_all(&directory).expect("dir");
        fs::write(directory.join("journal.json"), b"not json").expect("journal");

        let result = recover_incomplete_transactions(
            &layout.transactions,
            &layout.state,
            &layout.dat,
            &layout.target,
        );

        assert!(matches!(result, Err(RecoveryError::Journal { .. })));
    }

    #[test]
    fn removes_a_file_that_did_not_exist_before_the_transaction() {
        let layout = Layout::new("absent");
        let target_file = layout.dat.join("dd").join("recover");
        fs::create_dir_all(target_file.parent().expect("parent")).expect("dir");
        fs::write(&target_file, b"created-by-mod").expect("target");

        let mut manifest = BTreeMap::new();
        manifest.insert(
            "dd/recover".to_string(),
            entry(
                false,
                "79d9cd726d03ccab8bbcf7ad591f69fcf99c8895e834a82d1153615e950d0511",
            ),
        );
        layout.transaction(JournalPhase::Applying, manifest, &[]);

        let report = recover_incomplete_transactions(
            &layout.transactions,
            &layout.state,
            &layout.dat,
            &layout.target,
        )
        .expect("recovery");

        assert_eq!(report.recovered, 1);
        assert!(
            !target_file.exists(),
            "file created by the mod was not removed"
        );
    }
}
