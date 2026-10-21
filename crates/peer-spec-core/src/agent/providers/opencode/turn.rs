//! One admitted OpenCode turn. Setup restores the context before sending new input; a durable
//! fence precedes the prompt and is cleared only by its correlated successful response. Stops
//! cancel the session, deny open approvals, then reap the child. Shell approval grants one call.
use super::{
    invocation::FileAuthority,
    protocol::{self, Client},
};
use crate::agent::{
    AgentApprovalKind, AgentApprovalRequest, AgentConfiguration, AgentRun, AgentRunStatus,
    ProviderKind, approvals,
    capture::Capture,
    choice, continuity, instructions,
    output::{FINAL_LIMIT, FinalOutput, preview::without_trailer},
    persistence,
    policy::{
        ContainmentPolicy, Enforcement, Integration, IntegrationRecord, IntegrationState,
        PropertyRecord, RunContainment, ToolClass,
    },
    providers::EditingMeans,
    questions,
    runner::{Command, persist},
    stop::StopCheckpoint,
    unavailable,
    usage::{SessionCost, TokenCounts, TurnContextUsage, UsageReport},
    work_steps::{self, RunWorkStepKind, StepUpdate},
};
use crate::{Cancellation, CoreState, WorkbenchError};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// Runs Ask and Request edit through ACP; unsupported actions are refused before any prompt.
pub(in crate::agent) fn turn(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    configuration: &AgentConfiguration,
    capture: &Capture,
    stop: &StopCheckpoint,
    commands: &mpsc::Receiver<Command>,
) -> Result<FinalOutput, WorkbenchError> {
    stop.check()?;
    if capture.is_reconciliation()? {
        return Err(unavailable(
            "OpenCode cannot run reconciliation turns in Peer Spec yet. No agent turn was started.",
        ));
    }
    let settings = persistence::settings_at(state.directory())?;
    let (executable, models) =
        super::require_ready(&settings.opencode, &capture.scratch, stop.cancellation())?;
    let configuration = choice::with_offered_effort(configuration.clone(), &models)?;
    let policy = {
        let reads = state.reads()?;
        ContainmentPolicy::for_version(
            continuity::policy_version(&reads, &run.context_id)?,
            state.directory(),
        )?
    };
    let web = settings.opencode_web;
    let boundary = json!({"provider":"opencode","contract":1,"policy_version":policy.version(),
        "working_directory":capture.working_directory(),"repository_root":capture.repository.root,
        "denied_reads":policy.denied_reads,"web":web});
    let continuation = continuity::load(&*state.reads()?, run)?;
    if continuation
        .boundary
        .as_ref()
        .is_some_and(|previous| previous != &boundary)
    {
        return Err(continuity::refused());
    }
    let mut client = Client::start(
        &executable,
        capture.working_directory(),
        &capture.scratch,
        stop.cancellation(),
    )?;
    let session_id = match &continuation.thread_id {
        Some(id) => {
            client.request(
                "session/load",
                json!({"sessionId":id,"cwd":capture.working_directory(),"mcpServers":[]}),
                stop.cancellation(),
            )?;
            id.clone()
        }
        None => {
            let session = client.new_session(capture.working_directory(), stop.cancellation())?;
            let id = protocol::required_text(&session, "sessionId")?.to_owned();
            let writer = state.writer()?;
            continuity::pending(&writer.store.connection, run)?;
            continuity::bind(&writer.store.connection, run, &id, &boundary)?;
            id
        }
    };
    // Selecting our explicit mode prevents a user's default agent from changing permissions.
    client.set_option(&session_id, "mode", "peer-spec", stop.cancellation())?;
    let model_configuration = client.set_option(
        &session_id,
        "model",
        &configuration.model.model_id,
        stop.cancellation(),
    )?;
    let efforts = protocol::efforts(&model_configuration)?;
    if !efforts.contains(&configuration.reasoning_effort) {
        return Err(unavailable(
            "OpenCode no longer offers the selected reasoning level. Check its models again. No prompt was sent.",
        ));
    }
    if efforts.len() > 1 {
        // Set the effort explicitly: a resumed session can retain a prior high/low variant.
        client.set_option(
            &session_id,
            "effort",
            &configuration.reasoning_effort,
            stop.cancellation(),
        )?;
    }
    capture.write_turn_context(
        &continuation,
        continuation.thread_id.is_some(),
        web,
        &policy.denied_reads,
    )?;
    let prompt = prompt(capture, stop.cancellation())?;
    let authority = FileAuthority::new(
        vec![
            capture.repository.root.clone(),
            capture.working_directory().to_owned(),
            capture.directory.clone(),
            capture.scratch.clone(),
        ],
        capture
            .workspace
            .iter()
            .chain(capture.new_specification.iter())
            .chain(std::iter::once(&capture.scratch))
            .cloned()
            .collect(),
        &policy,
    );
    run.effective_model = Some(configuration.model.clone());
    run.effective_reasoning_effort = Some(configuration.reasoning_effort.clone());
    run.status = AgentRunStatus::Running;
    persist(state, run)?;
    {
        let writer = state.writer()?;
        persistence::record_containment(
            &writer.store.connection,
            &run.run_id,
            &matrix(&policy, web),
        )?;
        if crate::agent::steering::record_session(
            &writer.store.connection,
            run,
            &[],
            &session_id,
            &run.run_id,
        )? {
            crate::agent::publish_follow_ups(&writer, &run.conversation_id)?;
        }
        continuity::pending(&writer.store.connection, run)?;
    }
    stop.check()?;
    let prompt_id = client.send(
        "session/prompt",
        json!({"sessionId":session_id,"prompt":[{"type":"text","text":prompt}]}),
        stop.cancellation(),
    )?;
    let mut live = Live {
        client,
        session_id,
        prompt_id,
        text: String::new(),
        open: None,
        authority,
        web,
        last_persisted: Instant::now(),
        steps: work_steps::begin(state, &run.run_id)?,
        usage: TurnContextUsage::new(),
        tools: BTreeMap::new(),
    };
    let result = live.drive(state, run, capture, stop, commands);
    run.provisional_text = without_trailer(&live.text).to_owned();
    live.steps.flush(state, &run.run_id)?;
    live.usage.flush(state, &run.run_id)?;
    result
}

fn prompt(capture: &Capture, cancellation: &Cancellation) -> Result<String, WorkbenchError> {
    let mut prompt = capture.turn_prompt()?;
    if !capture.skill_inputs.is_empty() {
        let skills = crate::agent::skills::captured_instructions(
            &capture.skill_selection_source,
            &capture.directory,
            cancellation,
        )?;
        if skills.is_empty() {
            return Err(unavailable(
                "The captured skill selection is missing. No agent prompt was sent.",
            ));
        }
        prompt.push_str("\n\nThe user explicitly selected the following skills. Follow their instructions for this request within Peer Spec's file and command permissions. Resolve supporting files relative to each captured package_directory; use these captured packages rather than the original skill locations. Commands still require approval.\n");
        prompt.push_str(&serde_json::to_string(&skills)?);
    }
    let context = capture.additional_context(EditingMeans::UnconfinedCommands, None)?;
    instructions::record_effective_input(capture, &prompt, &context, None)?;
    let entries = context
        .as_object()
        .ok_or_else(|| unavailable("The captured agent context is invalid."))?;
    for (name, entry) in entries {
        let kind = entry["kind"]
            .as_str()
            .ok_or_else(|| unavailable("The captured context has no trust classification."))?;
        let value = entry["value"]
            .as_str()
            .ok_or_else(|| unavailable("The captured context has no text."))?;
        prompt.push_str(&format!("\n\n<{name} kind=\"{kind}\">\n{value}\n</{name}>"));
    }
    Ok(prompt)
}

/// A single pending provider request, retained until the person's durable answer is sent.
struct OpenApproval {
    rpc_id: Value,
    request_id: String,
    allow_option: String,
    deny_option: Option<String>,
}

/// Turn-local protocol and evidence state. No child or receiver escapes its owning worker.
struct Live {
    client: Client,
    session_id: String,
    prompt_id: u64,
    text: String,
    open: Option<OpenApproval>,
    authority: FileAuthority,
    web: bool,
    last_persisted: Instant,
    steps: work_steps::TurnWorkSteps,
    usage: TurnContextUsage,
    /// In-flight tool authority only (paths and command); source text and results are not kept.
    tools: BTreeMap<String, Value>,
}

impl Live {
    fn drive(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        capture: &Capture,
        stop: &StopCheckpoint,
        commands: &mpsc::Receiver<Command>,
    ) -> Result<FinalOutput, WorkbenchError> {
        loop {
            if let Err(error) = stop.check() {
                self.cancel();
                return Err(error);
            }
            while let Ok(command) = commands.try_recv() {
                if let Command::Answers {
                    request_id,
                    admission_id,
                } = command
                {
                    self.answer(state, run, &request_id, &admission_id)?;
                }
            }
            let frame = match self
                .client
                .process
                .receiver
                .recv_timeout(Duration::from_millis(50))
            {
                Ok(Ok(frame)) => frame,
                Ok(Err(reason)) => return Err(unavailable(&reason)),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(unavailable(
                        "OpenCode ended before completing the prompt. Its context will not be resumed automatically.",
                    ));
                }
            };
            if frame.get("method").is_none() && frame["id"] == self.prompt_id {
                let result = protocol::response(frame)?;
                if result["stopReason"] != "end_turn" {
                    return Err(unavailable(
                        "OpenCode did not complete the turn (cancelled, refused or limited).",
                    ));
                }
                if self.open.is_some() {
                    return Err(unavailable(
                        "OpenCode completed with an unanswered approval.",
                    ));
                }
                let writer = state.writer()?;
                continuity::acknowledged(&writer.store.connection, run, capture)?;
                return FinalOutput::parse(&self.text, false);
            }
            match frame["method"].as_str() {
                Some("session/update") if frame["params"]["sessionId"] == self.session_id => {
                    self.update(state, run, &frame["params"]["update"])?;
                }
                Some("session/request_permission") => self.permission(state, run, &frame)?,
                _ => self.client.reject_request(&frame)?,
            }
            self.steps.flush_due(state, &run.run_id)?;
            self.usage.flush_due(state, &run.run_id)?;
            if self.last_persisted.elapsed() >= Duration::from_millis(250) {
                run.provisional_text = without_trailer(&self.text).to_owned();
                persist(state, run)?;
                self.last_persisted = Instant::now();
            }
        }
    }

    fn update(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        update: &Value,
    ) -> Result<(), WorkbenchError> {
        match update["sessionUpdate"].as_str() {
            Some("agent_thought_chunk") if update["content"]["type"] == "text" => {
                let text = update["content"]["text"].as_str().ok_or_else(|| {
                    unavailable("OpenCode returned a thinking chunk without text.")
                })?;
                // OpenCode reports the reasoning part identity as an extension. Older ACP
                // senders omit it, in which case the turn has one combined thinking step.
                let part = match update.get("messageId") {
                    Some(_) => protocol::required_text(update, "messageId")?,
                    None => "turn",
                };
                self.steps.record(
                    state,
                    &run.run_id,
                    vec![StepUpdate {
                        id: format!("opencode-thought-{part}"),
                        kind: RunWorkStepKind::ReasoningSummary,
                        label: "Reasoning summary".into(),
                        detail: Some(work_steps::bounded(text, work_steps::DETAIL_LIMIT)),
                        started: true,
                        // ACP sends no reasoning-part completion event. Do not invent an end time.
                        ended: false,
                        append_detail: true,
                    }],
                )?;
            }
            Some("agent_message_chunk") => {
                if update["content"]["type"] != "text" {
                    return Err(unavailable(
                        "OpenCode returned an unsupported answer content type.",
                    ));
                }
                let text = update["content"]["text"]
                    .as_str()
                    .ok_or_else(|| unavailable("OpenCode returned a text chunk without text."))?;
                if self.text.len().saturating_add(text.len()) > FINAL_LIMIT {
                    return Err(unavailable("OpenCode's answer exceeded 6 MiB."));
                }
                self.text.push_str(text);
            }
            Some("tool_call" | "tool_call_update") => {
                let id = protocol::required_text(update, "toolCallId")?;
                if matches!(update["status"].as_str(), Some("completed" | "failed")) {
                    self.tools.remove(id);
                } else {
                    if self.tools.len() >= 64 && !self.tools.contains_key(id) {
                        return Err(unavailable(
                            "OpenCode reported more than 64 simultaneous tool calls.",
                        ));
                    }
                    let known = self.tools.entry(id.into()).or_insert_with(|| json!({}));
                    for key in ["kind", "locations"] {
                        if let Some(value) = update.get(key) {
                            known[key] = value.clone();
                        }
                    }
                    if let Some(input) = update["rawInput"].as_object() {
                        let mut authority = serde_json::Map::new();
                        for key in [
                            "command",
                            "cmd",
                            "cwd",
                            "workdir",
                            "parentDir",
                            "directories",
                            "query",
                            "url",
                        ] {
                            if let Some(value) = input.get(key) {
                                authority.insert(key.into(), value.clone());
                            }
                        }
                        known["rawInput"] = Value::Object(authority);
                    }
                    if serde_json::to_vec(known)?.len() > 64 * 1024 {
                        return Err(unavailable(
                            "OpenCode's tool authority metadata exceeded 64 KiB.",
                        ));
                    }
                }
                let kind = match update["kind"].as_str() {
                    Some("read") => RunWorkStepKind::FileRead,
                    Some("edit" | "delete" | "move") => RunWorkStepKind::FileEdit,
                    Some("search") => RunWorkStepKind::Search,
                    Some("execute") => RunWorkStepKind::Command,
                    Some("fetch") => RunWorkStepKind::WebFetch,
                    _ => RunWorkStepKind::ToolCall,
                };
                self.steps.record(
                    state,
                    &run.run_id,
                    vec![StepUpdate {
                        id: id.into(),
                        kind,
                        label: update["title"].as_str().unwrap_or_default().into(),
                        detail: None,
                        started: update["status"] == "in_progress",
                        ended: matches!(update["status"].as_str(), Some("completed" | "failed")),
                        append_detail: false,
                    }],
                )?;
            }
            Some("usage_update") => {
                if let Some(report) = usage(update) {
                    self.usage.record(run, report);
                }
            }
            // Tool contents and unsupported optional notifications are not retained as evidence.
            _ => {}
        }
        Ok(())
    }

    fn permission(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        frame: &Value,
    ) -> Result<(), WorkbenchError> {
        let id = frame
            .get("id")
            .ok_or_else(|| unavailable("OpenCode sent an approval without an RPC id."))?;
        let params = &frame["params"];
        if params["sessionId"] != self.session_id || self.open.is_some() {
            return self.reply(id, None);
        }
        let call = permission_call(&params["toolCall"], &self.tools)?;
        let call = &call;
        let allow = params["options"]
            .as_array()
            .and_then(|options| options.iter().find(|o| o["kind"] == "allow_once"))
            .and_then(|o| o["optionId"].as_str())
            .filter(|option| !option.is_empty() && option.len() <= 256);
        let Some(allow) = allow else {
            return self.reply(id, None);
        };
        match call["kind"].as_str() {
            Some("read" | "search") => {
                return self.reply(id, self.authority.allows(call, false).then_some(allow));
            }
            Some("edit") => {
                return self.reply(id, self.authority.allows(call, true).then_some(allow));
            }
            Some("fetch") => return self.reply(id, self.web.then_some(allow)),
            Some("other")
                if call["rawInput"].get("parentDir").is_some()
                    || call["rawInput"].get("directories").is_some() =>
            {
                return self.reply(id, self.authority.allows(call, false).then_some(allow));
            }
            Some("other") if call["rawInput"].get("query").is_some() => {
                return self.reply(id, self.web.then_some(allow));
            }
            Some("execute") => {}
            _ => return self.reply(id, None),
        }
        let command = call["rawInput"]["command"]
            .as_str()
            .or_else(|| call["rawInput"]["cmd"].as_str());
        let Some(command) = command.filter(|command| !command.trim().is_empty()) else {
            return self.reply(id, None);
        };
        let request_id = format!("opencode-{}", uuid::Uuid::new_v4());
        run.question_request = Some(approvals::question_request(request_id.clone(), AgentApprovalRequest {
            kind:AgentApprovalKind::Command, command:Some(command.into()), tool:Some("OpenCode command".into()), input:None,
            cwd:call["rawInput"]["cwd"].as_str().or_else(|| call["rawInput"]["workdir"].as_str()).map(str::to_owned),
            paths:Vec::new(), network_host:None, reason:Some("This command runs without an OS sandbox and can access files and the network with your permissions.".into()),
        }));
        run.status = AgentRunStatus::WaitingForAnswers;
        {
            let writer = state.writer()?;
            let tx = writer.store.connection.unchecked_transaction()?;
            questions::record(&tx, run)?;
            persistence::save(&tx, run)?;
            tx.commit()?;
            persistence::publish_run(&writer, &run.run_id)?;
        }
        self.open = Some(OpenApproval {
            rpc_id: id.clone(),
            request_id,
            allow_option: allow.into(),
            deny_option: params["options"]
                .as_array()
                .and_then(|options| {
                    options
                        .iter()
                        .find(|option| option["kind"] == "reject_once")
                })
                .and_then(|option| option["optionId"].as_str())
                .filter(|id| !id.is_empty() && id.len() <= 256)
                .map(str::to_owned),
        });
        Ok(())
    }

    fn answer(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        request_id: &str,
        admission_id: &str,
    ) -> Result<(), WorkbenchError> {
        let Some(open) = self
            .open
            .as_ref()
            .filter(|open| open.request_id == request_id)
        else {
            return Ok(());
        };
        let decision = {
            let reads = state.reads()?;
            let Some(answers) =
                questions::admitted_answers(&reads, &run.run_id, request_id, admission_id)?
            else {
                return Ok(());
            };
            questions::validate_answers(&reads, run, request_id, &answers)?;
            approvals::decision(&answers)?
        };
        let rpc_id = open.rpc_id.clone();
        let option = if decision == approvals::ApprovalDecision::Allow {
            Some(open.allow_option.clone())
        } else {
            open.deny_option.clone()
        };
        self.reply(&rpc_id, option.as_deref())?;
        self.open = None;
        run.question_request = None;
        run.status = AgentRunStatus::Running;
        let writer = state.writer()?;
        let tx = writer.store.connection.unchecked_transaction()?;
        questions::resolve(&tx, &run.run_id, request_id)?;
        // ACP has no acknowledgement of a permission reply. Delivery stays unconfirmed.
        persistence::save(&tx, run)?;
        tx.commit()?;
        persistence::publish_run(&writer, &run.run_id)
    }

    fn reply(&mut self, id: &Value, allow: Option<&str>) -> Result<(), WorkbenchError> {
        let outcome = match allow {
            Some(option) => json!({"outcome":"selected","optionId":option}),
            None => json!({"outcome":"cancelled"}),
        };
        self.client.process.send(
            &json!({"jsonrpc":"2.0","id":id,"result":{"outcome":outcome}}),
            &Cancellation::new(),
        )
    }

    fn cancel(&mut self) {
        if let Some(open) = self.open.take() {
            let _ = self.reply(&open.rpc_id, None);
        }
        let _ = self.client.process.send(&json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":self.session_id}}), &Cancellation::new());
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            match self
                .client
                .process
                .receiver
                .recv_timeout(Duration::from_millis(50))
            {
                Ok(Ok(frame)) if frame["id"] == self.prompt_id && frame.get("method").is_none() => {
                    break;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
        }
        self.client.process.terminate();
    }
}

/// ACP permission metadata may omit read/search paths and shell input. Its toolCallId joins it
/// to the preceding tool update, which reports those arguments. Combine both sets of locations
/// so neither a permission's rename destination nor a tool's original path can be omitted.
/// External-directory prerequisites reuse the invoking tool's ID but have their own kind and
/// authority: validating a directory never grants the associated command or edit permission.
fn permission_call(call: &Value, tools: &BTreeMap<String, Value>) -> Result<Value, WorkbenchError> {
    let input = &call["rawInput"];
    if call["kind"] == "other"
        && (input.get("parentDir").is_some() || input.get("directories").is_some())
    {
        let mut directory = call.clone();
        let mut locations = match call.get("locations") {
            Some(Value::Array(locations)) => locations.clone(),
            None => Vec::new(),
            _ => return Err(unavailable("OpenCode sent invalid directory locations.")),
        };
        // Include the raw targets too; an incomplete locations list must not hide a target.
        for key in ["filePath", "filepath", "parentDir"] {
            if let Some(path) = input.get(key) {
                let path = path
                    .as_str()
                    .ok_or_else(|| unavailable("OpenCode sent an invalid directory target."))?;
                locations.push(json!({"path":path}));
            }
        }
        if let Some(directories) = input.get("directories") {
            for path in directories
                .as_array()
                .ok_or_else(|| unavailable("OpenCode sent invalid directory targets."))?
            {
                let path = path
                    .as_str()
                    .ok_or_else(|| unavailable("OpenCode sent an invalid directory target."))?;
                locations.push(json!({"path":path}));
            }
        }
        directory["locations"] = json!(locations);
        return Ok(directory);
    }
    let Some(known) = call["toolCallId"].as_str().and_then(|id| tools.get(id)) else {
        return Ok(call.clone());
    };
    if call.get("kind").is_some() && known.get("kind").is_some() && call["kind"] != known["kind"] {
        return Err(unavailable(
            "OpenCode's permission does not match its reported tool.",
        ));
    }
    let mut combined = known.clone();
    let mut locations = known["locations"].as_array().cloned().unwrap_or_default();
    if let Some(requested) = call["locations"].as_array() {
        locations.extend(requested.iter().cloned());
    }
    combined["locations"] = json!(locations);
    if let Some(input) = call["rawInput"].as_object() {
        if !combined["rawInput"].is_object() {
            combined["rawInput"] = json!({});
        }
        for (key, value) in input {
            if let Some(previous) = combined["rawInput"].get(key)
                && previous != value
            {
                return Err(unavailable(
                    "OpenCode's permission input differs from its reported tool.",
                ));
            }
            combined["rawInput"][key] = value.clone();
        }
    }
    Ok(combined)
}

fn matrix(policy: &ContainmentPolicy, web: bool) -> RunContainment {
    let mut properties = Vec::new();
    for property in policy.properties() {
        properties.push(PropertyRecord {
            tool_class: ToolClass::ShellCommands,
            property,
            enforcement: Enforcement::NotSandboxed,
            residual_risk: None,
            probed: false,
        });
        properties.push(PropertyRecord {
            tool_class: ToolClass::FileTools,
            property,
            enforcement: Enforcement::Unverified,
            residual_risk: None,
            probed: false,
        });
    }
    RunContainment::new(
        ProviderKind::OpenCode,
        policy,
        properties,
        vec![
            IntegrationRecord::new(Integration::McpServers, IntegrationState::Disabled),
            IntegrationRecord::new(Integration::Plugins, IntegrationState::Disabled),
            IntegrationRecord::new(
                Integration::WebSearch,
                if web {
                    IntegrationState::Enabled
                } else {
                    IntegrationState::Disabled
                },
            ),
        ],
        web,
    )
}

/// ACP reports its current context footprint and cumulative session cost, never remaining
/// account credits. Invalid or missing figures are not converted to zero.
fn usage(update: &Value) -> Option<UsageReport> {
    let mut report = UsageReport::new(
        update["used"].as_u64()?,
        update["size"].as_u64(),
        false,
        TokenCounts::default(),
        None,
    );
    if let Some(amount) = update["cost"]["amount"].as_number()
        && amount.as_f64().is_some_and(|n| n.is_finite() && n >= 0.0)
        && let Some(currency) = update["cost"]["currency"]
            .as_str()
            .filter(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase()))
    {
        report.session_cost = Some(SessionCost {
            amount: amount.to_string(),
            currency: currency.into(),
        });
    }
    Some(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opencode_permission_correlation_keeps_all_paths_and_refuses_changed_commands() {
        let tools = BTreeMap::from([(
            "tool".into(),
            json!({"kind":"execute","locations":[{"path":"/workspace"}],"rawInput":{"command":"git status"}}),
        )]);
        let call = permission_call(&json!({"toolCallId":"tool","kind":"execute","locations":[{"path":"/other"}],"rawInput":{}}), &tools).unwrap();
        assert_eq!(call["rawInput"]["command"], "git status");
        assert_eq!(call["locations"].as_array().unwrap().len(), 2);
        assert!(permission_call(&json!({"toolCallId":"tool","kind":"execute","rawInput":{"command":"rm -rf /workspace"}}), &tools).is_err());
        assert!(permission_call(&json!({"toolCallId":"tool","kind":"edit"}), &tools).is_err());
    }

    #[test]
    fn opencode_directory_prerequisite_checks_every_target_without_granting_its_command() {
        let root =
            std::env::temp_dir().join(format!("peer-opencode-directory-{}", uuid::Uuid::new_v4()));
        let allowed = root.join("allowed");
        let outside = root.join("outside");
        std::fs::create_dir_all(&allowed).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let authority = FileAuthority::new(
            vec![allowed.clone()],
            vec![allowed.clone()],
            &ContainmentPolicy {
                denied_reads: Vec::new(),
            },
        );
        let tools = BTreeMap::from([(
            "shell".into(),
            json!({"kind":"execute","rawInput":{"command":"pwd"}}),
        )]);
        let mut request = json!({"toolCallId":"shell","kind":"other","locations":[{"path":allowed}],"rawInput":{"parentDir":allowed}});
        let directory = permission_call(&request, &tools).unwrap();
        assert_eq!(directory["kind"], "other");
        assert!(directory["rawInput"].get("command").is_none());
        assert!(authority.allows(&directory, false));
        request["rawInput"]["directories"] = json!([outside]);
        let directory = permission_call(&request, &tools).unwrap();
        assert!(
            !authority.allows(&directory, false),
            "unreported raw targets must not escape validation"
        );
        request["rawInput"]["directories"] = json!([42]);
        assert!(permission_call(&request, &tools).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn opencode_usage_preserves_zero_cost_and_never_invents_missing_or_invalid_cost() {
        let report =
            usage(&json!({"used":42,"size":1000,"cost":{"amount":0,"currency":"USD"}})).unwrap();
        assert_eq!(report.session_cost.unwrap().amount, "0");
        for cost in [
            Value::Null,
            json!({"amount":-1,"currency":"USD"}),
            json!({"amount":"unknown","currency":"USD"}),
        ] {
            assert!(
                usage(&json!({"used":42,"size":1000,"cost":cost}))
                    .unwrap()
                    .session_cost
                    .is_none()
            );
        }
        assert!(usage(&json!({"size":1000})).is_none());
    }
}
