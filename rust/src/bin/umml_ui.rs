//! Native window for the manager.
//!
//! The webview loads the UI through an internal protocol (`umml://`), never a
//! local HTTP server: no port, no token, no page from another origin able to
//! reach the app. Files are served from the `ui/` directory and confined to it.

use std::borrow::Cow;
use std::fs;
use std::path::PathBuf;

use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::WindowBuilder;
use wry::http::{header::CONTENT_TYPE, Response};
use wry::WebViewBuilder;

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

fn main() -> wry::Result<()> {
    let root = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("ui"));
    let root = root.canonicalize().unwrap_or(root);

    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("Uma Mod Manager")
        .with_inner_size(LogicalSize::new(1100.0, 720.0))
        .build(&event_loop)
        .expect("window");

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
        .with_url("umml://localhost/index.html")
        .build(&window)?;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            *control_flow = ControlFlow::Exit;
        }
        let _ = &webview;
    });
}
