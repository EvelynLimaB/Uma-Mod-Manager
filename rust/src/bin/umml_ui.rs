//! Native window for the manager.
//!
//! The webview loads the UI through an internal protocol (`umml://`), never a
//! local HTTP server: no port, no token, no page from another origin able to
//! reach the app. Files are served from the `ui/` directory and confined to it.
//!
//! The page talks to the core through `window.ipc.postMessage`. The dispatcher
//! itself lives in `umml_core::ui_bridge`, so the whole command surface is
//! audited without opening a window.

use std::borrow::Cow;
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::WindowBuilder;
use umml_core::ui_bridge;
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

/// The Windows manager root, matching the reference build.
fn default_manager() -> PathBuf {
    match std::env::var("LOCALAPPDATA") {
        Ok(local) => PathBuf::from(local).join("UMML Manager"),
        Err(_) => PathBuf::from("."),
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
            let response = ui_bridge::handle(Path::new(&manager), &body);
            if let Some(webview) = slot_for_ipc.borrow().as_ref() {
                let script = format!("window.__ummlReply({response});");
                let _ = webview.evaluate_script(&script);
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
