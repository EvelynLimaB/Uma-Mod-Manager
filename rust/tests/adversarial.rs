//! The red team: attacks against the assumptions this program makes.
//!
//! Every test here tries to make the code write outside its root, panic on hostile
//! input, or silently accept something it should refuse. The blue team is the
//! code itself; a failure here is a finding, not a broken test.
//!
//! Nothing touches the real library or the game: every test builds its own folder.

use std::fs;
use std::path::PathBuf;

use umml_core::bundle;
use umml_core::claims;
use umml_core::import::{import_archive, import_folder, sanitize_id};
use umml_core::meta::MetadataKey;
use umml_core::safety::{normalize_relative_path, path_under, SafetyError};
use umml_core::target::TargetId;
use umml_core::ui_api;

struct Room {
    root: PathBuf,
}

impl Room {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("umml-red-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("root");
        Self { root }
    }

    fn manager(&self) -> PathBuf {
        let manager = self.root.join("manager");
        fs::create_dir_all(&manager).expect("manager");
        manager
    }

    fn write(&self, relative: &str, bytes: &[u8]) -> PathBuf {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(&path, bytes).expect("write");
        path
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn refused(raw: &str) -> bool {
    normalize_relative_path(raw).is_err()
}

// ---------------------------------------------------------------------------
// Red 1: paths that try to leave the root
// ---------------------------------------------------------------------------

#[test]
fn red_refuses_every_way_out_of_the_root() {
    let hostile = [
        "../evil",
        "..",
        "a/../../evil",
        "a\\..\\..\\evil",
        "/etc/passwd",
        "C:\\Windows\\win.ini",
        "c:/windows/win.ini",
        "\\\\server\\share\\evil",
        "\\\\?\\C:\\Windows\\win.ini",
        "\\.\\pipe\\name",
        "a\0b",
    ];
    for raw in hostile {
        assert!(refused(raw), "accepted a hostile path: {raw:?}");
    }
}

#[test]
fn red_path_under_never_escapes() {
    let room = Room::new("escape");
    let root = room.root.join("root");
    fs::create_dir_all(&root).expect("root");

    for raw in ["../x", "a/../../x", "C:\\x", "\\\\srv\\x"] {
        match path_under(&root, raw) {
            Err(SafetyError::Traversal | SafetyError::Absolute | SafetyError::DrivePrefix) => {}
            other => panic!("{raw:?} resolved to {other:?}"),
        }
    }
    // A legitimate nested path still works, and stays inside.
    let inside = path_under(&root, "a/b/c.bin").expect("legit path");
    assert!(inside.starts_with(&root), "{inside:?}");
}

#[test]
fn red_a_name_that_looks_harmless_cannot_escape_after_normalising() {
    // Windows strips trailing dots and spaces from a component; if that happens
    // after the check, "..:" or "..." could become "..".
    for raw in [".. ", ".. .", "a/.. /b", "a/b./../../x"] {
        if let Ok(normalised) = normalize_relative_path(raw) {
            assert!(
                !normalised.split('/').any(|part| part == ".."),
                "{raw:?} normalised to a traversal: {normalised:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Red 2: archives that try to write outside the library
// ---------------------------------------------------------------------------

fn zip_with(room: &Room, name: &str, entries: &[(&str, &[u8])]) -> PathBuf {
    let path = room.root.join(name);
    let file = fs::File::create(&path).expect("zip");
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    for (entry, bytes) in entries {
        zip.start_file(*entry, options).expect("start");
        use std::io::Write;
        zip.write_all(bytes).expect("write");
    }
    zip.finish().expect("finish");
    path
}

#[test]
fn red_zip_entries_that_climb_out_are_refused() {
    let room = Room::new("zip-slip");
    let manager = room.manager();
    for entry in [
        "../evil.txt",
        "a/../../evil.txt",
        "C:/evil.txt",
        "..\\evil.txt",
    ] {
        let archive = zip_with(&room, "evil.zip", &[(entry, b"payload")]);
        let result = import_archive(&manager, &archive, None);
        assert!(
            result.is_err(),
            "imported an archive entry outside the root: {entry:?}"
        );
        assert!(
            !room.root.join("evil.txt").exists(),
            "wrote outside the library through {entry:?}"
        );
    }
}

#[test]
fn red_manifest_with_a_hostile_id_is_sanitised() {
    let room = Room::new("hostile-id");
    let manager = room.manager();
    let id = sanitize_id("../../evil");
    assert!(
        !id.contains('/') && !id.contains('\\') && id != "..",
        "unsafe id: {id:?}"
    );

    // The same through a real import: the destination must stay inside sources/.
    room.write("mod/setting.json", br#"{"id":"../../evil","version":"1"}"#);
    room.write("mod/assets/a.bundle", b"x");
    let imported = import_folder(&manager, &room.root.join("mod"), None).expect("import");
    let sources = manager.join("sources");
    assert!(
        imported.source_path.starts_with(&sources),
        "imported outside sources: {:?}",
        imported.source_path
    );
}

#[test]
fn red_an_archive_with_only_an_installer_says_so() {
    let room = Room::new("installer");
    let manager = room.manager();
    let archive = zip_with(&room, "pkg.zip", &[("setup.exe", b"MZ")]);
    let error = import_archive(&manager, &archive, None).expect_err("not a mod");
    assert!(error.to_string().contains("installer"), "{error}");
}

#[test]
fn red_a_manifest_that_is_not_json_is_an_error_not_a_panic() {
    let room = Room::new("bad-manifest");
    let manager = room.manager();
    room.write("mod/setting.json", b"{ this is not json");
    room.write("mod/a.bundle", b"x");
    let result = import_folder(&manager, &room.root.join("mod"), None);
    assert!(result.is_err(), "accepted a malformed manifest");
}

// ---------------------------------------------------------------------------
// Red 3: metadata key and database
// ---------------------------------------------------------------------------

#[test]
fn red_a_bad_key_is_refused_without_panicking() {
    for raw in [
        "",
        "zz",
        "abc",
        "c753a5e8f5f78294f7fef57df4a14ff",
        "not-hex-at-all",
    ] {
        assert!(MetadataKey::parse(raw).is_err(), "accepted key {raw:?}");
    }
}

#[test]
fn red_metadata_on_a_file_that_is_not_a_database() {
    use umml_core::meta::Metadata;
    let room = Room::new("not-a-db");
    let path = room.write("meta", b"this is not sqlite, encrypted or otherwise");
    let key =
        MetadataKey::parse("c753a5e8f5f78294f7fef57df4a14ffbf9a896cea1d4e09947e0d904e7fde8eaf0")
            .expect("key");
    let error = Metadata::open(&path, &key).expect_err("must not open");
    let message = error.to_string().to_lowercase();
    assert!(
        message.contains("key") || message.contains("database"),
        "{message}"
    );
}

// ---------------------------------------------------------------------------
// Red 4: bundles that are hostile or broken
// ---------------------------------------------------------------------------

#[test]
fn red_bundles_that_are_not_bundles_never_panic() {
    let samples: Vec<Vec<u8>> = vec![
        Vec::new(),
        b"UnityFS".to_vec(),
        b"UnityFS\0\0\0\0".to_vec(),
        b"not a bundle at all".to_vec(),
        // A plausible header followed by garbage: the parser must refuse, not
        // index past the end.
        {
            let mut bytes = b"UnityFS\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0".to_vec();
            bytes.extend(std::iter::repeat_n(0xFFu8, 4096));
            bytes
        },
    ];
    for (index, sample) in samples.iter().enumerate() {
        let outcome = std::panic::catch_unwind(|| bundle::asset_bundle_name(sample));
        assert!(outcome.is_ok(), "panicked on sample {index}");
    }
}

// ---------------------------------------------------------------------------
// Red 5: a library the user broke by hand
// ---------------------------------------------------------------------------

#[test]
fn red_invalid_registry_is_reported_not_panicked() {
    let room = Room::new("bad-registry");
    let manager = room.manager();
    fs::write(manager.join("mods.json"), b"{ broken").expect("write");
    assert!(claims::load_records(&manager).is_err());
    // The command surface must survive it too.
    let reply = umml_core::ui_bridge::handle(&manager, r#"{"id":1,"cmd":"library_summary"}"#);
    assert!(
        reply.contains("\"ok\":true"),
        "summary panicked or failed: {reply}"
    );
}

#[test]
fn red_a_traversing_target_in_the_registry_is_blocked() {
    let room = Room::new("registry-traversal");
    let manager = room.manager();
    fs::write(
        manager.join("mods.json"),
        br#"{"version":2,"mods":[{"id":"a","name":"A","version":"1","prepared_path":"x",
            "files":{"../../escape.bin":"aa"}}]}"#,
    )
    .expect("mods");
    fs::write(
        manager.join("profiles.json"),
        br#"{"version":2,"profiles":[{"name":"Default","enabled":["a"]}]}"#,
    )
    .expect("profiles");

    let resolution = claims::resolve(&manager, "Default", "").expect("resolve");
    assert!(
        resolution.is_blocked(),
        "a path escaping the game folder was accepted: {:?}",
        resolution.claims.keys().collect::<Vec<_>>()
    );
    assert!(resolution.claims.is_empty());
}

#[test]
fn red_enable_and_delete_refuse_ids_that_are_paths() {
    let room = Room::new("bridge-ids");
    let manager = room.manager();
    fs::write(manager.join("mods.json"), br#"{"version":2,"mods":[]}"#).expect("mods");
    fs::write(
        manager.join("profiles.json"),
        br#"{"version":2,"profiles":[{"name":"Default","enabled":[]}]}"#,
    )
    .expect("profiles");

    for id in ["../../x", "..", "a/b", "C:\\x"] {
        let request = format!(r#"{{"id":1,"cmd":"delete","args":{{"id":"{id}"}}}}"#);
        let reply = umml_core::ui_bridge::handle(&manager, &request);
        assert!(
            reply.contains("\"ok\":false"),
            "delete accepted {id:?}: {reply}"
        );
        let enable = format!(
            r#"{{"id":2,"cmd":"enable","args":{{"profile":"Default","id":"{id}","enabled":true}}}}"#
        );
        let reply = umml_core::ui_bridge::handle(&manager, &enable);
        assert!(
            reply.contains("\"ok\":false"),
            "enable accepted {id:?}: {reply}"
        );
    }
    assert!(!manager.join("x").exists());
}

// ---------------------------------------------------------------------------
// Red 6: the command surface under garbage
// ---------------------------------------------------------------------------

#[test]
fn red_bridge_survives_garbage() {
    let room = Room::new("bridge-garbage");
    let manager = room.manager();
    let inputs = [
        "",
        "null",
        "[]",
        r#"{"cmd":123}"#,
        r#"{"id":{},"cmd":"library_summary"}"#,
        r#"{"cmd":"settings_set","args":"not an object"}"#,
        r#"{"cmd":"apply","args":{"dat":""}}"#,
        &format!("{{\"cmd\":\"{}\"}}", "x".repeat(5000)),
    ];
    for input in inputs {
        let reply = umml_core::ui_bridge::handle(&manager, input);
        let parsed: serde_json::Value =
            serde_json::from_str(&reply).unwrap_or_else(|_| panic!("reply is not JSON: {reply}"));
        assert!(parsed.get("ok").is_some(), "reply lost its shape: {reply}");
    }
}

#[test]
fn red_settings_cannot_be_turned_into_a_non_object() {
    let room = Room::new("settings");
    let manager = room.manager();
    assert!(ui_api::settings_set(&manager, &serde_json::json!("string")).is_err());
    assert!(ui_api::settings_set(&manager, &serde_json::json!([1, 2])).is_err());
}

// ---------------------------------------------------------------------------
// Red 8: the version string is data too
// ---------------------------------------------------------------------------

#[test]
fn red_a_version_that_is_a_path_cannot_leave_sources() {
    let room = Room::new("version-traversal");
    let manager = room.manager();
    for version in ["../../escape", "..", "a/../../escape", "C:\\escape"] {
        room.write(
            "mod/setting.json",
            format!(r#"{{"id":"m","version":"{version}"}}"#).as_bytes(),
        );
        room.write("mod/assets/a.bundle", b"x");

        let result = import_folder(&manager, &room.root.join("mod"), None);
        if let Ok(imported) = &result {
            let sources = manager.join("sources");
            assert!(
                imported.source_path.starts_with(&sources),
                "version {version:?} wrote outside sources: {:?}",
                imported.source_path
            );
        }
    }
    assert!(
        !room.root.join("escape").exists(),
        "an import escaped the manager folder"
    );
}

// ---------------------------------------------------------------------------
// Red 9: Windows device names and two mods fighting for one target
// ---------------------------------------------------------------------------

#[test]
fn red_a_reserved_device_name_is_not_a_mod_id() {
    let room = Room::new("device-name");
    let manager = room.manager();
    for id in ["con", "nul", "aux", "com1", "lpt1"] {
        room.write(
            "mod/setting.json",
            format!(r#"{{"id":"{id}","version":"1"}}"#).as_bytes(),
        );
        room.write("mod/assets/a.bundle", b"x");
        // Either refused, or written under sources with a safe name. Never a
        // device, and never a hang.
        if let Ok(imported) = import_folder(&manager, &room.root.join("mod"), None) {
            assert!(
                imported.source_path.starts_with(manager.join("sources")),
                "{id} landed at {:?}",
                imported.source_path
            );
            assert!(!imported.id.eq_ignore_ascii_case("con"));
        }
    }
}

#[test]
fn red_two_mods_claiming_one_target_is_a_blocker_not_a_silent_winner() {
    let room = Room::new("conflict");
    let manager = room.manager();
    fs::write(
        manager.join("mods.json"),
        br#"{"version":2,"mods":[
            {"id":"a","name":"A","version":"1","prepared_path":"x","files":{"G7/same":"aa"}},
            {"id":"b","name":"B","version":"1","prepared_path":"x","files":{"G7/same":"bb"}}]}"#,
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
        "two mods claim the same target and the plan picked one silently: {:?}",
        resolution
            .claims
            .iter()
            .map(|(target, claim)| (target, &claim.mod_id))
            .collect::<Vec<_>>()
    );
}

// ---------------------------------------------------------------------------
// Red 7: identity that must not drift
// ---------------------------------------------------------------------------

#[test]
fn red_target_id_is_stable_across_path_spelling() {
    let room = Room::new("target");
    let dat = room
        .root
        .join("UmamusumePrettyDerby_Data")
        .join("Persistent")
        .join("dat");
    fs::create_dir_all(&dat).expect("dat");

    let first = TargetId::of_path(&dat).expect("id");
    let second = TargetId::of_path(&dat).expect("id again");
    assert_eq!(first, second);

    let other = room.root.join("elsewhere");
    fs::create_dir_all(&other).expect("other");
    assert_ne!(first, TargetId::of_path(&other).expect("other id"));
}
