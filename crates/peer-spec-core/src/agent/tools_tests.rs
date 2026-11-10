//! Peer Spec's tool server over real loopback HTTP: the token, origin and method rules, the
//! JSON-RPC methods every probed provider uses, and attribution to the context's single live turn.
//! The look itself is covered in `design::look`'s tests.
use super::*;
use crate::review::test_support::ProposalFixture;
use std::io::Read;

/// The url and token of the server `offer` gives `context_id` of `core`.
pub(crate) fn offered(core: &Arc<CoreState>, context_id: &str) -> (String, String) {
    endpoint(&core.peer_spec_tools().offer(core, context_id).unwrap())
}

/// The url and token of the server entry `offer` gave.
fn endpoint(server: &McpServer) -> (String, String) {
    match &server.transport {
        McpTransport::Http { url, token } => (url.clone(), token.clone()),
        McpTransport::Stdio { .. } => panic!("Peer Spec's tools are an HTTP server"),
    }
}

/// Sends one raw HTTP request to the server at `url` and returns the status and body.
pub(crate) fn send(url: &str, method: &str, headers: &[(&str, &str)], body: &str) -> (u16, String) {
    let address = url
        .strip_prefix("http://")
        .and_then(|rest| rest.strip_suffix("/mcp"))
        .unwrap();
    let mut stream = TcpStream::connect(address).unwrap();
    let mut request = format!(
        "{method} /mcp HTTP/1.1\r\nHost: {address}\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    request.push_str(body);
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, body.to_owned())
}

/// Posts the JSON-RPC `message` with `token` and returns the status and parsed body (`Null` for
/// an empty one).
pub(crate) fn post(url: &str, token: &str, message: Value) -> (u16, Value) {
    let authorization = format!("Bearer {token}");
    let (status, body) = send(
        url,
        "POST",
        &[
            ("Authorization", &authorization),
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
        ],
        &message.to_string(),
    );
    let body = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&body).unwrap()
    };
    (status, body)
}

#[test]
fn the_server_speaks_json_rpc_over_post_only_with_the_contexts_token_from_loopback() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let server = app
        .core
        .peer_spec_tools()
        .offer(&app.core, "context-a")
        .unwrap();
    assert_eq!(server.name, SERVER_NAME);
    let (url, token) = endpoint(&server);
    assert!(
        url.starts_with("http://127.0.0.1:") && url.ends_with("/mcp"),
        "{url}"
    );
    // One token per context, kept for the workbench's life; another context gets its own.
    assert_eq!(
        app.core
            .peer_spec_tools()
            .offer(&app.core, "context-a")
            .unwrap(),
        server
    );
    let (other_url, other_token) = endpoint(
        &app.core
            .peer_spec_tools()
            .offer(&app.core, "context-b")
            .unwrap(),
    );
    assert_eq!(other_url, url);
    assert_ne!(other_token, token);

    let (status, initialized) = post(
        &url,
        &token,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
    );
    assert_eq!(status, 200);
    assert_eq!(initialized["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(initialized["result"]["serverInfo"]["name"], SERVER_NAME);
    assert!(initialized["result"]["capabilities"]["tools"].is_object());
    // A version the server does not speak is answered with one it does.
    let (_, newer) = post(
        &url,
        &token,
        json!({"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2099-01-01"}}),
    );
    assert_eq!(newer["result"]["protocolVersion"], "2025-06-18");
    // Notifications and responses are accepted without a body.
    let (status, body) = post(
        &url,
        &token,
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    );
    assert_eq!((status, body), (202, Value::Null));
    let (status, _) = post(
        &url,
        &token,
        json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":3}}),
    );
    assert_eq!(status, 202);
    let (_, pong) = post(
        &url,
        &token,
        json!({"jsonrpc":"2.0","id":"p","method":"ping"}),
    );
    assert_eq!(pong["result"], json!({}));
    let (_, listed) = post(
        &url,
        &token,
        json!({"jsonrpc":"2.0","id":4,"method":"tools/list"}),
    );
    let tools = listed["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 3);
    assert_eq!(tools[2]["name"], "set_reply_metadata");
    assert_eq!(tools[1]["name"], VIEW_TOOL);
    assert_eq!(tools[1]["inputSchema"]["required"], json!(["snapshot_id"]));
    assert_eq!(tools[0]["name"], LOOK_TOOL);
    assert_eq!(tools[0]["annotations"]["readOnlyHint"], true);
    assert_eq!(tools[0]["inputSchema"]["required"], json!(["screen"]));
    // Claude Code asks `server/discover` first and goes on after "method not found".
    let (status, unknown) = post(
        &url,
        &token,
        json!({"jsonrpc":"2.0","id":5,"method":"server/discover"}),
    );
    assert_eq!(status, 200);
    assert_eq!(unknown["error"]["code"], -32601);
    let (_, unknown_tool) = post(
        &url,
        &token,
        json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"other","arguments":{}}}),
    );
    assert_eq!(unknown_tool["error"]["code"], -32602);

    // Refusals: another method, a foreign origin, a missing or unknown token, another path.
    assert_eq!(send(&url, "GET", &[], "").0, 405);
    assert_eq!(send(&url, "DELETE", &[], "").0, 405);
    let authorization = format!("Bearer {token}");
    let initialize = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}).to_string();
    assert_eq!(
        send(
            &url,
            "POST",
            &[
                ("Authorization", &authorization),
                ("Origin", "https://example.com")
            ],
            &initialize
        )
        .0,
        403
    );
    assert_eq!(
        send(
            &url,
            "POST",
            &[
                ("Authorization", &authorization),
                ("Origin", "http://localhost:5173")
            ],
            &initialize
        )
        .0,
        200
    );
    assert_eq!(send(&url, "POST", &[], &initialize).0, 401);
    assert_eq!(
        send(
            &url,
            "POST",
            &[("Authorization", "Bearer guessed")],
            &initialize
        )
        .0,
        401
    );
    let (status, parse_error) = send(&url, "POST", &[("Authorization", &authorization)], "{");
    assert_eq!(status, 200);
    assert!(parse_error.contains("-32700"), "{parse_error}");
}

#[test]
fn a_tool_call_acts_for_the_contexts_single_live_turn_only() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let tools = app.core.peer_spec_tools();
    let (url, token) = endpoint(&tools.offer(&app.core, "context").unwrap());
    let call = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":LOOK_TOOL,"arguments":{"screen":"designs/home.html"}}});
    let tool_error = |message: &Value| {
        assert_eq!(message["result"]["isError"], true, "{message}");
        message["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    // No turn holds the context.
    assert!(
        tool_error(&post(&url, &token, call.clone()).1).contains("only while one of your turns")
    );
    let turn = |run_id: &str| LiveTurn {
        run_id: run_id.into(),
        specification_id: Some(fixture.specification_id.clone()),
        folder: fixture.root.join("spec"),
        viewport: None,
        plugin_sessions: Vec::new(),
        cancellation: Cancellation::new(),
    };
    {
        let _first = tools.hold("context", turn("first"));
        // The turn holds it: the call reaches the look, which refuses the missing design.
        assert!(tool_error(&post(&url, &token, call.clone()).1).contains("no design"));
        let _second = tools.hold("context", turn("second"));
        assert!(tool_error(&post(&url, &token, call.clone()).1).contains("More than one turn"));
    }
    // Both holds ended with their turns.
    assert!(tool_error(&post(&url, &token, call).1).contains("only while one of your turns"));
}

#[test]
fn closing_stops_the_listener_and_refuses_new_offers() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let tools = app.core.peer_spec_tools();
    let (url, _) = endpoint(&tools.offer(&app.core, "context").unwrap());
    tools.close();
    let address = url
        .strip_prefix("http://")
        .and_then(|rest| rest.strip_suffix("/mcp"))
        .unwrap();
    assert!(TcpStream::connect(address).is_err());
    assert!(matches!(
        tools.offer(&app.core, "context"),
        Err(WorkbenchError::Unavailable(_))
    ));
}

#[test]
fn origins_are_loopback_only() {
    for origin in [
        "http://127.0.0.1",
        "http://127.0.0.1:3845",
        "http://localhost:5173",
        "https://LOCALHOST",
        "http://[::1]:8080",
    ] {
        assert!(http::is_loopback_origin(origin), "{origin}");
    }
    for origin in [
        "null",
        "http://127.0.0.1.example.com",
        "http://localhost.example.com:80",
        "http://example.com",
        "file://localhost",
        "http://[::2]",
        "http://127.0.0.1:x",
    ] {
        assert!(!http::is_loopback_origin(origin), "{origin}");
    }
}

#[test]
fn requests_are_read_with_their_length_or_chunked_within_bounds() {
    let read = |text: &str| http::read_from(&mut std::io::BufReader::new(text.as_bytes()));
    let request = read("POST /mcp?x=1 HTTP/1.1\r\nContent-Length: 2\r\nX-Name: A\r\n\r\n{}")
        .ok()
        .unwrap();
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("POST", "/mcp")
    );
    assert_eq!(request.header("x-name"), Some("A"));
    assert_eq!(request.body, b"{}");
    let chunked =
        read("POST /mcp HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n")
            .ok()
            .unwrap();
    assert_eq!(chunked.body, b"{}");
    assert!(read("POST /mcp HTTP/1.1\r\n\r\n").is_err());
    assert!(read("POST /mcp HTTP/1.1\r\nContent-Length: 99999999\r\n\r\n").is_err());
    assert!(
        read(&format!(
            "GET /mcp HTTP/1.1\r\nX: {}\r\n\r\n",
            "a".repeat(20_000)
        ))
        .is_err()
    );
    assert!(read("BROKEN\r\n\r\n").is_err());
}

#[test]
fn a_chunk_size_too_large_to_add_is_refused_without_panicking() {
    for size in ["fffffffffffffff0", "ffffffffffffffff", "7fffffffffffffff"] {
        for earlier in ["", "2\r\n{}\r\n"] {
            let text = format!(
                "POST /mcp HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n{earlier}{size}\r\nx"
            );
            let Err(response) = http::read_from(&mut std::io::BufReader::new(text.as_bytes()))
            else {
                panic!("a chunk of {size} bytes was accepted");
            };
            let mut answer = Vec::new();
            http::respond(&mut answer, &response).unwrap();
            assert!(
                answer.starts_with(b"HTTP/1.1 413 "),
                "{size}: {}",
                String::from_utf8_lossy(&answer)
            );
        }
    }
}
