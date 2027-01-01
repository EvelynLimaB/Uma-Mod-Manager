//! The empty-profile application path: recover, claim the target, commit a
//! transaction that installs nothing.
//!
//! This exists because the first behaviour fixture asserts exactly this: a
//! crashed transaction is rolled back, and the apply that follows still writes a
//! journal, commits the active state and cleans up. Installing assets comes next;
//! the protocol around it is the part that destroys data when it is wrong.

use crate::journal::{Journal, JournalPhase, SnapshotEntry, JOURNAL_VERSION};
use crate::recovery::{recover_incomplete_transactions, RecoveryError};
use crate::safety::{atomic_copy_file, atomic_write, path_under, sha256_file, target_path, SafetyError};
use crate::target::{canonical_dat_path, TargetId};
use serde::Serialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const ACTIVE_VERSION: u32 = 2;
pub const BASELINE_VERSION: u32 = 1;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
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
    /// The profile cannot be applied: blockers explained.
    Blocked(String),
    /// Another apply or restore is already running on this library.
    Busy(String),
    /// A prepared output no longer matches the inputs its receipt recorded.
    StalePrepared { mod_id: String, reason: String },
}

impl fmt::Display for ApplyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Recovery(error) => write!(formatter, "{error}"),
            Self::Baseline(message) => formatter.write_str(message),
            Self::Blocked(message) => write!(formatter, "profile is blocked: {message}"),
            Self::Busy(message) => formatter.write_str(message),
            Self::StalePrepared { mod_id, reason } => write!(
                formatter,
                "{mod_id}: prepared output is stale ({reason}); run prepare"
            ),
        }
    }
}

impl std::error::Error for ApplyError {}

impl From<io::Error> for ApplyError {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::WouldBlock {
            Self::Busy(error.to_string())
        } else {
            Self::Io(error)
        }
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

impl From<SafetyError> for ApplyError {
    fn from(error: SafetyError) -> Self {
        Self::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            error.to_string(),
        ))
    }
}

impl From<crate::deploy::DeployError> for ApplyError {
    fn from(error: crate::deploy::DeployError) -> Self {
        Self::Baseline(error.to_string())
    }
}

impl From<crate::scope::ScopeError> for ApplyError {
    fn from(error: crate::scope::ScopeError) -> Self {
        Self::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            error.to_string(),
        ))
    }
}

impl From<crate::claims::LibraryError> for ApplyError {
    fn from(error: crate::claims::LibraryError) -> Self {
        Self::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            error.to_string(),
        ))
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

    write_journal(
        &journal_path,
        &transaction_id,
        target,
        dat,
        JournalPhase::Snapshotting,
        &manifest,
    )?;
    write_journal(
        &journal_path,
        &transaction_id,
        target,
        dat,
        JournalPhase::Applying,
        &manifest,
    )?;

    let active = json!({
        "version": ACTIVE_VERSION,
        "updated_at": stamp(),
        "target_id": target.as_str(),
        "dat_path": canonical_dat_path(dat)?,
        "transaction_id": transaction_id,
        "files": {},
    });
    atomic_write(state, &serde_json::to_vec_pretty(&active)?)?;

    write_journal(
        &journal_path,
        &transaction_id,
        target,
        dat,
        JournalPhase::Committed,
        &manifest,
    )?;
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
fn ensure_baseline_scope(baseline: &Path, dat: &Path, target: &TargetId) -> Result<(), ApplyError> {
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

    let has_baseline = fs::read_dir(baseline)?
        .filter_map(|entry| entry.ok())
        .any(|entry| entry.file_name() != std::ffi::OsStr::new(".umml-target.json"));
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
            let root =
                std::env::temp_dir().join(format!("umml-apply-{name}-{}", std::process::id()));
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

        let active: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(layout.manager.join("active.json")).expect("state"),
        )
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
            transaction_id: transaction
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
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

/// Apply a resolved profile: install claimed assets, restore everything else.
///
/// This is the in-game path. Import and preparation are not ported yet, so the
/// library written by the reference build supplies the prepared bytes.
pub fn apply_claims(
    manager: &Path,
    dat: &Path,
    metadata: &Path,
    resolution: &crate::claims::Resolution,
) -> Result<ApplyReport, ApplyError> {
    if resolution.is_blocked() {
        return Err(ApplyError::Blocked(resolution.blockers.join("; ")));
    }

    let scope = crate::scope::DeploymentScope::current(dat, metadata)?;
    let target = scope.target().clone();

    // A prepared output that no longer matches its receipt is refused before
    // anything is written: installing stale bytes is worse than refusing.
    // Restore with no claims needs no library, so only load it when there is one.
    if !resolution.claims.is_empty() {
        let records = crate::claims::load_records(manager)?;
        let mut verified: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
        let metadata_fingerprint = scope.metadata().as_str();
        for claim in resolution.claims.values() {
            // One receipt check per mod: verifying hashes the source tree, and a mod
            // with 101 targets would otherwise hash the same tree 101 times.
            if !verified.insert(claim.mod_id.as_str()) {
                continue;
            }
            let Some(record) = records.iter().find(|item| item.id == claim.mod_id) else {
                return Err(ApplyError::StalePrepared {
                    mod_id: claim.mod_id.clone(),
                    reason: "mod is missing from the library".to_string(),
                });
            };
            crate::receipt::verify_prepared(
                &record.prepared_path,
                &record.source_path,
                &record.id,
                &record.version,
                &record.files,
                metadata_fingerprint,
            )
            .map_err(|reason| ApplyError::StalePrepared {
                mod_id: record.id.clone(),
                reason,
            })?;
        }
    }

    // One writer at a time: the UI and the CLI can both be open, and a double
    // click must not interleave two transactions over the same files.
    let _guard = crate::safety::AdvisoryLock::acquire(&manager.join("locks").join("apply.lock"))?;

    // A package that declares which game version it was built for is checked
    // before anything is written. Undeclared packages are not accused.
    for claim in resolution.claims.values() {
        if let Some(declared) = claim.declared_fingerprint.as_deref() {
            let current = scope.metadata().as_str();
            if !declared.eq_ignore_ascii_case(current) {
                return Err(ApplyError::Blocked(format!(
                    "{} was built for game version {} but the installed game is {}; the mod was built for another version",
                    claim.mod_id,
                    &declared[..12.min(declared.len())],
                    &current[..12.min(current.len())]
                )));
            }
        }
    }
    let transactions = manager.join("transactions");
    let state = manager.join("active.json");
    let baseline = manager.join("baseline");

    let recovery = recover_incomplete_transactions(&transactions, &state, dat, &target)?;
    ensure_baseline_scope(&baseline, dat, &target)?;

    let active = crate::claims::read_active(manager)?;
    let mut affected: std::collections::BTreeSet<String> =
        resolution.claims.keys().cloned().collect();
    affected.extend(active.keys().cloned());

    fs::create_dir_all(&transactions)?;
    let transaction = unique_transaction(&transactions, &target)?;
    let transaction_id = transaction
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let snapshots = transaction.join("snapshots");
    fs::create_dir_all(&snapshots)?;
    let journal_path = transaction.join("journal.json");

    let mut manifest: BTreeMap<String, SnapshotEntry> = BTreeMap::new();
    write_journal(
        &journal_path,
        &transaction_id,
        &target,
        dat,
        JournalPhase::Snapshotting,
        &manifest,
    )?;

    for relative in &affected {
        let path = target_path(dat, relative)?;
        let existed = path.is_file();
        let mut entry = SnapshotEntry {
            existed,
            sha256: None,
        };
        if existed {
            let snapshot = path_under(&snapshots, relative)?;
            atomic_copy_file(&path, &snapshot)?;
            let digest = sha256_file(&snapshot)?;
            entry.sha256 = Some(crate::baseline::Sha256Hex::parse(&digest).map_err(|error| {
                ApplyError::Io(io::Error::new(
                    io::ErrorKind::InvalidData,
                    error.to_string(),
                ))
            })?);
        }
        manifest.insert(relative.clone(), entry);
    }

    write_journal(
        &journal_path,
        &transaction_id,
        &target,
        dat,
        JournalPhase::Applying,
        &manifest,
    )?;

    let mut installed = 0usize;
    let mut restored = 0usize;
    let mut unchanged = 0usize;
    let mut new_active = serde_json::Map::new();

    for relative in &affected {
        let path = target_path(dat, relative)?;
        match resolution.claims.get(relative) {
            Some(claim) => {
                let source_hash = sha256_file(&claim.source).map_err(|error| {
                    ApplyError::Baseline(format!("prepared asset missing for {relative}: {error}"))
                })?;
                if source_hash != claim.sha256 {
                    return Err(ApplyError::Baseline(format!(
                        "prepared asset changed for {relative}: expected {}, found {source_hash}",
                        claim.sha256
                    )));
                }
                let already = path.is_file()
                    && sha256_file(&path)
                        .map(|hash| hash == claim.sha256)
                        .unwrap_or(false);
                if already {
                    if !active.contains_key(relative) && !baseline_exists(manager, relative)? {
                        return Err(ApplyError::Baseline(format!(
                            "refusing to adopt {relative}: it already matches the mod and has no vanilla baseline"
                        )));
                    }
                    unchanged += 1;
                } else {
                    crate::deploy::capture(manager, &scope, relative, &path)?;
                    atomic_copy_file(&claim.source, &path)?;
                    let installed_hash = sha256_file(&path)?;
                    if installed_hash != claim.sha256 {
                        return Err(ApplyError::Baseline(format!(
                            "installed asset verification failed for {relative}: expected {}, found {installed_hash}",
                            claim.sha256
                        )));
                    }
                    installed += 1;
                }
                new_active.insert(
                    relative.clone(),
                    serde_json::json!({
                        "owner": claim.mod_id.clone(),
                        "version": claim.mod_version.clone(),
                        "sha256": claim.sha256.clone(),
                        "profile": resolution.profile.clone(),
                    }),
                );
            }
            None => {
                if let Some(installed) = active.get(relative) {
                    crate::deploy::restore(manager, &target, relative, &path, Some(installed))?;
                    restored += 1;
                } else if baseline_exists(manager, relative)? {
                    crate::deploy::restore(manager, &target, relative, &path, None)?;
                    restored += 1;
                }
            }
        }
    }

    let active_document = serde_json::json!({
        "version": ACTIVE_VERSION,
        "updated_at": stamp(),
        "target_id": target.as_str(),
        "dat_path": canonical_dat_path(dat)?,
        "transaction_id": transaction_id,
        "files": new_active,
    });
    crate::safety::atomic_write(&state, &serde_json::to_vec_pretty(&active_document)?)?;

    write_journal(
        &journal_path,
        &transaction_id,
        &target,
        dat,
        JournalPhase::Committed,
        &manifest,
    )?;
    fs::remove_dir_all(&transaction)?;

    Ok(ApplyReport {
        installed,
        restored,
        unchanged,
        recovered_transactions: recovery.recovered,
        imported_baselines: 0,
    })
}

fn baseline_exists(manager: &Path, relative: &str) -> Result<bool, ApplyError> {
    let paths = crate::deploy::paths(manager, relative)?;
    Ok(paths.payload.is_file() || paths.marker.is_file() || paths.digest.is_file())
}

#[cfg(test)]
mod claims_tests {
    use super::*;
    use crate::claims;
    use serde_json::json;
    use std::fs;
    use std::path::PathBuf;

    struct Layout {
        root: PathBuf,
        manager: PathBuf,
        dat: PathBuf,
        meta: PathBuf,
    }

    impl Layout {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("umml-claims-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let manager = root.join("manager");
            let dat = root.join("game").join("Persistent").join("dat");
            let meta = root.join("game").join("Persistent").join("meta");
            fs::create_dir_all(&manager).expect("manager");
            fs::create_dir_all(&dat).expect("dat");
            fs::write(&meta, b"metadata-v1").expect("meta");
            Self {
                root,
                manager,
                dat,
                meta,
            }
        }
    }

    impl Drop for Layout {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn install_library(layout: &Layout, payload: &[u8]) -> String {
        let prepared = layout.root.join("prepared").join("m1");
        let file = prepared.join("dd").join("recover");
        fs::create_dir_all(file.parent().expect("parent")).expect("prepared");
        fs::write(&file, payload).expect("prepared file");
        let digest = sha256_file(&file).expect("hash");

        let source = layout.root.join("sources").join("m1").join("1");
        fs::create_dir_all(&source).expect("source");
        fs::write(source.join("payload.bundle"), b"source bytes").expect("source file");
        let files: BTreeMap<String, String> = [("dd/recover".to_string(), digest.clone())]
            .into_iter()
            .collect();
        let receipt = crate::receipt::PreparedReceipt {
            schema: crate::receipt::SCHEMA,
            mod_id: "m1".to_string(),
            version: "1".to_string(),
            source_sha256: crate::receipt::source_sha256(&source).expect("source digest"),
            metadata_fingerprint: sha256_file(&layout.meta).expect("metadata digest"),
            rule_revision: crate::receipt::PREPARE_REVISION,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            files,
        };
        crate::receipt::write(&prepared, &receipt).expect("receipt");

        fs::write(
            layout.manager.join("mods.json"),
            json!({
                "version": 2,
                "mods": [{
                    "id": "m1",
                    "name": "Test mod",
                    "version": "1",
                    "regions": ["global"],
                    "source_path": source.to_string_lossy(),
                    "prepared_path": prepared.to_string_lossy(),
                    "files": { "dd/recover": digest }
                }]
            })
            .to_string(),
        )
        .expect("mods");

        fs::write(
            layout.manager.join("profiles.json"),
            json!({
                "version": 2,
                "profiles": [
                    { "name": "On", "enabled": ["m1"], "region": "global" },
                    { "name": "Off", "enabled": [], "region": "global" }
                ]
            })
            .to_string(),
        )
        .expect("profiles");

        digest
    }

    #[test]
    fn installs_then_restores_the_vanilla_bytes_without_touching_addons() {
        let layout = Layout::new("roundtrip");
        let target = layout.dat.join("dd").join("recover");
        fs::create_dir_all(target.parent().expect("parent")).expect("dat");
        fs::write(&target, b"vanilla").expect("vanilla");

        let game = layout.root.join("game");
        let proxy = game.join("winhttp.dll");
        let config = game.join("hachimi/config.json");
        fs::create_dir_all(config.parent().expect("parent")).expect("hachimi folder");
        let settings = br#"{"load_libraries":[]}"#;
        fs::write(&proxy, b"proxy").expect("proxy DLL");
        fs::write(&config, settings).expect("config");
        let assert_addons_unchanged = || {
            assert_eq!(fs::read(&proxy).expect("proxy DLL"), b"proxy");
            assert_eq!(fs::read(&config).expect("config"), settings);
        };

        install_library(&layout, b"mod-bytes");

        let on = claims::resolve(&layout.manager, "On", "").expect("resolve");
        assert!(!on.is_blocked(), "{:?}", on.blockers);
        let report = apply_claims(&layout.manager, &layout.dat, &layout.meta, &on).expect("apply");
        assert_eq!(report.installed, 1);
        assert_eq!(fs::read(&target).expect("read"), b"mod-bytes");
        assert_addons_unchanged();

        let baseline = fs::read(layout.manager.join("baseline/dd/recover")).expect("baseline");
        assert_eq!(baseline, b"vanilla");

        let off = claims::resolve(&layout.manager, "Off", "").expect("resolve");
        let report =
            apply_claims(&layout.manager, &layout.dat, &layout.meta, &off).expect("restore");
        assert_eq!(report.restored, 1);
        assert_eq!(fs::read(&target).expect("read"), b"vanilla");
        assert_addons_unchanged();
    }

    #[test]
    fn refuses_a_prepared_asset_that_changed() {
        let layout = Layout::new("changed");
        install_library(&layout, b"mod-bytes");
        let prepared = layout
            .root
            .join("prepared")
            .join("m1")
            .join("dd")
            .join("recover");
        fs::write(&prepared, b"tampered").expect("tamper");

        let on = claims::resolve(&layout.manager, "On", "").expect("resolve");
        let error =
            apply_claims(&layout.manager, &layout.dat, &layout.meta, &on).expect_err("must refuse");
        assert!(
            error.to_string().contains("prepared asset changed"),
            "{error}"
        );
    }

    #[test]
    fn refuses_a_stale_prepared_output_without_touching_the_target() {
        let layout = Layout::new("stale");
        let target = layout.dat.join("dd").join("recover");
        fs::create_dir_all(target.parent().expect("parent")).expect("dat");
        fs::write(&target, b"vanilla").expect("vanilla");
        install_library(&layout, b"mod-bytes");
        // A game patch lands after the mod was prepared.
        fs::write(&layout.meta, b"metadata-v2-after-patch").expect("patch metadata");

        let on = claims::resolve(&layout.manager, "On", "").expect("resolve");
        let error = apply_claims(&layout.manager, &layout.dat, &layout.meta, &on)
            .expect_err("stale output must be refused");
        assert!(
            matches!(error, ApplyError::StalePrepared { .. }),
            "got {error:?}"
        );
        assert!(
            error.to_string().contains("prepared output is stale"),
            "{error}"
        );
        assert_eq!(
            fs::read(&target).expect("target"),
            b"vanilla",
            "a refused apply must not write anything"
        );
        assert!(
            !layout.manager.join("transactions").exists(),
            "no transaction may be started for a stale mod"
        );
    }

    #[test]
    fn blocks_a_mod_for_another_region() {
        let layout = Layout::new("region");
        install_library(&layout, b"mod-bytes");
        let resolution = claims::resolve(&layout.manager, "On", "japan").expect("resolve");
        assert!(resolution.is_blocked());
        assert!(resolution.blockers[0].contains("supports global, not japan"));
    }
}
