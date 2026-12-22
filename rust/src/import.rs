//! Importing a mod into the immutable library.
//!
//! A folder or an archive becomes `sources/<id>/<version>/`. Import never
//! mutates the game and never overwrites an existing version: the library is the
//! place where history is kept, so a repeated import is refused rather than
//! silently replaced.

use crate::safety::{atomic_write, normalize_relative_path, path_under, read_text, SafetyError};
use serde_json::{json, Value};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Hard caps mirrored from the reference build.
pub const MAX_ENTRIES: usize = 20_000;
pub const MAX_BYTES: u64 = 8 * 1024 * 1024 * 1024;

/// The limits an import runs under.
///
/// Passed in rather than read from the constants so a test can exercise the cap
/// without creating twenty thousand files: the check is the behaviour, the number
/// is policy.
#[derive(Debug, Clone, Copy)]
pub struct Caps {
    pub entries: usize,
    pub bytes: u64,
}

impl Default for Caps {
    fn default() -> Self {
        Self {
            entries: MAX_ENTRIES,
            bytes: MAX_BYTES,
        }
    }
}

const MANIFEST_NAMES: [&str; 2] = ["umml-mod.json", "setting.json"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedMod {
    pub id: String,
    pub name: String,
    pub version: String,
    pub source_path: PathBuf,
}

#[derive(Debug)]
pub enum ImportError {
    Io(io::Error),
    Safety(SafetyError),
    /// The folder does not look like a mod (no manifest and no single mod root).
    NotAMod(String),
    /// The manifest has no usable id.
    MissingId(PathBuf),
    /// This exact id and version already exists in the library.
    AlreadyImported {
        id: String,
        version: String,
    },
    TooManyEntries(usize),
    TooLarge(u64),
    UnsupportedArchive(String),
    Archive(String),
}

impl fmt::Display for ImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Safety(error) => write!(formatter, "{error}"),
            Self::NotAMod(detail) => write!(formatter, "not a mod: {detail}"),
            Self::MissingId(path) => {
                write!(formatter, "the manifest has no id: {}", path.display())
            }
            Self::AlreadyImported { id, version } => write!(
                formatter,
                "{id} version {version} is already in the library; imports are immutable"
            ),
            Self::TooManyEntries(count) => {
                write!(
                    formatter,
                    "the mod has {count} entries, above the {MAX_ENTRIES} limit"
                )
            }
            Self::TooLarge(bytes) => {
                write!(
                    formatter,
                    "the mod is {bytes} bytes, above the {MAX_BYTES} limit"
                )
            }
            Self::UnsupportedArchive(extension) => {
                write!(formatter, "unsupported archive type: {extension}")
            }
            Self::Archive(detail) => write!(formatter, "could not read the archive: {detail}"),
        }
    }
}

impl std::error::Error for ImportError {}

impl From<io::Error> for ImportError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for ImportError {
    fn from(error: serde_json::Error) -> Self {
        Self::Io(io::Error::new(io::ErrorKind::InvalidData, error))
    }
}

impl From<SafetyError> for ImportError {
    fn from(error: SafetyError) -> Self {
        Self::Safety(error)
    }
}

/// Import a folder, which must be a mod root or contain exactly one.
pub fn import_folder(
    manager: &Path,
    folder: &Path,
    id_override: Option<&str>,
) -> Result<ImportedMod, ImportError> {
    import_folder_with(manager, folder, id_override, Caps::default())
}

pub fn import_folder_with(
    manager: &Path,
    folder: &Path,
    id_override: Option<&str>,
    caps: Caps,
) -> Result<ImportedMod, ImportError> {
    let root = find_mod_root(folder)?;
    let manifest_path = manifest_in(&root);
    let manifest: Value = match &manifest_path {
        Some(path) => serde_json::from_slice(&fs::read(path)?)?,
        None => match emip_in(&root) {
            // A UABE Mod Installer package carries its own name; there is no manifest
            // file inside. Synthesise one so the package registers like any other mod.
            Some((_, package)) => json!({
                "id": sanitize_id(&package.name),
                "name": package.name,
                "version": "1",
            }),
            None => {
                return Err(ImportError::NotAMod(format!(
                    "no manifest in {}",
                    root.display()
                )))
            }
        },
    };

    let declared = id_override
        .map(str::to_string)
        .or_else(|| {
            manifest
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        // Legacy UMML packages carry `setting.json` without an id; the folder name
        // is the id there, which is what the reference build does too.
        .or_else(|| {
            root.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .filter(|name| !name.starts_with("import-"))
        })
        .unwrap_or_default();
    let id = sanitize_id(&declared);
    if id.is_empty() {
        return Err(ImportError::MissingId(
            manifest_path.unwrap_or_else(|| root.join("umml-mod.json")),
        ));
    }
    let name = manifest
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(&id)
        .to_string();
    let version = manifest
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("0")
        .to_string();

    let destination = manager.join("sources").join(&id).join(&version);
    if destination.exists() {
        return Err(ImportError::AlreadyImported {
            id: id.clone(),
            version: version.clone(),
        });
    }
    fs::create_dir_all(&destination)?;
    copy_tree(&root, &destination, caps)?;
    if manifest_path.is_none() {
        // The installer package has no manifest inside; write the synthesised one so
        // the folder stays self-describing after a re-adopt.
        fs::write(
            destination.join("umml-mod.json"),
            serde_json::to_vec_pretty(&manifest)?,
        )?;
    }

    let imported = ImportedMod {
        id,
        name,
        version,
        source_path: destination,
    };
    register(manager, &imported)?;
    Ok(imported)
}

/// Add the imported version to the registry. The reference build does the same,
/// and without it the mod exists on disk but cannot be resolved.
fn register(manager: &Path, imported: &ImportedMod) -> Result<(), ImportError> {
    let path = manager.join("mods.json");
    let mut document: Value = if path.is_file() {
        serde_json::from_str(&read_text(&path)?)?
    } else {
        json!({"version": 2, "mods": []})
    };

    let mods = document
        .get_mut("mods")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| ImportError::MissingId(path.clone()))?;
    if mods
        .iter()
        .any(|item| item.get("id").and_then(Value::as_str) == Some(imported.id.as_str()))
    {
        return Ok(());
    }
    mods.push(json!({
        "id": imported.id,
        "name": imported.name,
        "version": imported.version,
        "regions": [],
        "source_path": imported.source_path.to_string_lossy(),
        "prepared_path": "",
        "files": {},
    }));
    atomic_write(&path, &serde_json::to_vec_pretty(&document)?)?;
    Ok(())
}

/// Import a zip or 7z archive by extracting it and importing the result.
/// Whether a folder holds a mod manifest at its top or one level down.
pub fn looks_like_mod(folder: &Path) -> bool {
    if manifest_in(folder).is_some() {
        return true;
    }
    let Ok(entries) = fs::read_dir(folder) else {
        return false;
    };
    entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .any(|path| path.is_dir() && manifest_in(&path).is_some())
}

/// Register mod folders that already exist in `sources` but are missing from the
/// registry: after a crash, or after a migration from the reference build.
///
/// Nothing is copied. The newest version folder with a manifest wins. This is the
/// difference between "orphan" and "lost": the data is still the mod.
pub fn adopt_sources(manager: &Path) -> Result<Vec<ImportedMod>, ImportError> {
    let sources = manager.join("sources");
    let mut adopted = Vec::new();
    let Ok(entries) = fs::read_dir(&sources) else {
        return Ok(adopted);
    };

    let mut ids: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    ids.sort();

    for id in ids {
        if is_registered(manager, &id)? {
            continue;
        }
        let base = sources.join(&id);
        let Ok(versions) = fs::read_dir(&base) else {
            continue;
        };
        let mut folders: Vec<PathBuf> = versions
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && manifest_in(path).is_some())
            .collect();
        folders.sort();
        let Some(root) = folders.pop() else {
            continue;
        };

        let manifest_path = manifest_in(&root).expect("checked just above");
        let manifest: Value = serde_json::from_slice(&fs::read(&manifest_path)?)?;
        let name = manifest
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&id)
            .to_string();
        let version = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "0".to_string());

        let imported = ImportedMod {
            id,
            name,
            version,
            source_path: root,
        };
        register(manager, &imported)?;
        adopted.push(imported);
    }

    Ok(adopted)
}

fn is_registered(manager: &Path, id: &str) -> Result<bool, ImportError> {
    let path = manager.join("mods.json");
    if !path.is_file() {
        return Ok(false);
    }
    let text = crate::safety::read_text(&path)?;
    let document: Value = serde_json::from_str(&text)?;
    Ok(document
        .get("mods")
        .and_then(Value::as_array)
        .map(|mods| {
            mods.iter()
                .any(|item| item.get("id").and_then(Value::as_str) == Some(id))
        })
        .unwrap_or(false))
}

pub fn import_archive(
    manager: &Path,
    archive: &Path,
    id_override: Option<&str>,
) -> Result<ImportedMod, ImportError> {
    import_archive_with(manager, archive, id_override, Caps::default())
}

pub fn import_archive_with(
    manager: &Path,
    archive: &Path,
    id_override: Option<&str>,
    caps: Caps,
) -> Result<ImportedMod, ImportError> {
    let extension = archive
        .extension()
        .map(|value| value.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    let staging = manager.join("cache").join(format!("import-{}", stamp()));
    fs::create_dir_all(&staging)?;
    let result = (|| {
        match extension.as_str() {
            "zip" => extract_zip(archive, &staging, caps)?,
            "7z" => extract_sevenz(archive, &staging, caps)?,
            other => return Err(ImportError::UnsupportedArchive(other.to_string())),
        }
        import_folder_with(manager, &staging, id_override, caps)
    })();
    let _ = fs::remove_dir_all(&staging);
    result
}

/// 7z extraction under the same caps as zip, and confined to the staging folder.
///
/// The crate applies no limits and does not promise path sanitation, so both are
/// enforced here, before it writes: a bomb costs a refused import, not a full disk.
fn extract_sevenz(archive: &Path, destination: &Path, caps: Caps) -> Result<(), ImportError> {
    let file = fs::File::open(archive)?;
    let mut entries = 0usize;
    let mut total = 0u64;
    let mut failure: Option<ImportError> = None;

    let result =
        sevenz_rust::decompress_with_extract_fn(file, destination, |entry, _reader, path| {
            if failure.is_some() {
                return Ok(false);
            }
            entries += 1;
            total = total.saturating_add(entry.size());
            if entries > caps.entries {
                failure = Some(ImportError::TooManyEntries(entries));
                return Ok(false);
            }
            if total > caps.bytes {
                failure = Some(ImportError::TooLarge(total));
                return Ok(false);
            }
            if !path.starts_with(destination) {
                failure = Some(ImportError::Archive(format!(
                    "unsafe path in archive: {}",
                    path.display()
                )));
                return Ok(false);
            }
            Ok(true)
        });

    if let Some(error) = failure {
        return Err(error);
    }
    result.map_err(|error| ImportError::Archive(error.to_string()))
}

fn extract_zip(archive: &Path, destination: &Path, caps: Caps) -> Result<(), ImportError> {
    let file = fs::File::open(archive)?;
    let mut zip =
        zip::ZipArchive::new(file).map_err(|error| ImportError::Archive(error.to_string()))?;
    let mut entries = 0usize;
    let mut total = 0u64;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|error| ImportError::Archive(error.to_string()))?;
        // `enclosed_name` refuses `..` and absolute paths.
        let name = entry.enclosed_name().ok_or_else(|| {
            ImportError::Archive(format!("unsafe path in archive: {}", entry.name()))
        })?;
        let relative = name.to_string_lossy().replace('\\', "/");
        let relative = match normalize_relative_path(&relative) {
            Ok(value) => value,
            Err(_) => continue, // directory entry such as "assets/"
        };
        let target = path_under(destination, &relative)?;
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        entries += 1;
        total = total.saturating_add(entry.size());
        if entries > caps.entries {
            return Err(ImportError::TooManyEntries(entries));
        }
        if total > caps.bytes {
            return Err(ImportError::TooLarge(total));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut output = fs::File::create(&target)?;
        io::copy(&mut entry, &mut output)?;
    }
    Ok(())
}

/// Copy a mod tree, refusing links and special files.
fn copy_tree(source: &Path, destination: &Path, caps: Caps) -> Result<(), ImportError> {
    let mut entries = 0usize;
    let mut total = 0u64;
    copy_directory(source, destination, &mut entries, &mut total, caps)
}

fn copy_directory(
    source: &Path,
    destination: &Path,
    entries: &mut usize,
    total: &mut u64,
    caps: Caps,
) -> Result<(), ImportError> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let metadata = entry.metadata()?;
        let kind = metadata.file_type();
        if kind.is_symlink() {
            return Err(ImportError::NotAMod(format!(
                "symbolic link refused: {}",
                entry.path().display()
            )));
        }
        let target = destination.join(entry.file_name());
        if kind.is_dir() {
            fs::create_dir_all(&target)?;
            copy_directory(&entry.path(), &target, entries, total, caps)?;
            continue;
        }
        if !kind.is_file() {
            return Err(ImportError::NotAMod(format!(
                "special file refused: {}",
                entry.path().display()
            )));
        }
        *entries += 1;
        *total = total.saturating_add(metadata.len());
        if *entries > caps.entries {
            return Err(ImportError::TooManyEntries(*entries));
        }
        if *total > caps.bytes {
            return Err(ImportError::TooLarge(*total));
        }
        fs::copy(entry.path(), &target)?;
    }
    Ok(())
}

fn manifest_in(root: &Path) -> Option<PathBuf> {
    MANIFEST_NAMES
        .iter()
        .map(|name| root.join(name))
        .find(|path| path.is_file())
}

/// A UABE Mod Installer package: the only file is an `.exe` with an EMIP package
/// appended to it.
fn emip_in(root: &Path) -> Option<(PathBuf, crate::emip::Package)> {
    let mut files: Vec<PathBuf> = fs::read_dir(root)
        .ok()?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect();
    files.sort();
    if files.len() != 1 {
        return None;
    }
    let path = files.remove(0);
    let is_exe = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("exe"))
        .unwrap_or(false);
    if !is_exe {
        return None;
    }
    let bytes = fs::read(&path).ok()?;
    crate::emip::parse(&bytes)
        .ok()
        .map(|package| (path, package))
}

/// A mod root is a folder with a manifest, or a folder with exactly one child
/// folder that has one (archives usually wrap the mod in a directory).
///
/// The failure names what is inside instead of an extraction directory the user
/// can never find: the folder is deleted as soon as the import fails.
fn find_mod_root(folder: &Path) -> Result<PathBuf, ImportError> {
    if manifest_in(folder).is_some() {
        return Ok(folder.to_path_buf());
    }
    let children: Vec<PathBuf> = fs::read_dir(folder)?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    if children.len() == 1 && manifest_in(&children[0]).is_some() {
        return Ok(children[0].clone());
    }

    let mut names: Vec<String> = fs::read_dir(folder)?
        .filter_map(|entry| entry.ok())
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_dir() {
                format!("{name}/")
            } else {
                name
            }
        })
        .collect();
    names.sort();
    let shown: Vec<String> = names.iter().take(8).cloned().collect();
    let extra = if names.len() > shown.len() {
        format!(" and {} more", names.len() - shown.len())
    } else {
        String::new()
    };

    if names.len() == 1 && names[0].to_ascii_lowercase().ends_with(".exe") {
        // A UABE Mod Installer package is a single .exe with an EMIP package appended.
        // It is not a UMML folder, but its object replacements can be applied, so the
        // folder is a mod root.
        if emip_in(folder).is_some() {
            return Ok(folder.to_path_buf());
        }
        if let Ok(bytes) = fs::read(folder.join(&names[0])) {
            if let Err(crate::emip::EmipError::Unsupported(detail)) = crate::emip::parse(&bytes) {
                return Err(ImportError::NotAMod(format!(
                    "`{}` is a UABE installer with content this build cannot apply: {detail}",
                    names[0]
                )));
            }
        }
    }

    let installer = names.len() == 1 && names[0].to_ascii_lowercase().ends_with(".exe");
    Err(ImportError::NotAMod(if names.is_empty() {
        "the package is empty".to_string()
    } else if installer {
        format!(
            "`{}` is a Windows installer, not a mod folder — a mod is a folder with setting.json",
            names[0]
        )
    } else {
        format!(
            "no setting.json at the top nor in a single subfolder; the package contains: {}{extra}",
            shown.join(", ")
        )
    }))
}

/// Lowercase, filesystem-safe id; the reference build does the same.
pub fn sanitize_id(value: &str) -> String {
    let mut cleaned = String::with_capacity(value.len());
    for character in value.trim().to_lowercase().chars() {
        if character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-') {
            cleaned.push(character);
        } else {
            cleaned.push('-');
        }
    }
    let trimmed = cleaned.trim_matches(|character| character == '-' || character == '.');
    let id: String = trimmed.chars().take(96).collect();
    if id.is_empty() {
        return id;
    }
    // Windows treats these as devices in any directory: `sources\con\x` is not a
    // folder. The prefix keeps the id stable across re-imports.
    if is_reserved_device(&id) {
        return format!("mod-{id}");
    }
    id
}

/// Names Windows refuses as a file or directory, case-insensitively.
fn is_reserved_device(name: &str) -> bool {
    const RESERVED: [&str; 22] = [
        "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
        "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
    ];
    RESERVED
        .iter()
        .any(|reserved| name.eq_ignore_ascii_case(reserved))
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
    use std::io::Write;

    struct Layout {
        root: PathBuf,
        manager: PathBuf,
    }

    impl Layout {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("umml-import-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let manager = root.join("manager");
            fs::create_dir_all(&manager).expect("manager");
            Self { root, manager }
        }

        fn write(&self, relative: &str, payload: &[u8]) -> PathBuf {
            let path = self.root.join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("parent");
            }
            fs::write(&path, payload).expect("write");
            path
        }
    }

    impl Drop for Layout {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn imports_a_folder_into_an_immutable_version() {
        let layout = Layout::new("folder");
        layout.write(
            "mod/umml-mod.json",
            br#"{"id":"Dad Rudolf","name":"Dad Rudolf","version":"1.0.0"}"#,
        );
        layout.write("mod/assets/one.bundle", b"payload");

        let imported =
            import_folder(&layout.manager, &layout.root.join("mod"), None).expect("import");
        assert_eq!(imported.id, "dad-rudolf");
        assert_eq!(imported.name, "Dad Rudolf");
        assert_eq!(imported.version, "1.0.0");
        assert!(imported.source_path.join("assets/one.bundle").is_file());

        let again = import_folder(&layout.manager, &layout.root.join("mod"), None);
        assert!(matches!(again, Err(ImportError::AlreadyImported { .. })));
    }

    #[test]
    fn finds_a_single_nested_mod_root() {
        let layout = Layout::new("nested");
        layout.write("wrap/mod/setting.json", br#"{"id":"nested","version":"2"}"#);
        layout.write("wrap/mod/assets/a.bundle", b"x");

        let imported =
            import_folder(&layout.manager, &layout.root.join("wrap"), None).expect("import");
        assert_eq!(imported.id, "nested");
        assert_eq!(imported.version, "2");
    }

    #[test]
    fn the_caps_are_what_the_reference_build_uses() {
        // A policy, not an implementation detail: raising it silently would let an
        // archive fill the disk.
        assert_eq!(MAX_ENTRIES, 20_000);
        assert_eq!(MAX_BYTES, 8 * 1024 * 1024 * 1024);
    }

    #[test]
    fn a_staging_folder_name_is_never_a_mod_id() {
        let layout = Layout::new("staging-name");
        // The archive extractor stages into `import-<stamp>`; a package with no id
        // inside must not be named after that temporary folder.
        layout.write("import-123456/setting.json", br#"{"version":"1"}"#);
        layout.write("import-123456/a.bundle", b"x");

        let result = import_folder(&layout.manager, &layout.root.join("import-123456"), None);
        assert!(
            matches!(result, Err(ImportError::MissingId(_))),
            "an archive folder name became a mod id: {result:?}"
        );
    }

    #[test]
    fn a_second_version_does_not_duplicate_the_registry_entry() {
        let layout = Layout::new("two-versions");
        layout.write("one/setting.json", br#"{"id":"m","version":"1"}"#);
        layout.write("one/a.bundle", b"x");
        layout.write("two/setting.json", br#"{"id":"m","version":"2"}"#);
        layout.write("two/a.bundle", b"y");

        import_folder(&layout.manager, &layout.root.join("one"), None).expect("first");
        import_folder(&layout.manager, &layout.root.join("two"), None).expect("second");

        let registry: Value = serde_json::from_str(
            &fs::read_to_string(layout.manager.join("mods.json")).expect("read"),
        )
        .expect("json");
        assert_eq!(
            registry["mods"].as_array().map(Vec::len),
            Some(1),
            "the registry must hold one entry per mod id, not per version"
        );
    }

    #[test]
    fn a_single_file_that_is_not_an_exe_is_not_called_an_installer() {
        let layout = Layout::new("single-txt");
        layout.write("pkg/readme.txt", b"hello");
        let error =
            import_folder(&layout.manager, &layout.root.join("pkg"), None).expect_err("not a mod");
        let message = error.to_string();
        assert!(!message.contains("installer"), "wrong diagnosis: {message}");
        assert!(
            message.contains("readme.txt"),
            "must name what it found: {message}"
        );
    }

    #[test]
    fn the_entry_cap_stops_a_folder_copy() {
        let layout = Layout::new("copy-entry-cap");
        for index in 0..3 {
            layout.write(&format!("mod/f{index}.bin"), b"x");
        }
        layout.write("mod/setting.json", br#"{"id":"cap","version":"1"}"#);

        let result = import_folder_with(
            &layout.manager,
            &layout.root.join("mod"),
            None,
            Caps {
                entries: 2,
                bytes: u64::MAX,
            },
        );
        assert!(
            matches!(result, Err(ImportError::TooManyEntries(_))),
            "{result:?}"
        );
    }

    #[test]
    fn the_byte_cap_stops_a_folder_copy() {
        let layout = Layout::new("copy-byte-cap");
        layout.write("mod/setting.json", br#"{"id":"cap","version":"1"}"#);
        layout.write("mod/big.bin", &[7u8; 200]);

        let result = import_folder_with(
            &layout.manager,
            &layout.root.join("mod"),
            None,
            Caps {
                entries: 100,
                bytes: 10,
            },
        );
        assert!(
            matches!(result, Err(ImportError::TooLarge(_))),
            "{result:?}"
        );
    }

    #[test]
    fn the_entry_cap_stops_an_archive_while_extracting() {
        let layout = Layout::new("zip-entry-cap");
        let archive = layout.root.join("three.zip");
        {
            let file = fs::File::create(&archive).expect("zip");
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            for index in 0..3 {
                zip.start_file(format!("f{index}.bin"), options)
                    .expect("entry");
            }
            zip.finish().expect("finish");
        }

        let result = import_archive_with(
            &layout.manager,
            &archive,
            None,
            Caps {
                entries: 2,
                bytes: u64::MAX,
            },
        );
        assert!(
            matches!(result, Err(ImportError::TooManyEntries(_))),
            "{result:?}"
        );
    }

    #[test]
    fn the_byte_cap_stops_an_archive_by_declared_size() {
        let layout = Layout::new("zip-byte-cap");
        let archive = layout.root.join("big.zip");
        {
            let file = fs::File::create(&archive).expect("zip");
            let mut zip = zip::ZipWriter::new(file);
            zip.start_file("big.bin", zip::write::SimpleFileOptions::default())
                .expect("entry");
            use std::io::Write;
            zip.write_all(&[3u8; 200]).expect("write");
            zip.finish().expect("finish");
        }

        let result = import_archive_with(
            &layout.manager,
            &archive,
            None,
            Caps {
                entries: 100,
                bytes: 10,
            },
        );
        assert!(
            matches!(result, Err(ImportError::TooLarge(_))),
            "{result:?}"
        );
    }

    #[test]
    fn a_folder_exactly_at_the_entry_cap_is_allowed() {
        let layout = Layout::new("copy-at-cap");
        layout.write("mod/setting.json", br#"{"id":"cap","version":"1"}"#);
        layout.write("mod/a.bundle", b"x");

        // Two files, cap of two: the boundary must be inclusive.
        let result = import_folder_with(
            &layout.manager,
            &layout.root.join("mod"),
            None,
            Caps {
                entries: 2,
                bytes: u64::MAX,
            },
        );
        assert!(
            result.is_ok(),
            "an import exactly at the cap was refused: {result:?}"
        );
    }

    #[test]
    fn an_archive_exactly_at_both_caps_is_allowed() {
        let layout = Layout::new("zip-at-cap");
        let manifest = br#"{"id":"cap","version":"1"}"#;
        let payload = vec![9u8; 100];
        let archive = layout.root.join("at-cap.zip");
        {
            let file = fs::File::create(&archive).expect("zip");
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("setting.json", options).expect("manifest");
            use std::io::Write;
            zip.write_all(manifest).expect("write");
            zip.start_file("a.bundle", options).expect("payload");
            zip.write_all(&payload).expect("write");
            zip.finish().expect("finish");
        }

        let exact = Caps {
            entries: 2,
            bytes: (manifest.len() + payload.len()) as u64,
        };
        let result = import_archive_with(&layout.manager, &archive, None, exact);
        assert!(
            result.is_ok(),
            "an archive exactly at the caps was refused: {result:?}"
        );
    }

    #[test]
    fn refuses_an_installer_and_says_so() {
        let layout = Layout::new("installer");
        layout.write("mod/umpd darkmode v1.1.exe", b"MZ");

        let error = import_folder(&layout.manager, &layout.root.join("mod"), None)
            .expect_err("an installer is not a mod");
        let message = error.to_string();
        assert!(message.contains("Windows installer"), "{message}");
        assert!(
            !message.contains("import-"),
            "must not name the temporary folder: {message}"
        );
    }

    #[test]
    fn refuses_a_folder_without_a_manifest() {
        let layout = Layout::new("nomanifest");
        layout.write("mod/assets/a.bundle", b"x");
        assert!(matches!(
            import_folder(&layout.manager, &layout.root.join("mod"), None),
            Err(ImportError::NotAMod(_))
        ));
    }

    #[test]
    fn refuses_a_zip_entry_that_escapes_the_root() {
        let layout = Layout::new("zip-slip");
        let archive = layout.root.join("evil.zip");
        {
            let file = fs::File::create(&archive).expect("zip");
            let mut zip = zip::ZipWriter::new(file);
            zip.start_file("../escaped.txt", zip::write::SimpleFileOptions::default())
                .expect("start");
            zip.write_all(b"nope").expect("write");
            zip.finish().expect("finish");
        }

        let result = import_archive(&layout.manager, &archive, None);
        assert!(
            matches!(result, Err(ImportError::Archive(_))),
            "got {result:?}"
        );
        assert!(!layout.root.join("escaped.txt").exists());
    }

    #[test]
    fn imports_a_zip() {
        let layout = Layout::new("zip");
        let archive = layout.root.join("mod.zip");
        {
            let file = fs::File::create(&archive).expect("zip");
            let mut zip = zip::ZipWriter::new(file);
            zip.start_file(
                "mod/umml-mod.json",
                zip::write::SimpleFileOptions::default(),
            )
            .expect("start");
            zip.write_all(br#"{"id":"zipmod","version":"3"}"#)
                .expect("write");
            zip.start_file(
                "mod/assets/a.bundle",
                zip::write::SimpleFileOptions::default(),
            )
            .expect("start");
            zip.write_all(b"payload").expect("write");
            zip.finish().expect("finish");
        }

        let imported = import_archive(&layout.manager, &archive, None).expect("import");
        assert_eq!(imported.id, "zipmod");
        assert_eq!(imported.version, "3");
        assert!(imported.source_path.join("assets/a.bundle").is_file());
    }

    #[test]
    fn sanitizes_ids_like_the_reference_build() {
        assert_eq!(sanitize_id("Dad Rudolf"), "dad-rudolf");
        assert_eq!(sanitize_id("  ...A/B  "), "a-b");
        assert_eq!(sanitize_id(""), "");
    }
}
