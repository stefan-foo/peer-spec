//! PeerSpec's own tools for agents (SPEC-035 D7): one MCP server over streamable HTTP on the
//! loopback interface, which every provider gets through its standard MCP configuration under the
//! name [`SERVER_NAME`] (`extensions::McpServer` with `McpTransport::Http`). Extension servers stay
//! stdio servers of their own.
//!
//! - **The listener** is bound once per opened workbench, on `127.0.0.1` at a port the system
//!   picks, when the first turn that offers the tools is prepared ([`PeerSpecTools::offer`]);
//!   never by a view. It is a minimal HTTP/1.1 server ([`http`]): `POST /mcp` with one JSON-RPC
//!   message answers `application/json`, or 202 for a notification or response; `GET` and
//!   `DELETE` answer 405. A request with an `Origin` that is not a loopback address is refused.
//!   One thread accepts; each connection is served by a thread of its own, at most
//!   [`MAXIMUM_CONNECTIONS`] at once, and closed after its answer.
//! - **Tokens.** Each agent context gets one bearer token for the workbench's life, the lifetime
//!   of its providers' MCP configuration: Claude Code keeps its process across turns, because its
//!   launch arguments do not change. A request without a known token is refused (401).
//! - **Attribution.** A token leads to its context, and the context to its single live turn
//!   ([`PeerSpecTools::hold`], held by the run's worker while its provider runs): the turn's run,
//!   specification and working folder. A tool call while no turn or more than one turn of the
//!   context runs is a tool error.
//! - **Methods:** `initialize`, `ping`, `tools/list` and `tools/call`; any other request is a
//!   JSON-RPC "method not found" error. Each provider allows the server (SPEC-035 D1); capturing
//!   the app window requires a separate PeerSpec approval, independent of provider Full access.
//!
//! Ownership: [`PeerSpecTools`] is part of [`CoreState`]; the threads hold it weakly and
//! [`PeerSpecTools::close`] (the workbench's drop) stops and joins them, after the pending looks
//! were ended (`design::look::Looks::close`).
//!
//! Dependency direction: `agent` turns and compaction call [`PeerSpecTools::offer`] and
//! [`PeerSpecTools::hold`]; the tools call into `design::look`.

pub(crate) mod app_view;
mod http;
mod request_picture;
pub(crate) mod view;

use super::companion;
use super::extensions::{McpServer, McpTransport};
use crate::execution::recover_lock;
use crate::{Cancellation, CoreState, WorkbenchError};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

/// The MCP server name of PeerSpec's own tools in every provider's configuration.
pub(crate) const SERVER_NAME: &str = "peerspec";
/// The tool that renders a design screen for the agent (`design::look`).
pub(crate) const LOOK_TOOL: &str = "look_at_design";
pub(crate) const REQUEST_PICTURE_TOOL: &str = "look_at_request_picture";
pub(crate) const APP_VIEW_TOOL: &str = "look_at_peer_spec";
pub(crate) const VIEW_TOOL: &str = "look_at_view";

/// PeerSpec's visual operations. Adapters recognize only names from the built-in server.
#[derive(Clone, Copy)]
pub(crate) enum VisualTool {
    Design,
    RequestPicture,
    AppView,
    ViewerSnapshot,
}

impl VisualTool {
    pub(crate) fn named(name: &str) -> Option<Self> {
        match name {
            LOOK_TOOL => Some(Self::Design),
            REQUEST_PICTURE_TOOL => Some(Self::RequestPicture),
            APP_VIEW_TOOL => Some(Self::AppView),
            VIEW_TOOL => Some(Self::ViewerSnapshot),
            _ => None,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Design => LOOK_TOOL,
            Self::RequestPicture => REQUEST_PICTURE_TOOL,
            Self::AppView => APP_VIEW_TOOL,
            Self::ViewerSnapshot => VIEW_TOOL,
        }
    }

    pub(crate) fn label(self, arguments: &Value) -> &str {
        match self {
            Self::Design => arguments["screen"].as_str().unwrap_or("Design"),
            Self::RequestPicture => "Saved design request picture",
            Self::AppView => "PeerSpec window",
            Self::ViewerSnapshot => "Requested view",
        }
    }
}
/// Most connections served at once; a further one is answered 503 at once.
const MAXIMUM_CONNECTIONS: usize = 16;
/// The protocol versions the server speaks, newest first; an `initialize` that asks for another
/// gets the second (the version every installed provider was probed with).
const PROTOCOL_VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
/// How long a close waits to wake the accepting thread.
const WAKE_TIMEOUT: Duration = Duration::from_secs(1);

/// The turn that holds an agent context now: what a tool call of its provider acts for.
#[derive(Clone, Debug)]
pub(crate) struct LiveTurn {
    pub run_id: String,
    pub specification_id: Option<String>,
    /// The folder the turn's agent works in: its private copy of the specification folder, or the
    /// specification folder itself for an in-place turn.
    pub folder: PathBuf,
    /// The design request's viewport the turn acts on, if any: the default size of a look.
    pub viewport: Option<(u32, u32)>,
    pub plugin_sessions: Vec<String>,
    /// What the turn is for, which decides the tools it has.
    pub purpose: companion::Purpose,
    pub cancellation: Cancellation,
}

/// Checks current run authority before a tool starts or commits visual evidence. Callers that
/// commit use their writer transaction, so a durable Stop or deletion cannot race the check.
pub(super) fn require_live_turn(
    connection: &rusqlite::Connection,
    turn: &LiveTurn,
) -> Result<(), WorkbenchError> {
    turn.cancellation.check()?;
    let ended = || WorkbenchError::NotFound("This tool's turn is no longer running.".into());
    let run = super::persistence::load(connection, &turn.run_id)?.ok_or_else(ended)?;
    if !run.status.is_active()
        || super::persistence::cancellation_requested(connection, &turn.run_id)?
    {
        return Err(ended());
    }
    crate::conversations::deletion::require_live(connection, &run.conversation_id)?;
    Ok(())
}

/// PeerSpec's tool server of one workbench: see the module documentation.
#[derive(Default)]
pub(crate) struct PeerSpecTools {
    state: Mutex<ToolsState>,
    app_views: app_view::AppViews,
}

#[derive(Default)]
struct ToolsState {
    listener: Option<Listening>,
    closed: bool,
    /// Bearer token → agent context.
    tokens: HashMap<String, String>,
    /// Agent context → its bearer token.
    contexts: HashMap<String, String>,
    /// Agent context → the turns that hold it now (normally one).
    live: HashMap<String, Vec<LiveTurn>>,
}

/// The bound listener and its threads.
struct Listening {
    url: String,
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    accepting: Option<JoinHandle<()>>,
    connections: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

/// A turn's hold on its context's tool calls; dropping it ends them for the turn.
pub(crate) struct TurnHold<'a> {
    tools: &'a PeerSpecTools,
    context_id: String,
    run_id: String,
}

impl Drop for TurnHold<'_> {
    fn drop(&mut self) {
        let mut state = recover_lock(&self.tools.state);
        if let Some(turns) = state.live.get_mut(&self.context_id) {
            turns.retain(|turn| turn.run_id != self.run_id);
            if turns.is_empty() {
                state.live.remove(&self.context_id);
            }
        }
        self.tools.app_views.end_run(&self.run_id);
    }
}

impl PeerSpecTools {
    /// The tool server entry of a session of `context_id`, with the context's token (minted at
    /// its first offer). Binds the listener at the first offer of the workbench.
    ///
    /// Errors: `Unavailable` when the workbench is closing or no loopback port can be bound.
    pub(in crate::agent) fn offer(
        &self,
        core: &Arc<CoreState>,
        context_id: &str,
    ) -> Result<McpServer, WorkbenchError> {
        let mut state = recover_lock(&self.state);
        if state.closed {
            return Err(WorkbenchError::Unavailable(
                "PeerSpec is closing, so no agent turn can start.".into(),
            ));
        }
        if state.listener.is_none() {
            state.listener = Some(listen(Arc::downgrade(core))?);
        }
        let token = match state.contexts.get(context_id) {
            Some(token) => token.clone(),
            None => {
                let token = format!(
                    "{}{}",
                    uuid::Uuid::new_v4().simple(),
                    uuid::Uuid::new_v4().simple()
                );
                state.contexts.insert(context_id.to_owned(), token.clone());
                state.tokens.insert(token.clone(), context_id.to_owned());
                token
            }
        };
        let url = state
            .listener
            .as_ref()
            .expect("the listener was bound above")
            .url
            .clone();
        Ok(McpServer {
            name: SERVER_NAME.into(),
            transport: McpTransport::Http { url, token },
        })
    }

    /// Makes `turn` the live turn of `context_id` until the returned hold drops.
    pub(crate) fn hold(&self, context_id: &str, turn: LiveTurn) -> TurnHold<'_> {
        let run_id = turn.run_id.clone();
        recover_lock(&self.state)
            .live
            .entry(context_id.to_owned())
            .or_default()
            .push(turn);
        TurnHold {
            tools: self,
            context_id: context_id.to_owned(),
            run_id,
        }
    }

    /// Stops the listener and joins its threads; no tool is offered afterwards. A connection
    /// waiting for a look ends once the looks were closed (`Looks::close`), which the caller does
    /// first. Idempotent.
    pub(crate) fn close(&self) {
        let listening = {
            let mut state = recover_lock(&self.state);
            state.closed = true;
            self.app_views.close();
            state.listener.take()
        };
        let Some(mut listening) = listening else {
            return;
        };
        listening.stop.store(true, Ordering::Release);
        // Wakes the accepting thread, which sees the stop before it serves anything.
        let _ = TcpStream::connect_timeout(&listening.address, WAKE_TIMEOUT);
        let current = std::thread::current().id();
        let mut threads: Vec<JoinHandle<()>> =
            recover_lock(&listening.connections).drain(..).collect();
        threads.extend(listening.accepting.take());
        for thread in threads {
            // The last holder of the core may drop it on a connection's own thread.
            if thread.thread().id() != current {
                let _ = thread.join();
            }
        }
    }

    /// Whether `token` belongs to an agent context.
    fn knows(&self, token: &str) -> bool {
        recover_lock(&self.state).tokens.contains_key(token)
    }

    /// The single live turn of the context of `token`. Errors: the tool error for the agent.
    fn live_turn(&self, token: &str) -> Result<LiveTurn, &'static str> {
        let state = recover_lock(&self.state);
        let turns = state
            .tokens
            .get(token)
            .and_then(|context| state.live.get(context))
            .map(Vec::as_slice)
            .unwrap_or_default();
        match turns {
            [turn] => Ok(turn.clone()),
            [] => Err("PeerSpec's tools answer only while one of your turns is running."),
            _ => Err(
                "More than one turn of this agent is running, so PeerSpec cannot tell which one asks.",
            ),
        }
    }
}

impl Drop for PeerSpecTools {
    fn drop(&mut self) {
        self.close();
    }
}

/// Binds the loopback listener and starts its accepting thread.
fn listen(core: Weak<CoreState>) -> Result<Listening, WorkbenchError> {
    let unavailable = |error: std::io::Error| {
        WorkbenchError::Unavailable(format!(
            "PeerSpec could not offer its tools to the agent ({error}). No agent turn was started."
        ))
    };
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(unavailable)?;
    let address = listener.local_addr().map_err(unavailable)?;
    let stop = Arc::new(AtomicBool::new(false));
    let connections = Arc::new(Mutex::new(Vec::new()));
    let accepting = std::thread::Builder::new()
        .name("peer-tools-accept".into())
        .spawn({
            let (stop, connections) = (stop.clone(), connections.clone());
            move || accept(listener, &core, &stop, &connections)
        })
        .map_err(unavailable)?;
    Ok(Listening {
        url: format!("http://{address}/mcp"),
        address,
        stop,
        accepting: Some(accepting),
        connections,
    })
}

/// Accepts connections until stopped, each served on a thread of its own.
fn accept(
    listener: TcpListener,
    core: &Weak<CoreState>,
    stop: &AtomicBool,
    connections: &Mutex<Vec<JoinHandle<()>>>,
) {
    for stream in listener.incoming() {
        if stop.load(Ordering::Acquire) {
            return;
        }
        let Ok(mut stream) = stream else {
            continue;
        };
        let mut threads = recover_lock(connections);
        threads.retain(|thread| !thread.is_finished());
        if threads.len() >= MAXIMUM_CONNECTIONS {
            drop(threads);
            let _ = http::respond(&mut stream, &http::Response::status(503, "Busy"));
            continue;
        }
        let core = core.clone();
        match std::thread::Builder::new()
            .name("peer-tools-connection".into())
            .spawn(move || serve(stream, &core))
        {
            Ok(thread) => threads.push(thread),
            Err(error) => crate::diagnostics_log::warning(
                "agent.tools",
                format_args!("a tool connection was not served ({})", error.kind()),
            ),
        }
    }
}

/// Reads one request from `stream`, answers it and closes the connection.
fn serve(mut stream: TcpStream, core: &Weak<CoreState>) {
    let response = match http::read(&mut stream) {
        Ok(request) => match core.upgrade() {
            Some(core) => answer(&core, &request),
            None => http::Response::status(503, "PeerSpec is closing"),
        },
        Err(response) => response,
    };
    if let Err(error) = http::respond(&mut stream, &response).and_then(|()| stream.flush()) {
        crate::diagnostics_log::warning(
            "agent.tools",
            format_args!("a tool answer was not delivered ({})", error.kind()),
        );
    }
}

/// The HTTP answer to `request`.
fn answer(core: &CoreState, request: &http::Request) -> http::Response {
    if request.path != "/mcp" {
        return http::Response::status(404, "Not Found");
    }
    if request.method != "POST" {
        return http::Response::status(405, "Method Not Allowed").header("Allow", "POST");
    }
    if request
        .header("origin")
        .is_some_and(|origin| !http::is_loopback_origin(origin))
    {
        return http::Response::status(403, "Forbidden");
    }
    let tools = core.peer_spec_tools();
    let Some(token) = request
        .header("authorization")
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|token| tools.knows(token))
    else {
        return http::Response::status(401, "Unauthorized").header("WWW-Authenticate", "Bearer");
    };
    let message: Value = match serde_json::from_slice(&request.body) {
        Ok(message) => message,
        Err(_) => return http::Response::json(&error(Value::Null, -32700, "Parse error")),
    };
    match dispatch(core, token, &message) {
        Some(reply) => http::Response::json(&reply),
        None => http::Response::status(202, "Accepted"),
    }
}

/// The JSON-RPC reply to `message` from the context of `token`; `None` for a notification or a
/// response, which are accepted without a reply.
pub(super) fn dispatch(core: &CoreState, token: &str, message: &Value) -> Option<Value> {
    let Some(object) = message.as_object() else {
        return Some(error(Value::Null, -32600, "Invalid Request"));
    };
    if object.contains_key("result") || object.contains_key("error") {
        return None;
    }
    let Some(id) = object.get("id").filter(|id| !id.is_null()).cloned() else {
        if !object.contains_key("id") && message["method"] == "notifications/cancelled" {
            let tools = core.peer_spec_tools();
            let state = recover_lock(&tools.state);
            if let Some(context) = state.tokens.get(token) {
                tools
                    .app_views
                    .cancel(context, &message["params"]["requestId"]);
            }
        }
        return None;
    };
    let params = &message["params"];
    let result = match message["method"].as_str() {
        Some("initialize") => {
            let asked = params["protocolVersion"].as_str();
            let version = PROTOCOL_VERSIONS
                .into_iter()
                .find(|version| Some(*version) == asked)
                .unwrap_or(PROTOCOL_VERSIONS[1]);
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": SERVER_NAME, "title": "PeerSpec", "version": env!("CARGO_PKG_VERSION")},
            })
        }
        Some("ping") => json!({}),
        Some("extensions/request") => match core
            .peer_spec_tools()
            .live_turn(token)
            .map_err(str::to_owned)
            .and_then(|turn| {
                crate::plugins::session_agent_request(core, &turn, params)
                    .map_err(|e| e.to_string())
            }) {
            Ok(result) => json!({"result": result}),
            Err(message) => json!({"error": {"message": message}}),
        },
        Some("tools/list") => {
            let tools = if second_agent_turn(core, token).is_some() {
                json!([companion::contribute_tool()])
            } else {
                json!([
                    look_tool(),
                    view_tool(),
                    metadata_tool(),
                    request_picture_tool(),
                    app_view_tool()
                ])
            };
            json!({"tools": tools})
        }
        Some("tools/call") if let Some(turn) = second_agent_turn(core, token) => {
            if params["name"] != "contribute" {
                return Some(error(id, -32602, "Unknown tool"));
            }
            companion::contribute(core, &turn, &params["arguments"]).unwrap_or_else(|error| {
                json!({"content":[{"type":"text","text":error.to_string()}],"isError":true})
            })
        }
        Some("tools/call") if refuses_automatic_turn(core, token, &params["name"]) => {
            json!({"content":[{"type":"text","text":"Nobody asked for this turn, so it can only read."}],"isError":true})
        }
        Some("tools/call") => match params["name"].as_str() {
            Some("set_reply_metadata") => match core
                .peer_spec_tools()
                .live_turn(token)
                .map_err(str::to_owned)
                .and_then(|turn| {
                    super::reply_metadata::set(core, &turn, &params["arguments"])
                        .map_err(|e| e.to_string())
                }) {
                Ok(result) => result,
                Err(message) => json!({"content":[{"type":"text","text":message}],"isError":true}),
            },
            name => match name.and_then(VisualTool::named) {
                Some(tool) => call_visual(core, token, &id, tool, &params["arguments"]),
                None => return Some(error(id, -32602, "Unknown tool")),
            },
        },
        _ => return Some(error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// The live turn of the context of `token` when it is the second agent's, whose only tool is its
/// own: the same in every turn, so its session's cached beginning stays.
fn second_agent_turn(core: &CoreState, token: &str) -> Option<LiveTurn> {
    let turn = core.peer_spec_tools().live_turn(token).ok()?;
    turn.purpose.is_companion().then_some(turn)
}

/// Whether the call of `tool` needs a turn that somebody asked for, and the live turn of the
/// context of `token` is the main agent's automatic one: it changes nothing and asks nothing of the
/// person's window.
fn refuses_automatic_turn(core: &CoreState, token: &str, tool: &Value) -> bool {
    let only_reads = matches!(
        tool.as_str().and_then(VisualTool::named),
        Some(VisualTool::Design | VisualTool::RequestPicture | VisualTool::ViewerSnapshot)
    );
    !only_reads
        && core
            .peer_spec_tools()
            .live_turn(token)
            .is_ok_and(|turn| turn.purpose.is_automatic())
}

fn metadata_tool() -> Value {
    use super::reply_metadata::{REPLY_COUNT, REPLY_LIMIT, TITLE_LIMIT};
    json!({"name":"set_reply_metadata","description":"Optionally set a concise discussion title or up to three useful next replies written as the user. Replaces earlier hints for this turn. Keep your answer as ordinary text; no metadata wrapper is needed.",
        "inputSchema":{"type":"object","properties":{"title":{"type":"string","maxLength":TITLE_LIMIT},"suggested_replies":{"type":"array","maxItems":REPLY_COUNT,"items":{"type":"string","maxLength":REPLY_LIMIT}}},"additionalProperties":false}})
}

/// The `tools/list` entry of [`LOOK_TOOL`]. Its description is the agent's guidance on when to
/// look.
fn look_tool() -> Value {
    use crate::design::look::{MAXIMUM_LOOK_EDGE, MINIMUM_LOOK_EDGE};
    json!({
        "name": LOOK_TOOL,
        "title": "Look at a design",
        "description": "Render an HTML design from your current specification working folder and return its image. Optional visual context; this is a fresh render, not the person's saved request picture.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "screen": {"type": "string", "description": "The design's path relative to the specification folder, for example designs/checkout.html."},
                "width": {"type": "integer", "minimum": MINIMUM_LOOK_EDGE, "maximum": MAXIMUM_LOOK_EDGE, "description": "The window width in CSS pixels. Defaults to the size the person asked about, otherwise 1280."},
                "height": {"type": "integer", "minimum": MINIMUM_LOOK_EDGE, "maximum": MAXIMUM_LOOK_EDGE, "description": "The window height in CSS pixels. Defaults to the size the person asked about, otherwise 10/16 of the width."},
            },
            "required": ["screen"],
            "additionalProperties": false,
        },
        "annotations": {"readOnlyHint": true, "openWorldHint": false},
    })
}

fn view_tool() -> Value {
    json!({"name":VIEW_TOOL,"title":"Look at the requested view",
        "description":"Shows the private viewer image captured when the person sent a request. Use a snapshot_id from that request's viewer context when seeing what the person saw would help. Optional: structured facts and ordinary conversation do not require an image. This is historical visual evidence, not a live desktop screenshot or a new render.",
        "inputSchema":{"type":"object","properties":{"snapshot_id":{"type":"string"}},"required":["snapshot_id"],"additionalProperties":false},
        "annotations":{"readOnlyHint":true,"openWorldHint":false}})
}

fn request_picture_tool() -> Value {
    json!({
        "name": REQUEST_PICTURE_TOOL,
        "title": "Look at a saved request picture",
        "description": "Return the saved picture from the design request, as it looked when sent.",
        "inputSchema": {"type":"object", "properties": {
            "attachment_id": {"type":"string", "description":"The attachment_id from this design request's images."}
        }, "required":["attachment_id"], "additionalProperties":false},
        "annotations": {"readOnlyHint":true,"openWorldHint":false},
    })
}

fn app_view_tool() -> Value {
    json!({
        "name": APP_VIEW_TOOL,
        "title": "Look at the PeerSpec window",
        "description": "Request a screenshot of PeerSpec's visible main window. Requires the person's separate permission. Does not capture the desktop or other apps.",
        "inputSchema": {"type":"object", "properties": {
            "reason": {"type":"string", "maxLength":256,"description":"Why the image would help, shown to the person."}
        }, "additionalProperties":false},
        "annotations": {"readOnlyHint":true,"openWorldHint":false},
    })
}

/// A visual result of the live turn of `token`: native image and receipt, or a tool error.
fn call_visual(
    core: &CoreState,
    token: &str,
    id: &Value,
    tool: VisualTool,
    arguments: &Value,
) -> Value {
    let result =
        core.peer_spec_tools()
            .live_turn(token)
            .map_err(str::to_owned)
            .and_then(|turn| match tool {
                VisualTool::Design => crate::design::look::look_at_design(core, &turn, arguments)
                    .map(|seen| {
                        super::observations::result(
                            &seen.bytes,
                            seen.media_type,
                            seen.number,
                            &format!("{} at {} × {}", seen.screen_path, seen.width, seen.height),
                        )
                    }),
                VisualTool::RequestPicture => request_picture::call(core, &turn, arguments),
                VisualTool::AppView => app_view::call(core, token, id, turn, arguments),
                VisualTool::ViewerSnapshot => {
                    view::look(core, &turn, arguments).map_err(|error| error.to_string())
                }
            });
    match result {
        Ok(result) => result,
        Err(message) => json!({"content": [{"type": "text", "text": message}], "isError": true}),
    }
}

/// A JSON-RPC error reply.
fn error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

#[cfg(test)]
#[path = "tools_tests.rs"]
pub(crate) mod tests;
