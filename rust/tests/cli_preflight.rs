//! `umml preflight` must tell, read-only, whether the files the manager wrote are
//! still the ones recorded in `active.json`.
//!
//! The point is to catch a file edited or deleted outside the manager before the
//! game starts, so the command has to be right about clean, changed and missing.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn umml() -> &'static str {
    env!("CARGO_BIN_EXE_umml")
}

/// A manager folder plus a fake `dat` holding the installed target, shaped the
/// way `apply` leaves them.
struct Fixture {
    root: PathBuf,
    manager: PathBuf,
    dat: PathBuf,
    target: PathBuf,
}

impl Fixture {
    fn new(name: &str, content: &[u8]) -> Self {
        let root = std::env::temp_dir().join(format!(
            "umml-cli-preflight-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let manager = root.join("manager");
        let dat = root
            .join("game")
            .join("UmamusumePrettyDerby_Data")
            .join("Persistent")
            .join("dat");
        fs::create_dir_all(&manager).expect("manager");
        fs::create_dir_all(dat.join("dd")).expect("dat");
        let target = dat.join("dd").join("recover");
        fs::write(&target, content).expect("target");
        let sha = umml_core::safety::sha256_file(&target).expect("sha");

        fs::write(
            manager.join("settings.json"),
            json!({"dat_path": dat.to_string_lossy()}).to_string(),
        )
        .expect("settings");
        // Same document `apply` writes, including the fields read_active ignores.
        fs::write(
            manager.join("active.json"),
            json!({
                "version": 2,
                "updated_at": "2027-01-01T00:00:00Z",
                "target_id": "test",
                "dat_path": dat.to_string_lossy(),
                "transaction_id": "t1",
                "files": {
                    "dd/recover": {
                        "owner": "m1",
                        "version": "1",
                        "sha256": sha,
                        "profile": "Default"
                    }
                }
            })
            .to_string(),
        )
        .expect("active");

        Self {
            root,
            manager,
            dat,
            target,
        }
    }

    fn run(&self, json_output: bool) -> Output {
        let mut command = Command::new(umml());
        command.arg("preflight").arg("--manager").arg(&self.manager);
        if json_output {
            command.arg("--json");
        }
        command.output().expect("run umml preflight")
    }

    fn preflight(&self) -> Value {
        let output = self.run(true);
        assert!(
            output.status.success(),
            "preflight exited with {:?}: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8_lossy(&output.stdout);
        serde_json::from_str(text.trim()).expect("preflight --json parses")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn preflight_json_tracks_clean_changed_and_missing() {
    let fixture = Fixture::new("json", b"installed bytes");

    let report = fixture.preflight();
    assert_eq!(report["clean"], json!(true), "{report}");
    assert_eq!(report["checked"], json!(1), "{report}");
    assert_eq!(report["ok"], json!(1), "{report}");
    assert_eq!(report["drifted"], json!([]), "{report}");

    // An edit outside the manager must show as drifted, with the path it was
    // recorded under.
    fs::write(&fixture.target, b"edited outside the manager").expect("edit");
    let report = fixture.preflight();
    assert_eq!(report["clean"], json!(false), "{report}");
    assert_eq!(report["ok"], json!(0), "{report}");
    assert_eq!(report["drifted"][0]["state"], json!("changed"), "{report}");
    assert_eq!(report["drifted"][0]["path"], json!("dd/recover"), "{report}");

    // A deleted file is missing, not silently clean.
    fs::remove_file(&fixture.target).expect("delete");
    let report = fixture.preflight();
    assert_eq!(report["clean"], json!(false), "{report}");
    assert_eq!(report["drifted"][0]["state"], json!("missing"), "{report}");
    assert!(fixture.dat.is_dir(), "preflight must not touch the dat folder");
}

#[test]
fn preflight_text_reports_clean() {
    let fixture = Fixture::new("text", b"installed bytes");
    let output = fixture.run(false);
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("preflight: clean (1 active target(s))"),
        "unexpected output: {text}"
    );
    assert!(!Path::new(&fixture.root).join("transactions").exists());
}

#[test]
fn preflight_is_listed_in_help() {
    let output = Command::new(umml()).arg("help").output().expect("run umml help");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("preflight"),
        "help must document the preflight command:\n{text}"
    );
    assert!(
        text.contains("--anyway"),
        "help must document the launch --anyway flag:\n{text}"
    );
}
