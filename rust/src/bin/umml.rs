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
    let mut dry_run = false;
    let mut anyway = false;
    let mut explain = false;
    let mut settings_patch: serde_json::Map<String, serde_json::Value> = serde_json::Map::new();
    let mut page: u32 = 1;
    let mut limit: u32 = 10;
    let mut positional: Vec<String> = Vec::new();

    let mut index = 0;
    while index < arguments.len() {
        let argument = arguments[index].clone();
        match argument.as_str() {
            "plan" | "apply" | "import" | "prepare" | "selftest" | "discover" | "install"
            | "usage" | "delete" | "clean" | "detect" | "enable" | "disable" | "profile"
            | "info" | "adopt" | "launch" | "restore" | "files" | "settings" | "check"
            | "inspect" | "update" | "updates" | "status" | "addons" | "preflight"
            | "health" => {
                command = argument
            }
            "help" | "--help" | "-h" => command = "help".to_string(),
            "--version" | "-V" => command = "version".to_string(),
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
            "--dry-run" => dry_run = true,
            "--anyway" => anyway = true,
            "--explain" => explain = true,
            "--dat-path" | "--meta-path" | "--meta-key" | "--theme" => {
                index += 1;
                let key = argument.trim_start_matches("--").replace('-', "_");
                if let Some(value) = arguments.get(index) {
                    settings_patch.insert(key, serde_json::json!(value));
                }
            }
            "--page" => {
                index += 1;
                page = arguments
                    .get(index)
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(1);
            }
            "--limit" => {
                index += 1;
                limit = arguments
                    .get(index)
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(10);
            }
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
            print_help(&program_name());
            ExitCode::SUCCESS
        }
        "version" => {
            println!("umml {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        "launch" => match umml_core::ui_api::launch_with(&manager, dry_run, anyway) {
            Ok(report) => {
                if json {
                    println!("{}", serde_json::to_string(&report).unwrap_or_default());
                } else if report.blocked {
                    println!(
                        "blocked: {} active file(s) changed outside the manager; restore them, re-apply, or pass --anyway",
                        report.preflight.drifted.len()
                    );
                    for drift in &report.preflight.drifted {
                        println!("  {}: {}", drift.state, drift.path);
                    }
                } else if report.started {
                    println!(
                        "launching via {}{}",
                        report.via,
                        report
                            .app_id
                            .as_ref()
                            .map(|id| format!(" (app {id})"))
                            .unwrap_or_default()
                    );
                } else {
                    println!(
                        "would launch via {}{}: {}",
                        report.via,
                        report
                            .app_id
                            .as_ref()
                            .map(|id| format!(" (app {id})"))
                            .unwrap_or_default(),
                        report.exe
                    );
                    for drift in &report.preflight.drifted {
                        println!("  {}: {}", drift.state, drift.path);
                    }
                }
                if report.blocked {
                    ExitCode::FAILURE
                } else {
                    ExitCode::SUCCESS
                }
            }
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        "preflight" => match umml_core::ui_api::preflight(&manager) {
            Ok(report) => {
                if json {
                    println!("{}", serde_json::to_string(&report).unwrap_or_default());
                } else if report.clean {
                    println!("preflight: clean ({} active target(s))", report.checked);
                } else {
                    println!(
                        "preflight: {} of {} active target(s) changed outside the manager",
                        report.drifted.len(),
                        report.checked
                    );
                    for drift in &report.drifted {
                        println!("  {}: {}", drift.state, drift.path);
                    }
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        "health" => match umml_core::ui_api::health(&manager) {
            Ok(report) => {
                if json {
                    println!("{}", serde_json::to_string(&report).unwrap_or_default());
                } else {
                    let findings: usize = report.mods.iter().map(|item| item.findings.len()).sum();
                    let covered = report.not_covered.len();
                    let count = report.mods.len();
                    if findings == 0 && covered == 0 {
                        println!("health: no issues in {count} mod(s)");
                    } else {
                        println!(
                            "health: {findings} finding(s), {covered} not covered, {count} mod(s)"
                        );
                        for item in &report.mods {
                            for finding in &item.findings {
                                println!(
                                    "  {} [{}@{}] {}: {}",
                                    item.mod_id,
                                    finding.rule_id,
                                    finding.rule_revision,
                                    finding.symptom,
                                    finding.evidence
                                );
                            }
                        }
                        for entry in &report.not_covered {
                            println!(
                                "  not covered: {} {} ({}): {}",
                                entry.mod_id,
                                entry.target.as_deref().unwrap_or("-"),
                                entry.rule_id,
                                entry.reason
                            );
                        }
                    }
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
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
                if explain {
                    for line in umml_core::install_detect::explain() {
                        println!("  {line}");
                    }
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        "addons" => match umml_core::ui_api::addons(&manager) {
            Ok(report) => {
                if json {
                    println!("{}", serde_json::to_string(&report).unwrap_or_default());
                } else if !report.found {
                    println!("game not found");
                } else {
                    if report.addons.is_empty() {
                        println!("addons: none found");
                    }
                    for addon in report.addons {
                        println!(
                            "  {} ({}): {}",
                            addon.name,
                            addon.kind,
                            addon.markers.join(", ")
                        );
                    }
                    for note in report.notes {
                        println!("  note: {note}");
                    }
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
            let profile = umml_core::ui_api::default_profile(&manager);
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
        "profile" => {
            let action = positional.first().map(String::as_str).unwrap_or("list");
            match action {
                "list" => match umml_core::ui_api::library_summary(&manager, None) {
                    Ok(summary) => {
                        if summary.profiles.is_empty() {
                            println!(
                                "no profile yet — one is created automatically when you install or import a mod"
                            );
                        } else {
                            for name in &summary.profiles {
                                println!(
                                    "{}{}",
                                    name,
                                    if name == &summary.profile {
                                        "  (default)"
                                    } else {
                                        ""
                                    }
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
                "create" => {
                    let Some(name) = positional.get(1) else {
                        eprintln!("profile create needs a name");
                        return ExitCode::from(2);
                    };
                    match umml_core::ui_api::create_profile(&manager, name) {
                        Ok(name) => {
                            println!("profile {name} created");
                            ExitCode::SUCCESS
                        }
                        Err(error) => {
                            eprintln!("error: {error}");
                            ExitCode::FAILURE
                        }
                    }
                }
                other => {
                    eprintln!("unknown profile action: {other}. Use `profile list` or `profile create <name>`.");
                    ExitCode::from(2)
                }
            }
        }
        "check" => {
            let Some(path) = positional.first().map(PathBuf::from) else {
                eprintln!("check needs a mod folder or archive path");
                return ExitCode::from(2);
            };
            match umml_core::ui_api::check(&manager, &path) {
                Ok(report) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&report).unwrap_or_default()
                        );
                    } else {
                        println!(
                            "{} v{} ({})",
                            report["id"].as_str().unwrap_or("?"),
                            report["version"].as_str().unwrap_or("?"),
                            report["name"].as_str().unwrap_or("?")
                        );
                        let targets = report["targets"].as_array().cloned().unwrap_or_default();
                        for target in &targets {
                            println!("  {}", target["target"].as_str().unwrap_or("?"));
                            for asset in target["assets"].as_array().cloned().unwrap_or_default() {
                                println!("      asset: {}", asset.as_str().unwrap_or("?"));
                            }
                        }
                        let unmapped = report["unmapped"].as_array().map(Vec::len).unwrap_or(0);
                        let not_bundles =
                            report["not_bundles"].as_array().map(Vec::len).unwrap_or(0);
                        println!(
                            "{} target(s), {} unmapped, {} not a bundle",
                            targets.len(),
                            unmapped,
                            not_bundles
                        );
                    }
                    if report["ready"].as_bool().unwrap_or(false) {
                        ExitCode::SUCCESS
                    } else {
                        eprintln!("this package would install nothing");
                        ExitCode::FAILURE
                    }
                }
                Err(error) => {
                    eprintln!("error: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        "inspect" => {
            let Some(path) = positional.first().map(PathBuf::from) else {
                eprintln!("inspect needs a bundle path");
                return ExitCode::from(2);
            };
            match umml_core::ui_api::inspect(&manager, &path) {
                Ok(report) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&report).unwrap_or_default()
                        );
                    } else {
                        println!("bundle  {}", report["bundle"].as_str().unwrap_or("?"));
                        match report["target"].as_str() {
                            Some(target) => println!("target  {target}"),
                            None => println!("target  (not in this game version)"),
                        }
                        for asset in report["assets"].as_array().cloned().unwrap_or_default() {
                            println!("asset   {}", asset.as_str().unwrap_or("?"));
                        }
                        println!("bytes   {}", report["bytes"].as_u64().unwrap_or(0));
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("error: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        "files" => {
            let Some(mod_id) = positional
                .first()
                .and_then(|value| value.parse::<i64>().ok())
            else {
                eprintln!(
                    "files needs a catalogue submission id. Find one with `{} discover <term>`.",
                    program_name()
                );
                return ExitCode::from(2);
            };
            match umml_core::provider::files(mod_id) {
                Ok(files) => {
                    if json {
                        println!("{}", serde_json::to_string(&files).unwrap_or_default());
                    } else if files.is_empty() {
                        println!("submission {mod_id} has no downloadable files");
                    } else {
                        println!("{:<10}  {:>10}  name", "file id", "size");
                        for file in &files {
                            println!(
                                "{:<10}  {:>10}  {}",
                                file.id,
                                human_bytes(file.size.max(0) as u64),
                                file.name
                            );
                        }
                        println!(
                            "install one with `{} install {mod_id} <file id>`",
                            program_name()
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
        "settings" => {
            if settings_patch.is_empty() {
                match umml_core::ui_api::settings_get(&manager) {
                    Ok(settings) => {
                        if json {
                            println!("{}", serde_json::to_string(&settings).unwrap_or_default());
                        } else {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&settings).unwrap_or_default()
                            );
                        }
                        ExitCode::SUCCESS
                    }
                    Err(error) => {
                        eprintln!("error: {error}");
                        ExitCode::FAILURE
                    }
                }
            } else {
                let patch = serde_json::Value::Object(settings_patch.clone());
                match umml_core::ui_api::settings_set(&manager, &patch) {
                    Ok(_) => {
                        if json {
                            println!("{}", serde_json::to_string(&patch).unwrap_or_default());
                        } else {
                            for key in settings_patch.keys() {
                                println!("saved {key}");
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
        }
        "status" => {
            // The window had this and the command line did not, which meant the most
            // obvious command a user can type answered "a command is required".
            let running = umml_core::ui_api::game_running().unwrap_or(false);
            let active_targets = umml_core::claims::read_active(&manager)
                .map(|active| active.len())
                .unwrap_or(0);
            let drifted_targets = umml_core::ui_api::preflight(&manager)
                .map(|report| report.drifted.len())
                .unwrap_or(0);
            let stale_mods = umml_core::ui_api::library_summary(&manager, None)
                .map(|summary| summary.mods.iter().filter(|row| row.stale).count())
                .unwrap_or(0);
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "running": running,
                        "active_targets": active_targets,
                        "drifted_targets": drifted_targets,
                        "stale_mods": stale_mods
                    })
                );
            } else {
                let line = format!(
                    "game {} | {} file(s) written by this manager",
                    if running { "running" } else { "closed" },
                    active_targets
                );
                if stale_mods > 0 {
                    println!("{line}, {stale_mods} stale");
                } else {
                    println!("{line}");
                }
            }
            ExitCode::SUCCESS
        }
        "usage" => match umml_core::ui_api::usage(&manager) {
            Ok(entries) => {
                let cache = umml_core::ui_api::cache_bytes(&manager);
                if json {
                    println!(
                        "{}",
                        serde_json::json!({"mods": entries, "cache_bytes": cache})
                    );
                } else if entries.is_empty() {
                    // Empty output is indistinguishable from a command that did
                    // nothing. Say the zero out loud.
                    println!(
                        "0 mod(s) · 0 B · 0 orphan(s) · cache {}",
                        human_bytes(cache)
                    );
                } else {
                    println!("{:<28} {:>10}  {:>10}  note", "mod", "sources", "prepared");
                    for entry in &entries {
                        println!(
                            "{:<28} {:>10}  {:>10}  {}",
                            entry.id,
                            human_bytes(entry.sources_bytes),
                            human_bytes(entry.prepared_bytes),
                            if entry.registered {
                                ""
                            } else {
                                "orphan (no registry entry)"
                            }
                        );
                    }
                    println!("cache {} in downloads", human_bytes(cache));
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        "info" => {
            let Some(mod_id) = positional.first().cloned() else {
                eprintln!(
                    "info needs a mod id. `{} usage` lists them.",
                    program_name()
                );
                return ExitCode::from(2);
            };
            let records = match umml_core::claims::load_records(&manager) {
                Ok(records) => records,
                Err(error) => {
                    eprintln!("error: {error}");
                    return ExitCode::FAILURE;
                }
            };
            let Some(record) = records.iter().find(|record| record.id == mod_id) else {
                eprintln!(
                    "unknown mod: {mod_id}. `{} usage` lists them.",
                    program_name()
                );
                return ExitCode::FAILURE;
            };
            let profiles = umml_core::claims::load_profiles(&manager).unwrap_or_default();
            let enabled: Vec<String> = profiles
                .iter()
                .filter(|profile| profile.enabled.iter().any(|id| id == &record.id))
                .map(|profile| profile.name.clone())
                .collect();

            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "id": record.id,
                        "name": record.name,
                        "version": record.version,
                        "regions": record.regions,
                        "source": record.source.as_ref().map(|source| source.provider.clone()),
                        "source_path": record.source_path,
                        "prepared_path": record.prepared_path,
                        "targets": record.files,
                        "enabled_in": enabled,
                    })
                );
            } else {
                println!("id         {}", record.id);
                println!("name       {}", record.name);
                println!("version    {}", record.version);
                println!(
                    "source     {}",
                    record
                        .source
                        .as_ref()
                        .map(|source| source.provider.clone())
                        .filter(|provider| !provider.is_empty())
                        .unwrap_or_else(|| "local".to_string())
                );
                println!("targets    {}", record.files.len());
                for target in record.files.keys() {
                    println!("  {target}");
                }
                println!(
                    "prepared   {}",
                    if record.prepared_path.is_empty() {
                        "(not prepared yet)"
                    } else {
                        &record.prepared_path
                    }
                );
                println!(
                    "enabled in {}",
                    if enabled.is_empty() {
                        "no profile".to_string()
                    } else {
                        enabled.join(", ")
                    }
                );
            }
            ExitCode::SUCCESS
        }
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
            Ok(report) => {
                for id in &report.adopted.ids {
                    println!("adopted {id} (was on disk, not in the registry)");
                }
                if !report.adopted.failed.is_empty() {
                    for failure in &report.adopted.failed {
                        eprintln!("could not prepare {failure}");
                    }
                }
                if !report.kept.is_empty() {
                    eprintln!(
                        "kept {} folder(s) that still look like mods: {}",
                        report.kept.len(),
                        report.kept.join(", ")
                    );
                }
                println!(
                    "removed {} item(s) — {} freed",
                    report.removed,
                    human_bytes(report.freed)
                );
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        "adopt" => match umml_core::ui_api::adopt(&manager) {
            Ok(report) => {
                if report.ids.is_empty() {
                    println!("nothing to adopt: every folder in sources is registered");
                } else {
                    for id in &report.ids {
                        println!("adopted {id}");
                    }
                }
                if !report.prepared_with {
                    eprintln!(
                        "targets were not prepared: the metadata could not be opened. Run `{} detect` or set the key.",
                        program_name()
                    );
                }
                for failure in &report.failed {
                    eprintln!("could not prepare {failure}");
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        "restore" => {
            let Some(dat) = dat else {
                eprintln!("--dat is required to restore");
                return ExitCode::from(2);
            };
            let assume_closed = env::var_os("UMML_ASSUME_GAME_CLOSED").is_some();
            if !assume_closed {
                match game_running() {
                    Ok(true) => {
                        eprintln!("the game is running; close it before restoring");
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
            match umml_core::ui_api::restore(&manager, &dat, &meta) {
                Ok(report) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::json!({
                                "restored": report.restored,
                                "installed": report.installed,
                                "unchanged": report.unchanged,
                                "recovered": report.recovered_transactions,
                            })
                        );
                    } else {
                        println!(
                            "restored {} file(s); {} installed, {} unchanged, {} transaction(s) recovered",
                            report.restored,
                            report.installed,
                            report.unchanged,
                            report.recovered_transactions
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
        "updates" => match umml_core::ui_api::updates(&manager) {
            Ok(entries) => {
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&entries).unwrap_or_default()
                    );
                } else if entries.is_empty() {
                    println!("every installed mod is at its latest catalogue file");
                } else {
                    println!("{:<24}  {:>10}  {:>10}  name", "mod", "installed", "latest");
                    for entry in &entries {
                        println!(
                            "{:<24}  {:>10}  {:>10}  {}",
                            entry.id,
                            entry
                                .current_file
                                .map(|id| id.to_string())
                                .unwrap_or_else(|| "?".to_string()),
                            entry.latest_file,
                            entry.name
                        );
                    }
                    println!(
                        "update one with `{} update {}`",
                        program_name(),
                        entries[0].submission
                    );
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        "update" => {
            let Some(target) = positional.first().cloned() else {
                eprintln!("update needs a mod folder, an archive, or a catalogue submission id");
                return ExitCode::from(2);
            };
            let result = match target.parse::<i64>() {
                Ok(submission) => {
                    umml_core::ui_api::update_from_submission(&manager, submission, None)
                }
                Err(_) => umml_core::ui_api::update_from_path(&manager, Path::new(&target), None),
            };
            match result {
                Ok(report) => {
                    if json {
                        println!("{}", serde_json::to_string(&report).unwrap_or_default());
                    } else {
                        println!(
                            "updated {} to v{} — {} target(s), replaced {}",
                            report.id,
                            report.version,
                            report.targets,
                            if report.replaced_versions.is_empty() {
                                "nothing".to_string()
                            } else {
                                report.replaced_versions.join(", ")
                            }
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
        "install" => {
            // Accept an id or a name: the id only comes from the catalogue, and a
            // user who has the name should not be sent back to search for it.
            let Some(wanted) = positional.first().cloned() else {
                eprintln!(
                    "install needs a submission id or name. Find one with `{} discover <term>`.",
                    program_name()
                );
                return ExitCode::from(2);
            };
            let mut catalogue_title: Option<String> = None;
            let mod_id = match wanted.parse::<i64>() {
                Ok(id) => id,
                Err(_) => match umml_core::provider::browse(1, 25, &wanted, "updated") {
                    Ok(matches) if matches.is_empty() => {
                        eprintln!(
                            "no submission matches \"{wanted}\". Try `umml discover <term>`."
                        );
                        return ExitCode::FAILURE;
                    }
                    // The search is fuzzy (it also matches the submitter and the
                    // description), so an exact title wins before asking the user
                    // to choose an id.
                    Ok(matches) => {
                        let exact: Vec<_> = matches
                            .iter()
                            .filter(|entry| entry.name.eq_ignore_ascii_case(wanted.trim()))
                            .collect();
                        if exact.len() == 1 {
                            catalogue_title = Some(exact[0].name.clone());
                            exact[0].id
                        } else if matches.len() == 1 {
                            catalogue_title = Some(matches[0].name.clone());
                            matches[0].id
                        } else {
                            eprintln!("several submissions match \"{wanted}\":");
                            for entry in &matches {
                                eprintln!("  {:<8}  {}  ({})", entry.id, entry.name, entry.author);
                            }
                            eprintln!("install one of these ids");
                            return ExitCode::from(2);
                        }
                    }
                    Err(error) => {
                        eprintln!("error: {error}");
                        return ExitCode::FAILURE;
                    }
                },
            };
            let file_id = positional
                .get(1)
                .and_then(|value| value.parse::<i64>().ok());
            match umml_core::ui_api::install(&manager, mod_id, file_id, key.as_deref()) {
                Ok(report) => {
                    if json {
                        println!("{}", serde_json::to_string(&report).unwrap_or_default());
                    } else {
                        println!(
                            "installed {} (mod id) v{} — {} target(s), {} unmapped",
                            report.id, report.version, report.targets, report.unmapped
                        );
                        if let Some(title) = &catalogue_title {
                            println!("catalogue title: {title}");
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
        "discover" => {
            // The term the user typed must reach the provider: a search that
            // answers every query with the same list is worse than no search.
            let query = positional.first().cloned().unwrap_or_default();
            match umml_core::provider::browse(page, limit, &query, "updated") {
                Ok(mut entries) => {
                    let needle = query.trim().to_lowercase();
                    if !needle.is_empty() {
                        // The endpoint matches loosely; an exact title first is
                        // the difference between a list and an answer.
                        entries.sort_by_key(|entry| !entry.name.to_lowercase().contains(&needle));
                    }
                    if json {
                        println!("{}", serde_json::to_string(&entries).unwrap_or_default());
                    } else if entries.is_empty() {
                        println!("no submission matches \"{query}\"");
                    } else {
                        println!("{:<8}  {:<20}  {:>9}  name", "id", "author", "downloads");
                        for entry in &entries {
                            let downloads = if entry.downloads > 0 {
                                entry.downloads.to_string()
                            } else {
                                // The search endpoint does not return the count;
                                // printing 0 would be a claim we cannot make.
                                "-".to_string()
                            };
                            println!(
                                "{:<8}  {:<20}  {:>9}  {}",
                                entry.id, entry.author, downloads, entry.name
                            );
                        }
                        if !needle.is_empty() {
                            println!("search matches titles, authors and descriptions; exact titles come first");
                        }
                        println!(
                            "{} result(s), page {page} — next page with --page {}",
                            entries.len(),
                            page + 1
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
                eprintln!(
                    "prepare needs --key (the metadata key lives in configuration, not in code)"
                );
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
            // `help` promises a default profile; erroring here contradicts it.
            let profile = if profile.trim().is_empty() {
                umml_core::ui_api::default_profile(&manager)
            } else {
                profile.clone()
            };
            if command == "plan" && !manager.join("mods.json").is_file() {
                // A fresh library is not an error. Say what it is and what to do.
                if json {
                    println!(
                        "{}",
                        serde_json::json!({"profile": profile, "claims": [], "blockers": []})
                    );
                } else {
                    println!(
                        "the library is empty — nothing to plan.\n\
                         Install a mod with `umml install <id|name>` or `umml import <path>`."
                    );
                }
                return ExitCode::SUCCESS;
            }
            let resolution = match resolve(&manager, &profile, &region) {
                Ok(value) => value,
                Err(error) => {
                    eprintln!("error: {error}");
                    return ExitCode::FAILURE;
                }
            };

            // The plan is enriched with the asset behind each target; apply needs
            // the raw resolution, so both are built once and used below.
            let view = if command == "plan" {
                match umml_core::ui_api::plan(&manager, &profile, &region) {
                    Ok(view) => Some(view),
                    Err(error) => {
                        eprintln!("error: {error}");
                        return ExitCode::FAILURE;
                    }
                }
            } else {
                None
            };

            if !json {
                println!("profile: {}", resolution.profile);
                if let Some(view) = &view {
                    for claim in &view.claims {
                        println!(
                            "  {} <- {} v{} ({})",
                            claim.target,
                            claim.mod_id,
                            claim.version,
                            &claim.sha256[..8.min(claim.sha256.len())]
                        );
                        match &claim.assets {
                            Some(assets) if assets.is_empty() => {
                                println!("      game asset: (this bundle is not in the metadata)")
                            }
                            Some(assets) => {
                                for asset in assets.iter().take(3) {
                                    println!("      game asset: {asset}");
                                }
                                if assets.len() > 3 {
                                    println!("      … and {} more", assets.len() - 3);
                                }
                            }
                            None => {}
                        }
                    }
                } else {
                    for (relative, claim) in &resolution.claims {
                        println!(
                            "  {relative} <- {} v{} ({})",
                            claim.mod_id,
                            claim.mod_version,
                            &claim.sha256[..8.min(claim.sha256.len())]
                        );
                    }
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
                match &view {
                    Some(view) => println!("{}", serde_json::to_string(view).unwrap_or_default()),
                    None => println!("{}", serde_json::json!({"claims": []})),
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
                "a command is required. Run `{} help` for the list, or `{} detect` to start.",
                program_name(),
                program_name()
            );
            ExitCode::from(2)
        }
        other => {
            eprintln!(
                "unknown command: {other}. Run `{} help` for the list.",
                program_name()
            );
            ExitCode::from(2)
        }
    }
}

/// The name this process was started as, so hints match what the user typed.
fn program_name() -> String {
    env::args_os()
        .next()
        .and_then(|path| {
            Path::new(&path)
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "umml".to_string())
}

/// Everything a first-time user needs, discovered without a document.
fn print_help(name: &str) {
    println!(
        "\
Uma Mod Manager — player-side mod manager for Umamusume Pretty Derby (Global)

Usage
  {name} <command> [options]

Commands
  detect                 Find the game and record its paths
  addons                 List add-ons found in the game folder
                         (read-only, never touched by the manager)
  launch                 Start the game (through Steam when it knows the app id)
  preflight              Check that active game files still match active.json (read-only)
  health                 Read-only diagnosis of every installed mod (enabled or disabled)
  install <id|name>      Download from the catalogue, import, prepare, enable
  update <path|id>       Replace an installed mod atomically: prepare the new version
                         beside the old one and switch only when it succeeds
  import <path>          Import a folder or archive, then prepare it
  prepare <mod-id>       Prepare an already imported mod
  discover [query]       Search the catalogue; --page and --limit page through it
  files <submission>     List a submission's downloadable files
  check <path>           Validate a package: targets, unmapped files, ready or not
  inspect <bundle>       Read one bundle: name, game target and the asset behind it
  settings               Show settings; pass --dat-path/--meta-path/--meta-key/--theme to write
  plan                   Show what the selected profile installs
  apply                  Write the profile to the game (the game must be closed)
  restore                Put the game back to vanilla, using the baselines
  enable <mod-id>        Enable a mod in the selected profile
  disable <mod-id>       Disable a mod in the selected profile
  profile list           Show profiles
  profile create <name>  Create an empty profile
  updates                List installed mods with a newer catalogue file
  status                 Whether the game is running, and how many files this manager wrote
  info <mod-id>          Show one mod: source, targets, prepared path, profiles
  usage                  Disk used by each mod, and orphans
  delete <mod-id>        Delete a mod's files and its registry entry
  clean                  Adopt unregistered mod folders, delete what is not a mod
  adopt                  Register mod folders that exist on disk but not in the registry
  selftest               Read-only audit of the library and settings
  help                   This text

Options
  --manager <dir>   Manager folder (default: %LOCALAPPDATA%\\UMML Manager)
  --profile <name>  Profile to use (default: the first profile, or Default)
  --region <name>   Region filter, e.g. global
  --page <n>        Catalogue page, discover only
  --limit <n>       Results per page, discover only
  --dat-path <path>   settings: record the asset archive
  --meta-path <path>  settings: record the metadata database
  --meta-key <hex>    settings: record the metadata key
  --theme <name>      settings: dark, light, high-contrast or system
  --dry-run         launch only: say how it would start the game, do not start it
  --anyway          launch: start even if active files changed outside the manager
  --dat <path>      Asset archive, apply only
  --meta <path>     Metadata database, apply only
  --key <hex>       Metadata key, apply only; normally found automatically
  --json            Machine-readable output
  --explain         detect: also print every Steam root, library and manifest it looked at

Nothing touches the game until `apply`, and `apply` refuses while the game is
running. A wrong or stale metadata key is reported, never worked around."
    );
}

/// The game keeps `meta` beside `dat` under `Persistent`.
fn default_meta(dat: &Path) -> PathBuf {
    dat.parent()
        .map(|parent| parent.join("meta"))
        .unwrap_or_else(|| PathBuf::from("meta"))
}

/// Bytes as a person reads them.
fn human_bytes(bytes: u64) -> String {
    let value = bytes as f64;
    const KB: f64 = 1024.0;
    if value < KB {
        format!("{bytes} B")
    } else if value < KB * KB {
        format!("{:.0} KB", value / KB)
    } else if value < KB * KB * KB {
        format!("{:.1} MB", value / (KB * KB))
    } else {
        format!("{:.2} GB", value / (KB * KB * KB))
    }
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
