//! A test-only second provider (SCN-235, SCN-252). It runs in-process, starts no executable and
//! shares nothing with Codex: it reaches the run only through the neutral `agent` modules, which
//! is what proves them provider-neutral.
//!
//! Every turn follows one script: it streams its answer as provisional text in two snapshots,
//! asks one blocking clarification question and waits for the admitted answer on the run's
//! command channel, then completes with a Markdown answer that quotes the reply and, for Request
//! edit, edits its workspace or, in a project discussion, its `new-specification` folder
//! ([`edit_folder`]); the core derives the proposal or the creation. It cannot compact context
//! ([`ProviderKind::compact_context`](super::ProviderKind::compact_context)).
//!
//! A turn that starts a side chat's context (SPEC-033 REQ-255) opens it after the question, so
//! a test can run a parent turn between the side chat's admission and its fork request: a planned
//! fork follows the parent thread's [`ForkMode`], then the turn context and the effective input
//! are written as a real provider writes them. Other turns bind no context.
//!
//! A discussion with [`Lines`] ([`rehearse`]) asks nothing: each turn of its main agent and of its
//! companion takes the next line, in a bound context that receives what a real one would.
use crate::agent::{
    AgentAnswerDelivery, AgentModel, AgentQuestion, AgentQuestionOption, AgentQuestionRequest,
    AgentRun, AgentRunStatus, InputSupport, ProviderKind,
    capture::Capture,
    companion::Purpose,
    continuity,
    extensions::{McpServer, McpTransport},
    fork_start, instructions,
    output::FinalOutput,
    persistence,
    providers::EditingMeans,
    questions,
    runner::Command,
    runner::persist,
    side_chat_start::{SideChatStart, TranscriptReason},
    stop::StopCheckpoint,
    tools, unavailable,
    work_steps::FileEdits,
    workspace,
};
use crate::spec_path::SpecPath;
use crate::{CoreState, WorkbenchError};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

/// How the fake answers a side chat's fork of one parent thread (SPEC-033 REQ-255.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::agent) enum ForkMode {
    /// A new thread holding the parent's history, bound to the side chat's context.
    Succeed,
    /// An explicit rejection before any response: the turn starts from the transcript.
    RejectBeforeResponse,
    /// A response that fails verification: the context is refused.
    BadResponse,
}

/// The fork mode of each parent thread a test named ([`set_fork_mode`]); others succeed. Keyed by
/// thread, so tests running at once never share a mode.
static FORK_MODES: Mutex<Option<HashMap<String, ForkMode>>> = Mutex::new(None);

/// Makes the fake answer forks of `parent_thread_id` as `mode`.
pub(in crate::agent) fn set_fork_mode(parent_thread_id: &str, mode: ForkMode) {
    crate::execution::recover_lock(&FORK_MODES)
        .get_or_insert_with(HashMap::new)
        .insert(parent_thread_id.to_owned(), mode);
}

/// The mode a test set for forks of `parent_thread_id`, else [`ForkMode::Succeed`].
fn fork_mode(parent_thread_id: &str) -> ForkMode {
    crate::execution::recover_lock(&FORK_MODES)
        .as_ref()
        .and_then(|modes| modes.get(parent_thread_id).copied())
        .unwrap_or(ForkMode::Succeed)
}

/// Opens a side chat's context as its capture planned (see the module documentation), writes the
/// turn context and records the effective input. Errors: a bad fork response refuses the context
/// and keeps its fence, as Codex does.
fn start_side_chat_context(
    state: &Arc<CoreState>,
    run: &AgentRun,
    capture: &Capture,
) -> Result<(), WorkbenchError> {
    if let Some(fork) = capture.planned_fork() {
        match fork_mode(&fork.parent_thread_id) {
            ForkMode::Succeed => {
                let guard = state.writer()?;
                continuity::pending(&guard.store.connection, run)?;
                continuity::bind(
                    &guard.store.connection,
                    run,
                    &format!("fake-fork-{}", uuid::Uuid::new_v4()),
                    &json!({"provider":"fake","forked_from":fork.parent_thread_id,"after_run":fork.after_run}),
                )?;
                fork_start::bound(&guard.store.connection, run, capture)?;
                capture.settle_side_chat_start(SideChatStart::Fork(fork.clone()))?;
            }
            ForkMode::RejectBeforeResponse => {
                capture.settle_side_chat_start(SideChatStart::Transcript {
                    reason: TranscriptReason::Rejected,
                })?;
            }
            ForkMode::BadResponse => {
                let guard = state.writer()?;
                continuity::pending(&guard.store.connection, run)?;
                return Err(continuity::refused());
            }
        }
    }
    capture.write_turn_context(&continuity::Continuation::new_context(), false, false, &[])?;
    let context = capture.additional_context(EditingMeans::EditTools, None)?;
    instructions::record_effective_input(capture, &capture.turn_prompt()?, &context)
}

/// What a rehearsed turn does.
#[derive(Clone, Debug)]
pub(in crate::agent) enum Line {
    /// Answers with the text; a reading contributes it through its tool.
    Say(String),
    /// A reading that ends without its tool.
    Silence,
    Fail,
    /// The provider no longer has the session.
    Lost,
    /// Edits its folder as the JSON script says, then gives the script's answer.
    Edit(Value),
    /// Runs until [`release`]d or stopped, then does what the line says.
    Hold(Box<Line>),
}

/// The next lines of a rehearsed discussion. An agent without a line left says [`MAIN_LINE`], is
/// silent about an answer it reads, and answers the person with [`COMPANION_LINE`].
#[derive(Default)]
pub(in crate::agent) struct Lines {
    main: VecDeque<Line>,
    companion: VecDeque<Line>,
    released: usize,
}

pub(in crate::agent) const MAIN_LINE: &str = "Main answer.";
pub(in crate::agent) const COMPANION_LINE: &str = "Second agent's answer.";

/// The rehearsed discussions, by discussion so tests running at once never share lines.
static LINES: Mutex<Option<HashMap<String, Lines>>> = Mutex::new(None);

fn with_lines<T>(conversation_id: &str, act: impl FnOnce(&mut Lines) -> T) -> Option<T> {
    crate::execution::recover_lock(&LINES)
        .as_mut()
        .and_then(|lines| lines.get_mut(conversation_id))
        .map(act)
}

/// Adds lines for the main agent and the companion of `conversation_id`, rehearsed from now on.
pub(in crate::agent) fn rehearse(
    conversation_id: &str,
    main: impl IntoIterator<Item = Line>,
    companion: impl IntoIterator<Item = Line>,
) {
    let mut lines = crate::execution::recover_lock(&LINES);
    let lines = lines
        .get_or_insert_with(HashMap::new)
        .entry(conversation_id.to_owned())
        .or_default();
    lines.main.extend(main);
    lines.companion.extend(companion);
}

/// Lets one held turn of `conversation_id` go on.
pub(in crate::agent) fn release(conversation_id: &str) {
    with_lines(conversation_id, |lines| lines.released += 1);
}

/// Runs a rehearsed turn; `None` in a discussion without lines.
fn rehearsed(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    capture: &Capture,
    stop: &StopCheckpoint,
) -> Result<Option<FinalOutput>, WorkbenchError> {
    let companion = capture.purpose.is_companion();
    let reading = capture.purpose == Purpose::Reading;
    let Some(line) = with_lines(&run.conversation_id, |lines| {
        let line = if companion {
            lines.companion.pop_front()
        } else {
            lines.main.pop_front()
        };
        line.unwrap_or_else(|| match (companion, reading) {
            (_, true) => Line::Silence,
            (true, false) => Line::Say(COMPANION_LINE.into()),
            (false, _) => Line::Say(MAIN_LINE.into()),
        })
    }) else {
        return Ok(None);
    };
    if matches!(line, Line::Lost) {
        return Err(continuity::refused());
    }
    if capture.planned_fork().is_some() {
        start_side_chat_context(state, run, capture)?;
    } else {
        let continuation = continuity::load(&*state.reads()?, run)?;
        let resumed = continuation.thread_id.is_some();
        capture.write_turn_context(&continuation, resumed, false, &[])?;
        let context = capture.additional_context(EditingMeans::EditTools, None)?;
        instructions::record_effective_input(capture, &capture.turn_prompt()?, &context)?;
    }
    {
        let guard = state.writer()?;
        let connection = &guard.store.connection;
        let unbound = continuity::load(connection, run)?.thread_id.is_none();
        continuity::pending(connection, run)?;
        if unbound {
            let thread = format!("fake-{}", uuid::Uuid::new_v4());
            continuity::bind(connection, run, &thread, &json!({"provider":"fake"}))?;
            continuity::pending(connection, run)?;
        }
        continuity::acknowledged(connection, run, capture)?;
    }
    // Running once its message was received, which is what a test that holds it waits for.
    run.status = AgentRunStatus::Running;
    run.effective_model = Some(run.requested_model.clone());
    if !reading {
        run.provisional_text = STREAMED.into();
    }
    persist(state, run)?;
    let line = match line {
        Line::Hold(line) => {
            let go = || {
                with_lines(&run.conversation_id, |lines| {
                    let go = lines.released > 0;
                    lines.released -= usize::from(go);
                    go
                }) == Some(true)
            };
            while !go() {
                stop.check()?;
                std::thread::sleep(Duration::from_millis(5));
            }
            *line
        }
        line => line,
    };
    let text = match line {
        Line::Say(text) => text,
        Line::Silence => String::new(),
        Line::Fail => return Err(unavailable("The fake provider failed.")),
        Line::Edit(script) => {
            let folder = match &capture.workspace {
                Some(_) => workspace::working_directory(state.directory(), &run.context_id)?,
                None => capture.working_directory().to_owned(),
            };
            edit_folder(state, run, &folder, &script.to_string(), Value::Null)?;
            script["answer"].as_str().unwrap_or("Edited.").to_owned()
        }
        Line::Lost | Line::Hold(_) => unreachable!("a held line holds no other"),
    };
    if reading && !text.is_empty() {
        contribute(state, capture, &text)?;
        // What a reading ends with is never posted.
        return FinalOutput::parse("I have contributed.").map(Some);
    }
    FinalOutput::parse(&text).map(Some)
}

/// Calls the tool `contribute` as a provider does, with the token of the run's context.
fn contribute(state: &CoreState, capture: &Capture, text: &str) -> Result<(), WorkbenchError> {
    let Some(McpServer {
        transport: McpTransport::Http { token, .. },
        ..
    }) = &capture.peer_spec_tools
    else {
        return Err(unavailable("The reading was offered no tool."));
    };
    let call = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"contribute","arguments":{"text":text}}});
    let reply = tools::dispatch(state, token, &call).unwrap_or_default();
    if reply["result"]["isError"] == true || reply["result"].is_null() {
        return Err(unavailable(&reply.to_string()));
    }
    Ok(())
}

/// The fake's only model.
pub(in crate::agent) const MODEL: &str = "fake-model";
/// The fake question's identity; the request identity is per run.
pub(in crate::agent) const QUESTION: &str = "scope";
/// The first streamed snapshot of every answer.
pub(in crate::agent) const STREAMED: &str = "Reading the captured specification";

/// The models the fake lists in the shared selector.
pub(in crate::agent) fn models() -> Vec<AgentModel> {
    vec![AgentModel {
        provider: ProviderKind::Fake,
        id: MODEL.into(),
        display_name: "Fake model".into(),
        description: "Scripted test provider".into(),
        reasoning_efforts: vec!["standard".into()],
        default_reasoning_effort: "standard".into(),
        image_input: InputSupport::Supported,
        resolved_id: None,
    }]
}

/// The request identity of the question the fake asks in `run`.
pub(in crate::agent) fn request_id(run_id: &str) -> String {
    format!("fake:{run_id}")
}

/// Runs the script of the module documentation to the completed output.
pub(in crate::agent) fn turn(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    capture: &Capture,
    stop: &StopCheckpoint,
    commands: &mpsc::Receiver<Command>,
) -> Result<FinalOutput, WorkbenchError> {
    stop.check()?;
    if let Some(output) = rehearsed(state, run, capture, stop)? {
        return Ok(output);
    }
    run.status = AgentRunStatus::Running;
    run.effective_model = Some(run.requested_model.clone());
    run.effective_reasoning_effort = Some(run.requested_reasoning_effort.clone());
    for text in [STREAMED.to_owned(), format!("{STREAMED}…")] {
        run.provisional_text = text;
        persist(state, run)?;
    }
    let reply = ask(state, run, stop, commands)?;
    let manifest: Value = serde_json::from_str(&capture.manifest)?;
    if manifest["side_chat"]["start"].is_object() || manifest["fork"].is_object() {
        start_side_chat_context(state, run, capture)?;
    }
    let request_edit = manifest["action"]["intent"] == "RequestEdit";
    // An in-place specification turn (SPEC-035) edits the specification folder itself.
    if let Some(folder) = capture.project_directory.as_deref()
        && manifest["in_place"].is_object()
    {
        if request_edit {
            let default = json!({"write": [{"path": manifest["sources"][0]["relative_path"], "text": "Fake revision\n"}]});
            edit_folder(state, run, folder, &reply, default)?;
        }
        return match answer(&reply) {
            Some(text) => FinalOutput::parse(&text),
            None => FinalOutput::parse(&format!("Fake answer for {reply}")),
        };
    }
    if let Some(folder) = capture
        .project_directory
        .as_deref()
        .or(capture.new_specification.as_deref())
        && request_edit
    {
        {
            let base = format!(
                "{}/Exports",
                manifest["project"]["roots"][0].as_str().unwrap_or_default()
            );
            // The ordinary script writes three files, including a subfolder.
            let default = json!({"write": [
                {"path": format!("{base}/requirements.md"), "text": "# Requirements\nExact staged bytes\r\n"},
                {"path": format!("{base}/design.md"), "text": "# Design\n"},
                {"path": format!("{base}/adrs/ADR-001.md"), "text": "# Decision\n"}]});
            edit_folder(state, run, folder, &reply, default)?;
        }
        return FinalOutput::parse(
            answer(&reply)
                .as_deref()
                .unwrap_or("Creation ready for review."),
        );
    }
    if request_edit {
        let root = workspace::working_directory(state.directory(), &run.context_id)?;
        let default = json!({"write": [{"path": manifest["sources"][0]["relative_path"], "text": "Fake revision\n"}]});
        edit_folder(state, run, &root, &reply, default)?;
    }
    match answer(&reply) {
        Some(text) => FinalOutput::parse(&text),
        None => FinalOutput::parse(&format!("Fake answer for {reply}")),
    }
}

/// The final text a JSON script reply names in `answer`, which replaces the scripted answer
/// (an empty one tests a reply with no text).
fn answer(reply: &str) -> Option<String> {
    let script: Value = serde_json::from_str(reply).ok()?;
    script["answer"].as_str().map(str::to_owned)
}

/// Edits `root` (the turn's workspace or `new-specification` folder) as an agent's own tools
/// would (SPEC-016 A11). A reply that is a JSON script `{"write": [{"path", "text"}], "delete":
/// [path], "rename": [[from, to]]}` says what, applied in that order (its `answer` replaces the
/// final text, [`answer`]); any other reply runs
/// `default`. Paths are relative to `root`, which the turn's preparation synchronized. Each edit is
/// reported first, as an edit tool's call is; a script's `unreported` writes are not, like a shell
/// command's.
fn edit_folder(
    state: &CoreState,
    run: &AgentRun,
    root: &std::path::Path,
    reply: &str,
    default: Value,
) -> Result<(), WorkbenchError> {
    let script = serde_json::from_str::<Value>(reply)
        .ok()
        .filter(Value::is_object)
        .unwrap_or(default);
    let path = |value: &Value| -> Result<std::path::PathBuf, WorkbenchError> {
        let relative = SpecPath::parse(value.as_str().unwrap_or_default())?;
        Ok(root.join(relative.as_str()))
    };
    let parent = |path: &std::path::Path| match path.parent() {
        Some(parent) => std::fs::create_dir_all(parent),
        None => Ok(()),
    };
    let listed = |key: &str| script[key].as_array().into_iter().flatten();
    let reported = listed("write")
        .map(|write| &write["path"])
        .chain(listed("delete"))
        .chain(listed("rename").flat_map(|rename| [&rename[0], &rename[1]]))
        .filter_map(Value::as_str);
    let edits = FileEdits::paths(reported);
    crate::agent::in_place::report(state, &run.run_id, "fake-edits", &edits)?;
    for write in listed("write").chain(listed("unreported")) {
        let target = path(&write["path"])?;
        parent(&target)?;
        std::fs::write(target, write["text"].as_str().unwrap_or_default())?;
    }
    for delete in listed("delete") {
        let target = path(delete)?;
        if target.is_dir() {
            std::fs::remove_dir_all(target)?;
        } else {
            std::fs::remove_file(target)?;
        }
    }
    for rename in listed("rename") {
        let target = path(&rename[1])?;
        parent(&target)?;
        std::fs::rename(path(&rename[0])?, target)?;
    }
    Ok(())
}

/// Asks the fake's question through the neutral question records and returns the admitted answer.
fn ask(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    stop: &StopCheckpoint,
    commands: &mpsc::Receiver<Command>,
) -> Result<String, WorkbenchError> {
    let request_id = request_id(&run.run_id);
    run.question_request = Some(AgentQuestionRequest {
        request_id: request_id.clone(),
        questions: vec![AgentQuestion {
            id: QUESTION.into(),
            header: "Scope".into(),
            question: "Which part should change?".into(),
            options: vec![AgentQuestionOption {
                label: "README".into(),
                description: "The overview".into(),
            }],
            is_secret: false,
            is_other: true,
        }],
        is_blocking: true,
        approval: None,
        is_async_message: false,
    });
    run.status = AgentRunStatus::WaitingForAnswers;
    {
        let guard = state.writer()?;
        let transaction = guard.store.connection.unchecked_transaction()?;
        questions::record(&transaction, run)?;
        persistence::save(&transaction, run)?;
        transaction.commit()?;
        persistence::publish_run(&guard, &run.run_id)?;
    }
    loop {
        stop.check()?;
        let Command::Answers {
            request_id: answered,
            admission_id,
        } = (match commands.recv_timeout(Duration::from_millis(20)) {
            Ok(command) => command,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(unavailable("The fake provider lost its run."));
            }
        })
        else {
            continue;
        };
        if answered != request_id {
            continue;
        }
        let guard = state.writer()?;
        let Some(answers) = questions::admitted_answers(
            &guard.store.connection,
            &run.run_id,
            &request_id,
            &admission_id,
        )?
        else {
            continue;
        };
        questions::validate_answers(&guard.store.connection, run, &request_id, &answers)?;
        let transaction = guard.store.connection.unchecked_transaction()?;
        questions::resolve(&transaction, &run.run_id, &request_id)?;
        questions::mark_answer_delivery(
            &transaction,
            &run.run_id,
            &request_id,
            AgentAnswerDelivery::Delivered,
        )?;
        run.question_request = None;
        run.status = AgentRunStatus::Running;
        persistence::save(&transaction, run)?;
        transaction.commit()?;
        persistence::publish_run(&guard, &run.run_id)?;
        return Ok(answers
            .iter()
            .flat_map(|answer| answer.answers.iter().cloned())
            .collect::<Vec<_>>()
            .join(", "));
    }
}

#[cfg(test)]
mod tests;
