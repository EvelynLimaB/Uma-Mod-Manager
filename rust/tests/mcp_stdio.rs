//! The MCP server, spoken to as a client would.
//!
//! These tests start the real binary and drive the real protocol over stdin and
//! stdout: the only way to prove the stream is clean and the tools are gated.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{json, Value};

struct Server {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Server {
    fn start(manager: &PathBuf, allow_write: bool) -> Self {
        let exe = env!("CARGO_BIN_EXE_umml-mcp");
        let mut command = Command::new(exe);
        command
            .arg("--manager")
            .arg(manager)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if allow_write {
            command.arg("--allow-write");
        }
        let mut child = command.spawn().expect("spawn umml-mcp");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        Self {
            child,
            stdin,
            stdout,
        }
    }

    fn send(&mut self, message: Value) {
        writeln!(self.stdin, "{message}").expect("write request");
        self.stdin.flush().expect("flush");
    }

    fn receive(&mut self) -> Value {
        let mut line = String::new();
        self.stdout.read_line(&mut line).expect("read reply");
        assert!(!line.trim().is_empty(), "the server closed the stream");
        serde_json::from_str(&line).unwrap_or_else(|error| panic!("not JSON: {line}: {error}"))
    }

    fn call(&mut self, id: i64, method: &str, params: Value) -> Value {
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        self.receive()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn empty_manager(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("umml-mcp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("manager");
    root
}

#[test]
fn initialises_and_lists_only_read_tools_by_default() {
    let manager = empty_manager("read");
    let mut server = Server::start(&manager, false);

    let init = server.call(1, "initialize", json!({}));
    assert_eq!(init["result"]["protocolVersion"], json!("2024-11-05"));
    assert!(init["result"]["capabilities"]["tools"].is_object());

    // The client's follow-up notification must not produce a reply: proving that
    // means the next reply we read belongs to the next request.
    server.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    let list = server.call(2, "tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().expect("tools");
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert!(names.contains(&"library"), "{names:?}");
    assert!(names.contains(&"plan"), "{names:?}");
    assert!(
        names.contains(&"check"),
        "package validation must be readable: {names:?}"
    );
    assert!(names.contains(&"inspect"), "{names:?}");
    assert!(
        !names.contains(&"apply"),
        "write tools must be hidden: {names:?}"
    );
    assert!(!names.contains(&"install"), "{names:?}");

    let _ = std::fs::remove_dir_all(&manager);
}

#[test]
fn with_write_allowed_the_tools_appear_and_the_gate_still_answers() {
    let manager = empty_manager("write");
    let mut server = Server::start(&manager, true);

    let list = server.call(1, "tools/list", json!({}));
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert!(names.contains(&"apply"), "{names:?}");
    assert!(names.contains(&"restore"), "{names:?}");

    // A read tool works on an empty library and answers as text, not as a crash.
    let library = server.call(2, "tools/call", json!({"name": "library", "arguments": {}}));
    assert_eq!(library["result"]["isError"], json!(false), "{library}");
    let text = library["result"]["content"][0]["text"]
        .as_str()
        .expect("text");
    assert!(text.contains("mods"), "{text}");

    let _ = std::fs::remove_dir_all(&manager);
}

#[test]
fn a_write_tool_without_permission_is_refused_in_band() {
    let manager = empty_manager("denied");
    let mut server = Server::start(&manager, false);

    // Even if the client calls it by name, the server refuses instead of acting.
    let reply = server.call(
        1,
        "tools/call",
        json!({"name": "apply", "arguments": {"dat": "C:/does/not/matter"}}),
    );
    assert_eq!(reply["result"]["isError"], json!(true), "{reply}");
    let text = reply["result"]["content"][0]["text"]
        .as_str()
        .expect("text");
    assert!(text.contains("--allow-write"), "{text}");

    let _ = std::fs::remove_dir_all(&manager);
}

#[test]
fn unknown_tools_and_methods_answer_with_errors_not_silence() {
    let manager = empty_manager("errors");
    let mut server = Server::start(&manager, false);

    let unknown_tool = server.call(1, "tools/call", json!({"name": "explode", "arguments": {}}));
    // An unknown tool is a client mistake, so it is a protocol error rather than a
    // tool result; either way it must not be silence.
    assert_eq!(
        unknown_tool["error"]["code"],
        json!(-32602),
        "{unknown_tool}"
    );
    assert!(
        unknown_tool["error"]["message"]
            .as_str()
            .unwrap_or("")
            .contains("explode"),
        "{unknown_tool}"
    );

    let unknown_method = server.call(2, "tools/dance", json!({}));
    assert_eq!(
        unknown_method["error"]["code"],
        json!(-32601),
        "{unknown_method}"
    );

    let _ = std::fs::remove_dir_all(&manager);
}
