//! Receipt for prepared outputs: which inputs produced them.
//!
//! A prepared mod is derived data: it depends on the source package, the game
//! metadata and the code that mapped targets. The receipt records that triple so
//! a prepared output that no longer matches its inputs is detected instead of
//! being installed.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const FILE_NAME: &str = "receipt.json";
pub const SCHEMA: u32 = 1;
/// Bump when the same inputs could produce different prepared bytes.
pub const PREPARE_REVISION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PreparedReceipt {
    pub schema: u32,
    pub mod_id: String,
    pub version: String,
    pub source_sha256: String,
    pub metadata_fingerprint: String,
    pub rule_revision: u32,
    pub app_version: String,
    /// target -> sha256 of the prepared artifact (same map as the record's `files`).
    pub files: BTreeMap<String, String>,
}

/// sha256 of the source tree: files sorted by relative path with `/` separators;
/// for each file: relative path + NUL + lowercase sha256 of its bytes + LF.
pub fn source_sha256(source: &Path) -> io::Result<String> {
    if !source.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("source folder not found: {}", source.display()),
        ));
    }
    let mut files = BTreeMap::new();
    collect(source, source, &mut files)?;
    let mut hasher = Sha256::new();
    for (relative, path) in files {
        hasher.update(relative.as_bytes());
        hasher.update([0u8]);
        hasher.update(crate::safety::sha256_file(&path)?.as_bytes());
        hasher.update(b"\n");
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    Ok(hex)
}

fn collect(
    root: &Path,
    directory: &Path,
    files: &mut BTreeMap<String, PathBuf>,
) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if path.is_dir() {
            collect(root, &path, files)?;
        } else if path.is_file() {
            let relative = path
                .strip_prefix(root)
                .map_err(|error| io::Error::other(error.to_string()))?;
            let key = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            files.insert(key, path);
        }
    }
    Ok(())
}

/// Write `receipt.json` inside `prepared_root` atomically.
pub fn write(prepared_root: &Path, receipt: &PreparedReceipt) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(receipt)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    crate::safety::atomic_write(&prepared_root.join(FILE_NAME), &bytes)
}

/// Read and validate schema. Err(String) when missing, truncated, invalid JSON or unknown schema.
pub fn read(prepared_root: &Path) -> Result<PreparedReceipt, String> {
    let path = prepared_root.join(FILE_NAME);
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let receipt: PreparedReceipt = serde_json::from_str(&text)
        .map_err(|error| format!("invalid receipt {}: {error}", path.display()))?;
    if receipt.schema != SCHEMA {
        return Err(format!(
            "unknown receipt schema {} in {} (expected {SCHEMA})",
            receipt.schema,
            path.display()
        ));
    }
    Ok(receipt)
}

/// Compare a receipt with the inputs observed now. `app_version` is NOT compared.
pub fn is_current(
    receipt: &PreparedReceipt,
    mod_id: &str,
    version: &str,
    source_sha256: &str,
    metadata_fingerprint: &str,
    files: &BTreeMap<String, String>,
) -> bool {
    receipt.schema == SCHEMA
        && receipt.mod_id == mod_id
        && receipt.version == version
        && receipt.source_sha256 == source_sha256
        && receipt.metadata_fingerprint == metadata_fingerprint
        && receipt.rule_revision == PREPARE_REVISION
        && &receipt.files == files
}

/// Compare a parsed receipt with inputs already measured. Same contract as
/// `verify_prepared`, for callers that hashed the source tree for another reason.
pub fn verify_inputs(
    receipt: &PreparedReceipt,
    mod_id: &str,
    version: &str,
    source_sha256: &str,
    metadata_fingerprint: &str,
    files: &BTreeMap<String, String>,
) -> Result<(), String> {
    if is_current(
        receipt,
        mod_id,
        version,
        source_sha256,
        metadata_fingerprint,
        files,
    ) {
        return Ok(());
    }
    let mut reasons = Vec::new();
    if receipt.mod_id != mod_id || receipt.version != version {
        reasons.push("record changed".to_string());
    }
    if receipt.metadata_fingerprint != metadata_fingerprint {
        reasons.push("metadata changed".to_string());
    }
    if receipt.source_sha256 != source_sha256 {
        reasons.push("source changed".to_string());
    }
    if receipt.rule_revision != PREPARE_REVISION {
        reasons.push("prepare revision changed".to_string());
    }
    if &receipt.files != files {
        reasons.push("prepared files changed".to_string());
    }
    if receipt.schema != SCHEMA {
        reasons.push("receipt schema changed".to_string());
    }
    if reasons.is_empty() {
        reasons.push("receipt does not match".to_string());
    }
    Err(format!(
        "prepared output is stale: {}",
        reasons.join(", ")
    ))
}

/// Read the receipt in `prepared_path`, hash `source_path` and compare everything.
/// Ok(()) only when the receipt exists, parses, and matches the current inputs.
pub fn verify_prepared(
    prepared_path: &str,
    source_path: &str,
    mod_id: &str,
    version: &str,
    files: &BTreeMap<String, String>,
    metadata_fingerprint: &str,
) -> Result<(), String> {
    let receipt = read(Path::new(prepared_path))
        .map_err(|error| format!("receipt missing or unreadable: {error}"))?;
    let source_sha256 = source_sha256(Path::new(source_path))
        .map_err(|error| format!("source unreadable: {error}"))?;
    verify_inputs(
        &receipt,
        mod_id,
        version,
        &source_sha256,
        metadata_fingerprint,
        files,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Layout {
        root: PathBuf,
    }

    impl Layout {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("umml-receipt-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("root");
            Self { root }
        }

        fn source(&self, files: &[(&str, &[u8])]) -> PathBuf {
            let source = self.root.join("source");
            for (relative, bytes) in files {
                let path = source.join(relative);
                fs::create_dir_all(path.parent().expect("parent")).expect("source dir");
                fs::write(path, bytes).expect("source file");
            }
            source
        }
    }

    impl Drop for Layout {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn sample(files: BTreeMap<String, String>) -> PreparedReceipt {
        PreparedReceipt {
            schema: SCHEMA,
            mod_id: "m1".to_string(),
            version: "1".to_string(),
            source_sha256: "aa".repeat(32),
            metadata_fingerprint: "bb".repeat(32),
            rule_revision: PREPARE_REVISION,
            app_version: "0.0.0".to_string(),
            files,
        }
    }

    fn map(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn digest_is_deterministic_and_sensitive_to_content_and_name() {
        let layout = Layout::new("digest");
        let source = layout.source(&[("nested/a.bin", b"one"), ("b.bin", b"two")]);
        let first = source_sha256(&source).expect("digest");
        let second = source_sha256(&source).expect("digest");
        assert_eq!(first, second, "the same tree must digest the same");

        fs::write(source.join("nested/a.bin"), b"changed").expect("change content");
        let by_content = source_sha256(&source).expect("digest");
        assert_ne!(first, by_content, "content change must move the digest");

        fs::rename(source.join("b.bin"), source.join("c.bin")).expect("rename");
        let by_name = source_sha256(&source).expect("digest");
        assert_ne!(first, by_name, "file name change must move the digest");
    }

    #[test]
    fn missing_source_is_not_found() {
        let layout = Layout::new("missing");
        let error = source_sha256(&layout.root.join("nope")).expect_err("must fail");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn roundtrips_write_and_read() {
        let layout = Layout::new("roundtrip");
        let receipt = sample(map(&[("dd/a", "cc")]));
        write(&layout.root, &receipt).expect("write");
        let loaded = read(&layout.root).expect("read");
        assert_eq!(loaded, receipt);
        assert!(layout.root.join(FILE_NAME).is_file());
    }

    #[test]
    fn a_truncated_receipt_is_an_error() {
        let layout = Layout::new("truncated");
        write(&layout.root, &sample(map(&[]))).expect("write");
        let path = layout.root.join(FILE_NAME);
        let text = fs::read_to_string(&path).expect("read");
        fs::write(&path, &text[..text.len() / 2]).expect("truncate");
        assert!(read(&layout.root).is_err());
    }

    #[test]
    fn an_unknown_schema_is_an_error() {
        let layout = Layout::new("schema");
        let mut receipt = sample(map(&[]));
        receipt.schema = SCHEMA + 1;
        write(&layout.root, &receipt).expect("write");
        let error = read(&layout.root).expect_err("must fail");
        assert!(error.contains("schema"), "{error}");
    }

    #[test]
    fn is_current_compares_every_input() {
        let files = map(&[("dd/a", "cc")]);
        let receipt = sample(files.clone());
        assert!(is_current(&receipt, "m1", "1", &"aa".repeat(32), &"bb".repeat(32), &files));

        assert!(!is_current(&receipt, "m2", "1", &"aa".repeat(32), &"bb".repeat(32), &files));
        assert!(!is_current(&receipt, "m1", "2", &"aa".repeat(32), &"bb".repeat(32), &files));
        assert!(!is_current(&receipt, "m1", "1", &"dd".repeat(32), &"bb".repeat(32), &files));
        assert!(!is_current(&receipt, "m1", "1", &"aa".repeat(32), &"ee".repeat(32), &files));
        let mut revised = receipt.clone();
        revised.rule_revision = PREPARE_REVISION + 1;
        assert!(!is_current(&revised, "m1", "1", &"aa".repeat(32), &"bb".repeat(32), &files));
        let other_files = map(&[("dd/a", "ff")]);
        assert!(!is_current(&receipt, "m1", "1", &"aa".repeat(32), &"bb".repeat(32), &other_files));
    }

    #[test]
    fn verify_prepared_accepts_a_matching_receipt() {
        let layout = Layout::new("verify-ok");
        let source = layout.source(&[("file.bin", b"source")]);
        let prepared = layout.root.join("prepared");
        let source_digest = source_sha256(&source).expect("digest");
        let files = map(&[("dd/a", "cc")]);
        let receipt = PreparedReceipt {
            source_sha256: source_digest.clone(),
            files: files.clone(),
            ..sample(files.clone())
        };
        write(&prepared, &receipt).expect("write");
        let outcome = verify_prepared(
            &prepared.to_string_lossy(),
            &source.to_string_lossy(),
            "m1",
            "1",
            &files,
            &"bb".repeat(32),
        );
        assert_eq!(outcome, Ok(()));
    }

    #[test]
    fn verify_prepared_refuses_missing_receipt_and_changed_metadata() {
        let layout = Layout::new("verify-stale");
        let source = layout.source(&[("file.bin", b"source")]);
        let prepared = layout.root.join("prepared");
        let files = map(&[("dd/a", "cc")]);

        let missing = verify_prepared(
            &prepared.to_string_lossy(),
            &source.to_string_lossy(),
            "m1",
            "1",
            &files,
            &"bb".repeat(32),
        )
        .expect_err("missing receipt must fail");
        assert!(missing.starts_with("receipt missing or unreadable:"), "{missing}");

        let receipt = PreparedReceipt {
            source_sha256: source_sha256(&source).expect("digest"),
            files: files.clone(),
            ..sample(files.clone())
        };
        write(&prepared, &receipt).expect("write");
        let stale = verify_prepared(
            &prepared.to_string_lossy(),
            &source.to_string_lossy(),
            "m1",
            "1",
            &files,
            &"ff".repeat(32),
        )
        .expect_err("metadata change must fail");
        assert!(stale.starts_with("prepared output is stale:"), "{stale}");
        assert!(stale.contains("metadata changed"), "{stale}");
    }
}
