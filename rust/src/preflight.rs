//! Read-only check that the files the manager wrote in the game still match
//! the hashes recorded in `active.json`.

use crate::safety::{sha256_file, target_path};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DriftedTarget {
    /// Path relative to the asset folder, as stored in `active.json`.
    pub path: String,
    /// "changed", "missing" or "invalid" (path rejected by target_path).
    pub state: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PreflightReport {
    pub checked: usize,
    pub ok: usize,
    pub drifted: Vec<DriftedTarget>,
    /// True when every recorded target still matches.
    pub clean: bool,
}

// Not derived: an empty report must be clean, otherwise "nothing recorded" would
// read as "something drifted" and block the launch for no reason.
impl Default for PreflightReport {
    fn default() -> Self {
        Self {
            checked: 0,
            ok: 0,
            drifted: Vec::new(),
            clean: true,
        }
    }
}

/// Compare each recorded target in `active` (relative path -> installed sha256)
/// with the live file under `dat`. Never writes anything.
pub fn check(dat: &Path, active: &BTreeMap<String, String>) -> PreflightReport {
    let mut report = PreflightReport {
        checked: active.len(),
        ..PreflightReport::default()
    };
    for (relative, expected) in active {
        let path = match target_path(dat, relative) {
            Ok(path) => path,
            Err(_) => {
                report.drifted.push(DriftedTarget {
                    path: relative.clone(),
                    state: "invalid".to_string(),
                });
                continue;
            }
        };
        if !path.is_file() {
            report.drifted.push(DriftedTarget {
                path: relative.clone(),
                state: "missing".to_string(),
            });
            continue;
        }
        match sha256_file(&path) {
            Ok(actual) if actual.eq_ignore_ascii_case(expected) => report.ok += 1,
            // A read error cannot be told apart from a changed file for safety:
            // neither is proof the target still matches what the manager wrote.
            _ => report.drifted.push(DriftedTarget {
                path: relative.clone(),
                state: "changed".to_string(),
            }),
        }
    }
    report.clean = report.drifted.is_empty();
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::PathBuf;

    struct Layout {
        root: PathBuf,
    }

    impl Layout {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir()
                .join(format!("umml-preflight-{name}-{}", std::process::id()));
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

    fn active_with(relative: &str, sha: &str) -> BTreeMap<String, String> {
        let mut active = BTreeMap::new();
        active.insert(relative.to_string(), sha.to_string());
        active
    }

    #[test]
    fn a_matching_file_is_clean() {
        let layout = Layout::new("clean");
        let dat = layout.root.join("dat");
        fs::create_dir_all(dat.join("dd")).expect("dat");
        let file = dat.join("dd").join("recover");
        fs::write(&file, b"installed bytes").expect("file");
        let sha = sha256_file(&file).expect("sha");

        let report = check(&dat, &active_with("dd/recover", &sha));

        assert!(report.clean);
        assert_eq!(report.checked, 1);
        assert_eq!(report.ok, 1);
        assert!(report.drifted.is_empty());
    }

    #[test]
    fn a_modified_file_is_reported_as_changed() {
        let layout = Layout::new("changed");
        let dat = layout.root.join("dat");
        fs::create_dir_all(dat.join("dd")).expect("dat");
        let file = dat.join("dd").join("recover");
        fs::write(&file, b"installed bytes").expect("file");
        let sha = sha256_file(&file).expect("sha");
        fs::write(&file, b"someone edited this").expect("edit");

        let report = check(&dat, &active_with("dd/recover", &sha));

        assert!(!report.clean);
        assert_eq!(report.checked, 1);
        assert_eq!(report.ok, 0);
        assert_eq!(
            report.drifted,
            vec![DriftedTarget {
                path: "dd/recover".to_string(),
                state: "changed".to_string(),
            }]
        );
    }

    #[test]
    fn a_deleted_file_is_reported_as_missing() {
        let layout = Layout::new("missing");
        let dat = layout.root.join("dat");
        fs::create_dir_all(dat.join("dd")).expect("dat");
        let file = dat.join("dd").join("recover");
        fs::write(&file, b"installed bytes").expect("file");
        let sha = sha256_file(&file).expect("sha");
        fs::remove_file(&file).expect("delete");

        let report = check(&dat, &active_with("dd/recover", &sha));

        assert!(!report.clean);
        assert_eq!(report.drifted.len(), 1);
        assert_eq!(report.drifted[0].state, "missing");
    }

    #[test]
    fn a_path_outside_the_target_is_invalid_not_a_panic() {
        let layout = Layout::new("invalid");
        let dat = layout.root.join("dat");
        fs::create_dir_all(&dat).expect("dat");

        let report = check(&dat, &active_with("../x", "00"));

        assert!(!report.clean);
        assert_eq!(report.checked, 1);
        assert_eq!(report.ok, 0);
        assert_eq!(report.drifted[0].path, "../x");
        assert_eq!(report.drifted[0].state, "invalid");
    }

    #[test]
    fn no_recorded_targets_is_clean() {
        let layout = Layout::new("empty");
        let dat = layout.root.join("dat");
        fs::create_dir_all(&dat).expect("dat");

        let report = check(&dat, &BTreeMap::new());

        assert_eq!(report, PreflightReport::default());
        assert!(report.clean);
        assert_eq!(report.checked, 0);
        assert_eq!(report.ok, 0);
    }

    #[test]
    fn root_targets_resolve_against_the_game_folder() {
        let layout = Layout::new("root");
        // <game>/UmamusumePrettyDerby_Data/Persistent/dat
        let game = layout.root.join("game");
        let dat = game
            .join("UmamusumePrettyDerby_Data")
            .join("Persistent")
            .join("dat");
        fs::create_dir_all(&dat).expect("dat");
        let file = game.join("foo");
        fs::write(&file, b"root file").expect("file");
        let sha = sha256_file(&file).expect("sha");

        let report = check(&dat, &active_with("@root/foo", &sha));

        assert!(report.clean, "drifted: {:?}", report.drifted);
        assert_eq!(report.ok, 1);
    }

    #[test]
    fn check_never_writes_anything() {
        let layout = Layout::new("read-only");
        let dat = layout.root.join("dat");
        fs::create_dir_all(dat.join("dd")).expect("dat");
        let file = dat.join("dd").join("recover");
        fs::write(&file, b"installed bytes").expect("file");
        let sha = sha256_file(&file).expect("sha");
        let bytes_before = fs::read(&file).expect("read before");

        let snapshot = |path: &Path| -> Vec<(String, u64)> {
            let mut entries: Vec<(String, u64)> = fs::read_dir(path)
                .expect("read_dir")
                .filter_map(|entry| entry.ok())
                .map(|entry| {
                    let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    (entry.file_name().to_string_lossy().into_owned(), len)
                })
                .collect();
            entries.sort();
            entries
        };
        let dat_before = snapshot(&dat);
        let dd_before = snapshot(&dat.join("dd"));

        let report = check(&dat, &active_with("dd/recover", &sha));
        assert!(report.clean);

        // Names and sizes only: Windows touches directory metadata timestamps on
        // reads, so an mtime comparison would flake without anything being written.
        assert_eq!(snapshot(&dat), dat_before);
        assert_eq!(snapshot(&dat.join("dd")), dd_before);
        assert_eq!(fs::read(&file).expect("read after"), bytes_before);
    }
}
