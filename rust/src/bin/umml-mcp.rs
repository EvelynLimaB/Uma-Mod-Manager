//! MCP server over stdio, on top of the same command surface the window uses.
//!
//! Protocol: JSON-RPC 2.0, one message per line, stdout carries protocol only —
//! every diagnostic goes to stderr, because a stray `println!` corrupts the stream.
//!
//! Write tools are off by default. An agent that can silently apply, delete or
//! launch has more power than a user granted by opening a manager.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use umml_core::ui_bridge;

const PROTOCOL: &str = "2024-11-05";

/// One tool: the bridge command behind it, whether it changes anything, and the
/// schema an agent sees.
struct Tool {
    name: &'static str,
    command: &'static str,
    write: bool,
    description: &'static str,
    properties: Value,
    required: Vec<&'static str>,
}

fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "detect_game",
            command: "detect",
            write: true,
            description: "Find the game installation and record its paths in settings.",
            properties: json!({}),
            required: vec![],
        },
        Tool {
            name: "library",
            command: "library_summary",
            write: false,
            description: "List the mods in the library with their enabled state, conflicts and pending changes.",
            properties: json!({"profile": {"type": "string", "description": "profile name, optional"}}),
            required: vec![],
        },
        Tool {
            name: "plan",
            command: "plan",
            write: false,
            description: "Show what a profile would install: targets, the game asset behind each, and blockers.",
            properties: json!({
                "profile": {"type": "string"},
                "region": {"type": "string"}
            }),
            required: vec![],
        },
        Tool {
            name: "search",
            command: "discover",
            write: false,
            description: "Search the GameBanana catalogue for this game's server.",
            properties: json!({
                "query": {"type": "string"},
                "page": {"type": "number"},
                "perPage": {"type": "number"}
            }),
            required: vec![],
        },
        Tool {
            name: "files",
            command: "files",
            write: false,
            description: "List the downloadable files of one catalogue submission.",
            properties: json!({"id": {"type": "number"}}),
            required: vec!["id"],
        },
        Tool {
            name: "updates",
            command: "updates",
            write: false,
            description: "Installed mods whose catalogue submission has a newer file.",
            properties: json!({}),
            required: vec![],
        },
        Tool {
            name: "usage",
            command: "usage",
            write: false,
            description: "Disk used per mod, plus the download cache and orphaned folders.",
            properties: json!({}),
            required: vec![],
        },
        Tool {
            name: "settings",
            command: "settings_get",
            write: false,
            description: "Read the manager settings (paths, theme, metadata key).",
            properties: json!({}),
            required: vec![],
        },
        Tool {
            name: "info",
            command: "info",
            write: false,
            description: "One mod: source, targets, prepared path and the profiles that enable it.",
            properties: json!({"id": {"type": "string"}}),
            required: vec!["id"],
        },
        Tool {
            name: "check",
            command: "check",
            write: false,
            description: "Validate a mod package: which game targets it claims, what is unmapped, and whether it would install anything.",
            properties: json!({"path": {"type": "string", "description": "mod folder or archive"}}),
            required: vec!["path"],
        },
        Tool {
            name: "inspect",
            command: "inspect",
            write: false,
            description: "Read one bundle: its AssetBundle name, the game target it maps to, and the asset behind it.",
            properties: json!({"path": {"type": "string"}}),
            required: vec!["path"],
        },
        Tool {
            name: "audit",
            command: "audit",
            write: false,
            description: "Read-only audit of the library, settings and metadata.",
            properties: json!({}),
            required: vec![],
        },
        Tool {
            name: "status",
            command: "status",
            write: false,
            description: "Whether the game is running and how many files the manager owns.",
            properties: json!({}),
            required: vec![],
        },
        Tool {
            name: "configure",
            command: "settings_set",
            write: true,
            description: "Write settings: dat_path, meta_path, meta_key or theme.",
            properties: json!({
                "dat_path": {"type": "string"},
                "meta_path": {"type": "string"},
                "meta_key": {"type": "string"},
                "theme": {"type": "string"}
            }),
            required: vec![],
        },
        Tool {
            name: "prepare",
            command: "prepare",
            write: true,
            description: "Decode a mod's bundles into prepared targets.",
            properties: json!({"id": {"type": "string"}}),
            required: vec!["id"],
        },
        Tool {
            name: "create_profile",
            command: "profile_create",
            write: true,
            description: "Create an empty profile.",
            properties: json!({"name": {"type": "string"}}),
            required: vec!["name"],
        },
        Tool {
            name: "update",
            command: "update",
            write: true,
            description: "Replace an installed mod with a newer package or catalogue file. The new version is prepared beside the old one and switched only if it succeeds.",
            properties: json!({
                "path": {"type": "string", "description": "local folder or archive"},
                "id": {"type": "number", "description": "catalogue submission id"},
                "fileId": {"type": "number"}
            }),
            required: vec![],
        },
        Tool {
            name: "install",
            command: "install",
            write: true,
            description: "Download a catalogue submission, import, prepare and enable it.",
            properties: json!({
                "id": {"type": "number", "description": "submission id"},
                "fileId": {"type": "number", "description": "optional file id"}
            }),
            required: vec!["id"],
        },
        Tool {
            name: "import",
            command: "import",
            write: true,
            description: "Import a mod folder or archive already on disk, then prepare it.",
            properties: json!({"path": {"type": "string"}}),
            required: vec!["path"],
        },
        Tool {
            name: "enable",
            command: "enable",
            write: true,
            description: "Enable or disable a mod in a profile.",
            properties: json!({
                "profile": {"type": "string"},
                "id": {"type": "string"},
                "enabled": {"type": "boolean"}
            }),
            required: vec!["id"],
        },
        Tool {
            name: "delete",
            command: "delete",
            write: true,
            description: "Delete a mod's files and registry entry.",
            properties: json!({"id": {"type": "string"}}),
            required: vec!["id"],
        },
        Tool {
            name: "adopt",
            command: "adopt",
            write: true,
            description: "Register mod folders that exist on disk but not in the registry.",
            properties: json!({}),
            required: vec![],
        },
        Tool {
            name: "clean",
            command: "clean",
            write: true,
            description: "Adopt unregistered mods, then delete what is not a mod and clear the download cache.",
            properties: json!({}),
            required: vec![],
        },
        Tool {
            name: "apply",
            command: "apply",
            write: true,
            description: "Write a profile to the game. Refuses while the game is running.",
            properties: json!({
                "dat": {"type": "string"},
                "profile": {"type": "string"},
                "region": {"type": "string"}
            }),
            required: vec!["dat"],
        },
        Tool {
            name: "restore",
            command: "restore",
            write: true,
            description: "Put the game back to vanilla from the baselines. Refuses while the game is running.",
            properties: json!({"dat": {"type": "string"}}),
            required: vec!["dat"],
        },
        Tool {
            name: "launch",
            command: "launch",
            write: true,
            description: "Start the game through Steam.",
            properties: json!({"dryRun": {"type": "boolean"}}),
            required: vec![],
        },
    ]
}

fn main() {
    let mut manager = default_manager();
    let mut allow_write = false;
    let mut args = std::env::args().skip(1);
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--manager" => {
                if let Some(path) = args.next() {
                    manager = PathBuf::from(path);
                }
            }
            "--allow-write" => allow_write = true,
            "--help" | "-h" => {
                println!(
                    "umml-mcp — MCP server over stdio for Uma Mod Manager\n\n\
                     Usage: umml-mcp [--manager <dir>] [--allow-write]\n\n\
                     Without --allow-write every tool that changes anything is refused."
                );
                return;
            }
            other => eprintln!("ignoring unknown argument: {other}"),
        }
    }

    eprintln!(
        "umml-mcp: manager {}, write {}",
        manager.display(),
        if allow_write { "enabled" } else { "disabled" }
    );

    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(&line) {
            Ok(value) => value,
            Err(error) => {
                let reply = error_reply(Value::Null, -32700, &format!("parse error: {error}"));
                let _ = writeln!(stdout, "{reply}");
                let _ = stdout.flush();
                continue;
            }
        };

        // Notifications carry no id and must not be answered.
        let id = request.get("id").cloned();
        let method = request.get("method").and_then(Value::as_str).unwrap_or("");
        let params = request.get("params").cloned().unwrap_or(json!({}));

        let response = match method {
            "initialize" => Some(json!({
                "protocolVersion": PROTOCOL,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "umml-mcp", "version": env!("CARGO_PKG_VERSION")}
            })),
            "ping" => Some(json!({})),
            "tools/list" => Some(json!({ "tools": tool_list(allow_write) })),
            "tools/call" => Some(call_tool(&manager, allow_write, &params)),
            "notifications/initialized" | "notifications/cancelled" | "initialized" => None,
            other => {
                if id.is_some() {
                    let reply = error_reply(
                        id.clone().unwrap_or(Value::Null),
                        -32601,
                        &format!("unknown method: {other}"),
                    );
                    let _ = writeln!(stdout, "{reply}");
                    let _ = stdout.flush();
                }
                None
            }
        };

        if let (Some(id), Some(result)) = (id, response) {
            let reply = match result.get("__error") {
                Some(error) => error_reply(id, -32602, error.as_str().unwrap_or("bad request")),
                None => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            };
            let _ = writeln!(stdout, "{reply}");
            let _ = stdout.flush();
        }
    }
}

fn default_manager() -> PathBuf {
    match std::env::var("LOCALAPPDATA") {
        Ok(local) => PathBuf::from(local).join("UMML Manager"),
        Err(_) => PathBuf::from("."),
    }
}

fn tool_list(allow_write: bool) -> Vec<Value> {
    tools()
        .into_iter()
        .filter(|tool| allow_write || !tool.write)
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": if tool.write {
                    format!("{} (changes the machine; requires --allow-write)", tool.description)
                } else {
                    tool.description.to_string()
                },
                "inputSchema": {
                    "type": "object",
                    "properties": tool.properties,
                    "required": tool.required,
                }
            })
        })
        .collect()
}

fn call_tool(manager: &Path, allow_write: bool, params: &Value) -> Value {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return json!({"__error": "tools/call needs a tool name"});
    };
    let Some(tool) = tools().into_iter().find(|tool| tool.name == name) else {
        return json!({"__error": format!("unknown tool: {name}")});
    };
    if tool.write && !allow_write {
        return tool_error(format!(
            "{} changes the machine and this server was started without --allow-write",
            tool.name
        ));
    }

    let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
    let request = json!({
        "id": 1,
        "cmd": tool.command,
        "args": arguments,
    });
    let reply = ui_bridge::handle(manager, &request.to_string());
    let parsed: Value = match serde_json::from_str(&reply) {
        Ok(value) => value,
        Err(error) => return tool_error(format!("bridge answered with invalid JSON: {error}")),
    };

    if parsed.get("ok").and_then(Value::as_bool) == Some(true) {
        let data = parsed.get("data").cloned().unwrap_or(Value::Null);
        tool_text(
            serde_json::to_string_pretty(&data).unwrap_or_else(|_| data.to_string()),
            false,
        )
    } else {
        let error = parsed
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("the command failed")
            .to_string();
        tool_error(error)
    }
}

/// A tool result the way MCP expects it.
fn tool_text(text: String, is_error: bool) -> Value {
    json!({
        "content": [{"type": "text", "text": text}],
        "isError": is_error
    })
}

fn tool_error(message: String) -> Value {
    tool_text(message, true)
}

fn error_reply(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": code, "message": message}
    })
}
