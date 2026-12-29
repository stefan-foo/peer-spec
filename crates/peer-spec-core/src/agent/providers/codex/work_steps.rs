//! Codex app-server work metadata. Raw reasoning, command output and file diffs never enter evidence.
use crate::agent::observations;
use crate::agent::output::segments::commentary_step;
use crate::agent::work_steps::{
    DETAIL_LIMIT, FileEdits, RunSubagent, RunSubagentStatus, RunWorkStepKind as Kind,
    SUBAGENT_LIMIT, StepUpdate, bounded, valid_subagent_id,
};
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
                let first = steps.len();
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
                // Every path, also past the steps' bound. A patch that failed may have written
                // some of its files; a declined one wrote none.
                if let Some(step) = steps.get_mut(first) {
                    step.edits = if item["status"] == "declined" {
                        FileEdits::NotWritten
                    } else {
                        FileEdits::paths(changes.iter().flat_map(|change| {
                            let moved = &change["kind"];
                            [&change["path"], &moved["move_path"], &moved["movePath"]]
                                .into_iter()
                                .filter_map(Value::as_str)
                        }))
                    };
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
        Some("mcpToolCall") => {
            if let (Some(server), Some(tool)) = (item["server"].as_str(), item["tool"].as_str()) {
                if let Some(visual) = observations::Tool::mcp(server, tool) {
                    let receipt = (ended
                        && item["status"] == "completed"
                        && item["error"].is_null()
                        && item["result"]["isError"] != true)
                        .then(|| visual.receipt(&item["result"]))
                        .flatten();
                    steps.push(step(
                        id,
                        Kind::ViewedImage,
                        visual.label(&item["arguments"]),
                        Some(receipt.unwrap_or_else(|| observations::PENDING.into())),
                        started,
                        ended,
                        false,
                    ));
                    return steps;
                }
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
        Some("collabAgentToolCall") => {
            let label = match item["tool"].as_str() {
                Some("spawnAgent") => "Spawn subagent",
                Some("sendInput") => "Send input to subagent",
                Some("resumeAgent") => "Resume subagent",
                Some("wait") => "Wait for subagents",
                Some("closeAgent") => "Close subagent",
                Some("sendMessage") => "Send message to subagent",
                Some("followupTask") => "Follow up with subagent",
                Some("interruptAgent") => "Interrupt subagent",
                Some("listAgents") => "List subagents",
                _ => "Subagent activity",
            };
            let (subagents, omitted) = subagents(item);
            let children: Vec<StepUpdate> = subagents
                .iter()
                .map(|child| StepUpdate::subagent(&child.thread_id, "", child.status, false))
                .collect();
            let mut update = step(
                id,
                Kind::ToolCall,
                label,
                omitted.then(|| "Some subagent identities were not retained.".into()),
                started,
                ended,
                false,
            );
            update.subagents = Some(subagents);
            steps.push(update);
            steps.extend(children);
        }
        Some("subAgentActivity") => {
            if let Some(thread) = item["agentThreadId"].as_str() {
                let status = match item["kind"].as_str() {
                    Some("started") => Some(RunSubagentStatus::Running),
                    Some("interrupted") => Some(RunSubagentStatus::Interrupted),
                    Some("completed") => Some(RunSubagentStatus::Completed),
                    _ => None,
                };
                steps.push(StepUpdate::subagent(
                    thread,
                    &subagent_name(item["agentPath"].as_str().unwrap_or_default()),
                    status,
                    started && item["kind"] == "started",
                ));
            }
        }
        _ => {}
    }
    steps
}

/// The name in an agent path: `/root/schema_review` reads "schema review".
fn subagent_name(path: &str) -> String {
    path.rsplit('/')
        .next()
        .unwrap_or_default()
        .replace('_', " ")
}

/// What the thread `thread` of a subagent reports about its own turn and work. Every message it
/// completes is part of its work: only its parent reads its last one as an answer.
pub(super) fn subagent_notification(thread: &str, method: &str, params: &Value) -> Vec<StepUpdate> {
    let item = &params["item"];
    let steps = match method {
        "turn/started" => vec![StepUpdate::subagent(
            thread,
            "",
            Some(RunSubagentStatus::Running),
            true,
        )],
        "turn/completed" => {
            let status = match params["turn"]["status"].as_str() {
                Some("completed") => Some(RunSubagentStatus::Completed),
                Some("failed") => Some(RunSubagentStatus::Errored),
                Some("interrupted") => Some(RunSubagentStatus::Interrupted),
                _ => None,
            };
            vec![StepUpdate::subagent(thread, "", status, false)]
        }
        "item/completed" if item["type"] == "agentMessage" => item["id"]
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= 1024)
            .zip(item["text"].as_str())
            .and_then(|(id, text)| commentary_step(id.to_owned(), text))
            .into_iter()
            .collect(),
        _ => notification(method, params),
    };
    steps.into_iter().map(|step| step.of(thread)).collect()
}

/// The receiver list may precede the state map (or vice versa). Keep their union in provider
/// order, without copying the prompt or each state's child result message into evidence.
fn subagents(item: &Value) -> (Vec<RunSubagent>, bool) {
    let states = item["agentsStates"].as_object();
    let receivers = item["receiverThreadIds"].as_array();
    let identities = receivers.into_iter().flatten().map(Value::as_str).chain(
        states
            .into_iter()
            .flat_map(|states| states.keys().map(|id| Some(id.as_str()))),
    );
    let mut subagents: Vec<RunSubagent> = Vec::new();
    let mut omitted = false;
    for identity in identities {
        let Some(identity) = identity.filter(|id| valid_subagent_id(id)) else {
            omitted = true;
            continue;
        };
        if subagents.iter().any(|agent| agent.thread_id == identity) {
            continue;
        }
        if subagents.len() == SUBAGENT_LIMIT {
            omitted = true;
            continue;
        }
        let status = match states
            .and_then(|states| states.get(identity))
            .and_then(|state| state["status"].as_str())
        {
            Some("pendingInit") => Some(RunSubagentStatus::PendingInit),
            Some("running") => Some(RunSubagentStatus::Running),
            Some("interrupted") => Some(RunSubagentStatus::Interrupted),
            Some("completed") => Some(RunSubagentStatus::Completed),
            Some("errored") => Some(RunSubagentStatus::Errored),
            Some("shutdown") => Some(RunSubagentStatus::Shutdown),
            Some("notFound") => Some(RunSubagentStatus::NotFound),
            _ => None,
        };
        subagents.push(RunSubagent::reported(identity, status));
    }
    (subagents, omitted)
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
        subagents: None,
        parent: None,
        edits: FileEdits::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::test_support::ProposalFixture;
    use serde_json::json;

    #[test]
    fn subagent_evidence_keeps_reported_states_separate_from_tool_completion() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut capture = crate::agent::work_steps::begin(&app.core, &fixture.run_id).unwrap();
        let event = |tool: &str, status: &str| {
            json!({"item":{
                "id":"collab", "type":"collabAgentToolCall", "tool":tool,
                "status":"completed", "receiverThreadIds":["child"],
                "agentsStates":{"child":{"status":status,"message":"PRIVATE CHILD RESULT"}},
                "prompt":"PRIVATE SUBAGENT PROMPT", "output":"PRIVATE OUTPUT"
            }})
        };
        capture
            .record(
                &app.core,
                &fixture.run_id,
                notification("item/started", &event("spawnAgent", "pendingInit")),
            )
            .unwrap();
        capture.flush(&app.core, &fixture.run_id).unwrap();
        let read = || {
            app.run_work_steps(&fixture.run_id)
                .unwrap()
                .unwrap()
                .remove(0)
        };
        assert_eq!(
            read().subagents.unwrap()[0].status,
            Some(RunSubagentStatus::PendingInit)
        );
        assert!(read().ended_at.is_none());

        capture
            .record(
                &app.core,
                &fixture.run_id,
                notification("item/completed", &event("spawnAgent", "running")),
            )
            .unwrap();
        let running = read();
        assert!(running.ended_at.is_some(), "the spawn tool finished");
        assert_eq!(
            running.subagents.as_ref().unwrap()[0].status,
            Some(RunSubagentStatus::Running)
        );
        assert!(!serde_json::to_string(&running).unwrap().contains("PRIVATE"));

        // Even settling the parent turn does not imply that its child completed.
        fixture.database().execute("UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','Completed') WHERE id=?1", [&fixture.run_id]).unwrap();
        assert_eq!(
            read().subagents.unwrap()[0].status,
            Some(RunSubagentStatus::Running)
        );
        capture
            .record(
                &app.core,
                &fixture.run_id,
                notification("item/completed", &event("wait", "completed")),
            )
            .unwrap();
        assert_eq!(
            read().subagents.unwrap()[0].status,
            Some(RunSubagentStatus::Completed)
        );
    }

    #[test]
    fn subagent_evidence_preserves_unknown_statuses_and_bounds_identities() {
        let item = json!({
            "receiverThreadIds":["missing", "unknown", "known", "known", "", "has whitespace", 4],
            "agentsStates":{
                "unknown":{"status":"futureState"},
                "known":{"status":"errored"},
                "state-only":{"status":"interrupted"}
            }
        });
        let (agents, omitted) = subagents(&item);
        assert!(omitted);
        assert_eq!(
            agents,
            vec![
                RunSubagent::reported("missing", None),
                RunSubagent::reported("unknown", None),
                RunSubagent::reported("known", Some(RunSubagentStatus::Errored)),
                RunSubagent::reported("state-only", Some(RunSubagentStatus::Interrupted)),
            ]
        );
        let identities: Vec<_> = (0..SUBAGENT_LIMIT + 2)
            .map(|index| format!("child-{index}"))
            .collect();
        let mut item = json!({"id":"bounded","type":"collabAgentToolCall","tool":"listAgents",
            "receiverThreadIds":identities,"agentsStates":{}});
        item["receiverThreadIds"]
            .as_array_mut()
            .unwrap()
            .insert(0, json!("x".repeat(257)));
        let steps = notification("item/completed", &json!({"item":item}));
        assert_eq!(steps[0].subagents.as_ref().unwrap().len(), SUBAGENT_LIMIT);
        assert_eq!(steps[0].subagents.as_ref().unwrap()[0].thread_id, "child-0");
        assert_eq!(
            steps[0].detail.as_deref(),
            Some("Some subagent identities were not retained.")
        );
        assert_eq!(steps[0].label, "List subagents");
        assert_eq!(subagents(&json!({})), (vec![], false));
    }

    /// SPEC-034 D5: a completed commentary message retains its ordinary text in its step; a
    /// final answer, an asynchronous message and a message still streaming are not.
    #[test]
    fn completed_commentary_messages_are_commentary_steps() {
        let message = |phase: &str, text: &str| json!({"item":{"id":phase,"type":"agentMessage","phase":phase,"text":text}});
        let steps = notification(
            "item/completed",
            &message(
                "commentary",
                "Now check the variant.\n<!-- peer-spec\nreply: x\n-->",
            ),
        );
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].kind, Kind::Commentary);
        assert_eq!(steps[0].id, "commentary");
        assert_eq!(
            steps[0].detail.as_deref(),
            Some("Now check the variant.\n<!-- peer-spec\nreply: x\n-->")
        );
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
        // PeerSpec's own look is labelled with the screen it named, which joins its picture.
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

    #[test]
    fn a_patch_reports_every_file_it_writes_with_its_whole_path() {
        let long = format!("{}.md", "a".repeat(300));
        let mut changes = vec![
            json!({"path":long,"kind":{"type":"update","move_path":"moved.md"}}),
            json!({"path":"added.md","kind":{"type":"add"}}),
        ];
        changes.extend((0..250).map(|index| json!({"path":format!("{index}.md")})));
        let item = |status| json!({"item":{"id":"patch","type":"fileChange","status":status,"changes":changes}});
        let steps = notification("item/started", &item("inProgress"));
        let FileEdits::Paths(paths) = &steps[0].edits else {
            panic!("the patch reports its files: {:?}", steps[0]);
        };
        assert_eq!(paths.len(), 253);
        assert_eq!(paths[..3], [long, "moved.md".into(), "added.md".into()]);
        let declined = notification("item/completed", &item("declined"));
        assert_eq!(declined[0].edits, FileEdits::NotWritten);
        assert_eq!(declined[0].id, steps[0].id);
    }
}
