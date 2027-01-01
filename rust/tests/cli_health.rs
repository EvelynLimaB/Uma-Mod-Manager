//! `health` is a read-only diagnosis: without a metadata database it must say so
//! as "not covered" instead of claiming the library is clean, and it must not
//! write anything while diagnosing.
//!
//! The metadata-backed case lives in the unit tests of `health.rs`: the sqlite
//! symbols are linked into the crate's own test binary, not into this one.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn umml() -> &'static str {
    env!("CARGO_BIN_EXE_umml")
}

struct Library {
    root: PathBuf,
    manager: PathBuf,
}

impl Library {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("umml-cli-health-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let manager = root.join("manager");
        let game = root.join("game");
        fs::create_dir_all(&manager).expect("manager");
        fs::create_dir_all(&game).expect("game");

        // No metadata configured on purpose: the command must report the gap.
        // `game_path` is recorded so detection does not scan the registry.
        fs::write(
            manager.join("settings.json"),
            serde_json::json!({ "game_path": game.to_string_lossy() }).to_string(),
        )
        .expect("settings");
        fs::write(
            manager.join("mods.json"),
            serde_json::json!({
                "version": 2,
                "mods": [{
                    "id": "demo",
                    "name": "Demo",
                    "version": "1",
                    "regions": ["global"],
                    "prepared_path": "",
                    "files": {"ab/abZZZ": "aa"}
                }]
            })
            .to_string(),
        )
        .expect("mods");
        fs::write(
            manager.join("profiles.json"),
            serde_json::json!({
                "version": 2,
                "profiles": [{"name": "Default", "enabled": ["demo"], "region": "global"}]
            })
            .to_string(),
        )
        .expect("profiles");
        Self { root, manager }
    }

    fn run_health(&self) -> serde_json::Value {
        let output = Command::new(umml())
            .arg("health")
            .arg("--json")
            .arg("--manager")
            .arg(&self.manager)
            .output()
            .expect("run umml health");
        assert!(
            output.status.success(),
            "health exited with {:?}: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8_lossy(&output.stdout);
        serde_json::from_str(text.trim()).unwrap_or_else(|error| {
            panic!("health must print json ({error}): {text}");
        })
    }

    /// Names and sizes only: directory mtimes move on a plain read on Windows.
    fn listing(&self) -> Vec<(String, u64)> {
        let mut entries = Vec::new();
        let mut pending = vec![self.root.clone()];
        while let Some(directory) = pending.pop() {
            for entry in fs::read_dir(&directory).expect("read dir") {
                let path = entry.expect("entry").path();
                let relative = path
                    .strip_prefix(&self.root)
                    .expect("relative")
                    .to_string_lossy()
                    .into_owned();
                if path.is_dir() {
                    entries.push((relative, 0));
                    pending.push(path);
                } else {
                    let size = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
                    entries.push((relative, size));
                }
            }
        }
        entries.sort();
        entries
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn health_reports_the_uncovered_bundle_target_without_writing() {
    let library = Library::new("nocovered");
    let before = library.listing();

    let report = library.run_health();
    assert_eq!(report["metadata_fingerprint"], "", "{report}");
    let covered = report["not_covered"].as_array().expect("not_covered");
    let entry = covered
        .iter()
        .find(|item| item["rule_id"] == "missing-target")
        .unwrap_or_else(|| panic!("expected a missing-target entry: {report}"));
    assert_eq!(entry["mod_id"], "demo");
    assert_eq!(entry["reason"], "metadata database not available");
    assert!(
        report["mods"][0]["findings"].as_array().expect("findings").is_empty(),
        "a missing database is not a finding: {report}"
    );

    // Running again must leave the manager folder exactly as it was.
    let again = library.run_health();
    assert_eq!(report["cache_key"], again["cache_key"]);
    let after = library.listing();
    assert_eq!(before, after, "health must not write anything");
}
