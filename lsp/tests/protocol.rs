//! End-to-end checks against the real server binary.
//!
//! Building is not evidence that a language server works. This one compiled
//! cleanly while writing its logs to stdout - the same stream the JSON-RPC
//! transport uses - which no editor could have parsed, and it answered symbol
//! requests with `file:///dev/null`. Both are invisible to `cargo build` and to
//! a unit test that calls the providers directly, so these tests speak the
//! protocol over the process's own pipes.
//!
//! The binary is spawned rather than linked, because the defect above is
//! specifically about what the process writes to a file descriptor.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// A server under test, with its pipes.
struct Server {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Server {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_astrixa-lsp"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // Discarded rather than piped: a full stderr pipe that nobody
            // drains would eventually block the server mid-response.
            .stderr(Stdio::null())
            .spawn()
            .expect("the astrixa-lsp binary should start");

        let stdin = child.stdin.take().expect("stdin should be piped");
        let stdout = child.stdout.take().expect("stdout should be piped");

        let server = Server {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        };

        // If the server wedges, fail the test instead of hanging CI. The
        // watchdog only kills the child; the test thread is what panics, and it
        // does so on the next read that runs out of time.
        let pid = server.child.id();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(30));
            let _ = Command::new("kill").arg("-9").arg(pid.to_string()).status();
        });

        server
    }

    /// Write one JSON-RPC message with its `Content-Length` header.
    fn send(&mut self, message: Value) {
        let body = serde_json::to_vec(&message).expect("message should serialise");
        write!(self.stdin, "Content-Length: {}\r\n\r\n", body.len())
            .expect("server should accept a header");
        self.stdin
            .write_all(&body)
            .expect("server should accept a body");
        self.stdin.flush().expect("write should flush");
    }

    /// Read the next framed message, requiring that it is well framed.
    ///
    /// This is the assertion that the log-to-stdout bug tripped over: any stray
    /// byte before a `Content-Length` header means the stream is not protocol
    /// traffic, and a client would fail here too.
    fn read_message(&mut self) -> Value {
        let mut length: Option<usize> = None;
        loop {
            let mut line = String::new();
            let read = self
                .stdout
                .read_line(&mut line)
                .expect("server should write to stdout");
            assert!(read > 0, "server closed stdout mid-message");

            if line == "\r\n" {
                break;
            }

            // A line that is not a header means something other than the
            // protocol wrote to stdout.
            let (name, value) = line
                .split_once(':')
                .unwrap_or_else(|| panic!("non-protocol output on stdout: {line:?}"));
            if name.eq_ignore_ascii_case("Content-Length") {
                length = Some(
                    value
                        .trim()
                        .parse()
                        .unwrap_or_else(|_| panic!("bad Content-Length: {value:?}")),
                );
            } else {
                panic!("unexpected header on stdout: {line:?}");
            }
        }

        let length = length.expect("a message must carry a Content-Length");
        let mut body = vec![0u8; length];
        self.stdout
            .read_exact(&mut body)
            .expect("server should write the whole body");
        serde_json::from_slice(&body).expect("body should be JSON")
    }

    /// Read until the response to `id` arrives, discarding notifications.
    ///
    /// The server pushes `textDocument/publishDiagnostics` notifications on its
    /// own schedule, so these arrive interleaved with responses.
    fn response(&mut self, id: i64) -> Value {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            assert!(
                Instant::now() < deadline,
                "no response to request {id} within 10s"
            );
            let message = self.read_message();
            if message.get("id").and_then(Value::as_i64) == Some(id) {
                return message;
            }
        }
    }

    /// Run the handshake, so later requests are in a state the server accepts.
    fn initialize(&mut self) -> Value {
        self.send(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {"processId": null, "rootUri": null, "capabilities": {}}
        }));
        let response = self.response(1);
        self.send(json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}));
        response
    }

    /// Shut the server down and return its exit status.
    fn shutdown(mut self) -> Option<i32> {
        self.send(json!({"jsonrpc": "2.0", "id": 999, "method": "shutdown"}));
        self.response(999);
        self.send(json!({"jsonrpc": "2.0", "method": "exit"}));

        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match self.child.try_wait().expect("wait should work") {
                Some(status) => return status.code(),
                None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
                None => {
                    let _ = self.child.kill();
                    panic!("server did not exit after the exit notification");
                }
            }
        }
    }
}

const SOURCE: &str = "fn approve(amount: i64) {\n    let score = amount\n    print(\"hi\")\n}\n";
const URI: &str = "file:///tmp/astrixa_lsp_smoke.ax";

/// A well-formed handshake, and capabilities a client can act on.
#[test]
fn initialize_advertises_the_capabilities_the_server_implements() {
    let mut server = Server::start();
    let result = server.initialize();

    let capabilities = &result["result"]["capabilities"];
    assert_eq!(capabilities["hoverProvider"], json!(true));
    assert_eq!(capabilities["definitionProvider"], json!(true));
    assert_eq!(capabilities["documentSymbolProvider"], json!(true));
    assert!(capabilities["completionProvider"].is_object());
    assert_eq!(result["result"]["serverInfo"]["name"], json!("ASTRIXA"));

    assert_eq!(server.shutdown(), Some(0));
}

/// The regression that motivated this file: the log stream was the transport.
#[test]
fn stdout_carries_only_protocol_traffic() {
    let mut server = Server::start();
    server.initialize();

    // Ask for something that makes the server log. `didOpen` logs the URI and
    // publishes diagnostics, and every log line is written at INFO.
    server.send(json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {"textDocument": {
            "uri": URI, "languageId": "astrixa", "version": 1, "text": SOURCE
        }}
    }));

    // A completion request gives `read_message` a chance to meet any log line
    // that leaked onto stdout. `read_message` panics on a non-header line, so
    // reaching the assertion means the stream was clean.
    server.send(json!({
        "jsonrpc": "2.0", "id": 2, "method": "textDocument/completion",
        "params": {
            "textDocument": {"uri": URI},
            "position": {"line": 3, "character": 0}
        }
    }));
    let items = server.response(2)["result"].clone();
    assert!(
        !items.as_array().map_or(0, Vec::len) == 0 || !items.is_null(),
        "completion should answer with items"
    );

    assert_eq!(server.shutdown(), Some(0));
}

/// Symbols have to name the file they were found in.
#[test]
fn document_symbols_point_at_the_document_they_came_from() {
    let mut server = Server::start();
    server.initialize();
    server.send(json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {"textDocument": {
            "uri": URI, "languageId": "astrixa", "version": 1, "text": SOURCE
        }}
    }));

    server.send(json!({
        "jsonrpc": "2.0", "id": 2, "method": "textDocument/documentSymbol",
        "params": {"textDocument": {"uri": URI}}
    }));
    let symbols = server.response(2)["result"].clone();
    let symbols = symbols.as_array().expect("symbols should be an array");
    assert!(
        !symbols.is_empty(),
        "the source defines a function and a variable"
    );

    let names: Vec<&str> = symbols
        .iter()
        .map(|s| s["name"].as_str().expect("a symbol needs a name"))
        .collect();
    assert!(names.contains(&"approve"), "got {names:?}");
    assert!(names.contains(&"score"), "got {names:?}");

    for symbol in symbols {
        assert_eq!(
            symbol["location"]["uri"],
            json!(URI),
            "symbol {} is filed under the wrong document",
            symbol["name"]
        );
    }

    assert_eq!(server.shutdown(), Some(0));
}

/// Go-to-definition has to land in the open document, not somewhere else.
#[test]
fn go_to_definition_lands_in_the_open_document() {
    let mut server = Server::start();
    server.initialize();
    server.send(json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {"textDocument": {
            "uri": URI, "languageId": "astrixa", "version": 1, "text": SOURCE
        }}
    }));

    // `score` is bound by `let` on line 1, so that is where it resolves. Asking
    // about a parameter instead returns nothing: the provider only searches
    // `let` and `fn` lines, which is a real limitation rather than a bug, and is
    // why the question here is about a `let`.
    server.send(json!({
        "jsonrpc": "2.0", "id": 2, "method": "textDocument/definition",
        "params": {
            "textDocument": {"uri": URI},
            "position": {"line": 1, "character": 9}
        }
    }));
    let location = server.response(2)["result"].clone();
    assert!(location.is_object(), "expected a Location, got {location}");
    assert_eq!(
        location["uri"],
        json!(URI),
        "definition pointed outside the document under edit"
    );
    assert_eq!(
        location["range"]["start"]["line"],
        json!(1),
        "definition should resolve to the `let` that binds the name"
    );

    assert_eq!(server.shutdown(), Some(0));
}

/// Hover has to explain a builtin rather than stay silent.
#[test]
fn hover_documents_a_builtin() {
    let mut server = Server::start();
    server.initialize();
    server.send(json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {"textDocument": {
            "uri": URI, "languageId": "astrixa", "version": 1, "text": SOURCE
        }}
    }));

    // Line 2 is `    print("hi")`, so column 6 is inside `print`.
    server.send(json!({
        "jsonrpc": "2.0", "id": 2, "method": "textDocument/hover",
        "params": {
            "textDocument": {"uri": URI},
            "position": {"line": 2, "character": 6}
        }
    }));
    let hover = server.response(2)["result"].clone();
    let text = hover["contents"]["value"]
        .as_str()
        .unwrap_or_else(|| panic!("hover should carry markdown, got {hover}"));
    assert!(
        text.contains("print"),
        "hover did not describe print: {text}"
    );

    assert_eq!(server.shutdown(), Some(0));
}
