//! The command line must answer `status`, because it is the first thing people type.
//!
//! The window had this command and the binary did not: `umml status` answered "a command is
//! required", which reads like the program is broken rather than like the verb is missing.
//! Found by a user typing it, not by a test, which is exactly why the test exists now.

use std::process::Command;

fn umml() -> &'static str {
    env!("CARGO_BIN_EXE_umml")
}

#[test]
fn status_prints_running_and_active_count() {
    let manager = std::env::temp_dir().join("umml-status-test");
    std::fs::create_dir_all(&manager).expect("temp manager");

    let output = Command::new(umml())
        .arg("status")
        .arg("--json")
        .arg("--manager")
        .arg(&manager)
        .output()
        .expect("run umml status");

    assert!(
        output.status.success(),
        "status exited with {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );

    let text = String::from_utf8_lossy(&output.stdout);
    let value: serde_json::Value = serde_json::from_str(text.trim()).expect("status --json parses");

    assert!(
        value.get("running").is_some_and(|v| v.is_boolean()),
        "status must report whether the game is running: {text}"
    );
    assert!(
        value.get("active_targets").is_some_and(|v| v.is_number()),
        "status must report how many files the manager wrote: {text}"
    );
}

#[test]
fn status_is_listed_in_help() {
    let output = Command::new(umml()).arg("help").output().expect("run umml help");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("status"),
        "help must document the status command:\n{text}"
    );
}
