//! Read-only diagnosis of installed mods against the current game metadata.
//!
//! Every rule is versioned so a finding always names the rule and the revision
//! that produced it, and a "not covered" answer stays separate from "ok": a
//! missing database must never read as a clean library.
//!
//! Nothing here writes to the manager or to the game folder.
//!
//! Cost: one hash of each mod's source tree per diagnosis, shared by the
//! `stale-prepared` rule and the cache key. Callers that poll should cache by
//! `HealthReport::cache_key`.

use crate::claims::{ProfileRecord, Record};
use crate::meta::Metadata;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::Path;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RuleInfo {
    pub id: String,
    pub revision: u32,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Finding {
    pub mod_id: String,
    pub target: Option<String>,
    pub rule_id: String,
    pub rule_revision: u32,
    pub evidence: String,
    pub symptom: String,
    /// "low", "medium" or "high".
    pub risk: String,
    /// Why the manager would refuse this target when applying, if it would.
    pub refusal_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct NotCovered {
    pub mod_id: String,
    pub target: Option<String>,
    pub rule_id: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ModHealth {
    pub mod_id: String,
    pub name: String,
    pub version: String,
    /// Profiles that enable this mod. Empty means installed but disabled everywhere.
    pub enabled_in: Vec<String>,
    pub findings: Vec<Finding>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HealthReport {
    /// Empty when no metadata database could be opened.
    pub metadata_fingerprint: String,
    pub rules: Vec<RuleInfo>,
    pub mods: Vec<ModHealth>,
    pub not_covered: Vec<NotCovered>,
    /// Key for a caller-side cache: sha256 over metadata fingerprint, every rule
    /// id@revision, and every mod's id/version/files/source digest/prepared path.
    pub cache_key: String,
}

pub struct Rule {
    pub id: &'static str,
    pub revision: u32,
    pub description: &'static str,
    pub check: fn(&Context<'_>) -> RuleOutcome,
}

#[derive(Default)]
pub struct RuleOutcome {
    pub findings: Vec<Finding>,
    pub not_covered: Vec<NotCovered>,
}

pub struct Context<'a> {
    pub record: &'a Record,
    pub metadata: Option<&'a Metadata>,
    pub metadata_fingerprint: &'a str,
    /// sha256 of the mod's source tree, or `None` when it could not be read.
    pub source_digest: Option<&'a str>,
}

pub const STALE_PREPARED_REVISION: u32 = 1;
pub const MISSING_TARGET_REVISION: u32 = 1;

pub const RULES: &[Rule] = &[
    Rule {
        id: "stale-prepared",
        revision: STALE_PREPARED_REVISION,
        description: "the prepared output matches its receipt and current inputs",
        check: check_stale_prepared,
    },
    Rule {
        id: "missing-target",
        revision: MISSING_TARGET_REVISION,
        description: "every bundle target exists in the current game metadata",
        check: check_missing_target,
    },
];

/// Diagnose every record. Never writes.
pub fn diagnose(
    records: &[Record],
    profiles: &[ProfileRecord],
    metadata: Option<&Metadata>,
    metadata_fingerprint: &str,
) -> HealthReport {
    let rules: Vec<RuleInfo> = RULES
        .iter()
        .map(|rule| RuleInfo {
            id: rule.id.to_string(),
            revision: rule.revision,
            description: rule.description.to_string(),
        })
        .collect();

    // Hash each source tree once; the rule and the cache key both read the digest.
    let digests: Vec<Option<String>> = records
        .iter()
        .map(|record| crate::receipt::source_sha256(Path::new(&record.source_path)).ok())
        .collect();

    let mut mods = Vec::with_capacity(records.len());
    let mut not_covered = Vec::new();
    for (index, record) in records.iter().enumerate() {
        let context = Context {
            record,
            metadata,
            metadata_fingerprint,
            source_digest: digests[index].as_deref(),
        };
        let mut findings = Vec::new();
        for rule in RULES {
            let outcome = (rule.check)(&context);
            findings.extend(outcome.findings);
            not_covered.extend(outcome.not_covered);
        }
        let enabled_in = profiles
            .iter()
            .filter(|profile| profile.enabled.iter().any(|id| id == &record.id))
            .map(|profile| profile.name.clone())
            .collect();
        mods.push(ModHealth {
            mod_id: record.id.clone(),
            name: record.name.clone(),
            version: record.version.clone(),
            enabled_in,
            findings,
        });
    }

    let cache_key = cache_key(records, &digests, metadata_fingerprint);
    HealthReport {
        metadata_fingerprint: metadata_fingerprint.to_string(),
        rules,
        mods,
        not_covered,
        cache_key,
    }
}

/// A record that was never prepared is not stale, and without a metadata
/// fingerprint the comparison cannot be made, which is reported as not covered.
fn check_stale_prepared(context: &Context<'_>) -> RuleOutcome {
    let record = context.record;
    if record.files.is_empty() || record.prepared_path.is_empty() {
        return RuleOutcome::default();
    }
    if context.metadata_fingerprint.is_empty() {
        return RuleOutcome {
            findings: Vec::new(),
            not_covered: vec![NotCovered {
                mod_id: record.id.clone(),
                target: None,
                rule_id: "stale-prepared".to_string(),
                reason: "metadata database not available".to_string(),
            }],
        };
    }
    let checked = crate::receipt::read(Path::new(&record.prepared_path))
        .map_err(|error| format!("receipt missing or unreadable: {error}"))
        .and_then(|receipt| {
            let Some(source_digest) = context.source_digest else {
                return Err("source unreadable".to_string());
            };
            crate::receipt::verify_inputs(
                &receipt,
                &record.id,
                &record.version,
                source_digest,
                context.metadata_fingerprint,
                &record.files,
            )
        });
    match checked {
        Ok(()) => RuleOutcome::default(),
        Err(reason) => RuleOutcome {
            findings: vec![Finding {
                mod_id: record.id.clone(),
                target: None,
                rule_id: "stale-prepared".to_string(),
                rule_revision: STALE_PREPARED_REVISION,
                evidence: reason,
                symptom: "the prepared output no longer matches the current inputs".to_string(),
                risk: "medium".to_string(),
                refusal_reason: Some("prepared output is stale; run prepare".to_string()),
            }],
            not_covered: Vec::new(),
        },
    }
}

/// Bundle names are compared exactly: a target that only shares a prefix with
/// an existing bundle is a different target, not a near match.
fn check_missing_target(context: &Context<'_>) -> RuleOutcome {
    let record = context.record;
    if record.files.is_empty() {
        return RuleOutcome::default();
    }
    let Some(metadata) = context.metadata else {
        return RuleOutcome {
            findings: Vec::new(),
            not_covered: vec![NotCovered {
                mod_id: record.id.clone(),
                target: None,
                rule_id: "missing-target".to_string(),
                reason: "metadata database not available".to_string(),
            }],
        };
    };
    let short_fingerprint: String = context.metadata_fingerprint.chars().take(8).collect();
    let mut outcome = RuleOutcome::default();
    for target in record.files.keys() {
        if target.starts_with("@root/") {
            outcome.not_covered.push(NotCovered {
                mod_id: record.id.clone(),
                target: Some(target.clone()),
                rule_id: "missing-target".to_string(),
                reason: "@root file patches are not covered by the metadata index".to_string(),
            });
            continue;
        }
        let bundle = target.rsplit('/').next().unwrap_or(target);
        match metadata.assets_in_bundle(bundle) {
            Ok(assets) if !assets.is_empty() => {}
            Ok(_) => outcome.findings.push(Finding {
                mod_id: record.id.clone(),
                target: Some(target.clone()),
                rule_id: "missing-target".to_string(),
                rule_revision: MISSING_TARGET_REVISION,
                evidence: format!("metadata {short_fingerprint} has no asset for bundle {bundle}"),
                symptom: "the target no longer exists in this game build".to_string(),
                risk: "high".to_string(),
                refusal_reason: Some("target is not in the current metadata".to_string()),
            }),
            Err(error) => outcome.not_covered.push(NotCovered {
                mod_id: record.id.clone(),
                target: Some(target.clone()),
                rule_id: "missing-target".to_string(),
                reason: format!("metadata query failed: {error}"),
            }),
        }
    }
    outcome
}

/// sha256 over the inputs a caller would rebuild the report from: the metadata
/// fingerprint, every rule and revision, and every record's identity and files.
fn cache_key(records: &[Record], digests: &[Option<String>], metadata_fingerprint: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(metadata_fingerprint.as_bytes());
    hasher.update(b"\n");
    for rule in RULES {
        hasher.update(format!("{}@{}\n", rule.id, rule.revision).as_bytes());
    }
    let mut ordered: Vec<(&Record, &str)> = records
        .iter()
        .zip(digests.iter())
        .map(|(record, digest)| (record, digest.as_deref().unwrap_or("-")))
        .collect();
    ordered.sort_by(|left, right| left.0.id.cmp(&right.0.id));
    for (record, source_digest) in ordered {
        let files = serde_json::to_string(&record.files).unwrap_or_default();
        hasher.update(
            format!(
                "{}|{}|{}|{}|{}|{}\n",
                record.id,
                record.version,
                files,
                source_digest,
                record.prepared_path,
                record.source_path
            )
            .as_bytes(),
        );
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claims::{Record, SourceSpec};
    use crate::meta::{MetadataKey, DEFAULT_GLOBAL_KEY};
    use std::collections::BTreeMap;
    use std::ffi::CString;
    use std::fs;
    use std::os::raw::{c_char, c_int, c_void};
    use std::path::{Path, PathBuf};
    use std::ptr;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const SQLITE_OK: c_int = 0;
    static NEXT: AtomicUsize = AtomicUsize::new(0);

    extern "C" {
        fn sqlite3_open(filename: *const c_char, db: *mut *mut c_void) -> c_int;
        fn sqlite3_exec(
            db: *mut c_void,
            sql: *const c_char,
            callback: *const c_void,
            argument: *mut c_void,
            error: *mut *mut c_char,
        ) -> c_int;
        fn sqlite3_close(db: *mut c_void) -> c_int;
    }

    struct Scratch {
        root: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Self {
            let serial = NEXT.fetch_add(1, Ordering::SeqCst);
            let root = std::env::temp_dir().join(format!(
                "umml-health-{name}-{}-{serial}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("root");
            Self { root }
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    /// A plain metadata database holding one row per bundle in `bundles`.
    fn plain_metadata(path: &Path, bundles: &[&str]) {
        let text = CString::new(path.to_string_lossy().replace('\\', "/")).expect("path");
        let mut handle: *mut c_void = ptr::null_mut();
        let opened = unsafe { sqlite3_open(text.as_ptr(), &mut handle) };
        assert_eq!(opened, SQLITE_OK, "open plain metadata");
        let mut sql = String::from("create table a (n text, h text, e integer);");
        for (index, bundle) in bundles.iter().enumerate() {
            sql.push_str(&format!(
                " insert into a values ('asset{index}', '{bundle}', 0);"
            ));
        }
        let statement = CString::new(sql).expect("sql");
        let code = unsafe {
            sqlite3_exec(
                handle,
                statement.as_ptr(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        unsafe { sqlite3_close(handle) };
        assert_eq!(code, SQLITE_OK, "create table a");
    }

    fn open_metadata(path: &Path) -> Metadata {
        let key = MetadataKey::parse(DEFAULT_GLOBAL_KEY).expect("key");
        Metadata::open(path, &key).expect("open metadata")
    }

    fn files(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    fn record(id: &str, entries: &[(&str, &str)]) -> Record {
        Record {
            id: id.to_string(),
            name: format!("Mod {id}"),
            version: "1".to_string(),
            regions: Vec::new(),
            prepared_path: String::new(),
            files: files(entries),
            package_type: String::new(),
            source_path: String::new(),
            source: None::<SourceSpec>,
            compatibility: None,
            option_groups: BTreeMap::new(),
        }
    }

    fn profile(name: &str, enabled: &[&str]) -> ProfileRecord {
        ProfileRecord {
            name: name.to_string(),
            enabled: enabled.iter().map(|id| id.to_string()).collect(),
            region: "global".to_string(),
            installation_key: String::new(),
            options: BTreeMap::new(),
        }
    }

    fn listing(root: &Path) -> Vec<(String, u64)> {
        let mut entries = Vec::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(directory) = pending.pop() {
            for entry in fs::read_dir(&directory).expect("read dir") {
                let path = entry.expect("entry").path();
                let relative = path
                    .strip_prefix(root)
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

    #[test]
    fn a_target_missing_from_the_metadata_is_a_finding() {
        let scratch = Scratch::new("missing");
        let database = scratch.root.join("meta");
        plain_metadata(&database, &["ab"]);
        let metadata = open_metadata(&database);

        let record = record("m1", &[("ab/abZZZ", "aa")]);
        let report = diagnose(
            &[record],
            &[profile("Default", &["m1"])],
            Some(&metadata),
            "abcdef1234567890",
        );
        let findings = &report.mods[0].findings;
        assert_eq!(findings.len(), 1, "{findings:?}");
        let finding = &findings[0];
        assert_eq!(finding.rule_id, "missing-target");
        assert_eq!(finding.target.as_deref(), Some("ab/abZZZ"));
        assert!(finding.evidence.contains("abZZZ"), "{}", finding.evidence);
        assert_eq!(finding.risk, "high");
        assert!(finding.refusal_reason.is_some());
        assert!(report.not_covered.is_empty(), "{:?}", report.not_covered);
    }

    #[test]
    fn an_existing_bundle_is_not_a_finding() {
        let scratch = Scratch::new("present");
        let database = scratch.root.join("meta");
        plain_metadata(&database, &["ab"]);
        let metadata = open_metadata(&database);

        let record = record("m1", &[("ab/ab", "aa")]);
        let report = diagnose(
            &[record],
            &[profile("Default", &["m1"])],
            Some(&metadata),
            "abcdef1234567890",
        );
        assert!(report.mods[0].findings.is_empty(), "{:?}", report.mods);
        assert!(report.not_covered.is_empty(), "{:?}", report.not_covered);
    }

    #[test]
    fn a_prefix_sharing_bundle_does_not_satisfy_the_rule() {
        let scratch = Scratch::new("prefix");
        let database = scratch.root.join("meta");
        plain_metadata(&database, &["ab"]);
        let metadata = open_metadata(&database);

        let record = record("m1", &[("ab/abc", "aa")]);
        let report = diagnose(
            &[record],
            &[profile("Default", &["m1"])],
            Some(&metadata),
            "abcdef1234567890",
        );
        let findings = &report.mods[0].findings;
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0].target.as_deref(), Some("ab/abc"));
    }

    #[test]
    fn a_missing_or_mismatched_receipt_is_stale() {
        let scratch = Scratch::new("stale");
        let mut record = record("m1", &[("dd/a", "cc")]);
        record.prepared_path = scratch.root.join("prepared").to_string_lossy().into_owned();

        let report = diagnose(&[record.clone()], &[], None, "abcdef1234567890");
        assert_eq!(report.mods[0].findings.len(), 1, "{:?}", report.mods);
        assert_eq!(report.mods[0].findings[0].rule_id, "stale-prepared");
        assert_eq!(report.mods[0].findings[0].risk, "medium");

        // A valid receipt for another metadata fingerprint is stale too.
        let source = scratch.root.join("source");
        fs::create_dir_all(&source).expect("source");
        fs::write(source.join("file.bin"), b"source").expect("source file");
        let prepared = scratch.root.join("prepared");
        fs::create_dir_all(&prepared).expect("prepared");
        record.source_path = source.to_string_lossy().into_owned();
        let receipt = crate::receipt::PreparedReceipt {
            schema: crate::receipt::SCHEMA,
            mod_id: "m1".to_string(),
            version: "1".to_string(),
            source_sha256: crate::receipt::source_sha256(&source).expect("digest"),
            metadata_fingerprint: "abcdef1234567890".to_string(),
            rule_revision: crate::receipt::PREPARE_REVISION,
            app_version: "0.0.0".to_string(),
            files: record.files.clone(),
        };
        crate::receipt::write(&prepared, &receipt).expect("write receipt");

        let fresh = diagnose(&[record.clone()], &[], None, "abcdef1234567890");
        assert!(fresh.mods[0].findings.is_empty(), "{:?}", fresh.mods);

        let stale = diagnose(&[record.clone()], &[], None, "ff00000000000000");
        let findings = &stale.mods[0].findings;
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0].rule_id, "stale-prepared");
        assert!(findings[0].evidence.contains("metadata changed"), "{findings:?}");

        // Same fingerprint, but the record's files no longer match the receipt.
        let mut edited = record.clone();
        edited.files.insert("dd/a".to_string(), "ee".to_string());
        let changed = diagnose(&[edited], &[], None, "abcdef1234567890");
        let findings = &changed.mods[0].findings;
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0].rule_id, "stale-prepared");
        assert!(findings[0].evidence.contains("prepared files changed"), "{findings:?}");
    }

    #[test]
    fn a_disabled_mod_is_still_diagnosed() {
        let scratch = Scratch::new("disabled");
        let database = scratch.root.join("meta");
        plain_metadata(&database, &["ab"]);
        let metadata = open_metadata(&database);

        let record = record("m1", &[("ab/abZZZ", "aa")]);
        let report = diagnose(
            &[record],
            &[profile("Default", &["other"])],
            Some(&metadata),
            "abcdef1234567890",
        );
        let entry = &report.mods[0];
        assert_eq!(entry.mod_id, "m1");
        assert!(entry.enabled_in.is_empty(), "{:?}", entry.enabled_in);
        assert_eq!(entry.findings.len(), 1, "{:?}", entry.findings);
        assert_eq!(entry.findings[0].rule_id, "missing-target");
    }

    #[test]
    fn root_patches_and_a_missing_metadata_are_not_covered() {
        let scratch = Scratch::new("notcovered");
        let database = scratch.root.join("meta");
        plain_metadata(&database, &["ab"]);
        let metadata = open_metadata(&database);

        let root_patch = record("m1", &[("@root/override.ini", "aa")]);
        let report = diagnose(&[root_patch], &[], Some(&metadata), "abcdef1234567890");
        assert_eq!(report.not_covered.len(), 1, "{:?}", report.not_covered);
        let entry = &report.not_covered[0];
        assert_eq!(entry.mod_id, "m1");
        assert_eq!(entry.rule_id, "missing-target");
        assert_eq!(entry.target.as_deref(), Some("@root/override.ini"));
        assert!(entry.reason.contains("@root"), "{}", entry.reason);
        assert!(report.mods[0].findings.is_empty());

        // Without any database the bundle rule says so instead of claiming ok.
        let bundle_only = record("m2", &[("ab/ab", "aa")]);
        let report = diagnose(&[bundle_only], &[], None, "abcdef1234567890");
        let entry = report
            .not_covered
            .iter()
            .find(|entry| entry.rule_id == "missing-target")
            .expect("not covered");
        assert_eq!(entry.mod_id, "m2");
        assert!(entry.target.is_none());
        assert_eq!(entry.reason, "metadata database not available");
        assert!(report.mods[0].findings.is_empty());

        // A prepared record without a fingerprint cannot be checked either.
        let mut prepared = record("m3", &[("ab/ab", "aa")]);
        prepared.prepared_path = scratch.root.join("prepared").to_string_lossy().into_owned();
        let report = diagnose(&[prepared], &[], None, "");
        let entry = report
            .not_covered
            .iter()
            .find(|entry| entry.rule_id == "stale-prepared")
            .expect("stale-prepared not covered");
        assert_eq!(entry.mod_id, "m3");
        assert_eq!(entry.reason, "metadata database not available");
        assert!(report.mods[0].findings.is_empty());
    }

    #[test]
    fn diagnosis_writes_nothing() {
        let scratch = Scratch::new("readonly");
        let database = scratch.root.join("meta");
        plain_metadata(&database, &["ab"]);
        let metadata = open_metadata(&database);
        let source = scratch.root.join("source");
        fs::create_dir_all(&source).expect("source");
        fs::write(source.join("file.bin"), b"bytes").expect("source file");
        let prepared = scratch.root.join("prepared");
        fs::create_dir_all(&prepared).expect("prepared");
        let mut entry = record("m1", &[("ab/abZZZ", "aa")]);
        entry.source_path = source.to_string_lossy().into_owned();
        entry.prepared_path = prepared.to_string_lossy().into_owned();
        let profiles = [profile("Default", &["m1"])];

        let before = listing(&scratch.root);
        let _ = diagnose(
            &[entry.clone()],
            &profiles,
            Some(&metadata),
            metadata.fingerprint(),
        );
        let after = listing(&scratch.root);
        assert_eq!(before, after, "diagnose must not write anything");
    }

    #[test]
    fn cache_key_is_deterministic_and_tracks_the_fingerprint() {
        let records = [record("b", &[("ab/ab", "aa")]), record("a", &[("cd/cd", "bb")])];
        let first = diagnose(&records, &[], None, "abc");
        let second = diagnose(&records, &[], None, "abc");
        assert_eq!(first.cache_key, second.cache_key);
        assert_eq!(first.cache_key.len(), 64);
        let other = diagnose(&records, &[], None, "def");
        assert_ne!(first.cache_key, other.cache_key);

        // Order of records does not matter: the key is built over ids sorted.
        let reversed = diagnose(
            &[records[1].clone(), records[0].clone()],
            &[],
            None,
            "abc",
        );
        assert_eq!(first.cache_key, reversed.cache_key);
    }
}
