//! The empty-profile application path: recover, claim the target, commit a
//! transaction that installs nothing.
//!
//! This exists because the first behaviour fixture asserts exactly this: a
//! crashed transaction is rolled back, and the apply that follows still writes a
//! journal, commits the active state and cleans up. Installing assets comes next;
//! the protocol around it is the part that destroys data when it is wrong.

use crate::journal::{Journal, JournalPhase, SnapshotEntry, JOURNAL_VERSION};
use crate::recovery::{recover_incomplete_transactions, RecoveryError};
use crate::safety::atomic_write;
use crate::target::{canonical_dat_path, TargetId};
use serde_json::json;
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const ACTIVE_VERSION: u32 = 2;
pub const BASELINE_VERSION: u32 = 1;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ApplyReport {
    pub installed: usize,
    pub restored: usize,
    pub unchanged: usize,
    pub recovered_transactions: usize,
    pub imported_baselines: usize,
}

#[derive(Debug)]
pub enum ApplyError {
    Io(io::Error),
    Recovery(RecoveryError),
    /// The vanilla baseline belongs to another installation, or cannot be read.
    Baseline(String),
}

impl fmt::Display for ApplyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Recovery(error) => write!(formatter, "{error}"),
            Self::Baseline(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for ApplyError {}

impl From<io::Error> for ApplyError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<RecoveryError> for ApplyError {
    fn from(error: RecoveryError) -> Self {
        Self::Recovery(error)
    }
}

impl From<serde_json::Error> for ApplyError {
    fn from(error: serde_json::Error) -> Self {
        Self::Io(io::Error::new(io::ErrorKind::InvalidData, error))
    }
}

/// Apply a profile that contains no mods.
pub fn apply_empty(manager: &Path, dat: &Path) -> Result<ApplyReport, ApplyError> {
    let transactions = manager.join("transactions");
    let state = manager.join("active.json");
    let baseline = manager.join("baseline");

    let target = TargetId::of_path(dat)?;
    let recovery = recover_incomplete_transactions(&transactions, &state, dat, &target)?;
    ensure_baseline_scope(&baseline, dat, &target)?;
    apply_transaction(&transactions, &state, &target, dat)?;

    Ok(ApplyReport {
        recovered_transactions: recovery.recovered,
        ..ApplyReport::default()
    })
}

fn apply_transaction(
    transactions: &Path,
    state: &Path,
    target: &TargetId,
    dat: &Path,
) -> Result<(), ApplyError> {
    fs::create_dir_all(transactions)?;
    let transaction = unique_transaction(transactions, target)?;
    let transaction_id = transaction
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    fs::create_dir_all(transaction.join("snapshots"))?;

    let journal_path = transaction.join("journal.json");
    let manifest: BTreeMap<String, SnapshotEntry> = BTreeMap::new();

    write_journal(&journal_path, &transaction_id, target, dat, JournalPhase::Snapshotting, &manifest)?;
    write_journal(&journal_path, &transaction_id, target, dat, JournalPhase::Applying, &manifest)?;

    let active = json!({
        "version": ACTIVE_VERSION,
        "updated_at": stamp(),
        "target_id": target.as_str(),
        "dat_path": canonical_dat_path(dat)?,
        "transaction_id": transaction_id,
        "files": {},
    });
    atomic_write(state, &serde_json::to_vec_pretty(&active)?)?;

    write_journal(&journal_path, &transaction_id, target, dat, JournalPhase::Committed, &manifest)?;
    fs::remove_dir_all(&transaction)?;
    Ok(())
}

fn write_journal(
    path: &Path,
    transaction_id: &str,
    target: &TargetId,
    dat: &Path,
    phase: JournalPhase,
    manifest: &BTreeMap<String, SnapshotEntry>,
) -> Result<(), ApplyError> {
    let journal = Journal {
        version: JOURNAL_VERSION,
        transaction_id: transaction_id.to_string(),
        target_id: target.clone(),
        dat_path: canonical_dat_path(dat)?,
        phase,
        manifest: manifest.clone(),
        updated_at: stamp(),
    };
    atomic_write(path, &serde_json::to_vec_pretty(&journal)?)?;
    Ok(())
}

/// Refuse to share a vanilla baseline with another installation.
fn ensure_baseline_scope(
    baseline: &Path,
    dat: &Path,
    target: &TargetId,
) -> Result<(), ApplyError> {
    fs::create_dir_all(baseline)?;
    let marker = baseline.join(".umml-target.json");

    if marker.is_file() {
        let text = fs::read_to_string(&marker)?;
        let document: serde_json::Value = serde_json::from_str(&text).map_err(|error| {
            ApplyError::Baseline(format!("baseline target manifest is unreadable: {error}"))
        })?;
        let recorded = document
            .get("target_id")
            .and_then(|value| value.as_str())
            .unwrap_or_default();
        if recorded != target.as_str() {
            return Err(ApplyError::Baseline(
                "the vanilla baseline belongs to another game installation".to_string(),
            ));
        }
        return Ok(());
    }

    let has_baseline = fs::read_dir(baseline)?.filter_map(|entry| entry.ok()).any(|entry| {
        entry.file_name() != std::ffi::OsStr::new(".umml-target.json")
    });
    if has_baseline {
        return Err(ApplyError::Baseline(
            "legacy vanilla baseline has no installation identity".to_string(),
        ));
    }

    let document = json!({
        "version": BASELINE_VERSION,
        "target_id": target.as_str(),
        "dat_path": canonical_dat_path(dat)?,
        "created_at": stamp(),
    });
    atomic_write(&marker, &serde_json::to_vec_pretty(&document)?)?;
    Ok(())
}

fn unique_transaction(transactions: &Path, target: &TargetId) -> Result<PathBuf, ApplyError> {
    for attempt in 0..64u32 {
        let suffix = format!("{}-{}", stamp(), attempt);
        let candidate = transactions.join(format!("apply-{}-{suffix}", target.as_str()));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(ApplyError::Io(error)),
        }
    }
    Err(ApplyError::Io(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate a transaction directory",
    )))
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

    struct Layout {
        root: PathBuf,
        manager: PathBuf,
        dat: PathBuf,
    }

    impl Layout {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("umml-apply-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let manager = root.join("manager");
            let dat = root.join("game").join("Persistent").join("dat");
            fs::create_dir_all(&manager).expect("manager");
            fs::create_dir_all(&dat).expect("dat");
            Self { root, manager, dat }
        }
    }

    impl Drop for Layout {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn an_empty_apply_commits_and_cleans_up() {
        let layout = Layout::new("empty");
        let report = apply_empty(&layout.manager, &layout.dat).expect("apply");
        assert_eq!(report.installed, 0);
        assert_eq!(report.recovered_transactions, 0);

        let active: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(layout.manager.join("active.json")).expect("state"))
                .expect("json");
        assert_eq!(active["version"], serde_json::json!(ACTIVE_VERSION));
        assert_eq!(active["files"], serde_json::json!({}));

        let leftovers = fs::read_dir(layout.manager.join("transactions"))
            .expect("transactions")
            .filter_map(|entry| entry.ok())
            .count();
        assert_eq!(leftovers, 0, "transaction was not cleaned up");
    }

    #[test]
    fn the_baseline_is_bound_to_one_target() {
        let layout = Layout::new("baseline");
        apply_empty(&layout.manager, &layout.dat).expect("first apply");
        // Same target: fine.
        apply_empty(&layout.manager, &layout.dat).expect("second apply");

        // A different data directory must be refused.
        let other = layout.root.join("other").join("dat");
        fs::create_dir_all(&other).expect("other dat");
        let result = apply_empty(&layout.manager, &other);
        assert!(matches!(result, Err(ApplyError::Baseline(_))));
    }

    #[test]
    fn an_interrupted_transaction_is_reported_and_recovered() {
        let layout = Layout::new("interrupted");
        let target = TargetId::of_path(&layout.dat).expect("target");
        let transaction = layout
            .manager
            .join("transactions")
            .join(format!("apply-{}-crashed", target.as_str()));
        fs::create_dir_all(transaction.join("snapshots")).expect("transaction");
        let journal = Journal {
            version: JOURNAL_VERSION,
            transaction_id: transaction.file_name().unwrap().to_string_lossy().into_owned(),
            target_id: target,
            dat_path: canonical_dat_path(&layout.dat).expect("canonical"),
            phase: JournalPhase::Snapshotting,
            manifest: BTreeMap::new(),
            updated_at: stamp(),
        };
        fs::write(
            transaction.join("journal.json"),
            serde_json::to_vec_pretty(&journal).expect("journal"),
        )
        .expect("write journal");

        let report = apply_empty(&layout.manager, &layout.dat).expect("apply");
        assert_eq!(report.recovered_transactions, 1);
        assert!(!transaction.exists());
    }
}
