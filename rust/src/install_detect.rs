//! Find the game the way a player expects a manager to: by looking, not by
//! asking for a path.
//!
//! The reference build asks the user to browse to `Persistent`. A manager that
//! already knows how Steam lays out a library should do that work itself, and
//! only fall back to questions when the guess fails.
//!
//! Nothing here writes: it reports what exists. The caller decides whether to
//! record it.

use std::path::{Path, PathBuf};

/// Folder the game is installed under, both on Steam and on a manual install.
pub const GAME_FOLDER: &str = "UmamusumePrettyDerby";
/// Unity's data folder, which is where `Persistent` lives.
pub const DATA_FOLDER: &str = "UmamusumePrettyDerby_Data";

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
            let game = library.join("steamapps").join("common").join(GAME_FOLDER);
            if let Some(found) = inspect(&game, &format!("Steam library {}", library.display())) {
                return Some(found);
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

/// Check one candidate folder.
///
/// `dat` is a directory in the Global client (chunked assets), not a file; the
/// check is "exists", because a wrong type here means the layout changed and the
/// caller should see the path it will use. `meta` is reported even when it is
/// missing, because that is a real state a fresh install can be in.
fn inspect(game: &Path, source: &str) -> Option<Installation> {
    let persistent = game.join(DATA_FOLDER).join("Persistent");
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

/// Steam roots, from the registry when it answers, then the default folders.
fn steam_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();

    if let Some(found) = registry_steam_path() {
        roots.push(found);
    }
    for variable in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(base) = std::env::var_os(variable) {
            roots.push(PathBuf::from(base).join("Steam"));
        }
    }

    roots.retain(|root| root.join("steamapps").is_dir());
    unique_folders(roots)
}

/// `HKCU\Software\Valve\Steam\SteamPath`, read through `reg query`.
///
/// A subprocess is cheap here and avoids a Windows-API dependency for one
/// string; a failure is not an error, it just means the defaults are used.
fn registry_steam_path() -> Option<PathBuf> {
    if std::env::consts::OS != "windows" {
        return None;
    }
    let output = crate::safety::quiet_command("reg")
        .args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    // `    SteamPath    REG_SZ    D:/Steam`
    let value = text
        .lines()
        .find(|line| line.contains("SteamPath") && line.contains("REG_SZ"))
        .and_then(|line| line.split("REG_SZ").nth(1))
        .map(str::trim)
        .filter(|value| !value.is_empty())?;
    Some(PathBuf::from(value))
}

/// Every Steam library, including the root itself (the common case).
///
/// `libraryfolders.vdf` is a small text format; reading the `"path"` values is
/// enough and does not justify a VDF parser.
fn steam_libraries(root: &Path) -> Vec<PathBuf> {
    let mut libraries = vec![root.to_path_buf()];
    let manifest = root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(text) = std::fs::read_to_string(&manifest) {
        for line in text.lines() {
            let line = line.trim();
            if !line.starts_with("\"path\"") {
                continue;
            }
            let Some(start) = line.find('"').and_then(|_| line[6..].find('"')) else {
                continue;
            };
            let rest = &line[6 + start + 1..];
            let Some(end) = rest.rfind('"') else { continue };
            let raw = rest[..end].replace("\\\\", "\\");
            if !raw.is_empty() {
                libraries.push(PathBuf::from(raw));
            }
        }
    }
    libraries.dedup();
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
    fn the_environment_override_wins() {
        let layout = Layout::new("override");
        let game = layout.game(GAME_FOLDER);
        std::env::set_var("UMML_GAME_DIR", &game);
        let found = find().expect("found through the override");
        assert_eq!(found.source, "UMML_GAME_DIR");
        std::env::remove_var("UMML_GAME_DIR");
    }
}
