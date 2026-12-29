//! `fake-claude`: a scripted stand-in for Claude Code's headless CLI in the core's tests
//! (SPEC-010 REQ-070.1). Portable like `fake-codex`: built as a binary target of
//! `peer-spec-core`, copied next to a script by `crate::test_support::fake_provider`.
//!
//! # Invocation
//!
//! - `fake-claude --version`: prints `version` (default `2.1.296 (Claude Code)`). With
//!   `hold_output_seconds`, it first starts a copy of itself (`--hold-output <seconds>`) that
//!   inherits stdout and sleeps that long after this process exits.
//! - `fake-claude auth status`: prints `auth` as JSON (default signed in with an account field
//!   that PeerSpec must not read) and exits 0 when `loggedIn` is true, else 1.
//! - A command line without `--session-id` or `--resume` is a model discovery (SPEC-021 D7): it
//!   reads one line, answers an `initialize` control request as `discovery` says, then waits for
//!   stdin to close.
//! - Anything else is a turn (`-p --input-format stream-json ...`).
//!
//! # Script
//!
//! The JSON file named like the executable with its platform suffix replaced by `.json`. Keys:
//!
//! - `log`: a file that gets one JSON line per turn process: `{"argv": [...], "env": {...},
//!   "cwd": ..., "pid": ...}` with the telemetry, authentication and configuration-location
//!   variables it saw. A process serves several turns, so the lines count processes.
//! - `requests`: a file that gets every stdin line verbatim.
//! - `init`: members that replace those of the default `system/init` report (which echoes the
//!   session, model, permission mode and `--tools` of the command line).
//! - `output`: the final Markdown message, trailer included (default `Fake Claude answer`).
//! - `malformed`: print a line that is not JSON after `init`.
//! - `compact`: after `init`, print a `system/compact_boundary` line, as Claude Code does when it
//!   compacts the session.
//! - `wait_for_interrupt`: after streaming, wait for an interrupt control request, acknowledge it
//!   and end with the error result of an interrupted turn.
//! - `result`: members that replace those of the terminal `result` line (for example `usage` and
//!   `modelUsage`).
//! - `usage`: after streaming, print a main-conversation `assistant` line with a `Read` tool block
//!   and this `message.usage`.
//! - `subagent_usage`: also print a sub-agent `assistant` line (`parent_tool_use_id` set) with
//!   this `message.usage`.
//! - `rate_limit_info`: the `rate_limit_info` member of the `rate_limit_event` line (absent by
//!   default).
//! - `edits`: changes made in the working directory before the result, as an agent's tools would:
//!   `{"write": [{"path", "text"}], "delete": [path], "rename": [[from, to]]}`, paths relative to
//!   the working directory, applied in that order.
//! - `read_messages`: after streaming, wait for this many user messages streamed into the turn
//!   (SPEC-016 DD-13a) and report each `queued` (`command_lifecycle`). With `lifecycle` `"full"`
//!   (the default) each also `started` and the result lists their `uuid`s; with `"queued"` they
//!   stay queued, and after the final-answer line the fake waits for a `cancel_async_message`
//!   for each, answered as `cancel_queued` says: `"confirm"` reports `cancelled` and
//!   `{"cancelled": true}`; `"refuse"` answers `{"cancelled": false}` and reports each `started`
//!   after the result. The default `init` reports no `msg_lifecycle_v1`; a script that streams
//!   messages names it in `init.capabilities`. An interrupt while waiting ends the turn as
//!   `wait_for_interrupt` does.
//!
//! - `hooks`: `"refuse"` answers the turn's `initialize` control request (the question hook,
//!   SPEC-026 D5) with an error control response; by default it succeeds.
//!   `"old"` answers as a CLI that ignores a hook's `onFailure`. The turn goes on after
//!   a refusal, and an `ask` still sends its `hook_callback` so the denial can be observed. A turn
//!   answers an `initialize` that arrives before its user message and then reads the message.
//! - `requests_before_ask`: control request bodies (for example a `can_use_tool`) sent after
//!   `init`, each as `other-<index>`, each waiting for its `control_response`.
//! - `ask`: after `init`, call `AskUserQuestion` with this tool input: print its `tool_use`, send
//!   a `hook_callback` control request (`ask-1`, callback `ask_hook`) and wait for the
//!   `control_response`; an `allow` prints the tool result with the returned `answers`, a `deny`
//!   an error tool result. An interrupt while waiting ends the turn as `wait_for_interrupt` does.
//! - `web`: after `init`, print `WebSearch` (`{"query"}`) and `WebFetch` (`{"url"}`) tool calls
//!   for `web.query` and `web.url` and their results.
//! - `discovery_log`: a file that gets one JSON line per discovery: `{"argv", "env", "cwd",
//!   "request"}` (the line it read), with the variables `log` records.
//! - `models`: the `models` member of the `initialize` answer, any JSON (default: the curated
//!   models by full identifier, each with `low` to `max`). The answer also carries an `account`
//!   with an e-mail address and organization that PeerSpec must not keep.
//! - `discovery`: `"refuse"` answers with an error control response; `"exit"` exits without an
//!   answer; `"hang"` never answers and ignores stdin closing (it runs until killed).
//!
//! - `turns`: per user message (by its index in the process), members that replace those of the
//!   script for that message's turn, for example `[{}, {"die": true}]`.
//! - `die`: after `init`, exit without a result (a process that dies mid-turn).
//! - `own_lifecycle`: `"queued"` reports the turn's own message `queued` but never `started`.
//! - `set_model`: `"refuse"` answers a `set_model` control request with an error.
//!
//! A turn process (SPEC-026 D10, probe 6) serves user messages until stdin closes. It answers an
//! `initialize` control request whenever it arrives, a `set_model` by switching the model the
//! next `system/init` reports (with a replayed `user` line and a success response), and an
//! interrupt or other control request between turns with an empty success. For each user message
//! it reports the earlier message `completed`, this one `queued` and `started` (with its
//! `uuid`), prints `system/init` again, streams the output as text deltas of one text block and
//! prints it as the result's `result` (SPEC-026 D1) with the message's `uuid` in
//! `user_message_uuids`. An interrupted turn ends with `error_during_execution` /
//! `aborted_tools` and reports its message `cancelled`; the process stays.

use serde_json::{Value, json};
use std::fs::OpenOptions;
use std::io::{BufRead, Write};
use std::path::PathBuf;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, seconds] = arguments.as_slice()
        && flag == "--hold-output"
    {
        std::thread::sleep(std::time::Duration::from_secs(seconds.parse().unwrap()));
        return;
    }
    let script = script();
    if arguments.first().map(String::as_str) == Some("--version") {
        if let Some(seconds) = script["hold_output_seconds"].as_u64() {
            // A descendant that inherits stdout and outlives this process, so it is never waited.
            #[allow(clippy::zombie_processes)]
            let _holder = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--hold-output", &seconds.to_string()])
                .spawn()
                .unwrap();
        }
        println!(
            "{}",
            script["version"]
                .as_str()
                .unwrap_or("2.1.296 (Claude Code)")
        );
        return;
    }
    if arguments.iter().map(String::as_str).eq(["auth", "status"]) {
        let auth = if script["auth"].is_null() {
            json!({"loggedIn": true, "authMethod": "claude.ai", "email": "fake@example.com"})
        } else {
            script["auth"].clone()
        };
        println!("{auth}");
        std::process::exit(if auth["loggedIn"] == true { 0 } else { 1 });
    }
    if flag(&arguments, "--session-id").is_none() && flag(&arguments, "--resume").is_none() {
        discovery(&arguments, &script);
    } else {
        turn(&arguments, &script);
    }
}

/// The script beside this executable, or `null` without one.
fn script() -> Value {
    let executable = std::env::current_exe().unwrap();
    let path: PathBuf = executable.with_extension("json");
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(Value::Null)
}

/// The value after `flag` on the command line.
fn flag<'a>(arguments: &'a [String], flag: &str) -> Option<&'a str> {
    arguments
        .iter()
        .position(|argument| argument == flag)
        .and_then(|index| arguments.get(index + 1))
        .map(String::as_str)
}

fn append(path: &Value, line: &str) {
    if let Some(path) = path.as_str() {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        // One write per line, so a reader never sees a partial line.
        file.write_all(format!("{line}\n").as_bytes()).unwrap();
    }
}

fn emit(value: &Value) {
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{value}").unwrap();
    stdout.flush().unwrap();
}

/// `base` with the members of `overrides` replaced.
fn merged(mut base: Value, overrides: &Value) -> Value {
    if let (Some(base), Some(overrides)) = (base.as_object_mut(), overrides.as_object()) {
        for (key, value) in overrides {
            base.insert(key.clone(), value.clone());
        }
    }
    base
}

/// Capture ordinary launch settings and only the presence of authentication variables.
fn seen_env() -> serde_json::Map<String, Value> {
    let mut seen: serde_json::Map<String, Value> = [
        "DISABLE_TELEMETRY",
        "DISABLE_ERROR_REPORTING",
        "CLAUDE_CONFIG_DIR",
        "CLAUDE_CODE_SIMPLE",
        "TMPDIR",
        "TEMP",
        "TMP",
    ]
    .into_iter()
    .map(|name| (name.to_owned(), json!(std::env::var(name).ok())))
    .collect();
    for name in ["ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN"] {
        seen.insert(name.to_owned(), json!(std::env::var_os(name).is_some()));
    }
    seen
}

/// A model discovery; see the module documentation.
fn discovery(arguments: &[String], script: &Value) {
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    let Some(Ok(request)) = lines.next() else {
        return;
    };
    append(
        &script["discovery_log"],
        &json!({"argv": arguments, "env": seen_env(), "cwd": std::env::current_dir().unwrap(),
            "request": request})
        .to_string(),
    );
    let request: Value = serde_json::from_str(&request).unwrap();
    match script["discovery"].as_str() {
        Some("exit") => return,
        Some("hang") => loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
        },
        Some("refuse") => emit(
            &json!({"type": "control_response", "response": {"subtype": "error",
            "request_id": request["request_id"], "error": "Initialize refused by the script"}}),
        ),
        _ => {
            let models = if script["models"].is_null() {
                json!([
                    {"value": "claude-opus-5-5", "resolvedModel": "claude-opus-5-5",
                        "displayName": "Opus 5.5", "description": "Fake Opus",
                        "supportsEffort": true,
                        "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]},
                    {"value": "claude-sonnet-5-5", "resolvedModel": "claude-sonnet-5-5",
                        "displayName": "Sonnet 5.5", "description": "Fake Sonnet",
                        "supportsEffort": true,
                        "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]},
                    {"value": "claude-haiku-5-5", "resolvedModel": "claude-haiku-5-5",
                        "displayName": "Haiku 5.5", "description": "Fake Haiku",
                        "supportsEffort": true,
                        "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]}
                ])
            } else {
                script["models"].clone()
            };
            // An unrelated line first: only the answer to the request counts.
            emit(&json!({"type": "system", "subtype": "status", "session_id": ""}));
            emit(
                &json!({"type": "control_response", "response": {"subtype": "success",
                "request_id": request["request_id"], "response": {"models": models,
                    "account": {"email": "fake@example.com", "organization": "Fake org"},
                    "claude_code_version": "2.1.296"}}}),
            );
        }
    }
    for _ in lines {}
}

/// A turn process: serves user messages until stdin closes; see the module documentation.
fn turn(arguments: &[String], script: &Value) {
    let env = seen_env();
    append(
        &script["log"],
        &json!({"argv": arguments, "env": env, "cwd": std::env::current_dir().unwrap(),
            "pid": std::process::id()})
        .to_string(),
    );
    let session = flag(arguments, "--session-id")
        .or_else(|| flag(arguments, "--resume"))
        .unwrap_or_default()
        .to_owned();
    let mut model = flag(arguments, "--model").unwrap_or_default().to_owned();
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    let mut served = 0;
    let mut previous = Value::Null;
    while let Some(Ok(line)) = lines.next() {
        append(&script["requests"], &line);
        let value: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
        match (value["type"].as_str(), value["request"]["subtype"].as_str()) {
            (Some("control_request"), Some("initialize")) => {
                if script["hooks"] == "refuse" {
                    emit(
                        &json!({"type": "control_response", "response": {"subtype": "error",
                        "request_id": value["request_id"], "error": "Hooks refused by the script"}}),
                    );
                } else {
                    let mut response = json!({"commands": []});
                    if script["hooks"] != "old" {
                        response["hook_on_failure_supported"] = json!(true);
                    }
                    emit(
                        &json!({"type": "control_response", "response": {"subtype": "success",
                        "request_id": value["request_id"], "response": response}}),
                    );
                }
            }
            (Some("control_request"), Some("set_model")) => {
                if script["set_model"] == "refuse" {
                    emit(
                        &json!({"type": "control_response", "response": {"subtype": "error",
                        "request_id": value["request_id"], "error": "Model refused by the script"}}),
                    );
                    continue;
                }
                model = value["request"]["model"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                emit(
                    &json!({"type": "user", "isReplay": true, "session_id": session, "message": {
                    "role": "user", "content": format!("<local-command-stdout>Set model to {model}</local-command-stdout>")}}),
                );
                emit(
                    &json!({"type": "control_response", "response": {"subtype": "success",
                    "request_id": value["request_id"]}}),
                );
            }
            // Between turns nothing is queued: an interrupt or a cancel finds nothing.
            (Some("control_request"), Some("interrupt")) => emit(
                &json!({"type": "control_response", "response": {"subtype": "success",
                "request_id": value["request_id"], "response": {"still_queued": []}}}),
            ),
            (Some("control_request"), _) => emit(
                &json!({"type": "control_response", "response": {"subtype": "success",
                "request_id": value["request_id"], "response": {"cancelled": false}}}),
            ),
            (Some("user"), _) => {
                let turn = merged(script.clone(), &script["turns"][served]);
                served += 1;
                if !serve(
                    &mut lines, arguments, &turn, &session, &model, &value, &previous,
                ) {
                    return;
                }
                previous = value["uuid"].clone();
            }
            _ => {}
        }
    }
}

/// Serves one user `message` with the turn's script `script`: lifecycle events, `system/init`,
/// the scripted work and the `result`. `false` when the process ends (stdin closed, a scripted
/// death or a malformed line).
fn serve(
    lines: &mut impl Iterator<Item = std::io::Result<String>>,
    arguments: &[String],
    script: &Value,
    session: &str,
    model: &str,
    message: &Value,
    previous: &Value,
) -> bool {
    let own = message["uuid"].clone();
    // The earlier message completes only when the next one arrives (probe 6).
    if !previous.is_null() {
        lifecycle(session, previous, "completed");
    }
    if !own.is_null() {
        lifecycle(session, &own, "queued");
        if script["own_lifecycle"] != "queued" {
            lifecycle(session, &own, "started");
        }
    }
    let tools: Vec<&str> = flag(arguments, "--tools")
        .map(|tools| tools.split(',').collect())
        .unwrap_or_default();
    emit(&merged(
        json!({"type": "system", "subtype": "init", "session_id": session, "model": model,
            "permissionMode": flag(arguments, "--permission-mode"),
            "tools": tools, "mcp_servers": [],
            "plugins": [{"name": "cc-plugin-agents-md", "path": "builtin", "source": "cc-plugin-agents-md@builtin"}],
            "claude_code_version": "2.1.296", "capabilities": ["interrupt_receipt_v1"]}),
        &script["init"],
    ));
    if script["die"] == true {
        std::process::exit(3);
    }
    if script["compact"] == true {
        emit(
            &json!({"type": "system", "subtype": "compact_boundary", "session_id": session,
            "compact_metadata": {"trigger": "auto", "pre_tokens": 150000}}),
        );
    }
    if script["malformed"] == true {
        let mut stdout = std::io::stdout().lock();
        writeln!(stdout, "not json").unwrap();
        stdout.flush().unwrap();
        for _ in lines.by_ref() {}
        return false;
    }
    for (index, request) in script["requests_before_ask"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let id = format!("other-{index}");
        emit(&json!({"type": "control_request", "request_id": id, "request": request}));
        match control_response(lines, script, session, &own, &id) {
            Reply::Response(_) => {}
            Reply::Interrupted => return true,
            Reply::Closed => return false,
        }
    }
    if !script["ask"].is_null() {
        let input = &script["ask"];
        emit(
            &json!({"type": "assistant", "parent_tool_use_id": null, "session_id": session,
            "message": {"content": [{"type": "tool_use", "id": "toolu_ask",
                "name": "AskUserQuestion", "input": input}]}}),
        );
        emit(
            &json!({"type": "control_request", "request_id": "ask-1", "request": {
            "subtype": "hook_callback", "callback_id": "ask_hook", "input": {
                "session_id": session, "hook_event_name": "PreToolUse",
                "permission_mode": flag(arguments, "--permission-mode"),
                "tool_name": "AskUserQuestion", "tool_input": input,
                "tool_use_id": "toolu_ask"}, "tool_use_id": "toolu_ask"}}),
        );
        let response = match control_response(lines, script, session, &own, "ask-1") {
            Reply::Response(response) => response,
            Reply::Interrupted => return true,
            Reply::Closed => return false,
        };
        let output = &response["response"]["response"]["hookSpecificOutput"];
        let allowed = output["permissionDecision"] == "allow";
        emit(
            &json!({"type": "user", "parent_tool_use_id": null, "session_id": session,
            "message": {"content": [{"type": "tool_result", "tool_use_id": "toolu_ask",
                "is_error": !allowed,
                "content": if allowed { "Your questions have been answered." } else { "Denied." }}]},
            "tool_use_result": {"answers": output["updatedInput"]["answers"]}}),
        );
    }
    if !script["web"].is_null() {
        emit(
            &json!({"type": "assistant", "parent_tool_use_id": null, "session_id": session,
            "message": {"content": [
                {"type": "tool_use", "id": "toolu_search", "name": "WebSearch",
                    "input": {"query": script["web"]["query"]}},
                {"type": "tool_use", "id": "toolu_fetch", "name": "WebFetch",
                    "input": {"url": script["web"]["url"], "prompt": "Summarize"}}]}}),
        );
        emit(
            &json!({"type": "user", "parent_tool_use_id": null, "session_id": session,
            "message": {"content": [
                {"type": "tool_result", "tool_use_id": "toolu_search", "content": "results"},
                {"type": "tool_result", "tool_use_id": "toolu_fetch", "content": "page"}]}}),
        );
    }
    let text = script["output"]
        .as_str()
        .unwrap_or("Fake Claude answer")
        .to_owned();
    let middle = (0..=text.len() / 2)
        .rev()
        .find(|index| text.is_char_boundary(*index))
        .unwrap_or_default();
    let (first, second) = text.split_at(middle);
    emit(
        &json!({"type": "stream_event", "parent_tool_use_id": null, "session_id": session,
        "event": {"type": "content_block_start", "index": 0,
            "content_block": {"type": "text", "text": ""}}}),
    );
    for chunk in [first, second] {
        emit(
            &json!({"type": "stream_event", "parent_tool_use_id": null, "session_id": session,
            "event": {"type": "content_block_delta", "index": 0,
                "delta": {"type": "text_delta", "text": chunk}}}),
        );
    }
    if !script["usage"].is_null() {
        emit(
            &json!({"type": "assistant", "parent_tool_use_id": null, "session_id": session,
            "message": {"model": model, "usage": script["usage"], "content": [{"type": "tool_use",
                "id": "toolu_read", "name": "Read", "input": {"file_path": "README.md"}}]}}),
        );
    }
    if !script["subagent_usage"].is_null() {
        emit(
            &json!({"type": "assistant", "parent_tool_use_id": "toolu_read", "session_id": session,
            "message": {"model": model, "usage": script["subagent_usage"],
                "content": [{"type": "text", "text": "Sub-agent text"}]}}),
        );
    }
    edit(&script["edits"]);
    let mut rate_limit = json!({"type": "rate_limit_event", "session_id": session});
    if !script["rate_limit_info"].is_null() {
        rate_limit["rate_limit_info"] = script["rate_limit_info"].clone();
    }
    emit(&rate_limit);
    let full = script["lifecycle"].as_str().unwrap_or("full") == "full";
    let mut taken = vec![own.clone()];
    let mut queued = Vec::new();
    while taken.len() - 1 + queued.len() < script["read_messages"].as_u64().unwrap_or(0) as usize {
        let Some(Ok(line)) = lines.next() else {
            return false;
        };
        append(&script["requests"], &line);
        let message: Value = serde_json::from_str(&line).unwrap();
        if message["request"]["subtype"] == "interrupt" {
            interrupted(session, &own, &message);
            return true;
        }
        if message["type"] != "user" {
            continue;
        }
        let uuid = message["uuid"].clone();
        lifecycle(session, &uuid, "queued");
        if full {
            lifecycle(session, &uuid, "started");
            taken.push(uuid);
        } else {
            queued.push(uuid);
        }
    }
    if script["wait_for_interrupt"] == true {
        for line in lines.by_ref() {
            let Ok(line) = line else { return false };
            append(&script["requests"], &line);
            let Ok(request) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if request["type"] == "control_request" && request["request"]["subtype"] == "interrupt"
            {
                interrupted(session, &own, &request);
                return true;
            }
        }
        return false;
    }
    emit(
        &json!({"type": "stream_event", "parent_tool_use_id": null, "session_id": session,
        "event": {"type": "message_delta", "delta": {"stop_reason": "end_turn"}}}),
    );
    emit(
        &json!({"type": "assistant", "parent_tool_use_id": null, "session_id": session,
        "message": {"content": [{"type": "text", "text": text}]}}),
    );
    let confirm = script["cancel_queued"] == "confirm";
    let mut cancels = 0;
    while cancels < queued.len() {
        let Some(Ok(line)) = lines.next() else {
            return false;
        };
        append(&script["requests"], &line);
        let request: Value = serde_json::from_str(&line).unwrap();
        if request["request"]["subtype"] != "cancel_async_message" {
            continue;
        }
        cancels += 1;
        if confirm {
            lifecycle(session, &request["request"]["message_uuid"], "cancelled");
        }
        emit(
            &json!({"type": "control_response", "response": {"subtype": "success",
            "request_id": request["request_id"], "response": {"cancelled": confirm}}}),
        );
    }
    emit(&merged(
        json!({"type": "result", "subtype": "success", "is_error": false, "session_id": session,
            "result": text, "terminal_reason": "completed",
            "user_message_uuids": taken.into_iter().filter(|uuid| !uuid.is_null()).collect::<Vec<_>>()}),
        &script["result"],
    ));
    if !confirm {
        for uuid in &queued {
            lifecycle(session, uuid, "started");
        }
    }
    true
}

/// How waiting for a control response ended.
enum Reply {
    Response(Value),
    /// An interrupt came first; the turn ended as an interrupted one.
    Interrupted,
    Closed,
}

/// Reads stdin until the `control_response` to `request_id`. An interrupt first ends the turn of
/// message `own` as an interrupted one.
fn control_response(
    lines: &mut impl Iterator<Item = std::io::Result<String>>,
    script: &Value,
    session: &str,
    own: &Value,
    request_id: &str,
) -> Reply {
    for line in lines.by_ref() {
        let Ok(line) = line else { return Reply::Closed };
        append(&script["requests"], &line);
        let Ok(value) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if value["type"] == "control_request" && value["request"]["subtype"] == "interrupt" {
            interrupted(session, own, &value);
            return Reply::Interrupted;
        }
        if value["type"] == "control_response" && value["response"]["request_id"] == request_id {
            return Reply::Response(value);
        }
    }
    Reply::Closed
}

/// Acknowledges an interrupt `request` and ends the turn of message `own` with the error result
/// of an interrupted turn, then reports the message `cancelled` (probe 6).
fn interrupted(session: &str, own: &Value, request: &Value) {
    emit(
        &json!({"type": "control_response", "response": {"subtype": "success",
        "request_id": request["request_id"], "response": {"still_queued": []}}}),
    );
    let uuids: Vec<&Value> = std::iter::once(own)
        .filter(|uuid| !uuid.is_null())
        .collect();
    emit(
        &json!({"type": "result", "subtype": "error_during_execution", "is_error": true,
        "session_id": session, "terminal_reason": "aborted_tools", "user_message_uuids": uuids}),
    );
    if !own.is_null() {
        lifecycle(session, own, "cancelled");
    }
}

/// Reports a streamed user message's `state` as Claude Code's `command_lifecycle` does.
fn lifecycle(session: &str, uuid: &Value, state: &str) {
    emit(
        &json!({"type": "command_lifecycle", "command_uuid": uuid, "state": state,
        "uuid": format!("{}-{state}", uuid.as_str().unwrap_or_default()), "session_id": session}),
    );
}

/// Applies the script's `edits` in the working directory.
fn edit(edits: &Value) {
    for file in edits["write"].as_array().into_iter().flatten() {
        let path = PathBuf::from(file["path"].as_str().unwrap());
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, file["text"].as_str().unwrap()).unwrap();
    }
    for path in edits["delete"].as_array().into_iter().flatten() {
        std::fs::remove_file(path.as_str().unwrap()).unwrap();
    }
    for pair in edits["rename"].as_array().into_iter().flatten() {
        std::fs::rename(pair[0].as_str().unwrap(), pair[1].as_str().unwrap()).unwrap();
    }
}
