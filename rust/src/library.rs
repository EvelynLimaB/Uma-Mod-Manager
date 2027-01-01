//! Preparing an imported mod: decode its source bundles into the prepared cache
//! and record the target hashes in the library.
//!
//! This is what makes the Rust build self-sufficient: after `import` and
//! `prepare`, a profile can be resolved and applied without the Python build.

use crate::bundle::BundleError;
use crate::meta::Metadata;
use crate::prepare::{decode_bundle, write_prepared, PrepareError};
use crate::safety::atomic_write;
use serde_json::{json, Map, Value};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct PrepareReport {
    /// Target paths written to the prepared cache.
    pub targets: Vec<String>,
    /// Bundle names that this game version's metadata does not know.
    pub unmapped: Vec<String>,
    /// Files that are not UnityFS bundles (readme, images, loose assets).
    pub not_bundles: Vec<String>,
}

#[derive(Debug)]
pub enum LibraryError {
    Io(io::Error),
    Prepare(PrepareError),
    MissingLibrary(PathBuf),
    UnknownMod(String),
    /// A UABE installer package could not be prepared.
    Emip(String),
    /// No source file produced a target; the mod cannot be deployed.
    NothingPrepared {
        unmapped: usize,
        not_bundles: usize,
    },
}

impl fmt::Display for LibraryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Prepare(error) => write!(formatter, "{error}"),
            Self::MissingLibrary(path) => {
                write!(formatter, "missing library file: {}", path.display())
            }
            Self::UnknownMod(id) => write!(formatter, "unknown mod: {id}"),
            Self::Emip(detail) => write!(formatter, "installer package: {detail}"),
            Self::NothingPrepared { unmapped, not_bundles } => write!(
                formatter,
                "no compatible assets: {unmapped} bundle(s) are not in this game version's metadata and {not_bundles} file(s) are not UnityFS bundles"
            ),
        }
    }
}

impl std::error::Error for LibraryError {}

impl From<io::Error> for LibraryError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<PrepareError> for LibraryError {
    fn from(error: PrepareError) -> Self {
        Self::Prepare(error)
    }
}

impl From<serde_json::Error> for LibraryError {
    fn from(error: serde_json::Error) -> Self {
        Self::Io(io::Error::new(io::ErrorKind::InvalidData, error))
    }
}

/// Decode every source bundle of `mod_id` into `prepared/<id>/<version>/` and
/// record `prepared_path` and `files` in the registry.
pub fn prepare_mod(
    manager: &Path,
    metadata: &Metadata,
    mod_id: &str,
) -> Result<PrepareReport, LibraryError> {
    let registry_path = manager.join("mods.json");
    if !registry_path.is_file() {
        return Err(LibraryError::MissingLibrary(registry_path));
    }
    let mut registry: Value = serde_json::from_str(&crate::safety::read_text(&registry_path)?)?;

    let (source_path, version) = {
        let records = registry
            .get_mut("mods")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| LibraryError::MissingLibrary(registry_path.clone()))?;
        let record = records
            .iter_mut()
            .find(|item| item.get("id").and_then(Value::as_str) == Some(mod_id))
            .ok_or_else(|| LibraryError::UnknownMod(mod_id.to_string()))?;
        let source = record
            .get("source_path")
            .and_then(Value::as_str)
            .ok_or_else(|| LibraryError::UnknownMod(mod_id.to_string()))?
            .to_string();
        let version = record
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("0")
            .to_string();
        (PathBuf::from(source), version)
    };

    let prepared_root = manager.join("prepared").join(mod_id).join(&version);
    let mut report = PrepareReport::default();
    let mut files = Map::new();

    for file in walk(&source_path)? {
        let bytes = fs::read(&file)?;
        if let Ok(package) = crate::emip::parse(&bytes) {
            prepare_emip(manager, &package, &prepared_root, &mut files, &mut report)?;
            continue;
        }
        match decode_bundle(&file, metadata) {
            Ok(prepared) => {
                write_prepared(&prepared, &prepared_root)?;
                files.insert(prepared.target.clone(), Value::String(prepared.sha256));
                report.targets.push(prepared.target);
            }
            Err(PrepareError::Bundle(BundleError::NotABundle)) => {
                report.not_bundles.push(
                    file.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                );
            }
            // An unreadable bundle is skipped and reported, like the reference
            // build does with its "missing" counter: one bad file must not fail a
            // whole install. If nothing at all prepares, that is still an error.
            Err(PrepareError::Bundle(_)) => {
                report.not_bundles.push(
                    file.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                );
            }
            Err(PrepareError::Unmapped(name)) => report.unmapped.push(name),
            Err(error) => return Err(error.into()),
        }
    }

    if files.is_empty() {
        return Err(LibraryError::NothingPrepared {
            unmapped: report.unmapped.len(),
            not_bundles: report.not_bundles.len(),
        });
    }

    // The receipt names the inputs that produced these bytes. It is written
    // before the registry entry points at them, so a record never claims a
    // prepared output with no proof of what it was derived from.
    let receipt_files: std::collections::BTreeMap<String, String> = files
        .iter()
        .filter_map(|(target, sha)| {
            sha.as_str()
                .map(|value| (target.clone(), value.to_string()))
        })
        .collect();
    let receipt = crate::receipt::PreparedReceipt {
        schema: crate::receipt::SCHEMA,
        mod_id: mod_id.to_string(),
        version: version.clone(),
        source_sha256: crate::receipt::source_sha256(&source_path)?,
        metadata_fingerprint: metadata.fingerprint().to_string(),
        rule_revision: crate::receipt::PREPARE_REVISION,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        files: receipt_files,
    };
    crate::receipt::write(&prepared_root, &receipt)?;

    let records = registry
        .get_mut("mods")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| LibraryError::MissingLibrary(registry_path.clone()))?;
    if let Some(record) = records
        .iter_mut()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(mod_id))
    {
        record["prepared_path"] = json!(prepared_root.to_string_lossy());
        record["files"] = Value::Object(files);
    }
    atomic_write(&registry_path, &serde_json::to_vec_pretty(&registry)?)?;

    report.targets.sort();
    Ok(report)
}

/// Prepare a UABE Mod Installer package.
///
/// Every asset entry names a Unity serialized file in the game, and each replacer
/// replaces one object inside it. The prepared artifact is the whole patched file, so
/// the normal apply/baseline/restore path writes and undoes it like any other target,
/// under the key `@root/<path from the game root>`.
fn prepare_emip(
    manager: &Path,
    package: &crate::emip::Package,
    prepared_root: &Path,
    files: &mut Map<String, Value>,
    report: &mut PrepareReport,
) -> Result<(), LibraryError> {
    let root = game_root(manager).ok_or_else(|| {
        LibraryError::Emip("the game folder is not set in settings.json".to_string())
    })?;
    for asset in &package.assets {
        let relative = asset
            .path
            .trim_start_matches(".\\")
            .trim_start_matches("./");
        let relative = crate::safety::normalize_relative_path(relative)
            .map_err(|error| LibraryError::Emip(format!("{}: {error}", asset.path)))?;
        let live = crate::safety::path_under(&root, &relative)
            .map_err(|error| LibraryError::Emip(format!("{relative}: {error}")))?;
        let mut bytes = fs::read(&live).map_err(|error| {
            LibraryError::Emip(format!("cannot read {}: {error}", live.display()))
        })?;
        for replacer in &asset.replacers {
            match replacer {
                crate::emip::Replacer::ReplaceObject {
                    path_id,
                    class_id,
                    bytes: new_bytes,
                } => {
                    crate::unity_assets::replace_object(&mut bytes, *path_id, *class_id, new_bytes)
                        .map_err(|error| LibraryError::Emip(format!("{relative}: {error}")))?;
                }
            }
        }
        let target = format!("@root/{relative}");
        let prepared = crate::prepare::PreparedBundle {
            asset_name: package.name.clone(),
            target: target.clone(),
            bundle_key: 0,
            sha256: sha256_hex(&bytes),
            bytes,
        };
        write_prepared(&prepared, prepared_root)?;
        files.insert(target.clone(), Value::String(prepared.sha256));
        report.targets.push(target);
    }
    Ok(())
}

/// The game root: recorded `dat_path` first, then an automatic search.
fn game_root(manager: &Path) -> Option<PathBuf> {
    let recorded = fs::read_to_string(manager.join("settings.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value.get("dat_path")?.as_str().map(str::to_string))
        .and_then(|dat| {
            let dat = PathBuf::from(dat);
            let root = dat.parent()?.parent()?.parent()?.to_path_buf();
            root.is_dir().then_some(root)
        });
    recorded.or_else(|| crate::install_detect::find().map(|found| found.game))
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn walk(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.filter_map(|entry| entry.ok()) {
            let path = entry.path();
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.is_dir() {
                pending.push(path);
            } else if metadata.is_file() {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::MetadataKey;

    /// Integration: prepares the real mod into a temporary library and compares
    /// the bytes with the reference cache. Skipped unless configured.
    #[test]
    fn prepares_a_real_mod_into_a_temporary_library() {
        let (Ok(source), Ok(expected), Ok(meta_path), Ok(key)) = (
            std::env::var("UMML_PREPARE_SOURCE"),
            std::env::var("UMML_PREPARE_EXPECTED"),
            std::env::var("UMML_REAL_META"),
            std::env::var("UMML_REAL_META_KEY"),
        ) else {
            return;
        };
        let key = MetadataKey::parse(&key).expect("key");
        let metadata = Metadata::open(Path::new(&meta_path), &key).expect("metadata");

        let source_dir = Path::new(&source)
            .parent()
            .expect("source has a parent")
            .to_path_buf();

        let root = std::env::temp_dir().join(format!("umml-prepare-real-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("root");
        let registry = json!({
            "version": 2,
            "mods": [{
                "id": "m",
                "name": "m",
                "version": "1",
                "regions": ["global"],
                "source_path": source_dir.to_string_lossy(),
            }]
        });
        fs::write(root.join("mods.json"), registry.to_string()).expect("registry");

        let report = prepare_mod(&root, &metadata, "m").expect("prepare");
        assert_eq!(
            report.targets.len(),
            4,
            "all four bundles map in this version"
        );

        let produced = root.join("prepared/m/1/3G/3GKR4DTP2DFQK44UMBAYGQYEZHSTBSTI");
        let expected_bytes = fs::read(&expected).expect("expected bytes");
        assert_eq!(fs::read(&produced).expect("produced"), expected_bytes);

        let updated: Value =
            serde_json::from_str(&fs::read_to_string(root.join("mods.json")).expect("registry"))
                .expect("json");
        assert_eq!(
            updated["mods"][0]["files"]["3G/3GKR4DTP2DFQK44UMBAYGQYEZHSTBSTI"]
                .as_str()
                .map(str::len),
            Some(64)
        );

        let files: std::collections::BTreeMap<String, String> = updated["mods"][0]["files"]
            .as_object()
            .expect("files")
            .iter()
            .map(|(target, sha)| {
                (
                    target.clone(),
                    sha.as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        let receipt = crate::receipt::read(&root.join("prepared/m/1")).expect("receipt");
        assert!(
            crate::receipt::is_current(
                &receipt,
                "m",
                "1",
                &crate::receipt::source_sha256(&source_dir).expect("source digest"),
                metadata.fingerprint(),
                &files,
            ),
            "the receipt must describe the inputs that produced the prepared files"
        );

        let _ = fs::remove_dir_all(&root);
    }
}
