//! Native window for the manager.
//!
//! The webview loads the UI through an internal protocol (`umml://`), never a
//! local HTTP server: no port, no token, no page from another origin able to
//! reach the app. Files are served from the `ui/` directory and confined to it.
//!
//! The page talks to the core through `window.ipc.postMessage`: a JSON command in,
//! a JSON reply evaluated back through `window.__ummlReply`.

use std::borrow::Cow;
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde::Serialize;
use serde_json::{json, Value};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::WindowBuilder;
use umml_core::ui_api::{self, UiError};
use wry::http::{header::CONTENT_TYPE, Response};
use wry::{WebView, WebViewBuilder};

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        _ => "application/octet-stream",
    }
}

fn respond(status: u16, content_type: &str, body: Vec<u8>) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, content_type)
        .body(Cow::Owned(body))
        .expect("static response")
}

fn argument(name: &str) -> Option<String> {
    let mut arguments = std::env::args();
    while let Some(value) = arguments.next() {
        if value == name {
            return arguments.next();
        }
    }
    None
}

/// Refuse to write while the game is running, and refuse to guess.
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

/// The Windows manager root, matching the reference build.
fn default_manager() -> PathBuf {
    match std::env::var("LOCALAPPDATA") {
        Ok(local) => PathBuf::from(local).join("UMML Manager"),
        Err(_) => PathBuf::from("."),
    }
}

fn text_arg<'a>(args: &'a Value, name: &str) -> &'a str {
    args.get(name).and_then(Value::as_str).unwrap_or("")
}

fn reply<T: Serialize>(id: Value, result: Result<T, UiError>) -> String {
    match result {
        Ok(data) => json!({"id": id, "ok": true, "data": data}).to_string(),
        Err(error) => json!({"id": id, "ok": false, "error": error.to_string()}).to_string(),
    }
}

fn handle_message(manager: &Path, body: &str) -> String {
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
        "library_summary" => reply(id, ui_api::library_summary(manager)),
        "plan" => reply(id, ui_api::plan(manager, text_arg(&args, "profile"), text_arg(&args, "region"))),
        "settings_get" => reply(id, ui_api::settings_get(manager)),
        "settings_set" => reply(id, ui_api::settings_set(manager, &args)),
        "apply" => {
            let dat = text_arg(&args, "dat");
            if dat.is_empty() {
                return json!({"id": id, "ok": false, "error": "apply needs the game data directory"}).to_string();
            }
            let meta = {
                let provided = text_arg(&args, "meta");
                if !provided.is_empty() {
                    PathBuf::from(provided)
                } else {
                    // Prefer the metadata path the reference build recorded: it may
                    // be the decrypted cache, which is what its prepared records
                    // were fingerprinted against.
                    let recorded = ui_api::settings_get(manager)
                        .ok()
                        .and_then(|value| value.get("meta_path").and_then(Value::as_str).map(PathBuf::from))
                        .filter(|path| path.is_file());
                    recorded.unwrap_or_else(|| {
                        Path::new(dat)
                            .parent()
                            .map(|parent| parent.join("meta"))
                            .unwrap_or_else(|| PathBuf::from("meta"))
                    })
                }
            };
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
        other => json!({"id": id, "ok": false, "error": format!("unknown command: {other}")}).to_string(),
    }
}

fn main() -> wry::Result<()> {
    let root = argument("--ui")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("ui"));
    let root = root.canonicalize().unwrap_or(root);
    let manager = argument("--manager")
        .map(PathBuf::from)
        .unwrap_or_else(default_manager);

    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("Uma Mod Manager")
        .with_inner_size(LogicalSize::new(1100.0, 720.0))
        .build(&event_loop)
        .expect("window");

    let webview_slot: Rc<RefCell<Option<WebView>>> = Rc::new(RefCell::new(None));
    let slot_for_ipc = Rc::clone(&webview_slot);

    let served = root.clone();
    let webview = WebViewBuilder::new()
        .with_custom_protocol("umml".into(), move |_id, request| {
            let path = request.uri().path().trim_start_matches('/').to_string();
            let path = if path.is_empty() { "index.html".to_string() } else { path };

            let candidate = served.join(&path);
            let resolved = match candidate.canonicalize() {
                Ok(resolved) => resolved,
                Err(_) => return respond(404, "text/plain", b"not found".to_vec()),
            };
            // Confine every read to the UI directory.
            if !resolved.starts_with(&served) || !resolved.is_file() {
                return respond(404, "text/plain", b"not found".to_vec());
            }
            match fs::read(&resolved) {
                Ok(bytes) => respond(200, content_type(&path), bytes),
                Err(error) => respond(500, "text/plain", error.to_string().into_bytes()),
            }
        })
        .with_ipc_handler(move |request| {
            let body = request.body().clone();
            eprintln!("ipc in: {body}");
            let response = handle_message(&manager, &body);
            eprintln!("ipc out: {response}");
            if let Some(webview) = slot_for_ipc.borrow().as_ref() {
                let script = format!("window.__ummlReply({response});");
                if let Err(error) = webview.evaluate_script(&script) {
                    eprintln!("ipc evaluate failed: {error}");
                }
            } else {
                eprintln!("ipc dropped: webview slot not ready");
            }
        })
        .with_url("umml://localhost/index.html")
        .build(&window)?;

    *webview_slot.borrow_mut() = Some(webview);
    // The page may have asked before the slot existed; tell it we are ready.
    if let Some(webview) = webview_slot.borrow().as_ref() {
        let _ = webview.evaluate_script("window.__ummlBoot && window.__ummlBoot();");
    }

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            *control_flow = ControlFlow::Exit;
        }
    });
}
