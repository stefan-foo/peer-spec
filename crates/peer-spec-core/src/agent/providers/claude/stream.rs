//! Decodes Claude Code's stream-json output lines into what a turn needs (SPEC-010 REQ-066.3,
//! REQ-067.2). Strict on the session-start report and the terminal result; tolerant of every other
//! line type, which newer versions add freely.
//!
//! - `system/init` is verified against the invocation contract ([`verify_init`]).
//! - `stream_event` content deltas of the main conversation (no `parent_tool_use_id`) build the
//!   preview: the partial `answer` of the structured-output tool's JSON input, or plain text.
//! - `result` ends the turn ([`Finished`]).
//! - `control_response` acknowledges an interrupt; everything else is ignored.
use super::invocation::{PERMISSION_MODE, TOOLS};
use crate::WorkbenchError;
use crate::agent::{output::preview, unavailable};
use serde_json::Value;
use std::collections::BTreeMap;

/// The tool Claude Code adds for `--json-schema`; its input is the structured result.
const STRUCTURED_OUTPUT: &str = "StructuredOutput";
/// Largest preview text kept from plain text deltas.
const PREVIEW_LIMIT: usize = 256 * 1024;

/// What one decoded line means for the turn.
#[derive(Debug, PartialEq)]
pub(super) enum Line {
    Init(Init),
    /// The preview changed.
    Preview,
    Finished(Finished),
    /// A control response to the request with this identity.
    ControlResponse {
        request_id: String,
    },
    Other,
}

/// The verified session-start report.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Init {
    pub model: String,
    pub version: String,
    pub capabilities: Vec<String>,
}

/// The terminal `result` line.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Finished {
    pub is_error: bool,
    /// `success`, `error_during_execution`, `error_max_turns`, ...
    pub subtype: String,
    pub session_id: String,
    /// The structured output as JSON text, else the result text; `None` for an error.
    pub output: Option<String>,
    /// Why the turn ended (`completed`, `aborted_streaming`, ...), when reported.
    pub terminal_reason: Option<String>,
}

/// What `system/init` must report for this turn.
pub(super) struct Expected<'a> {
    pub session_id: &'a str,
    pub model: &'a str,
    pub minimum_version: &'a str,
}

/// Accumulates the main conversation's streamed content into a preview.
#[derive(Default)]
pub(super) struct Stream {
    /// Content block index → whether it is the structured-output tool, and its text so far.
    blocks: BTreeMap<u64, (bool, String)>,
    preview: String,
}

impl Stream {
    /// Decodes one output line. `expected` verifies the session-start report.
    pub(super) fn line(
        &mut self,
        value: &Value,
        expected: &Expected<'_>,
    ) -> Result<Line, WorkbenchError> {
        match value["type"].as_str() {
            Some("system") if value["subtype"] == "init" => {
                verify_init(value, expected).map(Line::Init)
            }
            Some("stream_event") if value["parent_tool_use_id"].is_null() => {
                Ok(if self.event(&value["event"]) {
                    Line::Preview
                } else {
                    Line::Other
                })
            }
            Some("result") => finished(value).map(Line::Finished),
            Some("control_response") => Ok(Line::ControlResponse {
                request_id: value["response"]["request_id"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            }),
            _ => Ok(Line::Other),
        }
    }

    /// The current preview text.
    pub(super) fn preview(&self) -> &str {
        &self.preview
    }

    /// Applies one stream event; whether the preview changed.
    fn event(&mut self, event: &Value) -> bool {
        let Some(index) = event["index"].as_u64() else {
            return false;
        };
        match event["type"].as_str() {
            Some("content_block_start") => {
                let block = &event["content_block"];
                let structured = block["type"] == "tool_use" && block["name"] == STRUCTURED_OUTPUT;
                if structured || block["type"] == "text" {
                    self.blocks.insert(index, (structured, String::new()));
                }
                false
            }
            Some("content_block_delta") => {
                let Some((structured, text)) = self.blocks.get_mut(&index) else {
                    return false;
                };
                let delta = &event["delta"];
                let chunk = match (delta["type"].as_str(), *structured) {
                    (Some("input_json_delta"), true) => delta["partial_json"].as_str(),
                    (Some("text_delta"), false) => delta["text"].as_str(),
                    _ => None,
                };
                let Some(chunk) = chunk else {
                    return false;
                };
                if text.len() + chunk.len() > crate::agent::output::FINAL_LIMIT {
                    return false;
                }
                text.push_str(chunk);
                let next = if *structured {
                    preview::answer(text).unwrap_or_default()
                } else {
                    text.chars().take(PREVIEW_LIMIT).collect()
                };
                if next.is_empty() || next == self.preview {
                    return false;
                }
                self.preview = next;
                true
            }
            _ => false,
        }
    }
}

/// Verifies the session-start report against the invocation contract and the admitted model
/// (REQ-065.5, REQ-066.3, REQ-069.2). A report outside the contract refuses the turn and names
/// what was found.
pub(super) fn verify_init(value: &Value, expected: &Expected<'_>) -> Result<Init, WorkbenchError> {
    let refuse = |what: String| {
        Err(unavailable(&format!(
            "Claude Code started outside Peer Spec's invocation contract: {what}. The turn was refused; no answer was published."
        )))
    };
    if value["session_id"].as_str() != Some(expected.session_id) {
        return refuse("it reported another session".into());
    }
    let model = value["model"].as_str().unwrap_or_default();
    if model != expected.model {
        return refuse(format!(
            "it runs the model {model:?} instead of the chosen {:?}; no other model is used",
            expected.model
        ));
    }
    if value["permissionMode"].as_str() != Some(PERMISSION_MODE) {
        return refuse("its permission mode is not the one Peer Spec passed".into());
    }
    let tools: Vec<&str> = value["tools"]
        .as_array()
        .map(|tools| tools.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let extra: Vec<&str> = tools
        .iter()
        .copied()
        .filter(|tool| !TOOLS.contains(tool) && *tool != STRUCTURED_OUTPUT)
        .collect();
    if !extra.is_empty() {
        return refuse(format!("extra tools {}", extra.join(", ")));
    }
    let servers = value["mcp_servers"].as_array().map_or(0, Vec::len);
    if servers != 0 || !value["mcp_servers"].is_array() {
        return refuse(format!(
            "{servers} MCP server(s), for example from managed settings"
        ));
    }
    // Claude Code reports its built-in plugins (`path: builtin`); they add no tool here, because
    // the tool list above is exact. Any other plugin refuses the turn.
    let foreign: Vec<&str> = value["plugins"]
        .as_array()
        .map(|plugins| {
            plugins
                .iter()
                .filter(|plugin| plugin["path"] != "builtin")
                .map(|plugin| plugin["name"].as_str().unwrap_or("unnamed"))
                .collect()
        })
        .unwrap_or_default();
    if !foreign.is_empty() {
        return refuse(format!("plugins {}", foreign.join(", ")));
    }
    let version = value["claude_code_version"].as_str().unwrap_or_default();
    if !super::executable::at_least(version, expected.minimum_version) {
        return refuse(format!(
            "version {version:?} is older than {}",
            expected.minimum_version
        ));
    }
    Ok(Init {
        model: model.to_owned(),
        version: version.to_owned(),
        capabilities: value["capabilities"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// Decodes the terminal `result` line.
fn finished(value: &Value) -> Result<Finished, WorkbenchError> {
    let is_error = value["is_error"]
        .as_bool()
        .ok_or_else(|| unavailable("Claude Code's result has no error state."))?;
    let session_id = value["session_id"]
        .as_str()
        .ok_or_else(|| unavailable("Claude Code's result names no session."))?
        .to_owned();
    let output = if is_error {
        None
    } else if !value["structured_output"].is_null() {
        Some(value["structured_output"].to_string())
    } else {
        value["result"].as_str().map(str::to_owned)
    };
    Ok(Finished {
        is_error,
        subtype: value["subtype"].as_str().unwrap_or("unknown").to_owned(),
        session_id,
        output,
        terminal_reason: value["terminal_reason"].as_str().map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn expected() -> Expected<'static> {
        Expected {
            session_id: "s1",
            model: "claude-haiku-5-5",
            minimum_version: "2.1.293",
        }
    }

    fn init() -> Value {
        json!({"type":"system","subtype":"init","session_id":"s1","model":"claude-haiku-5-5",
            "permissionMode":"dontAsk","tools":["Glob","Grep","Read","StructuredOutput"],"mcp_servers":[],
            "plugins":[{"name":"cc-plugin-agents-md","path":"builtin","source":"cc-plugin-agents-md@builtin"}],
            "claude_code_version":"2.1.293","capabilities":["interrupt_receipt_v1"]})
    }

    /// The report a real 2.1.293 turn produced passes; each departure from the contract is
    /// refused and named (REQ-066.3, SCN-240, SCN-241).
    #[test]
    fn init_outside_the_contract_is_refused_and_named() {
        let verified = verify_init(&init(), &expected()).unwrap();
        assert_eq!(verified.version, "2.1.293");
        for (pointer, value, named) in [
            ("/model", json!("claude-opus-5-5"), "instead of the chosen"),
            (
                "/permissionMode",
                json!("bypassPermissions"),
                "permission mode",
            ),
            ("/tools", json!(["Read", "Bash"]), "extra tools Bash"),
            (
                "/mcp_servers",
                json!([{"name":"managed","status":"connected"}]),
                "MCP server",
            ),
            (
                "/plugins",
                json!([{"name":"org-plugin","path":"/opt/plugins/org"}]),
                "org-plugin",
            ),
            ("/claude_code_version", json!("2.1.100"), "older than"),
            ("/session_id", json!("other"), "another session"),
        ] {
            let mut report = init();
            *report.pointer_mut(pointer).unwrap() = value;
            let error = verify_init(&report, &expected()).unwrap_err().to_string();
            assert!(error.contains(named), "{pointer}: {error}");
        }
    }

    /// The preview follows the structured output's partial answer, ignores sub-agent events and
    /// tolerates unknown lines.
    #[test]
    fn the_preview_follows_the_structured_answer() {
        let mut stream = Stream::default();
        let start = json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_start","index":1,
            "content_block":{"type":"tool_use","name":"StructuredOutput","input":{}}}});
        assert_eq!(stream.line(&start, &expected()).unwrap(), Line::Other);
        for chunk in ["{\"answer\":\"Blue", " heron\",\"proposal\":null}"] {
            let delta = json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","index":1,
                "delta":{"type":"input_json_delta","partial_json":chunk}}});
            assert_eq!(stream.line(&delta, &expected()).unwrap(), Line::Preview);
        }
        assert_eq!(stream.preview(), "Blue heron");
        let nested = json!({"type":"stream_event","parent_tool_use_id":"toolu_1","event":{"type":"content_block_delta","index":1,
            "delta":{"type":"input_json_delta","partial_json":"x"}}});
        assert_eq!(stream.line(&nested, &expected()).unwrap(), Line::Other);
        assert_eq!(
            stream
                .line(&json!({"type":"rate_limit_event"}), &expected())
                .unwrap(),
            Line::Other
        );
        let result = json!({"type":"result","subtype":"success","is_error":false,"session_id":"s1",
            "structured_output":{"answer":"Blue heron","proposal":null},"result":"ignored"});
        let Line::Finished(finished) = stream.line(&result, &expected()).unwrap() else {
            panic!("a result ends the turn");
        };
        assert_eq!(
            serde_json::from_str::<Value>(finished.output.as_deref().unwrap()).unwrap(),
            json!({"answer":"Blue heron","proposal":null})
        );
    }
}
