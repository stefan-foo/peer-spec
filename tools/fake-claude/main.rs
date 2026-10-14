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
//!   that Peer Spec must not read) and exits 0 when `loggedIn` is true, else 1.
//! - Anything else is a turn (`-p --input-format stream-json ...`).
//!
//! # Script
//!
//! The JSON file named like the executable with its platform suffix replaced by `.json`. Keys:
//!
//! - `log`: a file that gets one JSON line per turn: `{"argv": [...], "env": {...}, "cwd": ...}`
//!   with the telemetry, authentication and configuration-location variables it saw.
//! - `requests`: a file that gets every stdin line verbatim.
//! - `init`: members that replace those of the default `system/init` report (which echoes the
//!   session, model, permission mode and `--tools` of the command line).
//! - `output`: the structured output (default an answer with `proposal: null`).
//! - `malformed`: print a line that is not JSON after `init`.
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
//! A turn reads one user message, prints `system/init`, streams the output as partial JSON of
//! the structured-output tool, prints the result, then waits for stdin to close.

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
    turn(&arguments, &script);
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
        writeln!(file, "{line}").unwrap();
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

fn turn(arguments: &[String], script: &Value) {
    let env: serde_json::Map<String, Value> = [
        "DISABLE_TELEMETRY",
        "DISABLE_ERROR_REPORTING",
        "ANTHROPIC_API_KEY",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "CLAUDE_CONFIG_DIR",
        "CLAUDE_CODE_SIMPLE",
        "TMPDIR",
        "TEMP",
        "TMP",
    ]
    .iter()
    .map(|name| ((*name).to_owned(), json!(std::env::var(name).ok())))
    .collect();
    append(
        &script["log"],
        &json!({"argv": arguments, "env": env, "cwd": std::env::current_dir().unwrap()})
            .to_string(),
    );
    let session = flag(arguments, "--session-id")
        .or_else(|| flag(arguments, "--resume"))
        .unwrap_or_default()
        .to_owned();
    let model = flag(arguments, "--model").unwrap_or_default().to_owned();
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    let Some(Ok(message)) = lines.next() else {
        return;
    };
    append(&script["requests"], &message);
    let mut tools: Vec<&str> = flag(arguments, "--tools")
        .map(|tools| tools.split(',').collect())
        .unwrap_or_default();
    tools.push("StructuredOutput");
    emit(&merged(
        json!({"type": "system", "subtype": "init", "session_id": session, "model": model,
            "permissionMode": flag(arguments, "--permission-mode"),
            "tools": tools, "mcp_servers": [],
            "plugins": [{"name": "cc-plugin-agents-md", "path": "builtin", "source": "cc-plugin-agents-md@builtin"}],
            "claude_code_version": "2.1.296", "capabilities": ["interrupt_receipt_v1"]}),
        &script["init"],
    ));
    if script["malformed"] == true {
        let mut stdout = std::io::stdout().lock();
        writeln!(stdout, "not json").unwrap();
        stdout.flush().unwrap();
        for _ in lines.by_ref() {}
        return;
    }
    let output = if script["output"].is_null() {
        json!({"answer": "Fake Claude answer", "proposal": null})
    } else {
        script["output"].clone()
    };
    let text = output.to_string();
    let (first, second) = text.split_at(text.len() / 2);
    emit(
        &json!({"type": "stream_event", "parent_tool_use_id": null, "session_id": session,
        "event": {"type": "content_block_start", "index": 0,
            "content_block": {"type": "tool_use", "id": "toolu_fake", "name": "StructuredOutput", "input": {}}}}),
    );
    for chunk in [first, second] {
        emit(
            &json!({"type": "stream_event", "parent_tool_use_id": null, "session_id": session,
            "event": {"type": "content_block_delta", "index": 0,
                "delta": {"type": "input_json_delta", "partial_json": chunk}}}),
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
    let mut taken = Vec::new();
    let mut queued = Vec::new();
    while taken.len() + queued.len() < script["read_messages"].as_u64().unwrap_or(0) as usize {
        let Some(Ok(line)) = lines.next() else { return };
        append(&script["requests"], &line);
        let message: Value = serde_json::from_str(&line).unwrap();
        if message["request"]["subtype"] == "interrupt" {
            interrupted(&session, &message);
            return;
        }
        if message["type"] != "user" {
            continue;
        }
        let uuid = message["uuid"].clone();
        lifecycle(&session, &uuid, "queued");
        if full {
            lifecycle(&session, &uuid, "started");
            taken.push(uuid);
        } else {
            queued.push(uuid);
        }
    }
    if script["wait_for_interrupt"] == true {
        for line in lines.by_ref() {
            let Ok(line) = line else { return };
            append(&script["requests"], &line);
            let Ok(request) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if request["type"] == "control_request" && request["request"]["subtype"] == "interrupt"
            {
                interrupted(&session, &request);
                break;
            }
        }
    } else {
        emit(
            &json!({"type": "assistant", "parent_tool_use_id": null, "session_id": session,
            "message": {"content": [{"type": "tool_use", "name": "StructuredOutput", "input": output}]}}),
        );
        let confirm = script["cancel_queued"] == "confirm";
        let mut cancels = 0;
        while cancels < queued.len() {
            let Some(Ok(line)) = lines.next() else { return };
            append(&script["requests"], &line);
            let request: Value = serde_json::from_str(&line).unwrap();
            if request["request"]["subtype"] != "cancel_async_message" {
                continue;
            }
            cancels += 1;
            if confirm {
                lifecycle(&session, &request["request"]["message_uuid"], "cancelled");
            }
            emit(
                &json!({"type": "control_response", "response": {"subtype": "success",
                "request_id": request["request_id"], "response": {"cancelled": confirm}}}),
            );
        }
        emit(&merged(
            json!({"type": "result", "subtype": "success", "is_error": false, "session_id": session,
                "structured_output": output, "result": text, "terminal_reason": "completed",
                "user_message_uuids": taken}),
            &script["result"],
        ));
        if !confirm {
            for uuid in &queued {
                lifecycle(&session, uuid, "started");
            }
        }
    }
    for line in lines {
        let Ok(line) = line else { return };
        append(&script["requests"], &line);
    }
}

/// Acknowledges an interrupt `request` and ends with the error result of an interrupted turn.
fn interrupted(session: &str, request: &Value) {
    emit(
        &json!({"type": "control_response", "response": {"subtype": "success",
        "request_id": request["request_id"], "response": {"still_queued": []}}}),
    );
    emit(
        &json!({"type": "result", "subtype": "error_during_execution", "is_error": true,
        "session_id": session, "terminal_reason": "aborted_streaming"}),
    );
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
