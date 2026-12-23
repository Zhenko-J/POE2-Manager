//! Minimal MCP server (Model Context Protocol, revision 2025-06-18) over stdio.
//!
//! Handles only what is needed to expose **tools**: `initialize`,
//! `notifications/initialized`, `ping`, `tools/list`, `tools/call`. The domain
//! logic is provided by a [`ToolHandler`]; this crate knows neither PoB2 nor the
//! network. Protocol: one JSON message per line, never an embedded newline;
//! **stdout carries only MCP messages** (logs go to stderr).
//!
//! Rejected: a third-party MCP SDK (recent dependency to audit for 5 methods);
//! the protocol is short and stable, see `ARCHITECTURE.md`.

use std::io::{self, BufRead, Read, Write};

use serde_json::{Value, json};

/// Protocol version this server implements.
pub const PROTOCOL_VERSION: &str = "2025-06-18";
/// Versions accepted in negotiation (the client chooses, the server replies).
const SUPPORTED_VERSIONS: [&str; 2] = ["2025-06-18", "2025-03-26"];

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
/// Maximum size of a received line (an MCP tool message fits in a few KB).
const MAX_LINE_BYTES: usize = 1024 * 1024;

/// Description of a tool exposed to the client.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    /// Unique identifier of the tool.
    pub name: &'static str,
    /// What the tool does, for the model's use.
    pub description: &'static str,
    /// JSON schema of the arguments (`type: object`).
    pub input_schema: Value,
}

/// Domain logic behind the protocol.
pub trait ToolHandler {
    /// Available tools.
    fn tools(&self) -> Vec<ToolSpec>;

    /// Runs `name` with `arguments` (untrusted: to be validated).
    ///
    /// # Errors
    ///
    /// Readable error message, returned to the client with `isError: true`
    /// (tool error, not protocol error).
    fn call(&mut self, name: &str, arguments: &Value) -> Result<String, String>;
}

/// MCP server: decodes one line, replies with one line.
#[derive(Debug)]
pub struct McpServer<H: ToolHandler> {
    handler: H,
    name: String,
    version: String,
}

impl<H: ToolHandler> McpServer<H> {
    /// Creates a server that announces itself as `name` / `version`.
    #[must_use]
    pub fn new(handler: H, name: &str, version: &str) -> Self {
        Self {
            handler,
            name: name.to_owned(),
            version: version.to_owned(),
        }
    }

    /// Handles a message. `None` for a notification (no reply due).
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let message: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(error) => {
                return Some(error_response(
                    &Value::Null,
                    PARSE_ERROR,
                    &error.to_string(),
                ));
            }
        };
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            return Some(error_response(
                message.get("id").unwrap_or(&Value::Null),
                INVALID_REQUEST,
                "message without a \"method\" field",
            ));
        };
        // Without an `id`, it is a notification: never a reply.
        let id = message.get("id")?;
        // The spec only allows a string or an integer (never null nor an object).
        if !(id.is_string() || id.is_i64() || id.is_u64()) {
            return Some(error_response(
                &Value::Null,
                INVALID_REQUEST,
                "\"id\" must be a string or an integer",
            ));
        }
        let params = message.get("params").unwrap_or(&Value::Null);
        let response = match method {
            "initialize" => self.initialize(params),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(self.list_tools()),
            "tools/call" => self.call_tool(params),
            other => Err((METHOD_NOT_FOUND, format!("unknown method: {other}"))),
        };
        Some(match response {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string(),
            Err((code, message)) => error_response(id, code, &message),
        })
    }

    fn initialize(&self, params: &Value) -> Result<Value, (i64, String)> {
        let requested = params.get("protocolVersion").and_then(Value::as_str);
        // Requested version if we know it, otherwise ours: the client then
        // decides to continue or to disconnect (spec, "Version Negotiation").
        let version = requested
            .filter(|v| SUPPORTED_VERSIONS.contains(v))
            .unwrap_or(PROTOCOL_VERSION);
        Ok(json!({
            "protocolVersion": version,
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": self.name, "version": self.version},
        }))
    }

    fn list_tools(&self) -> Value {
        let tools: Vec<Value> = self
            .handler
            .tools()
            .into_iter()
            .map(|t| {
                json!({"name": t.name, "description": t.description, "inputSchema": t.input_schema})
            })
            .collect();
        json!({"tools": tools})
    }

    fn call_tool(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or((INVALID_PARAMS, "\"name\" missing in tools/call".to_owned()))?;
        if !self.handler.tools().iter().any(|t| t.name == name) {
            return Err((INVALID_PARAMS, format!("unknown tool: {name}")));
        }
        let empty = json!({});
        let arguments = params.get("arguments").unwrap_or(&empty);
        let (text, is_error) = match self.handler.call(name, arguments) {
            Ok(text) => (text, false),
            Err(message) => (message, true),
        };
        Ok(json!({"content": [{"type": "text", "text": text}], "isError": is_error}))
    }
}

fn error_response(id: &Value, code: i64, message: &str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string()
}

/// Line read from the input.
enum Input {
    Line(String),
    /// Line beyond [`MAX_LINE_BYTES`]: the rest was discarded up to the `\n`.
    TooLong,
    End,
}

/// Reads a line without ever keeping more than [`MAX_LINE_BYTES`] in memory.
/// An invalid UTF-8 byte is replaced: the line will fail JSON decoding
/// (reply -32700) instead of stopping the server.
fn read_line(input: &mut impl BufRead) -> io::Result<Input> {
    let mut buffer = Vec::new();
    let limit = u64::try_from(MAX_LINE_BYTES + 1).unwrap_or(u64::MAX);
    let read = (&mut *input).take(limit).read_until(b'\n', &mut buffer)?;
    if read == 0 {
        return Ok(Input::End);
    }
    if buffer.last() != Some(&b'\n') && buffer.len() > MAX_LINE_BYTES {
        // Discard the rest of the line in bounded chunks.
        loop {
            let mut rest = Vec::new();
            let n = (&mut *input).take(limit).read_until(b'\n', &mut rest)?;
            if n == 0 || rest.last() == Some(&b'\n') {
                break;
            }
        }
        return Ok(Input::TooLong);
    }
    Ok(Input::Line(String::from_utf8_lossy(&buffer).into_owned()))
}

/// Stdio loop: reads lines until the end of the stream, writes the replies.
///
/// An empty line is ignored; a line that is too long or unreadable gets a
/// JSON-RPC error and the loop continues.
///
/// # Errors
///
/// I/O error on `input` or `output`.
pub fn serve<H: ToolHandler>(
    server: &mut McpServer<H>,
    mut input: impl BufRead,
    mut output: impl Write,
) -> io::Result<()> {
    loop {
        let response = match read_line(&mut input)? {
            Input::End => return Ok(()),
            Input::TooLong => Some(error_response(
                &Value::Null,
                INVALID_REQUEST,
                "line too long: message ignored",
            )),
            Input::Line(line) if line.trim().is_empty() => None,
            Input::Line(line) => server.handle_line(&line),
        };
        if let Some(response) = response {
            writeln!(output, "{response}")?;
            output.flush()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Echo;

    impl ToolHandler for Echo {
        fn tools(&self) -> Vec<ToolSpec> {
            vec![ToolSpec {
                name: "echo",
                description: "gives its argument back",
                input_schema: json!({"type": "object", "properties": {"text": {"type": "string"}}}),
            }]
        }

        fn call(&mut self, _name: &str, arguments: &Value) -> Result<String, String> {
            arguments
                .get("text")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| "'text' expected".to_owned())
        }
    }

    fn server() -> McpServer<Echo> {
        McpServer::new(Echo, "poe2-test", "0.0.1")
    }

    fn reply(server: &mut McpServer<Echo>, request: &Value) -> Value {
        let line = server
            .handle_line(&request.to_string())
            .expect("a response was due");
        serde_json::from_str(&line).expect("valid JSON")
    }

    #[test]
    fn initialize_negotiates_the_version_and_announces_the_tools() {
        let mut s = server();
        let r = reply(
            &mut s,
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}),
        );
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(r["result"]["serverInfo"]["name"], "poe2-test");
        assert!(r["result"]["capabilities"]["tools"].is_object());

        let unknown = reply(
            &mut s,
            &json!({"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}),
        );
        assert_eq!(unknown["result"]["protocolVersion"], PROTOCOL_VERSION);
    }

    #[test]
    fn a_notification_gets_no_response() {
        let mut s = server();

        assert_eq!(
            s.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#),
            None
        );
    }

    #[test]
    fn lists_the_tools_with_their_schema() {
        let mut s = server();
        let r = reply(
            &mut s,
            &json!({"jsonrpc":"2.0","id":3,"method":"tools/list"}),
        );

        assert_eq!(r["id"], 3);
        assert_eq!(r["result"]["tools"][0]["name"], "echo");
        assert_eq!(r["result"]["tools"][0]["inputSchema"]["type"], "object");
    }

    #[test]
    fn calls_a_tool_and_tells_success_from_tool_error() {
        let mut s = server();
        let ok = reply(
            &mut s,
            &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"echo","arguments":{"text":"salut"}}}),
        );
        assert_eq!(ok["result"]["content"][0]["text"], "salut");
        assert_eq!(ok["result"]["isError"], false);

        let ko = reply(
            &mut s,
            &json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"echo","arguments":{}}}),
        );
        assert_eq!(ko["result"]["isError"], true);
        assert!(
            ko["result"]["content"][0]["text"]
                .as_str()
                .is_some_and(|t| t.contains("text"))
        );
    }

    #[test]
    fn reports_protocol_errors_with_json_rpc_codes() {
        let mut s = server();
        let unknown = reply(&mut s, &json!({"jsonrpc":"2.0","id":6,"method":"nope"}));
        assert_eq!(unknown["error"]["code"], METHOD_NOT_FOUND);

        let tool = reply(
            &mut s,
            &json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"absent"}}),
        );
        assert_eq!(tool["error"]["code"], INVALID_PARAMS);

        let unnamed = reply(
            &mut s,
            &json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{}}),
        );
        assert_eq!(unnamed["error"]["code"], INVALID_PARAMS);

        let invalid: Value =
            serde_json::from_str(&s.handle_line("{not json").expect("response")).expect("json");
        assert_eq!(invalid["error"]["code"], PARSE_ERROR);
        assert_eq!(invalid["id"], Value::Null);

        let no_method: Value =
            serde_json::from_str(&s.handle_line(r#"{"id":9}"#).expect("response")).expect("json");
        assert_eq!(no_method["error"]["code"], INVALID_REQUEST);
    }

    #[test]
    fn the_stdio_loop_writes_one_line_per_response_and_ignores_blank_ones() {
        let mut s = server();
        let input = "\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n";
        let mut output = Vec::new();

        serve(&mut s, input.as_bytes(), &mut output).expect("loop");

        let text = String::from_utf8(output).expect("utf-8");
        assert_eq!(text.lines().count(), 1, "{text}");
        assert!(text.contains(r#""id":1"#));
    }

    #[test]
    fn refuses_a_null_or_object_id_as_the_spec_requires() {
        let mut s = server();
        for request in [
            r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":{"a":1},"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":1.5,"method":"ping"}"#,
        ] {
            let r: Value =
                serde_json::from_str(&s.handle_line(request).expect("response")).expect("json");
            assert_eq!(r["error"]["code"], INVALID_REQUEST, "{request}");
        }
        let text = reply(&mut s, &json!({"jsonrpc":"2.0","id":"abc","method":"ping"}));
        assert_eq!(text["id"], "abc");
    }

    #[test]
    fn a_non_utf8_line_does_not_kill_the_loop() {
        let mut s = server();
        let mut input = vec![0xff, 0xfe, b'\n'];
        input.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"ping\"}\n");
        let mut output = Vec::new();

        serve(&mut s, input.as_slice(), &mut output).expect("loop");

        let text = String::from_utf8(output).expect("utf-8");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "{text}");
        assert!(lines[0].contains("-32700"), "{text}");
        assert!(lines[1].contains(r#""id":9"#), "{text}");
    }

    #[test]
    fn a_giant_line_is_dropped_unkept_and_what_follows_is_handled() {
        let mut s = server();
        let mut input = vec![b'x'; MAX_LINE_BYTES * 2 + 17];
        input.push(b'\n');
        input.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ping\"}\n");
        let mut output = Vec::new();

        serve(&mut s, input.as_slice(), &mut output).expect("loop");

        let text = String::from_utf8(output).expect("utf-8");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "{text}");
        assert!(lines[0].contains("line too long"), "{text}");
        assert!(lines[1].contains(r#""id":3"#), "{text}");
    }
}
