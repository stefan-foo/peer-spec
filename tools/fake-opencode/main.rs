//! `fake-opencode`: a scripted stand-in for the OpenCode 2.x server (`opencode serve --stdio`) in
//! the core's tests and the desktop end-to-end scenarios. Portable like `fake-codex`: built as a
//! binary target of `peer-spec-core`, copied next to a script by
//! `crate::test_support::fake_provider::install_opencode`. It serves the subset of the 2.1.4 HTTP
//! API PeerSpec uses, with the same shapes, over plain HTTP/1.1 on 127.0.0.1.
//!
//! # Invocation
//!
//! - `fake-opencode --version`: prints `opencode v<version>` (default `2.1.4`).
//! - `fake-opencode serve --stdio --hostname 127.0.0.1 --port 0`: listens on a random port of
//!   127.0.0.1, prints `{"url":"http://127.0.0.1:<port>"}` and serves until stdin closes. Every
//!   request needs Basic `opencode:<OPENCODE_PASSWORD>`; any other gets 401.
//!
//! # Script
//!
//! The JSON file named like the executable with its platform suffix replaced by `.json`. Keys:
//!
//! - `version`: the reported version.
//! - `log`: a file that gets one JSON line per server start (`{"start": {"argv", "env", "pid"}}`,
//!   `env` holding the tested launch settings and only a presence marker for the password)
//!   and per request (`{"method", "path", "query", "body", "pid"}`). Session environment values
//!   are replaced with presence markers.
//! - `startup`: `"exit"` exits before printing the address.
//! - `info_unavailable`: how many `/api/info` reads answer 503 first.
//! - `info_release_file`: hold the status response until this fixture file exists (bounded by `WAIT_LIMIT`).
//! - `models`: the `data` of `GET /api/model` (default: one enabled `opencode/free` model with
//!   `low` and `high` variants, text input, a 200000-token window).
//! - `initial_model_lists`: successive catalog snapshots served before `models`.
//! - `empty_plugin_lists`: initial inventory requests before the built-in plugin is active.
//! - `plugin_delay_ms`: optional delay before reporting or advancing plugin readiness.
//!   `models_before_plugins`: the partial model list until that activation.
//! - `saved`: the `data` of `GET /api/permission/saved` (default none).
//! - `turns`: the steps of each prompt that starts a session execution, by its index in the
//!   process (the last entry repeats; default `[[{"text": "Fake OpenCode answer"}]]`).
//! - `steer`: `"refuse"` answers a prompt sent while the session runs with 409; otherwise it is
//!   queued (`session.inbox.enqueued`) and delivered at the next step boundary, a `wait_steer`
//!   step or the end of the steps (`session.inbox.delivered`), each followed by `steer_steps`
//!   (default `[{"text": "Steered: <text>"}]`).
//! - `compactions`: how each `POST /api/session/{id}/compact` ends after it was admitted
//!   (`session.inbox.enqueued`, then `session.inbox.delivered` and `session.compaction.started`
//!   naming the input), by its index in the process (the last entry repeats): `"ended"` (the
//!   default) with `session.compaction.ended`, `"failed"` with `session.compaction.failed` (error
//!   type `FakeCompactionError`), `"silent"` with nothing more.
//!
//! Steps: `{"text": s}` (text started, two deltas, ended), `{"reasoning": s}`, `{"child": s}`
//! (a child session whose text `s` is its own work; `"running": true` leaves it running), `{"tool": {"name", "input"},
//! "permission": {"action", "resources", "metadata"}, "write": {"path", "text"}}` (a tool call
//! asking permission; on `once` its `write`, relative to the session directory, is applied),
//! `{"write": {"path", "text"}}`, `{"form": [fields]}` (a question form; the answer, or
//! `cancelled`, becomes text), `{"usage": {"cost", "tokens"}}` (step ended and session usage),
//! `{"compacted": true}` (OpenCode's own compaction: `session.compaction.started` with reason
//! `auto`, then `session.compaction.ended`),
//! `{"wait_steer": true}`, `{"wait_interrupt": true}`, `{"fail": type}`, `{"exit_once": marker}`
//! (exits the process unless `marker` exists, creating it first) and
//! `{"sleep": ms}`. An interrupt ends a waiting step and the execution
//! (`session.execution.interrupted`, reason `user`).
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const WAIT_LIMIT: Duration = Duration::from_secs(60);

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let script = load_script();
    let version = script["version"].as_str().unwrap_or("2.1.4").to_owned();
    if args.get(1).map(String::as_str) == Some("--version") {
        println!("opencode v{version}");
        return;
    }
    if args.get(1).map(String::as_str) != Some("serve") {
        eprintln!("fake-opencode: unsupported command line");
        std::process::exit(2);
    }
    let server = Arc::new(Server::new(script, version));
    let env: BTreeMap<String, String> = std::env::vars()
        .filter_map(|(key, value)| match key.as_str() {
            "OPENCODE_PASSWORD" => Some((key, "<set>".into())),
            "OPENCODE_DISABLE_PROJECT_CONFIG"
            | "OPENCODE_DISABLE_CLAUDE_CODE"
            | "OPENCODE_CONFIG_CONTENT" => Some((key, value)),
            _ => None,
        })
        .collect();
    server.log(json!({"start":{"argv":args,"env":env,"pid":std::process::id()}}));
    if server.script["startup"] == "exit" {
        std::process::exit(3);
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    println!("{}", json!({"url": format!("http://127.0.0.1:{port}")}));
    std::io::stdout().flush().unwrap();
    // `--stdio`: the server ends when its stdin closes.
    std::thread::spawn(|| {
        let mut sink = Vec::new();
        let _ = std::io::stdin().read_to_end(&mut sink);
        std::process::exit(0);
    });
    for stream in listener.incoming().flatten() {
        let server = server.clone();
        std::thread::spawn(move || server.connection(stream));
    }
}

fn load_script() -> Value {
    let executable = std::env::current_exe().unwrap();
    let text = executable.to_string_lossy();
    let base = match std::env::consts::EXE_SUFFIX {
        "" => text.to_string(),
        suffix => text.strip_suffix(suffix).unwrap_or(&text).to_owned(),
    };
    std::fs::read(format!("{base}.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_else(|| json!({}))
}

/// One request: method, path, query pairs and JSON body.
struct Request {
    method: String,
    path: String,
    query: BTreeMap<String, String>,
    body: Value,
    authorized: bool,
}

#[derive(Default)]
struct State {
    sessions: BTreeMap<String, Value>,
    /// Sessions whose execution runs.
    running: BTreeSet<String>,
    /// Steers queued per session: message ID and text.
    steers: BTreeMap<String, VecDeque<(String, String)>>,
    /// Replies to permission requests and forms by their ID.
    replies: BTreeMap<String, Value>,
    interrupted: BTreeSet<String>,
    prompts: usize,
    compactions: usize,
    info_reads: u64,
    model_reads: usize,
    plugin_reads: u64,
}

struct Server {
    script: Value,
    version: String,
    password: String,
    state: Mutex<State>,
    changed: Condvar,
    subscribers: Mutex<Vec<SyncSender<String>>>,
    counter: AtomicU64,
}

impl Server {
    fn new(script: Value, version: String) -> Self {
        Self {
            script,
            version,
            password: std::env::var("OPENCODE_PASSWORD").unwrap_or_default(),
            state: Mutex::default(),
            changed: Condvar::new(),
            subscribers: Mutex::default(),
            counter: AtomicU64::new(0),
        }
    }

    fn id(&self, prefix: &str) -> String {
        // Unique across processes, as OpenCode's identifiers are unique in its database.
        let n = self.counter.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}_fake{}x{n:06}", std::process::id())
    }

    fn log(&self, line: Value) {
        if let Some(path) = self.script["log"].as_str() {
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .unwrap();
            // One write per line, so a reader never sees a partial line.
            file.write_all(format!("{line}\n").as_bytes()).unwrap();
        }
    }

    fn emit(&self, kind: &str, data: Value) {
        let event = json!({"id": self.id("evt"), "type": kind, "data": data});
        let frame = format!("data: {event}\n\n");
        self.subscribers
            .lock()
            .unwrap()
            .retain(|subscriber| subscriber.send(frame.clone()).is_ok());
    }

    fn connection(self: Arc<Self>, stream: TcpStream) {
        let Some(mut request) = read_request(&stream, &self.password) else {
            return;
        };
        if !request.authorized {
            return respond(stream, 401, &json!({"_tag":"Unauthorized"}));
        }
        // The fake acknowledges this endpoint without using its variables. Never persist the
        // developer's environment in fixture logs or desktop end-to-end artifacts.
        if request.method == "PUT"
            && request.path.ends_with("/environment")
            && let Some(variables) = request.body["variables"].as_object_mut()
        {
            for value in variables.values_mut() {
                *value = json!("<set>");
            }
        }
        self.log(
            json!({"method":request.method,"path":request.path,"query":request.query,
            "body":request.body,"pid":std::process::id()}),
        );
        let segments: Vec<&str> = request.path.trim_start_matches('/').split('/').collect();
        let (status, body) = match (request.method.as_str(), segments.as_slice()) {
            ("GET", ["api", "event"]) => return self.events(stream),
            ("GET", ["api", "info"]) => {
                if let Some(release) = self.script["info_release_file"].as_str() {
                    let deadline = Instant::now() + WAIT_LIMIT;
                    while !std::path::Path::new(release).is_file() {
                        if Instant::now() >= deadline {
                            return respond(stream, 503, &json!({"_tag":"Starting"}));
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                }
                let mut state = self.state.lock().unwrap();
                state.info_reads += 1;
                if state.info_reads <= self.script["info_unavailable"].as_u64().unwrap_or(0) {
                    (503, json!({"_tag":"Starting"}))
                } else {
                    (
                        200,
                        json!({"version":self.version,"pid":std::process::id(),"urls":[],"paths":{}}),
                    )
                }
            }
            ("GET", ["api", "plugin"]) => {
                if let Some(ms) = self.script["plugin_delay_ms"].as_u64() {
                    std::thread::sleep(Duration::from_millis(ms));
                }
                let mut state = self.state.lock().unwrap();
                state.plugin_reads += 1;
                let plugins = if state.plugin_reads
                    <= self.script["empty_plugin_lists"].as_u64().unwrap_or(0)
                {
                    json!([])
                } else {
                    json!([{"id":"fixture","source":{"type":"builtin"},"features":{"server":true},"state":{"status":"active"}}])
                };
                (200, json!({"data":plugins}))
            }
            ("GET", ["api", "model"]) => {
                let mut state = self.state.lock().unwrap();
                let activating =
                    state.plugin_reads <= self.script["empty_plugin_lists"].as_u64().unwrap_or(0);
                let models = self
                    .script
                    .get("models_before_plugins")
                    .filter(|_| activating)
                    .or_else(|| self.script["initial_model_lists"].get(state.model_reads))
                    .or_else(|| self.script.get("models"))
                    .cloned()
                    .unwrap_or_else(default_models);
                state.model_reads += 1;
                (200, json!({"data": models}))
            }
            ("GET", ["api", "permission", "saved"]) => (
                200,
                json!({"data": self.script.get("saved").cloned().unwrap_or_else(|| json!([]))}),
            ),
            ("POST", ["api", "session"]) => {
                let id = self.id("ses");
                let session = json!({"id":id,"projectID":"prj_fake","directory":request.body["location"]["directory"],
                    "agent":request.body["agent"],"model":request.body["model"],"cost":0,"tokens":{}});
                self.state
                    .lock()
                    .unwrap()
                    .sessions
                    .insert(id.clone(), session.clone());
                self.emit("session.created", json!({"sessionID":id,"info":session}));
                (200, json!({"data": session}))
            }
            ("GET", ["api", "session", id]) => match self.state.lock().unwrap().sessions.get(*id) {
                Some(session) => (200, json!({"data": session})),
                None => (404, json!({"_tag":"NotFound"})),
            },
            ("PATCH", ["api", "session", id])
            | ("PUT", ["api", "session", id, "environment"])
            | ("POST", ["api", "session", id, "agent" | "model"]) => {
                if self.state.lock().unwrap().sessions.contains_key(*id) {
                    (200, json!({"data": {}}))
                } else {
                    (404, json!({"_tag":"NotFound"}))
                }
            }
            ("POST", ["api", "session", id, "prompt"]) => {
                return self.prompt(stream, id, &request.body);
            }
            ("POST", ["api", "session", id, "compact"]) => self.compact(id, &request.body),
            ("POST", ["api", "session", id, "interrupt"]) => {
                let mut state = self.state.lock().unwrap();
                let running = state.running.contains(*id);
                if running {
                    state.interrupted.insert((*id).to_owned());
                }
                self.changed.notify_all();
                (200, json!({"data":{"interrupted":running}}))
            }
            ("POST", ["api", "session", _, "permission" | "form", id, "reply"]) => {
                let mut state = self.state.lock().unwrap();
                state.replies.insert((*id).to_owned(), request.body.clone());
                self.changed.notify_all();
                (204, Value::Null)
            }
            ("DELETE", ["api", "session", _, "form", id]) => {
                let mut state = self.state.lock().unwrap();
                state.replies.insert(
                    (*id).to_owned(),
                    json!({"cancelled": request.query.get("message")}),
                );
                self.changed.notify_all();
                (204, Value::Null)
            }
            _ => (404, json!({"_tag":"NotFound"})),
        };
        respond(stream, status, &body);
    }

    fn events(&self, mut stream: TcpStream) {
        let (sender, receiver) = sync_channel::<String>(4096);
        let connected = json!({"id": self.id("evt"), "type":"server.connected", "data":{}});
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nTransfer-Encoding: chunked\r\n\r\n";
        if stream.write_all(head.as_bytes()).is_err()
            || chunk(&mut stream, &format!("data: {connected}\n\n")).is_err()
        {
            return;
        }
        self.subscribers.lock().unwrap().push(sender);
        loop {
            let frame = match receiver.recv_timeout(Duration::from_secs(5)) {
                Ok(frame) => frame,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => ": heartbeat\n\n".into(),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            };
            if chunk(&mut stream, &frame).is_err() {
                return;
            }
        }
    }

    fn prompt(&self, stream: TcpStream, session: &str, body: &Value) {
        let mut state = self.state.lock().unwrap();
        if !state.sessions.contains_key(session) {
            drop(state);
            return respond(stream, 404, &json!({"_tag":"NotFound"}));
        }
        let message = body["id"]
            .as_str()
            .map_or_else(|| self.id("msg"), str::to_owned);
        let text = body["text"].as_str().unwrap_or_default().to_owned();
        let reply = json!({"data":{"id":message,"sessionID":session,"text":text}});
        if state.running.contains(session) {
            if self.script["steer"] == "refuse" {
                drop(state);
                return respond(stream, 409, &json!({"_tag":"ConflictError"}));
            }
            state
                .steers
                .entry(session.to_owned())
                .or_default()
                .push_back((message.clone(), text));
            self.emit(
                "session.inbox.enqueued",
                json!({"sessionID":session,"inboxID":message}),
            );
            self.changed.notify_all();
            drop(state);
            return respond(stream, 200, &reply);
        }
        let turns = self.script["turns"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| vec![json!([{"text":"Fake OpenCode answer"}])]);
        let steps = turns
            .get(state.prompts)
            .or(turns.last())
            .cloned()
            .unwrap_or_else(|| json!([]));
        state.prompts += 1;
        state.running.insert(session.to_owned());
        state.interrupted.remove(session);
        drop(state);
        self.emit(
            "session.inbox.enqueued",
            json!({"sessionID":session,"inboxID":message}),
        );
        // The script runs on this connection's thread after the submission is acknowledged.
        // An immediate scripted crash must close the event stream, not race the HTTP reply.
        respond(stream, 200, &reply);
        self.execute(session, &message, &steps);
    }

    /// Admits a compaction of `session` and runs it on its own thread as `compaction` says.
    fn compact(self: &Arc<Self>, session: &str, body: &Value) -> (u16, Value) {
        let ending = {
            let mut state = self.state.lock().unwrap();
            if !state.sessions.contains_key(session) {
                return (404, json!({"_tag":"NotFound"}));
            }
            let endings = self.script["compactions"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let ending = endings
                .get(state.compactions)
                .or(endings.last())
                .and_then(Value::as_str)
                .unwrap_or("ended")
                .to_owned();
            state.compactions += 1;
            ending
        };
        let input = body["id"]
            .as_str()
            .map_or_else(|| self.id("msg"), str::to_owned);
        self.emit(
            "session.inbox.enqueued",
            json!({"sessionID":session,"inboxID":input}),
        );
        let server = self.clone();
        let (compacted, id) = (session.to_owned(), input.clone());
        std::thread::spawn(move || {
            let session = compacted;
            std::thread::sleep(Duration::from_millis(100));
            server.emit(
                "session.inbox.delivered",
                json!({"sessionID":session,"inboxID":id}),
            );
            server.emit(
                "session.compaction.started",
                json!({"sessionID":session,"reason":"manual","inputID":id}),
            );
            match ending.as_str() {
                "failed" => server.emit(
                    "session.compaction.failed",
                    json!({"sessionID":session,"reason":"manual","inputID":id,
                        "error":{"type":"FakeCompactionError","message":"Fake failure"}}),
                ),
                "silent" => {}
                _ => server.emit(
                    "session.compaction.ended",
                    json!({"sessionID":session,"reason":"manual","native":false,
                        "text":"Fake summary","cost":0,"tokens":{}}),
                ),
            }
        });
        (
            200,
            json!({"data":{"id":input,"sessionID":session,"type":"compaction","payload":{},
                "delivery":"steer"}}),
        )
    }

    /// Runs one session execution: the prompt's steps, then the queued steers.
    fn execute(&self, session: &str, message: &str, steps: &Value) {
        self.emit(
            "session.inbox.delivered",
            json!({"sessionID":session,"inboxID":message}),
        );
        self.emit("session.execution.started", json!({"sessionID":session}));
        let assistant = self.id("msg");
        let mut ordinal = 0;
        let outcome = (|| {
            for step in steps.as_array().into_iter().flatten() {
                self.step(session, &assistant, &mut ordinal, step)?;
                self.deliver_steers(session, &assistant, &mut ordinal)?;
            }
            self.deliver_steers(session, &assistant, &mut ordinal)
        })();
        let mut state = self.state.lock().unwrap();
        state.running.remove(session);
        drop(state);
        match outcome {
            Ok(()) => self.emit("session.execution.succeeded", json!({"sessionID":session})),
            Err(Stop::Interrupted) => self.emit(
                "session.execution.interrupted",
                json!({"sessionID":session,"reason":"user"}),
            ),
            Err(Stop::Failed(kind)) => self.emit(
                "session.execution.failed",
                json!({"sessionID":session,
                "error":{"type":kind,"message":"secret provider detail"}}),
            ),
        }
    }

    fn step(
        &self,
        session: &str,
        assistant: &str,
        ordinal: &mut u64,
        step: &Value,
    ) -> Result<(), Stop> {
        self.check_interrupt(session)?;
        if let Some(text) = step["text"].as_str() {
            self.text(session, assistant, ordinal, text);
        } else if let Some(text) = step["reasoning"].as_str() {
            let part =
                json!({"sessionID":session,"assistantMessageID":assistant,"ordinal":*ordinal});
            *ordinal += 1;
            self.emit("session.reasoning.started", part.clone());
            let mut delta = part.clone();
            delta["delta"] = json!(text);
            self.emit("session.reasoning.delta", delta);
            let mut ended = part;
            ended["text"] = json!(text);
            self.emit("session.reasoning.ended", ended);
        } else if let Some(text) = step["child"].as_str() {
            let child = self.id("ses");
            self.state
                .lock()
                .unwrap()
                .sessions
                .insert(child.clone(), json!({"id":child,"parentID":session}));
            self.emit("session.created", json!({"sessionID":child,"parentID":session,"title":"Fake subagent","agent":"peer-spec-helper"}));
            self.emit("session.execution.started", json!({"sessionID":child}));
            let child_message = self.id("msg");
            self.text(&child, &child_message, &mut 0, text);
            if step["running"] != true {
                self.emit("session.execution.succeeded", json!({"sessionID":child}));
            }
        } else if let Some(tool) = step.get("tool") {
            let id = self.id("call");
            let name = tool["name"].as_str().unwrap_or("read");
            self.emit(
                "session.tool.input.started",
                json!({"sessionID":session,"assistantMessageID":assistant,"id":id,"name":name}),
            );
            self.emit("session.tool.called", json!({"sessionID":session,"assistantMessageID":assistant,"id":id,"input":tool["input"],"executed":false}));
            let allowed = match step.get("permission") {
                Some(permission) => {
                    let request = self.id("per");
                    self.emit("permission.asked", json!({"id":request,"sessionID":session,"action":permission["action"],
                        "resources":permission["resources"],"save":[],"metadata":permission.get("metadata").cloned().unwrap_or_else(|| json!({})),
                        "source":{"type":"tool","messageID":assistant,"id":id}}));
                    let reply = self.wait_reply(session, &request)?;
                    self.emit(
                        "permission.replied",
                        json!({"sessionID":session,"requestID":request,"reply":reply["decision"]}),
                    );
                    reply["decision"] != "reject"
                }
                None => true,
            };
            if allowed {
                if let Some(write) = step.get("write") {
                    self.write(session, write);
                }
                self.emit(
                    "session.tool.success",
                    json!({"sessionID":session,"id":id,"output":"done"}),
                );
            } else {
                self.emit(
                    "session.tool.failed",
                    json!({"sessionID":session,"id":id,"error":{"type":"rejected"}}),
                );
            }
        } else if let Some(write) = step.get("write") {
            self.write(session, write);
        } else if let Some(fields) = step.get("form") {
            let form = self.id("frm");
            self.emit(
                "form.created",
                json!({"form":{"id":form,"sessionID":session,"title":"Questions",
                "metadata":{"kind":"question","tool":"question"},"fields":fields}}),
            );
            let reply = self.wait_reply(session, &form)?;
            if reply.get("cancelled").is_some() {
                self.emit("form.cancelled", json!({"id":form,"sessionID":session}));
                self.text(session, assistant, ordinal, "The question was cancelled.");
            } else {
                self.emit(
                    "form.replied",
                    json!({"id":form,"sessionID":session,"answer":reply["answer"]}),
                );
                self.text(
                    session,
                    assistant,
                    ordinal,
                    &format!("Answered: {}", reply["answer"]),
                );
            }
        } else if let Some(usage) = step.get("usage") {
            self.emit(
                "session.step.ended",
                json!({"sessionID":session,"assistantMessageID":assistant,"finish":"stop",
                "cost":usage["cost"],"tokens":usage["tokens"]}),
            );
            self.emit(
                "session.usage.updated",
                json!({"sessionID":session,"cost":usage["cost"],"tokens":usage["tokens"]}),
            );
        } else if step["wait_steer"] == true {
            let state = self.state.lock().unwrap();
            let (state, _) = self
                .changed
                .wait_timeout_while(state, WAIT_LIMIT, |state| {
                    state.steers.get(session).is_none_or(VecDeque::is_empty)
                        && !state.interrupted.contains(session)
                })
                .unwrap();
            drop(state);
        } else if step["compacted"] == true {
            self.emit(
                "session.compaction.started",
                json!({"sessionID":session,"reason":"auto"}),
            );
            self.emit(
                "session.compaction.ended",
                json!({"sessionID":session,"reason":"auto"}),
            );
        } else if step["wait_interrupt"] == true {
            let state = self.state.lock().unwrap();
            let (state, _) = self
                .changed
                .wait_timeout_while(state, WAIT_LIMIT, |state| {
                    !state.interrupted.contains(session)
                })
                .unwrap();
            drop(state);
        } else if let Some(kind) = step["fail"].as_str() {
            return Err(Stop::Failed(kind.to_owned()));
        } else if let Some(marker) = step["exit_once"].as_str() {
            // A crash on the first run only: the marker outlives the process.
            if std::fs::metadata(marker).is_err() {
                std::fs::write(marker, b"crashed").unwrap();
                std::process::exit(4);
            }
        } else if let Some(ms) = step["sleep"].as_u64() {
            std::thread::sleep(Duration::from_millis(ms));
        }
        self.check_interrupt(session)
    }

    fn text(&self, session: &str, assistant: &str, ordinal: &mut u64, text: &str) {
        let part = json!({"sessionID":session,"assistantMessageID":assistant,"ordinal":*ordinal});
        *ordinal += 1;
        self.emit("session.text.started", part.clone());
        let middle = text
            .char_indices()
            .nth(text.chars().count() / 2)
            .map_or(text.len(), |(index, _)| index);
        for delta in [&text[..middle], &text[middle..]] {
            let mut event = part.clone();
            event["delta"] = json!(delta);
            self.emit("session.text.delta", event);
        }
        let mut ended = part;
        ended["text"] = json!(text);
        self.emit("session.text.ended", ended);
    }

    fn write(&self, session: &str, write: &Value) {
        let directory = self.state.lock().unwrap().sessions[session]["directory"]
            .as_str()
            .map(PathBuf::from)
            .unwrap();
        let path = directory.join(write["path"].as_str().unwrap());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, write["text"].as_str().unwrap()).unwrap();
    }

    fn deliver_steers(
        &self,
        session: &str,
        assistant: &str,
        ordinal: &mut u64,
    ) -> Result<(), Stop> {
        loop {
            let next = self
                .state
                .lock()
                .unwrap()
                .steers
                .get_mut(session)
                .and_then(VecDeque::pop_front);
            let Some((message, text)) = next else {
                return Ok(());
            };
            self.emit(
                "session.inbox.delivered",
                json!({"sessionID":session,"inboxID":message}),
            );
            let steps = self
                .script
                .get("steer_steps")
                .cloned()
                .unwrap_or_else(|| json!([{"text": format!("Steered: {text}")}]));
            for step in steps.as_array().into_iter().flatten() {
                self.step(session, assistant, ordinal, step)?;
            }
        }
    }

    fn wait_reply(&self, session: &str, id: &str) -> Result<Value, Stop> {
        let deadline = Instant::now() + WAIT_LIMIT;
        let mut state = self.state.lock().unwrap();
        loop {
            if state.interrupted.contains(session) {
                return Err(Stop::Interrupted);
            }
            if let Some(reply) = state.replies.remove(id) {
                return Ok(reply);
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(Stop::Failed("Timeout".into()));
            }
            state = self.changed.wait_timeout(state, deadline - now).unwrap().0;
        }
    }

    fn check_interrupt(&self, session: &str) -> Result<(), Stop> {
        if self.state.lock().unwrap().interrupted.contains(session) {
            return Err(Stop::Interrupted);
        }
        Ok(())
    }
}

enum Stop {
    Interrupted,
    Failed(String),
}

fn default_models() -> Value {
    json!([{"id":"free","providerID":"opencode","name":"Fake free","enabled":true,
        "variants":[{"id":"low"},{"id":"high"}],"capabilities":{"tools":true,"input":["text"],"output":["text"]},
        "limit":{"context":200000,"output":32000},"cost":[]}])
}

fn read_request(stream: &TcpStream, password: &str) -> Option<Request> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_owned();
    let target = parts.next()?.to_owned();
    let mut length = 0;
    let mut authorization = String::new();
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':')?;
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().ok()?,
            "authorization" => authorization = value.trim().to_owned(),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let query = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(key), decode(value))
        })
        .collect();
    let expected = format!(
        "Basic {}",
        base64(format!("opencode:{password}").as_bytes())
    );
    Some(Request {
        method,
        path: path.to_owned(),
        query,
        body: if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).ok()?
        },
        authorized: !password.is_empty() && authorization == expected,
    })
}

fn respond(mut stream: TcpStream, status: u16, body: &Value) {
    let text = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        401 => "Unauthorized",
        404 => "Not Found",
        409 => "Conflict",
        _ => "Service Unavailable",
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
}

fn chunk(stream: &mut TcpStream, data: &str) -> std::io::Result<()> {
    write!(stream, "{:x}\r\n{data}\r\n", data.len())?;
    stream.flush()
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
                out.push(u8::from_str_radix(hex, 16).unwrap_or(b'?'));
                index += 3;
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for group in bytes.chunks(3) {
        let n = (u32::from(group[0]) << 16)
            | (u32::from(*group.get(1).unwrap_or(&0)) << 8)
            | u32::from(*group.get(2).unwrap_or(&0));
        for (index, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if index <= group.len() {
                out.push(TABLE[((n >> shift) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}
