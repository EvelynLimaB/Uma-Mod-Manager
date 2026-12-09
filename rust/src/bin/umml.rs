//! Minimal CLI for the Rust engine.
//!
//! ```text
//! umml import  --manager <dir> <path> [--id <id>]
//! umml prepare --manager <dir> --meta <path> --key <hex> <mod-id>
//! umml plan    --manager <dir> --profile <name> [--region global]
//! umml apply   --manager <dir> --profile <name> --dat <path> [--meta <path>] [--key <hex>]
//! ```
//!
//! `--json` is available for every command so the Python side can parse results.

use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use umml_core::apply::apply_claims;
use umml_core::claims::resolve;
use umml_core::import::{import_archive, import_folder};
use umml_core::library::prepare_mod;
use umml_core::meta::{Metadata, MetadataKey};

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let mut command = String::new();
    let mut manager: Option<PathBuf> = None;
    let mut profile = String::new();
    let mut dat: Option<PathBuf> = None;
    let mut meta: Option<PathBuf> = None;
    let mut key: Option<String> = None;
    let mut id_override: Option<String> = None;
    let mut region = String::new();
    let mut json = false;
    let mut positional: Vec<String> = Vec::new();

    let mut index = 0;
    while index < arguments.len() {
        let argument = arguments[index].clone();
        match argument.as_str() {
            "plan" | "apply" | "import" | "prepare" | "selftest" | "discover" | "install"
            | "usage" | "delete" | "clean" | "detect" | "enable" | "disable" => command = argument,
            "help" | "--help" | "-h" => command = "help".to_string(),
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
            "--key" => {
                index += 1;
                key = arguments.get(index).cloned();
            }
            "--id" => {
                index += 1;
                id_override = arguments.get(index).cloned();
            }
            "--region" => {
                index += 1;
                region = arguments.get(index).cloned().unwrap_or_default();
            }
            "--json" => json = true,
            other if !other.starts_with("--") => positional.push(other.to_string()),
            other => {
                eprintln!("unknown argument: {other}");
                return ExitCode::from(2);
            }
        }
        index += 1;
    }

    let manager = manager.unwrap_or_else(|| match env::var("LOCALAPPDATA") {
        Ok(local) => PathBuf::from(local).join("UMML Manager"),
        Err(_) => PathBuf::from("."),
    });

    match command.as_str() {
        "help" => {
            print_help();
            ExitCode::SUCCESS
        }
        "detect" => match umml_core::ui_api::detect(&manager) {
            Ok(report) => {
                if json {
                    println!("{}", serde_json::to_string(&report).unwrap_or_default());
                } else if report.found {
                    println!("found {} ({})", report.game, report.source);
                    println!("  dat  {}", report.dat_path);
                    println!("  meta {}", report.meta_path);
                } else {
                    println!("not found: {}", report.source);
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        "enable" | "disable" => {
            let Some(mod_id) = positional.first().cloned() else {
                eprintln!("{} needs a mod id", command);
                return ExitCode::from(2);
            };
            let profile = if profile.trim().is_empty() {
                "Default".to_string()
            } else {
                profile.clone()
            };
            let wanted = command == "enable";
            match umml_core::ui_api::set_enabled(&manager, &profile, &mod_id, wanted) {
                Ok(value) => {
                    println!(
                        "{mod_id} is now {} in {profile}",
                        if value { "enabled" } else { "disabled" }
                    );
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("error: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        "usage" => match umml_core::ui_api::usage(&manager) {
            Ok(entries) => {
                if json {
                    println!("{}", serde_json::to_string(&entries).unwrap_or_default());
                } else {
                    for entry in &entries {
                        println!(
                            "{:<28} {:>9} MB sources  {:>9} MB prepared  {}{}",
                            entry.id,
                            entry.sources_bytes / (1024 * 1024),
                            entry.prepared_bytes / (1024 * 1024),
                            if entry.registered { "" } else { "orphan (no registry entry)" },
                            if entry.registered { "" } else { "" }
                        );
                    }
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        "delete" => {
            let Some(mod_id) = positional.first().cloned() else {
                eprintln!("delete needs a mod id");
                return ExitCode::from(2);
            };
            match umml_core::ui_api::delete(&manager, &mod_id) {
                Ok(freed) => {
                    println!("deleted {mod_id} — {} MB freed", freed / (1024 * 1024));
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("error: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        "clean" => match umml_core::ui_api::clean_orphans(&manager) {
            Ok((removed, freed)) => {
                println!("removed {removed} orphan(s) — {} MB freed", freed / (1024 * 1024));
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        "install" => {
            let Some(mod_id) = positional.first().and_then(|value| value.parse::<i64>().ok()) else {
                eprintln!("install needs a submission id");
                return ExitCode::from(2);
            };
            let file_id = positional.get(1).and_then(|value| value.parse::<i64>().ok());
            match umml_core::ui_api::install(&manager, mod_id, file_id, key.as_deref()) {
                Ok(report) => {
                    if json {
                        println!("{}", serde_json::to_string(&report).unwrap_or_default());
                    } else {
                        println!(
                            "installed {} v{} — {} target(s), {} unmapped",
                            report.id, report.version, report.targets, report.unmapped
                        );
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("error: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        "discover" => match umml_core::provider::browse(1, 10, "", "updated") {
            Ok(entries) => {
                if json {
                    println!("{}", serde_json::to_string(&entries).unwrap_or_default());
                } else {
                    for entry in &entries {
                        println!("{}\t{}\t{}\t{}", entry.id, entry.author, entry.downloads, entry.name);
                    }
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        "selftest" => {
            let checks = umml_core::ui_bridge::audit(&manager);
            let mut failed = 0usize;
            if json {
                println!("{}", serde_json::to_string(&checks).unwrap_or_default());
            } else {
                for check in &checks {
                    println!(
                        "{}  {}  {}",
                        if check.passed { "PASS" } else { "FAIL" },
                        check.name,
                        check.detail
                    );
                }
            }
            for check in &checks {
                if !check.passed {
                    failed += 1;
                }
            }
            if failed > 0 {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        "import" => {
            let Some(path) = positional.first().map(PathBuf::from) else {
                eprintln!("import needs a path");
                return ExitCode::from(2);
            };
            let result = if path.is_dir() {
                import_folder(&manager, &path, id_override.as_deref())
            } else {
                import_archive(&manager, &path, id_override.as_deref())
            };
            match result {
                Ok(imported) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::json!({
                                "id": imported.id,
                                "name": imported.name,
                                "version": imported.version,
                                "source_path": imported.source_path.to_string_lossy(),
                            })
                        );
                    } else {
                        println!(
                            "imported {} v{} -> {}",
                            imported.id,
                            imported.version,
                            imported.source_path.display()
                        );
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("error: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        "prepare" => {
            let Some(mod_id) = positional.first().cloned() else {
                eprintln!("prepare needs a mod id");
                return ExitCode::from(2);
            };
            let Some(meta_path) = meta else {
                eprintln!("prepare needs --meta");
                return ExitCode::from(2);
            };
            let Some(key) = key else {
                eprintln!("prepare needs --key (the metadata key lives in configuration, not in code)");
                return ExitCode::from(2);
            };
            let key = match MetadataKey::parse(&key) {
                Ok(key) => key,
                Err(error) => {
                    eprintln!("error: {error}");
                    return ExitCode::FAILURE;
                }
            };
            let metadata = match Metadata::open(&meta_path, &key) {
                Ok(metadata) => metadata,
                Err(error) => {
                    eprintln!("error: {error}");
                    return ExitCode::FAILURE;
                }
            };
            match prepare_mod(&manager, &metadata, &mod_id) {
                Ok(report) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::json!({
                                "targets": report.targets,
                                "unmapped": report.unmapped,
                                "not_bundles": report.not_bundles,
                            })
                        );
                    } else {
                        println!("prepared {} target(s)", report.targets.len());
                        for target in &report.targets {
                            println!("  {target}");
                        }
                        if !report.unmapped.is_empty() {
                            eprintln!(
                                "{} bundle(s) not in this game version: {}",
                                report.unmapped.len(),
                                report.unmapped.join(", ")
                            );
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("error: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        "plan" | "apply" => {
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

            if !json {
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
            }

            if resolution.is_blocked() {
                if json {
                    println!("{}", serde_json::json!({ "blocked": resolution.blockers }));
                } else {
                    eprintln!("blocked:");
                    for blocker in &resolution.blockers {
                        eprintln!("  - {blocker}");
                    }
                }
                return ExitCode::from(2);
            }

            if json && command == "plan" {
                // Same shape the window's bridge answers, so a script and the UI
                // consume one format instead of two.
                match umml_core::ui_api::plan(&manager, &profile, &region) {
                    Ok(view) => println!("{}", serde_json::to_string(&view).unwrap_or_default()),
                    Err(error) => {
                        eprintln!("error: {error}");
                        return ExitCode::FAILURE;
                    }
                }
            }

            if command == "apply" {
                let Some(dat) = dat else {
                    eprintln!("--dat is required to apply");
                    return ExitCode::from(2);
                };
                let assume_closed = env::var_os("UMML_ASSUME_GAME_CLOSED").is_some();
                if assume_closed {
                    eprintln!(
                        "warning: UMML_ASSUME_GAME_CLOSED is set; the process check was skipped"
                    );
                } else {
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
                }
                let meta = meta.unwrap_or_else(|| default_meta(&dat));
                if !meta.is_file() {
                    eprintln!("metadata database not found: {}", meta.display());
                    return ExitCode::FAILURE;
                }
                match apply_claims(&manager, &dat, &meta, &resolution) {
                    Ok(report) => {
                        if json {
                            println!(
                                "{}",
                                serde_json::json!({
                                    "installed": report.installed,
                                    "restored": report.restored,
                                    "unchanged": report.unchanged,
                                    "recovered": report.recovered_transactions,
                                    "imported_baselines": report.imported_baselines,
                                })
                            );
                        } else {
                            println!(
                                "installed {}; restored {}; unchanged {}; recovered {}",
                                report.installed,
                                report.restored,
                                report.unchanged,
                                report.recovered_transactions
                            );
                        }
                    }
                    Err(error) => {
                        eprintln!("error: {error}");
                        return ExitCode::FAILURE;
                    }
                }
            }

            ExitCode::SUCCESS
        }
        "" => {
            eprintln!(
                "a command is required. Run `umml help` for the list, or `umml detect` to start."
            );
            ExitCode::from(2)
        }
        other => {
            eprintln!("unknown command: {other}. Run `umml help` for the list.");
            ExitCode::from(2)
        }
    }
}

/// Everything a first-time user needs, discovered without a document.
fn print_help() {
    println!(
        "\
Uma Mod Manager — player-side mod manager for Umamusume Pretty Derby (Global)

Usage
  umml <command> [options]

Commands
  detect                 Find the game and record its paths
  install <submission>   Download from the catalogue, import, prepare, enable
  import <path>          Import a folder or archive, then prepare it
  prepare <mod-id>       Prepare an already imported mod
  discover [query]       List catalogue entries
  plan                   Show what the selected profile installs
  apply                  Write the profile to the game (the game must be closed)
  enable <mod-id>        Enable a mod in the selected profile
  disable <mod-id>       Disable a mod in the selected profile
  usage                  Disk used by each mod, and orphans
  delete <mod-id>        Delete a mod's files and its registry entry
  clean                  Delete directories the registry no longer references
  selftest               Read-only audit of the library and settings
  help                   This text

Options
  --manager <dir>   Manager folder (default: %LOCALAPPDATA%\\UMML Manager)
  --profile <name>  Profile to use (default: Default)
  --region <name>   Region filter, e.g. global
  --dat <path>      Asset archive, apply only
  --meta <path>     Metadata database, apply only
  --key <hex>       Metadata key, apply only; normally found automatically
  --json            Machine-readable output

Nothing touches the game until `apply`, and `apply` refuses while the game is
running. A wrong or stale metadata key is reported, never worked around."
    );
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
    if env::consts::OS != "windows" {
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
