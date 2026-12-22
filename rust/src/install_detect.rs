//! Find the game the way a player expects a manager to: by looking, not by
//! asking for a path.
//!
//! The reference build asks the user to browse to `Persistent`. A manager that
//! already knows how Steam lays out a library should do that work itself, and
//! only fall back to questions when the guess fails.
//!
//! What the search reads, in order — the same sources the mature managers use:
//!
//! 1. `UMML_GAME_DIR`, an explicit override.
//! 2. Steam roots from the registry: `HKCU\Software\Valve\Steam\SteamPath` and
//!    `SteamExe`, and the machine-wide `InstallPath` under both `HKLM` views
//!    (Steam is 32-bit, so its key usually lives under `WOW6432Node`).
//! 3. Every library: the root itself plus the paths in `steamapps\libraryfolders.vdf`
//!    and `config\libraryfolders.vdf` (new `"path"` format and the old numeric
//!    format), plus `BaseInstallFolder_*` from `config\config.vdf`.
//! 4. Per library: `appmanifest_<appid>.acf` → `installdir` (skipped when the
//!    manifest marks the app uninstalled), then the usual folder name, then a
//!    scan of `steamapps\common` for any folder that holds the game's data folder.
//! 5. Steam's uninstall entries (`Uninstall\Steam App <appid>\InstallLocation`).
//! 6. Usual manual install folders.
//!
//! Nothing here writes: it reports what exists. The caller decides whether to
//! record it.

use std::path::{Path, PathBuf};

/// Folder the game is installed under, both on Steam and on a manual install.
pub const GAME_FOLDER: &str = "UmamusumePrettyDerby";
/// Unity's data folder, which is where `Persistent` lives.
pub const DATA_FOLDER: &str = "UmamusumePrettyDerby_Data";
/// The Japan client has its own data folder and app id.
const JAPAN_DATA_FOLDER: &str = "UmamusumePrettyDerby_Jpn_Data";
/// Steam app ids: Global and Japan.
const GLOBAL_APP_ID: &str = "3224770";
const JAPAN_APP_ID: &str = "3564400";

/// (Steam app id, Unity data folder) for the clients the manager knows.
const APPS: [(&str, &str); 2] = [
    (GLOBAL_APP_ID, DATA_FOLDER),
    (JAPAN_APP_ID, JAPAN_DATA_FOLDER),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installation {
    /// Folder that contains `UmamusumePrettyDerby_Data`.
    pub game: PathBuf,
    /// `..._Data/Persistent`, where `dat`, `meta` and the asset cache live.
    pub persistent: PathBuf,
    /// The 15 GB asset archive.
    pub dat: PathBuf,
    /// Encrypted metadata database.
    pub meta: PathBuf,
    /// How it was found, shown to the user so a wrong guess is visible.
    pub source: String,
}

/// Look for a real installation. `None` means "nothing found", never "guess".
pub fn find() -> Option<Installation> {
    // An explicit override wins: it makes the search testable and lets a user
    // with an unusual layout point the manager at the right folder.
    if let Some(raw) = std::env::var_os("UMML_GAME_DIR") {
        if let Some(found) = inspect(&PathBuf::from(raw), "UMML_GAME_DIR") {
            return Some(found);
        }
    }

    for root in steam_roots() {
        for library in steam_libraries(&root) {
            // The manifest names the folder: this is the only source that does not
            // guess the folder name.
            if let Some(found) = from_manifest(&library) {
                return Some(found);
            }
            let usual = library.join("steamapps").join("common").join(GAME_FOLDER);
            if let Some(found) = inspect(&usual, &format!("Steam library {}", library.display())) {
                return Some(found);
            }
            // Whatever the folder is called: a folder under `common` that holds the
            // data folder is the game.
            if let Some(found) = scan_common(&library) {
                return Some(found);
            }
        }
    }

    // Steam registers an uninstall entry per app with the install location.
    for (app_id, _) in APPS {
        for view in [
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ] {
            let key = format!(r"{view}\Steam App {app_id}");
            if let Some(location) = registry_value(&key, "InstallLocation") {
                if let Some(found) = inspect(&PathBuf::from(location), "Steam uninstall entry") {
                    return Some(found);
                }
            }
        }
    }

    for candidate in fallback_locations() {
        if let Some(found) = inspect(&candidate, "usual install folder") {
            return Some(found);
        }
    }

    None
}

/// A readable account of what the search looked at, for a machine where it found
/// nothing. Printed by `umml detect --explain`.
pub fn explain() -> Vec<String> {
    let mut lines = Vec::new();
    let roots = steam_roots();
    if roots.is_empty() {
        lines.push("no Steam root found (registry, Program Files)".to_string());
    }
    for root in roots {
        lines.push(format!("Steam root: {}", root.display()));
        for library in steam_libraries(&root) {
            lines.push(format!("  library: {}", library.display()));
            for (app_id, _) in APPS {
                let manifest = library
                    .join("steamapps")
                    .join(format!("appmanifest_{app_id}.acf"));
                let state = match std::fs::read_to_string(&manifest) {
                    Ok(text) => {
                        let dir = manifest_installdir(&text)
                            .unwrap_or_else(|| "(no installdir)".to_string());
                        let uninstalled = manifest_uninstalled(&text);
                        format!("manifest {app_id}: installdir={dir} uninstalled={uninstalled}")
                    }
                    Err(_) => format!("manifest {app_id}: absent"),
                };
                lines.push(format!("    {state}"));
            }
            let common = library.join("steamapps").join("common");
            let mut names: Vec<String> = std::fs::read_dir(&common)
                .map(|entries| {
                    entries
                        .filter_map(|entry| entry.ok())
                        .map(|entry| entry.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            names.sort();
            lines.push(format!(
                "    common: {}",
                if names.is_empty() {
                    "(empty or missing)".to_string()
                } else {
                    names.join(", ")
                }
            ));
        }
    }
    lines
}

/// Check one candidate folder against the Global data folder (or Japan's).
fn inspect(game: &Path, source: &str) -> Option<Installation> {
    inspect_with(game, DATA_FOLDER, source).or_else(|| inspect_with(game, JAPAN_DATA_FOLDER, source))
}

/// Check one candidate folder against a specific data folder.
///
/// `dat` is a directory in the Global client (chunked assets), not a file; the
/// check is "exists", because a wrong type here means the layout changed and the
/// caller should see the path it will use. `meta` is reported even when it is
/// missing, because that is a real state a fresh install can be in.
fn inspect_with(game: &Path, data_folder: &str, source: &str) -> Option<Installation> {
    let persistent = game.join(data_folder).join("Persistent");
    let dat = persistent.join("dat");
    if !dat.exists() {
        return None;
    }
    Some(Installation {
        game: game.to_path_buf(),
        meta: persistent.join("meta"),
        persistent,
        dat,
        source: source.to_string(),
    })
}

/// The game folder named by `appmanifest_<appid>.acf` in this library.
fn from_manifest(library: &Path) -> Option<Installation> {
    for (app_id, data_folder) in APPS {
        let manifest = library
            .join("steamapps")
            .join(format!("appmanifest_{app_id}.acf"));
        let Ok(text) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        if manifest_uninstalled(&text) {
            continue;
        }
        let Some(installdir) = manifest_installdir(&text) else {
            continue;
        };
        let game = library
            .join("steamapps")
            .join("common")
            .join(&installdir);
        let source = format!("Steam manifest {app_id} in {}", library.display());
        if let Some(found) = inspect_with(&game, data_folder, &source) {
            return Some(found);
        }
    }
    None
}

/// `installdir` from an app manifest. A real value is one folder name; anything
/// with a drive, a root or `..` would let a crafted manifest point anywhere.
fn manifest_installdir(text: &str) -> Option<String> {
    for line in text.lines() {
        let values = quoted_values(line);
        if values.len() < 2 {
            continue;
        }
        if values[0].eq_ignore_ascii_case("installdir") {
            let value = values[1].trim().to_string();
            if value.is_empty()
                || value == "."
                || value == ".."
                || value.contains('/')
                || value.contains('\\')
                || value.contains(':')
            {
                return None;
            }
            return Some(value);
        }
    }
    None
}

/// Whether an app manifest marks the app as uninstalled (StateFlags bit 1).
fn manifest_uninstalled(text: &str) -> bool {
    for line in text.lines() {
        let values = quoted_values(line);
        if values.len() < 2 {
            continue;
        }
        if values[0].eq_ignore_ascii_case("stateflags") {
            let flags: u64 = values[1].trim().parse().unwrap_or(0);
            return flags & 1 != 0;
        }
    }
    false
}

/// A folder under `steamapps\common` that holds the game's data folder.
fn scan_common(library: &Path) -> Option<Installation> {
    let common = library.join("steamapps").join("common");
    let entries = std::fs::read_dir(&common).ok()?;
    for entry in entries.filter_map(|entry| entry.ok()) {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let source = format!("Steam library {} (folder scan)", library.display());
        if let Some(found) = inspect(&path, &source) {
            return Some(found);
        }
    }
    None
}

/// Case- and separator-insensitive key, so the same folder written two ways
/// (`c:/program files (x86)/steam` from the registry, `C:\Program Files (x86)\Steam`
/// from the environment) is recognised as one folder.
fn path_key(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

/// Drop folders already seen under any spelling.
fn unique_folders(folders: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    folders
        .into_iter()
        .filter(|folder| seen.insert(path_key(folder)))
        .collect()
}

/// One `REG_SZ` value from `reg query`, or `None`.
///
/// A subprocess is cheap here and avoids a Windows-API dependency for a few
/// strings; a failure is not an error, it just means another source is used.
fn registry_value(key: &str, value: &str) -> Option<String> {
    if std::env::consts::OS != "windows" {
        return None;
    }
    let output = crate::safety::quiet_command("reg")
        .args(["query", key, "/v", value])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    // `    SteamPath    REG_SZ    D:/Steam`
    text.lines()
        .find(|line| line.contains(value) && line.contains("REG_SZ"))
        .and_then(|line| line.split("REG_SZ").nth(1))
        .map(str::trim)
        .filter(|found| !found.is_empty())
        .map(str::to_string)
}

/// Steam roots named by the registry: per-user and machine-wide.
fn registry_steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(value) = registry_value(r"HKCU\Software\Valve\Steam", "SteamPath") {
        roots.push(PathBuf::from(value));
    }
    if let Some(exe) = registry_value(r"HKCU\Software\Valve\Steam", "SteamExe") {
        if let Some(parent) = Path::new(&exe).parent() {
            roots.push(parent.to_path_buf());
        }
    }
    // Steam is a 32-bit program: on 64-bit Windows its machine-wide key lives under
    // WOW6432Node. Both views are read because a moved or restored Steam can leave
    // one of them pointing at the old folder.
    for key in [
        r"HKLM\SOFTWARE\WOW6432Node\Valve\Steam",
        r"HKLM\SOFTWARE\Valve\Steam",
    ] {
        if let Some(value) = registry_value(key, "InstallPath") {
            roots.push(PathBuf::from(value));
        }
    }
    roots
}

/// Steam roots, from the registry when it answers, then the default folders.
fn steam_roots() -> Vec<PathBuf> {
    let mut roots = registry_steam_roots();

    for variable in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(base) = std::env::var_os(variable) {
            roots.push(PathBuf::from(base).join("Steam"));
        }
    }

    roots.retain(|root| root.join("steamapps").is_dir());
    unique_folders(roots)
}

/// Quoted strings on one line of a Valve KeyValues text, in order.
fn quoted_values(line: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find('"') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('"') else {
            break;
        };
        values.push(after[..end].to_string());
        rest = &after[end + 1..];
    }
    values
}

/// Library paths declared in a Valve KeyValues text: `"path"` of the new
/// `libraryfolders.vdf`, the numeric entries of the old one, and
/// `BaseInstallFolder_N` from `config.vdf`.
fn paths_in_vdf(text: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for line in text.lines() {
        let values = quoted_values(line);
        if values.len() < 2 {
            continue;
        }
        let key = values[0].to_ascii_lowercase();
        let value = &values[1];
        let is_path_key = key == "path" || key.starts_with("baseinstallfolder_");
        let is_numbered = !key.is_empty() && key.chars().all(|c| c.is_ascii_digit());
        if !(is_path_key || is_numbered) {
            continue;
        }
        // A path has a drive or a separator; the numeric entries inside the `apps`
        // cache are plain sizes like "255082877".
        if !value.contains(':') && !value.contains('\\') && !value.contains('/') {
            continue;
        }
        let raw = value.replace("\\\\", "\\");
        if !raw.is_empty() {
            paths.push(PathBuf::from(raw));
        }
    }
    paths
}

/// Every Steam library, including the root itself (the common case).
fn steam_libraries(root: &Path) -> Vec<PathBuf> {
    let mut libraries = vec![root.to_path_buf()];
    for manifest in [
        root.join("steamapps").join("libraryfolders.vdf"),
        root.join("config").join("libraryfolders.vdf"),
    ] {
        if let Ok(text) = std::fs::read_to_string(&manifest) {
            libraries.extend(paths_in_vdf(&text));
        }
    }
    // Older clients kept extra libraries in config.vdf as BaseInstallFolder_N.
    if let Ok(text) = std::fs::read_to_string(root.join("config").join("config.vdf")) {
        libraries.extend(paths_in_vdf(&text));
    }
    libraries.retain(|library| library.join("steamapps").is_dir());
    unique_folders(libraries)
}

/// Places a manual install commonly ends up in.
fn fallback_locations() -> Vec<PathBuf> {
    let mut candidates = vec![
        PathBuf::from(r"C:\UmamusumePrettyDerby"),
        PathBuf::from(r"D:\UmamusumePrettyDerby"),
        PathBuf::from(r"C:\Games\UmamusumePrettyDerby"),
        PathBuf::from(r"D:\Games\UmamusumePrettyDerby"),
    ];
    if let Some(home) = std::env::var_os("USERPROFILE") {
        candidates.push(PathBuf::from(home).join("UmamusumePrettyDerby"));
    }
    candidates
}

/// The Steam app id for an install, found by matching `installdir` in the app
/// manifests. `None` when the game was not installed by Steam.
pub fn steam_app_id(game: &Path) -> Option<String> {
    let folder = game.file_name()?.to_string_lossy().into_owned();

    for root in steam_roots() {
        for library in steam_libraries(&root) {
            let steamapps = library.join("steamapps");
            let Ok(entries) = std::fs::read_dir(&steamapps) else {
                continue;
            };
            for entry in entries.filter_map(|entry| entry.ok()) {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.starts_with("appmanifest_") || !name.ends_with(".acf") {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(entry.path()) else {
                    continue;
                };
                if installdir_matches(&text, &folder) {
                    return Some(
                        name.trim_start_matches("appmanifest_")
                            .trim_end_matches(".acf")
                            .to_string(),
                    );
                }
            }
        }
    }
    None
}

/// Whether a manifest declares `folder` as its install directory.
///
/// Windows paths are case-insensitive; a folder renamed to different case must still
/// match the manifest, or Steam launch silently falls back to running the exe directly.
fn installdir_matches(manifest: &str, folder: &str) -> bool {
    manifest.lines().any(|line| {
        line.trim_start().starts_with("\"installdir\"")
            && line
                .split('"')
                .map(str::trim)
                .rev()
                .find(|part| !part.is_empty())
                .is_some_and(|part| part.eq_ignore_ascii_case(folder))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Layout {
        root: PathBuf,
    }

    impl Layout {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("umml-detect-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("root");
            Self { root }
        }

        fn game(&self, name: &str) -> PathBuf {
            let game = self.root.join(name);
            let persistent = game.join(DATA_FOLDER).join("Persistent");
            // `dat` is a directory in the real client.
            fs::create_dir_all(persistent.join("dat")).expect("dat");
            fs::write(persistent.join("meta"), b"metadata").expect("meta");
            game
        }
    }

    impl Drop for Layout {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn matches_installdir_whatever_the_spacing() {
        let text = "\"AppState\"\n{\n\t\"appid\"\t\t\"3224770\"\n\t\"installdir\"\t\t\"UmamusumePrettyDerby\"\n}\n";
        assert!(installdir_matches(text, "UmamusumePrettyDerby"));
        assert!(!installdir_matches(text, "Umamusume"));
        assert!(!installdir_matches("", "UmamusumePrettyDerby"));
    }

    #[test]
    fn matches_installdir_regardless_of_case() {
        // Windows paths are case-insensitive; a folder whose case differs from the
        // manifest must still resolve to the Steam app id.
        let text = "\"installdir\"\t\t\"UmamusumePrettyDerby\"\n";
        assert!(installdir_matches(text, "umamusumeprettyderby"));
        assert!(installdir_matches(
            "\"installdir\"\t\t\"umamusumeprettyderby\"\n",
            "UmamusumePrettyDerby"
        ));
    }

    #[test]
    fn the_same_folder_written_two_ways_is_one_root() {
        let registry = PathBuf::from("c:/program files (x86)/steam");
        let environment = PathBuf::from(r"C:\Program Files (x86)\Steam");
        let unique = unique_folders(vec![registry, environment, PathBuf::from(r"D:\SteamLibrary")]);
        assert_eq!(unique.len(), 2, "{unique:?}");
    }

    #[test]
    fn inspects_a_real_layout_and_ignores_a_folder_without_dat() {
        let layout = Layout::new("inspect");
        let game = layout.game(GAME_FOLDER);
        let found = inspect(&game, "test").expect("installation");
        assert_eq!(found.persistent, game.join(DATA_FOLDER).join("Persistent"));
        assert_eq!(found.dat, found.persistent.join("dat"));
        assert_eq!(found.meta, found.persistent.join("meta"));

        let empty = layout.root.join("empty").join(GAME_FOLDER);
        fs::create_dir_all(empty.join(DATA_FOLDER).join("Persistent")).expect("empty");
        assert!(
            inspect(&empty, "test").is_none(),
            "without dat there is no install"
        );
    }

    #[test]
    fn reads_library_paths_from_the_steam_manifest() {
        let layout = Layout::new("libraries");
        let steam = layout.root.join("steam");
        fs::create_dir_all(steam.join("steamapps")).expect("steamapps");
        let extra = layout.root.join("extra-library");
        fs::create_dir_all(extra.join("steamapps")).expect("extra");
        let vdf = format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
            steam.display().to_string().replace('\\', "\\\\"),
            extra.display().to_string().replace('\\', "\\\\")
        );
        fs::write(steam.join("steamapps").join("libraryfolders.vdf"), vdf).expect("vdf");

        let libraries = steam_libraries(&steam);
        assert!(libraries.contains(&steam), "{libraries:?}");
        assert!(libraries.contains(&extra), "{libraries:?}");
    }

    #[test]
    fn reads_old_style_and_config_library_lists() {
        let layout = Layout::new("old-vdf");
        let steam = layout.root.join("steam");
        fs::create_dir_all(steam.join("steamapps")).expect("steamapps");
        let old_extra = layout.root.join("old-library");
        fs::create_dir_all(old_extra.join("steamapps")).expect("old extra");
        let config_extra = layout.root.join("config-library");
        fs::create_dir_all(config_extra.join("steamapps")).expect("config extra");

        // Old format: numeric key, the path is the value itself.
        let old = format!(
            "\"LibraryFolders\"\n{{\n\t\"1\"\t\t\"{}\"\n}}\n",
            old_extra.display().to_string().replace('\\', "\\\\")
        );
        fs::write(steam.join("steamapps").join("libraryfolders.vdf"), old).expect("old vdf");

        // config\libraryfolders.vdf (the file Vortex reads) and config.vdf.
        fs::create_dir_all(steam.join("config")).expect("config dir");
        let config = format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
            config_extra.display().to_string().replace('\\', "\\\\")
        );
        fs::write(steam.join("config").join("libraryfolders.vdf"), config).expect("config vdf");

        let libraries = steam_libraries(&steam);
        assert!(libraries.contains(&old_extra), "{libraries:?}");
        assert!(libraries.contains(&config_extra), "{libraries:?}");
    }

    #[test]
    fn manifest_names_the_folder_and_skips_uninstalled_apps() {
        let layout = Layout::new("manifest");
        let steam = layout.root.join("steam");
        let library = steam.clone();
        fs::create_dir_all(library.join("steamapps").join("common")).expect("common");
        let unusual = library
            .join("steamapps")
            .join("common")
            .join("MyRenamedGame");
        let persistent = unusual.join(DATA_FOLDER).join("Persistent");
        fs::create_dir_all(persistent.join("dat")).expect("dat");

        let manifest = library
            .join("steamapps")
            .join("appmanifest_3224770.acf");
        fs::write(
            &manifest,
            "\"AppState\"\n{\n\t\"appid\"\t\t\"3224770\"\n\t\"StateFlags\"\t\t\"4\"\n\t\"installdir\"\t\t\"MyRenamedGame\"\n}\n",
        )
        .expect("manifest");

        let found = from_manifest(&library).expect("found through the manifest");
        assert_eq!(found.game, unusual);

        // An uninstalled app is skipped even though the folder is still there.
        fs::write(
            &manifest,
            "\"AppState\"\n{\n\t\"StateFlags\"\t\t\"1\"\n\t\"installdir\"\t\t\"MyRenamedGame\"\n}\n",
        )
        .expect("manifest");
        assert!(from_manifest(&library).is_none());
    }

    #[test]
    fn manifest_installdir_rejects_traversal() {
        assert!(manifest_installdir("\"installdir\"\t\t\"..\"\n").is_none());
        assert!(manifest_installdir("\"installdir\"\t\t\"C:\\\\Games\\\\x\"\n").is_none());
        assert!(manifest_installdir("\"installdir\"\t\t\"a/b\"\n").is_none());
        assert_eq!(
            manifest_installdir("\"installdir\"\t\t\"UmamusumePrettyDerby\"\n").as_deref(),
            Some("UmamusumePrettyDerby")
        );
    }

    #[test]
    fn scans_common_when_the_folder_has_another_name() {
        let layout = Layout::new("scan");
        let library = layout.root.join("steam");
        let common = library.join("steamapps").join("common");
        fs::create_dir_all(common.join("some-other-game")).expect("other");
        let renamed = common.join("Whatever");
        let persistent = renamed.join(DATA_FOLDER).join("Persistent");
        fs::create_dir_all(persistent.join("dat")).expect("dat");

        let found = scan_common(&library).expect("found by scan");
        assert_eq!(found.game, renamed);
    }

    #[test]
    fn the_environment_override_wins() {
        let layout = Layout::new("override");
        let game = layout.game(GAME_FOLDER);
        std::env::set_var("UMML_GAME_DIR", &game);
        let found = find().expect("found through the override");
        assert_eq!(found.source, "UMML_GAME_DIR");
        std::env::remove_var("UMML_GAME_DIR");
    }
}
