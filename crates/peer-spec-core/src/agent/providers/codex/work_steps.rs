//! Codex app-server work metadata. Raw reasoning, command output and file diffs never enter evidence.
use crate::agent::output::segments::commentary_step;
use crate::agent::work_steps::{DETAIL_LIMIT, RunWorkStepKind as Kind, StepUpdate, bounded};
use serde_json::Value;

/// Decodes only item lifecycle and summary events; the session has already verified turn ownership.
pub(super) fn notification(method: &str, params: &Value) -> Vec<StepUpdate> {
    if method == "item/reasoning/summaryTextDelta" || method == "item/reasoning/summaryPartAdded" {
        let Some(id) = params["itemId"]
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= 1024)
        else {
            return Vec::new();
        };
        let detail = if method.ends_with("summaryPartAdded") {
            Some("\n")
        } else {
            params["delta"].as_str()
        };
        return detail
            .map(|detail| {
                vec![step(
                    id,
                    Kind::ReasoningSummary,
                    "Reasoning summary",
                    Some(detail.to_owned()),
                    method.ends_with("summaryTextDelta"),
                    false,
                    true,
                )]
            })
            .unwrap_or_default();
    }
    if !matches!(method, "item/started" | "item/completed") {
        return Vec::new();
    }
    let item = &params["item"];
    let Some(id) = item["id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 1024)
    else {
        return Vec::new();
    };
    let started = method == "item/started";
    let ended = method == "item/completed";
    let mut steps = Vec::new();
    match item["type"].as_str() {
        // A completed commentary message is a work step; the final answer is posted instead and
        // an asynchronous message is the person's (SPEC-034 D5).
        Some("agentMessage")
            if ended && item["phase"] == "commentary" && item["delivery"] != "async" =>
        {
            if let Some(text) = item["text"].as_str() {
                steps.extend(commentary_step(id.to_owned(), text));
            }
        }
        Some("reasoning") => {
            let summary = item["summary"].as_array().map(|parts| {
                parts
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|part| bounded(part, DETAIL_LIMIT))
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            steps.push(step(
                id,
                Kind::ReasoningSummary,
                "Reasoning summary",
                summary.filter(|summary| !summary.is_empty()),
                started,
                ended,
                false,
            ));
        }
        Some("commandExecution") => {
            if let Some(command) = item["command"].as_str() {
                let mut detail = bounded(command, DETAIL_LIMIT - 64);
                if let Some(code) = item["exitCode"].as_i64() {
                    detail.push_str(&format!("\nExit status: {code}"));
                } else if let Some(status) = item["status"].as_str() {
                    detail.push_str(&format!("\nStatus: {status}"));
                }
                steps.push(step(
                    id,
                    Kind::Command,
                    command,
                    Some(detail),
                    started,
                    ended,
                    false,
                ));
            }
            if let Some(actions) = item["commandActions"].as_array() {
                for (index, action) in actions.iter().take(200).enumerate() {
                    let identity = format!("{id}/action/{index}");
                    match action["type"].as_str() {
                        Some("read") => {
                            if let Some(path) = action["path"].as_str() {
                                steps.push(step(
                                    &identity,
                                    Kind::FileRead,
                                    path,
                                    None,
                                    started,
                                    ended,
                                    false,
                                ));
                            }
                        }
                        Some("search") => {
                            if let Some(query) = action["query"].as_str() {
                                steps.push(step(
                                    &identity,
                                    Kind::Search,
                                    query,
                                    action["path"].as_str().map(str::to_owned),
                                    started,
                                    ended,
                                    false,
                                ));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        Some("fileChange") => {
            if let Some(changes) = item["changes"].as_array() {
                for (index, change) in changes.iter().take(200).enumerate() {
                    if let Some(path) = change["path"].as_str() {
                        steps.push(step(
                            &format!("{id}/file/{index}"),
                            Kind::FileEdit,
                            path,
                            item["status"].as_str().map(str::to_owned),
                            started,
                            ended,
                            false,
                        ));
                    }
                }
            }
        }
        // Every query and opened page is listed in the run's details (SPEC-026 D6). The query is
        // empty on `item/started` and reported on `item/completed` (probe 4).
        Some("webSearch") => {
            let action = &item["action"];
            let (kind, target) = match action["type"].as_str() {
                Some("openPage" | "findInPage") => (Kind::WebFetch, action["url"].as_str()),
                _ => (
                    Kind::WebSearch,
                    item["query"]
                        .as_str()
                        .filter(|query| !query.is_empty())
                        .or_else(|| action["query"].as_str()),
                ),
            };
            if let Some(target) = target.filter(|target| !target.is_empty()) {
                steps.push(step(
                    id,
                    kind,
                    target,
                    Some(target.to_owned()),
                    started,
                    ended,
                    false,
                ));
            }
        }
        Some("imageView") => {
            if let Some(path) = item["path"].as_str() {
                steps.push(step(id, Kind::FileRead, path, None, started, ended, false));
            }
        }
        Some("mcpToolCall")
            if item["server"] == crate::agent::tools::SERVER_NAME
                && item["tool"] == crate::agent::tools::LOOK_TOOL =>
        {
            // Peer Spec's own look at a design (SPEC-035 D7): the transcript joins its picture.
            let screen = item["arguments"]["screen"].as_str().unwrap_or("design");
            steps.push(step(
                id,
                Kind::ViewedImage,
                screen,
                None,
                started,
                ended,
                false,
            ));
        }
        Some("mcpToolCall") => {
            if let (Some(server), Some(tool)) = (item["server"].as_str(), item["tool"].as_str()) {
                steps.push(step(
                    id,
                    Kind::ToolCall,
                    &format!("{server}/{tool}"),
                    item["status"].as_str().map(str::to_owned),
                    started,
                    ended,
                    false,
                ));
            }
        }
        Some("dynamicToolCall") => {
            if let Some(tool) = item["tool"].as_str() {
                steps.push(step(
                    id,
                    Kind::ToolCall,
                    tool,
                    item["status"].as_str().map(str::to_owned),
                    started,
                    ended,
                    false,
                ));
            }
        }
        _ => {}
    }
    steps
}

fn step(
    id: &str,
    kind: Kind,
    label: &str,
    detail: Option<String>,
    started: bool,
    ended: bool,
    append_detail: bool,
) -> StepUpdate {
    StepUpdate {
        id: id.to_owned(),
        kind,
        label: bounded(label, 256),
        detail: detail.map(|detail| bounded(&detail, DETAIL_LIMIT)),
        started,
        ended,
        append_detail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::test_support::ProposalFixture;
    use serde_json::json;

    /// SPEC-034 D5: a completed commentary message is a commentary step without its trailer; a
    /// final answer, an asynchronous message and a message still streaming are not.
    #[test]
    fn completed_commentary_messages_are_commentary_steps() {
        let message = |phase: &str, text: &str| json!({"item":{"id":phase,"type":"agentMessage","phase":phase,"text":text}});
        let steps = notification(
            "item/completed",
            &message("commentary", "Now check the variant.\n<!-- peer-spec\nreply: x\n-->"),
        );
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].kind, Kind::Commentary);
        assert_eq!(steps[0].id, "commentary");
        assert_eq!(steps[0].detail.as_deref(), Some("Now check the variant."));
        assert!(steps[0].started && steps[0].ended);
        assert!(notification("item/started", &message("commentary", "Now")).is_empty());
        assert!(notification("item/completed", &message("commentary", " \n")).is_empty());
        assert!(notification("item/completed", &message("final_answer", "Done.")).is_empty());
        let asynchronous = json!({"item":{"id":"a","type":"agentMessage","phase":"commentary",
            "delivery":"async","text":"Working while you decide"}});
        assert!(notification("item/completed", &asynchronous).is_empty());
    }

    #[test]
    fn codex_work_steps_capture_reported_metadata_and_ignore_raw_reasoning_and_outputs() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let events = [
            (
                "item/started",
                json!({"item":{"id":"reason","type":"reasoning","summary":[],"content":["PRIVATE RAW REASONING"]}}),
            ),
            (
                "item/reasoning/textDelta",
                json!({"itemId":"reason","delta":"PRIVATE RAW DELTA"}),
            ),
            (
                "item/reasoning/summaryTextDelta",
                json!({"itemId":"reason","summaryIndex":0,"delta":"Checking the requirements"}),
            ),
            (
                "item/completed",
                json!({"item":{"id":"reason","type":"reasoning","summary":["Checked the requirements"],"content":["PRIVATE RAW REASONING"]}}),
            ),
            (
                "item/started",
                json!({"item":{"id":"command","type":"commandExecution","command":"rg REQ-099 requirements.md","status":"inProgress","commandActions":[{"type":"read","path":"requirements.md"},{"type":"search","query":"REQ-099","path":"."}]}}),
            ),
            (
                "item/commandExecution/outputDelta",
                json!({"itemId":"command","delta":"PRIVATE COMMAND OUTPUT"}),
            ),
            (
                "item/completed",
                json!({"item":{"id":"command","type":"commandExecution","command":"rg REQ-099 requirements.md","exitCode":1,"status":"failed"}}),
            ),
            (
                "item/completed",
                json!({"item":{"id":"files","type":"fileChange","status":"completed","changes":[{"path":"scratch/requirements.md","kind":"update","diff":"PRIVATE FILE DIFF"}]}}),
            ),
            (
                "item/completed",
                json!({"item":{"id":"mcp","type":"mcpToolCall","server":"docs","tool":"search","status":"completed","arguments":{"token":"PRIVATE ARGUMENT"},"result":"PRIVATE TOOL RESULT"}}),
            ),
            (
                "item/completed",
                json!({"item":{"id":"dynamic","type":"dynamicToolCall","tool":"read_docs","status":"completed"}}),
            ),
            (
                "item/started",
                json!({"item":{"id":"web","type":"webSearch","query":"","action":null,"results":null}}),
            ),
            (
                "item/completed",
                json!({"item":{"id":"web","type":"webSearch","query":"agent protocol",
                    "action":{"type":"search","query":"agent protocol","queries":null},
                    "results":[{"type":"text_result","snippet":"PRIVATE RESULT"}]}}),
            ),
            (
                "item/completed",
                json!({"item":{"id":"page","type":"webSearch","query":"",
                    "action":{"type":"openPage","url":"https://example.com/spec"}}}),
            ),
            (
                "item/completed",
                json!({"item":{"id":"look","type":"mcpToolCall","server":"peerspec","tool":"look_at_design",
                    "status":"completed","arguments":{"screen":"designs/home.html","width":800},
                    "result":{"content":[{"type":"image","data":"PRIVATE PICTURE"}]}}}),
            ),
        ];
        let mut capture = crate::agent::work_steps::begin(&app.core, &fixture.run_id).unwrap();
        for (method, params) in events {
            capture
                .record(&app.core, &fixture.run_id, notification(method, &params))
                .unwrap();
        }
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        assert_eq!(
            steps.iter().map(|step| step.kind).collect::<Vec<_>>(),
            [
                Kind::ReasoningSummary,
                Kind::Command,
                Kind::FileRead,
                Kind::Search,
                Kind::FileEdit,
                Kind::ToolCall,
                Kind::ToolCall,
                Kind::WebSearch,
                Kind::WebFetch,
                Kind::ViewedImage
            ]
        );
        // Peer Spec's own look is labelled with the screen it named, which joins its picture.
        assert_eq!(steps[9].label, "designs/home.html");
        assert_eq!(steps[9].detail, None);
        assert_eq!(steps[7].label, "agent protocol");
        assert_eq!(steps[7].detail.as_deref(), Some("agent protocol"));
        assert!(steps[7].ended_at.is_some());
        assert_eq!(steps[8].detail.as_deref(), Some("https://example.com/spec"));
        assert_eq!(steps[0].detail.as_deref(), Some("Checked the requirements"));
        assert!(steps[0].ended_at.is_some());
        assert!(steps[1].detail.as_ref().unwrap().contains("Exit status: 1"));
        assert_eq!(steps[4].started_at, None);
        assert!(steps[4].ended_at.is_some());
        assert!(!serde_json::to_string(&steps).unwrap().contains("PRIVATE"));
    }
}
