//! Reading an existing library and turning a profile into claims.
//!
//! This is the bridge that makes an in-game test possible before import and
//! preparation are ported: the library written by the reference build is read
//! as-is, and the Rust engine only has to install prepared bytes.

use crate::safety::normalize_relative_path;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;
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
pub struct SourceSpec {
    #[serde(default)]
    pub provider: String,
    /// Catalogue submission this version came from, when it came from one.
    #[serde(default)]
    pub submission: Option<i64>,
    /// The file that was downloaded for it, so a newer upload is detectable.
    #[serde(default)]
    pub file_id: Option<i64>,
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
    #[serde(default)]
    pub source_path: String,
    #[serde(default)]
    pub source: Option<SourceSpec>,
    /// Optional declaration of the game version this package was built against.
    #[serde(default)]
    pub compatibility: Option<Compatibility>,
    /// Creator-declared variant groups. This build records them only to know that
    /// a profile selection cannot be honoured yet.
    #[serde(default)]
    pub option_groups: BTreeMap<String, serde_json::Value>,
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
    /// Per-mod selections. Empty means "use the package default".
    #[serde(default)]
    pub options: BTreeMap<String, serde_json::Value>,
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
    /// Sorted by target path. Two mods claiming one target is a blocker, never a
    /// silent winner.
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
                write!(
                    formatter,
                    "invalid library file {}: {message}",
                    path.display()
                )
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
    let registry: Registry =
        serde_json::from_str(&text).map_err(|error| LibraryError::Invalid {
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
    let document: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| LibraryError::Invalid {
            path: path.clone(),
            message: error.to_string(),
        })?;
    let mut files = BTreeMap::new();
    if let Some(map) = document.get("files").and_then(|value| value.as_object()) {
        for (relative, entry) in map {
            let sha = entry
                .get("sha256")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            files.insert(relative.clone(), sha.to_string());
        }
    }
    Ok(files)
}

/// Turn a profile into claims without touching the game.
pub fn resolve(
    manager: &Path,
    profile_name: &str,
    region: &str,
) -> Result<Resolution, LibraryError> {
    let records = load_records(manager)?;
    let profiles = load_profiles(manager)?;
    let profile = profiles
        .iter()
        .find(|item| item.name == profile_name)
        .ok_or_else(|| LibraryError::UnknownProfile(profile_name.to_string()))?;

    let target_region = if region.is_empty() {
        profile.region.clone()
    } else {
        region.to_string()
    };
    let mut resolution = Resolution {
        profile: profile.name.clone(),
        ..Resolution::default()
    };
    // Target keys compared case-insensitively: Windows writes `G7/X` and `g7/x` to
    // the same file, so two claims that differ only in case are one claim.
    let mut owners: BTreeMap<String, (String, String)> = BTreeMap::new();

    for mod_id in &profile.enabled {
        let Some(record) = records.iter().find(|item| &item.id == mod_id) else {
            resolution
                .blockers
                .push(format!("{mod_id}: not in the library"));
            continue;
        };
        if record.files.is_empty() {
            resolution.blockers.push(format!("{mod_id}: not prepared"));
            continue;
        }
        // Variant groups are not resolved by this build. Applying the default set
        // when the profile asked for something else would be silently wrong, so a
        // selection is a blocker. No selection means "default", which `files`
        // already represents.
        if !record.option_groups.is_empty() {
            let selects = profile
                .options
                .get(mod_id)
                .and_then(|value| value.as_object())
                .map(|value| !value.is_empty())
                .unwrap_or(false);
            if selects {
                resolution.blockers.push(format!(
                    "{mod_id}: the profile selects option groups, which this build cannot resolve yet; use the default selection or the reference build"
                ));
                continue;
            }
        }
        if record.prepared_path.is_empty() {
            resolution
                .blockers
                .push(format!("{mod_id}: prepared path is empty"));
            continue;
        }
        if !target_region.is_empty()
            && !record.regions.is_empty()
            && !record
                .regions
                .iter()
                .any(|value| value.eq_ignore_ascii_case(&target_region))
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
                    resolution
                        .blockers
                        .push(format!("{mod_id}: invalid path {relative:?}: {error}"));
                    continue;
                }
            };
            let declared = record
                .compatibility
                .as_ref()
                .map(|item| item.metadata_fingerprint.trim().to_lowercase())
                .filter(|value| !value.is_empty());
            let folded = normalized.to_lowercase();
            if let Some((previous_target, previous_mod)) = owners.get(&folded) {
                // Two mods editing one asset is a decision, not an order to
                // resolve by luck. Refuse and name both sides.
                if previous_mod != &record.id {
                    resolution.blockers.push(format!(
                        "{normalized}: claimed by both {previous_mod} and {}",
                        record.id
                    ));
                } else if previous_target != &normalized {
                    resolution.blockers.push(format!(
                        "{normalized}: claimed twice in different case ({previous_target} and {normalized})"
                    ));
                }
                continue;
            }
            owners.insert(folded, (normalized.clone(), record.id.clone()));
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use std::path::PathBuf;

    struct Layout {
        root: PathBuf,
    }

    impl Layout {
        fn new(name: &str, selected: serde_json::Value) -> Self {
            let root =
                std::env::temp_dir().join(format!("umml-claims-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("root");
            let mods = json!({
                "version": 2,
                "mods": [{
                    "id": "m1",
                    "name": "Configurable",
                    "version": "1",
                    "regions": ["global"],
                    "prepared_path": root.join("prepared").to_string_lossy(),
                    "files": {"dd/a": "79d9cd726d03ccab8bbcf7ad591f69fcf99c8895e834a82d1153615e950d0511"},
                    "option_groups": {"color": {"kind": "single"}}
                }]
            });
            let profiles = json!({
                "version": 2,
                "profiles": [{
                    "name": "On",
                    "enabled": ["m1"],
                    "region": "global",
                    "options": {"m1": selected}
                }]
            });
            fs::write(root.join("mods.json"), mods.to_string()).expect("mods");
            fs::write(root.join("profiles.json"), profiles.to_string()).expect("profiles");
            Self { root }
        }
    }

    impl Drop for Layout {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn a_declared_fingerprint_survives_resolution() {
        let root = std::env::temp_dir().join(format!("umml-claims-fp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("root");
        fs::write(
            root.join("mods.json"),
            json!({"version": 2, "mods": [
                {"id": "a", "name": "A", "version": "1", "prepared_path": "x",
                 "files": {"G7/x": "aa"},
                 "compatibility": {"metadata_fingerprint": "  ABC  "}},
                {"id": "b", "name": "B", "version": "1", "prepared_path": "x",
                 "files": {"75/y": "bb"},
                 "compatibility": {"metadata_fingerprint": "   "}}]})
            .to_string(),
        )
        .expect("mods");
        fs::write(
            root.join("profiles.json"),
            json!({"version": 2, "profiles": [{"name": "Default", "enabled": ["a", "b"]}]})
                .to_string(),
        )
        .expect("profiles");

        let resolution = resolve(&root, "Default", "").expect("resolve");
        assert_eq!(
            resolution.profile, "Default",
            "the plan must name its profile"
        );
        assert_eq!(
            resolution.claims["G7/x"].declared_fingerprint.as_deref(),
            Some("abc"),
            "a declared fingerprint must survive, trimmed and lowercased"
        );
        assert_eq!(
            resolution.claims["75/y"].declared_fingerprint, None,
            "a blank fingerprint is not a fingerprint"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn every_library_error_says_something() {
        let variants = [
            LibraryError::Missing(PathBuf::from("mods.json")),
            LibraryError::UnknownProfile("Nope".to_string()),
            LibraryError::Invalid {
                path: PathBuf::from("profiles.json"),
                message: "not json".to_string(),
            },
        ];
        for variant in variants {
            let text = variant.to_string();
            assert!(!text.trim().is_empty(), "{variant:?} has no message");
        }
    }

    #[test]
    fn the_default_selection_is_allowed() {
        let layout = Layout::new("default", json!({}));
        let resolution = resolve(&layout.root, "On", "").expect("resolve");
        assert!(!resolution.is_blocked(), "{:?}", resolution.blockers);
        assert_eq!(resolution.claims.len(), 1);
    }

    #[test]
    fn a_profile_selection_is_refused_rather_than_silently_defaulted() {
        let layout = Layout::new("selected", json!({"color": "red"}));
        let resolution = resolve(&layout.root, "On", "").expect("resolve");
        assert!(resolution.is_blocked());
        assert!(
            resolution.blockers[0].contains("cannot resolve"),
            "{}",
            resolution.blockers[0]
        );
        assert!(
            resolution.claims.is_empty(),
            "no claim may survive a blocker"
        );
    }
}
