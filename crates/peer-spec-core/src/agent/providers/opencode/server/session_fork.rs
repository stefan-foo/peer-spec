//! Copies an OpenCode 1.x session up to an earlier answer, for the first turn of a forked
//! discussion. The ACP connection a turn uses can only copy a whole session, so a short-lived
//! `opencode serve` of the same program, on this computer and with a password of its own, makes
//! the copy; the turn then loads it like any session. The original is unchanged.
use super::http::{Http, Method};
use super::{launch::USERNAME, startup_reply};
use crate::agent::unavailable;
use crate::{Cancellation, WorkbenchError, platform};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const START_LIMIT: Duration = Duration::from_secs(20);

/// The copy of `session_id` that ends with the answer of `run_id`, made by the server `command`
/// starts with `password`; the turn of one of `later_runs`, read after the session's messages, ends
/// that answer's.
///
/// Errors: cancellation; the server did not start or refused; no message of the session, or more
/// than one, names the run; the session went on while it was copied whole.
pub(in crate::agent::providers::opencode) fn copy(
    mut command: Command,
    password: &str,
    session_id: &str,
    run_id: &str,
    later_runs: impl FnOnce() -> Result<HashSet<String>, WorkbenchError> + Send,
    cancellation: &Cancellation,
) -> Result<String, WorkbenchError> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut tree = platform::ProcessTree::spawn(&mut command)?;
    let copied = (|| {
        let output = tree
            .child_mut()
            .stdout
            .take()
            .ok_or_else(|| unavailable("OpenCode's server has no output."))?;
        let (sender, receiver) = mpsc::channel();
        // Reads until the server ends, so its output never fills the pipe.
        std::thread::Builder::new()
            .name("peer-opencode-fork".into())
            .spawn(move || {
                for line in BufReader::new(output).lines().map_while(Result::ok) {
                    if let Some(origin) = listening(&line) {
                        let _ = sender.send(origin.to_owned());
                    }
                }
            })?;
        let origin = startup_reply(&receiver, Instant::now() + START_LIMIT, cancellation)?;
        let http = Http::new(&origin, USERNAME, password)?;
        std::thread::scope(|scope| {
            let copy = scope.spawn(|| copy_until(&http, session_id, run_id, later_runs));
            while !copy.is_finished() {
                if cancellation.is_cancelled() {
                    // Ends the request the copy waits for.
                    tree.kill();
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            copy.join()
                .unwrap_or_else(|_| Err(unavailable("The copy of OpenCode's session failed.")))
        })
    })();
    tree.kill();
    let _ = tree.child_mut().wait();
    copied
}

fn copy_until(
    http: &Http,
    session_id: &str,
    run_id: &str,
    later_runs: impl FnOnce() -> Result<HashSet<String>, WorkbenchError>,
) -> Result<String, WorkbenchError> {
    let messages = messages(http, session_id)?;
    let until = cut(&messages, run_id, &later_runs()?)
        .ok_or_else(|| unavailable("OpenCode's session does not have this answer."))?;
    let whole = until.is_none();
    let body = until.map_or_else(|| json!({}), |message| json!({"messageID":message}));
    let copy = http.post(&format!("/session/{session_id}/fork"), &body, "the fork")?;
    let copy = copy["id"]
        .as_str()
        .filter(|id| *id != session_id)
        .ok_or_else(|| unavailable("OpenCode did not name the forked session."))?;
    let length = |messages: &Value| messages.as_array().map(Vec::len);
    if whole && length(&self::messages(http, copy)?) != length(&messages) {
        return Err(unavailable(
            "OpenCode's session went on while it was copied.",
        ));
    }
    Ok(copy.to_owned())
}

fn messages(http: &Http, session_id: &str) -> Result<Value, WorkbenchError> {
    http.request(
        Method::Get,
        &format!("/session/{session_id}/message"),
        &[],
        None,
    )?
    .into_success("the session's messages")
}

/// The address in the line OpenCode prints once it serves.
fn listening(line: &str) -> Option<&str> {
    line.split_once("listening on ")?
        .1
        .split_whitespace()
        .next()
}

/// The message a copy that ends with the answer of `run_id` stops before: the first one of a later
/// run, `Some(None)` when there is none. `None` when the run's own message is not found once.
fn cut(messages: &Value, run_id: &str, later_runs: &HashSet<String>) -> Option<Option<String>> {
    let asked: Vec<(&str, String)> = messages
        .as_array()?
        .iter()
        .filter(|message| message["info"]["role"] == "user")
        .filter_map(|message| {
            Some((
                message["info"]["id"].as_str()?,
                message["parts"].to_string(),
            ))
        })
        .collect();
    let mut own = asked
        .iter()
        .enumerate()
        .filter(|(_, (_, text))| text.contains(run_id));
    let (index, _) = own.next()?;
    if own.next().is_some() {
        return None;
    }
    Some(
        asked[index + 1..]
            .iter()
            .find(|(_, text)| later_runs.iter().any(|run| text.contains(run.as_str())))
            .map(|(id, _)| (*id).to_owned()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_stops_before_the_next_runs_message() {
        let user = |id: &str, text: &str| json!({"info":{"id":id,"role":"user"},"parts":[{"type":"text","text":text}]});
        let answer =
            json!({"info":{"id":"a","role":"assistant"},"parts":[{"type":"text","text":"run-2"}]});
        let messages = json!([
            user("m1", "files of run-1"),
            answer,
            user("m2", "files of run-2"),
            user("steered", "also this"),
            answer,
            user("m3", "files of run-3")
        ]);
        let later = |runs: &[&str]| runs.iter().map(|run| (*run).to_owned()).collect();
        let cut = |run: &str, runs: &[&str]| cut(&messages, run, &later(runs));
        assert_eq!(cut("run-1", &["run-2", "run-3"]), Some(Some("m2".into())));
        assert_eq!(cut("run-2", &["run-3"]), Some(Some("m3".into())));
        assert_eq!(cut("run-3", &[]), Some(None));
        assert_eq!(cut("run-9", &[]), None);
        assert_eq!(cut("files", &[]), None, "named by more than one message");
    }

    #[test]
    fn the_address_is_read_from_the_startup_line() {
        assert_eq!(
            listening("opencode server listening on http://127.0.0.1:4096"),
            Some("http://127.0.0.1:4096")
        );
        assert_eq!(listening("Warning: starting"), None);
    }
}
