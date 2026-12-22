//! `umml detect --explain` has to say what the search looked at, because the
//! first machine that failed detection left nothing to go on but "not found".
//!
//! The override keeps the test independent of where Steam happens to live: the
//! search stops at `UMML_GAME_DIR`, and `--explain` still lists the roots,
//! libraries and manifests it would have read next.

use std::process::Command;

fn umml() -> &'static str {
    env!("CARGO_BIN_EXE_umml")
}

#[test]
fn detect_explains_what_it_looked_at() {
    let root = std::env::temp_dir().join(format!("umml-detect-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let manager = root.join("manager");
    let game = root.join("UmamusumePrettyDerby");
    let persistent = game.join("UmamusumePrettyDerby_Data").join("Persistent");
    std::fs::create_dir_all(persistent.join("dat")).expect("dat");
    std::fs::create_dir_all(&manager).expect("manager");

    let output = Command::new(umml())
        .arg("detect")
        .arg("--explain")
        .arg("--manager")
        .arg(&manager)
        .env("UMML_GAME_DIR", &game)
        .output()
        .expect("run umml detect");

    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "detect exited with {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        text.contains("found") && text.contains("UMML_GAME_DIR"),
        "the override must win and be named: {text}"
    );
    assert!(
        text.contains("Steam root") || text.contains("no Steam root found"),
        "explain must list the Steam roots it checked: {text}"
    );
    let _ = std::fs::remove_dir_all(&root);
}
