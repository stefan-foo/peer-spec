//! Where an answer ends in a Claude Code session, for a fork cut after it
//! (`--resume-session-at`). Claude Code keeps each session as `projects/<folder>/<session>.jsonl`
//! in its configuration folder; the user message of a PeerSpec turn has the run's identity. The
//! file is only read. Its format is Claude Code's own: anything unexpected means "not found", and
//! the caller starts from the transcript.
use serde_json::Value;
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;

/// Claude Code's configuration folder, which PeerSpec's turns inherit.
fn configuration_folder() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(std::env::home_dir()?.join(".claude")))
}

/// The history of `session_id` as long as it is now; `None` when Claude Code no longer has it.
pub(super) fn open(session_id: &str) -> Option<impl BufRead> {
    // The identity becomes a file name.
    uuid::Uuid::parse_str(session_id).ok()?;
    let name = format!("{session_id}.jsonl");
    let folders = std::fs::read_dir(configuration_folder()?.join("projects")).ok()?;
    let file = folders
        .flatten()
        .find_map(|folder| std::fs::File::open(folder.path().join(&name)).ok())?;
    let length = file.metadata().ok()?.len();
    Some(BufReader::new(file.take(length)))
}

/// The identity of the last message the agent wrote in the turn `run_id` of `history`. The turn
/// ends where one of `later_runs` begins; a message steered into it does not end it. `None` when
/// the session was compacted after the answer: Claude Code resumes only what came since.
pub(super) fn answer_of(
    history: impl BufRead,
    run_id: &str,
    later_runs: &HashSet<String>,
) -> Option<String> {
    let (mut in_turn, mut ended) = (false, false);
    let mut answer = None;
    for line in history.lines() {
        let Ok(entry) = serde_json::from_str::<Value>(&line.ok()?) else {
            continue;
        };
        if entry["isSidechain"] == true {
            continue;
        }
        let Some(uuid) = entry["uuid"].as_str() else {
            continue;
        };
        match entry["type"].as_str() {
            Some("system") if entry["subtype"] == "compact_boundary" => answer = None,
            Some("user") if uuid == run_id => in_turn = true,
            Some("user") if in_turn && later_runs.contains(uuid) => ended = true,
            Some("assistant") if in_turn && !ended => answer = Some(uuid.to_owned()),
            _ => {}
        }
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn history(entries: &[Value]) -> std::io::Cursor<String> {
        std::io::Cursor::new(entries.iter().map(|entry| format!("{entry}\n")).collect())
    }

    #[test]
    fn an_answer_ends_where_the_next_run_begins() {
        let entry = |kind: &str, uuid: &str| json!({"type":kind,"uuid":uuid});
        let entries = [
            entry("user", "run-1"),
            entry("assistant", "a-1"),
            json!({"type":"summary"}),
            entry("user", "run-2"),
            entry("assistant", "a-2"),
            // A tool result and a steered message belong to the turn.
            entry("user", "tool-result"),
            json!({"type":"assistant","uuid":"subagent","isSidechain":true}),
            entry("assistant", "a-3"),
            entry("user", "steered"),
            entry("assistant", "a-4"),
            json!({"type":"system","uuid":"s"}),
            entry("user", "run-3"),
            entry("assistant", "a-5"),
        ];
        let later = |runs: &[&str]| runs.iter().map(|run| (*run).to_owned()).collect();
        let answer = |run: &str, runs: &[&str]| answer_of(history(&entries), run, &later(runs));
        assert_eq!(answer("run-1", &["run-2", "run-3"]).as_deref(), Some("a-1"));
        assert_eq!(answer("run-2", &["run-3"]).as_deref(), Some("a-4"));
        assert_eq!(answer("run-3", &[]).as_deref(), Some("a-5"));
        assert_eq!(answer("another", &["run-2"]), None);

        let compaction = json!({"type":"system","subtype":"compact_boundary","uuid":"c"});
        let compacted = [&entries[..11], &[compaction][..], &entries[11..]].concat();
        let answer = |run: &str, runs: &[&str]| answer_of(history(&compacted), run, &later(runs));
        assert_eq!(answer("run-2", &["run-3"]), None);
        assert_eq!(answer("run-3", &[]).as_deref(), Some("a-5"));
    }
}
