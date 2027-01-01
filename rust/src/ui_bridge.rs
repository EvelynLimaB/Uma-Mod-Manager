//! The JSON command bridge and its audit.
//!
//! The dispatcher lived inside the window binary, which made it only testable by
//! clicking. It lives here so the whole command surface can be exercised without
//! a window: same code, same answers, no button.

use crate::ui_api::{self, UiError};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn text_arg<'a>(args: &'a Value, name: &str) -> &'a str {
    args.get(name).and_then(Value::as_str).unwrap_or("")
}

pub fn reply<T: Serialize>(id: Value, result: Result<T, UiError>) -> String {
    match result {
        Ok(data) => json!({"id": id, "ok": true, "data": data}).to_string(),
        Err(error) => json!({"id": id, "ok": false, "error": error.to_string()}).to_string(),
    }
}

/// Refuse to write while the game is running, and refuse to guess.
pub fn game_running() -> Result<bool, String> {
    ui_api::game_running().map_err(|error| error.to_string())
}

/// One request in, one JSON reply out. Never panics on bad input.
pub fn handle(manager: &Path, body: &str) -> String {
    let request: Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(error) => {
            return json!({"id": 0, "ok": false, "error": format!("bad request: {error}")})
                .to_string()
        }
    };
    let id = request.get("id").cloned().unwrap_or(json!(0));
    let command = request.get("cmd").and_then(Value::as_str).unwrap_or("");
    let args = request.get("args").cloned().unwrap_or(json!({}));

    match command {
        "library_summary" => reply(
            id,
            ui_api::library_summary(manager, Some(text_arg(&args, "profile"))),
        ),
        "detect" => reply(id, ui_api::detect(manager)),
        "addons" => reply(id, ui_api::addons(manager)),
        "enable" => {
            let enabled = args.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            match ui_api::set_enabled(
                manager,
                text_arg(&args, "profile"),
                text_arg(&args, "id"),
                enabled,
            ) {
                Ok(value) => json!({"id": id, "ok": true, "data": {"enabled": value}}).to_string(),
                Err(error) => {
                    json!({"id": id, "ok": false, "error": error.to_string()}).to_string()
                }
            }
        }
        "profile_create" => match ui_api::create_profile(manager, text_arg(&args, "name")) {
            Ok(name) => json!({"id": id, "ok": true, "data": {"name": name}}).to_string(),
            Err(error) => json!({"id": id, "ok": false, "error": error.to_string()}).to_string(),
        },
        "pick_folder" => {
            json!({"id": id, "ok": true, "data": {"path": ui_api::pick_folder()}}).to_string()
        }
        "pick_archive" => {
            json!({"id": id, "ok": true, "data": {"path": ui_api::pick_archive()}}).to_string()
        }
        "import" => {
            let path = text_arg(&args, "path");
            if path.is_empty() {
                return json!({"id": id, "ok": false, "error": "import needs a path"}).to_string();
            }
            reply(id, ui_api::import_path(manager, Path::new(path)))
        }
        "files" => {
            let mod_id = args.get("id").and_then(Value::as_i64).unwrap_or(0);
            match crate::provider::files(mod_id) {
                Ok(files) => json!({"id": id, "ok": true, "data": files}).to_string(),
                Err(error) => json!({"id": id, "ok": false, "error": error}).to_string(),
            }
        }
        "thumb" => {
            let url = text_arg(&args, "url");
            if url.is_empty() {
                return json!({"id": id, "ok": false, "error": "thumb needs a url"}).to_string();
            }
            // The page needs a named object, not a bare string: `data.name` is what it
            // builds the umml:// URL from.
            reply(
                id,
                ui_api::cache_thumbnail(manager, url).map(|name| json!({ "name": name })),
            )
        }
        "plan" => reply(
            id,
            ui_api::plan(
                manager,
                text_arg(&args, "profile"),
                text_arg(&args, "region"),
            ),
        ),
        "settings_get" => reply(id, ui_api::settings_get(manager)),
        "settings_set" => reply(id, ui_api::settings_set(manager, &args)),
        "discover" => {
            let page = args.get("page").and_then(Value::as_u64).unwrap_or(1) as u32;
            let per_page = args.get("perPage").and_then(Value::as_u64).unwrap_or(24) as u32;
            reply(
                id,
                ui_api::discover(
                    page,
                    per_page,
                    text_arg(&args, "query"),
                    text_arg(&args, "sort"),
                ),
            )
        }
        "install" => {
            let mod_id = args.get("id").and_then(Value::as_i64).unwrap_or(0);
            let file_id = args.get("fileId").and_then(Value::as_i64);
            let key = args.get("key").and_then(Value::as_str);
            reply(id, ui_api::install(manager, mod_id, file_id, key))
        }
        "launch" => {
            let dry_run = args.get("dryRun").and_then(Value::as_bool).unwrap_or(false);
            let anyway = args.get("anyway").and_then(Value::as_bool).unwrap_or(false);
            reply(id, ui_api::launch_with(manager, dry_run, anyway))
        }
        "preflight" => reply(id, ui_api::preflight(manager)),
        "health" => reply(id, ui_api::health(manager)),
        "remove" => {
            let mod_id = text_arg(&args, "id");
            match ui_api::remove(manager, mod_id) {
                Ok(()) => json!({"id": id, "ok": true, "data": {"removed": mod_id}}).to_string(),
                Err(error) => {
                    json!({"id": id, "ok": false, "error": error.to_string()}).to_string()
                }
            }
        }
        "info" => {
            let mod_id = text_arg(&args, "id");
            if mod_id.is_empty() {
                return json!({"id": id, "ok": false, "error": "info needs a mod id"}).to_string();
            }
            reply(id, ui_api::info(manager, mod_id))
        }
        "prepare" => {
            let mod_id = text_arg(&args, "id");
            if mod_id.is_empty() {
                return json!({"id": id, "ok": false, "error": "prepare needs a mod id"})
                    .to_string();
            }
            reply(id, ui_api::prepare(manager, mod_id))
        }
        "check" => {
            let path = text_arg(&args, "path");
            if path.is_empty() {
                return json!({"id": id, "ok": false, "error": "check needs a path"}).to_string();
            }
            reply(id, ui_api::check(manager, Path::new(path)))
        }
        "inspect" => {
            let path = text_arg(&args, "path");
            if path.is_empty() {
                return json!({"id": id, "ok": false, "error": "inspect needs a path"}).to_string();
            }
            reply(id, ui_api::inspect(manager, Path::new(path)))
        }
        "audit" => json!({"id": id, "ok": true, "data": audit(manager)}).to_string(),
        "updates" => reply(id, ui_api::updates(manager)),
        "usage" => reply(id, ui_api::usage(manager)),
        "status" => {
            let running = ui_api::game_running().unwrap_or(false);
            let active_targets = crate::claims::read_active(manager)
                .map(|active| active.len())
                .unwrap_or(0);
            // No preflight here: the window polls status every few seconds and
            // hashing every active target each time is not free. `umml status`
            // and `umml preflight` report drift on demand.
            json!({
                "id": id,
                "ok": true,
                "data": {"running": running, "active_targets": active_targets}
            })
            .to_string()
        }
        "delete" => {
            let mod_id = text_arg(&args, "id");
            match ui_api::delete(manager, mod_id) {
                Ok(freed) => {
                    json!({"id": id, "ok": true, "data": {"id": mod_id, "freed_bytes": freed}})
                        .to_string()
                }
                Err(error) => {
                    json!({"id": id, "ok": false, "error": error.to_string()}).to_string()
                }
            }
        }
        "clean" => match ui_api::clean_orphans(manager) {
            Ok(report) => json!({
                "id": id,
                "ok": true,
                "data": {
                    "removed": report.removed,
                    "freed_bytes": report.freed,
                    "adopted": report.adopted.ids,
                    "kept": report.kept,
                }
            })
            .to_string(),
            Err(error) => json!({"id": id, "ok": false, "error": error.to_string()}).to_string(),
        },
        "adopt" => reply(id, ui_api::adopt(manager)),
        "apply" => {
            let dat = text_arg(&args, "dat");
            if dat.is_empty() {
                return json!({"id": id, "ok": false, "error": "apply needs the game data directory"})
                    .to_string();
            }
            let meta = resolve_meta(manager, dat, text_arg(&args, "meta"));
            match game_running() {
                Ok(true) => {
                    return json!({"id": id, "ok": false, "error": "the game is running; close it before applying"}).to_string()
                }
                Err(error) => {
                    return json!({"id": id, "ok": false, "error": format!("could not check the game process: {error}")}).to_string()
                }
                Ok(false) => {}
            }
            reply(
                id,
                ui_api::apply(
                    manager,
                    Path::new(dat),
                    &meta,
                    text_arg(&args, "profile"),
                    text_arg(&args, "region"),
                ),
            )
        }
        "update" => {
            let path = text_arg(&args, "path");
            match args.get("id").and_then(Value::as_i64) {
                Some(submission) => {
                    let file_id = args.get("fileId").and_then(Value::as_i64);
                    reply(id, ui_api::update_from_submission(manager, submission, file_id))
                }
                None if !path.is_empty() => reply(
                    id,
                    ui_api::update_from_path(manager, Path::new(path), None),
                ),
                None => json!({"id": id, "ok": false, "error": "update needs a path or a submission id"})
                    .to_string(),
            }
        }
        "restore" => {
            let dat = text_arg(&args, "dat");
            if dat.is_empty() {
                return json!({"id": id, "ok": false, "error": "restore needs the game data directory"})
                    .to_string();
            }
            let meta = resolve_meta(manager, dat, text_arg(&args, "meta"));
            match game_running() {
                Ok(true) => {
                    return json!({"id": id, "ok": false, "error": "the game is running; close it before restoring"}).to_string()
                }
                Err(error) => {
                    return json!({"id": id, "ok": false, "error": format!("could not check the game process: {error}")}).to_string()
                }
                Ok(false) => {}
            }
            reply(id, ui_api::restore(manager, Path::new(dat), &meta))
        }
        other => {
            json!({"id": id, "ok": false, "error": format!("unknown command: {other}")}).to_string()
        }
    }
}

/// Prefer the metadata path the reference build recorded (often the decrypted
/// cache its prepared records were fingerprinted against).
fn resolve_meta(manager: &Path, dat: &str, provided: &str) -> PathBuf {
    if !provided.is_empty() {
        return PathBuf::from(provided);
    }
    let recorded = ui_api::settings_get(manager)
        .ok()
        .and_then(|value| {
            value
                .get("meta_path")
                .and_then(Value::as_str)
                .map(PathBuf::from)
        })
        .filter(|path| path.is_file());
    recorded.unwrap_or_else(|| {
        Path::new(dat)
            .parent()
            .map(|parent| parent.join("meta"))
            .unwrap_or_else(|| PathBuf::from("meta"))
    })
}

#[derive(Debug, Serialize)]
pub struct Check {
    pub name: String,
    pub passed: bool,
    pub detail: String,
}

impl Check {
    fn new(name: &str, passed: bool, detail: impl Into<String>) -> Self {
        Self {
            name: name.to_string(),
            passed,
            detail: detail.into(),
        }
    }
}

/// Read-only audit of the command surface, run against a real library.
///
/// Apply is excluded on purpose: an audit must never write to the game.
pub fn audit(manager: &Path) -> Vec<Check> {
    let mut checks = Vec::new();

    let summary = handle(manager, r#"{"id":1,"cmd":"library_summary"}"#);
    let parsed: Value = serde_json::from_str(&summary).unwrap_or(json!({}));
    let ok = parsed.get("ok").and_then(Value::as_bool).unwrap_or(false);
    let mods = parsed
        .pointer("/data/mods")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let profiles = parsed
        .pointer("/data/profiles")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    checks.push(Check::new(
        "library_summary",
        ok,
        format!("{} mod(s), {} profile(s)", mods.len(), profiles.len()),
    ));

    for profile in &profiles {
        let name = profile.as_str().unwrap_or_default();
        let request = json!({"id": 2, "cmd": "plan", "args": {"profile": name}}).to_string();
        let plan = handle(manager, &request);
        let parsed: Value = serde_json::from_str(&plan).unwrap_or(json!({}));
        let ok = parsed.get("ok").and_then(Value::as_bool).unwrap_or(false);
        let claims = parsed
            .pointer("/data/claims")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let blockers = parsed
            .pointer("/data/blockers")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        checks.push(Check::new(
            &format!("plan:{name}"),
            ok,
            format!("{claims} claim(s), {blockers} blocker(s)"),
        ));
    }

    let settings = handle(manager, r#"{"id":3,"cmd":"settings_get"}"#);
    let parsed: Value = serde_json::from_str(&settings).unwrap_or(json!({}));
    let ok = parsed.get("ok").and_then(Value::as_bool).unwrap_or(false);
    let dat = parsed
        .pointer("/data/dat_path")
        .and_then(Value::as_str)
        .unwrap_or("");
    let meta = parsed
        .pointer("/data/meta_path")
        .and_then(Value::as_str)
        .unwrap_or("");
    checks.push(Check::new(
        "settings",
        ok && !dat.is_empty(),
        format!(
            "dat_path {} · meta {} ",
            if dat.is_empty() { "missing" } else { "present" },
            if meta.is_empty() {
                "missing"
            } else {
                "present"
            }
        ),
    ));

    match ui_api::open_metadata(manager, None) {
        Ok(_) => checks.push(Check::new(
            "metadata opens",
            true,
            "settings or built-in key",
        )),
        Err(error) => checks.push(Check::new("metadata opens", false, error.to_string())),
    }

    // The window decides what to show from this same answer, so a disagreement
    // between CLI and UI becomes visible here instead of at first launch.
    match ui_api::library_summary(manager, None) {
        Ok(summary) => checks.push(Check::new(
            "game found",
            summary.game_found,
            if summary.game_found {
                "settings path or detection"
            } else {
                "detection found nothing and settings has no usable dat_path"
            },
        )),
        Err(error) => checks.push(Check::new("game found", false, error.to_string())),
    }

    let unknown = handle(manager, r#"{"id":4,"cmd":"nonsense"}"#);
    let parsed: Value = serde_json::from_str(&unknown).unwrap_or(json!({}));
    checks.push(Check::new(
        "unknown command is rejected",
        parsed.get("ok") == Some(&json!(false)),
        parsed.get("error").and_then(Value::as_str).unwrap_or(""),
    ));

    let malformed = handle(manager, "{not json");
    let parsed: Value = serde_json::from_str(&malformed).unwrap_or(json!({}));
    checks.push(Check::new(
        "malformed request is rejected",
        parsed.get("ok") == Some(&json!(false)),
        parsed.get("error").and_then(Value::as_str).unwrap_or(""),
    ));

    checks
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Layout {
        root: PathBuf,
    }

    impl Layout {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("umml-bridge-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("root");
            let mods = json!({
                "version": 2,
                "mods": [{"id": "a", "name": "A", "version": "1", "prepared_path": "C:/x",
                          "files": {"dd/a": "79d9cd726d03ccab8bbcf7ad591f69fcf99c8895e834a82d1153615e950d0511"}}]
            });
            let profiles =
                json!({"version": 2, "profiles": [{"name": "Default", "enabled": ["a"]}]});
            fs::write(root.join("mods.json"), mods.to_string()).expect("mods");
            fs::write(root.join("profiles.json"), profiles.to_string()).expect("profiles");
            fs::write(
                root.join("settings.json"),
                json!({"dat_path": "D:/dat"}).to_string(),
            )
            .expect("settings");
            Self { root }
        }
    }

    impl Drop for Layout {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn answers_a_library_summary() {
        let layout = Layout::new("summary");
        let reply: Value =
            serde_json::from_str(&handle(&layout.root, r#"{"id":1,"cmd":"library_summary"}"#))
                .expect("json");
        assert_eq!(reply["ok"], json!(true));
        assert_eq!(reply["data"]["mods"][0]["id"], json!("a"));
    }

    #[test]
    fn audits_a_healthy_library() {
        let layout = Layout::new("audit");
        let checks = audit(&layout.root);
        // Environment checks cannot pass on a machine without the game or a metadata
        // database; they are exercised against a real library by `umml selftest`.
        // Everything that depends only on this synthetic library must pass.
        let environment = ["metadata opens", "game found"];
        let failed: Vec<_> = checks
            .iter()
            .filter(|check| !check.passed && !environment.contains(&check.name.as_str()))
            .collect();
        assert!(failed.is_empty(), "{failed:?}");
        assert!(checks.iter().any(|check| check.name == "plan:Default"));
        assert!(checks.iter().any(|check| check.name == "settings"));
        assert!(checks.iter().any(|check| check.name == "game found"));
    }

    #[test]
    fn rejects_garbage_without_panicking() {
        let layout = Layout::new("garbage");
        let reply = handle(&layout.root, "{not json");
        assert!(reply.contains("\"ok\":false"));
    }
}
