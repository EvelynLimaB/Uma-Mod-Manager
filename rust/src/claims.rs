//! Reading an existing library and turning a profile into claims.
//!
//! This is the bridge that makes an in-game test possible before import and
//! preparation are ported: the library written by the reference build is read
//! as-is, and the Rust engine only has to install prepared bytes.

use crate::safety::normalize_relative_path;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct Registry {
    #[serde(default)]
    mods: Vec<Record>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Compatibility {
    #[serde(default)]
    pub metadata_fingerprint: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Record {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub regions: Vec<String>,
    #[serde(default)]
    pub prepared_path: String,
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    #[serde(default)]
    pub package_type: String,
    /// Optional declaration of the game version this package was built against.
    #[serde(default)]
    pub compatibility: Option<Compatibility>,
}

#[derive(Debug, Deserialize)]
struct ProfileRegistry {
    #[serde(default)]
    profiles: Vec<ProfileRecord>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProfileRecord {
    pub name: String,
    #[serde(default)]
    pub enabled: Vec<String>,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub installation_key: String,
}

#[derive(Debug, Clone)]
pub struct Claim {
    pub mod_id: String,
    pub mod_version: String,
    pub sha256: String,
    pub source: PathBuf,
    /// The game version the package declares it was built for, if any.
    pub declared_fingerprint: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Resolution {
    pub profile: String,
    /// Sorted by target path; last enabled mod wins.
    pub claims: BTreeMap<String, Claim>,
    pub blockers: Vec<String>,
}

impl Resolution {
    pub fn is_blocked(&self) -> bool {
        !self.blockers.is_empty()
    }
}

#[derive(Debug)]
pub enum LibraryError {
    Io(io::Error),
    Missing(PathBuf),
    Invalid { path: PathBuf, message: String },
    UnknownProfile(String),
}

impl fmt::Display for LibraryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Missing(path) => write!(formatter, "missing library file: {}", path.display()),
            Self::Invalid { path, message } => {
                write!(formatter, "invalid library file {}: {message}", path.display())
            }
            Self::UnknownProfile(name) => write!(formatter, "unknown profile: {name}"),
        }
    }
}

impl std::error::Error for LibraryError {}

impl From<io::Error> for LibraryError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub fn load_records(manager: &Path) -> Result<Vec<Record>, LibraryError> {
    let path = manager.join("mods.json");
    if !path.is_file() {
        return Err(LibraryError::Missing(path));
    }
    let text = crate::safety::read_text(&path)?;
    let registry: Registry = serde_json::from_str(&text).map_err(|error| LibraryError::Invalid {
        path: path.clone(),
        message: error.to_string(),
    })?;
    Ok(registry.mods)
}

pub fn load_profiles(manager: &Path) -> Result<Vec<ProfileRecord>, LibraryError> {
    let path = manager.join("profiles.json");
    if !path.is_file() {
        return Err(LibraryError::Missing(path));
    }
    let text = crate::safety::read_text(&path)?;
    let registry: ProfileRegistry =
        serde_json::from_str(&text).map_err(|error| LibraryError::Invalid {
            path: path.clone(),
            message: error.to_string(),
        })?;
    Ok(registry.profiles)
}

pub fn read_active(manager: &Path) -> Result<BTreeMap<String, String>, LibraryError> {
    let path = manager.join("active.json");
    if !path.is_file() {
        return Ok(BTreeMap::new());
    }
    let text = crate::safety::read_text(&path)?;
    let document: serde_json::Value = serde_json::from_str(&text).map_err(|error| {
        LibraryError::Invalid { path: path.clone(), message: error.to_string() }
    })?;
    let mut files = BTreeMap::new();
    if let Some(map) = document.get("files").and_then(|value| value.as_object()) {
        for (relative, entry) in map {
            let sha = entry.get("sha256").and_then(|value| value.as_str()).unwrap_or_default();
            files.insert(relative.clone(), sha.to_string());
        }
    }
    Ok(files)
}

/// Turn a profile into claims without touching the game.
pub fn resolve(manager: &Path, profile_name: &str, region: &str) -> Result<Resolution, LibraryError> {
    let records = load_records(manager)?;
    let profiles = load_profiles(manager)?;
    let profile = profiles
        .iter()
        .find(|item| item.name == profile_name)
        .ok_or_else(|| LibraryError::UnknownProfile(profile_name.to_string()))?;

    let target_region = if region.is_empty() { profile.region.clone() } else { region.to_string() };
    let mut resolution = Resolution { profile: profile.name.clone(), ..Resolution::default() };

    for mod_id in &profile.enabled {
        let Some(record) = records.iter().find(|item| &item.id == mod_id) else {
            resolution.blockers.push(format!("{mod_id}: not in the library"));
            continue;
        };
        if record.files.is_empty() {
            resolution.blockers.push(format!("{mod_id}: not prepared"));
            continue;
        }
        if record.prepared_path.is_empty() {
            resolution.blockers.push(format!("{mod_id}: prepared path is empty"));
            continue;
        }
        if !target_region.is_empty()
            && !record.regions.is_empty()
            && !record.regions.iter().any(|value| value.eq_ignore_ascii_case(&target_region))
        {
            resolution.blockers.push(format!(
                "{mod_id}: supports {}, not {target_region}",
                record.regions.join(", ")
            ));
            continue;
        }
        for (relative, sha) in &record.files {
            let normalized = match normalize_relative_path(relative) {
                Ok(value) => value,
                Err(error) => {
                    resolution.blockers.push(format!("{mod_id}: invalid path {relative:?}: {error}"));
                    continue;
                }
            };
            let declared = record
                .compatibility
                .as_ref()
                .map(|item| item.metadata_fingerprint.trim().to_lowercase())
                .filter(|value| !value.is_empty());
            resolution.claims.insert(
                normalized.clone(),
                Claim {
                    mod_id: record.id.clone(),
                    mod_version: record.version.clone(),
                    sha256: sha.to_lowercase(),
                    source: PathBuf::from(&record.prepared_path).join(&normalized),
                    declared_fingerprint: declared,
                },
            );
        }
    }

    resolution.blockers.sort();
    resolution.blockers.dedup();
    Ok(resolution)
}
