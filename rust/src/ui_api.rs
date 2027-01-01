//! The command surface the interface calls.
//!
//! Thin wrappers over the core, returning JSON-ready values. Keeping them here
//! (instead of inside the window code) means the UI contract is testable without
//! opening a window.

use crate::apply::{apply_claims, ApplyError, ApplyReport};
use crate::claims::{self, LibraryError, Resolution};
use crate::safety::{atomic_write, read_text};
use serde::Serialize;
use serde_json::{json, Value};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug)]
pub enum UiError {
    Library(LibraryError),
    Apply(ApplyError),
    Io(io::Error),
    Invalid(String),
}

impl fmt::Display for UiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Library(error) => write!(formatter, "{error}"),
            Self::Apply(error) => write!(formatter, "{error}"),
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Invalid(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for UiError {}

impl From<LibraryError> for UiError {
    fn from(error: LibraryError) -> Self {
        Self::Library(error)
    }
}

impl From<ApplyError> for UiError {
    fn from(error: ApplyError) -> Self {
        Self::Apply(error)
    }
}

impl From<io::Error> for UiError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<crate::import::ImportError> for UiError {
    fn from(error: crate::import::ImportError) -> Self {
        Self::Invalid(error.to_string())
    }
}

impl From<crate::library::LibraryError> for UiError {
    fn from(error: crate::library::LibraryError) -> Self {
        Self::Invalid(error.to_string())
    }
}

impl From<crate::meta::MetaError> for UiError {
    fn from(error: crate::meta::MetaError) -> Self {
        Self::Invalid(error.to_string())
    }
}

#[derive(Debug, Serialize)]
pub struct ModRow {
    pub id: String,
    pub name: String,
    pub version: String,
    pub source: String,
    /// Catalogue submission this mod came from, so the catalogue can offer Update.
    pub submission: Option<i64>,
    pub state: String,
    /// Whether the selected profile will install this mod.
    pub enabled: bool,
    /// Another enabled mod writes to one of the same targets.
    pub conflict: bool,
    /// Prepared output whose receipt no longer matches its inputs: it exists, but
    /// needs to be prepared again before it can be trusted.
    pub stale: bool,
    /// Bytes used by the sources and the prepared targets.
    pub bytes: u64,
}

#[derive(Debug, Serialize)]
pub struct LibrarySummary {
    pub profiles: Vec<String>,
    pub profile: String,
    pub mods: Vec<ModRow>,
    pub total_bytes: u64,
    /// Targets that would change if the profile were applied now.
    pub pending: usize,
    /// Files the manager currently owns in the game; the restore button acts on
    /// these.
    pub active_targets: usize,
    /// Whether the game was found, so the interface can offer a first step
    /// instead of a path field the user has to fill by hand.
    pub game_found: bool,
    /// Bytes in the download cache, which is not part of any mod.
    pub cache_bytes: u64,
    /// Where the library, profiles and backups live, for the Settings screen.
    pub manager: String,
}

/// What the Library screen shows: profiles, the selected one, and every imported
/// mod with its state and whether that profile installs it.
pub fn library_summary(manager: &Path, requested: Option<&str>) -> Result<LibrarySummary, UiError> {
    let records = claims::load_records(manager).unwrap_or_default();
    let profiles = claims::load_profiles(manager).unwrap_or_default();

    let profile = requested
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .or_else(|| profiles.first().map(|profile| profile.name.clone()))
        .unwrap_or_else(|| "Default".to_string());
    let enabled: Vec<String> = profiles
        .iter()
        .find(|item| item.name == profile)
        .map(|item| item.enabled.clone())
        .unwrap_or_default();

    // Two enabled mods writing the same target is a decision the user has to make;
    // marking both rows is cheaper than finding out at Apply.
    let mut owners: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    for record in &records {
        if !enabled.iter().any(|id| id == &record.id) {
            continue;
        }
        for target in record.files.keys() {
            owners
                .entry(target.clone())
                .or_default()
                .push(record.id.clone());
        }
    }
    let conflicts: std::collections::BTreeSet<String> = owners
        .values()
        .filter(|ids| ids.len() > 1)
        .flatten()
        .cloned()
        .collect();

    // Hashing the metadata once is cheap; verifying a record hashes its source
    // tree and reads its receipt, so this runs per record on every summary. That
    // is the price of "ready" meaning "matches the current inputs" instead of
    // "the bytes were once written".
    let metadata_fp = metadata_fingerprint(manager);
    let mods: Vec<ModRow> = records
        .iter()
        .map(|record| {
            let prepared = !record.files.is_empty() && !record.prepared_path.is_empty();
            let stale = prepared && verify_record(record, metadata_fp.as_deref()).is_err();
            ModRow {
                id: record.id.clone(),
                name: record.name.clone(),
                version: record.version.clone(),
                source: record
                    .source
                    .as_ref()
                    .map(|source| source.provider.clone())
                    .filter(|provider| !provider.is_empty())
                    .unwrap_or_else(|| "local".to_string()),
                submission: record.source.as_ref().and_then(|source| source.submission),
                state: if prepared && !stale {
                    "ready".to_string()
                } else {
                    "needs prepare".to_string()
                },
                enabled: enabled.iter().any(|id| id == &record.id),
                conflict: conflicts.contains(&record.id),
                stale,
                bytes: directory_size(&manager.join("sources").join(&record.id))
                    + directory_size(&manager.join("prepared").join(&record.id)),
            }
        })
        .collect();
    let total_bytes = mods.iter().map(|mod_row| mod_row.bytes).sum();
    let pending = pending_changes(manager, &records, &enabled);
    let active_targets = claims::read_active(manager)
        .map(|active| active.len())
        .unwrap_or(0);

    Ok(LibrarySummary {
        profiles: profiles.into_iter().map(|profile| profile.name).collect(),
        profile,
        mods,
        total_bytes,
        pending,
        active_targets,
        // A recorded path is as good as a fresh detection: asking the user to
        // "find the game" after `detect` already recorded it reads as a bug.
        // Recorded first: the check is a stat, while `find` spawns `reg` and walks
        // the Steam libraries, and this runs on every UI refresh.
        game_found: recorded_dat_path(manager) || crate::install_detect::find().is_some(),
        cache_bytes: cache_bytes(manager),
        manager: manager.to_string_lossy().into_owned(),
    })
}

/// Whether `path` is inside `folder`, ignoring case and separator style.
fn starts_with_ignore_case(path: &Path, folder: &Path) -> bool {
    let key = |value: &Path| {
        value
            .to_string_lossy()
            .replace('/', "\\")
            .to_ascii_lowercase()
    };
    let path = key(path);
    let folder = key(folder);
    let folder = folder.trim_end_matches('\\');
    path == folder || path.starts_with(&format!("{folder}\\"))
}

/// Whether settings already points at an existing asset archive.
fn recorded_dat_path(manager: &Path) -> bool {
    settings_get(manager)
        .ok()
        .and_then(|settings| {
            settings
                .get("dat_path")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .filter(|path| !path.is_empty())
        .map(|path| Path::new(&path).exists())
        .unwrap_or(false)
}

/// Whether the game process is running. Windows only; elsewhere it is false.
pub fn game_running() -> Result<bool, UiError> {
    if std::env::consts::OS != "windows" {
        return Ok(false);
    }
    let output = crate::safety::quiet_command("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .output()?;
    if !output.status.success() {
        return Err(UiError::Invalid(format!(
            "tasklist exited with {}",
            output.status
        )));
    }
    let text = String::from_utf8_lossy(&output.stdout).to_lowercase();
    Ok(text.contains("umamusume"))
}

#[derive(Debug, Serialize)]
pub struct LaunchReport {
    pub app_id: Option<String>,
    pub exe: String,
    pub via: String,
    pub started: bool,
    pub preflight: crate::preflight::PreflightReport,
    pub blocked: bool,
}

/// The asset folder: the recorded `dat_path`, or the one implied by the game folder.
fn active_dat(manager: &Path) -> Option<PathBuf> {
    if let Ok(settings) = settings_get(manager) {
        if let Some(dat) = settings.get("dat_path").and_then(Value::as_str) {
            let dat = PathBuf::from(dat);
            if dat.is_dir() {
                return Some(dat);
            }
        }
    }
    game_root(manager)
        .map(|game| {
            game.join("UmamusumePrettyDerby_Data")
                .join("Persistent")
                .join("dat")
        })
        .filter(|dat| dat.is_dir())
}

/// Re-check active targets against active.json. Read-only.
pub fn preflight(manager: &Path) -> Result<crate::preflight::PreflightReport, UiError> {
    // No active.json is "nothing recorded", not an error: the manager owns no file.
    let active = crate::claims::read_active(manager).unwrap_or_default();
    if active.is_empty() {
        return Ok(crate::preflight::PreflightReport::default());
    }
    let dat = active_dat(manager).ok_or_else(|| {
        UiError::Invalid(
            "the asset folder is not known; run detect or set the paths in Settings.".to_string(),
        )
    })?;
    Ok(crate::preflight::check(&dat, &active))
}

/// Read-only health diagnosis of every installed mod (enabled or not).
pub fn health(manager: &Path) -> Result<crate::health::HealthReport, UiError> {
    let records = claims::load_records(manager).unwrap_or_default();
    let profiles = claims::load_profiles(manager).unwrap_or_default();
    let metadata = open_metadata(manager, None).ok();
    // The opened handle already fingerprinted the file; hash it again only when
    // opening failed (a rotated key still leaves the file readable).
    let fingerprint = metadata
        .as_ref()
        .map(|item| item.fingerprint().to_string())
        .or_else(|| metadata_fingerprint(manager))
        .unwrap_or_default();
    Ok(crate::health::diagnose(
        &records,
        &profiles,
        metadata.as_ref(),
        &fingerprint,
    ))
}

/// Launch the game, the way a manager should: through Steam when the app id is
/// known, so the overlay and DRM see a normal launch.
pub fn launch(manager: &Path, dry_run: bool) -> Result<LaunchReport, UiError> {
    launch_with(manager, dry_run, false)
}

/// Launch unless an active file changed outside the manager and the user did not
/// insist with `anyway`. Nothing is restored or overwritten here: the check is
/// read-only and the decision stays with the player.
pub fn launch_with(manager: &Path, dry_run: bool, anyway: bool) -> Result<LaunchReport, UiError> {
    if game_running()? {
        return Err(UiError::Invalid("the game is already running".to_string()));
    }
    let game = game_root(manager).ok_or_else(|| {
        UiError::Invalid(
            "the game folder is not known. Run `detect`, or set the paths in Settings.".to_string(),
        )
    })?;
    let exe = find_game_exe(&game)
        .ok_or_else(|| UiError::Invalid(format!("no game executable in {}", game.display())))?;
    let app_id = crate::install_detect::steam_app_id(&game);
    let via = if app_id.is_some() { "steam" } else { "exe" };

    // Drifted files mean the game no longer holds what the manager believes it
    // wrote; starting anyway would hide that from the user.
    let report = preflight(manager)?;
    let blocked = !report.clean && !anyway;
    let start = !dry_run && !blocked;

    if start {
        match &app_id {
            Some(id) => {
                crate::safety::quiet_command("cmd")
                    .args(["/c", "start", "", &format!("steam://rungameid/{id}")])
                    .spawn()?;
            }
            None => {
                crate::safety::quiet_command(&exe)
                    .current_dir(&game)
                    .spawn()?;
            }
        }
    }

    Ok(LaunchReport {
        app_id,
        exe: exe.to_string_lossy().into_owned(),
        via: via.to_string(),
        started: start,
        preflight: report,
        blocked,
    })
}

/// Add-ons found in the game folder: read-only, never managed here.
pub fn addons(manager: &Path) -> Result<crate::addons::AddonsReport, UiError> {
    Ok(match game_root(manager) {
        Some(game) => crate::addons::detect(&game),
        None => crate::addons::AddonsReport {
            game: String::new(),
            found: false,
            addons: Vec::new(),
            notes: vec!["game not found".to_string()],
        },
    })
}

/// The game folder: recorded, then detected, then derived from the asset path.
///
/// Settings first: a path the user chose is a decision, and an automatic guess must
/// not override it. `detect` writes the same fields, so on a detected install the two
/// agree anyway.
fn game_root(manager: &Path) -> Option<PathBuf> {
    let settings = settings_get(manager).ok()?;
    if let Some(path) = settings.get("game_path").and_then(Value::as_str) {
        let path = PathBuf::from(path);
        if path.is_dir() {
            return Some(path);
        }
    }
    if let Some(dat) = settings.get("dat_path").and_then(Value::as_str) {
        // `<game>/UmamusumePrettyDerby_Data/Persistent/dat`
        let derived = Path::new(dat)
            .parent()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        if let Some(derived) = derived {
            if derived.is_dir() {
                return Some(derived);
            }
        }
    }
    crate::install_detect::find().map(|found| found.game)
}

/// Prefer the game's own executable; reject the uninstaller.
fn find_game_exe(game: &Path) -> Option<PathBuf> {
    let named = game.join("UmamusumePrettyDerby.exe");
    if named.is_file() {
        return Some(named);
    }
    std::fs::read_dir(game)
        .ok()?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .find(|path| {
            path.is_file()
                && path
                    .extension()
                    .map(|extension| extension.eq_ignore_ascii_case("exe"))
                    .unwrap_or(false)
                && !path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_lowercase().contains("uninstall"))
                    .unwrap_or(false)
        })
}

#[derive(Debug, Serialize)]
pub struct UpdateReport {
    pub id: String,
    pub version: String,
    pub targets: usize,
    pub replaced_versions: Vec<String>,
    pub submission: Option<i64>,
}

/// Replace an installed mod with a newer package, atomically.
///
/// The new version is imported and prepared **next to** the old one; the registry
/// is rewritten only after both succeeded. A failure anywhere before that leaves
/// the installed version untouched — the alternative (delete, then install) turns a
/// failed download into a lost mod.
pub fn update_from_path(
    manager: &Path,
    source: &Path,
    id_override: Option<&str>,
) -> Result<UpdateReport, UiError> {
    update_package(manager, source, id_override, None)
}

/// Where a package came from, when it came from the catalogue.
fn update_package(
    manager: &Path,
    source: &Path,
    id_override: Option<&str>,
    origin: Option<(i64, i64)>,
) -> Result<UpdateReport, UiError> {
    if !source.exists() {
        return Err(UiError::Invalid(format!(
            "no such file or folder: {}",
            source.display()
        )));
    }

    // Which mod this replaces: an explicit choice, or the folder it was updated
    // from (`sources/<id>/<version>`), which is how a library copy is re-staged.
    let expected = id_override
        .map(str::to_string)
        .or_else(|| library_id_for(manager, source));

    // Staging lives inside the manager so the final move is a rename, never a
    // cross-volume copy.
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let scratch = manager.join("cache").join(format!("update-{stamp}"));
    fs::create_dir_all(&scratch)?;

    let outcome = (|| -> Result<UpdateReport, UiError> {
        let imported = if source.is_dir() {
            crate::import::import_folder(&scratch, source, expected.as_deref())?
        } else {
            crate::import::import_archive(&scratch, source, expected.as_deref())?
        };
        if let Some(expected) = &expected {
            if &imported.id != expected {
                return Err(UiError::Invalid(format!(
                    "this package contains {}, not {expected}",
                    imported.id
                )));
            }
        }
        // Update replaces; it must not quietly add a second entry for a package the
        // user believes is an update. Checked before the expensive work, so the
        // message is about the mistake, not about bundles.
        let installed = claims::load_records(manager)
            .map(|records| records.iter().any(|record| record.id == imported.id))
            .unwrap_or(false);
        if !installed {
            return Err(UiError::Invalid(format!(
                "{} is not installed; use install instead of update",
                imported.id
            )));
        }

        let metadata = open_metadata(manager, None)?;
        crate::library::prepare_mod(&scratch, &metadata, &imported.id)?;

        let records = claims::load_records(&scratch)?;
        let staged = records
            .iter()
            .find(|record| record.id == imported.id)
            .ok_or_else(|| {
                UiError::Invalid(format!(
                    "the staged package did not register {}",
                    imported.id
                ))
            })?;

        commit_update(
            manager,
            &StagedUpdate {
                id: imported.id.clone(),
                name: imported.name.clone(),
                version: imported.version.clone(),
                files: staged.files.clone(),
                sources: scratch
                    .join("sources")
                    .join(&imported.id)
                    .join(&imported.version),
                prepared: scratch
                    .join("prepared")
                    .join(&imported.id)
                    .join(&imported.version),
                submission: origin.map(|(submission, _)| submission),
                file_id: origin.map(|(_, file_id)| file_id),
            },
        )
        .inspect(|report| {
            if let Some((submission, file_id)) = origin {
                let _ = note_source(manager, &report.id, submission, Some(file_id));
            }
        })
    })();

    let _ = fs::remove_dir_all(&scratch);
    outcome
}

/// Where an install or update is in its progress, for the queue to report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Downloading { received: u64, total: u64 },
    Importing,
    Preparing,
}

/// Download a catalogue submission and replace the installed mod it belongs to.
pub fn update_from_submission(
    manager: &Path,
    mod_id: i64,
    file_id: Option<i64>,
) -> Result<UpdateReport, UiError> {
    update_from_submission_with(
        manager,
        mod_id,
        file_id,
        &mut |_| {},
        &AtomicBool::new(false),
    )
}

/// Same as `update_from_submission`, reporting stages and honouring cancellation.
pub fn update_from_submission_with(
    manager: &Path,
    mod_id: i64,
    file_id: Option<i64>,
    on_stage: &mut dyn FnMut(Stage),
    cancel: &AtomicBool,
) -> Result<UpdateReport, UiError> {
    let files = crate::provider::files(mod_id).map_err(UiError::Invalid)?;
    let entry = match file_id {
        Some(wanted) => files.iter().find(|file| file.id == wanted),
        None => files.first(),
    }
    .ok_or_else(|| UiError::Invalid(format!("submission {mod_id} has no matching file")))?;

    let safe_name = Path::new(&entry.name)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| format!("download-{mod_id}.bin"));
    let download = manager.join("cache").join("downloads").join(&safe_name);
    let total = entry.size.max(0) as u64;
    crate::provider::download_with(
        &entry.url,
        &download,
        MAX_DOWNLOAD,
        |received| on_stage(Stage::Downloading { received, total }),
        cancel,
    )
    .map_err(|error| {
        if cancel.load(Ordering::Relaxed) && error == "cancelled" {
            UiError::Invalid("cancelled".to_string())
        } else {
            UiError::Invalid(error)
        }
    })?;

    on_stage(Stage::Importing);
    let outcome = update_package(manager, &download, None, Some((mod_id, entry.id)));
    let _ = fs::remove_file(&download);
    outcome
}

#[derive(Debug, Serialize)]
pub struct AvailableUpdate {
    pub id: String,
    pub name: String,
    pub submission: i64,
    pub current_file: Option<i64>,
    pub latest_file: i64,
    pub file_name: String,
}

/// Which installed mods have a newer file on the catalogue.
///
/// "Newer" means a higher file id than the one recorded at install time; a mod
/// installed before that was recorded has no baseline, so it reports an update.
pub fn updates(manager: &Path) -> Result<Vec<AvailableUpdate>, UiError> {
    // A fresh library has no registry yet; that is an empty list, not an error.
    let records = claims::load_records(manager).unwrap_or_default();
    let mut found = Vec::new();
    for record in records {
        let Some(source) = record.source.as_ref() else {
            continue;
        };
        let Some(submission) = source.submission else {
            continue;
        };
        let Ok(files) = crate::provider::files(submission) else {
            continue;
        };
        // A submission with several files is a choice, not a version: the highest
        // file id may be a different variant. Those are updated from the catalogue
        // card, where the picker asks.
        if files.len() != 1 {
            continue;
        }
        let Some(latest) = files.iter().max_by_key(|file| file.id) else {
            continue;
        };
        if Some(latest.id) == source.file_id {
            continue;
        }
        found.push(AvailableUpdate {
            id: record.id,
            name: record.name,
            submission,
            current_file: source.file_id,
            latest_file: latest.id,
            file_name: latest.name.clone(),
        });
    }
    Ok(found)
}

/// The staged files of a new version, ready to be moved into place.
struct StagedUpdate {
    id: String,
    name: String,
    version: String,
    files: std::collections::BTreeMap<String, String>,
    sources: PathBuf,
    prepared: PathBuf,
    submission: Option<i64>,
    file_id: Option<i64>,
}

/// Move a staged version into the library and repoint the registry.
///
/// Order: move sources, move prepared, rewrite the registry, delete the versions
/// this replaced. Anything failing before the registry write removes what was moved.
fn commit_update(manager: &Path, staged: &StagedUpdate) -> Result<UpdateReport, UiError> {
    // Parse before touching the disk: a broken registry must not move anything.
    let registry = manager.join("mods.json");
    let current =
        read_text(&registry).unwrap_or_else(|_| "{\"version\":2,\"mods\":[]}".to_string());
    let mut document: Value = serde_json::from_str(&current)?;
    document
        .get_mut("mods")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| UiError::Invalid("mods.json has no mods array".to_string()))?;

    let sources_root = manager.join("sources").join(&staged.id);
    let prepared_root = manager.join("prepared").join(&staged.id);
    fs::create_dir_all(&sources_root)?;
    fs::create_dir_all(&prepared_root)?;

    let version_dir = unique_version_dir(&sources_root, &staged.version);
    let sources_target = sources_root.join(&version_dir);
    let prepared_target = prepared_root.join(&version_dir);

    fs::rename(&staged.sources, &sources_target)?;
    if let Err(error) = fs::rename(&staged.prepared, &prepared_target) {
        let _ = fs::remove_dir_all(&sources_target);
        return Err(error.into());
    }

    let mut replaced = Vec::new();
    let mut record = serde_json::Map::new();
    {
        let mods = document
            .get_mut("mods")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| UiError::Invalid("mods.json has no mods array".to_string()))?;
        if let Some(position) = mods
            .iter()
            .position(|item| item.get("id").and_then(Value::as_str) == Some(staged.id.as_str()))
        {
            // Keep every field this build does not know about (regions, option
            // groups, compatibility) and replace only what changed.
            if let Some(existing) = mods[position].as_object() {
                record = existing.clone();
                let previous = existing
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                if !previous.is_empty() {
                    replaced.push(previous);
                }
            }
            mods.remove(position);
        }

        record.insert("id".to_string(), json!(staged.id));
        record.insert("name".to_string(), json!(staged.name));
        record.insert("version".to_string(), json!(staged.version));
        record.insert("files".to_string(), json!(staged.files));
        record.insert(
            "prepared_path".to_string(),
            json!(prepared_target.to_string_lossy()),
        );
        record.insert(
            "source_path".to_string(),
            json!(sources_target.to_string_lossy()),
        );
        let provider = if staged.submission.is_some() {
            "gamebanana"
        } else {
            "local"
        };
        record.insert(
            "source".to_string(),
            json!({
                "provider": provider,
                "submission": staged.submission,
                "file_id": staged.file_id,
            }),
        );
        mods.push(Value::Object(record));
    }

    if let Err(error) = atomic_write(&registry, &serde_json::to_vec_pretty(&document)?) {
        // The registry is the pointer; without it the new version is unreachable.
        let _ = fs::remove_dir_all(&sources_target);
        let _ = fs::remove_dir_all(&prepared_target);
        return Err(error.into());
    }

    // Only now is the old version unreachable; removing it cannot break the mod.
    for root in [&sources_root, &prepared_root] {
        if let Ok(entries) = fs::read_dir(root) {
            for entry in entries.filter_map(|entry| entry.ok()) {
                if entry.file_name() != std::ffi::OsStr::new(&version_dir) {
                    let _ = fs::remove_dir_all(entry.path());
                }
            }
        }
    }

    Ok(UpdateReport {
        id: staged.id.clone(),
        version: staged.version.clone(),
        targets: staged.files.len(),
        replaced_versions: replaced,
        submission: staged.submission,
    })
}

/// The mod id encoded in `<manager>/sources/<id>/…`, when that is where the path is.
fn library_id_for(manager: &Path, source: &Path) -> Option<String> {
    let sources = manager.join("sources").canonicalize().ok()?;
    let path = source.canonicalize().ok()?;
    let rest = path.strip_prefix(&sources).ok()?;
    rest.components()
        .next()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
}

/// A directory name that is free under `root`, derived from the version.
fn unique_version_dir(root: &Path, version: &str) -> String {
    let base = if version.trim().is_empty() {
        "0"
    } else {
        version
    };
    let mut candidate = base.to_string();
    let mut suffix = 2;
    while root.join(&candidate).exists() {
        candidate = format!("{base}-{suffix}");
        suffix += 1;
    }
    candidate
}

/// The profile a command should use when none was given: the first one, or the
/// name a fresh library will get.
pub fn default_profile(manager: &Path) -> String {
    claims::load_profiles(manager)
        .ok()
        .and_then(|profiles| profiles.first().map(|profile| profile.name.clone()))
        .unwrap_or_else(|| "Default".to_string())
}

#[derive(Debug, Serialize)]
pub struct DetectReport {
    pub found: bool,
    pub game: String,
    pub dat_path: String,
    pub meta_path: String,
    pub source: String,
}

/// Find the game and record it, filling only what is missing.
///
/// A path the user typed is never replaced by a guess: detection exists to
/// remove a question, not to overrule an answer.
pub fn detect(manager: &Path) -> Result<DetectReport, UiError> {
    let Some(found) = crate::install_detect::find() else {
        return Ok(DetectReport {
            found: false,
            game: String::new(),
            dat_path: String::new(),
            meta_path: String::new(),
            source: "not found in any Steam library or usual folder".to_string(),
        });
    };

    let existing = settings_get(manager).unwrap_or_else(|_| json!({}));
    let recorded_meta = existing
        .get("meta_path")
        .and_then(Value::as_str)
        .unwrap_or("");
    let dat_path = found.dat.to_string_lossy().into_owned();
    let game_path = found.game.to_string_lossy().into_owned();
    let meta_path = found.meta.to_string_lossy().into_owned();

    let mut patch = json!({ "dat_path": dat_path, "game_path": game_path });
    // Keep a recorded metadata path (often the decrypted copy) only when it belongs to
    // the installation just found. After the game moves to another library the old file
    // can still exist and would point at the old install. Compared case-insensitively:
    // Windows paths are.
    let recorded_is_here = Path::new(recorded_meta).is_file()
        && starts_with_ignore_case(Path::new(recorded_meta), &found.persistent);
    if !recorded_is_here {
        patch["meta_path"] = json!(meta_path);
    }
    settings_set(manager, &patch)?;

    Ok(DetectReport {
        found: true,
        game: game_path,
        dat_path: found.dat.to_string_lossy().into_owned(),
        meta_path: found.meta.to_string_lossy().into_owned(),
        source: found.source,
    })
}

/// Native folder picker. An empty string means the user cancelled, which is not
/// an error and must not be reported as one.
///
/// The dialog is a Windows feature: the window itself only exists there. On Linux
/// the CLI takes a path, so this says so instead of pretending.
#[cfg(windows)]
pub fn pick_folder() -> String {
    rfd::FileDialog::new()
        .set_title("Select a mod folder")
        .pick_folder()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(not(windows))]
pub fn pick_folder() -> String {
    String::new()
}

/// Native archive picker for the formats the importer accepts.
#[cfg(windows)]
pub fn pick_archive() -> String {
    rfd::FileDialog::new()
        .set_title("Select a mod archive")
        .add_filter("Mod archive", &["zip", "7z", "rar"])
        .add_filter("All files", &["*"])
        .pick_file()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(not(windows))]
pub fn pick_archive() -> String {
    String::new()
}

fn profiles_document(manager: &Path) -> Result<Value, UiError> {
    let path = manager.join("profiles.json");
    if !path.is_file() {
        return Ok(json!({"version": 2, "profiles": []}));
    }
    Ok(serde_json::from_str(&read_text(&path)?)?)
}

fn save_profiles(manager: &Path, document: &Value) -> Result<(), UiError> {
    let path = manager.join("profiles.json");
    atomic_write(&path, &serde_json::to_vec_pretty(document)?)?;
    Ok(())
}

/// A library with no profile cannot install anything, so one is created on
/// demand. Importing a mod should never require a setup step first.
pub fn ensure_default_profile(manager: &Path) -> Result<String, UiError> {
    let mut document = profiles_document(manager)?;
    let profiles = document
        .get_mut("profiles")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| UiError::Invalid("profiles.json has no profiles array".to_string()))?;
    if let Some(name) = profiles
        .first()
        .and_then(|profile| profile.get("name"))
        .and_then(Value::as_str)
    {
        return Ok(name.to_string());
    }
    profiles.push(json!({"name": "Default", "enabled": [], "region": "global"}));
    save_profiles(manager, &document)?;
    Ok("Default".to_string())
}

/// Turn a mod on or off in one profile. This is the checkbox every mod manager
/// has and this one did not.
pub fn set_enabled(
    manager: &Path,
    profile: &str,
    mod_id: &str,
    enabled: bool,
) -> Result<bool, UiError> {
    let known = claims::load_records(manager)
        .map(|records| records.iter().any(|record| record.id == mod_id))
        .unwrap_or(false);
    if enabled && !known {
        return Err(UiError::Invalid(format!("{mod_id} is not in the library")));
    }

    let mut document = profiles_document(manager)?;
    let profiles = document
        .get_mut("profiles")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| UiError::Invalid("profiles.json has no profiles array".to_string()))?;
    let entry = profiles
        .iter_mut()
        .find(|item| item.get("name").and_then(Value::as_str) == Some(profile))
        .ok_or_else(|| UiError::Invalid(format!("unknown profile: {profile}")))?;

    let object = entry
        .as_object_mut()
        .ok_or_else(|| UiError::Invalid("profile is not an object".to_string()))?;
    if !object.contains_key("enabled") {
        object.insert("enabled".to_string(), json!([]));
    }
    let list = object
        .get_mut("enabled")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| UiError::Invalid("profile enabled is not an array".to_string()))?;
    list.retain(|value| value.as_str() != Some(mod_id));
    if enabled {
        list.push(json!(mod_id));
    }
    let now = enabled;

    save_profiles(manager, &document)?;
    Ok(now)
}

/// Create an empty profile. Names are display keys, so only the obvious
/// nonsense is refused.
pub fn create_profile(manager: &Path, name: &str) -> Result<String, UiError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(UiError::Invalid("a profile needs a name".to_string()));
    }
    if name.chars().count() > 60 {
        return Err(UiError::Invalid("profile name is too long".to_string()));
    }
    if name.chars().any(char::is_control) {
        return Err(UiError::Invalid(
            "profile name contains control characters".to_string(),
        ));
    }

    let mut document = profiles_document(manager)?;
    let profiles = document
        .get_mut("profiles")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| UiError::Invalid("profiles.json has no profiles array".to_string()))?;
    if profiles
        .iter()
        .any(|item| item.get("name").and_then(Value::as_str) == Some(name))
    {
        return Err(UiError::Invalid(format!(
            "a profile named {name} already exists"
        )));
    }
    profiles.push(json!({"name": name, "enabled": [], "region": "global"}));
    save_profiles(manager, &document)?;
    Ok(name.to_string())
}

/// Import a folder or an archive and prepare it, so the result is a mod that can
/// actually be installed instead of an entry that says "needs prepare".
pub fn import_path(manager: &Path, source: &Path) -> Result<InstallReport, UiError> {
    let imported = if source.is_dir() {
        crate::import::import_folder(manager, source, None)?
    } else {
        crate::import::import_archive(manager, source, None)?
    };
    let metadata = open_metadata(manager, None)?;
    let prepared = crate::library::prepare_mod(manager, &metadata, &imported.id)?;
    let profile = ensure_default_profile(manager)?;
    let _ = set_enabled(manager, &profile, &imported.id, true);

    Ok(InstallReport {
        id: imported.id,
        name: imported.name,
        version: imported.version,
        targets: prepared.targets.len(),
        unmapped: prepared.unmapped.len(),
    })
}

#[derive(Debug, Serialize)]
pub struct ClaimView {
    pub target: String,
    pub mod_id: String,
    pub version: String,
    pub sha256: String,
    /// The game asset paths stored in this target's bundle, when the metadata
    /// could be read. `None` means "not looked up", not "missing".
    pub assets: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
pub struct PlanView {
    pub profile: String,
    pub claims: Vec<ClaimView>,
    pub blockers: Vec<String>,
}

impl From<Resolution> for PlanView {
    fn from(resolution: Resolution) -> Self {
        Self {
            profile: resolution.profile,
            claims: resolution
                .claims
                .into_iter()
                .map(|(target, claim)| ClaimView {
                    target,
                    mod_id: claim.mod_id,
                    version: claim.mod_version,
                    sha256: claim.sha256,
                    assets: None,
                })
                .collect(),
            blockers: resolution.blockers,
        }
    }
}

/// The Conflicts screen: what would be installed, and what blocks it.
pub fn plan(manager: &Path, profile: &str, region: &str) -> Result<PlanView, UiError> {
    let mut view: PlanView = claims::resolve(manager, profile, region)?.into();
    // One metadata read serves both the staleness blockers and the asset labels.
    let metadata = open_metadata(manager, None).ok();
    let fingerprint = metadata
        .as_ref()
        .map(|item| item.fingerprint().to_string())
        .or_else(|| metadata_fingerprint(manager));
    add_stale_blockers(manager, &view.profile, fingerprint.as_deref(), &mut view.blockers);
    enrich_assets(metadata.as_ref(), &mut view);
    Ok(view)
}

/// The metadata file's sha256, located the same way `open_metadata` locates it.
fn metadata_fingerprint(manager: &Path) -> Option<String> {
    let settings = settings_get(manager).unwrap_or_else(|_| json!({}));
    let path = settings
        .get("meta_path")
        .and_then(|value| value.as_str())
        .map(PathBuf::from)
        .or_else(|| {
            settings
                .get("dat_path")
                .and_then(|value| value.as_str())
                .map(Path::new)
                .and_then(|dat| dat.parent())
                .map(|parent| parent.join("meta"))
        })
        .filter(|path| path.is_file())?;
    crate::safety::sha256_file(&path).ok()
}

/// Verify one record's prepared receipt against the current metadata fingerprint.
fn verify_record(record: &claims::Record, metadata_fp: Option<&str>) -> Result<(), String> {
    match metadata_fp {
        Some(fingerprint) => crate::receipt::verify_prepared(
            &record.prepared_path,
            &record.source_path,
            &record.id,
            &record.version,
            &record.files,
            fingerprint,
        ),
        None => Err("metadata database unknown".to_string()),
    }
}

/// Prepared mods enabled by `profile` that no longer match their inputs block it,
/// because `apply` would refuse them anyway and the reason belongs in the plan.
fn add_stale_blockers(
    manager: &Path,
    profile: &str,
    metadata_fp: Option<&str>,
    blockers: &mut Vec<String>,
) {
    let records = claims::load_records(manager).unwrap_or_default();
    let profiles = claims::load_profiles(manager).unwrap_or_default();
    let Some(selected) = profiles.iter().find(|item| item.name == profile) else {
        return;
    };
    for mod_id in &selected.enabled {
        let Some(record) = records.iter().find(|item| &item.id == mod_id) else {
            continue;
        };
        if record.files.is_empty() || record.prepared_path.is_empty() {
            continue;
        }
        if let Err(reason) = verify_record(record, metadata_fp) {
            blockers.push(format!(
                "{}: prepared output is stale ({reason}); run prepare",
                record.id
            ));
        }
    }
    blockers.sort();
    blockers.dedup();
}

/// Name the game asset behind each target, when the metadata can be read.
///
/// Best effort on purpose: a rotated key must cost a label, not the plan.
fn enrich_assets(metadata: Option<&crate::meta::Metadata>, view: &mut PlanView) {
    let Some(metadata) = metadata else {
        return;
    };
    for claim in &mut view.claims {
        let bundle = claim
            .target
            .rsplit('/')
            .next()
            .unwrap_or(&claim.target)
            .to_string();
        if let Ok(assets) = metadata.assets_in_bundle(&bundle) {
            claim.assets = Some(assets);
        }
    }
}

/// The Discover screen: the Global catalogue, never the website.
pub fn discover(
    page: u32,
    per_page: u32,
    query: &str,
    sort: &str,
) -> Result<Vec<crate::provider::CatalogEntry>, UiError> {
    crate::provider::browse(page, per_page, query, sort).map_err(UiError::Invalid)
}

/// Hard cap for a provider download.
pub const MAX_DOWNLOAD: u64 = 8 * 1024 * 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct InstallReport {
    pub id: String,
    pub name: String,
    pub version: String,
    pub targets: usize,
    pub unmapped: usize,
}

/// Open the metadata with the first key that actually works.
///
/// Order: the key the caller passed, the key in settings, the built-in snapshot.
/// Opening is the test, so a stale key is skipped instead of failing the whole
/// command — and the day all of them fail, the message says what to do.
pub fn open_metadata(
    manager: &Path,
    explicit: Option<&str>,
) -> Result<crate::meta::Metadata, UiError> {
    let settings = settings_get(manager).unwrap_or_else(|_| json!({}));
    let path = settings
        .get("meta_path")
        .and_then(|value| value.as_str())
        .map(std::path::PathBuf::from)
        // A fresh install may not have recorded a metadata path yet; the game
        // keeps `meta` beside `dat` under `Persistent`.
        .or_else(|| {
            settings
                .get("dat_path")
                .and_then(|value| value.as_str())
                .map(std::path::Path::new)
                .and_then(|dat| dat.parent())
                .map(|parent| parent.join("meta"))
        })
        .filter(|path| path.is_file())
        .ok_or_else(|| {
            UiError::Invalid(
                "the metadata database is not configured; detect the installation first"
                    .to_string(),
            )
        })?;

    let mut candidates: Vec<String> = Vec::new();
    for value in [
        explicit.map(str::to_string),
        settings
            .get("meta_key")
            .and_then(|value| value.as_str())
            .map(str::to_string),
        Some(crate::meta::DEFAULT_GLOBAL_KEY.to_string()),
    ]
    .into_iter()
    .flatten()
    {
        if !value.trim().is_empty() && !candidates.iter().any(|item| item == &value) {
            candidates.push(value);
        }
    }

    let mut last_error = String::new();
    for value in candidates {
        let key = crate::meta::MetadataKey::parse(&value)
            .map_err(|error| UiError::Invalid(error.to_string()))?;
        match crate::meta::Metadata::open(&path, &key) {
            Ok(metadata) => return Ok(metadata),
            Err(error) => last_error = error.to_string(),
        }
    }
    // Last resort: the key the project publishes. It is never trusted blindly —
    // it is used only if it opens the database, and then remembered in settings so
    // the next run works offline.
    if let Ok(Some(published)) = crate::provider::fetch_keys() {
        if let Ok(key) = crate::meta::MetadataKey::parse(&published) {
            if let Ok(metadata) = crate::meta::Metadata::open(&path, &key) {
                let _ = settings_set(manager, &json!({"meta_key": published}));
                return Ok(metadata);
            }
        }
    }

    Err(UiError::Invalid(format!(
        "could not open the metadata with the configured, built-in or published key ({last_error}). \
         If the game was updated, set the new key in Settings."
    )))
}

/// Download one submission, import it and prepare it, in one step.
///
/// Preparation opens the metadata with the first key that works, so the common
/// case needs no configuration at all.
pub fn install(
    manager: &Path,
    mod_id: i64,
    file_id: Option<i64>,
    key: Option<&str>,
) -> Result<InstallReport, UiError> {
    install_with(
        manager,
        mod_id,
        file_id,
        key,
        &mut |_| {},
        &AtomicBool::new(false),
    )
}

/// Same as `install`, reporting stages and honouring cancellation.
pub fn install_with(
    manager: &Path,
    mod_id: i64,
    file_id: Option<i64>,
    key: Option<&str>,
    on_stage: &mut dyn FnMut(Stage),
    cancel: &AtomicBool,
) -> Result<InstallReport, UiError> {
    let files = crate::provider::files(mod_id).map_err(UiError::Invalid)?;
    let entry = match file_id {
        Some(wanted) => files.iter().find(|file| file.id == wanted),
        None => files.first(),
    }
    .ok_or_else(|| UiError::Invalid(format!("submission {mod_id} has no matching file")))?;

    let safe_name = Path::new(&entry.name)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| format!("download-{mod_id}.bin"));
    let download = manager.join("cache").join("downloads").join(&safe_name);
    let total = entry.size.max(0) as u64;
    crate::provider::download_with(
        &entry.url,
        &download,
        MAX_DOWNLOAD,
        |received| on_stage(Stage::Downloading { received, total }),
        cancel,
    )
    .map_err(|error| {
        if cancel.load(Ordering::Relaxed) && error == "cancelled" {
            UiError::Invalid("cancelled".to_string())
        } else {
            UiError::Invalid(error)
        }
    })?;

    on_stage(Stage::Importing);
    let imported = match crate::import::import_archive(manager, &download, None) {
        Ok(imported) => imported,
        Err(crate::import::ImportError::AlreadyImported { id, .. }) => {
            // A previous attempt imported the version and failed later. Preparing
            // it is the useful answer; saying "already imported" would strand the
            // user with a mod that exists on disk and cannot be deployed.
            let records = claims::load_records(manager)?;
            let record = records
                .iter()
                .find(|record| record.id == id)
                .ok_or_else(|| {
                    UiError::Invalid(format!(
                        "{id} is already imported but missing from the registry"
                    ))
                })?;
            if !record.files.is_empty() && !record.prepared_path.is_empty() {
                return Err(UiError::Invalid(format!(
                    "{} is already installed",
                    record.id
                )));
            }
            crate::import::ImportedMod {
                id: record.id.clone(),
                name: record.name.clone(),
                version: record.version.clone(),
                source_path: PathBuf::from(&record.source_path),
            }
        }
        Err(error) => return Err(error.into()),
    };
    let metadata = open_metadata(manager, key)?;
    on_stage(Stage::Preparing);
    let prepared = crate::library::prepare_mod(manager, &metadata, &imported.id)?;

    // The archive was only transport: the sources are the copy that matters, and
    // keeping it makes `clean` look like it lies about orphaned bytes.
    let _ = fs::remove_file(&download);
    note_source(manager, &imported.id, mod_id, Some(entry.id))?;

    // A mod the user just installed is expected to be on. Leaving it off would
    // make the install look like it did nothing.
    let profile = ensure_default_profile(manager)?;
    let _ = set_enabled(manager, &profile, &imported.id, true);

    Ok(InstallReport {
        id: imported.id,
        name: imported.name,
        version: imported.version,
        targets: prepared.targets.len(),
        unmapped: prepared.unmapped.len(),
    })
}

/// Apply a profile. The caller is responsible for the game being closed.
pub fn apply(
    manager: &Path,
    dat: &Path,
    meta: &Path,
    profile: &str,
    region: &str,
) -> Result<ApplyReport, UiError> {
    let resolution = claims::resolve(manager, profile, region)?;
    Ok(apply_claims(manager, dat, meta, &resolution)?)
}

/// Put the game back to vanilla.
///
/// There is no second restore engine: an empty profile means every file the
/// manager recorded as its own is restored from its baseline, through the same
/// journal, locks and ownership check as an apply.
pub fn restore(manager: &Path, dat: &Path, meta: &Path) -> Result<ApplyReport, UiError> {
    let resolution = Resolution {
        profile: "vanilla".to_string(),
        ..Resolution::default()
    };
    Ok(apply_claims(manager, dat, meta, &resolution)?)
}

/// Remember that a mod came from the catalogue, so `info` and the Library do not
/// call it "local", and so a newer upload can be detected.
fn note_source(
    manager: &Path,
    mod_id: &str,
    submission: i64,
    file_id: Option<i64>,
) -> Result<(), UiError> {
    let path = manager.join("mods.json");
    let mut document: Value = serde_json::from_str(&read_text(&path)?)?;
    let Some(mods) = document.get_mut("mods").and_then(Value::as_array_mut) else {
        return Ok(());
    };
    let Some(entry) = mods
        .iter_mut()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(mod_id))
    else {
        return Ok(());
    };
    let Some(object) = entry.as_object_mut() else {
        return Ok(());
    };
    object.insert(
        "source".to_string(),
        json!({"provider": "gamebanana", "submission": submission, "file_id": file_id}),
    );
    atomic_write(&path, &serde_json::to_vec_pretty(&document)?)?;
    Ok(())
}

/// Remove a mod from the registry. The files stay in the library, like the
/// reference build: "remove" is a catalogue operation, not a deletion.
pub fn remove(manager: &Path, mod_id: &str) -> Result<(), UiError> {
    edit_registry(manager, mod_id, true)
}

fn edit_registry(manager: &Path, mod_id: &str, strict: bool) -> Result<(), UiError> {
    let path = manager.join("mods.json");
    let mut document: Value = serde_json::from_str(&read_text(&path)?)?;
    let mods = document
        .get_mut("mods")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| UiError::Invalid("mods.json has no mods array".to_string()))?;
    let before = mods.len();
    mods.retain(|item| item.get("id").and_then(Value::as_str) != Some(mod_id));
    if mods.len() == before {
        if strict {
            return Err(UiError::Invalid(format!("unknown mod: {mod_id}")));
        }
        return Ok(());
    }
    atomic_write(&path, &serde_json::to_vec_pretty(&document)?)?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct UsageEntry {
    pub id: String,
    pub sources_bytes: u64,
    pub prepared_bytes: u64,
    pub registered: bool,
}

/// What each mod costs on disk, and whether the registry still knows it.
pub fn usage(manager: &Path) -> Result<Vec<UsageEntry>, UiError> {
    let registered: Vec<String> = claims::load_records(manager)
        .map(|records| records.into_iter().map(|record| record.id).collect())
        .unwrap_or_default();

    let mut ids: Vec<String> = Vec::new();
    for kind in ["sources", "prepared"] {
        if let Ok(entries) = fs::read_dir(manager.join(kind)) {
            for entry in entries.filter_map(|entry| entry.ok()) {
                if entry.path().is_dir() {
                    let id = entry.file_name().to_string_lossy().into_owned();
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
            }
        }
    }
    ids.sort();

    Ok(ids
        .into_iter()
        .map(|id| UsageEntry {
            sources_bytes: directory_size(&manager.join("sources").join(&id)),
            prepared_bytes: directory_size(&manager.join("prepared").join(&id)),
            registered: registered.iter().any(|known| known == &id),
            id,
        })
        .collect())
}

/// Delete a mod's files and its registry entry. This is the action "Remove" in
/// most managers means; it is separate from the catalogue removal on purpose.
pub fn delete(manager: &Path, mod_id: &str) -> Result<u64, UiError> {
    let normalized = crate::safety::normalize_relative_path(mod_id)
        .map_err(|error| UiError::Invalid(error.to_string()))?;
    if normalized.contains('/') {
        return Err(UiError::Invalid(
            "mod id must be a single path component".to_string(),
        ));
    }
    let sources = manager.join("sources").join(&normalized);
    let prepared = manager.join("prepared").join(&normalized);
    let freed = directory_size(&sources) + directory_size(&prepared);
    let _ = fs::remove_dir_all(&sources);
    let _ = fs::remove_dir_all(&prepared);
    edit_registry(manager, &normalized, false)?;
    forget_from_profiles(manager, &normalized);
    Ok(freed)
}

/// A deleted mod must not stay enabled in a profile, or the next plan reports a
/// blocker for something the user already removed.
fn forget_from_profiles(manager: &Path, mod_id: &str) {
    let Ok(mut document) = profiles_document(manager) else {
        return;
    };
    let Some(profiles) = document.get_mut("profiles").and_then(Value::as_array_mut) else {
        return;
    };
    for profile in profiles.iter_mut() {
        let Some(list) = profile.get_mut("enabled").and_then(Value::as_array_mut) else {
            continue;
        };
        list.retain(|value| value.as_str() != Some(mod_id));
    }
    let _ = save_profiles(manager, &document);
}

/// Validate a mod package without touching the library or the game.
///
/// Imports into a throwaway manager, prepares against the real metadata, and
/// reports what the package would claim. This is the check a mod author runs
/// before publishing: it answers "does the game know these bundles, and what would
/// they overwrite".
pub fn check(manager: &Path, source: &Path) -> Result<Value, UiError> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let scratch = std::env::temp_dir().join(format!("umml-check-{}-{stamp}", std::process::id()));

    let outcome = (|| -> Result<Value, UiError> {
        if !source.exists() {
            return Err(UiError::Invalid(format!(
                "no such file or folder: {}",
                source.display()
            )));
        }
        let imported = if source.is_dir() {
            crate::import::import_folder(&scratch, source, None)?
        } else {
            crate::import::import_archive(&scratch, source, None)?
        };
        let metadata = open_metadata(manager, None)?;
        let prepared = crate::library::prepare_mod(&scratch, &metadata, &imported.id)?;

        let mut targets = Vec::new();
        for target in &prepared.targets {
            let bundle = target.rsplit('/').next().unwrap_or(target);
            let assets = metadata.assets_in_bundle(bundle).unwrap_or_default();
            targets.push(json!({"target": target, "assets": assets}));
        }

        Ok(json!({
            "id": imported.id,
            "name": imported.name,
            "version": imported.version,
            "targets": targets,
            "unmapped": prepared.unmapped,
            "not_bundles": prepared.not_bundles,
            "ready": !prepared.targets.is_empty(),
        }))
    })();

    let _ = fs::remove_dir_all(&scratch);
    outcome
}

/// One bundle, read the way preparation reads it: name, target, asset.
pub fn inspect(manager: &Path, path: &Path) -> Result<Value, UiError> {
    let bytes = fs::read(path)?;
    let name = crate::bundle::asset_bundle_name(&bytes)
        .map_err(|error| UiError::Invalid(error.to_string()))?
        .ok_or_else(|| UiError::Invalid("no AssetBundle object in this file".to_string()))?;

    let metadata = open_metadata(manager, None).ok();
    let (target, assets) = match &metadata {
        Some(metadata) => match metadata.entry(&name)? {
            Some(entry) => (
                Some(entry.target_path()),
                metadata.assets_in_bundle(&entry.bundle).unwrap_or_default(),
            ),
            None => (None, Vec::new()),
        },
        None => (None, Vec::new()),
    };

    Ok(json!({
        "bundle": name,
        "target": target,
        "assets": assets,
        "bytes": bytes.len(),
        "known": target.is_some(),
    }))
}

/// Download a cover image once into the manager cache and return its file name.
///
/// The window requests `umml://localhost/thumbs/<name>`, so the page never talks to
/// the internet: only the Rust side does, and only to the image host.
pub fn cache_thumbnail(manager: &Path, url: &str) -> Result<String, UiError> {
    use sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    hasher.update(url.as_bytes());
    let name = hasher
        .finalize()
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();

    let directory = manager.join("cache").join("thumbs");
    let path = directory.join(&name);
    if !path.is_file() {
        let bytes = crate::provider::thumbnail(url, 3 * 1024 * 1024).map_err(UiError::Invalid)?;
        if bytes.is_empty() {
            return Err(UiError::Invalid("the image came back empty".to_string()));
        }
        atomic_write(&path, &bytes)?;
    }
    Ok(name)
}

/// Everything known about one mod, as data so every surface can render it.
pub fn info(manager: &Path, mod_id: &str) -> Result<Value, UiError> {
    let records = claims::load_records(manager)?;
    let record = records
        .iter()
        .find(|record| record.id == mod_id)
        .ok_or_else(|| UiError::Invalid(format!("unknown mod: {mod_id}")))?;
    let profiles = claims::load_profiles(manager).unwrap_or_default();
    let enabled_in: Vec<String> = profiles
        .iter()
        .filter(|profile| profile.enabled.iter().any(|id| id == &record.id))
        .map(|profile| profile.name.clone())
        .collect();

    Ok(json!({
        "id": record.id,
        "name": record.name,
        "version": record.version,
        "regions": record.regions,
        "source": record.source.as_ref().map(|source| source.provider.clone()),
        "source_path": record.source_path,
        "prepared_path": record.prepared_path,
        "targets": record.files,
        "enabled_in": enabled_in,
    }))
}

/// Decode a mod's source bundles into prepared targets.
pub fn prepare(manager: &Path, mod_id: &str) -> Result<Value, UiError> {
    let metadata = open_metadata(manager, None)?;
    let report = crate::library::prepare_mod(manager, &metadata, mod_id)?;
    Ok(json!({
        "id": mod_id,
        "targets": report.targets,
        "unmapped": report.unmapped,
        "not_bundles": report.not_bundles,
    }))
}

/// Register and prepare mod folders that exist on disk but not in the registry.///
/// This is what makes "orphan" harmless: the data is recovered instead of being
/// offered up for deletion.
pub fn adopt(manager: &Path) -> Result<AdoptReport, UiError> {
    let adopted = crate::import::adopt_sources(manager)?;
    let metadata = open_metadata(manager, None).ok();
    let profile = ensure_default_profile(manager)?;

    let mut prepared = 0usize;
    let mut failed = Vec::new();
    for mod_ in &adopted {
        if let Some(metadata) = &metadata {
            match crate::library::prepare_mod(manager, metadata, &mod_.id) {
                Ok(report) => prepared += report.targets.len(),
                Err(error) => failed.push(format!("{}: {error}", mod_.id)),
            }
        }
        let _ = set_enabled(manager, &profile, &mod_.id, true);
    }

    Ok(AdoptReport {
        ids: adopted.iter().map(|mod_| mod_.id.clone()).collect(),
        prepared,
        failed,
        prepared_with: metadata.is_some(),
    })
}

#[derive(Debug, Serialize)]
pub struct AdoptReport {
    pub ids: Vec<String>,
    pub prepared: usize,
    pub failed: Vec<String>,
    /// False means the metadata could not be opened, so targets are still missing.
    pub prepared_with: bool,
}

/// Delete directories the registry no longer references, and clear the download
/// cache: those archives were transport, not library.
///
/// Adoption runs first, so a mod that is merely unregistered is recovered, not
/// deleted. A folder that still looks like a mod after adoption is left alone and
/// reported: an unreadable manifest is not a reason to destroy data.
pub fn clean_orphans(manager: &Path) -> Result<CleanReport, UiError> {
    let adopted = adopt(manager)?;
    let mut removed = 0usize;
    let mut freed = 0u64;
    let mut kept: Vec<String> = Vec::new();

    for entry in usage(manager)? {
        if entry.registered {
            continue;
        }
        let folder = manager.join("sources").join(&entry.id);
        if crate::import::looks_like_mod(&folder) {
            kept.push(entry.id);
            continue;
        }
        freed += delete(manager, &entry.id)?;
        removed += 1;
    }

    let downloads = manager.join("cache").join("downloads");
    if let Ok(entries) = fs::read_dir(&downloads) {
        for entry in entries.filter_map(|entry| entry.ok()) {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            if fs::remove_file(&path).is_ok() {
                freed = freed.saturating_add(size);
                removed += 1;
            }
        }
    }

    Ok(CleanReport {
        adopted,
        removed,
        freed,
        kept,
    })
}

#[derive(Debug, Serialize)]
pub struct CleanReport {
    pub adopted: AdoptReport,
    pub removed: usize,
    pub freed: u64,
    /// Folders that still look like mods but could not be registered.
    pub kept: Vec<String>,
}

/// Bytes sitting in the download cache, so a storage line is not a half-truth.
pub fn cache_bytes(manager: &Path) -> u64 {
    directory_size(&manager.join("cache").join("downloads"))
}

/// How many targets would change on the next apply: files whose digest differs
/// from what `active.json` recorded, plus recorded files nothing claims anymore.
///
/// This is the number the Apply button shows. Without it, a checkbox looks like it
/// already did something.
fn pending_changes(manager: &Path, records: &[claims::Record], enabled: &[String]) -> usize {
    let active = claims::read_active(manager).unwrap_or_default();
    let mut pending = 0usize;
    let mut claimed: Vec<&String> = Vec::new();

    for record in records {
        if !enabled.iter().any(|id| id == &record.id) {
            continue;
        }
        for (target, sha) in &record.files {
            claimed.push(target);
            let already = active
                .get(target)
                .map(|current| current.eq_ignore_ascii_case(sha))
                .unwrap_or(false);
            if !already {
                pending += 1;
            }
        }
    }
    for target in active.keys() {
        if !claimed.contains(&target) {
            // Enabled set no longer claims it: apply will restore it.
            pending += 1;
        }
    }
    pending
}

fn directory_size(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut pending = vec![path.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.filter_map(|entry| entry.ok()) {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.is_dir() {
                pending.push(entry.path());
            } else {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    total
}

/// Settings the interface owns: paths and, crucially, the metadata key.
pub fn settings_get(manager: &Path) -> Result<Value, UiError> {
    let path = manager.join("settings.json");
    if !path.is_file() {
        return Ok(json!({}));
    }
    Ok(serde_json::from_str(&read_text(&path)?)?)
}

pub fn settings_set(manager: &Path, patch: &Value) -> Result<Value, UiError> {
    let Some(patch) = patch.as_object() else {
        return Err(UiError::Invalid(
            "settings patch must be an object".to_string(),
        ));
    };
    let path = manager.join("settings.json");
    let mut current = settings_get(manager)?;
    let document = current
        .as_object_mut()
        .ok_or_else(|| UiError::Invalid("settings.json is not an object".to_string()))?;
    for (key, value) in patch {
        document.insert(key.clone(), value.clone());
    }
    atomic_write(&path, &serde_json::to_vec_pretty(&current)?)?;
    Ok(current)
}

impl From<serde_json::Error> for UiError {
    fn from(error: serde_json::Error) -> Self {
        Self::Invalid(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    struct Layout {
        root: std::path::PathBuf,
    }

    impl Layout {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("umml-ui-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("root");
            Self { root }
        }
    }

    impl Drop for Layout {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    /// Lay out a mod whose source, prepared artifact and receipt all match the
    /// current metadata bytes. Returns the source path, prepared path and the
    /// `files` map the registry record must carry.
    fn write_prepared_mod(
        layout: &Layout,
        id: &str,
        version: &str,
        metadata: &[u8],
    ) -> (std::path::PathBuf, std::path::PathBuf, Value) {
        let meta = layout.root.join("meta");
        fs::write(&meta, metadata).expect("metadata");
        fs::write(
            layout.root.join("settings.json"),
            json!({"meta_path": meta.to_string_lossy()}).to_string(),
        )
        .expect("settings");

        let source = layout.root.join("sources").join(id).join(version);
        fs::create_dir_all(&source).expect("source");
        fs::write(source.join("payload.bin"), b"source bytes").expect("source file");

        let prepared = layout.root.join("prepared").join(id).join(version);
        let artifact = prepared.join("dd").join("target");
        fs::create_dir_all(artifact.parent().expect("parent")).expect("prepared");
        fs::write(&artifact, b"prepared bytes").expect("artifact");
        let digest = crate::safety::sha256_file(&artifact).expect("digest");
        let files = json!({ "dd/target": digest.clone() });
        let map: std::collections::BTreeMap<String, String> =
            [("dd/target".to_string(), digest)].into_iter().collect();
        let receipt = crate::receipt::PreparedReceipt {
            schema: crate::receipt::SCHEMA,
            mod_id: id.to_string(),
            version: version.to_string(),
            source_sha256: crate::receipt::source_sha256(&source).expect("source digest"),
            metadata_fingerprint: crate::safety::sha256_file(&meta).expect("meta digest"),
            rule_revision: crate::receipt::PREPARE_REVISION,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            files: map,
        };
        crate::receipt::write(&prepared, &receipt).expect("receipt");
        (source, prepared, files)
    }

    #[test]
    fn a_recorded_dat_path_is_enough_to_say_the_game_is_configured() {
        let layout = Layout::new("recorded-dat");
        assert!(!recorded_dat_path(&layout.root), "no settings, no path");

        let dat = layout.root.join("dat");
        fs::write(&dat, b"x").expect("dat");
        fs::write(
            layout.root.join("settings.json"),
            json!({"dat_path": dat.to_string_lossy()}).to_string(),
        )
        .expect("settings");
        assert!(
            recorded_dat_path(&layout.root),
            "an existing recorded path counts"
        );

        fs::remove_file(&dat).expect("remove");
        assert!(
            !recorded_dat_path(&layout.root),
            "a path that no longer exists does not"
        );
    }

    #[test]
    fn clean_keeps_a_folder_that_looks_like_a_mod_but_cannot_be_adopted() {
        let layout = Layout::new("clean-keeps-unadoptable");
        fs::write(
            layout.root.join("mods.json"),
            json!({"version": 2, "mods": []}).to_string(),
        )
        .expect("mods");
        // A manifest at the id level, with no version folder: adopt cannot take it,
        // but it is still a mod folder and deleting it would destroy data.
        let dir = layout.root.join("sources").join("x");
        fs::create_dir_all(&dir).expect("sources");
        fs::write(dir.join("setting.json"), json!({"id": "x"}).to_string()).expect("manifest");
        fs::write(dir.join("payload.bin"), vec![5u8; 128]).expect("payload");

        let report = clean_orphans(&layout.root).expect("clean");

        assert_eq!(report.removed, 0, "nothing may be deleted");
        assert!(
            report.kept.contains(&"x".to_string()),
            "kept: {:?}",
            report.kept
        );
        assert!(dir.join("payload.bin").is_file());
    }

    #[test]
    fn restore_puts_the_baseline_back_and_clears_active() {
        let layout = Layout::new("restore");
        let dat = layout.root.join("dat");
        fs::create_dir_all(dat.join("dd")).expect("dat");
        let installed = dat.join("dd").join("x");
        fs::write(&installed, b"mod bytes").expect("mod");

        let baseline = layout.root.join("baseline").join("dd");
        fs::create_dir_all(&baseline).expect("baseline");
        fs::write(baseline.join("x"), b"vanilla bytes").expect("vanilla");

        let target = crate::target::TargetId::of_path(&dat).expect("target");
        fs::write(
            layout.root.join("baseline").join(".umml-target.json"),
            json!({"target_id": target.as_str()}).to_string(),
        )
        .expect("marker");
        let meta = layout.root.join("meta");
        fs::write(&meta, b"metadata").expect("meta");

        // A restore reads the digest sidecar written when the baseline was captured.
        let scope = crate::scope::DeploymentScope::current(&dat, &meta).expect("scope");
        let vanilla_sha = crate::safety::sha256_file(&baseline.join("x")).expect("hash");
        fs::write(
            baseline.join("x.umml-sha256"),
            json!({
                "version": 1,
                "sha256": vanilla_sha,
                "captured_at": "0",
                "target_id": scope.target().as_str(),
                "metadata_fingerprint": scope.metadata().as_str(),
            })
            .to_string(),
        )
        .expect("digest");

        let digest = crate::safety::sha256_file(&installed).expect("hash");
        fs::write(
            layout.root.join("active.json"),
            json!({"version": 2, "target_id": target.as_str(),
                   "files": {"dd/x": {"owner": "a", "sha256": digest}}})
            .to_string(),
        )
        .expect("active");

        let report = restore(&layout.root, &dat, &meta).expect("restore");
        assert_eq!(report.restored, 1);
        assert_eq!(fs::read(&installed).expect("read"), b"vanilla bytes");
        assert!(
            claims::read_active(&layout.root)
                .expect("active")
                .is_empty(),
            "the manager must own nothing after a restore"
        );
    }

    #[test]
    fn restore_does_nothing_when_the_game_is_vanilla() {
        let layout = Layout::new("restore-empty");
        let dat = layout.root.join("dat");
        fs::create_dir_all(&dat).expect("dat");
        let meta = layout.root.join("meta");
        fs::write(&meta, b"metadata").expect("meta");

        let report = restore(&layout.root, &dat, &meta).expect("restore");
        assert_eq!(report.restored, 0);
        assert_eq!(report.installed, 0);
    }

    #[test]
    fn inspect_reports_a_file_that_is_not_a_bundle() {
        let layout = Layout::new("inspect-not-bundle");
        let path = layout.root.join("bundle.bin");
        fs::write(&path, b"not a bundle").expect("bundle");
        let error = inspect(&layout.root, &path).expect_err("must refuse");
        assert!(
            error.to_string().to_lowercase().contains("bundle"),
            "{error}"
        );
    }

    #[test]
    fn check_without_metadata_fails_instead_of_claiming_success() {
        let layout = Layout::new("check-no-meta");
        let folder = layout.root.join("mod");
        fs::create_dir_all(&folder).expect("mod");
        fs::write(folder.join("setting.json"), br#"{"id":"m","version":"1"}"#).expect("manifest");
        fs::write(folder.join("a.bundle"), b"x").expect("bundle");
        // No settings, so the metadata cannot open: a validator must say so rather
        // than report zero targets as if the package were fine.
        assert!(check(&layout.root, &folder).is_err());
    }

    #[test]
    fn commit_update_switches_only_after_the_new_version_is_ready() {
        let layout = Layout::new("update");
        let sources = layout.root.join("sources").join("x").join("0");
        let prepared = layout.root.join("prepared").join("x").join("0");
        fs::create_dir_all(&sources).expect("sources");
        fs::create_dir_all(&prepared).expect("prepared");
        fs::write(sources.join("old.bundle"), b"old").expect("old");
        fs::write(prepared.join("G7"), b"old").expect("old target");
        fs::write(
            layout.root.join("mods.json"),
            json!({"version": 2, "mods": [{
                "id": "x", "name": "X", "version": "0",
                "regions": ["global"],
                "files": {"G7/a": "aa"},
                "prepared_path": prepared.to_string_lossy(),
            }]})
            .to_string(),
        )
        .expect("mods");
        fs::write(
            layout.root.join("profiles.json"),
            json!({"version": 2, "profiles": [{"name": "Default", "enabled": ["x"]}]}).to_string(),
        )
        .expect("profiles");

        let staged_sources = layout.root.join("cache/update-1/sources/x/0");
        let staged_prepared = layout.root.join("cache/update-1/prepared/x/0");
        fs::create_dir_all(&staged_sources).expect("staged sources");
        fs::create_dir_all(&staged_prepared).expect("staged prepared");
        fs::write(staged_sources.join("new.bundle"), b"new").expect("new");
        fs::write(staged_prepared.join("G7"), b"new").expect("new target");

        let report = commit_update(
            &layout.root,
            &StagedUpdate {
                id: "x".to_string(),
                name: "X".to_string(),
                version: "0".to_string(),
                files: [("G7/b".to_string(), "bb".to_string())]
                    .into_iter()
                    .collect(),
                sources: staged_sources,
                prepared: staged_prepared,
                submission: None,
                file_id: None,
            },
        )
        .expect("commit");

        assert_eq!(report.replaced_versions, vec!["0".to_string()]);
        let registry: Value =
            serde_json::from_str(&fs::read_to_string(layout.root.join("mods.json")).expect("read"))
                .expect("json");
        let mods = registry["mods"].as_array().expect("mods");
        assert_eq!(
            mods.len(),
            1,
            "an update replaces the record, it does not add one"
        );
        assert_eq!(mods[0]["files"]["G7/b"], json!("bb"));
        assert_eq!(
            mods[0]["regions"],
            json!(["global"]),
            "unknown fields survive"
        );
        assert!(
            !layout.root.join("sources").join("x").join("0").exists(),
            "old sources removed"
        );
        assert!(
            !layout.root.join("prepared").join("x").join("0").exists(),
            "old prepared removed"
        );

        let profiles: Value = serde_json::from_str(
            &fs::read_to_string(layout.root.join("profiles.json")).expect("read"),
        )
        .expect("json");
        assert_eq!(
            profiles["profiles"][0]["enabled"],
            json!(["x"]),
            "enabled state survives"
        );
    }

    #[test]
    fn a_broken_registry_stops_an_update_before_anything_moves() {
        let layout = Layout::new("update-broken");
        fs::write(layout.root.join("mods.json"), b"{ broken").expect("mods");
        let staged_sources = layout.root.join("cache/update-1/sources/x/0");
        let staged_prepared = layout.root.join("cache/update-1/prepared/x/0");
        fs::create_dir_all(&staged_sources).expect("staged sources");
        fs::create_dir_all(&staged_prepared).expect("staged prepared");

        let attempt = commit_update(
            &layout.root,
            &StagedUpdate {
                id: "x".to_string(),
                name: "X".to_string(),
                version: "0".to_string(),
                files: Default::default(),
                sources: staged_sources.clone(),
                prepared: staged_prepared.clone(),
                submission: None,
                file_id: None,
            },
        );
        assert!(attempt.is_err());
        assert!(
            staged_sources.exists(),
            "nothing may move when the registry is unreadable"
        );
        assert!(staged_prepared.exists());
    }

    #[test]
    fn pending_counts_what_apply_would_change() {
        let layout = Layout::new("pending");
        fs::write(
            layout.root.join("mods.json"),
            json!({"version": 2, "mods": [{"id": "a", "name": "A", "version": "1",
                "prepared_path": "x", "files": {"G7/x": "aa"}}]})
            .to_string(),
        )
        .expect("mods");
        fs::write(
            layout.root.join("profiles.json"),
            json!({"version": 2, "profiles": [{"name": "Default", "enabled": ["a"]}]}).to_string(),
        )
        .expect("profiles");

        let summary = library_summary(&layout.root, None).expect("summary");
        assert_eq!(summary.pending, 1, "a file not yet active is pending");

        // The game already holds that digest: nothing to do.
        fs::write(
            layout.root.join("active.json"),
            json!({"version": 2, "files": {"G7/x": {"sha256": "aa"}}}).to_string(),
        )
        .expect("active");
        assert_eq!(
            library_summary(&layout.root, None)
                .expect("summary")
                .pending,
            0
        );

        // Turning the mod off leaves an active file to restore.
        set_enabled(&layout.root, "Default", "a", false).expect("disable");
        assert_eq!(
            library_summary(&layout.root, None)
                .expect("summary")
                .pending,
            1
        );
    }

    #[test]
    fn two_mods_on_one_target_mark_both_rows() {
        let layout = Layout::new("conflict-rows");
        fs::write(
            layout.root.join("mods.json"),
            json!({"version": 2, "mods": [
                {"id": "a", "name": "A", "version": "1", "prepared_path": "x", "files": {"G7/same": "aa"}},
                {"id": "b", "name": "B", "version": "1", "prepared_path": "x", "files": {"G7/same": "bb"}},
                {"id": "c", "name": "C", "version": "1", "prepared_path": "x", "files": {"75/other": "cc"}}]})
            .to_string(),
        )
        .expect("mods");
        fs::write(
            layout.root.join("profiles.json"),
            json!({"version": 2, "profiles": [{"name": "Default", "enabled": ["a", "b", "c"]}]})
                .to_string(),
        )
        .expect("profiles");

        let summary = library_summary(&layout.root, None).expect("summary");
        let by_id = |id: &str| {
            summary
                .mods
                .iter()
                .find(|row| row.id == id)
                .expect("row")
                .conflict
        };
        assert!(
            by_id("a") && by_id("b"),
            "both sides of a conflict must be marked"
        );
        assert!(!by_id("c"), "an unrelated mod is not in conflict");
    }

    #[test]
    fn default_profile_falls_back_and_prefers_the_first() {
        let layout = Layout::new("default-profile");
        assert_eq!(default_profile(&layout.root), "Default");

        fs::write(
            layout.root.join("profiles.json"),
            json!({"version": 2, "profiles": [{"name": "Ranked", "enabled": []}, {"name": "Vanilla"}]})
                .to_string(),
        )
        .expect("profiles");
        assert_eq!(default_profile(&layout.root), "Ranked");
    }

    #[test]
    fn summarises_the_library() {
        let layout = Layout::new("summary");
        let (source, prepared, files) = write_prepared_mod(&layout, "a", "1", b"metadata-v1");
        let mods = json!({
            "version": 2,
            "mods": [
                {"id": "a", "name": "Ready", "version": "1",
                 "source_path": source.to_string_lossy(),
                 "prepared_path": prepared.to_string_lossy(),
                 "files": files},
                {"id": "b", "name": "Unprepared", "version": "2", "prepared_path": "", "files": {}}
            ]
        });
        let profiles = json!({"version": 2, "profiles": [{"name": "Default", "enabled": ["a"]}, {"name": "Vanilla"}]});
        fs::write(layout.root.join("mods.json"), mods.to_string()).expect("mods");
        fs::write(layout.root.join("profiles.json"), profiles.to_string()).expect("profiles");

        let summary = library_summary(&layout.root, None).expect("summary");
        assert_eq!(summary.profiles, vec!["Default", "Vanilla"]);
        assert_eq!(summary.profile, "Default");
        assert_eq!(summary.mods.len(), 2);
        assert_eq!(summary.mods[0].state, "ready");
        assert!(!summary.mods[0].stale);
        assert_eq!(summary.mods[1].state, "needs prepare");
        assert!(!summary.mods[1].stale);
        assert!(summary.mods[0].enabled, "Default enables a");
        assert!(!summary.mods[1].enabled, "Default does not enable b");

        // A different profile has its own selection.
        let vanilla = library_summary(&layout.root, Some("Vanilla")).expect("summary");
        assert!(vanilla.mods.iter().all(|row| !row.enabled));
    }

    #[test]
    fn a_prepared_mod_goes_stale_when_its_inputs_change() {
        let layout = Layout::new("stale");
        let (source, prepared, files) = write_prepared_mod(&layout, "a", "1", b"metadata-v1");
        fs::write(
            layout.root.join("mods.json"),
            json!({
                "version": 2,
                "mods": [{
                    "id": "a", "name": "A", "version": "1",
                    "source_path": source.to_string_lossy(),
                    "prepared_path": prepared.to_string_lossy(),
                    "files": files
                }]
            })
            .to_string(),
        )
        .expect("mods");
        fs::write(
            layout.root.join("profiles.json"),
            json!({"version": 2, "profiles": [{"name": "On", "enabled": ["a"]}]}).to_string(),
        )
        .expect("profiles");

        let summary = library_summary(&layout.root, None).expect("summary");
        assert_eq!(summary.mods[0].state, "ready");
        assert!(!summary.mods[0].stale);

        // A patch changes the metadata the package was prepared against.
        fs::write(layout.root.join("meta"), b"metadata-v2").expect("patch metadata");
        let summary = library_summary(&layout.root, None).expect("summary");
        assert_eq!(summary.mods[0].state, "needs prepare");
        assert!(summary.mods[0].stale);

        // Metadata back to the old bytes, but the source package changed.
        fs::write(layout.root.join("meta"), b"metadata-v1").expect("restore metadata");
        fs::write(source.join("payload.bin"), b"edited source").expect("edit source");
        let summary = library_summary(&layout.root, None).expect("summary");
        assert_eq!(summary.mods[0].state, "needs prepare");
        assert!(summary.mods[0].stale);

        let plan = plan(&layout.root, "On", "").expect("plan");
        assert!(
            plan.blockers
                .iter()
                .any(|item| item.contains("prepared output is stale")),
            "{:?}",
            plan.blockers
        );
    }

    #[test]
    fn toggles_a_mod_in_a_profile_and_creates_profiles() {
        let layout = Layout::new("toggle");
        fs::write(
            layout.root.join("mods.json"),
            json!({"version": 2, "mods": [{"id": "a", "name": "A", "version": "1"}]}).to_string(),
        )
        .expect("mods");
        fs::write(
            layout.root.join("profiles.json"),
            json!({"version": 2, "profiles": [{"name": "Default", "enabled": []}]}).to_string(),
        )
        .expect("profiles");

        assert!(set_enabled(&layout.root, "Default", "a", true).expect("enable"));
        let summary = library_summary(&layout.root, Some("Default")).expect("summary");
        assert!(summary.mods[0].enabled);

        assert!(!set_enabled(&layout.root, "Default", "a", false).expect("disable"));
        let summary = library_summary(&layout.root, Some("Default")).expect("summary");
        assert!(!summary.mods[0].enabled);

        assert!(set_enabled(&layout.root, "Nope", "a", true).is_err());
        assert!(set_enabled(&layout.root, "Default", "ghost", true).is_err());

        assert_eq!(
            create_profile(&layout.root, " Speed ").expect("create"),
            "Speed"
        );
        assert!(create_profile(&layout.root, "Speed").is_err());
        assert!(create_profile(&layout.root, "   ").is_err());
        let summary = library_summary(&layout.root, None).expect("summary");
        assert_eq!(summary.profiles, vec!["Default", "Speed"]);
    }

    #[test]
    fn deleting_a_mod_also_disables_it() {
        let layout = Layout::new("delete-disables");
        fs::write(
            layout.root.join("mods.json"),
            json!({"version": 2, "mods": [{"id": "a", "name": "A", "version": "1"}]}).to_string(),
        )
        .expect("mods");
        fs::write(
            layout.root.join("profiles.json"),
            json!({"version": 2, "profiles": [{"name": "Default", "enabled": ["a", "b"]}]})
                .to_string(),
        )
        .expect("profiles");

        delete(&layout.root, "a").expect("delete");

        let document: Value = serde_json::from_str(
            &fs::read_to_string(layout.root.join("profiles.json")).expect("read"),
        )
        .expect("json");
        assert_eq!(document["profiles"][0]["enabled"], json!(["b"]));
    }

    #[test]
    fn plans_a_profile() {
        let layout = Layout::new("plan");
        let (source, prepared, files) = write_prepared_mod(&layout, "a", "1", b"metadata-v1");
        let mods = json!({
            "version": 2,
            "mods": [{
                "id": "a", "name": "Ready", "version": "1",
                "source_path": source.to_string_lossy(),
                "prepared_path": prepared.to_string_lossy(),
                "files": files
            }]
        });
        let profiles = json!({"version": 2, "profiles": [{"name": "On", "enabled": ["a"]}]});
        fs::write(layout.root.join("mods.json"), mods.to_string()).expect("mods");
        fs::write(layout.root.join("profiles.json"), profiles.to_string()).expect("profiles");

        let plan = plan(&layout.root, "On", "").expect("plan");
        assert_eq!(plan.claims.len(), 1);
        assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
        assert_eq!(plan.claims[0].mod_id, "a");
    }

    #[test]
    fn removes_a_mod_from_the_registry_and_keeps_the_files() {
        let layout = Layout::new("remove");
        fs::write(
            layout.root.join("mods.json"),
            json!({"version": 2, "mods": [{"id": "a", "name": "A", "version": "1"}]}).to_string(),
        )
        .expect("mods");
        let source = layout.root.join("sources").join("a").join("1");
        fs::create_dir_all(&source).expect("sources");
        fs::write(source.join("payload.bin"), b"keep me").expect("payload");

        remove(&layout.root, "a").expect("remove");

        let registry: Value =
            serde_json::from_str(&fs::read_to_string(layout.root.join("mods.json")).expect("read"))
                .expect("json");
        assert_eq!(registry["mods"].as_array().map(Vec::len), Some(0));
        assert!(source.join("payload.bin").is_file(), "files must be kept");
        assert!(matches!(
            remove(&layout.root, "a"),
            Err(UiError::Invalid(_))
        ));
    }

    #[test]
    fn deletes_files_and_reports_the_freed_bytes() {
        let layout = Layout::new("delete");
        fs::write(
            layout.root.join("mods.json"),
            json!({"version": 2, "mods": [{"id": "a", "name": "A", "version": "1"}]}).to_string(),
        )
        .expect("mods");
        let sources = layout.root.join("sources").join("a").join("1");
        let prepared = layout.root.join("prepared").join("a").join("1");
        fs::create_dir_all(&sources).expect("sources");
        fs::create_dir_all(&prepared).expect("prepared");
        fs::write(sources.join("payload.bin"), vec![7u8; 1024]).expect("payload");
        fs::write(prepared.join("target.bin"), vec![9u8; 2048]).expect("target");

        let freed = delete(&layout.root, "a").expect("delete");
        assert_eq!(freed, 3072);
        assert!(!layout.root.join("sources").join("a").exists());
        assert!(!layout.root.join("prepared").join("a").exists());
        let registry: Value =
            serde_json::from_str(&fs::read_to_string(layout.root.join("mods.json")).expect("read"))
                .expect("json");
        assert_eq!(registry["mods"].as_array().map(Vec::len), Some(0));
    }

    #[test]
    fn adopts_an_unregistered_mod_instead_of_calling_it_an_orphan() {
        let layout = Layout::new("adopt");
        // A mod folder that exists on disk with no registry entry, which is what a
        // crashed import or a reference-build migration leaves behind.
        let version = layout.root.join("sources").join("a").join("1");
        fs::create_dir_all(&version).expect("sources");
        fs::write(
            version.join("setting.json"),
            json!({"id": "a", "name": "A", "version": "1"}).to_string(),
        )
        .expect("manifest");
        fs::write(version.join("payload.bin"), b"data").expect("payload");

        let report = adopt(&layout.root).expect("adopt");
        assert_eq!(report.ids, vec!["a".to_string()]);
        assert!(!report.prepared_with, "no metadata in this layout");

        let registry: Value =
            serde_json::from_str(&fs::read_to_string(layout.root.join("mods.json")).expect("read"))
                .expect("json");
        assert_eq!(registry["mods"][0]["id"], json!("a"));
        // Adopting twice must not duplicate.
        assert!(adopt(&layout.root).expect("adopt again").ids.is_empty());

        // Cleaning now keeps it: it is registered, so it is not an orphan.
        let clean = clean_orphans(&layout.root).expect("clean");
        assert_eq!(clean.removed, 0);
        assert!(version.join("payload.bin").is_file());
    }

    #[test]
    fn clean_keeps_a_mod_folder_it_cannot_register() {
        let layout = Layout::new("clean-keeps-mod");
        fs::write(
            layout.root.join("mods.json"),
            json!({"version": 2, "mods": []}).to_string(),
        )
        .expect("mods");
        // Manifest exists but the folder name has no version subfolder layout: the
        // registry cannot take it, and deleting it would destroy a real mod.
        let broken = layout.root.join("sources").join("b").join("1");
        fs::create_dir_all(&broken).expect("sources");
        fs::write(broken.join("setting.json"), json!({"id": "b"}).to_string()).expect("manifest");
        fs::write(broken.join("payload.bin"), vec![3u8; 256]).expect("payload");

        let report = clean_orphans(&layout.root).expect("clean");
        // Adoption succeeds here, so nothing is deleted and nothing is kept.
        assert_eq!(report.removed, 0);
        assert!(broken.join("payload.bin").is_file());
        assert!(report.kept.is_empty(), "adoption should have taken it");
    }
    #[test]
    fn cleans_orphans_and_keeps_registered_mods() {
        let layout = Layout::new("clean");
        fs::write(
            layout.root.join("mods.json"),
            json!({"version": 2, "mods": [{"id": "known", "name": "K", "version": "1"}]})
                .to_string(),
        )
        .expect("mods");
        for id in ["known", "orphan"] {
            let dir = layout.root.join("sources").join(id).join("1");
            fs::create_dir_all(&dir).expect("dir");
            fs::write(dir.join("payload.bin"), vec![1u8; 512]).expect("payload");
        }

        let (removed, freed) = {
            let report = clean_orphans(&layout.root).expect("clean");
            (report.removed, report.freed)
        };
        assert_eq!(removed, 1);
        assert_eq!(freed, 512);
        assert!(layout.root.join("sources").join("known").exists());
        assert!(!layout.root.join("sources").join("orphan").exists());
    }

    #[test]
    fn settings_round_trip_keeps_the_metadata_key_and_theme() {
        let layout = Layout::new("settings");
        settings_set(&layout.root, &json!({"theme": "system"})).expect("set");
        settings_set(&layout.root, &json!({"dat_path": "D:/dat"})).expect("set");
        settings_set(&layout.root, &json!({"meta_key": "abc"})).expect("set");

        let settings = settings_get(&layout.root).expect("get");
        assert_eq!(settings["dat_path"], json!("D:/dat"));
        assert_eq!(settings["meta_key"], json!("abc"));
        assert_eq!(settings["theme"], json!("system"));
    }

    #[test]
    fn recorded_game_path_wins_over_detection() {
        // A path the user set must not be overridden by an automatic guess, even when
        // detection would find something else on this machine.
        let layout = Layout::new("game-root");
        let game = layout.root.join("CustomGame");
        fs::create_dir_all(&game).expect("game dir");
        settings_set(&layout.root, &json!({"game_path": game.to_string_lossy()})).expect("set");
        assert_eq!(game_root(&layout.root), Some(game));
    }

    #[test]
    fn metadata_inside_check_ignores_case_and_separators() {
        assert!(starts_with_ignore_case(
            Path::new(r"d:\steamlibrary\game\Persistent\meta_decrypted.db"),
            Path::new(r"D:\SteamLibrary\game\Persistent")
        ));
        assert!(starts_with_ignore_case(
            Path::new("D:/SteamLibrary/game/Persistent/meta"),
            Path::new(r"d:\steamlibrary\game\persistent")
        ));
        assert!(!starts_with_ignore_case(
            Path::new(r"E:\other\Persistent\meta"),
            Path::new(r"D:\SteamLibrary\game\Persistent")
        ));
        assert!(!starts_with_ignore_case(
            Path::new(r"D:\SteamLibrary\game\PersistentX\meta"),
            Path::new(r"D:\SteamLibrary\game\Persistent")
        ));
    }
}
