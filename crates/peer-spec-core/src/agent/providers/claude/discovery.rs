//! Claude Code model discovery from the installed program (SPEC-021 D7, REQ-140; evidence
//! `t5-claude-initialize-probe.md`).
//!
//! **Protocol.** The program starts as a turn does (`invocation::discovery_command`: the same
//! environment and leading arguments, never `--bare`) in the given working directory, gets one
//! `initialize` control request and nothing else, and answers with one `control_response` whose
//! `response.response.models` lists its models. No user message is sent, so no model request is
//! made. The answer is awaited for at most [`RESPONSE_TIMEOUT`] and observes the caller's
//! cancellation; afterwards stdin closes and the process tree always ends. Only the
//! `control_response` with this request's id is the answer; any other line is skipped.
//!
//! **Parsing boundary.** Lines decode into types holding only what discovery reads: the rest of
//! the payload (the account's e-mail and organization, commands, agents) is skipped by the
//! decoder, never held, logged or cached. A missing or non-array `models`, a row without the
//! `value`, `resolvedModel`, `displayName` or `description` strings, or malformed effort levels is
//! a discovery failure; unknown extra fields are ignored.
//!
//! **Peer Spec's mapping rules** ([`listed_models`]):
//!
//! - The model identifier is the row's `value`: what `--model` accepts, including aliases
//!   (`sonnet`) and context variants (`claude-fable-5-1[1m]`), which only `value` selects. A
//!   turn's `system/init` may report the `value` or its `resolvedModel` ([`ClaudeModels::reported_ids`]).
//! - The description is `description` as the program gives it. The display name carries the exact
//!   model version: the program's `displayName` is the family alone ("Sonnet") for an alias that
//!   follows its latest model, so it is the family and version of `resolvedModel`
//!   ("claude-sonnet-5-5" is "Sonnet 5.5", [`exact_display_name`]). A `default` row and a
//!   `resolvedModel` that is not of that form keep the program's `displayName`.
//! - Rows with the same `resolvedModel` are one model. The program's synthetic `default` row is
//!   dropped when another row resolves to the same model; when it is the only row for its model
//!   it is kept under its own display name. Of two other rows for one model the first is kept.
//! - The reasoning levels are `supportedEffortLevels` in the program's order, names as given. A
//!   row without levels is not offered: every turn passes `--effort`, and a shown model keeps at
//!   least one level (model visibility).
//! - The default level is the curated list's default for that model when the program offers it,
//!   else `medium` when offered, else the first level: the program reports no default.
//! - A list that offers no model at all is a discovery failure.
//!
//! **Fallback.** When discovery fails (cancellation aside), the curated list (`models`) is used
//! and [`ModelSource::Curated`] carries the failure (REQ-140.2, SCN-408).
//!
//! Dependency direction: uses `invocation`, `models` and the shared process owner; used by
//! `model_cache`.
use super::{invocation, models};
use crate::agent::providers::process::ProviderProcess;
use crate::agent::{AgentModel, ModelSource, ProviderKind, unavailable};
use crate::{Cancellation, WorkbenchError};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

/// Longest wait for the `initialize` answer. The probe saw 1.3 s to 1.9 s; a cold program may
/// fetch its catalog first.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
/// The id of discovery's one control request.
const REQUEST_ID: &str = "peer-spec-models";
/// The program's synthetic row for its own default model.
const DEFAULT_ALIAS: &str = "default";
/// The level offered by default when the curated list names none the program offers.
const MEDIUM: &str = "medium";

/// One model Peer Spec offers from Claude Code's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::agent) struct ListedModel {
    pub model: AgentModel,
    /// The full model identifier the program resolves [`AgentModel::id`] to (`resolvedModel`).
    pub resolved: String,
}

/// Claude Code's models and where they came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::agent) struct ClaudeModels {
    pub listed: Vec<ListedModel>,
    pub source: ModelSource,
}

impl ClaudeModels {
    /// The curated list, used because `reason`.
    pub(in crate::agent) fn curated(reason: String) -> Self {
        Self {
            listed: models::models()
                .into_iter()
                .map(|model| ListedModel {
                    resolved: model.id.clone(),
                    model,
                })
                .collect(),
            source: ModelSource::Curated { reason },
        }
    }

    /// The models for the shared selector, in list order.
    pub(in crate::agent) fn models(&self) -> Vec<AgentModel> {
        self.listed
            .iter()
            .map(|listed| listed.model.clone())
            .collect()
    }

    /// The identifiers a turn's `system/init` may report for the chosen `model_id`: the
    /// identifier itself and, for a listed model, the full identifier it resolves to.
    pub(in crate::agent) fn reported_ids<'a>(&'a self, model_id: &'a str) -> Vec<&'a str> {
        let mut ids = vec![model_id];
        if let Some(listed) = self
            .listed
            .iter()
            .find(|listed| listed.model.id == model_id && listed.resolved != model_id)
        {
            ids.push(&listed.resolved);
        }
        ids
    }
}

/// Discovers the models of `executable` in `cwd` with its temporary files in `scratch`, or the
/// curated list with the failure. Fails only when `cancellation` stops it.
pub(in crate::agent) fn discover(
    executable: &Path,
    cwd: &Path,
    scratch: &Path,
    cancellation: &Cancellation,
) -> Result<ClaudeModels, WorkbenchError> {
    match read_models(executable, cwd, scratch, RESPONSE_TIMEOUT, cancellation) {
        Ok(listed) => Ok(ClaudeModels {
            listed,
            source: ModelSource::Program,
        }),
        Err(error @ WorkbenchError::Cancelled(_)) => Err(error),
        Err(error) => Ok(ClaudeModels::curated(error.to_string())),
    }
}

/// Runs the protocol of the module documentation, waiting at most `timeout` for the answer, and
/// maps the answer.
fn read_models(
    executable: &Path,
    cwd: &Path,
    scratch: &Path,
    timeout: Duration,
    cancellation: &Cancellation,
) -> Result<Vec<ListedModel>, WorkbenchError> {
    cancellation.check()?;
    let mut process = ProviderProcess::<Line>::spawn(
        invocation::discovery_command(executable),
        cwd,
        scratch,
        "Claude Code",
    )?;
    let answer = process
        .send(
            &json!({"type": "control_request", "request_id": REQUEST_ID,
                "request": {"subtype": "initialize"}}),
            cancellation,
        )
        .and_then(|()| await_answer(&process, timeout, cancellation));
    process.terminate();
    listed_models(answer?)
}

/// The `initialize` answer, within `timeout`.
fn await_answer(
    process: &ProviderProcess<Line>,
    timeout: Duration,
    cancellation: &Cancellation,
) -> Result<Initialize, WorkbenchError> {
    let deadline = Instant::now() + timeout;
    loop {
        cancellation.check()?;
        if Instant::now() >= deadline {
            return Err(unavailable(&format!(
                "Claude Code did not list its models within {} s.",
                timeout.as_secs()
            )));
        }
        let line = match process.receiver.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(line)) => line,
            Ok(Err(_)) => {
                return Err(unavailable(
                    "Claude Code sent output Peer Spec could not read while it listed its models.",
                ));
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(unavailable(
                    "Claude Code ended before it listed its models.",
                ));
            }
        };
        let Some(response) = line
            .response
            .filter(|_| line.kind.as_deref() == Some("control_response"))
            .filter(|response| response.request_id.as_deref() == Some(REQUEST_ID))
        else {
            continue;
        };
        return match (response.subtype.as_deref(), response.response) {
            (Some("success"), Some(payload)) => Ok(payload),
            (Some("success"), None) => Err(unavailable(
                "Claude Code answered the model list request without a list.",
            )),
            _ => Err(unavailable(&format!(
                "Claude Code refused the model list request: {}",
                response
                    .error
                    .as_deref()
                    .map_or("no reason given", |error| truncated(error, 300))
            ))),
        };
    }
}

/// `text` cut to at most `limit` characters.
fn truncated(text: &str, limit: usize) -> &str {
    text.char_indices()
        .nth(limit)
        .map_or(text, |(index, _)| &text[..index])
}

/// One stdout line, reduced to what discovery reads; see the module documentation.
#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type")]
    kind: Option<String>,
    response: Option<ControlResponse>,
}

/// A `control_response`'s envelope.
#[derive(Deserialize)]
struct ControlResponse {
    subtype: Option<String>,
    request_id: Option<String>,
    response: Option<Initialize>,
    error: Option<String>,
}

/// The `initialize` payload: only its model list.
#[derive(Deserialize)]
struct Initialize {
    models: Option<Value>,
}

/// One row of the program's model list.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    value: String,
    resolved_model: String,
    display_name: String,
    description: String,
    /// Absent or `null` when the model offers no reasoning levels.
    supported_effort_levels: Option<Vec<String>>,
}

impl Row {
    /// The reasoning levels the row offers; none when the program lists none.
    fn levels(&self) -> &[String] {
        self.supported_effort_levels.as_deref().unwrap_or_default()
    }
}

/// The display name of the module documentation: the family and version of the row's
/// `resolvedModel` when it is `claude-<family>-<major>-<minor>` ("claude-opus-5-5" is "Opus 5.5"),
/// else the program's own name.
fn exact_display_name(row: &Row) -> String {
    let is_version = |segment: &str| {
        (1..=2).contains(&segment.len()) && segment.bytes().all(|byte| byte.is_ascii_digit())
    };
    let parts: Vec<&str> = row
        .resolved_model
        .strip_prefix("claude-")
        .map(|rest| rest.split('-').collect())
        .unwrap_or_default();
    match parts.as_slice() {
        [family, major, minor]
            if row.value != DEFAULT_ALIAS
                && !family.is_empty()
                && family.bytes().all(|byte| byte.is_ascii_lowercase())
                && is_version(major)
                && is_version(minor) =>
        {
            format!(
                "{}{} {major}.{minor}",
                family[..1].to_uppercase(),
                &family[1..]
            )
        }
        _ => row.display_name.clone(),
    }
}

/// Applies the mapping rules of the module documentation to an `initialize` answer.
fn listed_models(answer: Initialize) -> Result<Vec<ListedModel>, WorkbenchError> {
    let rows = match answer.models {
        Some(Value::Array(rows)) => rows,
        Some(_) => {
            return Err(unavailable(
                "Claude Code's model list is not a list of models.",
            ));
        }
        None => return Err(unavailable("Claude Code's answer has no model list.")),
    };
    let rows = rows
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let row: Row = serde_json::from_value(row).map_err(|_| malformed(index))?;
            let levels = row.levels();
            if row.value.trim().is_empty()
                || row.resolved_model.trim().is_empty()
                || levels.iter().any(|level| level.trim().is_empty())
                || levels
                    .iter()
                    .enumerate()
                    .any(|(at, level)| levels[..at].contains(level))
            {
                return Err(malformed(index));
            }
            Ok(row)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let offered: Vec<Row> = rows
        .into_iter()
        .filter(|row| !row.levels().is_empty())
        .collect();
    // The row that stands for its model: the first that is not the `default` alias, else the
    // first.
    let representative = |resolved: &str| {
        let same = |row: &Row| row.resolved_model == resolved;
        offered
            .iter()
            .position(|row| same(row) && row.value != DEFAULT_ALIAS)
            .or_else(|| offered.iter().position(same))
    };
    let kept = offered
        .iter()
        .enumerate()
        .filter(|(index, row)| representative(&row.resolved_model) == Some(*index))
        .map(|(_, row)| row);
    let mut listed: Vec<ListedModel> = Vec::new();
    for row in kept {
        if listed.iter().any(|other| other.model.id == row.value) {
            return Err(unavailable(&format!(
                "Claude Code lists the model {:?} twice.",
                truncated(&row.value, 100)
            )));
        }
        listed.push(ListedModel {
            model: AgentModel {
                provider: ProviderKind::ClaudeCode,
                id: row.value.clone(),
                display_name: exact_display_name(row),
                description: row.description.clone(),
                reasoning_efforts: row.levels().to_vec(),
                default_reasoning_effort: default_level(&row.resolved_model, row.levels()),
                image_input: crate::agent::InputSupport::Supported,
                resolved_id: (row.resolved_model != row.value).then(|| row.resolved_model.clone()),
            },
            resolved: row.resolved_model.clone(),
        });
    }
    if listed.is_empty() {
        return Err(unavailable(
            "Claude Code listed no model with reasoning levels.",
        ));
    }
    Ok(listed)
}

/// The failure for the row at `index`.
fn malformed(index: usize) -> WorkbenchError {
    unavailable(&format!(
        "Claude Code's model list has a malformed entry (number {}).",
        index + 1
    ))
}

/// The default level rule of the module documentation; `levels` is not empty.
fn default_level(resolved: &str, levels: &[String]) -> String {
    let offered = |level: &str| levels.iter().any(|offered| offered == level);
    models::default_effort(resolved)
        .filter(|level| offered(level))
        .or_else(|| offered(MEDIUM).then_some(MEDIUM))
        .map_or_else(|| levels[0].clone(), str::to_owned)
}

#[cfg(test)]
#[path = "discovery_tests.rs"]
mod tests;
