//! Minimal CLI for an in-game test of the Rust engine.
//!
//! Import and preparation are not ported yet, so this reads a library written by
//! the reference build and applies it. Arguments are parsed by hand to keep the
//! dependency list at zero for anything that touches the game directory.
//!
//!     umml plan  --manager <dir> --profile <name> [--region global]
//!     umml apply --manager <dir> --profile <name> --dat <path> [--meta <path>]

use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use umml_core::apply::apply_claims;
use umml_core::claims::resolve;

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let mut command = String::new();
    let mut manager: Option<PathBuf> = None;
    let mut profile = String::new();
    let mut dat: Option<PathBuf> = None;
    let mut meta: Option<PathBuf> = None;
    let mut region = String::new();

    let mut index = 0;
    while index < arguments.len() {
        match arguments[index].as_str() {
            "plan" | "apply" => command = arguments[index].clone(),
            "--manager" => {
                index += 1;
                manager = arguments.get(index).map(PathBuf::from);
            }
            "--profile" => {
                index += 1;
                profile = arguments.get(index).cloned().unwrap_or_default();
            }
            "--dat" => {
                index += 1;
                dat = arguments.get(index).map(PathBuf::from);
            }
            "--meta" => {
                index += 1;
                meta = arguments.get(index).map(PathBuf::from);
            }
            "--region" => {
                index += 1;
                region = arguments.get(index).cloned().unwrap_or_default();
            }
            other => {
                eprintln!("unknown argument: {other}");
                return ExitCode::from(2);
            }
        }
        index += 1;
    }

    let Some(manager) = manager else {
        eprintln!("--manager is required");
        return ExitCode::from(2);
    };
    if profile.is_empty() {
        eprintln!("--profile is required");
        return ExitCode::from(2);
    }

    let resolution = match resolve(&manager, &profile, &region) {
        Ok(value) => value,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };

    println!("profile: {}", resolution.profile);
    for (relative, claim) in &resolution.claims {
        println!(
            "  {relative} <- {} v{} ({})",
            claim.mod_id,
            claim.mod_version,
            &claim.sha256[..8.min(claim.sha256.len())]
        );
    }
    println!("claims: {}", resolution.claims.len());

    if resolution.is_blocked() {
        eprintln!("blocked:");
        for blocker in &resolution.blockers {
            eprintln!("  - {blocker}");
        }
        return ExitCode::from(2);
    }

    if command == "apply" {
        let Some(dat) = dat else {
            eprintln!("--dat is required to apply");
            return ExitCode::from(2);
        };
        match game_running() {
            Ok(true) => {
                eprintln!("the game is running; close it before applying");
                return ExitCode::FAILURE;
            }
            Err(error) => {
                eprintln!("could not determine whether the game is running: {error}");
                return ExitCode::FAILURE;
            }
            Ok(false) => {}
        }
        let meta = meta.unwrap_or_else(|| default_meta(&dat));
        if !meta.is_file() {
            eprintln!("metadata database not found: {}", meta.display());
            return ExitCode::FAILURE;
        }
        match apply_claims(&manager, &dat, &meta, &resolution) {
            Ok(report) => {
                println!(
                    "installed {}; restored {}; unchanged {}; recovered {}",
                    report.installed,
                    report.restored,
                    report.unchanged,
                    report.recovered_transactions
                );
            }
            Err(error) => {
                eprintln!("error: {error}");
                return ExitCode::FAILURE;
            }
        }
    }

    ExitCode::SUCCESS
}

/// The game keeps `meta` beside `dat` under `Persistent`.
fn default_meta(dat: &Path) -> PathBuf {
    dat.parent().map(|parent| parent.join("meta")).unwrap_or_else(|| PathBuf::from("meta"))
}

/// Refuse to write while the game is running, and refuse to guess.
///
/// This is the stopgap for the CLI; the engine itself takes the check as a
/// parameter so tests never depend on the machine.
fn game_running() -> Result<bool, String> {
    if std::env::consts::OS != "windows" {
        return Ok(false);
    }
    let output = std::process::Command::new("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(format!("tasklist exited with {}", output.status));
    }
    let text = String::from_utf8_lossy(&output.stdout).to_lowercase();
    Ok(text.contains("umamusume"))
}
