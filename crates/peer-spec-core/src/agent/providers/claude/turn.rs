//! One Claude Code turn: checks, continuity, the context's process, its stream and Stop (SPEC-010
//! E13, SPEC-026 D10).
//!
//! 1. Refuses a Claude Code that is off, missing, too old or signed out, before anything
//!    starts; validates the model and level
//!    against the program's discovered models (`model_cache`, SPEC-021 D7).
//! 2. Loads the context's continuity: a bound context resumes its Claude Code session, whose
//!    boundary must match; a new one gets a session identity chosen here. The continuity fence
//!    is set before the message is written, as for Codex.
//! 3. Chooses the turn's grant from its writable folder (the workspace, or a project
//!    discussion's `new-specification` folder) and the user's commands setting, with the
//!    context's stable scratch and turn context folder (`turn_folder`). Takes the context's
//!    process (`live`): it is reused when it was started with the same launch identity and runs
//!    the context's session; otherwise it restarts with `--resume` (or a new session). A changed
//!    model is switched with `set_model`. Then one user message with the turn prompt, the
//!    rendered context and a fresh `uuid` is written, and the lines (`stream`) are read until
//!    the `result` that names that `uuid`; the process stays for the next turn.
//! 4. At every turn's `system/init`: verifies the report, binds a new session and records the
//!    run's containment record. When the message also `started` (`command_lifecycle`), the
//!    posted messages it carried are recorded as held, which clears the fence; a `queued` alone
//!    does not, and a process that ends before `started` leaves the fence set.
//! 5. A stop sends Claude Code's interrupt control request and waits a short grace for its
//!    `result`; the run settles as Stopped and the process stays. Without a `result` in time the
//!    process tree ends.
//! 6. Steer now (SPEC-016 DD-13a): a session that reports message lifecycle events
//!    (`msg_lifecycle_v1`) registers its live turn; each claimed steering request is written to
//!    the open stdin as a user message with the request id as its `uuid` and `priority: "next"`,
//!    so the model takes it at its next tool boundary without an interrupt. Its `started`
//!    lifecycle event (or its `uuid` in `result.user_message_uuids`) is the delivery evidence;
//!    `cancelled`, `discarded` or `refused` returns it to the list. When the model ends its turn
//!    (the final answer is written), each message not started yet is cancelled
//!    (`cancel_async_message`), and at `result` the turn waits a short grace for the outcomes.
//!    A cancel not confirmed, or a start after `result`,
//!    leaves the request `Sending`, which the terminal save makes `Uncertain`: never re-sent. Such
//!    a message may still be in the session's history, so the context is fenced as after any
//!    uncertain delivery (`continuity::pending`): it is not resumed; a new context starts fresh.
//!    A failure to record an outcome is logged and leaves the request to the terminal save.
//!
//! 7. Questions (SPEC-026 D5, probe 3): before a new process's first user message the turn
//!    registers a PreToolUse hook for `AskUserQuestion` (`initialize` control request, once per
//!    process; a refusal continues without questions and notes it in the run's details). Claude
//!    Code then asks through a `hook_callback` control request, which becomes the run's question
//!    request in the shared question form; the turn stays open (`WaitingForAnswers`) until the
//!    admitted answer returns as the hook's `allow` with the answers keyed by question text. The
//!    answer is delivered when Claude Code reports that tool's result. Stop while a question is
//!    open denies it, then interrupts.
//! 8. Approvals: an Ask turn runs in `default` mode, where a tool call that needs permission
//!    (including an unsandboxed command retry) reaches PeerSpec as a `can_use_tool` request.
//!    In Auto review, Claude Code's classifier decides first. Full access uses native
//!    `bypassPermissions` without PeerSpec's command sandbox or scoped file rules.
//!    A callback answered automatically or through the approval card returns `allow` with the
//!    tool input unchanged, or `deny`. Stop denies an open approval. Other unsupported control
//!    requests are denied.
//! 9. Subagents: a second PreToolUse hook makes every subagent call run in the foreground, so the
//!    turn ends after its subagents. Their messages (`parent_tool_use_id`) become their own work
//!    steps, and their permission requests are decided like the turn's.
//!
//! The terminal output, the `result` line's Markdown (SPEC-026 D1), goes through the neutral
//! [`FinalOutput`] path.
use super::super::acp::file_authority::{FileAuthority, FileDecision};
use super::executable;
use super::invocation::{
    ASK_USER_QUESTION, CONTRACT_VERSION, Grant, PermissionMode, SUBAGENT_CALL, SUBAGENT_TOOL,
    Session, turn_tools,
};
use super::live::{LiveProcess, SessionLaunch, SessionPurpose};
use super::session_history;
use super::stream::{Expected, Line, MessageProgress, Stream, ToolKind, tool_kind};
use super::turn_folder;
use crate::agent::companion::{self, Purpose};
use crate::agent::policy::{
    ContainmentPolicy, ContainmentProperty, Enforcement, Integration, IntegrationRecord,
    IntegrationState, PropertyRecord, RunContainment, ToolClass,
};
use crate::agent::runner::{Command, persist};
use crate::agent::{
    Access, AgentAnswer, AgentAnswerDelivery, AgentApprovalKind, AgentApprovalRequest,
    AgentConfiguration, AgentQuestion, AgentQuestionOption, AgentQuestionRequest, AgentRun,
    AgentRunStatus, AgentSteeringStatus, Capability, InputSupport, ModelRef, ProviderKind,
    approvals,
    capture::{Capture, SessionPlace, TurnPaths},
    choice, continuity,
    extensions::{self, McpServer},
    fork_start, instructions,
    output::FinalOutput,
    persistence, questions,
    side_chat_start::{SideChatStart, TranscriptReason},
    steering,
    stop::StopCheckpoint,
    unavailable,
};
use crate::{Cancellation, CoreState, WorkbenchError};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// How long a started process may take to report `system/init`.
pub(super) const INIT_TIMEOUT: Duration = Duration::from_secs(120);
/// How long an interrupted turn gets to report its `result` before its tree ends.
const INTERRUPT_GRACE: Duration = Duration::from_secs(5);
/// Live run snapshots are persisted at most this often while only the preview changes.
const SNAPSHOT_INTERVAL: Duration = Duration::from_secs(1);
/// How long a finished turn waits for the outcome of cancelling messages that did not start.
const CANCEL_GRACE: Duration = Duration::from_secs(5);
/// The id of the control request that registers the question hook.
pub(super) const HOOK_REQUEST_ID: &str = "peer-spec-hooks";
/// The callback id Claude Code names when the question tool is called.
const ASK_HOOK: &str = "ask_hook";
/// Checks direct project file writes before provider approvals or its classifier can allow them.
const PROJECT_WRITE_HOOK: &str = "project_write_hook";
/// The callback of the hook that keeps subagents in the foreground.
const SUBAGENT_HOOK: &str = "subagent_hook";
/// The callback of the hook that keeps the main agent's automatic turns reading only.
const READING_HOOK: &str = "reading_hook";
/// The tool calls that [`READING_HOOK`] is asked about: all but those that only read.
const READING_HOOK_MATCHER: &str = "^(?!(Read|Grep|Glob|WebSearch|WebFetch)$)";
/// What an automatic turn learns about a call that does more than read.
const READING_REFUSED: &str =
    "Nobody asked for this turn, so it can only read. Say in your answer what you would do.";
/// The run-details notice, and the denial reason, when Claude Code refuses the question hook.
const HOOK_REFUSED_NOTICE: &str = "Claude Code did not accept PeerSpec's question hook, so the agent could not ask questions in this turn.";
/// The response to a malformed or protected file edit request.
const EDIT_REFUSED: &str =
    "PeerSpec refused this file change because the path is invalid or protected.";
/// How long Claude Code waits for an answer before its hook times out (probe 3: one hour).
const ASK_HOOK_TIMEOUT_SECONDS: u64 = 3600;

/// Runs one admitted Claude Code turn of `run` to its completed output.
pub(in crate::agent) fn turn(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    configuration: &AgentConfiguration,
    capture: &Capture,
    stop: &StopCheckpoint,
    commands: &mpsc::Receiver<Command>,
) -> Result<FinalOutput, WorkbenchError> {
    stop.check()?;
    let settings = persistence::settings_at(state.directory())?;
    let executable = state
        .claude_models()
        .require_ready(&settings.claude, &capture.scratch, stop.cancellation())
        .map_err(crate::agent::setup_failure)?;
    // The models the program lists (cached; discovered on a miss), as Codex's session opening
    // does: a saved level the model no longer offers becomes its default (SPEC-021 REQ-137.2), a
    // model it does not list is refused.
    let models = state.claude_models().models_offering(
        &executable,
        capture.working_directory(),
        &capture.scratch,
        &configuration.model,
        stop.cancellation(),
    )?;
    stop.check()?;
    let configuration = &choice::with_offered_effort(configuration.clone(), &models.models())?;
    let reported_models = models.reported_ids(&configuration.model.model_id);
    // Every listed Claude Code model reads images; a design request's pictures go by path to one
    // the listing does not describe (SPEC-024 REQ-184.2).
    let image_input = models
        .models()
        .iter()
        .find(|model| model.is(&configuration.model))
        .map_or(InputSupport::Unknown, |model| model.image_input);
    let web = settings.claude_web;
    // An automatic turn is started exactly like the turn it follows, so the session's cached
    // beginning stays; what it may do is decided per tool call ([`READING_HOOK`]).
    let automatic = capture.purpose == Purpose::Exchange;
    let access = if automatic {
        crate::agent::Access::new(capture.access.mode())
    } else {
        capture.access
    };
    let place = SessionPlace {
        access,
        ..capture.place()
    };
    let permission_mode = PermissionMode::for_turn(access);
    let (policy, has_second_agent) = {
        let reads = state.reads()?;
        let version = continuity::policy_version(&reads, &run.context_id)?;
        (
            ContainmentPolicy::for_version(version, state.directory())?,
            companion::is_with_main_agent(&reads, &run.context_id)?,
        )
    };
    let mcp_servers = place.mcp_servers()?;
    let requested = boundary(
        capture.working_directory(),
        &capture.repository.root,
        capture.project_directory.as_deref(),
        &policy,
        &mcp_servers,
        access,
    );
    let continuation =
        continuity::load(&*state.reads()?, run)?.for_extension_boundary(&requested)?;
    // A side chat's first context forks the parent's session when admission planned it (SPEC-033
    // REQ-255, D18). Claude Code has no answer before the process starts, so a failed fork ends
    // the turn and never falls back.
    let fork = continuation
        .thread_id
        .is_none()
        .then(|| capture.planned_fork())
        .flatten();
    // A forked discussion's copy ends with an earlier answer, which is looked up first: without it
    // the turn starts from the transcript.
    let until = match fork.and_then(|fork| Some((fork, fork.after_run.as_deref()?))) {
        None => None,
        Some((fork, run_id)) => {
            // The history as it is now; a run that writes to it afterwards is not read.
            let history = session_history::open(&fork.parent_thread_id);
            let later_runs = fork_start::later_runs(&*state.reads()?, run_id)?;
            history.and_then(|history| session_history::answer_of(history, run_id, &later_runs))
        }
    };
    let fork = match fork {
        Some(fork) if fork.after_run.is_some() && until.is_none() => {
            capture.settle_side_chat_start(SideChatStart::Transcript {
                reason: TranscriptReason::Rejected,
            })?;
            None
        }
        fork => fork,
    };
    if let Some(fork) = fork {
        capture.settle_side_chat_start(SideChatStart::Fork(fork.clone()))?;
        let guard = state.writer()?;
        crate::agent::cost::seed_fork(
            &guard.store.connection,
            &crate::agent::cost::Entry {
                run_id: &run.run_id,
                conversation_id: &run.conversation_id,
                context_id: &run.context_id,
                provider: ProviderKind::ClaudeCode,
                currency: super::usage::CURRENCY,
            },
            &fork.parent_thread_id,
            None,
            &crate::diagnostics_log::utc_timestamp(std::time::SystemTime::now()),
        )?;
    }
    capture.write_turn_context(
        &continuation,
        continuation.thread_id.is_some(),
        web,
        &policy.denied_reads,
    )?;
    let folder = turn_folder::folder(
        turn_folder::Provider::Claude,
        state.directory(),
        &run.context_id,
    )?;
    let folder = turn_folder::prepare(folder, &capture.directory)?;
    let session = match (continuation.thread_id, fork) {
        (Some(id), _) => Session::Resume(id),
        (None, Some(fork)) => Session::Fork {
            parent: fork.parent_thread_id.clone(),
            new: uuid::Uuid::new_v4().to_string(),
            until,
        },
        (None, None) => Session::New(uuid::Uuid::new_v4().to_string()),
    };
    let mut launch = SessionLaunch::new(
        state.claude_models(),
        &executable,
        configuration,
        &session,
        &place,
        &folder,
        &policy,
        &settings,
        &mcp_servers,
        SessionPurpose::Turn,
    )?;
    launch.identity.keeps_automatic_turns_reading = automatic || has_second_agent;
    let grant = launch.invocation.grant;
    let project_write_hook = launch.invocation.uses_project_write_hook();
    // Restricted file tools may not edit the canonical repository of a specification turn,
    // PeerSpec's data folder or a side chat's parent workspace outside the granted folders.
    let protected: Vec<PathBuf> = capture
        .project_directory
        .is_none()
        .then(|| capture.repository.root.clone())
        .into_iter()
        .chain([state.directory().to_path_buf(), folder.context.clone()])
        .chain(capture.parent_workspace.clone())
        .collect();
    // Names the run in Claude Code's own history, where a later fork finds its answer.
    let message_id = run.run_id.clone();
    let paths = TurnPaths {
        scratch: &folder.scratch,
        turn_context: &folder.turn_context,
        attachments: &folder.attachments,
    };
    let message = user_message(capture, grant, paths, &message_id, stop.cancellation())?;
    let mut lease = state.claude_processes().checkout(&run.context_id)?;
    lease.reuse(&launch.identity, &session);
    if let Err(stopped) = stop.check() {
        // Nothing was written: an idle process stays for the next turn.
        lease.keep();
        return Err(stopped);
    }
    {
        let guard = state.writer()?;
        continuity::pending(&guard.store.connection, run)?;
    }
    // Until Claude Code reports that the message started, nothing was submitted for certain: a
    // failure to start or to accept the message clears the fence (C-09), like a rejected thread
    // opening. The question hook is registered once per process (probe 3); a changed model is
    // switched in place and confirmed by the turn's `system/init` (probe 6).
    let mut model_request = None;
    let delivered = (|| {
        model_request = lease.start(launch, stop)?;
        let live = lease.live.as_mut().expect("the process was started");
        if automatic && !live.keeps_reading(stop)? {
            return Err(unavailable(
                "This Claude Code cannot keep an automatic answer from changing anything. Update Claude Code. Nothing was sent.",
            ));
        }
        live.process.send(&message, stop.cancellation())
    })();
    if let Err(error) = delivered {
        if automatic
            && lease
                .live
                .as_ref()
                .is_some_and(|live| live.hook_registered && live.reading_enforced == Some(false))
        {
            // Nothing was written: the process stays for the person's next turn.
            lease.keep();
        }
        let guard = state.writer()?;
        continuity::clear_pending(&guard.store.connection, run)?;
        return Err(error);
    }
    run.status = AgentRunStatus::Running;
    let mut work_steps = crate::agent::work_steps::begin(state, &run.run_id)?;
    let live = lease.live.as_mut().expect("the process was started");
    if !live.hook_registered {
        work_steps.notice(state, &run.run_id, HOOK_REFUSED_NOTICE)?;
    }
    persist(state, run)?;
    let stream = Stream::knowing(live.hidden_reasoning.clone());
    let mut turn = Live {
        live,
        stream,
        work_steps,
        // The launch's grant borrows the session for the rest of the turn.
        session: session.clone(),
        message_id,
        model_request,
        requested,
        policy: &policy,
        grant,
        project_authority: capture
            .project_directory
            .as_ref()
            .filter(|_| project_write_hook)
            .map(|project| {
                FileAuthority::new(
                    vec![project.clone(), folder.scratch.clone()],
                    protected.clone(),
                    &policy,
                    access,
                )
            }),
        writable: FileAuthority::new(
            grant
                .writable()
                .into_iter()
                .map(Path::to_path_buf)
                .collect(),
            protected,
            &policy,
            access,
        ),
        access,
        purpose: capture.purpose,
        another_persons_request: capture.another_persons_request,
        phone_origin: approvals::is_phone_origin(
            &*state.reads()?,
            &run.run_id,
            &run.conversation_id,
        )?,
        tools: turn_tools(grant, web),
        mcp_servers: &mcp_servers,
        web,
        permission_mode,
        reported_models: &reported_models,
        last_persisted: Instant::now(),
        dirty: false,
        interrupt: None,
        steering: Steering::default(),
        image_input,
        initialized: false,
        own_started: false,
        acknowledged: false,
        ended_on_result: false,
        question: None,
        answered: None,
    };
    let result = turn.drive(state, run, configuration, capture, stop, commands);
    if result.is_err() {
        // The terminal snapshot keeps the latest provisional text.
        turn.preview_into(run);
    }
    // The process serves the context's next turn only when this one ended on its `result`, its
    // message was acknowledged (otherwise the fence stays set and the session is not resumed)
    // and no steered message runs after it.
    let reusable = turn.ended_on_result
        && turn.acknowledged
        && !turn.steering.started_after_result
        && turn.steering.sent.is_empty();
    turn.work_steps.flush(state, &run.run_id)?;
    turn.live.hidden_reasoning = turn.stream.into_hidden_reasoning();
    if reusable {
        lease.keep();
    }
    drop(lease);
    result
}

/// The context boundary a Claude Code session keeps: resuming it with another contract, policy,
/// working directory (the workspace), repository or deny list is refused. A changed extension
/// MCP server set opens a replacement session with the local discussion replayed. A context
/// without extension servers records none, as before extensions existed. The grant is not part
/// of it: a session resumes with another tool set (proven). Full access is (SPEC-035 D2): turning
/// it on or off opens a replacement session with the local discussion replayed.
pub(super) fn boundary(
    working_directory: &std::path::Path,
    repository_root: &std::path::Path,
    project_directory: Option<&std::path::Path>,
    policy: &ContainmentPolicy,
    mcp_servers: &[McpServer],
    access: Access,
) -> Value {
    let read_rules = json!(super::invocation::read_rules(policy));
    let mut boundary = json!({
        "provider": ProviderKind::ClaudeCode.id(),
        "contract": CONTRACT_VERSION,
        "policy_version": policy.version(),
        "working_directory": working_directory,
        "repository_root": repository_root,
        "settings_digest": crate::files::digest(read_rules.to_string().as_bytes()),
    });
    if let Some(project) = project_directory {
        boundary["project_write_directory"] = json!(project);
    }
    extensions::add_to_boundary(&mut boundary, mcp_servers);
    continuity::mark_access(&mut boundary, access);
    boundary
}

/// The one user message of a turn: the turn prompt with the skills the message selected (their
/// captured instructions, as OpenCode receives them; Claude Code's own skill loading stays off),
/// then each application or untrusted context entry in its own marked section (Codex receives the
/// same entries as structured context), changed stable instructions included (SPEC-026 D4, probe
/// 1). The turn context states the editing means of `grant`. The prompt and the entries are
/// recorded as the turn's effective input (SPEC-020 REQ-132.3); no output schema is sent
/// (SPEC-026 D1).
fn user_message(
    capture: &Capture,
    grant: Grant<'_>,
    paths: TurnPaths<'_>,
    message_id: &str,
    cancellation: &Cancellation,
) -> Result<Value, WorkbenchError> {
    let mut prompt = capture.turn_prompt()?;
    if let Some(skills) = crate::agent::skills::selected_skills_prompt(capture, cancellation)? {
        prompt.push_str(&skills);
    }
    let context = capture.additional_context(grant.editing_means(), Some(paths))?;
    instructions::record_effective_input(capture, &prompt, &context)?;
    let mut text = prompt;
    if let Value::Object(entries) = context {
        for (name, entry) in entries {
            let kind = entry["kind"].as_str().unwrap_or("untrusted");
            let value = entry["value"].as_str().unwrap_or_default();
            text.push_str(&format!("\n\n<{name} kind=\"{kind}\">\n{value}\n</{name}>"));
        }
    }
    Ok(json!({
        "type": "user",
        "uuid": message_id,
        "message": {"role": "user", "content": content(capture, text)?},
        "parent_tool_use_id": null,
        "session_id": "",
    }))
}

/// The `content` of the user message: an image block for each image of the triggering message
/// (its bytes inline, base64), then the text. Files that are not images are only listed in the
/// text, by path.
fn content(capture: &Capture, text: String) -> Result<Vec<Value>, WorkbenchError> {
    image_content(&capture.image_inputs()?, text)
}

/// Images precede text in both a new turn and a steering message.
fn image_content(
    images: &[crate::agent::capture::attachments::ImageInput],
    text: String,
) -> Result<Vec<Value>, WorkbenchError> {
    let mut blocks = Vec::new();
    for image in images {
        let bytes = std::fs::read(&image.path)?;
        blocks.push(image_block(&image.media_type, &bytes));
    }
    blocks.push(json!({"type": "text", "text": text}));
    Ok(blocks)
}

/// A stream-json image content block.
fn image_block(media_type: &str, bytes: &[u8]) -> Value {
    json!({"type": "image", "source": {
        "type": "base64", "media_type": media_type, "data": super::super::base64::encode(bytes)}})
}

/// The enforcement matrix of a Claude Code run under `policy` with `grant` (REQ-066.2, SPEC-016
/// DD-08). File tools are provider-enforced except under native Full access. Command rows report
/// the weakest available path: Bash can run outside its sandbox after approval on macOS, and
/// always runs outside it on platforms without a sandbox or under Full access. Integrations
/// are verified at session start. None of these rows is probed.
pub(in crate::agent) fn matrix(
    policy: &ContainmentPolicy,
    grant: Grant<'_>,
) -> Vec<PropertyRecord> {
    let record = |tool_class, property, enforcement| PropertyRecord {
        tool_class,
        property,
        enforcement,
        residual_risk: None,
        probed: false,
    };
    let file_enforcement = if matches!(grant, Grant::Unrestricted) {
        Enforcement::NotSandboxed
    } else {
        Enforcement::ProviderEnforced
    };
    let mut rows = Vec::new();
    for property in policy.properties() {
        match property {
            ContainmentProperty::DeniedReads
            | ContainmentProperty::WorkspaceOnlyWrites
            | ContainmentProperty::ScratchOnlyWrites => {
                rows.push(record(ToolClass::FileTools, property, file_enforcement))
            }
            ContainmentProperty::DisabledIntegrations => rows.push(record(
                ToolClass::Integrations,
                property,
                Enforcement::ProviderEnforced,
            )),
            // File tools open no connection; only commands can reach the network.
            ContainmentProperty::NoNetwork => {}
        }
        if matches!(grant, Grant::Commands { .. } | Grant::Unrestricted)
            && property != ContainmentProperty::DisabledIntegrations
        {
            rows.push(record(
                ToolClass::ShellCommands,
                property,
                Enforcement::NotSandboxed,
            ));
        }
    }
    rows
}

/// The integrations of a verified session start: no MCP server or plugin; web search (and
/// fetch) exactly when the turn named the web tools.
fn integrations(web: bool) -> Vec<IntegrationRecord> {
    let web = if web {
        IntegrationState::Enabled
    } else {
        IntegrationState::Disabled
    };
    vec![
        IntegrationRecord::new(Integration::McpServers, IntegrationState::Disabled),
        IntegrationRecord::new(Integration::Plugins, IntegrationState::Disabled),
        IntegrationRecord::new(Integration::WebSearch, web),
    ]
}

/// The control request that registers the PreToolUse hook for the question tool, sent before
/// the user message (probe 3).
pub(super) fn hook_registration(project: bool) -> Value {
    let mut hooks = vec![
        json!({"matcher": ASK_USER_QUESTION,
            "hookCallbackIds": [ASK_HOOK], "timeout": ASK_HOOK_TIMEOUT_SECONDS}),
        json!({"matcher": format!("{SUBAGENT_TOOL}|{SUBAGENT_CALL}"),
            "hookCallbackIds": [SUBAGENT_HOOK]}),
    ];
    if project {
        hooks.push(
            json!({"matcher":"Edit|Write", "hookCallbackIds":[PROJECT_WRITE_HOOK], "timeout":ASK_HOOK_TIMEOUT_SECONDS})
        );
    }
    json!({"type": "control_request", "request_id": HOOK_REQUEST_ID, "request": {
        "subtype": "initialize", "hooks": {"PreToolUse": hooks}}})
}

/// Adds to `registration` the hook that decides each tool call that does more than read. Claude Code
/// refuses the call when that hook fails.
pub(super) fn add_reading_hook(registration: &mut Value) {
    if let Some(hooks) = registration["request"]["hooks"]["PreToolUse"].as_array_mut() {
        hooks.push(json!({"matcher": READING_HOOK_MATCHER,
            "hookCallbackIds": [READING_HOOK], "onFailure": "block"}));
    }
}

/// A direct project file edit decided by its canonical path: within the selected project or
/// scratch, outside them (asked, or allowed under full access), or refused.
fn project_write_decision(authority: &FileAuthority, input: &Value) -> FileDecision {
    if is_edit(&input["tool_name"]) {
        edit_decision(authority, &input["tool_input"]["file_path"])
    } else {
        FileDecision::Deny
    }
}

/// The subagent hook's answer: the call runs in the foreground. Claude Code otherwise ends the
/// turn while a background subagent still works, and its work and result would be lost.
fn foreground_response(request_id: &str, mut input: Value) -> Value {
    input["run_in_background"] = json!(false);
    json!({"type":"control_response", "response":{"subtype":"success", "request_id":request_id,
        "response":{"hookSpecificOutput":{"hookEventName":"PreToolUse", "updatedInput":input}}}})
}

/// Whether `tool` names one of the edit tools a grant can name.
fn is_edit(tool: &Value) -> bool {
    matches!(tool.as_str(), Some("Edit" | "Write"))
}

/// What `authority` decides for an edit of the canonical path `file_path`; no path is refused.
fn edit_decision(authority: &FileAuthority, file_path: &Value) -> FileDecision {
    file_path.as_str().map_or(FileDecision::Deny, |path| {
        authority.decide(&json!({"locations":[{"path":path}]}), true)
    })
}

/// The project write hook's answer: allow, deny, or no decision for an edit the person decides,
/// so Claude Code's own permission flow asks for it (`can_use_tool`), where the turn answers it.
fn project_write_response(request_id: &str, decision: FileDecision) -> Value {
    match decision {
        FileDecision::Deny => denial(
            request_id,
            Some(HOOK_CALLBACK),
            "This write is outside the selected project or targets a protected path.",
        ),
        FileDecision::Allow => json!({"type":"control_response", "response":{"subtype":"success",
            "request_id":request_id, "response":{"hookSpecificOutput":{"hookEventName":"PreToolUse",
            "permissionDecision":"allow"}}}}),
        FileDecision::Ask => no_decision(request_id),
    }
}

/// A hook's answer that leaves the call to Claude Code's own permission flow.
fn no_decision(request_id: &str) -> Value {
    json!({"type":"control_response", "response":{"subtype":"success",
        "request_id":request_id, "response":{}}})
}

/// Whether `tool` is one of PeerSpec's own, which decide themselves what an automatic turn may call.
fn is_peer_spec_tool(tool: &Value) -> bool {
    tool.as_str()
        .and_then(|name| name.strip_prefix("mcp__"))
        .and_then(|name| name.strip_prefix(crate::agent::tools::SERVER_NAME))
        .is_some_and(|name| name.starts_with("__"))
}

/// A request of Claude Code the person has not answered yet: a question asked through the hook,
/// or a tool call to approve.
#[derive(Debug)]
struct OpenQuestion {
    /// The control request id, also the question record's request id.
    request_id: String,
    tool_use_id: String,
    /// The tool input as Claude Code sent it; the answer returns it (with `answers` added for a
    /// question).
    input: Value,
    kind: OpenKind,
}

/// What an [`OpenQuestion`] asks.
#[derive(Debug)]
enum OpenKind {
    /// The question tool's hook callback; the question texts in order, which key the answers.
    Question { texts: Vec<String> },
    /// A `can_use_tool` permission request (`agent::approvals`).
    Approval,
}

impl OpenKind {
    /// The subtype of the control request it came as, which decides the form of its denial.
    fn subtype(&self) -> &'static str {
        match self {
            Self::Question { .. } => HOOK_CALLBACK,
            Self::Approval => CAN_USE_TOOL,
        }
    }
}

/// The control request subtype of the question hook's callback.
const HOOK_CALLBACK: &str = "hook_callback";
/// The control request subtype of a permission request.
const CAN_USE_TOOL: &str = "can_use_tool";

/// The question record's id of the question at `index`.
fn question_id(index: usize) -> String {
    format!("question-{index}")
}

/// The question form's request for the question tool's `input` (probe 3: `questions` with
/// `question`, `header`, `options` of `label` and `description`, `multiSelect`). Every question
/// also takes a written answer, as Claude Code's own form does. A shape the form cannot show is
/// refused with the reason, which Claude Code receives as the hook's denial; the bounds are
/// checked when the request is recorded.
fn question_request(
    request_id: &str,
    input: &Value,
) -> Result<(AgentQuestionRequest, Vec<String>), String> {
    let malformed =
        || "PeerSpec could not show this question: its shape is not supported.".to_owned();
    let asked = input["questions"]
        .as_array()
        .filter(|asked| !asked.is_empty())
        .ok_or_else(malformed)?;
    let mut questions = Vec::new();
    let mut texts = Vec::new();
    for (index, asked) in asked.iter().enumerate() {
        let text = asked["question"].as_str().ok_or_else(malformed)?;
        let options = match &asked["options"] {
            Value::Null => Vec::new(),
            Value::Array(options) => options
                .iter()
                .map(|option| {
                    Ok(AgentQuestionOption {
                        label: option["label"].as_str().ok_or_else(malformed)?.to_owned(),
                        description: option["description"]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned(),
                    })
                })
                .collect::<Result<_, String>>()?,
            _ => return Err(malformed()),
        };
        questions.push(AgentQuestion {
            id: question_id(index),
            header: asked["header"].as_str().unwrap_or_default().to_owned(),
            question: text.to_owned(),
            options,
            is_secret: false,
            is_other: true,
        });
        texts.push(text.to_owned());
    }
    Ok((
        AgentQuestionRequest {
            request_id: request_id.to_owned(),
            questions,
            is_blocking: true,
            is_async_message: false,
            approval: None,
        },
        texts,
    ))
}

/// The hook's answer to the question request `request_id` with the admitted `answers`: `allow`,
/// with the tool `input` as sent plus `answers` keyed by question text (several chosen labels
/// joined with ", ", a written answer as given; probe 3).
fn answer_response(
    request_id: &str,
    mut input: Value,
    texts: &[String],
    answers: &[AgentAnswer],
) -> Value {
    let mut answered = serde_json::Map::new();
    for (index, text) in texts.iter().enumerate() {
        if let Some(answer) = answers
            .iter()
            .find(|answer| answer.question_id == question_id(index))
        {
            answered.insert(text.clone(), json!(answer.answers.join(", ")));
        }
    }
    input["answers"] = Value::Object(answered);
    json!({"type": "control_response", "response": {"subtype": "success",
        "request_id": request_id, "response": {"hookSpecificOutput": {
            "hookEventName": "PreToolUse", "permissionDecision": "allow",
            "permissionDecisionReason": "PeerSpec answered", "updatedInput": input}}}})
}

/// The answer to the permission request `request_id` for `decision`: `allow` with the tool input
/// unchanged, or `deny`.
fn approval_response(
    request_id: &str,
    input: Value,
    decision: approvals::ApprovalDecision,
) -> Value {
    match decision {
        approvals::ApprovalDecision::Allow => json!({"type": "control_response", "response": {
            "subtype": "success", "request_id": request_id,
            "response": {"behavior": "allow", "updatedInput": input}}}),
        approvals::ApprovalDecision::Deny => {
            denial(request_id, Some(CAN_USE_TOOL), "The person denied this.")
        }
    }
}

/// The approval request of a `can_use_tool` permission request: what the tool would do, from its
/// name and input, with the path Claude Code names as blocked and its stated reason. Commands
/// that run outside the sandbox identify that consequence even if Claude Code omitted a reason.
fn approval_request(request: &Value, outside_sandbox: bool) -> AgentApprovalRequest {
    let tool = request["tool_name"].as_str().unwrap_or_default();
    let input = &request["input"];
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let mut paths: Vec<String> = [
        &input["file_path"],
        &input["notebook_path"],
        &request["blocked_path"],
    ]
    .into_iter()
    .filter_map(text)
    .collect();
    paths.dedup();
    let (kind, command, host) = match tool_kind(tool) {
        ToolKind::Command => (AgentApprovalKind::Command, text(&input["command"]), None),
        ToolKind::FileEdit => (AgentApprovalKind::FileChange, None, None),
        ToolKind::WebFetch => (
            AgentApprovalKind::NetworkAccess,
            None,
            input["url"]
                .as_str()
                .and_then(|url| url.split("://").nth(1))
                .and_then(|rest| rest.split(['/', '?', '#']).next())
                .map(str::to_owned),
        ),
        _ => (AgentApprovalKind::ProviderTool, None, None),
    };
    let mut reason = text(&request["decision_reason"]).or_else(|| text(&request["description"]));
    if outside_sandbox {
        let warning = "This command runs outside the sandbox and can access files and the network with your account's permissions.";
        reason = Some(match reason {
            Some(reason) => format!("{warning} {reason}"),
            None => warning.into(),
        });
    }
    AgentApprovalRequest {
        kind,
        command,
        tool: Some(tool.to_owned()).filter(|tool| !tool.is_empty()),
        input: (!input.is_null()).then(|| input.to_string()),
        cwd: text(&request["cwd"]),
        paths,
        network_host: host,
        reason,
    }
}

/// The denial of the control request `request_id` of `subtype` with `reason`: a hook callback's
/// `deny`, a permission request's `deny`, else an error response.
pub(super) fn denial(request_id: &str, subtype: Option<&str>, reason: &str) -> Value {
    let response = match subtype {
        Some(HOOK_CALLBACK) => json!({"hookSpecificOutput": {"hookEventName": "PreToolUse",
            "permissionDecision": "deny", "permissionDecisionReason": reason}}),
        Some(CAN_USE_TOOL) => json!({"behavior": "deny", "message": reason}),
        _ => {
            return json!({"type": "control_response", "response": {"subtype": "error",
                "request_id": request_id, "error": reason}});
        }
    };
    json!({"type": "control_response", "response": {"subtype": "success",
        "request_id": request_id, "response": response}})
}

/// A started turn on its context's process and what its stream has shown so far.
struct Live<'a> {
    /// The context's process; it may have served earlier turns and may serve later ones.
    live: &'a mut LiveProcess,
    stream: Stream,
    work_steps: crate::agent::work_steps::TurnWorkSteps,
    session: Session,
    /// The `uuid` of the turn's user message: its `command_lifecycle` events and the `result`
    /// that names it belong to this turn (probe 6).
    message_id: String,
    /// The `set_model` control request sent before the message, until it is answered.
    model_request: Option<String>,
    requested: Value,
    policy: &'a ContainmentPolicy,
    grant: Grant<'a>,
    /// Direct project turns validate each file edit against canonical selected-project paths.
    project_authority: Option<FileAuthority>,
    /// The grant's writable folders and the protected ones, which decide an edit Claude Code
    /// asks about (its file system roots would otherwise let edits reach anywhere).
    writable: FileAuthority,
    /// The turn's access (SPEC-035 D1), which answers what no rule allows.
    access: Access,
    purpose: Purpose,
    /// The turn answers another person's request: the discussion's allowed commands do not apply.
    another_persons_request: bool,
    /// Phone-origin turns require an individual computer decision for every approval.
    phone_origin: bool,
    /// The tools the turn named, which `system/init` must report (`invocation::turn_tools`).
    tools: Vec<&'static str>,
    /// The extensions' MCP servers the turn passed; `system/init` may report only these.
    mcp_servers: &'a [McpServer],
    /// Whether the turn named the web tools; its commands have the network too.
    web: bool,
    /// The mode the process was started with, which `system/init` must report.
    permission_mode: PermissionMode,
    /// What `system/init` may report as the chosen model (`stream::Expected::models`).
    reported_models: &'a [&'a str],
    last_persisted: Instant,
    /// The preview changed since the last persisted snapshot.
    dirty: bool,
    /// When the interrupt was sent, with the stop that caused it.
    interrupt: Option<(Instant, WorkbenchError)>,
    steering: Steering,
    /// The selected model's discovered image support, retained for later steering messages.
    image_input: InputSupport,
    /// This turn's `system/init` was verified (it repeats every turn of a process).
    initialized: bool,
    /// The turn's message reported `started`, or the `result` named it: the delivery evidence.
    own_started: bool,
    /// The context records the message as delivered and the fence is clear.
    acknowledged: bool,
    /// The turn ended on its `result`, so the process can serve the next turn.
    ended_on_result: bool,
    /// The question waiting for the person's answer; Claude Code asks one at a time.
    question: Option<OpenQuestion>,
    /// The answered question's record id and tool use, until Claude Code reports that tool's
    /// result (the delivery evidence).
    answered: Option<(String, String)>,
}

/// The messages steered into the running turn that are not decided yet (SPEC-016 DD-13a). The
/// durable `agent_steering` rows stay the source of truth; this tracks only what this process was
/// sent.
#[derive(Default)]
struct Steering {
    /// The session reported message lifecycle events and its live turn is registered.
    enabled: bool,
    pull: steering::Pull,
    /// Sent and neither started nor dropped yet, by request id (the message's `uuid`).
    sent: Vec<String>,
    /// Cancel control requests awaiting their response, by control request id → request id.
    cancels: Vec<(String, String)>,
    /// The final answer is written: nothing more is sent, and what did not start is cancelled.
    closed: bool,
    /// The `result` arrived: a message starting now runs after the turn and is not delivered.
    ended: bool,
    /// A message started after `result`: the session holds input the turn did not take.
    started_after_result: bool,
}

impl Live<'_> {
    fn drive(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        configuration: &AgentConfiguration,
        capture: &Capture,
        stop: &StopCheckpoint,
        commands: &mpsc::Receiver<Command>,
    ) -> Result<FinalOutput, WorkbenchError> {
        let started = Instant::now();
        loop {
            self.work_steps.flush_due(state, &run.run_id)?;
            while let Ok(command) = commands.try_recv() {
                match command {
                    Command::Steering => self.steering.pull.wake(),
                    Command::Answers {
                        request_id,
                        admission_id,
                    } => self.answer(state, run, &request_id, &admission_id)?,
                }
            }
            if let Some((sent, _)) = &self.interrupt {
                if sent.elapsed() >= INTERRUPT_GRACE {
                    return Err(self.stopped());
                }
            } else if let Err(error) = stop.check() {
                self.deny_open_question();
                self.interrupt(error);
            }
            if !self.initialized && started.elapsed() >= INIT_TIMEOUT && self.interrupt.is_none() {
                return Err(unavailable(&format!(
                    "Claude Code did not start its session within {} seconds.",
                    INIT_TIMEOUT.as_secs()
                )));
            }
            self.flush(state, run)?;
            self.deliver(state, run)?;
            let line = match self
                .live
                .process
                .receiver
                .recv_timeout(Duration::from_millis(100))
            {
                Ok(Ok(line)) => line,
                Ok(Err(_)) => {
                    return Err(unavailable(
                        "Claude Code sent output PeerSpec could not read. Retained output is provisional.",
                    ));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if self.interrupt.is_some() {
                        return Err(self.stopped());
                    }
                    return Err(crate::agent::turn_failure(
                        crate::TurnFailureKind::Transient,
                        "Claude Code ended without a result. Retained output is provisional.",
                    ));
                }
            };
            let expected = Expected {
                session_id: self.session.id(),
                models: self.reported_models,
                minimum_version: executable::MINIMUM_VERSION,
                tools: &self.tools,
                mcp_servers: self.mcp_servers,
                permission_mode: self.permission_mode,
            };
            self.live.note_hooks(&line);
            match self.stream.line(&line, &expected, self.work_steps.len())? {
                Line::Init(init) => {
                    if self.initialized {
                        return Err(unavailable("Claude Code started its session twice."));
                    }
                    self.initialized = true;
                    self.started(state, run, capture, &init.capabilities)?;
                    if self.own_started {
                        self.acknowledge(state, run, capture)?;
                    }
                    run.effective_model = Some(ModelRef {
                        provider: ProviderKind::ClaudeCode,
                        model_id: init.model,
                    });
                    run.effective_reasoning_effort = Some(configuration.reasoning_effort.clone());
                    persist(state, run)?;
                }
                Line::Preview(commentary) => {
                    self.dirty = true;
                    self.work_steps.insert(state, &run.run_id, commentary)?;
                }
                Line::WorkSteps(steps) => {
                    if !self.initialized {
                        return Err(unavailable(
                            "Claude Code reported work before its session was verified.",
                        ));
                    }
                    self.answer_delivered(state, run, &steps)?;
                    // The message before a step is shown before it.
                    self.save_preview(state, run)?;
                    self.work_steps.record(state, &run.run_id, steps)?;
                }
                // Limits come only from the user's own runs (REQ-068.4, SPEC-012 D6).
                Line::RateLimit(bucket) => {
                    state
                        .provider_limits()
                        .record_reported(ProviderKind::ClaudeCode, bucket);
                    crate::agent::limits::publish(state, ProviderKind::ClaudeCode);
                }
                Line::Finished(finished) => {
                    let names_message = finished.user_message_uuids.contains(&self.message_id);
                    if self.interrupt.is_some() {
                        // The interrupted turn's `result`: the process stays for the next turn.
                        // A message that started is in the session's history.
                        if self.initialized && (self.own_started || names_message) {
                            self.own_started = true;
                            self.acknowledge(state, run, capture)?;
                            self.record_usage(state, run, configuration);
                        }
                        self.ended_on_result = true;
                        return Err(self.stopped());
                    }
                    if !self.initialized
                        || finished.session_id != self.session.id()
                        || !names_message
                    {
                        return Err(unavailable(
                            "Claude Code's result does not belong to this turn's session.",
                        ));
                    }
                    self.own_started = true;
                    self.acknowledge(state, run, capture)?;
                    self.ended_on_result = true;
                    // Also an error result reports what the session holds now.
                    self.record_usage(state, run, configuration);
                    self.settle_steering(state, run, &finished.user_message_uuids)?;
                    // A reading may end without any text.
                    if capture.purpose == Purpose::Reading && !finished.is_error {
                        return Ok(FinalOutput::EmptyReply);
                    }
                    let Some(output) = finished.output.filter(|_| !finished.is_error) else {
                        let ended = format!(
                            "{}{}",
                            finished.subtype,
                            finished
                                .terminal_reason
                                .map(|reason| format!(", {reason}"))
                                .unwrap_or_default()
                        );
                        // Claude Code's own explanation says what went wrong; the subtype alone
                        // ("success" for an API error) does not.
                        return Err(unavailable(&match finished.error_text {
                            Some(text) => format!("Claude Code stopped the turn: {text} ({ended})"),
                            None => format!(
                                "Claude Code ended the turn with {ended}. Retained output is provisional."
                            ),
                        }));
                    };
                    return FinalOutput::parse(&output);
                }
                Line::Compacted => {
                    let guard = state.writer()?;
                    continuity::compacted_in_turn(&guard.store.connection, run, capture)?;
                }
                Line::Answering => self.close_steering(),
                Line::Message { uuid, progress } if uuid == self.message_id => match progress {
                    MessageProgress::Started => {
                        self.own_started = true;
                        if self.initialized {
                            self.acknowledge(state, run, capture)?;
                        }
                    }
                    // `cancelled` after `started` is an interrupted message, still in history.
                    MessageProgress::Dropped if self.own_started => {}
                    MessageProgress::Dropped => {
                        return Err(unavailable(
                            "Claude Code did not take the turn's message. No answer was published.",
                        ));
                    }
                },
                Line::Message { uuid, progress } => {
                    self.message_progress(state, run, &uuid, progress);
                }
                Line::ControlResponse {
                    request_id,
                    error: Some(reason),
                    ..
                } if self.model_request.as_ref() == Some(&request_id) => {
                    return Err(unavailable(&format!(
                        "Claude Code did not switch to the chosen model: {reason}"
                    )));
                }
                Line::ControlResponse {
                    request_id,
                    error: Some(_),
                    ..
                } if request_id == HOOK_REQUEST_ID => {
                    self.live.hook_registered = false;
                    if self.project_authority.is_some() {
                        return Err(unavailable(
                            "Claude Code refused the selected-project file boundary. No further project tools are allowed.",
                        ));
                    }
                    self.work_steps
                        .notice(state, &run.run_id, HOOK_REFUSED_NOTICE)?;
                }
                Line::ControlResponse {
                    request_id,
                    cancelled,
                    ..
                } => self.cancel_response(state, run, &request_id, cancelled),
                Line::ControlRequest {
                    request_id,
                    request,
                } => self.control_request(state, run, &request_id, request)?,
                Line::ControlCancel { request_id } => {
                    self.withdrawn(state, run, &request_id)?;
                }
                Line::Other => {}
            }
        }
    }

    /// A control request from Claude Code: the question hook's callback for `AskUserQuestion`
    /// becomes the run's open question and a permission request (`can_use_tool`) its approval
    /// request, unless the turn decides it at once: an edit by the turn's [`FileAuthority`],
    /// anything else by its access and, for a command no sandbox confines, the discussion's
    /// allowance ([`approvals::automatic_decision`]). Anything else, or a request while one is
    /// open or the turn is stopping, is denied.
    fn control_request(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        request_id: &str,
        mut request: Value,
    ) -> Result<(), WorkbenchError> {
        let asks_reading_hook =
            request["subtype"] == HOOK_CALLBACK && request["callback_id"] == READING_HOOK;
        if self.purpose == Purpose::Exchange
            && !(asks_reading_hook && is_peer_spec_tool(&request["input"]["tool_name"]))
        {
            return self.deny(request_id, request["subtype"].as_str(), READING_REFUSED);
        }
        if asks_reading_hook {
            return self
                .live
                .process
                .send(&no_decision(request_id), &Cancellation::new());
        }
        if !self.live.hook_registered
            && request["subtype"] == HOOK_CALLBACK
            && request["callback_id"] == ASK_HOOK
        {
            return self.deny(request_id, Some(HOOK_CALLBACK), HOOK_REFUSED_NOTICE);
        }
        if request["subtype"] == HOOK_CALLBACK && request["callback_id"] == PROJECT_WRITE_HOOK {
            let decision = match &self.project_authority {
                Some(authority)
                    if self.initialized
                        && self.live.hook_registered
                        && self.interrupt.is_none() =>
                {
                    project_write_decision(authority, &request["input"])
                }
                _ => FileDecision::Deny,
            };
            let response = project_write_response(request_id, decision);
            return self.live.process.send(&response, &Cancellation::new());
        }
        if request["subtype"] == HOOK_CALLBACK
            && request["callback_id"] == SUBAGENT_HOOK
            && request["input"]["tool_input"].is_object()
            && self.initialized
            && self.interrupt.is_none()
        {
            let input = request["input"]["tool_input"].take();
            return self.live.process.send(
                &foreground_response(request_id, input),
                &Cancellation::new(),
            );
        }
        let asks = request["subtype"] == HOOK_CALLBACK
            && request["callback_id"] == ASK_HOOK
            && request["input"]["tool_name"] == ASK_USER_QUESTION;
        let approves = request["subtype"] == CAN_USE_TOOL
            && request["tool_name"] != ASK_USER_QUESTION
            && request["tool_name"].is_string();
        // An explicitly requested retry is approved once. Where there is no command sandbox,
        // ordinary Bash requests can use the discussion's standing allowance.
        let bash = request["tool_name"] == "Bash";
        let sandbox_retry = bash && request["input"]["dangerouslyDisableSandbox"] == true;
        let unconfined_command =
            bash && matches!(self.grant, Grant::Commands { sandbox: None, .. });
        let for_discussion = unconfined_command && !sandbox_retry;
        if approves && self.initialized && self.interrupt.is_none() {
            let automatic = if is_edit(&request["tool_name"]) {
                match edit_decision(&self.writable, &request["input"]["file_path"]) {
                    FileDecision::Deny => {
                        return self.deny(request_id, Some(CAN_USE_TOOL), EDIT_REFUSED);
                    }
                    FileDecision::Allow => Some(approvals::ApprovalDecision::Allow),
                    FileDecision::Ask => None,
                }
            } else {
                approvals::automatic_decision(
                    &*state.reads()?,
                    &run.conversation_id,
                    self.access,
                    self.another_persons_request,
                    self.phone_origin,
                    for_discussion,
                )?
            };
            if let Some(decision) = automatic {
                let response = approval_response(request_id, request["input"].take(), decision);
                return self.live.process.send(&response, &Cancellation::new());
            }
        }
        let holds = self.initialized && self.question.is_none() && self.interrupt.is_none();
        if approves && holds {
            let approval = approvals::question_request(
                request_id.to_owned(),
                approval_request(&request, unconfined_command || sandbox_retry),
                self.another_persons_request,
                self.phone_origin,
                for_discussion,
            );
            let open = OpenQuestion {
                request_id: request_id.to_owned(),
                tool_use_id: request["tool_use_id"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                input: request["input"].take(),
                kind: OpenKind::Approval,
            };
            return self.hold(state, run, approval, open);
        }
        // Parallel tool calls can ask while another request waits for the person; say so, so the
        // agent asks again after that answer instead of reading a policy refusal.
        if (asks || approves) && self.initialized && self.question.is_some() {
            return self.deny(
                request_id,
                request["subtype"].as_str(),
                "Another request is waiting for the person's answer. Ask again after it is answered.",
            );
        }
        if !asks || !holds {
            return self.deny(
                request_id,
                request["subtype"].as_str(),
                "PeerSpec does not allow this request in a discussion turn.",
            );
        }
        let (question, texts) = match question_request(request_id, &request["input"]["tool_input"])
        {
            Ok(asked) => asked,
            Err(reason) => return self.deny(request_id, Some(HOOK_CALLBACK), &reason),
        };
        let open = OpenQuestion {
            request_id: request_id.to_owned(),
            tool_use_id: request["input"]["tool_use_id"]
                .as_str()
                .or_else(|| request["tool_use_id"].as_str())
                .unwrap_or_default()
                .to_owned(),
            input: request["input"]["tool_input"].take(),
            kind: OpenKind::Question { texts },
        };
        self.hold(state, run, question, open)
    }

    /// Records `question` as the run's open request and holds `open` until the person answers.
    /// Bounds the form cannot show (`questions::record` refuses them as invalid or over a limit)
    /// restore the run and go back to Claude Code as the request's denial with the reason.
    fn hold(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        question: AgentQuestionRequest,
        open: OpenQuestion,
    ) -> Result<(), WorkbenchError> {
        self.preview_into(run);
        run.question_request = Some(question);
        run.status = AgentRunStatus::WaitingForAnswers;
        let recorded = {
            let guard = state.writer()?;
            let transaction = guard.store.connection.unchecked_transaction()?;
            match questions::record(&transaction, run) {
                Ok(()) => {
                    persistence::save(&transaction, run)?;
                    transaction.commit()?;
                    persistence::publish_run(&guard, &run.run_id)?;
                    Ok(())
                }
                Err(error) => Err(error),
            }
        };
        if let Err(error) = recorded {
            run.question_request = None;
            run.status = AgentRunStatus::Running;
            return match error {
                WorkbenchError::InvalidInput(reason) | WorkbenchError::Limit(reason) => {
                    self.deny(&open.request_id, Some(open.kind.subtype()), &reason)
                }
                error => Err(error),
            };
        }
        self.question = Some(open);
        Ok(())
    }

    /// Sends the denial of a control request. A request that cannot be answered leaves Claude
    /// Code waiting, so a failed send ends the turn.
    fn deny(
        &mut self,
        request_id: &str,
        subtype: Option<&str>,
        reason: &str,
    ) -> Result<(), WorkbenchError> {
        self.live
            .process
            .send(&denial(request_id, subtype, reason), &Cancellation::new())
    }

    /// Answers the open question with the admitted answers of `admission_id` (the command can
    /// outlive a failed admission commit; only the durable receipt permits delivery), then
    /// resolves it and lets the turn continue.
    fn answer(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        request_id: &str,
        admission_id: &str,
    ) -> Result<(), WorkbenchError> {
        if self
            .question
            .as_ref()
            .is_none_or(|open| open.request_id != request_id)
        {
            return Ok(());
        }
        let answers = {
            let guard = state.writer()?;
            let Some(answers) = questions::admitted_answers(
                &guard.store.connection,
                &run.run_id,
                request_id,
                admission_id,
            )?
            else {
                return Ok(());
            };
            questions::validate_answers(&guard.store.connection, run, request_id, &answers)?;
            answers
        };
        let OpenQuestion {
            request_id: open_id,
            tool_use_id,
            input,
            kind,
        } = self.question.take().expect("the open question was checked");
        let response = match kind {
            OpenKind::Question { texts } => answer_response(&open_id, input, &texts, &answers),
            OpenKind::Approval => {
                approval_response(&open_id, input, approvals::decision(&answers)?)
            }
        };
        self.live.process.send(&response, &Cancellation::new())?;
        self.answered = Some((open_id, tool_use_id));
        self.close_question(state, run, request_id)
    }

    /// Closes the open question or approval `request_id` that Claude Code withdrew: the person's
    /// card goes and the run runs again; nothing is sent, Claude Code awaits no answer. Another
    /// request id changes nothing.
    fn withdrawn(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        request_id: &str,
    ) -> Result<(), WorkbenchError> {
        if self
            .question
            .as_ref()
            .is_none_or(|open| open.request_id != request_id)
        {
            return Ok(());
        }
        self.question = None;
        self.close_question(state, run, request_id)
    }

    /// Resolves the question record `request_id`, whose card goes, and runs the run again.
    fn close_question(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        request_id: &str,
    ) -> Result<(), WorkbenchError> {
        self.preview_into(run);
        run.question_request = None;
        run.status = AgentRunStatus::Running;
        let guard = state.writer()?;
        let transaction = guard.store.connection.unchecked_transaction()?;
        questions::resolve(&transaction, &run.run_id, request_id)?;
        persistence::save(&transaction, run)?;
        transaction.commit()?;
        persistence::publish_run(&guard, &run.run_id)
    }

    /// Records the answer as delivered when Claude Code reports the question tool's result.
    fn answer_delivered(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        steps: &[crate::agent::work_steps::StepUpdate],
    ) -> Result<(), WorkbenchError> {
        let Some((request_id, tool_use_id)) = &self.answered else {
            return Ok(());
        };
        if !steps
            .iter()
            .any(|step| step.ended && &step.id == tool_use_id)
        {
            return Ok(());
        }
        let guard = state.writer()?;
        questions::mark_answer_delivery(
            &guard.store.connection,
            &run.run_id,
            request_id,
            AgentAnswerDelivery::Delivered,
        )?;
        persistence::publish_run(&guard, &run.run_id)?;
        self.answered = None;
        Ok(())
    }

    /// Denies the open question or approval when the turn stops. The interrupt follows; a failed
    /// send leaves the teardown to end the tree, and the terminal save resolves the question's
    /// record.
    fn deny_open_question(&mut self) {
        if let Some(open) = self.question.take() {
            let _ = self.live.process.send(
                &denial(
                    &open.request_id,
                    Some(open.kind.subtype()),
                    "The person stopped the turn.",
                ),
                &Cancellation::new(),
            );
        }
    }

    /// Copies the current preview into `run` before a snapshot is saved outside [`Self::flush`].
    fn preview_into(&mut self, run: &mut AgentRun) {
        self.dirty = false;
        if self.purpose == Purpose::Reading {
            return;
        }
        self.stream.preview().clone_into(&mut run.provisional_text);
        run.provisional_step = self.stream.preview_step();
    }

    /// Records a verified session start (every turn's `system/init`): binds a new or forked
    /// session (a fork reports the identity PeerSpec chose, as `system/init` verified), the
    /// run's containment record, and whether the session takes steered messages (its live turn,
    /// else the reason Steer now is disabled). The fence stays until the message started
    /// ([`Self::acknowledge`]).
    fn started(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        capture: &Capture,
        capabilities: &[String],
    ) -> Result<(), WorkbenchError> {
        let guard = state.writer()?;
        let connection = &guard.store.connection;
        if let Session::New(id) | Session::Fork { new: id, .. } = &self.session {
            continuity::bind(connection, run, id, &self.requested)?;
            continuity::pending(connection, run)?;
        }
        if matches!(self.session, Session::Fork { .. }) {
            fork_start::bound(connection, run, capture)?;
        }
        let transaction = connection.unchecked_transaction()?;
        persistence::record_containment(
            &transaction,
            &run.run_id,
            &RunContainment::new(
                ProviderKind::ClaudeCode,
                self.policy,
                matrix(
                    self.policy,
                    if self.purpose == Purpose::Exchange {
                        Grant::Reader
                    } else {
                        self.grant
                    },
                ),
                integrations(self.web),
                self.web || capture.access.is_full(),
            ),
        )?;
        let listed = steering::record_session(
            &transaction,
            run,
            capabilities,
            self.session.id(),
            &run.run_id,
        )?;
        transaction.commit()?;
        if listed {
            crate::agent::publish_follow_ups(&guard, &run.conversation_id)?;
        }
        self.steering.enabled =
            ProviderKind::ClaudeCode.steer_turn(capabilities) == Capability::Available;
        // A resumed session continues from here on, like a bound new one.
        self.session = Session::Resume(self.session.id().to_owned());
        Ok(())
    }

    /// Records, once, that the session holds the turn's message and the posted messages it
    /// carried, which clears the fence: called when the message `started` (or the `result` named
    /// it) and the turn's `system/init` was verified, in either order (probe 6). A `queued` alone
    /// never gets here, and a process that ends before `started` leaves the fence set.
    fn acknowledge(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        capture: &Capture,
    ) -> Result<(), WorkbenchError> {
        if self.acknowledged {
            return Ok(());
        }
        let guard = state.writer()?;
        continuity::acknowledged(&guard.store.connection, run, capture)?;
        self.acknowledged = true;
        Ok(())
    }

    /// Records the turn's context usage (SPEC-012 D6): the last main-conversation request against
    /// the window the result reported for the session's model. Nothing is recorded when no
    /// request reported readable usage; the previous observation stays.
    fn record_usage(
        &self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        configuration: &AgentConfiguration,
    ) {
        let model = run
            .effective_model
            .as_ref()
            .map_or(configuration.model.model_id.as_str(), |model| {
                model.model_id.as_str()
            });
        let Some(report) = self.stream.usage_report(model) else {
            return;
        };
        let mut usage = crate::agent::usage::TurnContextUsage::new();
        usage.record(run, report);
        usage.flush(state, &run.run_id);
    }

    /// Persists the preview when it changed and the interval passed.
    fn flush(&mut self, state: &Arc<CoreState>, run: &mut AgentRun) -> Result<(), WorkbenchError> {
        if self.last_persisted.elapsed() < SNAPSHOT_INTERVAL {
            return Ok(());
        }
        self.save_preview(state, run)
    }

    /// Persists the preview when it changed.
    fn save_preview(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
    ) -> Result<(), WorkbenchError> {
        if !self.dirty {
            return Ok(());
        }
        self.preview_into(run);
        persist(state, run)?;
        self.last_persisted = Instant::now();
        Ok(())
    }

    /// Claims the queued steering requests (after a wake-up, or at the re-check) and writes each
    /// to stdin as a user message for the next tool boundary. A message that could not be written
    /// is `Uncertain`: part of it may have reached Claude Code.
    fn deliver(&mut self, state: &Arc<CoreState>, run: &AgentRun) -> Result<(), WorkbenchError> {
        if !self.steering.enabled || self.steering.closed || self.interrupt.is_some() {
            return Ok(());
        }
        loop {
            let delivery = match self.steering.pull.next(
                state,
                &run.run_id,
                ProviderKind::ClaudeCode,
                self.session.id(),
                &run.run_id,
            )? {
                None => return Ok(()),
                Some(steering::Pulled::Refused { request_id, reason }) => {
                    self.settle(
                        state,
                        run,
                        &request_id,
                        AgentSteeringStatus::Rejected,
                        &reason,
                    );
                    continue;
                }
                Some(steering::Pulled::Send(delivery)) => delivery,
            };
            let id = delivery.receipt.request_id;
            let content = (|| {
                let folder = turn_folder::folder(turn_folder::Provider::Claude, state.directory(), &run.context_id)?;
                let files = crate::agent::capture::attachments::prepare_steering(
                    state.directory(),
                    &folder.context.join("steering").join(&id),
                    &delivery.body,
                    &delivery.attachments,
                )?;
                if !files.images.is_empty() && self.image_input == InputSupport::Unsupported {
                    return Err(crate::agent::images_unreadable(
                        "The selected Claude Code model",
                    ));
                }
                image_content(&files.images, files.text)
            })();
            let content = match content {
                Ok(content) => content,
                Err(error) => {
                    self.settle(
                        state,
                        run,
                        &id,
                        AgentSteeringStatus::Rejected,
                        &error.to_string(),
                    );
                    continue;
                }
            };
            let message = json!({
                "type": "user",
                "uuid": id,
                "priority": "next",
                "message": {"role": "user", "content": content},
                "parent_tool_use_id": null,
                "session_id": "",
            });
            match self.live.process.send(&message, &Cancellation::new()) {
                Ok(()) => self.steering.sent.push(id),
                Err(error) => {
                    let detail = format!(
                        "Claude Code may not have received this message ({error}). It will not be resent."
                    );
                    self.settle(state, run, &id, AgentSteeringStatus::Uncertain, &detail);
                }
            }
        }
    }

    /// The final answer is written: no more messages are sent, and each sent message that did
    /// not start is cancelled. A cancel that cannot be sent is decided at the terminal save.
    fn close_steering(&mut self) {
        self.steering.closed = true;
        for id in &self.steering.sent {
            if self.steering.cancels.iter().any(|(_, sent)| sent == id) {
                continue;
            }
            let request_id = format!("cancel-{id}");
            let request = json!({"type": "control_request", "request_id": request_id,
                "request": {"subtype": "cancel_async_message", "message_uuid": id}});
            if self
                .live
                .process
                .send(&request, &Cancellation::new())
                .is_ok()
            {
                self.steering.cancels.push((request_id, id.clone()));
            }
        }
    }

    /// A lifecycle event of a sent message: `started` delivers it (after `result` it runs after
    /// the turn, so it is `Uncertain`); dropped returns it to the list.
    fn message_progress(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        uuid: &str,
        progress: MessageProgress,
    ) {
        let Some(index) = self.steering.sent.iter().position(|id| id == uuid) else {
            return;
        };
        let id = self.steering.sent.remove(index);
        match progress {
            MessageProgress::Started if self.steering.ended => {
                self.steering.started_after_result = true;
                self.settle(
                    state,
                    run,
                    &id,
                    AgentSteeringStatus::Uncertain,
                    steering::ENDED_UNCONFIRMED,
                );
            }
            MessageProgress::Started => {
                self.settle(state, run, &id, AgentSteeringStatus::Delivered, "")
            }
            MessageProgress::Dropped => self.settle(
                state,
                run,
                &id,
                AgentSteeringStatus::Rejected,
                steering::RETURNED,
            ),
        }
    }

    /// The response to a cancel: a confirmed cancel returns the message to the list; otherwise it
    /// stays sent until its lifecycle or the terminal save decides it.
    fn cancel_response(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        request_id: &str,
        cancelled: Option<bool>,
    ) {
        let Some(index) = self
            .steering
            .cancels
            .iter()
            .position(|(sent, _)| sent == request_id)
        else {
            return;
        };
        let (_, id) = self.steering.cancels.remove(index);
        if cancelled == Some(true) {
            self.message_progress(state, run, &id, MessageProgress::Dropped);
        }
    }

    /// At `result`: the messages the turn took are delivered; the others are cancelled, and the
    /// turn waits up to [`CANCEL_GRACE`] for those outcomes. Lines other than lifecycle events and
    /// control responses after `result` belong to no turn of PeerSpec's and are not read. A
    /// message that started after `result`, or whose cancel was not confirmed, may be in the
    /// session's history: the context is fenced, so it is never resumed with that input.
    fn settle_steering(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        taken: &[String],
    ) -> Result<(), WorkbenchError> {
        for uuid in taken {
            self.message_progress(state, run, uuid, MessageProgress::Started);
        }
        self.steering.ended = true;
        self.close_steering();
        let deadline = Instant::now() + CANCEL_GRACE;
        while !self.steering.cancels.is_empty() {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            let line = match self.live.process.receiver.recv_timeout(left) {
                Ok(Ok(line)) => line,
                Ok(Err(_)) | Err(_) => break,
            };
            if !matches!(
                line["type"].as_str(),
                Some("command_lifecycle" | "control_response")
            ) {
                continue;
            }
            let expected = Expected {
                session_id: self.session.id(),
                models: &[],
                minimum_version: executable::MINIMUM_VERSION,
                tools: &[],
                mcp_servers: &[],
                permission_mode: self.permission_mode,
            };
            self.live.note_hooks(&line);
            match self.stream.line(&line, &expected, self.work_steps.len())? {
                Line::Message { uuid, progress } => {
                    self.message_progress(state, run, &uuid, progress);
                }
                Line::ControlResponse {
                    request_id,
                    cancelled,
                    ..
                } => self.cancel_response(state, run, &request_id, cancelled),
                _ => {}
            }
        }
        if self.steering.started_after_result || !self.steering.sent.is_empty() {
            let guard = state.writer()?;
            continuity::pending(&guard.store.connection, run)?;
        }
        Ok(())
    }

    /// Records a steering outcome (an empty `detail` records none) and publishes it. A failure is
    /// logged with its code only and leaves the request `Sending`, which the terminal save
    /// decides; it never ends the turn.
    fn settle(
        &self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        id: &str,
        status: AgentSteeringStatus,
        detail: &str,
    ) {
        let settled = steering::settle(
            state,
            &run.run_id,
            id,
            status,
            (!detail.is_empty()).then_some(detail),
        );
        if let Err(error) = settled {
            crate::diagnostics_log::warning(
                "agent.steering",
                format_args!(
                    "steering request {id} of run {} was not recorded ({})",
                    run.run_id,
                    error.code()
                ),
            );
        }
    }

    /// Sends Claude Code's interrupt control request once; the turn then waits up to
    /// [`INTERRUPT_GRACE`] for its result. A failed send leaves the teardown to end the tree.
    fn interrupt(&mut self, stop: WorkbenchError) {
        let request = json!({"type": "control_request", "request_id": format!("stop-{}", uuid::Uuid::new_v4()),
            "request": {"subtype": "interrupt"}});
        // The stop already happened, so the send gets its whole input deadline.
        let _ = self.live.process.send(&request, &Cancellation::new());
        self.interrupt = Some((Instant::now(), stop));
    }

    /// The stop error that caused the interrupt.
    fn stopped(&mut self) -> WorkbenchError {
        self.interrupt
            .take()
            .map_or_else(Cancellation::cancelled, |(_, error)| error)
    }
}

#[cfg(test)]
mod project_write_tests {
    use super::super::super::acp::file_authority::FileAuthority;
    use super::*;
    use std::path::Path;

    /// The project write hook allows the selected project, refuses denied and protected paths,
    /// and leaves any other write (a sibling, a link out of the project) to the person: it gives
    /// no decision, so Claude Code asks through `can_use_tool` (SPEC-035 D1).
    #[test]
    fn direct_project_file_hook_refuses_credentials_and_asks_about_siblings_and_links() {
        let base = crate::test_support::non_repository_temp_dir()
            .join(format!("project-write-hook-{}", uuid::Uuid::new_v4()));
        let project = base.join("repository/apps/selected");
        let sibling = base.join("repository/apps/other");
        let data = base.join("data");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&sibling).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let project = crate::platform::canonicalize(&project).unwrap();
        let sibling = crate::platform::canonicalize(&sibling).unwrap();
        let data = crate::platform::canonicalize(&data).unwrap();
        let policy = ContainmentPolicy {
            denied_reads: vec![project.join("secret")],
        };
        let authority = FileAuthority::new(
            vec![project.clone()],
            vec![data.clone()],
            &policy,
            Access::ASK,
        );
        let edit = |path: &Path| json!({"tool_name":"Write","tool_input":{"file_path":path}});
        let decide = |input: &Value| project_write_decision(&authority, input);
        assert_eq!(
            decide(&edit(&project.join(".specs/New/requirements.md"))),
            FileDecision::Allow
        );
        assert_eq!(decide(&edit(&sibling.join("file.md"))), FileDecision::Ask);
        assert_eq!(decide(&edit(&data.join("store"))), FileDecision::Deny);
        assert_eq!(
            decide(&edit(&project.join("secret/key"))),
            FileDecision::Deny
        );
        assert_eq!(
            decide(&json!({"tool_name":"Write", "tool_input":{}})),
            FileDecision::Deny
        );
        #[cfg(unix)]
        {
            crate::platform::symlink(&sibling, project.join("escape")).unwrap();
            assert_eq!(
                decide(&edit(&project.join("escape/file.md"))),
                FileDecision::Ask
            );
        }
        let denied = project_write_response("outside", FileDecision::Deny);
        assert_eq!(
            denied["response"]["response"]["hookSpecificOutput"]["permissionDecision"],
            "deny"
        );
        let asked = project_write_response("sibling", FileDecision::Ask);
        assert_eq!(asked["response"]["response"], json!({}));
        let registration = hook_registration(true);
        assert_eq!(
            registration["request"]["hooks"]["PreToolUse"][2]["matcher"],
            "Edit|Write"
        );
        assert_eq!(
            hook_registration(false)["request"]["hooks"]["PreToolUse"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn direct_project_claude_boundary_requires_a_new_context() {
        let policy = ContainmentPolicy {
            denied_reads: vec![],
        };
        let old = boundary(
            Path::new("/repo"),
            Path::new("/repo"),
            None,
            &policy,
            &[],
            Access::ASK,
        );
        let direct = boundary(
            Path::new("/repo"),
            Path::new("/repo"),
            Some(Path::new("/repo")),
            &policy,
            &[],
            Access::ASK,
        );
        assert_ne!(old, direct);
        assert_eq!(direct["project_write_directory"], "/repo");
        // SPEC-035 D2: full access is recorded, and only it: turning it on replaces the context.
        let full = boundary(
            Path::new("/repo"),
            Path::new("/repo"),
            None,
            &policy,
            &[],
            Access::FULL,
        );
        assert_eq!(full["full_access"], true);
        assert!(old.get("full_access").is_none());
        let edit = boundary(
            Path::new("/repo"),
            Path::new("/repo"),
            None,
            &policy,
            &[],
            Access::ASK,
        );
        assert_eq!(edit, old);
    }
}
