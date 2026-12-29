//! Decodes Claude Code's stream-json output lines into what a turn needs (SPEC-010 REQ-066.3,
//! REQ-067.2). Strict on the session-start report and the terminal result; tolerant of every other
//! line type, which newer versions add freely.
//!
//! - `system/init` is verified against the invocation contract ([`verify_init`]).
//! - `stream_event` text deltas of the main conversation (no `parent_tool_use_id`) build the
//!   preview: the ordinary streamed answer. Each text block is
//!   one agent message; a block before the turn's last one is a commentary step (SPEC-034 D5).
//! - A thinking block with text is a reasoning summary, unless the same model has delivered one
//!   that ended without text: its reasoning is then hidden, and text in such a block is a progress
//!   update written to the person, a commentary step ([`HiddenReasoning`]).
//! - Main-conversation tool-use and result reports retain bounded work metadata without tool output.
//! - A main-conversation `message_delta` stream event that ends the model's turn (`stop_reason`
//!   `end_turn`) means the final answer is written ([`Line::Answering`]): a plain Markdown answer
//!   has no earlier sign (SPEC-026 D1).
//! - Main-conversation `assistant` usage and the `result` line's `modelUsage` and session cost
//!   (`total_cost_usd`) are kept for the turn's context usage report, before any other handling
//!   of the line (SPEC-012 D6);
//!   `rate_limit_event` reports a limit bucket ([`Line::RateLimit`]).
//! - `command_lifecycle` reports a streamed user message starting or being dropped
//!   ([`Line::Message`], `msg_lifecycle_v1`; SPEC-016 DD-13a).
//! - `result` ends the turn ([`Finished`]).
//! - `control_response` answers one of the turn's control requests (the hook registration, an
//!   interrupt or a cancel); `control_request` is Claude Code asking the host
//!   ([`Line::ControlRequest`]: the question hook, SPEC-026 D5), and `control_cancel_request`
//!   withdraws one it gave up on ([`Line::ControlCancel`]); everything else is ignored.
use super::invocation::{PermissionMode, SUBAGENT_CALL, SUBAGENT_TOOL};
use super::usage::{self, RequestUsage};
use crate::WorkbenchError;
use crate::agent::extensions::McpServer;
use crate::agent::limits::LimitBucket;
use crate::agent::observations;
use crate::agent::usage::{SessionCost, UsageReport};
use crate::agent::work_steps::{
    DETAIL_LIMIT, FileEdits, PositionedStep, RunSubagentStatus, RunWorkStepKind as Kind,
    SUBAGENT_LIMIT, StepUpdate, bounded,
};
use crate::agent::{
    output::{
        preview,
        segments::{TextSegments, commentary_step},
    },
    unavailable,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Largest preview text kept from plain text deltas.
const PREVIEW_LIMIT: usize = 256 * 1024;

/// The models that delivered a thinking block without text. Claude Code asks current models for
/// their progress updates only (`thinking.display: "updates"`), which arrive as thinking blocks
/// with text beside empty reasoning blocks. A model whose reasoning is shown delivers no empty
/// block, so its text counts as reasoning until one arrives. Only reasoning summaries would mix
/// the two, and a turn never asks for them: it passes no display and leaves the person's settings
/// out, where `showThinkingSummaries` is.
pub(super) type HiddenReasoning = HashSet<String>;

/// What one decoded line means for the turn.
#[derive(Debug, PartialEq)]
pub(super) enum Line {
    Init(Init),
    /// The preview changed, or text settled earlier messages as these commentary steps, each
    /// with its position among the turn's work steps (SPEC-034 D5).
    Preview(Vec<PositionedStep>),
    /// Reported tool invocation metadata, an explicit tool result or streamed thinking (never
    /// redacted thinking).
    WorkSteps(Vec<StepUpdate>),
    /// A `rate_limit_event` the account's limits record (SPEC-012 D6).
    RateLimit(LimitBucket),
    /// Claude Code compacted the session (`compact_boundary`): what PeerSpec gave it earlier
    /// may no longer be in it (SPEC-026 D7).
    Compacted,
    /// The model ended its turn: the final answer is written and no more messages are taken.
    Answering,
    /// A user message streamed into the turn, identified by the `uuid` it was sent with.
    Message {
        uuid: String,
        progress: MessageProgress,
    },
    Finished(Finished),
    /// A control response to the request with this identity; `cancelled` is a cancel's outcome
    /// and `error` Claude Code's explanation when it refused the request.
    ControlResponse {
        request_id: String,
        cancelled: Option<bool>,
        error: Option<String>,
    },
    /// Claude Code asks the host something and waits for the `control_response` with this
    /// `request_id`; `request` is the request as sent (`subtype`, ...).
    ControlRequest {
        request_id: String,
        request: Value,
    },
    /// Claude Code abandoned its control request `request_id` (an interrupt or a callback it
    /// stopped waiting for): it expects no `control_response` for it any more.
    ControlCancel {
        request_id: String,
    },
    Other,
}

/// What `command_lifecycle` reported for a streamed user message; `queued` and `completed` are
/// not decisions and decode as [`Line::Other`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MessageProgress {
    /// The model takes it in the running turn: the delivery evidence.
    Started,
    /// It was cancelled, discarded or refused before it started.
    Dropped,
}

/// The verified session-start report.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Init {
    pub model: String,
    pub version: String,
    /// The session's protocol capabilities exactly as reported (for example
    /// `interrupt_receipt_v1`, `msg_lifecycle_v1`), for the turn features that depend on them.
    pub capabilities: Vec<String>,
}

/// The terminal `result` line.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Finished {
    pub is_error: bool,
    /// `success`, `error_during_execution`, `error_max_turns`, ...
    pub subtype: String,
    pub session_id: String,
    /// The final Markdown reply (`result`); `None` for an error.
    pub output: Option<String>,
    /// For an error, Claude Code's own explanation (its `result` text, for example an API or
    /// sign-in failure) on one line, cut with `…` after [`ERROR_TEXT_LIMIT`] characters, when it
    /// gave one.
    pub error_text: Option<String>,
    /// Why the turn ended (`completed`, `aborted_streaming`, ...), when reported.
    pub terminal_reason: Option<String>,
    /// The streamed user messages the turn took, by their `uuid`.
    pub user_message_uuids: Vec<String>,
}

/// What `system/init` must report for this turn.
pub(super) struct Expected<'a> {
    pub session_id: &'a str,
    /// What `system/init` may report as the model: the chosen identifier and, for a discovered
    /// alias or context variant, the full identifier it resolves to (`discovery`).
    pub models: &'a [&'a str],
    pub minimum_version: &'a str,
    /// The exact tools the turn names (`invocation::turn_tools`).
    pub tools: &'a [&'a str],
    /// The extensions' MCP servers the turn passed (`--mcp-config`): the only servers
    /// `system/init` may report, each connected, and the only source of tools besides `tools`
    /// (`mcp__<server>__<tool>`).
    pub mcp_servers: &'a [McpServer],
    /// The permission mode the turn passed.
    pub permission_mode: PermissionMode,
}

/// Accumulates the main conversation's streamed content into a preview.
pub(super) struct Stream {
    /// The turn's text blocks as messages; the last one is the preview and earlier ones become
    /// commentary. The `result` line, not these, is the answer.
    text: TextSegments,
    /// Text content block index → its message key in [`Self::text`].
    text_blocks: BTreeMap<u64, String>,
    /// Text blocks seen this turn; names the next message.
    text_count: u64,
    preview: String,
    /// Bounded partial tool arguments; completed assistant messages provide authoritative input.
    tools: BTreeMap<u64, ToolBlock>,
    /// Known PeerSpec visual invocation IDs until their explicit tool result arrives.
    visual_calls: HashMap<String, observations::Tool>,
    /// The turn's subagent calls until their result arrives.
    subagents: HashSet<String>,
    /// Content block index -> the thinking block that is streaming there.
    thoughts: BTreeMap<u64, ThinkingBlock>,
    /// Thinking blocks seen this turn; names the next one's step.
    thought_count: u64,
    /// The model of the main-conversation message that is streaming.
    message_model: String,
    hidden_reasoning: HiddenReasoning,
    /// The usage of the last main-conversation request that reported a readable one.
    request_usage: Option<RequestUsage>,
    /// The `result` line's `modelUsage`, for the context window.
    model_usage: Value,
    /// The session's cumulative cost the `result` line reported.
    session_cost: Option<SessionCost>,
}

impl Default for Stream {
    fn default() -> Self {
        Self {
            text: TextSegments::new(crate::agent::ProviderKind::ClaudeCode),
            text_blocks: BTreeMap::new(),
            text_count: 0,
            preview: String::new(),
            tools: BTreeMap::new(),
            visual_calls: HashMap::new(),
            subagents: HashSet::new(),
            thoughts: BTreeMap::new(),
            thought_count: 0,
            message_model: String::new(),
            hidden_reasoning: HiddenReasoning::new(),
            request_usage: None,
            model_usage: Value::Null,
            session_cost: None,
        }
    }
}

/// One main-conversation thinking block while it streams.
struct ThinkingBlock {
    id: String,
    /// What its first text made it, for good; `None` while it has none.
    kind: Option<Kind>,
}

/// One main-conversation tool block while its input JSON is arriving, never its output.
struct ToolBlock {
    id: String,
    name: String,
    input: Option<String>,
}

impl Stream {
    /// A turn's stream that knows what earlier turns of the process showed about its models.
    pub(super) fn knowing(hidden_reasoning: HiddenReasoning) -> Self {
        Self {
            hidden_reasoning,
            ..Self::default()
        }
    }

    pub(super) fn into_hidden_reasoning(self) -> HiddenReasoning {
        self.hidden_reasoning
    }

    /// Decodes one output line. `expected` verifies the session-start report; `recorded` is the
    /// number of work steps the turn has recorded, where a message beginning now places its
    /// commentary.
    pub(super) fn line(
        &mut self,
        value: &Value,
        expected: &Expected<'_>,
        recorded: usize,
    ) -> Result<Line, WorkbenchError> {
        // Before the tool-line return below: most assistant messages carry tool blocks.
        self.capture_usage(value);
        let steps = self.work_steps(value);
        if !steps.is_empty() {
            return Ok(Line::WorkSteps(steps));
        }
        match value["type"].as_str() {
            Some("system") if value["subtype"] == "init" => {
                verify_init(value, expected).map(Line::Init)
            }
            Some("system") if value["subtype"] == "compact_boundary" => Ok(Line::Compacted),
            Some("stream_event")
                if value["parent_tool_use_id"].is_null()
                    && value["event"]["type"] == "message_delta"
                    && value["event"]["delta"]["stop_reason"] == "end_turn" =>
            {
                Ok(Line::Answering)
            }
            Some("stream_event") if value["parent_tool_use_id"].is_null() => {
                let (changed, commentary) = self.event(&value["event"], recorded)?;
                Ok(if changed || !commentary.is_empty() {
                    Line::Preview(commentary)
                } else {
                    Line::Other
                })
            }
            Some("command_lifecycle") => Ok(match value["state"].as_str() {
                Some("started") => MessageProgress::Started,
                Some("cancelled" | "discarded" | "refused") => MessageProgress::Dropped,
                _ => return Ok(Line::Other),
            })
            .map(|progress| Line::Message {
                uuid: value["command_uuid"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                progress,
            }),
            Some("result") => finished(value).map(Line::Finished),
            Some("rate_limit_event") => {
                Ok(usage::rate_limit(value).map_or(Line::Other, Line::RateLimit))
            }
            Some("control_response") => Ok(Line::ControlResponse {
                request_id: value["response"]["request_id"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                cancelled: value["response"]["response"]["cancelled"].as_bool(),
                error: (value["response"]["subtype"] == "error").then(|| {
                    value["response"]["error"]
                        .as_str()
                        .unwrap_or("no reason given")
                        .to_owned()
                }),
            }),
            Some("control_request") => Ok(Line::ControlRequest {
                request_id: value["request_id"].as_str().unwrap_or_default().to_owned(),
                request: value["request"].clone(),
            }),
            Some("control_cancel_request") => Ok(Line::ControlCancel {
                request_id: value["request_id"].as_str().unwrap_or_default().to_owned(),
            }),
            _ => Ok(Line::Other),
        }
    }

    /// The current preview text.
    pub(super) fn preview(&self) -> &str {
        &self.preview
    }

    /// Where the preview stands among the turn's work steps.
    pub(super) fn preview_step(&self) -> Option<crate::agent::ProvisionalStep> {
        self.text.answer_step()
    }

    /// The turn's context usage: the last main-conversation request against the window the
    /// `result` line reported for `model`, with the session cost it reported; `None` when no
    /// request reported readable usage.
    pub(super) fn usage_report(&self, model: &str) -> Option<UsageReport> {
        self.request_usage.map(|request| {
            usage::report(
                request,
                usage::context_window(&self.model_usage, model),
                self.session_cost.clone(),
            )
        })
    }

    /// Keeps a main-conversation request's usage (an unreadable one keeps the previous) and the
    /// result's `modelUsage`. Sub-agent messages belong to other contexts.
    fn capture_usage(&mut self, value: &Value) {
        match value["type"].as_str() {
            Some("assistant") if value["parent_tool_use_id"].is_null() => {
                if let Some(request) = usage::request_usage(&value["message"]["usage"]) {
                    self.request_usage = Some(request);
                }
            }
            Some("result") => {
                self.model_usage = value["modelUsage"].clone();
                self.session_cost = usage::session_cost(value);
            }
            _ => {}
        }
    }

    /// Reads only named tool metadata. Argument-block stop is not tool execution completion.
    fn work_steps(&mut self, value: &Value) -> Vec<StepUpdate> {
        if let Some(parent) = value["parent_tool_use_id"].as_str() {
            let known = self.subagents.contains(parent);
            // A subagent that is not shown still writes files: its edits attribute the turn's change.
            return subagent_steps(value, &mut self.hidden_reasoning)
                .into_iter()
                .filter(|step| known || step.edits != FileEdits::None)
                .map(|step| step.of(parent))
                .collect();
        }
        match value["type"].as_str() {
            Some("system") if value["subtype"] == "task_notification" => {
                let Some(id) = value["tool_use_id"]
                    .as_str()
                    .filter(|id| self.subagents.contains(*id))
                else {
                    return Vec::new();
                };
                let status = match value["status"].as_str() {
                    Some("completed") => RunSubagentStatus::Completed,
                    Some("failed") => RunSubagentStatus::Errored,
                    _ => RunSubagentStatus::Interrupted,
                };
                // Claude Code reports a foreground subagent's last message only here.
                value["summary"]
                    .as_str()
                    .and_then(|text| commentary_step(format!("{id}/report"), text))
                    .map(|report| report.of(id))
                    .into_iter()
                    .chain([StepUpdate::subagent(id, "", Some(status), false)])
                    .collect()
            }
            Some("assistant") => value["message"]["content"]
                .as_array()
                .map(|blocks| {
                    blocks
                        .iter()
                        .filter(|block| block["type"] == "tool_use")
                        .take(200)
                        .filter_map(|block| self.start_tool_step(block))
                        .collect()
                })
                .unwrap_or_default(),
            Some("user") => value["message"]["content"]
                .as_array()
                .map(|blocks| {
                    blocks
                        .iter()
                        .filter(|block| block["type"] == "tool_result")
                        .take(200)
                        .filter_map(|block| {
                            let id = block["tool_use_id"]
                                .as_str()
                                .filter(|id| !id.is_empty() && id.len() <= 1024)?;
                            if self.subagents.contains(id) {
                                // A background start is no result; its notification follows.
                                if value["tool_use_result"]["status"] == "async_launched" {
                                    return None;
                                }
                                self.subagents.remove(id);
                                let status = if block["is_error"] == true {
                                    RunSubagentStatus::Errored
                                } else {
                                    RunSubagentStatus::Completed
                                };
                                return Some(StepUpdate::subagent(id, "", Some(status), false));
                            }
                            if let Some(visual) = self.visual_calls.remove(id) {
                                let receipt = (block["is_error"] != true)
                                    .then(|| visual.receipt(&block["content"]))
                                    .flatten();
                                return Some(StepUpdate {
                                    id: id.into(),
                                    kind: Kind::ViewedImage,
                                    label: String::new(),
                                    detail: Some(
                                        receipt.unwrap_or_else(|| observations::PENDING.into()),
                                    ),
                                    started: false,
                                    ended: true,
                                    append_detail: false,
                                    subagents: None,
                                    parent: None,
                                    edits: FileEdits::None,
                                });
                            }
                            // Tool output text is not evidence of an exit code; keep only explicit metadata.
                            let exit = value["tool_use_result"]["exit_code"]
                                .as_i64()
                                .or_else(|| value["tool_use_result"]["exitCode"].as_i64());
                            let detail =
                                exit.map(|code| format!("\nExit status: {code}"))
                                    .or_else(|| {
                                        (block["is_error"] == true)
                                            .then(|| "\nReported tool error".into())
                                    });
                            Some(StepUpdate {
                                id: id.into(),
                                kind: Kind::ToolCall,
                                label: String::new(),
                                detail,
                                started: false,
                                ended: true,
                                append_detail: true,
                                subagents: None,
                                parent: None,
                                edits: FileEdits::ended(block["is_error"] == true),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            Some("stream_event") => {
                let event = &value["event"];
                if event["type"] == "message_start" {
                    self.message_model = message_model(&event["message"]);
                }
                let Some(index) = event["index"].as_u64() else {
                    return Vec::new();
                };
                match event["type"].as_str() {
                    Some("content_block_start") if event["content_block"]["type"] == "thinking" => {
                        if self.thoughts.len() >= 200 {
                            return Vec::new();
                        }
                        let id = format!("thinking-{}", self.thought_count);
                        self.thought_count += 1;
                        self.thoughts
                            .insert(index, ThinkingBlock { id, kind: None });
                        self.thinking_text(index, &event["content_block"]["thinking"])
                    }
                    Some("content_block_delta") if event["delta"]["type"] == "thinking_delta" => {
                        self.thinking_text(index, &event["delta"]["thinking"])
                    }
                    Some("content_block_stop") if self.thoughts.contains_key(&index) => {
                        let block = self.thoughts.remove(&index).expect("checked above");
                        match block.kind {
                            Some(kind) => vec![thinking_step(&block.id, kind, None, false, true)],
                            None => {
                                learn_hidden(
                                    &mut self.hidden_reasoning,
                                    self.message_model.clone(),
                                );
                                Vec::new()
                            }
                        }
                    }
                    Some("content_block_start") if event["content_block"]["type"] == "tool_use" => {
                        let block = &event["content_block"];
                        let Some(step) = self.start_tool_step(block) else {
                            return Vec::new();
                        };
                        if self.tools.len() < 200 {
                            self.tools.insert(
                                index,
                                ToolBlock {
                                    id: step.id.clone(),
                                    name: block["name"]
                                        .as_str()
                                        .expect("tool_step validated the name")
                                        .into(),
                                    input: Some(String::new()),
                                },
                            );
                        }
                        vec![step]
                    }
                    Some("content_block_delta") if event["delta"]["type"] == "input_json_delta" => {
                        if let (Some(block), Some(chunk)) = (
                            self.tools.get_mut(&index),
                            event["delta"]["partial_json"].as_str(),
                        ) {
                            if block
                                .input
                                .as_ref()
                                .is_some_and(|input| input.len() + chunk.len() > 16 * 1024)
                            {
                                block.input = None;
                            }
                            if let Some(input) = &mut block.input {
                                input.push_str(chunk);
                            }
                        }
                        Vec::new()
                    }
                    Some("content_block_stop") => {
                        let Some(block) = self.tools.remove(&index) else {
                            return Vec::new();
                        };
                        let Some(input) = block
                            .input
                            .and_then(|input| serde_json::from_str::<Value>(&input).ok())
                        else {
                            return Vec::new();
                        };
                        tool_step(
                            &serde_json::json!({"id":block.id,"name":block.name,"input":input}),
                            false,
                        )
                        .into_iter()
                        .collect()
                    }
                    _ => Vec::new(),
                }
            }
            _ => Vec::new(),
        }
    }

    /// Text of the thinking block at `index`. The first decides what the block is, so it never
    /// shows as one thing and turns into another; until then it has no step.
    fn thinking_text(&mut self, index: u64, text: &Value) -> Vec<StepUpdate> {
        let (Some(block), Some(text)) = (self.thoughts.get_mut(&index), text.as_str()) else {
            return Vec::new();
        };
        if text.is_empty() || (block.kind.is_none() && text.trim().is_empty()) {
            return Vec::new();
        }
        let first = block.kind.is_none();
        let kind = *block.kind.get_or_insert_with(|| {
            if self.hidden_reasoning.contains(&self.message_model) {
                Kind::Commentary
            } else {
                Kind::ReasoningSummary
            }
        });
        // Commentary is never in progress, like a message settled by `commentary_step`.
        let ended = first && kind == Kind::Commentary;
        vec![thinking_step(&block.id, kind, Some(text), first, ended)]
    }

    /// Retains only bounded IDs of our visual tools, so another tool's output is never a receipt.
    fn start_tool_step(&mut self, block: &Value) -> Option<StepUpdate> {
        let step = tool_step(block, true)?;
        if step.kind == Kind::Subagent {
            if self.subagents.len() >= SUBAGENT_LIMIT && !self.subagents.contains(&step.id) {
                return None;
            }
            self.subagents.insert(step.id.clone());
        }
        if self.visual_calls.len() < 200
            && let Some(visual) = block["name"].as_str().and_then(observations::Tool::claude)
        {
            self.visual_calls.insert(step.id.clone(), visual);
        }
        Some(step)
    }

    /// Applies one stream event: whether the preview changed, and the commentary steps the text
    /// settled with their positions.
    fn event(
        &mut self,
        event: &Value,
        steps: usize,
    ) -> Result<(bool, Vec<PositionedStep>), WorkbenchError> {
        let Some(index) = event["index"].as_u64() else {
            return Ok((false, Vec::new()));
        };
        match event["type"].as_str() {
            Some("content_block_start") => {
                if event["content_block"]["type"] == "text" {
                    self.text_count += 1;
                    self.text_blocks.insert(index, self.text_count.to_string());
                }
                Ok((false, Vec::new()))
            }
            Some("content_block_delta") if event["delta"]["type"] == "text_delta" => {
                let (Some(key), Some(chunk)) = (
                    self.text_blocks.get(&index),
                    event["delta"]["text"].as_str(),
                ) else {
                    return Ok((false, Vec::new()));
                };
                // Text past the bound is neither previewed nor commentary; the `result` line
                // still carries the answer.
                if self.text.length() + chunk.len() > crate::agent::output::FINAL_LIMIT {
                    return Ok((false, Vec::new()));
                }
                let commentary = self.text.append(key, chunk, steps)?;
                let next: String = preview::text(self.text.answer())
                    .chars()
                    .take(PREVIEW_LIMIT)
                    .collect();
                if next.is_empty() || next == self.preview {
                    return Ok((false, commentary));
                }
                self.preview = next;
                Ok((true, commentary))
            }
            _ => Ok((false, Vec::new())),
        }
    }
}

/// The model that wrote an assistant `message`; empty when it names none.
fn message_model(message: &Value) -> String {
    message["model"].as_str().unwrap_or_default().to_owned()
}

/// Remembers that `model` hides its reasoning; an unnamed model says nothing about another one.
fn learn_hidden(hidden_reasoning: &mut HiddenReasoning, model: String) {
    if !model.is_empty() {
        hidden_reasoning.insert(model);
    }
}

/// A thinking block's text as a step of its `kind`, a reasoning summary or commentary: it appends
/// as it arrives, bounded by the kind's detail limit. Redacted thinking has no such block.
fn thinking_step(
    id: &str,
    kind: Kind,
    text: Option<&str>,
    started: bool,
    ended: bool,
) -> StepUpdate {
    StepUpdate {
        id: id.into(),
        kind,
        label: if kind == Kind::Commentary {
            "Agent message"
        } else {
            "Reasoning summary"
        }
        .into(),
        detail: text.map(str::to_owned),
        started,
        ended,
        append_detail: true,
        subagents: None,
        parent: None,
        edits: FileEdits::None,
    }
}

/// What a subagent's own message reports, before it is assigned to it: its texts, thoughts and
/// tool calls. Its messages arrive whole, one content block at a time.
fn subagent_steps(value: &Value, hidden_reasoning: &mut HiddenReasoning) -> Vec<StepUpdate> {
    let message = value["uuid"].as_str().unwrap_or_default();
    let blocks = value["message"]["content"].as_array();
    let blocks = blocks.into_iter().flatten().take(200).enumerate();
    let own = |index: usize| format!("{message}/{index}");
    match value["type"].as_str() {
        Some("assistant") => blocks
            .filter_map(|(index, block)| match block["type"].as_str() {
                Some("text") => commentary_step(own(index), block["text"].as_str()?),
                Some("thinking") => {
                    let model = message_model(&value["message"]);
                    let text = block["thinking"].as_str()?;
                    if text.trim().is_empty() {
                        learn_hidden(hidden_reasoning, model);
                        None
                    } else if hidden_reasoning.contains(&model) {
                        commentary_step(own(index), text)
                    } else {
                        let kind = Kind::ReasoningSummary;
                        Some(thinking_step(&own(index), kind, Some(text), true, true))
                    }
                }
                Some("tool_use") => tool_step(block, true),
                _ => None,
            })
            .collect(),
        Some("user") => blocks
            .filter(|(_, block)| block["type"] == "tool_result")
            .filter_map(|(_, block)| {
                Some(StepUpdate {
                    id: block["tool_use_id"].as_str()?.into(),
                    kind: Kind::ToolCall,
                    label: String::new(),
                    detail: (block["is_error"] == true).then(|| "\nReported tool error".into()),
                    started: false,
                    ended: true,
                    append_detail: true,
                    subagents: None,
                    parent: None,
                    edits: FileEdits::ended(block["is_error"] == true),
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// What a Claude Code tool does, by its name: the one classification of the work steps
/// ([`tool_step`]) and of permission requests (`turn::approval_request`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ToolKind {
    FileRead,
    Search,
    Command,
    FileEdit,
    WebSearch,
    WebFetch,
    /// Starts a subagent.
    Subagent,
    /// A tool PeerSpec does not classify.
    Other,
}

/// The [`ToolKind`] of the tool `name`.
pub(super) fn tool_kind(name: &str) -> ToolKind {
    match name {
        "Read" => ToolKind::FileRead,
        "Grep" | "Glob" => ToolKind::Search,
        "Bash" | "PowerShell" | "Monitor" => ToolKind::Command,
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => ToolKind::FileEdit,
        "WebSearch" => ToolKind::WebSearch,
        "WebFetch" => ToolKind::WebFetch,
        SUBAGENT_CALL | SUBAGENT_TOOL => ToolKind::Subagent,
        _ => ToolKind::Other,
    }
}

/// Maps the provider's named file/command tools without retaining edited contents or raw output.
fn tool_step(block: &Value, started: bool) -> Option<StepUpdate> {
    let id = block["id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 1024)?;
    let name = block["name"].as_str()?;
    let input = &block["input"];
    let visual = observations::Tool::claude(name);
    let edits = if tool_kind(name) == ToolKind::FileEdit {
        FileEdits::paths(
            [&input["file_path"], &input["notebook_path"]]
                .into_iter()
                .filter_map(Value::as_str),
        )
    } else {
        FileEdits::None
    };
    let (kind, label, detail) = match tool_kind(name) {
        ToolKind::FileRead => (
            Kind::FileRead,
            input["file_path"].as_str().unwrap_or(name),
            None,
        ),
        ToolKind::Search => (
            Kind::Search,
            input["pattern"].as_str().unwrap_or(name),
            input["path"].as_str().map(str::to_owned),
        ),
        ToolKind::Command => (
            Kind::Command,
            input["command"].as_str().unwrap_or(name),
            input["command"].as_str().map(str::to_owned),
        ),
        ToolKind::FileEdit => (
            Kind::FileEdit,
            input["file_path"].as_str().unwrap_or(name),
            None,
        ),
        // Every query and URL is listed in the run's details (SPEC-026 D6, probe 4).
        ToolKind::WebSearch => (
            Kind::WebSearch,
            input["query"].as_str().unwrap_or(name),
            input["query"].as_str().map(str::to_owned),
        ),
        ToolKind::WebFetch => (
            Kind::WebFetch,
            input["url"].as_str().unwrap_or(name),
            input["url"].as_str().map(str::to_owned),
        ),
        ToolKind::Subagent => {
            return Some(StepUpdate::subagent(
                id,
                input["description"].as_str().unwrap_or_default(),
                Some(RunSubagentStatus::Running),
                started,
            ));
        }
        ToolKind::Other if visual.is_some() => (
            Kind::ViewedImage,
            visual?.label(input),
            Some(observations::PENDING.into()),
        ),
        ToolKind::Other => return None,
    };
    Some(StepUpdate {
        id: id.into(),
        kind,
        label: bounded(label, 256),
        detail: detail.map(|text| bounded(&text, DETAIL_LIMIT - 64)),
        started,
        ended: false,
        append_detail: false,
        subagents: None,
        parent: None,
        edits,
    })
}

/// Verifies the session-start report against the invocation contract, the turn's grant and the
/// admitted model (REQ-065.5, REQ-066.3, REQ-069.2, SPEC-016 DD-08): the permission mode and
/// exactly the turn's tools, so Bash without the commands setting, a web tool with web access off
/// or a missing edit tool refuses the turn. MCP servers other than the extensions' the turn passed,
/// one of those not connected, or a tool of any other server refuses it too (SPEC-031 §5). A
/// report outside the contract refuses the turn and names what was found.
pub(super) fn verify_init(value: &Value, expected: &Expected<'_>) -> Result<Init, WorkbenchError> {
    let refuse = |what: String| {
        Err(unavailable(&format!(
            "Claude Code started outside PeerSpec's invocation contract: {what}. The turn was refused; no answer was published."
        )))
    };
    if value["session_id"].as_str() != Some(expected.session_id) {
        return refuse("it reported another session".into());
    }
    let model = value["model"].as_str().unwrap_or_default();
    if !expected.models.contains(&model) {
        return refuse(format!(
            "it runs the model {model:?} instead of the chosen {:?}; no other model is used",
            expected.models.first().copied().unwrap_or_default()
        ));
    }
    let mode = value["permissionMode"].as_str();
    if mode != Some(expected.permission_mode.as_str()) {
        // Claude Code starts in another mode when auto mode is not available to the account,
        // model or organization.
        if expected.permission_mode == PermissionMode::Auto {
            return Err(unavailable(&format!(
                "Claude Code's auto mode is not available here: Claude Code started in {} mode instead. Choose Ask or Full access for this discussion, or another default mode in Settings > Providers. The turn was refused; no answer was published.",
                mode.unwrap_or("another")
            )));
        }
        if expected.permission_mode == PermissionMode::Bypass {
            return refuse(
                "Claude Code did not enable Full access (bypassPermissions). Check Claude Code's managed permissions or choose Ask or Auto review".into(),
            );
        }
        return refuse("its permission mode is not the one PeerSpec passed".into());
    }
    let tools: Vec<&str> = value["tools"]
        .as_array()
        .map(|tools| tools.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let extension_tool = |tool: &str| {
        expected.mcp_servers.iter().any(|server| {
            tool.strip_prefix("mcp__")
                .and_then(|rest| rest.strip_prefix(server.name.as_str()))
                .and_then(|rest| rest.strip_prefix("__"))
                .is_some_and(|name| !name.is_empty())
        })
    };
    let extra: Vec<&str> = tools
        .iter()
        .copied()
        .filter(|tool| !expected.tools.contains(tool) && !extension_tool(tool))
        .collect();
    if !extra.is_empty() {
        return refuse(format!("extra tools {}", extra.join(", ")));
    }
    let missing: Vec<&str> = expected
        .tools
        .iter()
        .copied()
        .filter(|tool| !tools.contains(tool))
        .collect();
    if !missing.is_empty() {
        return refuse(format!("missing tools {}", missing.join(", ")));
    }
    let Some(servers) = value["mcp_servers"].as_array() else {
        return refuse("0 MCP server(s), for example from managed settings".into());
    };
    let foreign = servers
        .iter()
        .filter(|server| {
            !expected
                .mcp_servers
                .iter()
                .any(|own| server["name"].as_str() == Some(own.name.as_str()))
        })
        .count();
    if foreign != 0 {
        return refuse(format!(
            "{foreign} MCP server(s), for example from managed settings"
        ));
    }
    if let Some(server) = servers
        .iter()
        .find(|server| server["status"] != "connected")
    {
        return refuse(format!(
            "the extension's MCP server {} is {}",
            server["name"].as_str().unwrap_or_default(),
            server["status"].as_str().unwrap_or("not connected")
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

/// The longest explanation of a failed turn kept from Claude Code's result.
const ERROR_TEXT_LIMIT: usize = 400;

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
    } else {
        value["result"].as_str().map(str::to_owned)
    };
    let error_text = if is_error {
        value["result"]
            .as_str()
            .map(|text| crate::conversations::preview_text(text, ERROR_TEXT_LIMIT))
            .filter(|text| !text.is_empty())
    } else {
        None
    };
    Ok(Finished {
        is_error,
        subtype: value["subtype"].as_str().unwrap_or("unknown").to_owned(),
        session_id,
        output,
        error_text,
        terminal_reason: value["terminal_reason"].as_str().map(str::to_owned),
        user_message_uuids: value["user_message_uuids"]
            .as_array()
            .map(|uuids| {
                uuids
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn expected() -> Expected<'static> {
        Expected {
            session_id: "s1",
            models: &["claude-haiku-5-5"],
            minimum_version: "2.1.293",
            tools: &["Read", "Grep", "Glob"],
            mcp_servers: &[],
            permission_mode: PermissionMode::Default,
        }
    }

    fn init() -> Value {
        json!({"type":"system","subtype":"init","session_id":"s1","model":"claude-haiku-5-5",
            "permissionMode":"default","tools":["Glob","Grep","Read"],"mcp_servers":[],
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
            (
                "/tools",
                json!(["Read", "Grep", "Glob", "Bash"]),
                "extra tools Bash",
            ),
            ("/tools", json!(["Read", "Grep"]), "missing tools Glob"),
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

    /// SPEC-016 DD-08, SCN-309: a session reporting Bash for a turn without the commands setting
    /// is refused; the commands grant expects it, and the edit-tools grant expects Edit and Write.
    #[test]
    fn verify_init_refuses_bash_without_the_setting() {
        use super::super::invocation::Grant;
        let workspace = std::path::Path::new("/w");
        let scratch = std::path::Path::new("/s");
        let tools = |grant: Grant<'_>| Expected {
            tools: grant.tools(),
            ..expected()
        };
        let edit_tools = tools(Grant::EditTools { workspace, scratch });
        let scratch_only = tools(Grant::ScratchOnly { scratch });
        let commands = tools(Grant::Commands {
            workspace,
            scratch,
            sandbox: None,
        });
        let mut report = init();
        report["tools"] = json!(["Bash", "Edit", "Glob", "Grep", "Read", "Write"]);
        let error = verify_init(&report, &edit_tools).unwrap_err().to_string();
        assert!(error.contains("extra tools Bash"), "{error}");
        verify_init(&report, &commands).unwrap();
        report["tools"] = json!(["Edit", "Glob", "Grep", "Read", "Write"]);
        verify_init(&report, &edit_tools).unwrap();
        // SPEC-026 D3: a grant without a workspace still has the edit tools, for scratch.
        verify_init(&report, &scratch_only).unwrap();
        let error = verify_init(&report, &commands).unwrap_err().to_string();
        assert!(error.contains("missing tools Bash"), "{error}");
        // SPEC-026 D1: no structured-output tool is expected any more.
        report["tools"] = json!(["Edit", "Glob", "Grep", "Read", "StructuredOutput", "Write"]);
        let error = verify_init(&report, &edit_tools).unwrap_err().to_string();
        assert!(error.contains("extra tools StructuredOutput"), "{error}");
    }

    /// The session must report the mode the turn passed. Asking for `auto` (Auto review) and
    /// getting another mode means auto mode is not available to the account or model, which
    /// refuses the turn naming the choices to make instead.
    #[test]
    fn init_expects_the_chosen_permission_mode() {
        let mut report = init();
        report["permissionMode"] = json!("auto");
        assert!(verify_init(&report, &expected()).is_err());
        report["permissionMode"] = json!("default");
        verify_init(&report, &expected()).unwrap();
        report["permissionMode"] = json!("dontAsk");
        let error = verify_init(&report, &expected()).unwrap_err().to_string();
        assert!(error.contains("permission mode"), "{error}");

        let auto = Expected {
            permission_mode: PermissionMode::Auto,
            ..expected()
        };
        report["permissionMode"] = json!("auto");
        verify_init(&report, &auto).unwrap();
        report["permissionMode"] = json!("default");
        let error = verify_init(&report, &auto).unwrap_err().to_string();
        assert!(
            error.contains("auto mode is not available")
                && error.contains("Choose Ask or Full access for this discussion"),
            "{error}"
        );

        let full = Expected {
            permission_mode: PermissionMode::Bypass,
            ..expected()
        };
        let error = verify_init(&report, &full).unwrap_err().to_string();
        assert!(error.contains("did not enable Full access"), "{error}");
        report["permissionMode"] = json!("bypassPermissions");
        verify_init(&report, &full).unwrap();
    }

    /// SPEC-026 D5, D6: the session must report exactly the turn's tools, the question tool
    /// always and the web tools only with web access on; a hook callback decodes as a control
    /// request and a refused control request names its reason.
    #[test]
    fn init_expects_the_turn_tools_and_control_requests_decode() {
        let workspace = std::path::Path::new("/w");
        let scratch = std::path::Path::new("/s");
        let grant = super::super::invocation::Grant::EditTools { workspace, scratch };
        let off = super::super::invocation::turn_tools(grant, false);
        let on = super::super::invocation::turn_tools(grant, true);
        let mut report = init();
        report["tools"] = json!([
            "AskUserQuestion",
            "Task",
            "Edit",
            "Glob",
            "Grep",
            "Read",
            "WebFetch",
            "WebSearch",
            "Write"
        ]);
        verify_init(
            &report,
            &Expected {
                tools: &on,
                ..expected()
            },
        )
        .unwrap();
        let error = verify_init(
            &report,
            &Expected {
                tools: &off,
                ..expected()
            },
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("extra tools WebFetch, WebSearch"), "{error}");
        report["tools"] = json!(["Edit", "Glob", "Grep", "Read", "Write"]);
        let error = verify_init(
            &report,
            &Expected {
                tools: &off,
                ..expected()
            },
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("missing tools AskUserQuestion"), "{error}");

        let mut stream = Stream::default();
        let callback = json!({"type": "control_request", "request_id": "r1", "request": {
            "subtype": "hook_callback", "callback_id": "ask_hook",
            "input": {"tool_name": "AskUserQuestion"}}});
        assert_eq!(
            stream.line(&callback, &expected(), 0).unwrap(),
            Line::ControlRequest {
                request_id: "r1".into(),
                request: callback["request"].clone()
            }
        );
        let withdrawn = json!({"type": "control_cancel_request", "request_id": "r1"});
        assert_eq!(
            stream.line(&withdrawn, &expected(), 0).unwrap(),
            Line::ControlCancel {
                request_id: "r1".into()
            }
        );
        let refused = json!({"type": "control_response", "response": {"subtype": "error",
            "request_id": "peer-spec-hooks", "error": "no hooks"}});
        assert_eq!(
            stream.line(&refused, &expected(), 0).unwrap(),
            Line::ControlResponse {
                request_id: "peer-spec-hooks".into(),
                cancelled: None,
                error: Some("no hooks".into())
            }
        );
    }

    /// SPEC-026 D6 (probe 4): web searches and fetches are work steps naming the query and URL;
    /// SPEC-035 D7: PeerSpec's look names the screen, another MCP tool is no step.
    #[test]
    fn web_tool_calls_are_work_steps_with_their_query_and_url() {
        let mut stream = Stream::default();
        let assistant = json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[
            {"type":"tool_use","id":"search","name":"WebSearch","input":{"query":"Rust 1.0 release date"}},
            {"type":"tool_use","id":"fetch","name":"WebFetch","input":{"url":"https://example.com/a","prompt":"Summarize"}},
            {"type":"tool_use","id":"ask","name":"AskUserQuestion","input":{"questions":[]}},
            {"type":"tool_use","id":"look","name":"mcp__peerspec__look_at_design","input":{"screen":"designs/home.html"}},
            {"type":"tool_use","id":"other","name":"mcp__docs__look_at_design","input":{"screen":"x"}}
        ]}});
        let Line::WorkSteps(steps) = stream.line(&assistant, &expected(), 0).unwrap() else {
            panic!("web tools not reported");
        };
        let reported: Vec<(Kind, &str, Option<&str>)> = steps
            .iter()
            .map(|step| (step.kind, step.label.as_str(), step.detail.as_deref()))
            .collect();
        assert_eq!(
            reported,
            [
                (
                    Kind::WebSearch,
                    "Rust 1.0 release date",
                    Some("Rust 1.0 release date")
                ),
                (
                    Kind::WebFetch,
                    "https://example.com/a",
                    Some("https://example.com/a")
                ),
                (
                    Kind::ViewedImage,
                    "designs/home.html",
                    Some(observations::PENDING)
                ),
            ]
        );
        let result = json!({"type":"user","message":{"content":[
            {"type":"tool_result","tool_use_id":"other","content":[{"type":"text","text":"{\"peerspec_observation\":9}"}]},
            {"type":"tool_result","tool_use_id":"look","content":[{"type":"text","text":"{\"peerspec_observation\":7}"}]}
        ]}});
        let Line::WorkSteps(steps) = stream.line(&result, &expected(), 0).unwrap() else {
            panic!("tool results not reported");
        };
        assert!(steps[0].detail.is_none());
        assert_eq!(steps[1].detail.as_deref(), Some("Peer Spec observation: 7"));
    }

    /// The preview preserves streamed answer content; it
    /// ignores sub-agent events and tolerates unknown lines; the result's text is the output.
    #[test]
    fn the_preview_preserves_the_streamed_answer() {
        let mut stream = Stream::default();
        let start = json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_start","index":1,
            "content_block":{"type":"text","text":""}}});
        assert_eq!(stream.line(&start, &expected(), 0).unwrap(), Line::Other);
        for chunk in ["## Blue", " heron\n<!-- peer"] {
            let delta = json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","index":1,
                "delta":{"type":"text_delta","text":chunk}}});
            assert_eq!(
                stream.line(&delta, &expected(), 0).unwrap(),
                Line::Preview(Vec::new())
            );
        }
        assert_eq!(stream.preview(), "## Blue heron\n<!-- peer");
        let trailer = json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","index":1,
            "delta":{"type":"text_delta","text":"-spec\nreply: Yes\n-->"}}});
        assert_eq!(
            stream.line(&trailer, &expected(), 0).unwrap(),
            Line::Preview(Vec::new())
        );
        assert_eq!(
            stream.preview(),
            "## Blue heron\n<!-- peer-spec\nreply: Yes\n-->"
        );
        let nested = json!({"type":"stream_event","parent_tool_use_id":"toolu_1","event":{"type":"content_block_delta","index":1,
            "delta":{"type":"text_delta","text":"x"}}});
        assert_eq!(stream.line(&nested, &expected(), 0).unwrap(), Line::Other);
        // Only the end of the model's turn closes steering; a tool call's stop does not.
        for (reason, line) in [("tool_use", Line::Other), ("end_turn", Line::Answering)] {
            let stop = json!({"type":"stream_event","parent_tool_use_id":null,
                "event":{"type":"message_delta","delta":{"stop_reason":reason}}});
            assert_eq!(stream.line(&stop, &expected(), 0).unwrap(), line);
        }
        assert_eq!(
            stream
                .line(&json!({"type":"rate_limit_event"}), &expected(), 0)
                .unwrap(),
            Line::Other
        );
        let result = json!({"type":"result","subtype":"success","is_error":false,"session_id":"s1",
            "result":"## Blue heron\n<!-- peer-spec\nreply: Yes\n-->"});
        let Line::Finished(finished) = stream.line(&result, &expected(), 0).unwrap() else {
            panic!("a result ends the turn");
        };
        assert_eq!(
            finished.output.as_deref(),
            Some("## Blue heron\n<!-- peer-spec\nreply: Yes\n-->")
        );
    }

    /// SPEC-034 D5: each text block is a message. One before the turn's last becomes a commentary
    /// step once a later block has text, placed where it began, before the work that followed it;
    /// the last block, which the result carries, never does.
    #[test]
    fn earlier_text_blocks_become_commentary_and_the_last_does_not() {
        let mut stream = Stream::default();
        let event =
            |event: Value| json!({"type":"stream_event","parent_tool_use_id":null,"event":event});
        let block = |stream: &mut Stream, text: &str, steps: usize| {
            let start = event(
                json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            );
            assert_eq!(
                stream.line(&start, &expected(), steps).unwrap(),
                Line::Other
            );
            let delta = event(
                json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":text}}),
            );
            stream.line(&delta, &expected(), steps).unwrap()
        };
        assert_eq!(
            block(&mut stream, "Now check the variant.", 0),
            Line::Preview(Vec::new())
        );
        // A thinking block between the messages is its own reasoning step, recorded before the
        // next message begins.
        let thinking = event(
            json!({"type":"content_block_start","index":1,"content_block":{"type":"thinking","thinking":"Plan."}}),
        );
        assert!(matches!(
            stream.line(&thinking, &expected(), 0).unwrap(),
            Line::WorkSteps(_)
        ));
        assert_eq!(block(&mut stream, "  ", 1), Line::Other);
        let Line::Preview(steps) = block(&mut stream, "I refined the stock shelf.", 1) else {
            panic!("the last message changes the preview");
        };
        assert_eq!(steps.len(), 1);
        assert_eq!(
            steps[0].position, 0,
            "the commentary precedes the reasoning step"
        );
        let step = &steps[0].update;
        assert_eq!(step.kind, Kind::Commentary);
        assert_eq!(step.detail.as_deref(), Some("Now check the variant."));
        assert!(step.started && step.ended);
        assert_eq!(stream.preview(), "I refined the stock shelf.");
        let more = event(
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":" Done."}}),
        );
        assert_eq!(
            stream.line(&more, &expected(), 2).unwrap(),
            Line::Preview(Vec::new())
        );
    }

    /// A failed turn keeps Claude Code's own explanation on one line, and never as output.
    #[test]
    fn an_error_result_keeps_its_explanation() {
        let mut stream = Stream::default();
        let result = json!({"type":"result","subtype":"success","is_error":true,"session_id":"s1",
            "terminal_reason":"api_error","result":"API Error:\n  token refresh failed"});
        let Line::Finished(finished) = stream.line(&result, &expected(), 0).unwrap() else {
            panic!("a result ends the turn");
        };
        assert_eq!(finished.output, None);
        assert_eq!(
            finished.error_text.as_deref(),
            Some("API Error: token refresh failed")
        );
    }

    /// SPEC-012 D6: usage is captured from an assistant line that is returned as work steps;
    /// sub-agent usage is ignored; the window is the effective model's; a malformed usage keeps
    /// the previous one; limit events become `RateLimit` and unknown ones stay `Other`.
    #[test]
    fn usage_is_captured_before_tool_lines_and_limit_events_are_typed() {
        let mut stream = Stream::default();
        assert_eq!(stream.usage_report("claude-haiku-5-5"), None);
        let assistant = json!({"type":"assistant","parent_tool_use_id":null,"message":{
            "content":[{"type":"tool_use","id":"toolu_1","name":"Read","input":{"file_path":"README.md"}}],
            "usage":{"input_tokens":1200,"cache_read_input_tokens":30000,"cache_creation_input_tokens":800,"output_tokens":300}}});
        assert!(matches!(
            stream.line(&assistant, &expected(), 0).unwrap(),
            Line::WorkSteps(_)
        ));
        let subagent = json!({"type":"assistant","parent_tool_use_id":"toolu_1","message":{
            "content":[{"type":"text","text":"x"}],
            "usage":{"input_tokens":900000,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}});
        stream.line(&subagent, &expected(), 0).unwrap();
        let malformed = json!({"type":"assistant","parent_tool_use_id":null,"message":{
            "content":[{"type":"text","text":"x"}],"usage":{"input_tokens":"many"}}});
        stream.line(&malformed, &expected(), 0).unwrap();
        let report = stream.usage_report("claude-haiku-5-5").unwrap();
        assert_eq!(report.footprint_tokens, 32_000);
        assert_eq!(
            report.window_tokens, None,
            "no result reported a window yet"
        );
        assert_eq!(report.session_cost, None, "no result reported a cost yet");
        let result = json!({"type":"result","subtype":"success","is_error":false,"session_id":"s1",
            "result":"done","usage":{"input_tokens":99999999},"total_cost_usd":0.0824451,
            "modelUsage":{"claude-haiku-5-5":{"contextWindow":200000},"claude-opus-5-5":{"contextWindow":1}}});
        assert!(matches!(
            stream.line(&result, &expected(), 0).unwrap(),
            Line::Finished(_)
        ));
        let report = stream.usage_report("claude-haiku-5-5").unwrap();
        assert_eq!(report.window_tokens, Some(200_000));
        assert_eq!(report.session_cost.unwrap().amount, "0.0824451");
        assert!(report.approximate);
        let event = json!({"type":"rate_limit_event","rate_limit_info":{"status":"allowed",
            "resetsAt":1760000000,"rateLimitType":"five_hour"},"session_id":"s1"});
        let Line::RateLimit(bucket) = stream.line(&event, &expected(), 0).unwrap() else {
            panic!("a limit event is typed");
        };
        assert_eq!(bucket.id.as_deref(), Some("five_hour"));
        assert_eq!(
            stream
                .line(
                    &json!({"type":"rate_limit_event","rate_limit_info":{"other":1}}),
                    &expected(),
                    0
                )
                .unwrap(),
            Line::Other
        );
    }

    #[test]
    fn claude_work_steps_capture_named_tools_and_explicit_results_without_completed_thinking_or_contents()
     {
        let fixture = crate::review::test_support::ProposalFixture::new();
        let app = fixture.app();
        let mut capture = crate::agent::work_steps::begin(&app.core, &fixture.run_id).unwrap();
        let mut stream = Stream::default();
        let assistant = json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[
            {"type":"thinking","thinking":"PRIVATE RAW THINKING","signature":"PRIVATE SIGNATURE"},
            {"type":"tool_use","id":"read","name":"Read","input":{"file_path":"requirements.md"}},
            {"type":"tool_use","id":"grep","name":"Grep","input":{"pattern":"REQ-099","path":"."}},
            {"type":"tool_use","id":"glob","name":"Glob","input":{"pattern":"**/*.rs"}},
            {"type":"tool_use","id":"bash","name":"Bash","input":{"command":"cargo test"}},
            {"type":"tool_use","id":"edit","name":"Edit","input":{"file_path":"requirements.md","old_string":"PRIVATE OLD TEXT","new_string":"PRIVATE NEW TEXT"}},
            {"type":"tool_use","id":"write","name":"Write","input":{"file_path":"scratch/draft.md","content":"PRIVATE FILE CONTENT"}}
        ]}});
        let Line::WorkSteps(steps) = stream.line(&assistant, &expected(), 0).unwrap() else {
            panic!("tools not reported");
        };
        capture.record(&app.core, &fixture.run_id, steps).unwrap();
        let result = json!({"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"bash","content":"PRIVATE OUTPUT","is_error":true}]},"tool_use_result":{"exit_code":2}});
        let Line::WorkSteps(steps) = stream.line(&result, &expected(), 0).unwrap() else {
            panic!("result not reported");
        };
        capture.record(&app.core, &fixture.run_id, steps).unwrap();
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        assert_eq!(
            steps.iter().map(|step| step.kind).collect::<Vec<_>>(),
            [
                Kind::FileRead,
                Kind::Search,
                Kind::Search,
                Kind::Command,
                Kind::FileEdit,
                Kind::FileEdit
            ]
        );
        assert_eq!(
            steps[3].detail.as_deref(),
            Some("cargo test\nExit status: 2")
        );
        assert!(steps[3].ended_at.is_some());
        assert!(steps[0].ended_at.is_none());
        assert!(!serde_json::to_string(&steps).unwrap().contains("PRIVATE"));
        let nested = json!({"type":"assistant","parent_tool_use_id":"other","message":{"content":[{"type":"tool_use","id":"nested","name":"Read","input":{"file_path":"other.md"}}]}});
        assert_eq!(stream.line(&nested, &expected(), 0).unwrap(), Line::Other);
    }

    /// The shapes Claude Code 2.1.358 reports for a foreground subagent.
    #[test]
    fn a_subagents_messages_are_its_own_work_and_never_the_answer() {
        let fixture = crate::review::test_support::ProposalFixture::new();
        let app = fixture.app();
        let mut capture = crate::agent::work_steps::begin(&app.core, &fixture.run_id).unwrap();
        let mut stream = Stream::default();
        for line in [
            json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[
                {"type":"tool_use","id":"agent","name":"Agent","input":{
                    "description":"Read the word","subagent_type":"general-purpose","prompt":"PRIVATE PROMPT"}}]}}),
            json!({"type":"user","uuid":"u1","parent_tool_use_id":"agent","message":{"content":[
                {"type":"text","text":"PRIVATE PROMPT"}]}}),
            json!({"type":"assistant","uuid":"u2","parent_tool_use_id":"agent","message":{"content":[
                {"type":"text","text":"Reading the file."}]}}),
            json!({"type":"assistant","uuid":"u3","parent_tool_use_id":"agent","message":{"content":[
                {"type":"tool_use","id":"read","name":"Read","input":{"file_path":"a.txt"}}]}}),
            json!({"type":"user","uuid":"u4","parent_tool_use_id":"agent","message":{"content":[
                {"type":"tool_result","tool_use_id":"read","content":"PRIVATE OUTPUT"}]}}),
            json!({"type":"system","subtype":"task_notification","tool_use_id":"agent",
                "status":"completed","summary":"The word is **banana**."}),
            json!({"type":"user","parent_tool_use_id":null,"message":{"content":[
                {"type":"tool_result","tool_use_id":"agent","content":"PRIVATE OUTPUT"}]}}),
        ] {
            match stream.line(&line, &expected(), 0).unwrap() {
                Line::WorkSteps(steps) => {
                    capture.record(&app.core, &fixture.run_id, steps).unwrap();
                }
                other => assert_eq!(other, Line::Other),
            }
        }
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(
            (steps[0].kind, steps[0].label.as_str()),
            (Kind::Subagent, "Read the word")
        );
        assert!(steps[0].ended_at.is_some());
        let child = &steps[0].subagents.as_ref().unwrap()[0];
        assert_eq!(child.status, Some(RunSubagentStatus::Completed));
        assert_eq!(
            child
                .steps
                .iter()
                .map(|step| (step.kind, step.detail.as_deref().unwrap_or(&step.label)))
                .collect::<Vec<_>>(),
            [
                (Kind::Commentary, "Reading the file."),
                (Kind::FileRead, "a.txt"),
                (Kind::Commentary, "The word is **banana**.")
            ]
        );
        assert!(child.steps.iter().all(|step| step.ended_at.is_some()));
        assert!(!serde_json::to_string(&steps).unwrap().contains("PRIVATE"));
    }

    #[test]
    fn claude_work_steps_stream_arguments_without_inventing_execution_completion() {
        let mut stream = Stream::default();
        let start = json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"r1","name":"Read","input":{}}}});
        let Line::WorkSteps(steps) = stream.line(&start, &expected(), 0).unwrap() else {
            panic!("missing start");
        };
        assert!(steps[0].started);
        let delta = json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"file_path\":\"requirements.md\"}"}}});
        assert_eq!(stream.line(&delta, &expected(), 0).unwrap(), Line::Other);
        let stop = json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_stop","index":1}});
        let Line::WorkSteps(steps) = stream.line(&stop, &expected(), 0).unwrap() else {
            panic!("missing arguments");
        };
        assert_eq!(steps[0].label, "requirements.md");
        assert!(!steps[0].ended);
        let unknown_exit = json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"r1","is_error":false,"content":"exit 0"}]}});
        let Line::WorkSteps(steps) = stream.line(&unknown_exit, &expected(), 0).unwrap() else {
            panic!("missing result");
        };
        assert_eq!(
            steps[0].detail, None,
            "a successful tool result is not a reported exit code"
        );
        assert!(steps[0].ended);
    }

    #[test]
    fn claude_thinking_streams_as_a_reasoning_step_and_redacted_thinking_stays_hidden() {
        let fixture = crate::review::test_support::ProposalFixture::new();
        let app = fixture.app();
        let mut capture = crate::agent::work_steps::begin(&app.core, &fixture.run_id).unwrap();
        let mut stream = Stream::default();
        let events = [
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"**Checking** the "}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"retry rules"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"PRIVATE SIGNATURE"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"redacted_thinking","data":"PRIVATE REDACTED"}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"thinking_delta","thinking":"PRIVATE REDACTED DELTA"}}),
            json!({"type":"content_block_stop","index":1}),
        ];
        for event in events {
            let line = json!({"type":"stream_event","parent_tool_use_id":null,"event":event});
            if let Line::WorkSteps(steps) = stream.line(&line, &expected(), 0).unwrap() {
                capture.record(&app.core, &fixture.run_id, steps).unwrap();
            }
        }
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].kind, Kind::ReasoningSummary);
        assert_eq!(
            steps[0].detail.as_deref(),
            Some("**Checking** the retry rules")
        );
        assert!(steps[0].started_at.is_some() && steps[0].ended_at.is_some());
        assert!(!serde_json::to_string(&steps).unwrap().contains("PRIVATE"));
    }

    /// The stream events of one main-conversation message of `model`: each block's type and its
    /// text in the chunks it arrives in; a `tool_use` names its file.
    fn message(model: &str, blocks: &[(&str, &[&str])]) -> Vec<Value> {
        let mut events = vec![json!({"type":"message_start","message":{"model":model}})];
        for (index, (kind, chunks)) in blocks.iter().enumerate() {
            let block = match *kind {
                "tool_use" => json!({"type":kind,"id":chunks[0],"name":"Read",
                    "input":{"file_path":chunks[0]}}),
                _ => json!({"type":kind,*kind:""}),
            };
            events.push(json!({"type":"content_block_start","index":index,"content_block":block}));
            if *kind != "tool_use" {
                events.extend(chunks.iter().map(|chunk| {
                    json!({"type":"content_block_delta","index":index,
                        "delta":{"type":format!("{kind}_delta"),*kind:chunk}})
                }));
            }
            events.push(json!({"type":"content_block_stop","index":index}));
        }
        events
            .into_iter()
            .map(|event| json!({"type":"stream_event","parent_tool_use_id":null,"event":event}))
            .collect()
    }

    /// Records `lines` as a turn does; its steps as (kind, text).
    fn recorded(stream: &mut Stream, lines: &[Value]) -> Vec<(Kind, String)> {
        let fixture = crate::review::test_support::ProposalFixture::new();
        let app = fixture.app();
        let mut capture = crate::agent::work_steps::begin(&app.core, &fixture.run_id).unwrap();
        for line in lines {
            match stream.line(line, &expected(), capture.len()).unwrap() {
                Line::WorkSteps(steps) => capture.record(&app.core, &fixture.run_id, steps),
                Line::Preview(steps) => capture.insert(&app.core, &fixture.run_id, steps),
                _ => Ok(()),
            }
            .unwrap();
        }
        capture.flush(&app.core, &fixture.run_id).unwrap();
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        steps
            .into_iter()
            .flat_map(|step| match step.subagents {
                Some(children) => children.into_iter().flat_map(|child| child.steps).collect(),
                None => vec![step],
            })
            .map(|step| (step.kind, step.detail.unwrap_or(step.label)))
            .collect()
    }

    #[test]
    fn text_beside_hidden_reasoning_is_commentary_in_its_place() {
        let mut stream = Stream::default();
        let mut lines = message(
            "current",
            &[
                ("thinking", &[""]),
                ("thinking", &["", "The limit is ", "set **twice**.", "\n\n"]),
                ("tool_use", &["a.md"]),
            ],
        );
        lines.extend(message(
            "current",
            &[
                ("thinking", &["Only totals have lines."]),
                ("text", &["I changed ", "nothing."]),
            ],
        ));
        assert_eq!(
            recorded(&mut stream, &lines),
            [
                (Kind::Commentary, "The limit is set **twice**.\n\n".into()),
                (Kind::FileRead, "a.md".into()),
                (Kind::Commentary, "Only totals have lines.".into()),
            ],
            "no row for the empty block, and the answer is no step"
        );
        assert_eq!(stream.preview(), "I changed nothing.");
        // What the process learned holds for its next turn, which can open with an update.
        let mut next = Stream::knowing(stream.into_hidden_reasoning());
        assert_eq!(
            recorded(
                &mut next,
                &message("current", &[("thinking", &["Reading it again."])])
            ),
            [(Kind::Commentary, "Reading it again.".into())]
        );
    }

    /// A streaming update is never "in progress", also when the turn stops inside it, and is
    /// kept up to the bound of commentary.
    #[test]
    fn a_progress_update_streams_as_commentary_from_its_first_text() {
        let mut stream = Stream::knowing(["current".to_owned()].into());
        let long = "word ".repeat(1200);
        let lines = message("current", &[("thinking", &["Found ", &long])]);
        let mut steps = Vec::new();
        for line in &lines[..lines.len() - 1] {
            if let Line::WorkSteps(new) = stream.line(line, &expected(), 0).unwrap() {
                steps.extend(new);
            }
        }
        assert_eq!(steps.len(), 2, "nothing shows before the first text");
        assert!(steps.iter().all(|step| step.kind == Kind::Commentary));
        assert!(steps[0].started && steps[0].ended);
        assert_eq!(
            recorded(
                &mut Stream::knowing(["current".to_owned()].into()),
                &lines[..lines.len() - 1]
            ),
            [(Kind::Commentary, format!("Found {long}"))]
        );
    }

    #[test]
    fn thinking_text_stays_a_thought_until_its_model_hides_reasoning() {
        let summaries = [
            ("thinking", &["Compare both."][..]),
            ("tool_use", &["a.md"]),
        ];
        let mut lines = message("summarized", &summaries);
        lines.extend(message("summarized", &summaries[..1]));
        // Another model's empty block says nothing about this one's text, nor does an unnamed one's.
        lines.extend(message("current", &[("thinking", &[""])]));
        lines.extend(message("", &[("thinking", &[""])]));
        lines.extend(message("", &summaries[..1]));
        lines.extend(message("summarized", &summaries[..1]));
        assert_eq!(
            recorded(&mut Stream::default(), &lines),
            [
                (Kind::ReasoningSummary, "Compare both.".into()),
                (Kind::FileRead, "a.md".into()),
                (Kind::ReasoningSummary, "Compare both.".into()),
                (Kind::ReasoningSummary, "Compare both.".into()),
                (Kind::ReasoningSummary, "Compare both.".into()),
            ]
        );
        assert_eq!(
            recorded(
                &mut Stream::default(),
                &message(
                    "current",
                    &[
                        ("thinking", &["First."]),
                        ("thinking", &[""]),
                        ("thinking", &["Second."])
                    ]
                )
            ),
            [
                (Kind::ReasoningSummary, "First.".into()),
                (Kind::Commentary, "Second.".into()),
            ],
            "text before any empty block is unproven"
        );
    }

    #[test]
    fn a_subagents_progress_updates_are_its_commentary() {
        let own = |uuid: &str, model: &str, text: &str| {
            json!({"type":"assistant","uuid":uuid,"parent_tool_use_id":"agent","message":{
                "model":model,"content":[{"type":"thinking","thinking":text,"signature":"s"}]}})
        };
        let mut lines = message("current", &[("thinking", &[""])]);
        lines.extend([
            json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[
                {"type":"tool_use","id":"agent","name":"Agent","input":{"description":"Look"}}]}}),
            own("u1", "current", "The parent's model hides reasoning."),
            own("u2", "other", "A summary."),
            own("u3", "other", ""),
            own("u4", "other", "Found it.\n\n"),
        ]);
        assert_eq!(
            recorded(&mut Stream::default(), &lines),
            [
                (
                    Kind::Commentary,
                    "The parent's model hides reasoning.".into()
                ),
                (Kind::ReasoningSummary, "A summary.".into()),
                (Kind::Commentary, "Found it.".into()),
            ]
        );
    }

    #[test]
    fn claude_work_steps_bound_partial_arguments_and_wait_for_authoritative_metadata() {
        let mut stream = Stream::default();
        let start = json!({"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"w1","name":"Write","input":{}}}});
        stream.line(&start, &expected(), 0).unwrap();
        let delta = json!({"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"x".repeat(20000)}}});
        stream.line(&delta, &expected(), 0).unwrap();
        assert!(stream.tools[&1].input.is_none());
        let stop = json!({"type":"stream_event","event":{"type":"content_block_stop","index":1}});
        assert_eq!(stream.line(&stop, &expected(), 0).unwrap(), Line::Other);
        assert!(stream.tools.is_empty());
        let assistant = json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"w1","name":"Write","input":{"file_path":"draft.md","content":"x".repeat(20000)}}]}});
        let Line::WorkSteps(steps) = stream.line(&assistant, &expected(), 0).unwrap() else {
            panic!("missing completed metadata");
        };
        assert_eq!(steps[0].label, "draft.md");
        assert_eq!(steps[0].detail, None);
    }

    /// SPEC-031 §5: with an extension's server passed, `system/init` may report exactly that
    /// server, connected, and its `mcp__<server>__<tool>` tools besides the turn's own; another
    /// server, a tool of another server or a server that did not connect still refuses the turn.
    /// Without extension servers, the extension's server is as foreign as any other.
    #[test]
    fn init_accepts_exactly_the_extension_servers_and_their_tools() {
        let servers = [McpServer::stdio(
            "peerspec-flow".into(),
            "/extensions/flow/event-demo".into(),
            vec!["mcp".into(), "--root".into(), "/copy".into()],
        )];
        let with_servers = Expected {
            mcp_servers: &servers,
            ..expected()
        };
        let mut report = init();
        report["mcp_servers"] = json!([{"name": "peerspec-flow", "status": "connected"}]);
        report["tools"] = json!(["Glob", "Grep", "Read", "mcp__peerspec-flow__flow_read"]);
        verify_init(&report, &with_servers).unwrap();
        let error = verify_init(&report, &expected()).unwrap_err().to_string();
        assert!(
            error.contains("extra tools mcp__peerspec-flow__flow_read"),
            "{error}"
        );
        for (pointer, value, named) in [
            (
                "/mcp_servers",
                json!([{"name": "peerspec-flow", "status": "connected"},
                    {"name": "managed", "status": "connected"}]),
                "1 MCP server(s)",
            ),
            (
                "/mcp_servers",
                json!([{"name": "peerspec-flow", "status": "failed"}]),
                "peerspec-flow is failed",
            ),
            (
                "/tools",
                json!(["Glob", "Grep", "Read", "mcp__managed__read"]),
                "extra tools mcp__managed__read",
            ),
            (
                "/tools",
                json!(["Glob", "Grep", "Read", "mcp__peerspec-flowx__read"]),
                "extra tools mcp__peerspec-flowx__read",
            ),
            (
                "/tools",
                json!(["Glob", "Grep", "Read", "mcp__peerspec-flow__"]),
                "extra tools mcp__peerspec-flow__",
            ),
        ] {
            let mut changed = report.clone();
            *changed.pointer_mut(pointer).unwrap() = value;
            let error = verify_init(&changed, &with_servers)
                .unwrap_err()
                .to_string();
            assert!(error.contains(named), "{pointer}: {error}");
        }
    }

    /// SPEC-031 §5 (D6): the context boundary records the extension servers only when there are
    /// any, so a context bound without them keeps its boundary and a changed set refuses it.
    #[test]
    fn the_claude_code_boundary_holds_the_extension_servers_only_when_there_are_any() {
        let policy = crate::agent::policy::ContainmentPolicy {
            denied_reads: vec![std::path::PathBuf::from("/home/a/.ssh")],
        };
        let boundary = |servers: &[McpServer]| {
            super::super::turn::boundary(
                std::path::Path::new("/copy"),
                std::path::Path::new("/repo"),
                None,
                &policy,
                servers,
                crate::agent::Access::ASK,
            )
        };
        let without = boundary(&[]);
        assert_eq!(
            without
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            [
                "contract",
                "policy_version",
                "provider",
                "repository_root",
                "settings_digest",
                "working_directory"
            ]
        );
        let server = |name: &str| {
            McpServer::stdio(
                name.into(),
                "/extensions/x".into(),
                vec!["mcp".into(), "--root".into(), "/copy".into()],
            )
        };
        let one = boundary(&[server("peerspec-flow")]);
        assert_eq!(one["mcp_servers"], json!(["peerspec-flow"]));
        assert_ne!(one, without);
        assert_ne!(
            boundary(&[server("peerspec-flow"), server("peerspec-other")]),
            one
        );
    }

    #[test]
    fn edits_are_reported_whole_also_from_an_unshown_subagent_and_withdrawn_when_they_fail() {
        let mut stream = Stream::default();
        let long = format!("/spec/{}.md", "a".repeat(300));
        let message = |kind: &str, parent: Value, block: Value| json!({"type":kind,"uuid":"u","parent_tool_use_id":parent,"message":{"content":[block]}});
        let edit = json!({"type":"tool_use","id":"edit","name":"Edit","input":{"file_path":long}});
        let steps = stream.work_steps(&message("assistant", Value::Null, edit));
        assert_eq!(steps[0].edits, FileEdits::paths([long.as_str()]));
        let failed = json!({"type":"tool_result","tool_use_id":"edit","is_error":true});
        let steps = stream.work_steps(&message("user", Value::Null, failed));
        assert_eq!(steps[0].edits, FileEdits::NotWritten);
        let notebook = json!({"type":"tool_use","id":"nested","name":"NotebookEdit","input":{"notebook_path":"/spec/n.ipynb"}});
        let steps = stream.work_steps(&message("assistant", json!("unknown"), notebook));
        assert_eq!(steps[0].edits, FileEdits::paths(["/spec/n.ipynb"]));
    }
}
