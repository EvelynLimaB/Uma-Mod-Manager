//! `status` must say when a prepared mod no longer matches the inputs its
//! receipt recorded, because a stale prepared output cannot be applied.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn umml() -> &'static str {
    env!("CARGO_BIN_EXE_umml")
}

struct Library {
    root: PathBuf,
    manager: PathBuf,
    meta: PathBuf,
    prepared: PathBuf,
}

impl Library {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("umml-cli-receipt-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let manager = root.join("manager");
        let dat = root.join("game").join("Persistent").join("dat");
        let meta = root.join("game").join("Persistent").join("meta");
        fs::create_dir_all(&manager).expect("manager");
        fs::create_dir_all(&dat).expect("dat");
        fs::write(&meta, b"metadata-v1").expect("metadata");
        fs::write(
            manager.join("settings.json"),
            serde_json::json!({
                "meta_path": meta.to_string_lossy(),
                "dat_path": dat.to_string_lossy()
            })
            .to_string(),
        )
        .expect("settings");

        let source = manager.join("sources").join("demo").join("1");
        fs::create_dir_all(&source).expect("source");
        fs::write(source.join("file.bin"), b"source bytes").expect("source file");

        let prepared = manager.join("prepared").join("demo").join("1");
        let artifact = prepared.join("dd").join("target");
        fs::create_dir_all(artifact.parent().expect("parent")).expect("prepared");
        fs::write(&artifact, b"prepared bytes").expect("artifact");
        let digest = umml_core::safety::sha256_file(&artifact).expect("artifact digest");
        let receipt = umml_core::receipt::PreparedReceipt {
            schema: umml_core::receipt::SCHEMA,
            mod_id: "demo".to_string(),
            version: "1".to_string(),
            source_sha256: umml_core::receipt::source_sha256(&source).expect("source digest"),
            metadata_fingerprint: umml_core::safety::sha256_file(&meta).expect("meta digest"),
            rule_revision: umml_core::receipt::PREPARE_REVISION,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            files: BTreeMap::from([("dd/target".to_string(), digest.clone())]),
        };
        umml_core::receipt::write(&prepared, &receipt).expect("receipt");

        fs::write(
            manager.join("mods.json"),
            serde_json::json!({
                "version": 2,
                "mods": [{
                    "id": "demo",
                    "name": "Demo",
                    "version": "1",
                    "regions": ["global"],
                    "source_path": source.to_string_lossy(),
                    "prepared_path": prepared.to_string_lossy(),
                    "files": {"dd/target": digest}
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
        Self {
            root,
            manager,
            meta,
            prepared,
        }
    }

    fn stale_mods(&self) -> u64 {
        let output = Command::new(umml())
            .arg("status")
            .arg("--json")
            .arg("--manager")
            .arg(&self.manager)
            .output()
            .expect("run umml status");
        assert!(
            output.status.success(),
            "status exited with {:?}: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8_lossy(&output.stdout);
        let value: serde_json::Value = serde_json::from_str(text.trim()).expect("status json");
        value
            .get("stale_mods")
            .and_then(|item| item.as_u64())
            .unwrap_or_else(|| panic!("status must report stale_mods: {text}"))
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn status_reports_stale_prepared_mods() {
    let library = Library::new("stale");
    assert_eq!(library.stale_mods(), 0, "a fresh receipt is not stale");

    fs::write(&library.meta, b"metadata-v2-after-patch").expect("patch metadata");
    assert_eq!(
        library.stale_mods(),
        1,
        "a metadata change after prepare makes the mod stale"
    );

    fs::write(&library.meta, b"metadata-v1").expect("restore metadata");
    assert_eq!(
        library.stale_mods(),
        0,
        "restoring the metadata clears the stale mark"
    );

    let receipt = library.prepared.join(umml_core::receipt::FILE_NAME);
    let text = fs::read_to_string(&receipt).expect("receipt");
    fs::write(&receipt, &text[..text.len() / 2]).expect("truncate receipt");
    assert_eq!(library.stale_mods(), 1, "a corrupt receipt is stale");
}
