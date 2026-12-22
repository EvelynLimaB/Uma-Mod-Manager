//! Native window for the manager.
//!
//! The webview loads the UI through an internal protocol (`umml://`), never a
//! local HTTP server: no port, no token, no page from another origin able to
//! reach the app. Files are served from the `ui/` directory and confined to it.
//!
//! Commands run on a worker thread and come back as an event, so a download never
//! freezes the window.

// The window is a GUI program. Without this the binary is linked as a console
// application and Windows opens a black cmd window beside the app on every launch.
// Debug builds keep the console: that is where diagnostics go while developing.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]


#[cfg(windows)]
mod window {
    use std::borrow::Cow;
    use std::fs;
    use std::path::{Path, PathBuf};

    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoop, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use umml_core::jobs::{self, JobEvent, JobKind, Queue};
    use umml_core::ui_bridge;
    use wry::http::{header::CONTENT_TYPE, Response};
    use wry::WebViewBuilder;

    enum UserEvent {
        /// A finished command, ready to be evaluated in the page.
        Reply(String),
        /// A file dropped on the window, to import off the UI thread.
        Import(PathBuf),
        /// A page notification (no pending promise behind it).
        Notify(String),
    }

    /// Writes a diagnostic line to stderr, if there is a stderr to write to.
    ///
    /// A GUI-subsystem process started from Explorer has none. `eprintln!` panics when
    /// the write fails, and a panic in the IPC thread would drop the reply the page is
    /// waiting for. So this ignores the error on purpose.
    fn note(line: std::fmt::Arguments<'_>) {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "{line}");
    }

    /// The window icon: the PNG in `assets/icon.png`, decoded to RGBA by `build.rs`.
    ///
    /// The executable also carries the `.ico` as a Win32 resource, which is what Explorer
    /// and shortcuts read. This is for the running window: title bar and taskbar.
    fn window_icon() -> Option<tao::window::Icon> {
        let rgba = include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba"));
        let width: u32 = env!("ICON_WIDTH").parse().ok()?;
        let height: u32 = env!("ICON_HEIGHT").parse().ok()?;
        tao::window::Icon::from_rgba(rgba.to_vec(), width, height).ok()
    }

    /// Append one command and its outcome where a user can read them.
    ///
    /// The window has no console, so an error that is only on stderr is an error
    /// nobody sees.
    fn log_line(manager: &Path, request: &str, response: &str) {
        use std::io::Write;

        let directory = manager.join("logs");
        if fs::create_dir_all(&directory).is_err() {
            return;
        }
        let Ok(mut file) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(directory.join("ui.log"))
        else {
            return;
        };
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or(0);
        let command: String = request.chars().take(200).collect();
        // Long enough to hold a library summary: a log that truncates the answer
        // sends the reader back to the debugger.
        let outcome: String = response.chars().take(4000).collect();
        let _ = writeln!(file, "{stamp} {command} -> {outcome}");
    }

    /// Content type from the bytes, because the cache keeps no extension.
    fn image_type(bytes: &[u8]) -> &'static str {
        if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
            "image/png"
        } else if bytes.starts_with(&[0xFF, 0xD8]) {
            "image/jpeg"
        } else if bytes.starts_with(b"GIF8") {
            "image/gif"
        } else if bytes.len() > 12 && &bytes[8..12] == b"WEBP" {
            "image/webp"
        } else {
            "application/octet-stream"
        }
    }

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

    /// Run the IPC request through the job queue when it is an install/update/cancel.
    /// Other commands return `None` and keep the per-message thread path.
    fn queued_command(queue: &Queue, body: &str) -> Option<String> {
        let request: serde_json::Value = serde_json::from_str(body).ok()?;
        let id = request
            .get("id")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let cmd = request.get("cmd").and_then(serde_json::Value::as_str)?;
        let args = request
            .get("args")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        let (job, mod_id) = match cmd {
            "install" => {
                let mod_id = args.get("id").and_then(serde_json::Value::as_i64)?;
                if mod_id == 0 {
                    return None;
                }
                let file_id = args.get("fileId").and_then(serde_json::Value::as_i64);
                let key = args
                    .get("key")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string);
                let job = queue.enqueue(mod_id, JobKind::Install { file_id, key });
                (job, mod_id)
            }
            "update" => {
                // Only catalogue updates (numeric id) download; `path` updates are local.
                let mod_id = args.get("id").and_then(serde_json::Value::as_i64)?;
                let file_id = args.get("fileId").and_then(serde_json::Value::as_i64);
                let job = queue.enqueue(mod_id, JobKind::Update { file_id });
                (job, mod_id)
            }
            "cancel" => {
                let job = args.get("job").and_then(serde_json::Value::as_u64)?;
                let cancelled = queue.cancel(job);
                note(format_args!("ipc cancel job {job} -> {cancelled}"));
                return Some(
                    serde_json::json!({
                        "id": id,
                        "ok": true,
                        "data": {"cancelled": cancelled},
                    })
                    .to_string(),
                );
            }
            _ => return None,
        };
        note(format_args!("ipc {cmd} {mod_id} -> job {job}"));
        Some(
            serde_json::json!({
                "id": id,
                "ok": true,
                "data": {"job": job, "state": "queued"},
            })
            .to_string(),
        )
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

    pub fn run() -> wry::Result<()> {
        // A window binary that swallows --help looks broken from a terminal.
        for flag in std::env::args().skip(1) {
            match flag.as_str() {
                "--help" | "-h" => {
                    println!(
                        "\
    Uma Mod Manager â€” window

    Usage
      umml_ui [--ui <folder>] [--manager <dir>]

      --ui       Folder the window loads (default: ui beside the binary)
      --manager  Library folder (default: %LOCALAPPDATA%\\UMML Manager)

    The window is the graphical interface. For the command line, run `umml help`."
                    );
                    return Ok(());
                }
                "--version" | "-V" => {
                    println!("Uma Mod Manager {}", env!("CARGO_PKG_VERSION"));
                    return Ok(());
                }
                _ => {}
            }
        }

        // The UI is compiled into the binary, so the program is one file that works
        // alone. `--ui` still points at a folder for development (live edits).
        let served = argument("--ui").map(|folder| {
            let folder = PathBuf::from(folder);
            folder.canonicalize().unwrap_or(folder)
        });
        let manager = argument("--manager")
            .map(PathBuf::from)
            .unwrap_or_else(default_manager);

        let event_loop: EventLoop<UserEvent> = EventLoopBuilder::with_user_event().build();
        let proxy = event_loop.create_proxy();
        let loop_manager = manager.clone();

        // One worker serialises installs/updates; events reach the page as notifications.
        let (job_sender, job_receiver) = std::sync::mpsc::channel::<JobEvent>();
        let queue = jobs::Queue::start(manager.clone(), move |event| {
            let _ = job_sender.send(event);
        });
        {
            let notify_proxy = proxy.clone();
            std::thread::spawn(move || {
                while let Ok(event) = job_receiver.recv() {
                    let payload = serde_json::json!({"action": "job", "event": event});
                    if notify_proxy
                        .send_event(UserEvent::Notify(payload.to_string()))
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }

        let window = WindowBuilder::new()
            .with_title("Uma Mod Manager")
            .with_inner_size(LogicalSize::new(1100.0, 720.0))
            .with_window_icon(window_icon())
            .build(&event_loop)
            .expect("window");

        let thumbs = manager.join("cache").join("thumbs");
        let webview = WebViewBuilder::new()
            .with_custom_protocol("umml".into(), move |_id, request| {
                let path = request.uri().path().trim_start_matches('/').to_string();
                let path = if path.is_empty() {
                    "index.html".to_string()
                } else {
                    path
                };

                // Cover images the manager downloaded: cached, confined, no remote URL
                // ever reaches the page.
                if let Some(name) = path.strip_prefix("thumbs/") {
                    if name.is_empty()
                        || name.contains('/')
                        || name.contains('\\')
                        || name.contains("..")
                    {
                        return respond(404, "text/plain", b"not found".to_vec());
                    }
                    let read = fs::read(thumbs.join(name));
                    if std::env::var_os("UMML_UI_TRACE").is_some() {
                        note(format_args!(
                            "ui thumbs/{name} -> {}",
                            match &read {
                                Ok(bytes) => format!("200 ({} bytes)", bytes.len()),
                                Err(error) => error.to_string(),
                            }
                        ));
                    }
                    return match read {
                        Ok(bytes) => respond(200, image_type(&bytes), bytes),
                        Err(_) => respond(404, "text/plain", b"not found".to_vec()),
                    };
                }

                if let Some(served) = &served {
                    let candidate = served.join(&path);
                    let resolved = match candidate.canonicalize() {
                        Ok(resolved) => resolved,
                        Err(_) => return respond(404, "text/plain", b"not found".to_vec()),
                    };
                    // Confine every read to the UI directory.
                    if !resolved.starts_with(served) || !resolved.is_file() {
                        return respond(404, "text/plain", b"not found".to_vec());
                    }
                    return match fs::read(&resolved) {
                        Ok(bytes) => respond(200, content_type(&path), bytes),
                        Err(error) => respond(500, "text/plain", error.to_string().into_bytes()),
                    };
                }

                let embedded: Option<&'static [u8]> = match path.as_str() {
                    "index.html" => Some(include_bytes!("../../../ui/index.html")),
                    "app.js" => Some(include_bytes!("../../../ui/app.js")),
                    "theme.css" => Some(include_bytes!("../../../ui/theme.css")),
                    _ => None,
                };
                match embedded {
                    Some(bytes) => respond(200, content_type(&path), bytes.to_vec()),
                    None => respond(404, "text/plain", b"not found".to_vec()),
                }
            })
            .with_drag_drop_handler({
                let drag_proxy = proxy.clone();
                move |event| {
                    if let wry::DragDropEvent::Drop { paths, .. } = event {
                        for path in paths {
                            let _ = drag_proxy.send_event(UserEvent::Import(path));
                        }
                    }
                    // Block the OS default so a dropped file does not navigate the page.
                    true
                }
            })
            .with_ipc_handler({
                let ipc_proxy = proxy.clone();
                move |request| {
                    // A download can take a while; never block the window on it.
                    let body = request.body().clone();
                    if let Some(reply) = queued_command(&queue, &body) {
                        log_line(&manager, &body, &reply);
                        let _ = ipc_proxy.send_event(UserEvent::Reply(reply));
                        return;
                    }
                    let manager = manager.clone();
                    let proxy = ipc_proxy.clone();
                    std::thread::spawn(move || {
                        let response = ui_bridge::handle(Path::new(&manager), &body);
                        let command = body.chars().take(80).collect::<String>();
                        let failed = response.contains("\"ok\":false");
                        note(format_args!(
                            "ipc {}{}",
                            command,
                            if failed {
                                format!(" -> {}", &response[..response.len().min(200)])
                            } else {
                                " -> ok".to_string()
                            }
                        ));
                        // A window app has nowhere to print: leave a file the user can
                        // read when something looks broken.
                        log_line(Path::new(&manager), &body, &response);
                        let _ = proxy.send_event(UserEvent::Reply(response));
                    });
                }
            })
            .with_url("umml://localhost/index.html")
            .build(&window)?;

        event_loop.run(move |event, _, control_flow| {
            *control_flow = ControlFlow::Wait;
            match event {
                Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                    *control_flow = ControlFlow::Exit;
                }
                Event::UserEvent(UserEvent::Reply(response)) => {
                    let script = format!("window.__ummlReply({response});");
                    let _ = webview.evaluate_script(&script);
                }
                Event::UserEvent(UserEvent::Import(path)) => {
                    // Same command surface as the buttons, so the drop is logged and
                    // validated exactly like a click.
                    let manager = loop_manager.clone();
                    let proxy = proxy.clone();
                    std::thread::spawn(move || {
                        let request = serde_json::json!({
                            "id": 0,
                            "cmd": "import",
                            "args": {"path": path.to_string_lossy()},
                        });
                        let reply = ui_bridge::handle(&manager, &request.to_string());
                        let notify = serde_json::json!({"action": "import", "reply": serde_json::from_str::<serde_json::Value>(&reply).unwrap_or(serde_json::Value::Null)});
                        let _ = proxy.send_event(UserEvent::Notify(notify.to_string()));
                    });
                }
                Event::UserEvent(UserEvent::Notify(text)) => {
                    let _ = webview.evaluate_script(&format!("window.__ummlNotify({text});"));
                }
                _ => {}
            }
        });
    }
}

#[cfg(windows)]
fn main() -> wry::Result<()> {
    window::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("umml_ui is the Windows window. On Linux use umml (CLI) or umml-mcp.");
    std::process::exit(1);
}
