//! `fake-codex`: a scripted JSONL app-server stand-in for the core's tests (SPEC-008 T1.18).
//!
//! It replaces the shell and Python shebang fakes, so the same provider tests run on Windows,
//! Linux and macOS. It is built as a binary target of `peer-spec-core` (test-only by use; nothing
//! ships it) and tests copy it next to a script, as `crate::test_support::fake_provider` does.
//!
//! # Invocation
//!
//! - `fake-codex sleep <seconds>`: sleeps and exits 0. A portable long-running child.
//! - `fake-codex app-server generate-json-schema ... --out <dir>`: the `schema` section below.
//! - `fake-codex features list`: the `features` section below.
//! - Anything else (the transport passes `app-server --stdio -c ...`): the JSONL server.
//!
//! # Script
//!
//! The script is the JSON file named like the executable with its platform suffix (`.exe`)
//! replaced by `.json`; without one, every request is answered with an empty result. Keys:
//!
//! - `log`: a file that gets `spawn <arguments>` once and `request <method>` per request.
//! - `requests`: a JSONL capture of received frames with authentication values removed.
//!   A `turn/start` line carries the turn's input items in `params.input`: the text, then one
//!   `{"type":"localImage","path":…}` per image the message attached (composer attachments), so a
//!   scenario asserts the item and the file at its path from this file. Schema generation must
//!   advertise the `localImage` variant of `UserInput` (`schema.files` `TurnStartParams.json`:
//!   `definitions.UserInput.oneOf` with `properties.type.enum == ["localImage"]` and
//!   `properties.path.type == "string"`) for a turn with an image to start.
//! - `schema`: `{"steps": [...], "files": {"<name>": <json>}, "exit": <code>}` for schema
//!   generation; files are written under `<out>/v2`. Without it, schema generation exits 1.
//! - `features`: `{"exit": <code>, "empty_configuration_exit": <code>}` for `features list`, which
//!   exits `empty_configuration_exit` when `$CODEX_HOME/config.toml` is an empty file and `exit`
//!   otherwise (both default 0), like a Codex that cannot load the user's configuration.
//! - `start`: steps run before stdin is read (early events, stalls, never reading stdin).
//! - `rules`: `[{"method": "<m>", "reply": <bool>, "id": <json>, "when": [...], "steps": [...]}]`.
//!   The first rule that matches a received frame runs. `method` matches requests and
//!   notifications; `reply: true` matches responses to the fake's own server requests, optionally
//!   by `id`. `when` holds `{"pointer": "/params/x", "equals": <json>}`,
//!   `{"pointer": ..., "contains": "<text>"}` or `{"pointer": ..., "absent": true}` conditions, and
//!   `{"exists": "<path>"}`, which holds once that file exists (a state an earlier step `touch`ed),
//!   and `{"argument": "<text>"}`, which holds when a command line argument contains the text.
//! - `default`: steps for an unmatched request (default `[{"respond": {}}]`). Unmatched
//!   notifications and replies are ignored.
//! - `eof`: steps run when stdin closes (default: exit 0).
//!
//! Steps: `{"respond": <result>}`, `{"error": <error>}`, `{"emit": <frame>}`, `{"sleep_ms": n}`,
//! `{"wait_file": "<path>"}`, `{"touch": "<path>"}`, `{"write": {"path": ..., "contents": ...}}` (creating the file's folders),
//! `{"mcp_call": {"server": "<name>", "tool": "<tool>", "arguments": {...}}}` (calls the tool on the
//! streamable HTTP MCP server the spawn's `-c` overrides name for `<name>`, with its bearer token
//! (read from the environment variable the overrides name),
//! and puts the JSON-RPC `result`, or `{"isError": true, "error": …}`, at `/mcp_result` of the
//! frame for the following steps; the call waits up to 60 s). With `"method": "extensions/request"`,
//! the arguments are the private bridge request's params,
//! `{"delete": "<file or folder>"}`, `{"rename": {"from": ..., "to": ...}}` (creating the target's folders),
//! `{"read": true}` (consume one line, recorded in `requests`; with `{"read": "frame"}` the line
//! becomes the frame of the following steps), `{"exit": code}`,
//! `{"hold_stdout": {"seconds": n, "pid_file": "<path>"}}` (start a descendant that inherits
//! stdout and stderr and sleeps; its PID is written to `pid_file` when given) and
//! `{"stall": true}` (sleep forever; in `start`, before any `read`, the fake never reads stdin).
//! Once the fake reads stdin, `sleep_ms`, `wait_file` and `stall` exit when stdin closes. On Unix,
//! `{"respond_signal_mask": true}` answers with whether SIGCHLD and SIGUSR1 are blocked.
//! `{"respond_env_presence": ["NAME", ...]}` answers only whether each named variable exists.
//!
//! Templates: in `respond`, `error`, `emit`, `write`, `delete`, `rename` and `touch`, a string that is exactly
//! `${<pointer>}` becomes the JSON value at that pointer of the frame being handled (`${/id}` is its
//! id); `${<pointer>}` inside a longer string is replaced by the value's text. `${cwd}` names the
//! fake's working directory for provider-neutral workspace editing fixtures. `${pid}` is the fake's process id, which tells
//! the threads of two fake processes apart when their working directory is the same.

use serde_json::{Value, json};
use std::fs::OpenOptions;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.first().map(String::as_str) == Some("sleep") {
        let seconds = arguments
            .get(1)
            .and_then(|value| value.parse().ok())
            .unwrap_or(60);
        std::thread::sleep(Duration::from_secs(seconds));
        return;
    }
    let script = load_script();
    // The generic ACP fixtures use this same native JSON-RPC stand-in as OpenCode.
    if arguments.first().map(String::as_str) == Some("--version") {
        if let Some(version) = script["version"].as_str() {
            println!("{version}");
        }
        return;
    }
    let mut server = Server {
        arguments: arguments.clone(),
        log: path_of(&script, "log"),
        requests: path_of(&script, "requests"),
        stdout: std::io::stdout(),
        input: Input::default(),
    };
    server.append_log(&format!("spawn {}", arguments.join(" ")));
    if arguments.first().map(String::as_str) == Some("features") {
        std::process::exit(features_exit(&script["features"]));
    }
    if arguments
        .iter()
        .any(|argument| argument == "generate-json-schema")
    {
        std::process::exit(server.generate_schema(&script["schema"], &arguments));
    }
    server.run_steps(&script["start"], &Value::Null);
    while let Some(line) = server.input.next_line() {
        server.record(&line);
        let Ok(frame) = serde_json::from_str::<Value>(&line) else {
            fail("received a line that is not JSON");
        };
        match rule_for(&script, &frame) {
            Some(steps) => server.run_steps(steps, &frame),
            None if frame.get("method").is_some() && frame.get("id").is_some() => {
                match script.get("default") {
                    Some(steps) => server.run_steps(steps, &frame),
                    None => server.run_steps(&json!([{"respond": {}}]), &frame),
                }
            }
            None => {}
        }
    }
    server.run_steps(&script["eof"], &Value::Null);
}

/// The exit code of `features list`; see the `features` script key.
fn features_exit(features: &Value) -> i32 {
    let empty_configuration = std::env::var_os("CODEX_HOME")
        .and_then(|home| std::fs::metadata(Path::new(&home).join("config.toml")).ok())
        .is_some_and(|metadata| metadata.is_file() && metadata.len() == 0);
    let key = if empty_configuration {
        "empty_configuration_exit"
    } else {
        "exit"
    };
    features[key].as_i64().unwrap_or(0) as i32
}

fn load_script() -> Value {
    let executable = std::env::current_exe().unwrap_or_else(|_| fail("no executable path"));
    let text = executable.to_string_lossy();
    let base = text
        .strip_suffix(std::env::consts::EXE_SUFFIX)
        .filter(|_| !std::env::consts::EXE_SUFFIX.is_empty())
        .unwrap_or(&text);
    match std::fs::read_to_string(format!("{base}.json")) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| fail("invalid script JSON")),
        Err(_) => json!({}),
    }
}

fn path_of(script: &Value, key: &str) -> Option<PathBuf> {
    script.get(key).and_then(Value::as_str).map(PathBuf::from)
}

fn rule_for<'a>(script: &'a Value, frame: &Value) -> Option<&'a Value> {
    let method = frame.get("method").and_then(Value::as_str);
    script["rules"].as_array()?.iter().find_map(|rule| {
        let matches_kind = match (rule["reply"].as_bool().unwrap_or(false), method) {
            (true, None) => rule.get("id").is_none_or(|id| frame.get("id") == Some(id)),
            (false, Some(method)) => rule["method"].as_str() == Some(method),
            _ => false,
        };
        let conditions_hold = rule["when"]
            .as_array()
            .is_none_or(|conditions| conditions.iter().all(|condition| holds(condition, frame)));
        (matches_kind && conditions_hold).then_some(&rule["steps"])
    })
}

fn holds(condition: &Value, frame: &Value) -> bool {
    if let Some(path) = condition["exists"].as_str() {
        return Path::new(path).exists();
    }
    if let Some(text) = condition["argument"].as_str() {
        return std::env::args().any(|argument| argument.contains(text));
    }
    let pointer = condition["pointer"].as_str().unwrap_or("");
    let value = frame.pointer(pointer);
    if let Some(expected) = condition.get("equals") {
        return value == Some(expected);
    }
    if let Some(text) = condition["contains"].as_str() {
        return value
            .and_then(Value::as_str)
            .is_some_and(|actual| actual.contains(text));
    }
    if condition["absent"].as_bool() == Some(true) {
        return value.is_none();
    }
    fail("a rule condition needs equals, contains, absent, exists or argument")
}

struct Server {
    /// The spawn's arguments, where `mcp_call` finds a server's url and token.
    arguments: Vec<String>,
    log: Option<PathBuf>,
    requests: Option<PathBuf>,
    stdout: std::io::Stdout,
    input: Input,
}

/// Stdin, read on its own thread from the script's first read on. Idle steps (`sleep_ms`,
/// `wait_file`, `stall`) exit once stdin closes, as Codex does when its client closes the pipe.
/// Before the first read nothing reads stdin, so `start: [{"stall": true}]` never drains it.
#[derive(Default)]
struct Input {
    lines: Option<Receiver<String>>,
    closed: Arc<AtomicBool>,
}

impl Input {
    /// The next line with its newline, or `None` once stdin closed.
    fn next_line(&mut self) -> Option<String> {
        let closed = self.closed.clone();
        let lines = self.lines.get_or_insert_with(|| {
            let (sender, lines) = mpsc::channel();
            std::thread::spawn(move || {
                let mut stdin = std::io::stdin().lock();
                loop {
                    let mut line = String::new();
                    match stdin.read_line(&mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) if sender.send(line).is_err() => break,
                        Ok(_) => {}
                    }
                }
                closed.store(true, Ordering::Release);
            });
            lines
        });
        lines.recv().ok()
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}

impl Server {
    fn append_log(&self, line: &str) {
        if let Some(path) = &self.log {
            append(path, &format!("{line}\n"));
        }
    }

    fn record(&self, line: &str) {
        let Ok(mut frame) = serde_json::from_str::<Value>(line) else {
            return;
        };
        if let Some(path) = &self.requests {
            redact_request_credentials(&mut frame);
            append(path, &format!("{frame}\n"));
        }
        if frame.get("id").is_some()
            && let Some(method) = frame["method"].as_str()
        {
            self.append_log(&format!("request {method}"));
        }
    }

    fn emit(&mut self, frame: &Value) {
        let mut text = frame.to_string();
        text.push('\n');
        // A closed stdout means the client is gone; there is nobody left to answer.
        if self.stdout.write_all(text.as_bytes()).is_err() || self.stdout.flush().is_err() {
            std::process::exit(0);
        }
    }

    fn generate_schema(&mut self, schema: &Value, arguments: &[String]) -> i32 {
        self.run_steps(&schema["steps"], &Value::Null);
        if let Some(files) = schema["files"].as_object() {
            let out = arguments
                .iter()
                .position(|argument| argument == "--out")
                .and_then(|index| arguments.get(index + 1))
                .unwrap_or_else(|| fail("schema generation without --out"));
            let directory = Path::new(out).join("v2");
            std::fs::create_dir_all(&directory).unwrap_or_else(|_| fail("cannot create --out"));
            for (name, contents) in files {
                std::fs::write(directory.join(name), contents.to_string())
                    .unwrap_or_else(|_| fail("cannot write a schema file"));
            }
        }
        schema["exit"].as_i64().unwrap_or(1) as i32
    }

    fn run_steps(&mut self, steps: &Value, frame: &Value) {
        let mut current = frame.clone();
        for step in steps.as_array().map(Vec::as_slice).unwrap_or_default() {
            self.run_step(step, &mut current);
        }
    }

    /// Runs one step against `frame`; a `{"read": "frame"}` step makes the line it reads the
    /// frame of the steps after it.
    fn run_step(&mut self, step: &Value, frame: &mut Value) {
        let Some((action, argument)) = step.as_object().and_then(|object| object.iter().next())
        else {
            fail("a step must be an object with one action");
        };
        match action.as_str() {
            "respond" => {
                let response = json!({"id": frame["id"], "result": expand(argument, frame)});
                self.emit(&response);
            }
            "error" => {
                let response = json!({"id": frame["id"], "error": expand(argument, frame)});
                self.emit(&response);
            }
            "emit" => self.emit(&expand(argument, frame)),
            "parse_json" => {
                let pointer = argument["pointer"]
                    .as_str()
                    .unwrap_or_else(|| fail("parse_json needs a pointer"));
                let key = argument["into"]
                    .as_str()
                    .unwrap_or_else(|| fail("parse_json needs a destination"));
                let text = frame
                    .pointer(pointer)
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| fail("parse_json pointer is not text"));
                let parsed: Value = serde_json::from_str(text)
                    .unwrap_or_else(|_| fail("parse_json text is not JSON"));
                frame[key] = parsed;
            }
            "sleep_ms" => self.idle(Some(Duration::from_millis(argument.as_u64().unwrap_or(0)))),
            "wait_file" => {
                let path = text_of(&expand(argument, frame));
                while !Path::new(&path).exists() {
                    self.idle(Some(Duration::from_millis(10)));
                }
            }
            "touch" => {
                let path = text_of(&expand(argument, frame));
                std::fs::write(path, b"").unwrap_or_else(|_| fail("cannot touch a file"));
            }
            "write" => {
                let argument = expand(argument, frame);
                let path = std::path::PathBuf::from(text_of(&argument["path"]));
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)
                        .unwrap_or_else(|_| fail("cannot create a file's folder"));
                }
                std::fs::write(&path, text_of(&argument["contents"]).as_bytes())
                    .unwrap_or_else(|_| fail("cannot write a file"));
            }
            "delete" => {
                let path = text_of(&expand(argument, frame));
                if Path::new(&path).is_dir() {
                    std::fs::remove_dir_all(path)
                        .unwrap_or_else(|_| fail("cannot delete a folder"));
                } else {
                    std::fs::remove_file(path).unwrap_or_else(|_| fail("cannot delete a file"));
                }
            }
            "rename" => {
                let argument = expand(argument, frame);
                let to = text_of(&argument["to"]);
                if let Some(parent) = Path::new(&to).parent() {
                    std::fs::create_dir_all(parent)
                        .unwrap_or_else(|_| fail("cannot create a folder"));
                }
                std::fs::rename(text_of(&argument["from"]), to)
                    .unwrap_or_else(|_| fail("cannot rename a file"));
            }
            "read" => {
                let Some(line) = self.input.next_line() else {
                    fail("stdin closed before an expected line");
                };
                self.record(&line);
                if argument == "frame" {
                    *frame = serde_json::from_str(&line).unwrap_or(Value::Null);
                }
            }
            "exit" => std::process::exit(argument.as_i64().unwrap_or(0) as i32),
            "hold_stdout" => {
                let argument = expand(argument, frame);
                let executable =
                    std::env::current_exe().unwrap_or_else(|_| fail("no executable path"));
                // The descendant inherits stdout and stderr, so they stay open after this exits.
                #[expect(
                    clippy::zombie_processes,
                    reason = "the descendant must outlive this process to hold its pipes"
                )]
                let descendant = Command::new(executable)
                    .args([
                        "sleep",
                        &argument["seconds"].as_u64().unwrap_or(60).to_string(),
                    ])
                    .stdin(Stdio::null())
                    .spawn()
                    .unwrap_or_else(|_| fail("cannot start the descendant"));
                if let Some(path) = argument["pid_file"].as_str() {
                    std::fs::write(path, descendant.id().to_string())
                        .unwrap_or_else(|_| fail("cannot write the descendant's PID"));
                }
            }
            "respond_signal_mask" => {
                let (child_exit_blocked, user_signal_blocked) = blocked_signals();
                let response = json!({"id": frame["id"], "result": {
                    "child_exit_blocked": child_exit_blocked,
                    "user_signal_blocked": user_signal_blocked,
                }});
                self.emit(&response);
            }
            "respond_env_presence" => {
                let presence: serde_json::Map<String, Value> = argument
                    .as_array()
                    .unwrap_or_else(|| fail("respond_env_presence needs variable names"))
                    .iter()
                    .map(|name| {
                        let name = name
                            .as_str()
                            .unwrap_or_else(|| fail("invalid variable name"));
                        (
                            name.to_owned(),
                            Value::Bool(std::env::var_os(name).is_some()),
                        )
                    })
                    .collect();
                self.emit(&json!({"id": frame["id"], "result": presence}));
            }
            "mcp_call" => {
                let argument = expand(argument, frame);
                let server = argument["server"].as_str().unwrap_or("peerspec");
                let method = argument["method"].as_str().unwrap_or("tools/call");
                let params = match method {
                    "tools/call" => {
                        json!({"name": argument["tool"], "arguments": argument["arguments"]})
                    }
                    "extensions/request" => argument["arguments"].clone(),
                    _ => fail("mcp_call: unsupported fixture method"),
                };
                let result = mcp_call(&self.arguments, server, method, params);
                frame["mcp_result"] = result;
            }
            "stall" => self.idle(None),
            _ => fail(&format!("unknown step {action}")),
        }
    }
}

/// The JSON string that follows `key` in `text`, as Codex's `-c` TOML inline tables write it.
fn toml_string_after(text: &str, key: &str) -> Option<String> {
    let start = text.find(key)? + key.len();
    serde_json::Deserializer::from_str(&text[start..])
        .into_iter::<String>()
        .next()?
        .ok()
}

/// Sends a request to the HTTP MCP server named `server` in the spawn's overrides
/// (`mcp_servers.<server>={url=…,bearer_token_env_var=…}` or inside `mcp_servers={…}`), with the
/// bearer token read from the named environment variable, as Codex reads it.
fn mcp_call(spawn_arguments: &[String], server: &str, method: &str, params: Value) -> Value {
    use std::io::Read;
    let table = format!("{server}={{url=");
    let Some(entry) = spawn_arguments.iter().find_map(|argument| {
        argument
            .find(&table)
            .map(|index| &argument[index + server.len() + 1..])
    }) else {
        fail("mcp_call: the spawn names no such HTTP MCP server");
    };
    let url = toml_string_after(entry, "url=").unwrap_or_else(|| fail("mcp_call: no url"));
    let variable = toml_string_after(entry, "bearer_token_env_var=")
        .unwrap_or_else(|| fail("mcp_call: no token variable"));
    let authorization = format!(
        "Bearer {}",
        std::env::var(&variable)
            .unwrap_or_else(|_| fail("mcp_call: the token variable is not set"))
    );
    let address = url
        .strip_prefix("http://")
        .and_then(|rest| rest.split_once('/'))
        .map(|(address, _)| address.to_owned())
        .unwrap_or_else(|| fail("mcp_call: not an http url"));
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
    let mut stream =
        std::net::TcpStream::connect(&address).unwrap_or_else(|_| fail("mcp_call: cannot connect"));
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: {address}\r\nAuthorization: {authorization}\r\n\
         Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .unwrap_or_else(|_| fail("mcp_call: cannot send"));
    let mut answer = String::new();
    stream
        .read_to_string(&mut answer)
        .unwrap_or_else(|_| fail("mcp_call: no answer"));
    let message = answer
        .split_once("\r\n\r\n")
        .and_then(|(_, body)| serde_json::from_str::<Value>(body).ok())
        .unwrap_or(Value::Null);
    match message.get("result") {
        Some(result) => result.clone(),
        None => json!({"isError": true, "error": message}),
    }
}

/// Whether SIGCHLD and SIGUSR1 are blocked in this process's signal mask.
#[cfg(unix)]
fn blocked_signals() -> (bool, bool) {
    // SAFETY: querying the calling thread's mask writes only to a valid, zeroed signal set.
    unsafe {
        let mut mask = std::mem::zeroed();
        libc::pthread_sigmask(libc::SIG_BLOCK, std::ptr::null(), &mut mask);
        (
            libc::sigismember(&mask, libc::SIGCHLD) == 1,
            libc::sigismember(&mask, libc::SIGUSR1) == 1,
        )
    }
}

#[cfg(not(unix))]
fn blocked_signals() -> (bool, bool) {
    fail("signal masks exist only on Unix")
}

impl Server {
    /// Sleeps for `duration` (forever with `None`), exiting once stdin has closed.
    fn idle(&self, duration: Option<Duration>) {
        let start = std::time::Instant::now();
        while duration.is_none_or(|duration| start.elapsed() < duration) {
            if self.input.is_closed() {
                std::process::exit(0);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// The recorder observes real loopback capabilities even in a scripted test. Keep their shape
/// for assertions while removing the values before a file or a failed assertion can expose them.
fn redact_request_credentials(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(redact_request_credentials),
        Value::Object(fields) => {
            let auth_header = fields
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| name.eq_ignore_ascii_case("authorization"));
            for (key, child) in fields {
                if (auth_header && key == "value") || key.eq_ignore_ascii_case("authorization") {
                    let label = if child
                        .as_str()
                        .is_some_and(|text| text.starts_with("Bearer "))
                    {
                        "Bearer [redacted]"
                    } else {
                        "[redacted]"
                    };
                    *child = Value::from(label);
                } else if matches!(
                    key.as_str(),
                    "apiKey" | "api_key" | "accessToken" | "refreshToken"
                ) {
                    *child = Value::from("[redacted]");
                } else {
                    redact_request_credentials(child);
                }
            }
        }
        _ => {}
    }
}

fn append(path: &Path, text: &str) {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .unwrap_or_else(|_| fail("cannot append to a log"));
}

fn text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Replaces `${<pointer>}` templates in `template` with values of `frame`.
fn expand(template: &Value, frame: &Value) -> Value {
    match template {
        Value::String(text) => {
            if let Some(pointer) = text
                .strip_prefix("${")
                .and_then(|rest| rest.strip_suffix('}'))
                .filter(|pointer| !pointer.contains("${"))
            {
                return template_value(pointer, frame).unwrap_or(Value::Null);
            }
            let mut result = String::new();
            let mut rest = text.as_str();
            while let Some(start) = rest.find("${") {
                result.push_str(&rest[..start]);
                let Some(end) = rest[start..].find('}') else {
                    break;
                };
                let pointer = &rest[start + 2..start + end];
                result.push_str(
                    &template_value(pointer, frame)
                        .as_ref()
                        .map(text_of)
                        .unwrap_or_default(),
                );
                rest = &rest[start + end + 1..];
            }
            result.push_str(rest);
            Value::String(result)
        }
        Value::Array(items) => Value::Array(items.iter().map(|item| expand(item, frame)).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, value)| (key.clone(), expand(value, frame)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn template_value(pointer: &str, frame: &Value) -> Option<Value> {
    if pointer == "pid" {
        return Some(json!(std::process::id()));
    }
    if pointer == "cwd" {
        return Some(json!(
            std::env::current_dir().expect("fake provider has a working directory")
        ));
    }
    frame.pointer(pointer).cloned()
}

fn fail(message: &str) -> ! {
    eprintln!("fake-codex: {message}");
    std::process::exit(3);
}
