//! Run a behaviour fixture against the Rust implementation.
//!
//! Materialises the fixture template exactly as the Python harness does
//! (JSON-escaped substitution into contents, raw substitution into path
//! components), runs the operation, and compares the frozen expectations.
//!
//!     cargo run --bin fixture_runner -- ../fixtures/interrupted-recovery

use serde_json::Value;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use umml_core::apply::{apply_empty, ApplyReport};
use umml_core::safety::{normalize_relative_path, path_under, sha256_file};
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
    let expected_result = read_json(&fixture.join("expect/result.json"))?;
    let expected_tree = read_json(&fixture.join("expect/tree.json"))?;
    let expected_state = read_json(&fixture.join("expect/state.json"))?;

    let operation = command
        .get("operation")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if operation != "engine_apply" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("unsupported operation {operation:?}"),
        ));
    }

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
    fs::create_dir_all(&dat)?;
    fs::create_dir_all(&manager)?;

    // The game tree has no identifiers in it, so it can be materialised first;
    // the target id can only be computed once the data directory exists.
    materialize(&fixture.join("input/game"), &game, &[], &[])?;
    let target = TargetId::of_path(&dat)?;

    let values = vec![
        ("{{DAT}}".to_string(), canonical(&dat)),
        ("{{TARGET_ID}}".to_string(), target.as_str().to_string()),
    ];
    let escaped: Vec<(String, String)> = values
        .iter()
        .map(|(key, value)| (key.clone(), escape_json(value)))
        .collect();
    materialize(&fixture.join("input/manager"), &manager, &values, &escaped)?;

    let report = apply_empty(&manager, &dat)
        .map_err(|error| io::Error::new(io::ErrorKind::Other, error.to_string()))?;

    let mut failures = Vec::new();
    compare_result(&expected_result, &report, &mut failures);
    compare_tree(&expected_tree, &dat, &mut failures)?;
    compare_state(&expected_state, &manager, &mut failures)?;

    if env::var_os("UMML_KEEP_FIXTURE").is_some() {
        println!("kept fixture tree: {}", work.display());
    } else {
        let _ = fs::remove_dir_all(&work);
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
            failures.push(format!("hash mismatch for {relative}: expected {digest}, got {actual}"));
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
