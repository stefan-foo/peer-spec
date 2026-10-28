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
//! - `requests`: a file that gets every received line verbatim.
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
//!   `{"exists": "<path>"}`, which holds once that file exists (a state an earlier step `touch`ed).
//! - `default`: steps for an unmatched request (default `[{"respond": {}}]`). Unmatched
//!   notifications and replies are ignored.
//! - `eof`: steps run when stdin closes (default: exit 0).
//!
//! Steps: `{"respond": <result>}`, `{"error": <error>}`, `{"emit": <frame>}`, `{"sleep_ms": n}`,
//! `{"wait_file": "<path>"}`, `{"touch": "<path>"}`, `{"write": {"path": ..., "contents": ...}}` (creating the file's folders),
//! `{"delete": "<file or folder>"}`, `{"rename": {"from": ..., "to": ...}}` (creating the target's folders),
//! `{"read": true}` (consume one line, recorded in `requests`; with `{"read": "frame"}` the line
//! becomes the frame of the following steps), `{"exit": code}`,
//! `{"hold_stdout": {"seconds": n, "pid_file": "<path>"}}` (start a descendant that inherits
//! stdout and stderr and sleeps; its PID is written to `pid_file` when given) and
//! `{"stall": true}` (sleep forever; in `start`, before any `read`, the fake never reads stdin).
//! Once the fake reads stdin, `sleep_ms`, `wait_file` and `stall` exit when stdin closes. On Unix,
//! `{"respond_signal_mask": true}` answers with whether SIGCHLD and SIGUSR1 are blocked.
//!
//! Templates: in `respond`, `error`, `emit`, `write`, `delete`, `rename` and `touch`, a string that is exactly
//! `${<pointer>}` becomes the JSON value at that pointer of the frame being handled (`${/id}` is its
//! id); `${<pointer>}` inside a longer string is replaced by the value's text. `${cwd}` names the
//! fake's working directory for provider-neutral workspace editing fixtures.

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
    fail("a rule condition needs equals, contains, absent or exists")
}

struct Server {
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
        if let Some(path) = &self.requests {
            let newline = if line.ends_with('\n') { "" } else { "\n" };
            append(path, &format!("{line}{newline}"));
        }
        if let Ok(frame) = serde_json::from_str::<Value>(line)
            && let (Some(_), Some(method)) = (frame.get("id"), frame["method"].as_str())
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
            "stall" => self.idle(None),
            _ => fail(&format!("unknown step {action}")),
        }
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
