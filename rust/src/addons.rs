//! Read-only inventory of known add-on markers in the game folder.

use serde::Serialize;
use serde_json::Value;
use std::fs::{self, DirEntry};
use std::path::Path;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DetectedAddon {
    pub name: String,
    pub kind: String,
    /// Paths relative to the game root.
    pub markers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AddonsReport {
    /// Game folder examined, or empty if it was not found.
    pub game: String,
    pub found: bool,
    pub addons: Vec<DetectedAddon>,
    pub notes: Vec<String>,
}

/// Checks root markers and Hachimi's config. Never opens DLLs or writes files.
pub fn detect(game: &Path) -> AddonsReport {
    let mut report = AddonsReport {
        game: String::new(),
        found: game.is_dir(),
        addons: Vec::new(),
        notes: Vec::new(),
    };
    if !report.found {
        return report;
    }

    report.game = game.to_string_lossy().into_owned();
    let root: Vec<_> = fs::read_dir(game).into_iter().flatten().flatten().collect();
    let has_file = |name| marker(root.iter(), name, false).is_some();

    // The game's own copy is below the root and isn't an add-on marker.
    if has_file("cri_mana_vpx.dll") {
        if let Some(hachimi) = marker(root.iter(), "hachimi", true) {
            let config = marker(
                fs::read_dir(hachimi.path()).into_iter().flatten().flatten(),
                "config.json",
                false,
            );
            let config_marker = "hachimi/config.json";
            let evidence = if config.is_some() {
                config_marker
            } else {
                "hachimi"
            };
            report.addons.push(addon(
                "Hachimi Edge",
                "loader DLL",
                &["cri_mana_vpx.dll", evidence],
            ));

            let settings = config
                .and_then(|file| fs::read(file.path()).ok())
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
            if let Some(libraries) = settings
                .as_ref()
                .and_then(|value| value.get("load_libraries"))
                .and_then(Value::as_array)
            {
                for name in libraries.iter().filter_map(Value::as_str) {
                    report.addons.push(addon(
                        format!("Hachimi plugin: {name}"),
                        "plugin",
                        &[config_marker],
                    ));
                }
            }
        } else {
            report.addons.push(addon(
                "Loader DLL cri_mana_vpx.dll",
                "loader DLL",
                &["cri_mana_vpx.dll"],
            ));
            report.notes.push(
                "cri_mana_vpx.dll at the game root belongs to an add-on \
                 (Hachimi Edge or Overseer use the same name; the one installed last wins). \
                 The game's own copy is in UmamusumePrettyDerby_Data\\Plugins\\x86_64."
                    .to_string(),
            );
        }
    }

    for name in ["winhttp.dll", "version.dll", "opengl32.dll"] {
        if has_file(name) {
            report
                .addons
                .push(addon(format!("Proxy DLL {name}"), "loader DLL", &[name]));
        }
    }
    if has_file("uma_tools_plugin.dll") {
        report.addons.push(addon(
            "Uma Stan plugin",
            "plugin",
            &["uma_tools_plugin.dll"],
        ));
    }
    if marker(root.iter(), "UmaToolsPlugin", true).is_some() {
        report
            .addons
            .push(addon("UmaToolsPlugin data", "data", &["UmaToolsPlugin"]));
    }
    if has_file("uma_recorder.dll") {
        report
            .addons
            .push(addon("uma_recorder", "plugin", &["uma_recorder.dll"]));
    }
    report
}

fn marker<T: std::borrow::Borrow<DirEntry>>(
    mut entries: impl Iterator<Item = T>,
    name: &str,
    directory: bool,
) -> Option<T> {
    entries.find(|entry| {
        let entry = entry.borrow();
        entry.file_name().eq_ignore_ascii_case(name)
            && entry.file_type().is_ok_and(|kind| {
                if directory {
                    kind.is_dir()
                } else {
                    kind.is_file()
                }
            })
    })
}

fn addon(name: impl Into<String>, kind: &str, markers: &[&str]) -> DetectedAddon {
    DetectedAddon {
        name: name.into(),
        kind: kind.to_string(),
        markers: markers.iter().copied().map(str::to_string).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Layout(PathBuf);

    impl Layout {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("umml-addons-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("game folder");
            Self(root)
        }

        fn write(&self, relative: &str, bytes: &[u8]) {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().expect("parent folder")).expect("marker folder");
            fs::write(path, bytes).expect("marker file");
        }
    }

    impl Drop for Layout {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn detects_edge_and_configured_plugins_case_insensitively() {
        let game = Layout::new("edge");
        game.write("CRI_MANA_VPX.DLL", b"");
        game.write(
            "HACHIMI/Config.JSON",
            br#"{"load_libraries":["uma_tools_plugin.dll", 123, "other.dll"]}"#,
        );
        let report = detect(&game.0);
        assert!(report.found);
        assert_eq!(report.game, game.0.to_string_lossy());
        assert_eq!(
            report.addons,
            [
                addon(
                    "Hachimi Edge",
                    "loader DLL",
                    &["cri_mana_vpx.dll", "hachimi/config.json"],
                ),
                addon(
                    "Hachimi plugin: uma_tools_plugin.dll",
                    "plugin",
                    &["hachimi/config.json"],
                ),
                addon(
                    "Hachimi plugin: other.dll",
                    "plugin",
                    &["hachimi/config.json"]
                ),
            ]
        );
        assert!(report.notes.is_empty());
    }

    #[test]
    fn reports_shared_loader_without_identifying_it() {
        let game = Layout::new("shared-loader");
        game.write("cri_mana_vpx.dll", b"");
        game.write("hachimi", b"not a directory");
        let report = detect(&game.0);
        assert_eq!(
            report.addons,
            [addon(
                "Loader DLL cri_mana_vpx.dll",
                "loader DLL",
                &["cri_mana_vpx.dll"]
            )],
        );
        assert_eq!(report.notes.len(), 1);
        assert!(report.notes[0].contains("Hachimi Edge or Overseer"));
        assert!(report.notes[0].contains("UmamusumePrettyDerby_Data\\Plugins\\x86_64"));
    }

    #[test]
    fn ignores_the_games_own_dll() {
        let game = Layout::new("stock-dll");
        game.write(
            "UmamusumePrettyDerby_Data/Plugins/x86_64/cri_mana_vpx.dll",
            b"",
        );
        let report = detect(&game.0);
        assert!(report.addons.is_empty());
        assert!(report.notes.is_empty());
    }

    #[test]
    fn detects_root_proxies_plugin_dlls_and_data() {
        let game = Layout::new("other-addons");
        for name in [
            "WINHTTP.DLL",
            "version.dll",
            "opengl32.dll",
            "uma_tools_plugin.dll",
        ] {
            game.write(name, b"");
        }
        game.write("uma_recorder.dll", b"");
        fs::create_dir(game.0.join("umatoolsplugin")).expect("plugin data folder");
        let report = detect(&game.0);
        assert_eq!(
            report.addons,
            [
                addon("Proxy DLL winhttp.dll", "loader DLL", &["winhttp.dll"]),
                addon("Proxy DLL version.dll", "loader DLL", &["version.dll"]),
                addon("Proxy DLL opengl32.dll", "loader DLL", &["opengl32.dll"]),
                addon("Uma Stan plugin", "plugin", &["uma_tools_plugin.dll"]),
                addon("UmaToolsPlugin data", "data", &["UmaToolsPlugin"]),
                addon("uma_recorder", "plugin", &["uma_recorder.dll"]),
            ]
        );
        assert!(report.notes.is_empty());
    }

    #[test]
    fn distinguishes_empty_and_missing_game_folders() {
        let game = Layout::new("empty");
        let empty = detect(&game.0);
        assert!(empty.found);
        assert!(empty.addons.is_empty());
        let missing = detect(&game.0.join("missing"));
        assert!(!missing.found);
        assert!(missing.game.is_empty());
        assert!(missing.addons.is_empty());
    }

    #[test]
    fn still_detects_edge_with_invalid_json() {
        let game = Layout::new("invalid-config");
        game.write("cri_mana_vpx.dll", b"");
        game.write("hachimi/config.json", b"not JSON");
        let report = detect(&game.0);
        assert_eq!(
            report.addons,
            [addon(
                "Hachimi Edge",
                "loader DLL",
                &["cri_mana_vpx.dll", "hachimi/config.json"]
            )],
        );
        assert!(report.notes.is_empty());
    }
}
