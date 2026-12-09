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
use std::io;
use std::path::{Path, PathBuf};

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
    pub state: String,
}

#[derive(Debug, Serialize)]
pub struct LibrarySummary {
    pub profiles: Vec<String>,
    pub mods: Vec<ModRow>,
}

/// What the Library screen shows: profiles and every imported mod with its state.
pub fn library_summary(manager: &Path) -> Result<LibrarySummary, UiError> {
    let records = claims::load_records(manager)?;
    let profiles = claims::load_profiles(manager)?;

    let mods = records
        .iter()
        .map(|record| ModRow {
            id: record.id.clone(),
            name: record.name.clone(),
            version: record.version.clone(),
            source: record
                .source
                .as_ref()
                .map(|source| source.provider.clone())
                .filter(|provider| !provider.is_empty())
                .unwrap_or_else(|| "local".to_string()),
            state: if record.files.is_empty() || record.prepared_path.is_empty() {
                "needs prepare".to_string()
            } else {
                "ready".to_string()
            },
        })
        .collect();

    Ok(LibrarySummary {
        profiles: profiles.into_iter().map(|profile| profile.name).collect(),
        mods,
    })
}

#[derive(Debug, Serialize)]
pub struct ClaimView {
    pub target: String,
    pub mod_id: String,
    pub version: String,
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
                })
                .collect(),
            blockers: resolution.blockers,
        }
    }
}

/// The Conflicts screen: what would be installed, and what blocks it.
pub fn plan(manager: &Path, profile: &str, region: &str) -> Result<PlanView, UiError> {
    Ok(claims::resolve(manager, profile, region)?.into())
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
pub fn open_metadata(manager: &Path, explicit: Option<&str>) -> Result<crate::meta::Metadata, UiError> {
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
                "the metadata database is not configured; detect the installation first".to_string(),
            )
        })?;

    let mut candidates: Vec<String> = Vec::new();
    for value in [
        explicit.map(str::to_string),
        settings.get("meta_key").and_then(|value| value.as_str()).map(str::to_string),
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
    crate::provider::download(&entry.url, &download, MAX_DOWNLOAD).map_err(UiError::Invalid)?;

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
                .ok_or_else(|| UiError::Invalid(format!("{id} is already imported but missing from the registry")))?;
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
    let prepared = crate::library::prepare_mod(manager, &metadata, &imported.id)?;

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

/// Remove a mod from the registry. The files stay in the library, like the
/// reference build: "remove" is a catalogue operation, not a deletion.
pub fn remove(manager: &Path, mod_id: &str) -> Result<(), UiError> {
    let path = manager.join("mods.json");
    let mut document: Value = serde_json::from_str(&read_text(&path)?)?;
    let mods = document
        .get_mut("mods")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| UiError::Invalid("mods.json has no mods array".to_string()))?;
    let before = mods.len();
    mods.retain(|item| item.get("id").and_then(Value::as_str) != Some(mod_id));
    if mods.len() == before {
        return Err(UiError::Invalid(format!("unknown mod: {mod_id}")));
    }
    atomic_write(&path, &serde_json::to_vec_pretty(&document)?)?;
    Ok(())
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
        return Err(UiError::Invalid("settings patch must be an object".to_string()));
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

    #[test]
    fn summarises_the_library() {
        let layout = Layout::new("summary");
        let mods = json!({
            "version": 2,
            "mods": [
                {"id": "a", "name": "Ready", "version": "1", "prepared_path": "C:/x", "files": {"dd/a": "aa"}},
                {"id": "b", "name": "Unprepared", "version": "2", "prepared_path": "", "files": {}}
            ]
        });
        let profiles = json!({"version": 2, "profiles": [{"name": "Default"}, {"name": "Vanilla"}]});
        fs::write(layout.root.join("mods.json"), mods.to_string()).expect("mods");
        fs::write(layout.root.join("profiles.json"), profiles.to_string()).expect("profiles");

        let summary = library_summary(&layout.root).expect("summary");
        assert_eq!(summary.profiles, vec!["Default", "Vanilla"]);
        assert_eq!(summary.mods.len(), 2);
        assert_eq!(summary.mods[0].state, "ready");
        assert_eq!(summary.mods[1].state, "needs prepare");
    }

    #[test]
    fn plans_a_profile() {
        let layout = Layout::new("plan");
        let mods = json!({
            "version": 2,
            "mods": [{"id": "a", "name": "Ready", "version": "1", "prepared_path": "C:/x",
                      "files": {"dd/a": "79d9cd726d03ccab8bbcf7ad591f69fcf99c8895e834a82d1153615e950d0511"}}]
        });
        let profiles = json!({"version": 2, "profiles": [{"name": "On", "enabled": ["a"]}]});
        fs::write(layout.root.join("mods.json"), mods.to_string()).expect("mods");
        fs::write(layout.root.join("profiles.json"), profiles.to_string()).expect("profiles");

        let plan = plan(&layout.root, "On", "").expect("plan");
        assert_eq!(plan.claims.len(), 1);
        assert!(plan.blockers.is_empty());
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
        assert!(matches!(remove(&layout.root, "a"), Err(UiError::Invalid(_))));
    }

    #[test]
    fn settings_round_trip_keeps_the_metadata_key() {
        let layout = Layout::new("settings");
        settings_set(&layout.root, &json!({"dat_path": "D:/dat"})).expect("set");
        settings_set(&layout.root, &json!({"meta_key": "abc"})).expect("set");

        let settings = settings_get(&layout.root).expect("get");
        assert_eq!(settings["dat_path"], json!("D:/dat"));
        assert_eq!(settings["meta_key"], json!("abc"));
    }
}
