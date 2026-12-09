//! Run a behaviour fixture against the Rust implementation.
//!
//! Materialises the fixture template exactly as the Python harness does
//! (JSON-escaped substitution into contents, raw substitution into path
//! components), runs the operation, and compares the frozen expectations.
//!
//! Operations:
//!   engine_apply       apply an empty profile (recovery + commit)
//!   restore_baseline   restore one path, refusing a stale baseline
//!
//!     cargo run --bin fixture_runner -- ../fixtures/interrupted-recovery

use serde_json::Value;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use umml_core::apply::{apply_claims, apply_empty, ApplyReport};
use umml_core::claims;
use umml_core::deploy;
use umml_core::diagnose;
use umml_core::safety::{normalize_relative_path, path_under, sha256_file};
use umml_core::scope::DeploymentScope;
use umml_core::target::TargetId;

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().collect();
    if arguments.len() != 2 {
        eprintln!("usage: fixture_runner <fixture-dir>");
        return ExitCode::from(2);
    }
    let fixture = PathBuf::from(&arguments[1]);
    match run(&fixture) {
        Ok(failures) if failures.is_empty() => {
            println!("PASS {}", fixture.display());
            ExitCode::SUCCESS
        }
        Ok(failures) => {
            println!("FAIL {}", fixture.display());
            for failure in failures {
                println!("  - {failure}");
            }
            ExitCode::FAILURE
        }
        Err(error) => {
            println!("ERROR {}: {error}", fixture.display());
            ExitCode::FAILURE
        }
    }
}

fn run(fixture: &Path) -> io::Result<Vec<String>> {
    let command: Value = read_json(&fixture.join("command.json"))?;
    let expected_tree = read_json(&fixture.join("expect/tree.json"))?;
    let expected_state = read_optional_json(&fixture.join("expect/state.json"))?;
    let expected_error = read_optional_json(&fixture.join("expect/error.json"))?;
    let expected_result = read_optional_json(&fixture.join("expect/result.json"))?;

    let operation = command
        .get("operation")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    let work = env::temp_dir().join(format!(
        "umml-rust-fixture-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default()
    ));
    let _ = fs::remove_dir_all(&work);

    let game = work.join("game");
    let manager = work.join("manager");
    let dat = game.join("Persistent").join("dat");
    let meta = work.join("meta");
    fs::create_dir_all(&dat)?;
    fs::create_dir_all(&manager)?;
    if fixture.join("meta").is_file() {
        fs::copy(fixture.join("meta"), &meta)?;
    }

    if fixture.join("input/game").is_dir() {
        materialize(&fixture.join("input/game"), &game, &[], &[])?;
    }
    let target = TargetId::of_path(&dat)?;

    let values = vec![
        ("{{DAT}}".to_string(), canonical(&dat)),
        ("{{TARGET_ID}}".to_string(), target.as_str().to_string()),
        (
            "{{PREPARED}}".to_string(),
            work.join("prepared").to_string_lossy().into_owned(),
        ),
    ];
    let escaped: Vec<(String, String)> = values
        .iter()
        .map(|(key, value)| (key.clone(), escape_json(value)))
        .collect();
    if fixture.join("input/manager").is_dir() {
        materialize(&fixture.join("input/manager"), &manager, &values, &escaped)?;
    }
    if fixture.join("input/prepared").is_dir() {
        materialize(
            &fixture.join("input/prepared"),
            &work.join("prepared"),
            &values,
            &escaped,
        )?;
    }

    let expected_diagnosis = read_optional_json(&fixture.join("expect/diagnosis.json"))?;
    let known_targets: Vec<String> = if fixture.join("input/known-targets.json").is_file() {
        let value = read_json(&fixture.join("input/known-targets.json"))?;
        serde_json::from_value(value)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?
    } else {
        Vec::new()
    };

    let mut failures: Vec<String> = Vec::new();

    let outcome: Result<(), String> = match operation.as_str() {
        "engine_apply_empty" => match apply_empty(&manager, &dat) {
            Ok(report) => {
                if let Some(expected) = &expected_result {
                    compare_result(expected, &report, &mut failures);
                }
                Ok(())
            }
            Err(error) => Err(error.to_string()),
        },
        "engine_apply" => {
            let profile = command
                .get("profile")
                .and_then(Value::as_str)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing profile"))?;
            let result = match claims::resolve(
                &manager,
                profile,
                command.get("region").and_then(Value::as_str).unwrap_or(""),
            ) {
                Ok(resolution) => apply_claims(&manager, &dat, &work.join("meta"), &resolution),
                Err(error) => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        error.to_string(),
                    ))
                }
            };
            match result {
                Ok(report) => {
                    if let Some(expected) = &expected_result {
                        compare_result(expected, &report, &mut failures);
                    }
                    Ok(())
                }
                Err(error) => Err(error.to_string()),
            }
        }
        "restore_baseline" => {
            let relative = command
                .get("relative")
                .and_then(Value::as_str)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing relative"))?
                .to_string();
            match DeploymentScope::current(&dat, &meta) {
                Ok(scope) => {
                    let installed = command
                        .get("expected_installed")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    match path_under(&dat, &relative) {
                        Ok(path) => deploy::restore(
                            &manager,
                            scope.target(),
                            &relative,
                            &path,
                            installed.as_deref(),
                        )
                        .map(|_| ())
                        .map_err(|error| error.to_string()),
                        Err(error) => Err(error.to_string()),
                    }
                }
                Err(error) => Err(error.to_string()),
            }
        }
        "diagnose" => {
            let index = diagnose::KnownTargets::new(known_targets);
            match diagnose::diagnose(&manager, &index) {
                Ok(report) => {
                    if let Some(expected) = &expected_diagnosis {
                        compare_diagnosis(expected, &report, &mut failures);
                    }
                    Ok(())
                }
                Err(error) => Err(error.to_string()),
            }
        }
        other => Err(format!("unsupported operation {other:?}")),
    };

    match (&expected_error, outcome) {
        (Some(expected), Err(message)) => {
            let needle = expected
                .get("contains")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !message.contains(needle) {
                failures.push(format!(
                    "error mismatch: expected text containing {needle:?}, got {message:?}"
                ));
            }
        }
        (Some(expected), Ok(())) => {
            let needle = expected
                .get("contains")
                .and_then(Value::as_str)
                .unwrap_or("");
            failures.push(format!(
                "expected an error containing {needle:?}, but the operation succeeded"
            ));
        }
        (None, Err(message)) => failures.push(format!("unexpected error: {message}")),
        (None, Ok(())) => {}
    }

    compare_tree(&expected_tree, &dat, &mut failures)?;
    if let Some(state) = &expected_state {
        compare_state(state, &manager, &mut failures)?;
    }

    finish(&work, failures)
}

fn finish(work: &Path, failures: Vec<String>) -> io::Result<Vec<String>> {
    if env::var_os("UMML_KEEP_FIXTURE").is_some() {
        println!("kept fixture tree: {}", work.display());
    } else {
        let _ = fs::remove_dir_all(work);
    }
    Ok(failures)
}

fn compare_result(expected: &Value, report: &ApplyReport, failures: &mut Vec<String>) {
    let Some(map) = expected.get("result").and_then(Value::as_object) else {
        failures.push("expect/result.json has no result object".to_string());
        return;
    };
    for (field, value) in map {
        let expected_number = value.as_u64().unwrap_or(u64::MAX);
        let actual = match field.as_str() {
            "installed" => report.installed as u64,
            "restored" => report.restored as u64,
            "unchanged" => report.unchanged as u64,
            "recovered_transactions" => report.recovered_transactions as u64,
            "imported_baselines" => report.imported_baselines as u64,
            other => {
                failures.push(format!("unknown result field {other:?}"));
                continue;
            }
        };
        if actual != expected_number {
            failures.push(format!("{field}: expected {expected_number}, got {actual}"));
        }
    }
}

fn compare_diagnosis(
    expected: &Value,
    report: &[diagnose::FileDiagnosis],
    failures: &mut Vec<String>,
) {
    let Some(map) = expected.as_object() else {
        failures.push("expect/diagnosis.json is not an object".to_string());
        return;
    };
    for (relative, fields) in map {
        let Some(fields) = fields.as_object() else {
            continue;
        };
        let Some(found) = report.iter().find(|item| &item.relative == relative) else {
            failures.push(format!("missing diagnosis for {relative}"));
            continue;
        };
        if let Some(wanted) = fields.get("owner").and_then(Value::as_str) {
            if found.owner != wanted {
                failures.push(format!(
                    "owner for {relative}: expected {wanted:?}, got {:?}",
                    found.owner
                ));
            }
        }
        if let Some(wanted) = fields.get("mod_version").and_then(Value::as_str) {
            if found.mod_version != wanted {
                failures.push(format!(
                    "mod_version for {relative}: expected {wanted:?}, got {:?}",
                    found.mod_version
                ));
            }
        }
        if let Some(wanted) = fields.get("target").and_then(Value::as_str) {
            if found.target.as_str() != wanted {
                failures.push(format!(
                    "target for {relative}: expected {wanted:?}, got {:?}",
                    found.target.as_str()
                ));
            }
        }
    }
}

fn compare_tree(expected: &Value, dat: &Path, failures: &mut Vec<String>) -> io::Result<()> {
    let Some(map) = expected.as_object() else {
        failures.push("expect/tree.json is not an object".to_string());
        return Ok(());
    };
    for (relative, value) in map {
        let digest = value.as_str().unwrap_or_default();
        let normalized = match normalize_relative_path(relative) {
            Ok(path) => path,
            Err(error) => {
                failures.push(format!("invalid fixture path {relative:?}: {error}"));
                continue;
            }
        };
        let path = match path_under(dat, &normalized) {
            Ok(path) => path,
            Err(error) => {
                failures.push(format!("invalid fixture path {relative:?}: {error}"));
                continue;
            }
        };
        if !path.is_file() {
            failures.push(format!("missing target file: {relative}"));
            continue;
        }
        let actual = sha256_file(&path)?;
        if actual != digest {
            failures.push(format!(
                "hash mismatch for {relative}: expected {digest}, got {actual}"
            ));
        }
    }
    Ok(())
}

fn compare_state(expected: &Value, manager: &Path, failures: &mut Vec<String>) -> io::Result<()> {
    if expected.get("transactions_empty") == Some(&Value::Bool(true)) {
        let transactions = manager.join("transactions");
        let leftovers: Vec<String> = if transactions.is_dir() {
            fs::read_dir(&transactions)?
                .filter_map(|entry| entry.ok())
                .filter(|entry| entry.path().is_dir())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        } else {
            Vec::new()
        };
        if !leftovers.is_empty() {
            failures.push(format!("transactions not cleaned: {leftovers:?}"));
        }
    }
    Ok(())
}

fn materialize(
    source: &Path,
    destination: &Path,
    values: &[(String, String)],
    escaped: &[(String, String)],
) -> io::Result<()> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let mut name = entry.file_name().to_string_lossy().into_owned();
        for (key, value) in values {
            name = name.replace(key, value);
        }
        let target = destination.join(&name);
        if entry.file_type()?.is_dir() {
            fs::create_dir_all(&target)?;
            materialize(&entry.path(), &target, values, escaped)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut data = fs::read(entry.path())?;
            for (key, value) in escaped {
                data = replace_bytes(&data, key.as_bytes(), value.as_bytes());
            }
            fs::write(&target, data)?;
        }
    }
    Ok(())
}

fn replace_bytes(haystack: &[u8], needle: &[u8], replacement: &[u8]) -> Vec<u8> {
    if needle.is_empty() {
        return haystack.to_vec();
    }
    let mut output = Vec::with_capacity(haystack.len());
    let mut index = 0;
    while index < haystack.len() {
        if haystack[index..].starts_with(needle) {
            output.extend_from_slice(replacement);
            index += needle.len();
        } else {
            output.push(haystack[index]);
            index += 1;
        }
    }
    output
}

fn read_json(path: &Path) -> io::Result<Value> {
    let text = fs::read_to_string(path)?;
    serde_json::from_str(&text).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn read_optional_json(path: &Path) -> io::Result<Option<Value>> {
    if !path.is_file() {
        return Ok(None);
    }
    read_json(path).map(Some)
}

fn escape_json(value: &str) -> String {
    let quoted = serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_string());
    quoted[1..quoted.len().saturating_sub(1)].to_string()
}

fn canonical(path: &Path) -> String {
    fs::canonicalize(path)
        .map(|resolved| {
            let text = resolved.to_string_lossy().into_owned();
            text.strip_prefix(r"\\?\UNC\")
                .map(|rest| format!(r"\\{rest}"))
                .or_else(|| text.strip_prefix(r"\\?\").map(str::to_string))
                .unwrap_or(text)
        })
        .unwrap_or_else(|_| path.to_string_lossy().into_owned())
}
