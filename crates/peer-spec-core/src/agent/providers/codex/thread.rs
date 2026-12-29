//! A Codex turn: the context's containment policy, the provider context file, session opening and
//! the run's containment record, `thread/start` or `thread/resume` with its continuity boundary,
//! compaction and `turn/start`, then the turn loop (`session`).
use super::{
    boundary::{self, Boundary},
    compaction,
    live::{Binding, LiveProcess},
    opening::{self, Discussion, SessionTarget},
    policy,
    provider_cache::ProtocolContract,
    session::drive_turn,
    transport::{SetupResponse, Transport, rpc_rejection},
};
use crate::agent::policy::{ContainmentPolicy, RunContainment};
use crate::agent::{
    capture::{Capture, SessionPlace, attachments::ImageInput},
    instructions,
    providers::{EditingMeans, turn_folder},
    runner::Command,
    side_chat_start::{SessionFork, SideChatStart, TranscriptReason},
    stop::StopCheckpoint,
    unavailable, *,
};
use crate::{CoreState, WorkbenchError};
use serde_json::{Value, json};
use std::sync::{Arc, mpsc};

/// Runs one admitted Codex turn of `run` to its completed output, under the containment policy
/// version its context recorded (a new context: the current version; D20).
pub(in crate::agent) fn turn(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    configuration: &AgentConfiguration,
    capture: &Capture,
    stop: &StopCheckpoint,
    commands: &mpsc::Receiver<Command>,
) -> Result<output::FinalOutput, WorkbenchError> {
    let policy = {
        let reads = state.reads()?;
        let version = continuity::policy_version(&reads, &run.context_id)?;
        ContainmentPolicy::for_version(version, state.directory())?
    };
    if configuration.debug_diagnostics {
        // Keep the exact app-supplied input separate from transport metadata. This contains
        // references to the retained capture, not credentials or provider-generated context.
        use crate::platform::{self, AccessMode, FileCreation};
        use std::io::Write;
        let mut context_file = platform::create_file(
            &capture
                .directory
                .parent()
                .ok_or_else(|| unavailable("Capture parent unavailable."))?
                .join("provider-context.json"),
            FileCreation::New,
            AccessMode::OWNER_READ_WRITE,
        )?;
        serde_json::to_writer_pretty(
            &mut context_file,
            &json!({
                "version":1, "run_id":run.run_id, "conversation_id":run.conversation_id,
                "context_id":run.context_id, "configuration":configuration,
                "repository":capture.repository, "working_directory":capture.working_directory(),
                "capture_directory":capture.directory,
                "capture_digest":capture.digest, "scratch":capture.scratch,
                "developer_instructions":continuity::DEVELOPER_INSTRUCTIONS, "prepared_prompt":capture.prompt,
                "submission_evidence":"The matching transport request_sent event for turn/start records submission."
            }),
        )?;
        context_file.flush()?;
    }
    stop.check()?;
    // The web switch controls both thread search and command network access.
    // A change replaces the process before another turn is submitted.
    let settings = persistence::settings_at(state.directory())?;
    let web = settings.codex_web;
    let approvals = policy::Approvals::for_turn(capture.access);
    let permissions = policy::Permissions::for_turn(capture.access);
    // The turn's images are decided before its context is written, from the admitted message.
    let images_pending = capture.images_pending;
    let mut lease = state.codex_processes().checkout(&run.context_id)?;
    let folder = turn_folder::folder(
        turn_folder::Provider::Codex,
        state.directory(),
        &run.context_id,
    )?;
    let mut place = capture.place();
    place.capture = &folder.context;
    place.scratch = &folder.scratch;
    let mcp_servers = place.mcp_servers()?;
    let idle = if let Some(live) = lease.live.take() {
        let current = continuity::load(&*state.reads()?, run)?;
        (current.thread_id.as_ref() == Some(&live.binding.thread_id)
            && current.boundary.as_ref() == Some(&live.binding.boundary))
        .then_some(live)
    } else {
        None
    };
    let opened = opening::open_session(
        state.provider_cache(),
        &SessionTarget {
            configuration,
            working_directory: capture.working_directory(),
            repository_root: &capture.repository.root,
            capture: place.capture,
            workspace: capture.workspace.as_deref(),
            new_specification: capture.new_specification.as_deref(),
            project_directory: capture.project_directory.as_deref(),
            scratch: &capture.scratch,
            contract: ProtocolContract {
                skills: !capture.skill_inputs.is_empty(),
                images: images_pending,
                ..ProtocolContract::default()
            },
            policy: &policy,
            network: web,
            approvals,
            permissions,
            mcp_servers: &mcp_servers,
            subagents: !capture.purpose.is_companion(),
        },
        stop,
        Some(Discussion {
            scratch: place.scratch,
            idle,
        }),
    )?;
    let configuration = &opened.configuration;
    let mut transport = opened.transport;
    capture.repository.verify()?;
    stop.check()?;
    let (binding, resumed) = if let Some(binding) = opened.attached {
        let mut continuation = continuity::load(&*state.reads()?, run)?;
        let previous: Boundary =
            serde_json::from_value(binding.boundary.clone()).map_err(|_| continuity::refused())?;
        let requested = requested_boundary(
            configuration,
            &place,
            &opened.overrides,
            &opened.integration_settings,
            &policy,
        )?;
        if continuation.thread_id.as_ref() != Some(&binding.thread_id)
            || continuation.boundary.as_ref() != Some(&binding.boundary)
            || previous.needs_replacement(&requested)?
        {
            return Err(continuity::refused());
        }
        if capture.compact_requested()? {
            continuation.delivered = continuity::Delivered::default();
        }
        capture.write_turn_context(
            &continuation,
            previous.input_version == 1,
            web,
            &policy.denied_reads,
        )?;
        (binding, true)
    } else {
        let (response, resumed) = open_thread(
            state,
            run,
            configuration,
            capture,
            &place,
            &opened.overrides,
            &opened.integration_settings,
            opened.tool_approvals.as_deref(),
            &policy,
            web,
            approvals,
            &mut transport,
        )?;
        let thread_id = response["thread"]["id"]
            .as_str()
            .ok_or_else(continuity::refused)?
            .to_owned();
        let boundary = continuity::load(&*state.reads()?, run)?
            .boundary
            .ok_or_else(continuity::refused)?;
        (
            Binding {
                thread_id,
                boundary,
            },
            resumed,
        )
    };
    let folder = turn_folder::prepare(folder, &capture.directory)?;
    {
        let guard = state.writer()?;
        persistence::record_containment(
            &guard.store.connection,
            &run.run_id,
            &RunContainment::new(
                ProviderKind::Codex,
                &policy,
                opened.properties,
                policy::with_web_access(opened.integrations, web),
                web || capture.access.is_full(),
            ),
        )?;
    }
    let thread_id = &binding.thread_id;
    if resumed {
        compaction::maintain(state, run, capture, thread_id, &mut transport, stop)?;
    }
    // Both values were checked against the thread response by verify_thread.
    run.effective_model = Some(configuration.model.clone());
    run.effective_reasoning_effort = Some(configuration.reasoning_effort.clone());
    stop.check()?;
    if !capture.skill_inputs.is_empty() {
        skills::validate_mentions(
            &capture.skill_selection_source,
            configuration,
            &capture.repository,
            &capture.scratch,
            stop.cancellation(),
        )?;
    }
    let prompt = capture.turn_prompt()?;
    let input = turn_input(&prompt, &capture.image_inputs()?, &capture.skill_inputs);
    let means = match permissions {
        policy::Permissions::Sandboxed | policy::Permissions::ReadOnly => {
            EditingMeans::ConfinedCommands
        }
        policy::Permissions::FullAccess => EditingMeans::UnconfinedCommands,
    };
    let additional_context = capture.additional_context(
        means,
        Some(capture::TurnPaths {
            scratch: &folder.scratch,
            turn_context: &folder.turn_context,
            attachments: &folder.attachments,
        }),
    )?;
    instructions::record_effective_input(capture, &prompt, &additional_context)?;
    {
        let guard = state.writer()?;
        continuity::pending(&guard.store.connection, run)?;
    }
    let params = json!({"threadId":thread_id,"model":configuration.model.model_id,"effort":configuration.reasoning_effort,
        "input":input,"additionalContext":additional_context,"clientUserMessageId":run.run_id});
    let start_id = transport.begin_request("turn/start", params.clone())?;
    let (answer, mut transport) = drive_turn(
        state,
        run,
        capture,
        stop,
        commands,
        transport,
        thread_id.clone(),
        start_id,
        params,
    )?;
    if let Some(launch) = opened.launch.filter(|_| transport.idle()) {
        transport.park();
        lease.live = Some(LiveProcess {
            transport,
            launch,
            binding,
            integration_settings: opened.integration_settings,
        });
        lease.keep();
    }
    Ok(answer)
}

/// The `input` of `turn/start`: the text, a `localImage` item for each image of the message
/// (Codex reads the file itself), then the explicitly selected skills. Files that are not images
/// are only listed in the turn's context.
fn turn_input(prompt: &str, images: &[ImageInput], skills: &[Value]) -> Vec<Value> {
    let mut input = vec![json!({"type":"text","text":prompt})];
    input.extend(
        images
            .iter()
            .map(|image| json!({"type":"localImage","path":image.path})),
    );
    input.extend(skills.iter().cloned());
    input
}

#[cfg(test)]
mod input_tests {
    use super::*;

    #[test]
    fn images_follow_the_text_as_local_image_items_before_skills() {
        let images = [ImageInput {
            path: "/capture/attachments/1-shot.png".into(),
            media_type: "image/png".into(),
            name: "shot.png".into(),
        }];
        let skills = [json!({"type":"skill","name":"review","path":"/skills/review"})];
        assert_eq!(
            turn_input("Look", &images, &skills),
            vec![
                json!({"type":"text","text":"Look"}),
                json!({"type":"localImage","path":"/capture/attachments/1-shot.png"}),
                skills[0].clone(),
            ]
        );
        assert_eq!(
            turn_input("Look", &[], &[]),
            vec![json!({"type":"text","text":"Look"})]
        );
    }
}

/// Establishes continuity before any user turn. Only a verified change of extension tools opens
/// a replacement session with the local transcript; a rejected resume never becomes a start.
/// Returns the verified response and whether the thread resumed (a new thread needs no compaction).
///
/// The continuity fence set before `thread/start` or `thread/resume` is cleared whenever that
/// request fails before a response was processed: an explicit rejection, a stop, a timeout or a
/// disconnect (C-09, SCN-170). No user message was submitted, so the next turn may resume the
/// bound thread (or start one) again. A response that arrived but fails verification keeps the
/// fence, because the provider may then hold an unverified thread. Only an unacknowledged
/// `turn/start` (in the turn loop) and an uncertain compaction keep their fences.
///
/// `integration_settings` are the redacted settings read on `transport`; their digest is recorded
/// in the requested boundary for audit and is not compared on resume. `policy` is the context's
/// containment policy, whose instructions and overrides the boundary holds. `web` sets the
/// thread's web access ([`policy::thread_config`]) and `approvals` its approval policy and
/// reviewer; neither is part of the boundary, so changing them never refuses a context.
#[allow(clippy::too_many_arguments)]
fn open_thread(
    state: &Arc<CoreState>,
    run: &AgentRun,
    configuration: &AgentConfiguration,
    capture: &Capture,
    place: &SessionPlace<'_>,
    overrides: &[(String, String)],
    integration_settings: &Value,
    tool_approvals: Option<&[policy::ToolApproval]>,
    policy: &ContainmentPolicy,
    web: bool,
    approvals: policy::Approvals,
    transport: &mut Transport,
) -> Result<(Value, bool), WorkbenchError> {
    let mut continuation = continuity::load(&*state.reads()?, run)?;
    if capture.compact_requested()? {
        // The worker context is compacted before this turn (`compaction::maintain`), so the turn
        // states everything again (SPEC-026 D7).
        continuation.delivered = continuity::Delivered::default();
    }
    let requested = requested_boundary(
        configuration,
        place,
        overrides,
        integration_settings,
        policy,
    )?;
    let mut previous: Option<Boundary> = continuation
        .boundary
        .clone()
        .map(serde_json::from_value)
        .transpose()?;
    if let Some(boundary) = &previous {
        if boundary.needs_replacement(&requested)? {
            continuation = continuity::Continuation::new_context();
            previous = None;
        }
    }
    let mut params = thread_params(configuration, place, web, approvals)?;
    if place.access.reads_only() {
        policy::read_only_config(&mut params["config"], tool_approvals, &place.mcp_servers()?)?;
    }
    // A side chat's first context forks the parent's session when admission planned it; the turn
    // context is written once the outcome is known (SPEC-033 REQ-255.4).
    if continuation.thread_id.is_none()
        && let Some(fork) = capture.planned_fork()
        && let Some(response) = fork_thread(
            state,
            run,
            configuration,
            capture,
            place,
            &requested,
            approvals,
            &params,
            fork,
            transport,
        )?
    {
        capture.write_turn_context(&continuation, false, web, &policy.denied_reads)?;
        return Ok((response, false));
    }
    capture.write_turn_context(
        &continuation,
        continuation.thread_id.is_some() && previous.as_ref().is_some_and(|b| b.input_version == 1),
        web,
        &policy.denied_reads,
    )?;
    let method = if let Some(id) = &continuation.thread_id {
        params["threadId"] = json!(id);
        params["excludeTurns"] = json!(true);
        "thread/resume"
    } else {
        params["allowProviderModelFallback"] = json!(false);
        params["ephemeral"] = json!(false);
        "thread/start"
    };
    {
        let state = state.writer()?;
        continuity::pending(&state.store.connection, run)?;
    }
    let response =
        transport
            .request_or_rejection(method, params)
            .and_then(|response| match response {
                SetupResponse::Accepted(result) => Ok(result),
                SetupResponse::Rejected(error) => {
                    if continuation
                        .thread_id
                        .as_deref()
                        .is_some_and(|id| missing_thread(&error, id))
                    {
                        // No turn/start was sent. The existing bounded retry can open a fresh context.
                        Err(continuity::refused())
                    } else {
                        Err(rpc_rejection(method, &error))
                    }
                }
            });
    let response = match response {
        Ok(response) => response,
        Err(error) => {
            let guard = state.writer()?;
            continuity::clear_pending(&guard.store.connection, run)?;
            return Err(error);
        }
    };
    let boundary = Boundary::from_response(requested, &response, configuration, place, approvals)
        .map_err(|_| continuity::refused())?;
    capture
        .repository
        .verify()
        .map_err(|_| continuity::refused())?;
    let thread_id = response["thread"]["id"]
        .as_str()
        .ok_or_else(continuity::refused)?
        .to_owned();
    if continuation
        .thread_id
        .as_ref()
        .is_some_and(|id| id != &thread_id)
        || previous
            .as_ref()
            .is_some_and(|previous| !previous.same_effective(&boundary))
    {
        return Err(continuity::refused());
    }
    {
        let state = state.writer()?;
        continuity::bind(
            &state.store.connection,
            run,
            &thread_id,
            &serde_json::to_value(&boundary)?,
        )?;
        if let Some(name) = response["thread"]["name"].as_str()
            && continuity::owns_discussion(&state.store.connection, run)?
        {
            crate::conversations::adopt_provider_title(
                &state.store.connection,
                &run.conversation_id,
                name,
            )?;
            crate::conversations::publish_changed(&state, &run.conversation_id)?;
        }
    }
    Ok((response, continuation.thread_id.is_some()))
}

/// Codex uses the generic invalid-request code for a missing rollout. Require its exact message
/// and the requested ID so authentication, permission and transport failures retain the binding.
fn missing_thread(error: &Value, id: &str) -> bool {
    error["code"].as_i64() == Some(-32600)
        && ["no rollout found for thread id ", "thread not found: "]
            .iter()
            .any(|prefix| {
                error["message"]
                    .as_str()
                    .and_then(|message| message.strip_prefix(*prefix))
                    == Some(id)
            })
}

/// Forks the parent's thread `parent` for a side chat's first context (SPEC-033 REQ-255,
/// ADR-001) with the side chat's own place, sandbox and approvals (`params`, the thread
/// parameters of a start) and no `lastTurnId`: the fork copies the whole parent session as it is
/// now (D15). A forked discussion's first context copies it up to the turn of `fork.after_run`
/// ([`turn_of_run`]). Settles the start on `capture` and returns the verified response,
/// bound to `run`'s own context; the parent's binding is never written.
///
/// Returns `None`, settled as a transcript start, when the installed program's schema does not
/// list what the fork needs (`NotSupported`; nothing is sent), the turn is not in the thread, or
/// Codex answers a request with an error (`Rejected`): the caller then starts a new thread in the
/// same turn. The fence set before the request is cleared then, and on a stop, a timeout or a
/// disconnect, which end the turn. A response that fails verification (its boundary, a thread that
/// is the parent's) keeps the fence and refuses the context; it never falls back.
#[allow(clippy::too_many_arguments)]
fn fork_thread(
    state: &Arc<CoreState>,
    run: &AgentRun,
    configuration: &AgentConfiguration,
    capture: &Capture,
    place: &SessionPlace<'_>,
    requested: &Value,
    approvals: policy::Approvals,
    params: &Value,
    fork: &SessionFork,
    transport: &mut Transport,
) -> Result<Option<Value>, WorkbenchError> {
    // Opening the session ran (or reused) the protocol check that records it.
    let supported = state
        .provider_cache()
        .advertised_forks(configuration)
        .is_some_and(|forks| match fork.after_run {
            Some(_) => forks.at_turn,
            None => forks.session,
        });
    if !supported {
        capture.settle_side_chat_start(SideChatStart::Transcript {
            reason: TranscriptReason::NotSupported,
        })?;
        return Ok(None);
    }
    let parent = fork.parent_thread_id.as_str();
    let last_turn = match &fork.after_run {
        None => None,
        Some(run_id) => match turn_of_run(transport, parent, run_id)? {
            Some(turn) => Some(turn),
            None => {
                capture.settle_side_chat_start(SideChatStart::Transcript {
                    reason: TranscriptReason::Rejected,
                })?;
                return Ok(None);
            }
        },
    };
    {
        let guard = state.writer()?;
        continuity::pending(&guard.store.connection, run)?;
    }
    let response = match transport.request_or_rejection(
        "thread/fork",
        fork_params(params, parent, last_turn.as_deref()),
    ) {
        Ok(SetupResponse::Accepted(response)) => response,
        Ok(SetupResponse::Rejected(_)) => {
            let guard = state.writer()?;
            continuity::clear_pending(&guard.store.connection, run)?;
            capture.settle_side_chat_start(SideChatStart::Transcript {
                reason: TranscriptReason::Rejected,
            })?;
            return Ok(None);
        }
        Err(error) => {
            let guard = state.writer()?;
            continuity::clear_pending(&guard.store.connection, run)?;
            return Err(error);
        }
    };
    let boundary = Boundary::from_response(
        requested.clone(),
        &response,
        configuration,
        place,
        approvals,
    )
    .map_err(|_| continuity::refused())?;
    capture
        .repository
        .verify()
        .map_err(|_| continuity::refused())?;
    let thread_id = response["thread"]["id"]
        .as_str()
        .filter(|id| *id != parent)
        .ok_or_else(continuity::refused)?;
    {
        let guard = state.writer()?;
        continuity::bind(
            &guard.store.connection,
            run,
            thread_id,
            &serde_json::to_value(&boundary)?,
        )?;
        fork_start::bound(&guard.store.connection, run, capture)?;
    }
    // The forked thread keeps the parent's name; the side chat keeps its own title.
    capture.settle_side_chat_start(SideChatStart::Fork(fork.clone()))?;
    Ok(Some(response))
}

/// The most pages of a thread's turns [`turn_of_run`] reads, newest first.
const TURN_PAGES: usize = 40;

/// The turn of thread `thread_id` that ran `run_id`, which its user message names (the paths of
/// the turn's own files). `None` when no turn, or more than one, names it, or Codex refuses to
/// list them.
fn turn_of_run(
    transport: &mut Transport,
    thread_id: &str,
    run_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    let mut found = None;
    let mut cursor = Value::Null;
    for _ in 0..TURN_PAGES {
        let mut params = json!({"threadId":thread_id,"limit":50,"itemsView":"summary"});
        if !cursor.is_null() {
            params["cursor"] = cursor;
        }
        let page = match transport.request_or_rejection("thread/turns/list", params)? {
            SetupResponse::Accepted(page) => page,
            SetupResponse::Rejected(_) => return Ok(None),
        };
        for turn in page["data"].as_array().into_iter().flatten() {
            if names_run(turn, run_id) {
                let id = turn["id"].as_str().map(str::to_owned);
                if id.is_none() || found.is_some() {
                    return Ok(None);
                }
                found = id;
            }
        }
        cursor = page["nextCursor"].clone();
        if cursor.is_null() {
            return Ok(found);
        }
    }
    Ok(found)
}

/// Whether the user's part of `turn` names `run_id`; the agent's own words may name any run.
fn names_run(turn: &Value, run_id: &str) -> bool {
    turn["items"].as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item["type"] == "userMessage" && item.to_string().contains(run_id))
    })
}

/// The parameters of `thread/fork` of the parent thread `parent`: the thread parameters of a
/// start at the context's own place (`params`), without the start-only model fallback switch,
/// and the `last_turn` to copy; without one the whole parent session is copied. Its turns are not
/// returned.
fn fork_params(params: &Value, parent: &str, last_turn: Option<&str>) -> Value {
    let mut params = params.clone();
    params["threadId"] = json!(parent);
    params["excludeTurns"] = json!(true);
    params["ephemeral"] = json!(false);
    if let Some(turn) = last_turn {
        params["lastTurnId"] = json!(turn);
    }
    params
}

#[cfg(test)]
mod fork_tests {
    use super::*;

    /// SPEC-033 REQ-255.2: a side chat's `thread/fork` names the parent thread and the side
    /// chat's own place, sandbox and approvals, with no `lastTurnId`.
    #[test]
    fn side_chat_start_fork_request_names_the_parent_and_the_side_chats_own_place() {
        let start = json!({"cwd":"/data/agent-workspaces/side/specification","model":"m",
            "permissions":"peer-ask","developerInstructions":"i","runtimeWorkspaceRoots":["/side"],
            "config":{},"approvalPolicy":"on-request"});
        let fork = fork_params(&start, "parent-thread", None);
        assert_eq!(fork["threadId"], "parent-thread");
        assert_eq!(fork["cwd"], start["cwd"]);
        assert_eq!(
            fork["runtimeWorkspaceRoots"],
            start["runtimeWorkspaceRoots"]
        );
        assert_eq!(fork["approvalPolicy"], "on-request");
        assert_eq!(fork["excludeTurns"], true);
        assert_eq!(fork["ephemeral"], false);
        for absent in ["lastTurnId", "beforeTurnId", "allowProviderModelFallback"] {
            assert!(fork.get(absent).is_none(), "{absent}");
        }
    }
}

/// The requested boundary of a thread at `place` ([`boundary::requested`]) with the digest of
/// the integration settings its process reported.
pub(super) fn requested_boundary(
    configuration: &AgentConfiguration,
    place: &SessionPlace<'_>,
    overrides: &[(String, String)],
    integration_settings: &Value,
    policy: &ContainmentPolicy,
) -> Result<Value, WorkbenchError> {
    let mut requested = boundary::requested(configuration, place, overrides, policy)?;
    requested["effectiveSettingsDigest"] = json!(crate::files::digest(&serde_json::to_vec(
        integration_settings
    )?));
    Ok(requested)
}

/// The parameters every `thread/start` and `thread/resume` of a context sends: its working
/// directory and roots at `place`, the model, the stable instructions, the web access `web` and
/// the approvals.
pub(super) fn thread_params(
    configuration: &AgentConfiguration,
    place: &SessionPlace<'_>,
    web: bool,
    approvals: policy::Approvals,
) -> Result<Value, WorkbenchError> {
    let mut params = json!({"cwd":place.working_directory(),"model":configuration.model.model_id,
        "permissions":policy::Permissions::for_turn(place.access).profile(),
        "developerInstructions":continuity::DEVELOPER_INSTRUCTIONS,
        "runtimeWorkspaceRoots":boundary::runtime_workspace_roots(place, configuration)?,
        "config":policy::thread_config(web)});
    approvals.thread_params(&mut params);
    Ok(params)
}

#[cfg(test)]
#[path = "continuity_tests.rs"]
mod continuity_tests;

#[cfg(test)]
#[path = "session_protocol_tests.rs"]
mod session_protocol_tests;
