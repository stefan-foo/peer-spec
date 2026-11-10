//! `fake-plugin`: a scripted stand-in for an extension's program in the core's tests (SPEC-031
//! §2). Built as a binary target of `peer-spec-core` like `fake-codex`; a test copies it into an
//! extension package and writes its script next to the installed copy.
//!
//! # Invocation
//!
//! `fake-plugin request`: reads the request from stdin (unless `skip_stdin`), then answers as the
//! script says. Any other command line exits with status 2.
//!
//! # Script
//!
//! The JSON file named like the executable with its platform suffix replaced by `.json`. Keys:
//!
//! - `log`: a file that gets one JSON line per request: `{"argv", "cwd", "env", "request"}`, with
//!   every environment variable the program saw and the parsed request.
//! - `answers`: an object from method to the JSON object printed as the answer.
//! - `by_source`: `[{"contains": "<text>", "answer": <json>}]`; the first entry whose text the
//!   request's `document.source` contains gives the answer, before `answers` and `answer`.
//! - `answer`: the answer for any other method (default `{"result": {"problems": []}}`).
//! - `raw`: text printed instead of an answer.
//! - `stdout_bytes`: print this many `x` bytes instead of an answer.
//! - `stderr`: text written to stderr.
//! - `sleep_seconds`: wait this long before answering.
//! - `exit_code`: the exit status (default 0).
//! - `skip_stdin`: exit without reading the request.
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    if arguments.get(1).map(String::as_str) == Some("session-child") {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
    if arguments.get(1).map(String::as_str) == Some("serve") {
        return session();
    }
    if arguments.get(1).map(String::as_str) != Some("request") || arguments.len() != 2 {
        std::process::exit(2);
    }
    let script = script();
    let request = if script["skip_stdin"].as_bool() == Some(true) {
        Value::Null
    } else {
        let mut input = Vec::new();
        std::io::stdin().read_to_end(&mut input).unwrap();
        serde_json::from_slice(&input).unwrap_or(Value::Null)
    };
    if let Some(log) = script["log"].as_str() {
        let line = json!({
            "argv": arguments,
            "cwd": std::env::current_dir().unwrap(),
            "env": std::env::vars()
                .map(|(name, value)| (name, Value::String(value)))
                .collect::<serde_json::Map<String, Value>>(),
            "request": request,
        });
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .unwrap();
        writeln!(file, "{line}").unwrap();
    }
    if let Some(seconds) = script["sleep_seconds"].as_f64() {
        std::thread::sleep(std::time::Duration::from_secs_f64(seconds));
    }
    if let Some(text) = script["stderr"].as_str() {
        eprint!("{text}");
    }
    let mut stdout = std::io::stdout().lock();
    if let Some(count) = script["stdout_bytes"].as_u64() {
        let chunk = vec![b'x'; 64 * 1024];
        let mut left = count as usize;
        while left > 0 {
            let size = left.min(chunk.len());
            if stdout.write_all(&chunk[..size]).is_err() {
                break;
            }
            left -= size;
        }
    } else if let Some(text) = script["raw"].as_str() {
        stdout.write_all(text.as_bytes()).unwrap();
    } else {
        let method = request["method"].as_str().unwrap_or_default();
        let source = request["document"]["source"].as_str().unwrap_or_default();
        let by_source = script["by_source"].as_array().and_then(|entries| {
            entries.iter().find(|entry| {
                entry["contains"]
                    .as_str()
                    .is_some_and(|text| source.contains(text))
            })
        });
        let answer = match by_source
            .map(|entry| &entry["answer"])
            .unwrap_or(&script["answers"][method])
        {
            Value::Null => match &script["answer"] {
                Value::Null => json!({"result": {"problems": []}}),
                answer => answer.clone(),
            },
            answer => answer.clone(),
        };
        writeln!(stdout, "{answer}").unwrap();
    }
    stdout.flush().unwrap();
    std::process::exit(script["exit_code"].as_i64().unwrap_or(0) as i32);
}

/// Exercises real contained descendants and correlated replies, independently of the core's
/// session implementation. A child deliberately outlives its creating request.
fn session() {
    println!("{}", json!({"id":"ready","answer":{"result":{"ready":1}}}));
    std::io::stdout().flush().unwrap();
    for line in std::io::stdin().lock().lines() {
        let frame: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let request = &frame["request"];
        let method = request["method"].as_str().unwrap();
        if method == "end" {
            return;
        }
        let child = if method == "child" {
            Some(
                std::process::Command::new(std::env::current_exe().unwrap())
                    .arg("session-child")
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                    .unwrap()
                    .id(),
            )
        } else {
            None
        };
        if let Some(ms) = request["params"]["wait_ms"].as_u64() {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
        let id = if method == "mismatch" {
            json!("wrong-request")
        } else {
            frame["id"].clone()
        };
        let answer = json!({"result":{"pid":std::process::id(),"child":child,"request":request,
            "host_session":std::env::var("PEER_SPEC_HOST_SESSION").ok()}});
        println!("{}", json!({"id":id,"answer":answer}));
        std::io::stdout().flush().unwrap();
    }
}

/// The script next to the executable, or `null` when there is none.
fn script() -> Value {
    let executable = std::env::current_exe().unwrap();
    std::fs::read(executable.with_extension("json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(Value::Null)
}
