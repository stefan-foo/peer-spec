//! PeerSpec's tool server over real loopback HTTP: the token, origin and method rules, the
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
        McpTransport::Stdio { .. } => panic!("PeerSpec's tools are an HTTP server"),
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

/// The tools an ordinary turn is offered, word for word.
#[test]
fn an_ordinary_turn_is_offered_exactly_these_tools() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let (url, token) = offered(&app.core, "context-a");
    let turn = LiveTurn {
        run_id: fixture.run_id.clone(),
        specification_id: Some(fixture.specification_id.clone()),
        folder: fixture.root.join("spec"),
        viewport: None,
        plugin_sessions: Vec::new(),
        purpose: crate::agent::companion::Purpose::Ordinary,
        cancellation: Cancellation::new(),
    };
    let _hold = app.core.peer_spec_tools().hold("context-a", turn);
    let (_, listed) = post(
        &url,
        &token,
        json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
    );
    assert_eq!(
        format!("{:#}\n", listed["result"]),
        include_str!("testdata/ordinary-tools.json")
    );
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
    assert_eq!(tools.len(), 5);
    assert_eq!(tools[2]["name"], "set_reply_metadata");
    assert_eq!(tools[1]["name"], VIEW_TOOL);
    assert_eq!(tools[1]["inputSchema"]["required"], json!(["snapshot_id"]));
    assert_eq!(tools[0]["name"], LOOK_TOOL);
    assert_eq!(tools[0]["annotations"]["readOnlyHint"], true);
    assert_eq!(tools[0]["inputSchema"]["required"], json!(["screen"]));
    assert_eq!(tools[3]["name"], REQUEST_PICTURE_TOOL);
    assert_eq!(tools[4]["name"], APP_VIEW_TOOL);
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
        purpose: crate::agent::companion::Purpose::Ordinary,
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

/// A running specification turn with a verified frozen admission and one saved request image.
struct VisualTurn {
    app: crate::Workbench,
    fixture: ProposalFixture,
    turn: LiveTurn,
    url: String,
    token: String,
    picture: Vec<u8>,
    picture_id: String,
}

impl VisualTurn {
    fn new(another_person: bool) -> Self {
        use crate::agent::{
            Access, AgentActionIntent, AgentConfiguration, AgentMode, AgentRunStatus, ModelRef,
            capture, persistence,
        };
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let message = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        run.status = AgentRunStatus::Running;
        let configuration = AgentConfiguration {
            executable_path: "/unused".into(),
            model: ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let picture = picture_bytes(321, 201);
        let picture_id = uuid::Uuid::new_v4().to_string();
        let candidate = crate::design::requests::inspect_picture(1, "home.html", &picture).unwrap();
        app.core
            .objects()
            .install(&candidate.digest, &picture)
            .unwrap();
        {
            let state = app.writer().unwrap();
            let input = capture::freeze(
                &state,
                &fixture.conversation_id,
                1,
                &configuration,
                None,
                (AgentActionIntent::Answer, &message.id),
            )
            .unwrap();
            let mut input = serde_json::to_value(input).unwrap();
            let manifest = &mut input["manifest"];
            manifest["another_persons_request"] = json!(another_person);
            manifest["access"] = json!(Access::new(AgentMode::FullAccess));
            manifest["design_request"] = json!({
                "action":"Describe","canvas":null,"viewport":{"width":321,"height":201,"name":null},
                "places":[],"blocked_requests":[],
                "pictures":[{"attachment_id":picture_id,"screen":"home.html","variant":null,"role":"Request"}]
            });
            let trigger = manifest["messages"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|entry| entry["id"] == message.id)
                .unwrap();
            trigger["attachments"] = json!([{
                "id":picture_id,"name":"screen-1.png","media_type":candidate.media_type,
                "width":321,"height":201,"bytes":candidate.bytes,"digest":candidate.digest
            }]);
            let input = input.to_string();
            let digest = crate::files::digest(input.as_bytes());
            state
                .store
                .connection
                .execute(
                    "INSERT INTO agent_admissions(run_id,input,digest) VALUES(?1,?2,?3)",
                    rusqlite::params![fixture.run_id, input, digest],
                )
                .unwrap();
            persistence::save(&state.store.connection, &run).unwrap();
        }
        let (url, token) = offered(&app.core, "visual-context");
        let turn = LiveTurn {
            run_id: fixture.run_id.clone(),
            specification_id: Some(fixture.specification_id.clone()),
            folder: fixture.root.join("spec"),
            viewport: None,
            plugin_sessions: Vec::new(),
            purpose: crate::agent::companion::Purpose::Ordinary,
            cancellation: Cancellation::new(),
        };
        Self {
            app,
            fixture,
            turn,
            url,
            token,
            picture,
            picture_id,
        }
    }

    fn hold(&self) -> TurnHold<'_> {
        self.app
            .core
            .peer_spec_tools()
            .hold("visual-context", self.turn.clone())
    }

    fn call(&self, tool: &str, arguments: Value) -> std::thread::JoinHandle<Value> {
        self.call_with_id(json!(1), tool, arguments)
    }

    fn call_with_id(
        &self,
        id: Value,
        tool: &str,
        arguments: Value,
    ) -> std::thread::JoinHandle<Value> {
        let (url, token) = (self.url.clone(), self.token.clone());
        let call = json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
            "params":{"name":tool,"arguments":arguments}});
        std::thread::spawn(move || post(&url, &token, call).1["result"].clone())
    }

    fn pending(&self) -> app_view::PendingAppView {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(view) = self.app.pending_app_views().into_iter().next() {
                return view;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "No app view became pending."
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn answer(&self, request_id: &str) {
        self.app.begin_app_view_capture(request_id).unwrap();
        self.app
            .answer_app_view(
                request_id,
                crate::CaptureResult::Captured(self.picture.clone()),
            )
            .unwrap();
    }
}

fn picture_bytes(width: u32, height: u32) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend(width.to_be_bytes());
    png.extend(height.to_be_bytes());
    png.extend([8, 6, 0, 0, 0, 0x12, 0x34, 0x56, 0x78]);
    png
}

#[test]
fn app_view_requires_separate_permission_in_full_access_and_allows_once() {
    use app_view::{AppViewDecision, AppViewState};
    let turn = VisualTurn::new(false);
    let _hold = turn.hold();
    let call = turn.call(
        APP_VIEW_TOOL,
        json!({"reason":"Check the current app layout"}),
    );
    let pending = turn.pending();
    let id = &pending.request_id;
    assert_eq!(pending.state, AppViewState::AwaitingApproval);
    assert_eq!(pending.conversation_title, "Review");
    assert_eq!(
        pending.reason.as_deref(),
        Some("Check the current app layout")
    );
    assert!(turn.app.begin_app_view_capture(id).is_err());
    assert!(
        turn.app
            .answer_app_view(id, crate::CaptureResult::Captured(turn.picture.clone()))
            .is_err()
    );
    turn.app
        .answer_app_view_permission(id, AppViewDecision::AllowOnce)
        .unwrap();
    turn.answer(id);
    let result = call.join().unwrap();
    assert_eq!(
        result["content"][0]["data"],
        crate::base64::encode(&turn.picture, crate::base64::STANDARD, true)
    );
    assert_eq!(result["structuredContent"]["peerspec_observation"], 1);
    assert!(turn.app.begin_app_view_capture(id).is_err());
    let next = turn.call(APP_VIEW_TOOL, json!({}));
    let pending = turn.pending();
    assert_eq!(pending.state, AppViewState::AwaitingApproval);
    turn.app
        .answer_app_view_permission(&pending.request_id, AppViewDecision::Deny)
        .unwrap();
    assert_eq!(next.join().unwrap()["isError"], true);
}

#[test]
fn app_view_provider_cancellation_ends_only_its_exact_live_call() {
    use app_view::{AppViewDecision, AppViewState};
    let turn = VisualTurn::new(false);
    let _hold = turn.hold();
    let (_, other_token) = offered(&turn.app.core, "other-visual-context");
    let cancel = |token: &str, id: Value| {
        let (status, body) = post(
            &turn.url,
            token,
            json!({"jsonrpc":"2.0",
            "method":"notifications/cancelled","params":{"requestId":id}}),
        );
        assert_eq!(status, 202);
        assert!(body.is_null());
    };

    // Keep the read pool busy so cancellation arrives after registration, but before permission
    // lookup can reveal an approval. Requesting a read increments the counter before waiting.
    let first = turn.app.core.reads().unwrap();
    let second = turn.app.core.reads().unwrap();
    let before = turn.app.core.store_accesses();
    let setup = turn.call_with_id(json!("setup"), APP_VIEW_TOOL, json!({}));
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while turn.app.core.store_accesses() == before {
        assert!(
            std::time::Instant::now() < until,
            "The permission lookup did not start."
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    cancel(&turn.token, json!("setup"));
    drop((first, second));
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while !setup.is_finished() {
        assert!(
            std::time::Instant::now() < until,
            "The cancelled call stayed pending."
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(setup.join().unwrap()["isError"], true);
    assert!(turn.app.pending_app_views().is_empty());

    let call = turn.call(APP_VIEW_TOOL, json!({}));
    let waiting = turn.pending();
    cancel(&other_token, json!(1));
    cancel(&turn.token, json!("1"));
    assert_eq!(turn.app.pending_app_views(), [waiting.clone()]);

    cancel(&turn.token, json!(1));
    assert!(turn.app.pending_app_views().is_empty());
    assert!(
        turn.app
            .answer_app_view_permission(&waiting.request_id, AppViewDecision::AllowForChat)
            .is_err()
    );
    assert_eq!(call.join().unwrap()["isError"], true);
    assert!(!turn.turn.cancellation.is_cancelled());

    // A new tool call still works in the same live turn. It also still needs approval.
    let call = turn.call_with_id(json!("second"), APP_VIEW_TOOL, json!({}));
    let waiting = turn.pending();
    assert_eq!(waiting.state, AppViewState::AwaitingApproval);
    turn.app
        .answer_app_view_permission(&waiting.request_id, AppViewDecision::AllowOnce)
        .unwrap();
    turn.app
        .begin_app_view_capture(&waiting.request_id)
        .unwrap();
    cancel(&turn.token, json!("second"));
    assert!(
        turn.app
            .answer_app_view(
                &waiting.request_id,
                crate::CaptureResult::Captured(turn.picture.clone())
            )
            .is_err()
    );
    assert_eq!(call.join().unwrap()["isError"], true);
    let retained: i64 = turn
        .fixture
        .database()
        .query_row(
            "SELECT COUNT(*) FROM agent_looks WHERE run_id=?1",
            [&turn.fixture.run_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(retained, 0);
}

#[test]
fn app_view_chat_grants_are_revocable_and_cannot_be_inherited_by_another_person() {
    use crate::conversations::preferences;
    use app_view::{AppViewDecision, AppViewState};
    let turn = VisualTurn::new(false);
    let hold = turn.hold();
    let call = turn.call(APP_VIEW_TOOL, json!({}));
    let request = turn.pending();
    turn.app
        .answer_app_view_permission(&request.request_id, AppViewDecision::AllowForChat)
        .unwrap();
    turn.answer(&request.request_id);
    assert_eq!(call.join().unwrap()["content"][0]["type"], "image");

    let next = turn.call(APP_VIEW_TOOL, json!({}));
    let request = turn.pending();
    assert_eq!(request.state, AppViewState::ReadyForCapture);
    let draft = turn
        .app
        .start_reply_draft(
            &turn.fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let mut choices = draft.composer_preferences;
    assert!(choices.app_screenshots_allowed);
    choices.app_screenshots_allowed = false;
    turn.app
        .save_composer_preferences(&draft.id, choices)
        .unwrap();
    assert!(
        turn.app
            .begin_app_view_capture(&request.request_id)
            .is_err()
    );
    assert_eq!(next.join().unwrap()["isError"], true);

    // Closing the hold ends an outstanding request even without Stop cancelling its token.
    let pending = turn.call(APP_VIEW_TOOL, json!({}));
    let request = turn.pending();
    drop(hold);
    assert_eq!(pending.join().unwrap()["isError"], true);
    assert!(
        turn.app
            .answer_app_view_permission(&request.request_id, AppViewDecision::AllowForChat)
            .is_err()
    );

    let guest = VisualTurn::new(true);
    preferences::allow_app_screenshots(
        &guest.app.writer().unwrap().store.connection,
        &guest.fixture.conversation_id,
    )
    .unwrap();
    let _guest_hold = guest.hold();
    let call = guest.call(APP_VIEW_TOOL, json!({}));
    let request = guest.pending();
    assert_eq!(request.state, AppViewState::AwaitingApproval);
    assert!(!request.can_allow_for_chat);
    assert!(
        guest
            .app
            .answer_app_view_permission(&request.request_id, AppViewDecision::AllowForChat)
            .is_err()
    );
    guest.turn.cancellation.cancel();
    assert_eq!(call.join().unwrap()["isError"], true);
    assert!(
        guest
            .app
            .begin_app_view_capture(&request.request_id)
            .is_err()
    );
}

#[test]
fn saved_request_picture_returns_exact_admitted_bytes_and_refuses_wrong_or_changed_images() {
    let turn = VisualTurn::new(false);
    let _hold = turn.hold();
    let look = |id: &str| {
        turn.call(REQUEST_PICTURE_TOOL, json!({"attachment_id":id}))
            .join()
            .unwrap()
    };
    assert_eq!(look("wrong-picture")["isError"], true);
    let result = look(&turn.picture_id);
    assert_eq!(
        result["content"][0]["data"],
        crate::base64::encode(&turn.picture, crate::base64::STANDARD, true)
    );
    assert!(
        result["content"][1]["text"]
            .as_str()
            .unwrap()
            .starts_with("Saved request picture of home.html")
    );
    let digest = crate::files::digest(&turn.picture);
    let path = crate::storage::object_path(turn.app.core.directory(), &digest).unwrap();
    std::fs::write(path, picture_bytes(322, 201)).unwrap();
    assert_eq!(look(&turn.picture_id)["isError"], true);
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

/// A tool call can carry the longest message of an agent, and not much more.
#[test]
fn a_tool_call_can_carry_a_whole_message() {
    let longest = crate::conversations::MAXIMUM_AGENT_BODY_BYTES;
    let send = |text: &str, sent_as: &str| {
        let body = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":"contribute","arguments":{"text":text}}})
        .to_string()
        .replace("aaaa", sent_as);
        let request = format!(
            "POST /mcp HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        http::read_from(&mut std::io::BufReader::new(request.as_bytes())).is_ok()
    };
    let read = |text: &str| send(text, "aaaa");
    assert!(send(&"a".repeat(longest), &"\\u0061".repeat(4)));
    assert!(read(&"a".repeat(longest)));
    assert!(read(&"\"".repeat(longest)));
    assert!(!read(&"a".repeat(7 * longest)));
}

/// The main agent's automatic turn is offered the ordinary turn's tools, but only those that read
/// work in it: it leaves no hints and asks nothing of the person's window.
#[test]
fn an_automatic_turn_calls_only_the_tools_that_read() {
    use crate::agent::companion::Purpose;
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let (url, token) = offered(&app.core, "context-a");
    let refused = |purpose, tool: &str| {
        let _hold = app.core.peer_spec_tools().hold(
            "context-a",
            LiveTurn {
                run_id: fixture.run_id.clone(),
                specification_id: Some(fixture.specification_id.clone()),
                folder: fixture.root.join("spec"),
                viewport: None,
                plugin_sessions: Vec::new(),
                purpose,
                cancellation: Cancellation::new(),
            },
        );
        let (_, reply) = post(
            &url,
            &token,
            json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":tool,"arguments":{}}}),
        );
        reply["result"]["content"][0]["text"]
            .as_str()
            .is_some_and(|text| text.starts_with("Nobody asked for this turn"))
    };
    for tool in ["set_reply_metadata", APP_VIEW_TOOL] {
        assert!(refused(Purpose::Exchange, tool), "{tool}");
    }
    for tool in [LOOK_TOOL, VIEW_TOOL, REQUEST_PICTURE_TOOL] {
        assert!(!refused(Purpose::Exchange, tool), "{tool}");
    }
    assert!(!refused(Purpose::Ordinary, "set_reply_metadata"));
}
