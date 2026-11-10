//! Main Peer Spec window screenshots requested by an agent. Permission and lifecycle stay in
//! the core; only an approved pending identity authorizes the host to capture its app surface.
//! Pending requests are memory only, and only the chat-wide grant survives a restart.
use super::{LiveTurn, require_live_turn};
use crate::agent::{observations, persistence};
use crate::conversations::{self, preferences};
use crate::design::requests::{CaptureResult, inspect_picture};
use crate::execution::recover_lock;
use crate::{ChangeKind, CoreState, Workbench, WorkbenchError};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

const SOURCE: &str = "Peer Spec window";
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(120);
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(100);
// Leave HTTP capacity for a cancellation notification while screenshots are waiting.
const MAX_PENDING: usize = 8;
const MAX_REASON: usize = 256;
const CANCELLED: &str = "The provider cancelled the app screenshot request.";
const RUN_ENDED: &str = "The turn ended before the app view was returned.";

/// Which side can act on a live app-view request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AppViewState {
    AwaitingApproval,
    ReadyForCapture,
}

/// A local user's decision for the identified app-view request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AppViewDecision {
    AllowOnce,
    AllowForChat,
    Deny,
}

/// A live request for the main app window. The host may capture only while ReadyForCapture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PendingAppView {
    pub request_id: String,
    pub run_id: String,
    pub conversation_id: String,
    /// The chat named in the approval, including when that chat is closed.
    pub conversation_title: String,
    pub reason: Option<String>,
    pub state: AppViewState,
    /// Other people's requests can be approved individually but cannot create a chat grant.
    pub can_allow_for_chat: bool,
}

/// All pending app-view tool calls in a workbench. Lock order: tools state, then this registry;
/// a final approval/evidence transaction takes the writer last. No capture or file I/O under it.
#[derive(Default)]
pub(super) struct AppViews {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    closed: bool,
    entries: Vec<Entry>,
}

/// A request, its exact held turn, deadline, and one-way progress toward a result.
struct Entry {
    request_id: String,
    context_id: String,
    rpc_id: Value,
    turn: LiveTurn,
    reason: Option<String>,
    approval: Option<Approval>,
    deadline: Instant,
    progress: Progress,
}

/// Frozen chat authority resolved after the cancellable call is registered.
struct Approval {
    conversation_id: String,
    conversation_title: String,
    can_allow_for_chat: bool,
}

enum Progress {
    Preparing,
    Waiting,
    Ready { chat_grant: bool },
    Capturing { chat_grant: bool },
    Answering { chat_grant: bool },
    Done(Result<Captured, String>),
    Returning,
    Ended(&'static str),
}

/// Pixels are encoded for MCP only after the waiter takes the result and releases the registry.
struct Captured {
    bytes: Vec<u8>,
    media_type: &'static str,
    number: i64,
    caption: String,
}

enum CaptureStage {
    Capture,
    Answer,
}

impl Entry {
    fn live(&self) -> bool {
        !self.turn.cancellation.is_cancelled() && Instant::now() < self.deadline
    }

    fn pending(&self) -> Option<PendingAppView> {
        let state = match self.progress {
            Progress::Waiting => AppViewState::AwaitingApproval,
            Progress::Ready { .. } => AppViewState::ReadyForCapture,
            _ => return None,
        };
        let approval = self.approval.as_ref()?;
        Some(PendingAppView {
            request_id: self.request_id.clone(),
            run_id: self.turn.run_id.clone(),
            conversation_id: approval.conversation_id.clone(),
            conversation_title: approval.conversation_title.clone(),
            reason: self.reason.clone(),
            state,
            can_allow_for_chat: approval.can_allow_for_chat,
        })
    }
}

/// Keeps the exact MCP call cancellable through setup, capture and result encoding.
struct RegisteredCall<'a> {
    views: &'a AppViews,
    request_id: String,
}

impl Drop for RegisteredCall<'_> {
    fn drop(&mut self) {
        recover_lock(&self.views.state)
            .entries
            .retain(|entry| entry.request_id != self.request_id);
    }
}

impl RegisteredCall<'_> {
    /// Resolves permission before the request can appear in the host's actionable list.
    fn prepare(&self, approval: Approval, chat_grant: bool) -> Result<(), String> {
        let mut state = recover_lock(&self.views.state);
        let entry =
            pending_entry(&mut state, &self.request_id).map_err(|error| error.to_string())?;
        match entry.progress {
            Progress::Preparing => {}
            Progress::Ended(reason) => return Err(reason.into()),
            _ => return Err(not_pending().to_string()),
        }
        entry.approval = Some(approval);
        if chat_grant {
            entry.deadline = Instant::now() + CAPTURE_TIMEOUT;
            entry.progress = Progress::Ready { chat_grant };
        } else {
            entry.deadline = Instant::now() + APPROVAL_TIMEOUT;
            entry.progress = Progress::Waiting;
        }
        Ok(())
    }

    /// Hands the encoded result back to the HTTP responder. Removal marks the call complete
    /// under the same lock as cancellation. Socket writes take place outside that lock.
    fn complete(self, result: Value) -> Result<Value, String> {
        let mut state = recover_lock(&self.views.state);
        let entry =
            pending_entry(&mut state, &self.request_id).map_err(|error| error.to_string())?;
        match entry.progress {
            Progress::Returning => {
                state
                    .entries
                    .retain(|entry| entry.request_id != self.request_id);
                Ok(result)
            }
            Progress::Ended(reason) => Err(reason.into()),
            _ => Err(not_pending().to_string()),
        }
    }
}

impl AppViews {
    pub(super) fn close(&self) {
        recover_lock(&self.state).closed = true;
        self.changed.notify_all();
    }

    pub(super) fn end_run(&self, run_id: &str) {
        let mut state = recover_lock(&self.state);
        for entry in &mut state.entries {
            if entry.turn.run_id == run_id && !matches!(entry.progress, Progress::Ended(_)) {
                entry.progress = Progress::Ended(RUN_ENDED);
            }
        }
        self.changed.notify_all();
    }

    /// Cancels a matching registered call without touching its turn or other contexts.
    pub(super) fn cancel(&self, context_id: &str, rpc_id: &Value) {
        let mut state = recover_lock(&self.state);
        if let Some(entry) = state
            .entries
            .iter_mut()
            .find(|entry| entry.context_id == context_id && entry.rpc_id == *rpc_id)
        {
            entry.progress = Progress::Ended(CANCELLED);
            self.changed.notify_all();
        }
    }

    fn pending(&self) -> Vec<PendingAppView> {
        let state = recover_lock(&self.state);
        if state.closed {
            return Vec::new();
        }
        state
            .entries
            .iter()
            .filter(|entry| entry.live())
            .filter_map(Entry::pending)
            .collect()
    }

    fn register(&self, entry: Entry) -> Result<RegisteredCall<'_>, WorkbenchError> {
        let mut state = recover_lock(&self.state);
        if state.closed {
            return Err(crate::workbench_state::closed());
        }
        if state.entries.len() >= MAX_PENDING
            || state.entries.iter().any(|prior| {
                (prior.context_id == entry.context_id && prior.rpc_id == entry.rpc_id)
                    || (prior.turn.run_id == entry.turn.run_id
                        && !matches!(
                            prior.progress,
                            Progress::Done(_) | Progress::Returning | Progress::Ended(_)
                        ))
            })
        {
            return Err(WorkbenchError::Limit(
                "An app screenshot is already pending, or the app is busy.".into(),
            ));
        }
        let request_id = entry.request_id.clone();
        state.entries.push(entry);
        Ok(RegisteredCall {
            views: self,
            request_id,
        })
    }

    fn wait(&self, request_id: &str) -> Result<Captured, String> {
        let mut state = recover_lock(&self.state);
        loop {
            let Some(index) = state
                .entries
                .iter()
                .position(|entry| entry.request_id == request_id)
            else {
                return Err("The app screenshot request is no longer pending.".into());
            };
            let entry = &state.entries[index];
            if let Progress::Ended(reason) = entry.progress {
                return Err(reason.into());
            }
            let failure = if state.closed {
                Some("Peer Spec is closing.")
            } else if entry.turn.cancellation.is_cancelled() {
                Some("The turn was stopped before the app screenshot was returned.")
            } else if Instant::now() >= entry.deadline {
                Some(if matches!(entry.progress, Progress::Waiting) {
                    "No one approved the app screenshot in time."
                } else {
                    "The app view could not be captured in time."
                })
            } else {
                None
            };
            if let Some(failure) = failure {
                return Err(failure.into());
            }
            if matches!(entry.progress, Progress::Done(_)) {
                let Progress::Done(outcome) =
                    std::mem::replace(&mut state.entries[index].progress, Progress::Returning)
                else {
                    unreachable!()
                };
                return outcome;
            }
            state = self
                .changed
                .wait_timeout(state, POLL)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }

    /// Claims the next host phase exactly once, with permission checked under the same writer
    /// lock that revocation uses. A denied claim finishes the call without capture or install.
    fn advance(
        &self,
        core: &CoreState,
        request_id: &str,
        stage: CaptureStage,
    ) -> Result<(), WorkbenchError> {
        let mut state = recover_lock(&self.state);
        let entry = pending_entry(&mut state, request_id)?;
        let chat_grant = match (&stage, &entry.progress) {
            (CaptureStage::Capture, Progress::Ready { chat_grant })
            | (CaptureStage::Answer, Progress::Capturing { chat_grant }) => *chat_grant,
            _ => return Err(not_pending()),
        };
        let writer = core.writer()?;
        if let Err(error) = check_capture(&writer.store.connection, entry, chat_grant) {
            entry.progress = Progress::Done(Err(error.to_string()));
            drop(writer);
            drop(state);
            self.changed.notify_all();
            publish(core, request_id);
            return Err(error);
        }
        entry.progress = match stage {
            CaptureStage::Capture => Progress::Capturing { chat_grant },
            CaptureStage::Answer => Progress::Answering { chat_grant },
        };
        drop(writer);
        drop(state);
        publish(core, request_id);
        Ok(())
    }

    /// Finishes an answer only while the tool call is still live. The closure may commit bounded
    /// metadata under the writer, but the host's pixels and object file have already been checked.
    fn finish(
        &self,
        request_id: &str,
        answer: impl FnOnce(&Entry, bool) -> Result<Captured, WorkbenchError>,
    ) -> Result<(), WorkbenchError> {
        let mut state = recover_lock(&self.state);
        let entry = pending_entry(&mut state, request_id)?;
        let Progress::Answering { chat_grant } = entry.progress else {
            return Err(not_pending());
        };
        let result = match answer(entry, chat_grant) {
            Ok(capture) => {
                entry.progress = Progress::Done(Ok(capture));
                Ok(())
            }
            Err(error) => {
                entry.progress = Progress::Done(Err(error.to_string()));
                Err(error)
            }
        };
        drop(state);
        self.changed.notify_all();
        result
    }
}

fn not_pending() -> WorkbenchError {
    WorkbenchError::NotFound("The app screenshot request is no longer pending.".into())
}

fn pending_entry<'a>(
    state: &'a mut State,
    request_id: &str,
) -> Result<&'a mut Entry, WorkbenchError> {
    if state.closed {
        return Err(not_pending());
    }
    state
        .entries
        .iter_mut()
        .find(|entry| entry.request_id == request_id && entry.live())
        .ok_or_else(not_pending)
}

fn publish(core: &CoreState, request_id: &str) {
    core.changes().publish(ChangeKind::AppViewRequested {
        request_id: request_id.into(),
    });
}

fn check_capture(
    connection: &Connection,
    entry: &Entry,
    chat_grant: bool,
) -> Result<(), WorkbenchError> {
    if !entry.live() {
        return Err(not_pending());
    }
    require_live_turn(connection, &entry.turn)?;
    if chat_grant {
        let approval = entry.approval.as_ref().ok_or_else(not_pending)?;
        if !preferences::for_conversation(connection, &approval.conversation_id)?
            .app_screenshots_allowed
        {
            return Err(WorkbenchError::Unavailable(
                "App screenshot permission for this chat was revoked.".into(),
            ));
        }
    }
    Ok(())
}

/// Registers and waits for this turn's main-window picture. No provider access mode can bypass
/// this tool's separate local approval. The token/run hold also fences concurrent turn teardown.
pub(super) fn call(
    core: &CoreState,
    token: &str,
    rpc_id: &Value,
    turn: LiveTurn,
    arguments: &Value,
) -> Result<Value, String> {
    let reason = reason(arguments)?;
    if !rpc_id.is_i64() && !rpc_id.is_u64() && !rpc_id.as_str().is_some_and(|id| id.len() <= 1024) {
        return Err("An app screenshot requires an integer or a short string request ID.".into());
    }
    let tools = core.peer_spec_tools();
    let call = {
        let tool_state = recover_lock(&tools.state);
        let context_id = tool_state
            .tokens
            .get(token)
            .filter(|context| {
                !tool_state.closed
                    && tool_state.live.get(*context).is_some_and(
                        |turns| matches!(turns.as_slice(), [held] if held.run_id == turn.run_id),
                    )
            })
            .ok_or("The turn no longer holds the app screenshot tool.")?;
        tools
            .app_views
            .register(Entry {
                request_id: uuid::Uuid::new_v4().to_string(),
                context_id: context_id.clone(),
                rpc_id: rpc_id.clone(),
                turn: turn.clone(),
                reason,
                approval: None,
                deadline: Instant::now() + APPROVAL_TIMEOUT,
                progress: Progress::Preparing,
            })
            .map_err(|error| error.to_string())?
    };
    let (approval, chat_grant) = {
        let reads = core.reads().map_err(|error| error.to_string())?;
        require_live_turn(&reads, &turn).map_err(|error| error.to_string())?;
        let admission =
            persistence::admission(&reads, &turn.run_id).map_err(|error| error.to_string())?;
        let (conversation, another_person) = admission
            .visual_tool_context(turn.specification_id.as_deref())
            .map_err(|error| error.to_string())?;
        let allowed = !another_person
            && preferences::for_conversation(&reads, conversation)
                .map_err(|error| error.to_string())?
                .app_screenshots_allowed;
        let title = conversations::required_conversation(&reads, conversation)
            .map_err(|error| error.to_string())?
            .title;
        (
            Approval {
                conversation_id: conversation.to_owned(),
                conversation_title: title,
                can_allow_for_chat: !another_person,
            },
            allowed,
        )
    };
    call.prepare(approval, chat_grant)?;
    publish(core, &call.request_id);
    let result = tools.app_views.wait(&call.request_id);
    publish(core, &call.request_id);
    let capture = result?;
    call.complete(observations::result(
        &capture.bytes,
        capture.media_type,
        capture.number,
        &capture.caption,
    ))
}

fn reason(arguments: &Value) -> Result<Option<String>, String> {
    if arguments.is_null() {
        return Ok(None);
    }
    let object = arguments
        .as_object()
        .filter(|object| object.keys().all(|key| key == "reason"))
        .ok_or("The screenshot tool takes only an optional reason.")?;
    object
        .get("reason")
        .map(|value| {
            value
                .as_str()
                .filter(|text| text.chars().count() <= MAX_REASON)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| {
                    "The screenshot reason must be non-empty text of at most 256 characters.".into()
                })
        })
        .transpose()
}

impl Workbench {
    /// Pending local screenshot requests for the host and the discussion's approval card.
    pub fn pending_app_views(&self) -> Vec<PendingAppView> {
        self.core.peer_spec_tools().app_views.pending()
    }

    /// Answers an awaiting permission once. A chat grant is persisted only for a live
    /// request on behalf of the local person; a stale or stopped request cannot grant access.
    pub fn answer_app_view_permission(
        &self,
        request_id: &str,
        decision: AppViewDecision,
    ) -> Result<(), WorkbenchError> {
        let views = &self.core.peer_spec_tools().app_views;
        let mut state = recover_lock(&views.state);
        let entry = pending_entry(&mut state, request_id)?;
        if !matches!(entry.progress, Progress::Waiting) {
            return Err(not_pending());
        }
        let chat_grant = decision == AppViewDecision::AllowForChat;
        let approval = entry.approval.as_ref().ok_or_else(not_pending)?;
        if chat_grant && !approval.can_allow_for_chat {
            return Err(WorkbenchError::InvalidInput(
                "This screenshot can only be allowed once because the request is from another person.".into()));
        }
        {
            let writer = self.writer()?;
            if !entry.live() {
                return Err(not_pending());
            }
            require_live_turn(&writer.store.connection, &entry.turn)?;
            if chat_grant {
                let transaction = writer.store.connection.unchecked_transaction()?;
                preferences::allow_app_screenshots(&transaction, &approval.conversation_id)?;
                transaction.commit()?;
                conversations::publish_changed(&writer, &approval.conversation_id)?;
            }
        }
        if decision == AppViewDecision::Deny {
            entry.progress = Progress::Done(Err("The person denied the app screenshot.".into()));
        } else {
            entry.progress = Progress::Ready { chat_grant };
            entry.deadline = Instant::now() + CAPTURE_TIMEOUT;
        }
        drop(state);
        views.changed.notify_all();
        publish(&self.core, request_id);
        Ok(())
    }

    /// Claims a ready request immediately before the host captures its window. This is the
    /// permission and liveness fence for the first access to pixels, not just their delivery.
    pub fn begin_app_view_capture(&self, request_id: &str) -> Result<(), WorkbenchError> {
        self.core
            .peer_spec_tools()
            .app_views
            .advance(&self.core, request_id, CaptureStage::Capture)
    }

    /// Returns approved main-window pixels to the pending tool call. Unapproved, duplicate and
    /// stale answers are refused. The chat grant is rechecked in the evidence transaction.
    pub fn answer_app_view(
        &self,
        request_id: &str,
        result: CaptureResult,
    ) -> Result<(), WorkbenchError> {
        let views = &self.core.peer_spec_tools().app_views;
        views.advance(&self.core, request_id, CaptureStage::Answer)?;
        let checked = match result {
            CaptureResult::Failed(reason) => Err(WorkbenchError::Unavailable(
                reason.trim().chars().take(MAX_REASON).collect(),
            )),
            CaptureResult::Captured(bytes) => {
                inspect_picture(1, SOURCE, &bytes).and_then(|candidate| {
                    self.core.objects().install(&candidate.digest, &bytes)?;
                    Ok((bytes, candidate))
                })
            }
        };
        views.finish(request_id, |entry, chat_grant| {
            let (bytes, candidate) = checked?;
            let (width, height) = candidate.size.ok_or_else(|| {
                WorkbenchError::InvalidInput("The app screenshot has no image dimensions.".into())
            })?;
            let number = observations::record(
                &self.core,
                &entry.turn.run_id,
                SOURCE,
                width,
                height,
                &candidate,
                |connection| check_capture(connection, entry, chat_grant),
            )?;
            Ok(Captured {
                bytes,
                media_type: candidate.media_type,
                number,
                caption: format!("{SOURCE} at {width} × {height}"),
            })
        })
    }
}
