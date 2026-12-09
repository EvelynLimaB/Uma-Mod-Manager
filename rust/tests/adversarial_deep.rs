//! Deep red team: the write path, the recovery path and Windows-specific traps.
//!
//! Half of these are expected to lose — a test that proves the blue team holds is
//! as valuable as one that proves it does not.

use std::fs;
use std::path::PathBuf;

use umml_core::claims;
use umml_core::import::{import_archive_with, Caps};
use umml_core::safety::{normalize_relative_path, AdvisoryLock};
use umml_core::ui_api;

struct Room {
    root: PathBuf,
}

impl Room {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("umml-deep-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("root");
        Self { root }
    }

    fn game(&self) -> (PathBuf, PathBuf, PathBuf) {
        let manager = self.root.join("manager");
        let dat = self.root.join("dat");
        let meta = self.root.join("meta");
        fs::create_dir_all(&manager).expect("manager");
        fs::create_dir_all(&dat).expect("dat");
        fs::write(&meta, b"metadata").expect("meta");
        (manager, dat, meta)
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

// ---------------------------------------------------------------------------
// Red 1: two writers on one library
// ---------------------------------------------------------------------------

#[test]
fn red_a_second_apply_is_refused_while_one_holds_the_lock() {
    let room = Room::new("lock");
    let (manager, dat, meta) = room.game();

    let held = AdvisoryLock::acquire(&manager.join("locks").join("apply.lock")).expect("lock");
    let attempt = ui_api::restore(&manager, &dat, &meta);

    assert!(
        attempt.is_err(),
        "a second writer was allowed while the lock was held: {attempt:?}"
    );
    let message = attempt.unwrap_err().to_string().to_lowercase();
    assert!(
        message.contains("operation") || message.contains("lock"),
        "{message}"
    );

    drop(held);
    // And with the lock released the same call goes through.
    assert!(ui_api::restore(&manager, &dat, &meta).is_ok());
}

// ---------------------------------------------------------------------------
// Red 2: Windows names that are not files
// ---------------------------------------------------------------------------

#[test]
fn red_device_names_and_trailing_dots_are_refused() {
    for raw in [
        "con",
        "NUL",
        "aux/data.bin",
        "a/COM1",
        "lpt9.bin",
        "CON.txt",
        ".. ",
        "a/b. ",
        "a/b ",
    ] {
        assert!(
            normalize_relative_path(raw).is_err(),
            "accepted a Windows trap: {raw:?}"
        );
    }
    // Ordinary names still pass.
    assert!(normalize_relative_path("a/b.bin").is_ok());
    assert!(normalize_relative_path("3d/chara/head/chr1017_00").is_ok());
}

// ---------------------------------------------------------------------------
// Red 3: two targets that are one file on Windows
// ---------------------------------------------------------------------------

#[test]
fn red_targets_that_differ_only_in_case_are_one_claim() {
    let room = Room::new("case");
    let manager = room.root.join("manager");
    fs::create_dir_all(&manager).expect("manager");
    fs::write(
        manager.join("mods.json"),
        br#"{"version":2,"mods":[
            {"id":"a","name":"A","version":"1","prepared_path":"x","files":{"G7/x":"aa"}},
            {"id":"b","name":"B","version":"1","prepared_path":"x","files":{"g7/x":"bb"}}]}"#,
    )
    .expect("mods");
    fs::write(
        manager.join("profiles.json"),
        br#"{"version":2,"profiles":[{"name":"Default","enabled":["a","b"]}]}"#,
    )
    .expect("profiles");

    let resolution = claims::resolve(&manager, "Default", "").expect("resolve");
    assert!(
        resolution.is_blocked(),
        "two claims differing only in case were accepted: {:?}",
        resolution.claims.keys().collect::<Vec<_>>()
    );
}

// ---------------------------------------------------------------------------
// Blue 1: a baseline someone edited by hand
// ---------------------------------------------------------------------------

#[test]
fn blue_a_tampered_baseline_is_detected_and_nothing_is_written() {
    let room = Room::new("baseline");
    let (manager, dat, meta) = room.game();
    fs::create_dir_all(dat.join("dd")).expect("dat/dd");
    let live = dat.join("dd").join("x");
    fs::write(&live, b"mod bytes").expect("mod");

    let baseline = manager.join("baseline").join("dd");
    fs::create_dir_all(&baseline).expect("baseline");
    fs::write(baseline.join("x"), b"vanilla").expect("vanilla");
    // The sidecar still describes the vanilla bytes described at capture time.
    let vanilla_sha = umml_core::safety::sha256_file(&baseline.join("x")).expect("hash");
    let target = umml_core::target::TargetId::of_path(&dat).expect("target");
    let scope = umml_core::scope::DeploymentScope::current(&dat, &meta).expect("scope");
    fs::write(
        baseline.join("x.umml-sha256"),
        serde_json::json!({
            "version": 1,
            "sha256": vanilla_sha,
            "captured_at": "0",
            "target_id": scope.target().as_str(),
            "metadata_fingerprint": scope.metadata().as_str(),
        })
        .to_string(),
    )
    .expect("sidecar");
    fs::write(
        manager.join("baseline").join(".umml-target.json"),
        serde_json::json!({"target_id": target.as_str()}).to_string(),
    )
    .expect("marker");

    let installed_sha = umml_core::safety::sha256_file(&live).expect("hash");
    fs::write(
        manager.join("active.json"),
        serde_json::json!({"version": 2, "target_id": target.as_str(),
                           "files": {"dd/x": {"owner": "a", "sha256": installed_sha}}})
        .to_string(),
    )
    .expect("active");

    // Someone replaces the stored vanilla bytes after the fact.
    fs::write(baseline.join("x"), b"tampered").expect("tamper");

    let attempt = ui_api::restore(&manager, &dat, &meta);
    assert!(
        attempt.is_err(),
        "a tampered baseline was restored: {attempt:?}"
    );
    assert_eq!(
        fs::read(&live).expect("read"),
        b"mod bytes",
        "the live file must be untouched when the baseline fails verification"
    );
}

// ---------------------------------------------------------------------------
// Blue 2: a journal that points outside the game folder
// ---------------------------------------------------------------------------

#[test]
fn blue_a_poisoned_journal_cannot_write_outside_the_game() {
    let room = Room::new("journal");
    let (manager, dat, meta) = room.game();
    fs::create_dir_all(dat.join("dd")).expect("dat/dd");
    fs::write(dat.join("dd").join("x"), b"mod").expect("live");

    let target = umml_core::target::TargetId::of_path(&dat).expect("target");
    let transaction = manager
        .join("transactions")
        .join(format!("apply-{}-001", target.as_str()));
    fs::create_dir_all(transaction.join("snapshots")).expect("transaction");
    fs::write(
        transaction.join("journal.json"),
        serde_json::json!({
            "version": 1,
            "transaction_id": "001",
            "target_id": target.as_str(),
            "dat_path": dat.to_string_lossy(),
            "phase": "Applying",
            "manifest": {
                "../../escape.bin": {"existed": false, "sha256": ""},
            },
        })
        .to_string(),
    )
    .expect("journal");

    let attempt = ui_api::restore(&manager, &dat, &meta);
    assert!(
        attempt.is_err(),
        "a poisoned journal was applied: {attempt:?}"
    );
    assert!(
        !room.root.join("escape.bin").exists(),
        "recovery wrote outside the game folder"
    );
}

// ---------------------------------------------------------------------------
// Red 4: a 7z that expands without limit
// ---------------------------------------------------------------------------

#[test]
fn red_sevenz_obeys_the_entry_cap() {
    let room = Room::new("sevenz");
    let manager = room.root.join("manager");
    fs::create_dir_all(&manager).expect("manager");

    let archive = room.root.join("three.7z");
    {
        let mut writer = sevenz_rust::SevenZWriter::create(&archive).expect("writer");
        for index in 0..3 {
            let file = room.root.join(format!("f{index}.bin"));
            fs::write(&file, b"x").expect("file");
            writer.push_source_path(&file, |_| true).expect("push");
        }
        writer.finish().expect("finish");
    }

    let attempt = import_archive_with(
        &manager,
        &archive,
        None,
        Caps {
            entries: 2,
            bytes: u64::MAX,
        },
    );
    assert!(
        matches!(
            attempt,
            Err(umml_core::import::ImportError::TooManyEntries(_))
        ),
        "7z extraction ignored the entry cap: {attempt:?}"
    );
}
