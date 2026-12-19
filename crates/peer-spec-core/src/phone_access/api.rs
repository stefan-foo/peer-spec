//! Authenticated phone requests over the local phone-access transport.
//!
//! The transport authenticates the device and fences access before calling this module. This
//! module owns the second boundary: it accepts a deliberately small, portable request shape and
//! delegates every operation to the existing [`Workbench`] methods. It never exposes filesystem
//! paths, provider settings, repository contents or command approvals to a phone.

use crate::agent::submission::{BuiltDraft, SubmissionAction, SubmissionAdmission};
use crate::agent::{
    AgentAnswer, AgentChoice, AgentModel, AgentQuestionDraft, AgentRunStatus, ModelRef,
    ProviderKind, phone_draft_id,
};
use crate::conversations::{ComposerRecipient, DiscussionOwner};
use crate::preferences::InlineChatDefaults;
use crate::{Cancellation, DocumentKind, Workbench, WorkbenchError, WriterSection};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Value, json};

const MAX_ID_BYTES: usize = 128;
const MAX_PATH_BYTES: usize = 512;
const MAX_MESSAGE_BYTES: usize = 32 * 1024;
const MAX_QUESTION_REQUEST_ID_BYTES: usize = 4096;
const MAX_PHONE_ANSWER_BYTES: usize = 16 * 1024;
const MAX_PHONE_ANSWERS_BYTES: usize = 32 * 1024;

// A retained specification may still have readable history after it leaves the phone catalog.
// Use the same visibility predicate for direct requests and the overview's set-based queries.
pub(super) const VISIBLE_SPEC: &str = "s.available=1 AND (s.project_id IS NULL OR EXISTS(
    SELECT 1 FROM projects p WHERE p.id=s.project_id AND p.opened=1))";

fn require_visible_spec(db: &Connection, spec: &str) -> Result<(), WorkbenchError> {
    let visible: bool = db.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM specifications s WHERE s.id=?1 AND {VISIBLE_SPEC})"),
        [spec],
        |row| row.get(0),
    )?;
    if !visible {
        return Err(WorkbenchError::Unavailable(
            "The specification is unavailable.".into(),
        ));
    }
    Ok(())
}

/// The request family exposed to an admitted phone. Unknown fields are refused so adding a
/// field cannot silently broaden the network API.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Catalog,
    Work,
    Stop {
        spec: String,
        id: String,
        run_id: String,
    },
    Changes {
        spec: String,
        id: String,
    },
    Diff {
        spec: String,
        id: String,
        change_id: String,
        path: String,
    },
    Files {
        spec: String,
    },
    Document {
        spec: String,
        path: String,
    },
    Image {
        spec: String,
        path: String,
        offset: usize,
        revision: Option<String>,
    },
    MessageImage {
        spec: String,
        id: String,
        message_id: String,
        revision: String,
        offset: usize,
    },
    Discussions {
        spec: String,
        #[serde(default)]
        after: Option<i64>,
    },
    Thread {
        spec: String,
        id: String,
        #[serde(default)]
        after: Option<i64>,
    },
    ComposerOptions {
        spec: String,
        id: Option<String>,
    },
    Send {
        spec: String,
        id: Option<String>,
        request_id: String,
        text: String,
        mode: SendMode,
        #[serde(default)]
        choice: Option<PhoneChoice>,
        /// The validated document shown when a new conversation was started.
        #[serde(default)]
        document_path: Option<String>,
        #[serde(default)]
        attachments: Vec<super::images::Upload>,
    },
    AnswerQuestion {
        spec: String,
        id: String,
        run_id: String,
        request_id: String,
        revision: i64,
        answers: Vec<AgentAnswer>,
    },
}

/// The phone's deliberate per-chat model choice; no integration or permission field exists.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PhoneChoice {
    provider: String,
    model_id: String,
    effort: String,
}

impl PhoneChoice {
    fn defaults(&self) -> Result<InlineChatDefaults, WorkbenchError> {
        let provider = ProviderKind::from_id(&self.provider)
            .ok_or_else(|| WorkbenchError::InvalidInput("The phone provider is invalid.".into()))?;
        let invalid_text = |value: &str| {
            value.trim().is_empty()
                || value.chars().any(|character| {
                    character.is_control()
                        || super::is_display_spoof_control(character)
                        || matches!(character, '\u{2028}' | '\u{2029}')
                })
        };
        if invalid_text(&self.model_id)
            || self.model_id.len() > 256
            || invalid_text(&self.effort)
            || self.effort.len() > 64
        {
            return Err(WorkbenchError::InvalidInput(
                "The phone model choice is invalid.".into(),
            ));
        }
        Ok(InlineChatDefaults {
            model: ModelRef {
                provider,
                model_id: self.model_id.clone(),
            },
            reasoning_effort: self.effort.clone(),
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum SendMode {
    Explain,
    Refine,
    Chat,
}

/// Dispatches one authenticated phone request. The caller has already checked the device
/// admission and transport limits. The returned value is portable JSON and contains no local
/// filesystem paths or provider internals.
#[cfg(test)]
pub(crate) fn dispatch(workbench: &Workbench, request: Value) -> Result<Value, WorkbenchError> {
    let cancellation = Cancellation::new();
    dispatch_with_admission(workbench, request, &cancellation, None)
}

/// Dispatches one request with the listener-owned cancellation signal and admission fence.
///
/// The fence is checked by the submission transaction immediately before it posts and admits an
/// agent turn. Reads use the same cancellation signal so Stop can end a filesystem walk without
/// waiting for the listener's state lock.
pub(super) fn dispatch_with_admission(
    workbench: &Workbench,
    request: Value,
    cancellation: &Cancellation,
    admission: Option<&dyn SubmissionAdmission>,
) -> Result<Value, WorkbenchError> {
    let request: Request = serde_json::from_value(request).map_err(|_| {
        WorkbenchError::InvalidInput("The phone request is not a supported operation.".into())
    })?;
    cancellation.check()?;
    match &request {
        Request::Catalog | Request::Work => {}
        Request::Stop { spec, .. }
        | Request::Changes { spec, .. }
        | Request::Diff { spec, .. }
        | Request::Files { spec }
        | Request::Document { spec, .. }
        | Request::Image { spec, .. }
        | Request::MessageImage { spec, .. }
        | Request::Discussions { spec, .. }
        | Request::Thread { spec, .. }
        | Request::ComposerOptions { spec, .. }
        | Request::Send { spec, .. }
        | Request::AnswerQuestion { spec, .. } => {
            require_id(spec, "specification")?;
            require_visible_spec(&*workbench.core.reads()?, spec)?;
        }
    }
    match request {
        Request::Catalog => catalog(workbench),
        Request::Work => super::work::overview(workbench, cancellation),
        Request::Stop { spec, id, run_id } => {
            require_id(&id, "discussion")?;
            require_id(&run_id, "agent run")?;
            super::work::stop(workbench, &spec, &id, &run_id, admission)
        }
        Request::Changes { spec, id } => {
            require_id(&id, "discussion")?;
            super::work::changes(workbench, &spec, &id, cancellation)
        }
        Request::Diff { spec, id, change_id, path } => {
            require_id(&id, "discussion")?;
            require_id(&change_id, "change")?;
            require_path(&path)?;
            super::work::diff(workbench, &spec, &id, &change_id, &path, cancellation)
        }
        Request::Files { spec } => {
            files(workbench, &spec, cancellation)
        }
        Request::Document { spec, path } => {
            require_path(&path)?;
            document(workbench, &spec, &path, cancellation)
        }
        Request::Image { spec, path, offset, revision } => {
            require_path(&path)?;
            super::images::read(workbench, &spec, &path, offset, revision.as_deref(), cancellation)
        }
        Request::MessageImage { spec, id, message_id, revision, offset } => {
            require_id(&id, "discussion")?;
            require_id(&message_id, "message")?;
            super::images::read_message(
                workbench, &spec, &id, &message_id, &revision, offset, cancellation,
            )
        }
        Request::Discussions { spec, after } => {
            discussions(workbench, &spec, require_cursor(after)?.unwrap_or(0))
        }
        Request::Thread { spec, id, after } => {
            require_id(&id, "discussion")?;
            thread(workbench, &spec, &id, require_cursor(after)?)
        }
        Request::ComposerOptions { spec, id } => {
            if let Some(id) = &id {
                require_id(id, "discussion")?;
            }
            composer_options(workbench, &spec, id.as_deref())
        }
        Request::Send {
            spec,
            id,
            request_id,
            text,
            mode,
            choice,
            document_path,
            attachments,
        } => {
            if let Some(id) = &id {
                require_id(id, "discussion")?;
            }
            require_uuid(&request_id)?;
            if text.trim().is_empty() || text.len() > MAX_MESSAGE_BYTES {
                return Err(WorkbenchError::InvalidInput(
                    "A phone message must contain 1–32768 bytes.".into(),
                ));
            }
            if has_unsupported_message_control(&text) {
                return Err(WorkbenchError::InvalidInput(
                    "A phone message contains an unsupported control character.".into(),
                ));
            }
            if let Some(path) = &document_path {
                require_path(path)?;
            }
            send(
                workbench,
                &spec,
                id.as_deref(),
                &request_id,
                &text,
                mode,
                choice,
                document_path.as_deref(),
                attachments,
                admission,
            )
        }
        Request::AnswerQuestion {
            spec,
            id,
            run_id,
            request_id,
            revision,
            answers,
        } => {
            require_id(&id, "discussion")?;
            require_id(&run_id, "agent run")?;
            require_question_request_id(&request_id)?;
            if revision < 0 {
                return Err(WorkbenchError::InvalidInput(
                    "A phone question revision cannot be negative.".into(),
                ));
            }
            validate_phone_answers(&answers)?;
            answer_question(
                workbench,
                &spec,
                &id,
                &run_id,
                &request_id,
                revision,
                answers,
                admission,
            )
        }
    }
}

fn catalog(workbench: &Workbench) -> Result<Value, WorkbenchError> {
    let catalog = workbench.list_catalog()?;
    let projects = catalog
        .projects
        .into_iter()
        .map(|project| {
            json!({
                "id": project.id,
                "title": project.label,
                "specifications": project.specifications.into_iter()
                    .filter(|specification| specification.available)
                    .map(|specification| json!({
                        "id": specification.id,
                        "title": specification.title,
                    }))
                    .collect::<Vec<_>>(),
            })
        })
        .collect::<Vec<_>>();
    let standalone = catalog
        .standalone_specs
        .into_iter()
        .filter(|specification| specification.available)
        .map(|specification| {
            json!({
                "id": specification.id,
                "title": specification.title,
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "computer_name": super::computer_name(),
        "projects": projects,
        "standalone_specifications": standalone,
    }))
}

fn files(
    workbench: &Workbench,
    specification_id: &str,
    cancellation: &Cancellation,
) -> Result<Value, WorkbenchError> {
    let inventory =
        workbench.document_inventory_with_cancellation(specification_id, cancellation)?;
    Ok(json!({
        "files": inventory.entries.into_iter().map(|entry| json!({
            "path": entry.relative_path,
            "title": entry.title,
            "readable": entry.kind == DocumentKind::Markdown,
            "kind": match entry.kind {
                DocumentKind::Markdown => "markdown",
                DocumentKind::Image if super::images::supported(&entry.relative_path) => "image",
                DocumentKind::SourceText | DocumentKind::Design | DocumentKind::Canvas => "source",
                _ => "unsupported",
            },
        })).collect::<Vec<_>>(),
        "warnings": inventory.warnings,
    }))
}

fn document(
    workbench: &Workbench,
    specification_id: &str,
    path: &str,
    cancellation: &Cancellation,
) -> Result<Value, WorkbenchError> {
    let entry = workbench
        .document_inventory_with_cancellation(specification_id, cancellation)?
        .entries
        .into_iter()
        .find(|entry| entry.relative_path == path)
        .ok_or_else(|| {
            WorkbenchError::Unavailable("The document is not in this specification.".into())
        })?;
    if !entry.kind.is_text() {
        return Err(WorkbenchError::InvalidInput(
            "This document is not available on a phone.".into(),
        ));
    }
    let snapshot =
        workbench.read_document_with_cancellation(specification_id, path, cancellation)?;
    if entry.kind != DocumentKind::Markdown {
        return Ok(json!({
            "title": entry.title, "source": snapshot.source, "revision": snapshot.revision,
        }));
    }
    Ok(json!({
        "title": entry.title,
        "html": snapshot.html,
        "revision": snapshot.revision,
    }))
}

fn discussions(
    workbench: &Workbench,
    specification_id: &str,
    after: i64,
) -> Result<Value, WorkbenchError> {
    let rows = workbench.list_conversations(specification_id, after)?;
    let has_more = rows.len() == 50;
    let next_after = rows.last().map(|row| row.ordinal);
    Ok(json!({
        "discussions": rows.into_iter().map(|row| json!({
            "id": row.id,
            "title": row.title,
            "resolved": row.resolved,
        })).collect::<Vec<_>>(),
        "after": after,
        "next_after": next_after,
        "has_more": has_more,
    }))
}

fn thread(
    workbench: &Workbench,
    specification_id: &str,
    conversation_id: &str,
    after: Option<i64>,
) -> Result<Value, WorkbenchError> {
    let snapshot = workbench.conversation_snapshot(conversation_id)?;
    if snapshot.conversation.specification_id.as_deref() != Some(specification_id) {
        return Err(WorkbenchError::Unavailable(
            "The discussion is not in this specification.".into(),
        ));
    }
    // The first read is the newest bounded page for a phone's usual “open this discussion” flow.
    // Passing the page cursor explicitly selects the normal forward walk, including `0` for the
    // oldest page when the caller wants to scroll the complete transcript.
    let page = match after {
        Some(after) => workbench.message_page(conversation_id, after)?,
        None => workbench.latest_message_page(conversation_id)?,
    };
    let run = match snapshot.active_run_id.as_deref().or(snapshot.latest_run_id.as_deref()) {
        Some(id) => workbench.find_agent_run(id)?,
        None => None,
    };
    let status = match run.as_ref().map(|run| run.status) {
        Some(AgentRunStatus::WaitingForAnswers) => "waiting_on_pc",
        Some(status) if status.is_active() => "working",
        _ if snapshot.conversation.resolved => "resolved",
        _ => "open",
    };
    // Only portable presentation data crosses the phone boundary. Approval details stay on the
    // computer; ordinary question metadata is included only after the originating run is checked.
    let agent_activity = run.as_ref()
        .and_then(|run| super::work::activity(run, snapshot.latest_run_failure_dismissed))
        .map(|(phase, provider)| json!({ "phase": phase, "provider": provider }));
    let control = super::work::control(
        workbench, specification_id, conversation_id, snapshot.active_run_id.as_deref(),
    )?;
    let question = pending_question(workbench, specification_id, conversation_id, run.as_ref())?;
    let preferences = crate::conversations::preferences::for_conversation(
        &*workbench.core.reads()?,
        conversation_id,
    )?;
    let data = json!({
        "title": snapshot.conversation.title,
        "commands_allowed": preferences.commands_allowed,
        "messages": [],
        "status": status,
        "agent_activity": agent_activity,
        "run_id": control.map(|(id, _)| id),
        "stop_requested": control.is_some_and(|(_, requested)| requested),
        "question": question.as_ref().map(phone_question),
    });
    fit_thread(data, page, after.is_none())
}

/// Keep a contiguous suffix for a latest read, or a prefix for a forward read. An oversized
/// message is never skipped or returned partially. Cursors use actual ordinals, which can have gaps.
fn fit_thread(
    mut data: Value,
    page: crate::conversations::MessagePage,
    latest: bool,
) -> Result<Value, WorkbenchError> {
    let total = page.messages.len();
    let set_cursors = |data: &mut Value, count: usize| {
        let start = if latest { total - count } else { 0 };
        let end = start + count;
        data["after"] = json!(if start == 0 {
            page.after
        } else {
            page.messages[start - 1].ordinal
        });
        data["next_after"] = json!(page.messages[start..end].last().map(|row| row.ordinal));
        data["has_more"] = json!(page.has_more || end < total);
    };
    let mut messages = Vec::new();
    let mut bytes = 0;
    for count in 1..=total {
        let message = &page.messages[if latest { total - count } else { count - 1 }];
        let row = json!({
            "id": message.id,
            "ordinal": message.ordinal,
            "version": message.version,
            "author": message.actor,
            "text": message.body,
            "attachments": message.attachments.iter()
                .map(super::images::message_attachment).collect::<Vec<_>>(),
        });
        // Only project rows up to the first that does not fit. The empty array already
        // accounts for its two brackets, so each additional row needs just a comma.
        bytes += super::encoded_size(&row)? + usize::from(count > 1);
        set_cursors(&mut data, count);
        let overhead = super::encoded_size(&super::Success {
            ok: true,
            data: &data,
        })?;
        if bytes + overhead > super::transport::MAX_RESPONSE_BYTES {
            if messages.is_empty() {
                return Err(WorkbenchError::Limit(
                    "This message is too large for the phone.".into(),
                ));
            }
            break;
        }
        messages.push(row);
    }
    if latest {
        messages.reverse();
    }
    set_cursors(&mut data, messages.len());
    data["messages"] = Value::Array(messages);
    Ok(data)
}

/// Returns one ordinary unanswered question without forwarding approval or secret metadata to a
/// paired phone. The current personal turn wins; asynchronous questions from older personal runs
/// remain answerable after their originating run has settled.
pub(super) fn pending_question(
    workbench: &Workbench,
    specification_id: &str,
    conversation_id: &str,
    run: Option<&crate::agent::AgentRun>,
) -> Result<Option<AgentQuestionDraft>, WorkbenchError> {
    let current_run_id = run.and_then(|run| {
        (run.conversation_id == conversation_id
            && run.specification_id.as_deref() == Some(specification_id))
        .then_some(run.run_id.as_str())
    });
    workbench.first_agent_question_draft_for_conversation(
        conversation_id,
        specification_id,
        current_run_id,
        ordinary_pending_question,
    )
}

fn ordinary_pending_question(draft: &AgentQuestionDraft) -> bool {
    !draft.submitted
        && (draft.is_live || draft.request.is_async_message)
        && draft.request.approval.is_none()
        && !draft.request.questions.is_empty()
        && draft.request.questions.iter().all(|question| {
            !question.is_secret
                && phone_question_text_is_safe(&question.header, 256)
                && phone_question_text_is_safe(&question.question, 8192)
                && !question.question.trim().is_empty()
                && question.options.iter().all(|option| {
                    phone_question_text_is_safe(&option.label, 1024)
                        && !option.label.trim().is_empty()
                        && phone_question_text_is_safe(&option.description, 8192)
                })
        })
}

fn phone_question_text_is_safe(value: &str, max_bytes: usize) -> bool {
    value.len() <= max_bytes
        && !value.chars().any(|character| {
            super::is_display_spoof_control(character)
                && !matches!(character, '\t' | '\n' | '\r')
        })
}

fn phone_question(draft: &AgentQuestionDraft) -> Value {
    json!({
        "run_id": draft.run_id,
        "request_id": draft.request.request_id,
        "revision": draft.revision,
        "questions": draft.request.questions.iter().map(|question| json!({
            "id": question.id,
            "header": question.header,
            "question": question.question,
            "is_other": question.is_other,
            "options": question.options.iter().map(|option| json!({
                "label": option.label,
                "description": option.description,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

fn answer_question(
    workbench: &Workbench,
    specification_id: &str,
    conversation_id: &str,
    run_id: &str,
    request_id: &str,
    expected_revision: i64,
    mut answers: Vec<AgentAnswer>,
    admission: Option<&dyn SubmissionAdmission>,
) -> Result<Value, WorkbenchError> {
    let snapshot = workbench.conversation_snapshot(conversation_id)?;
    if snapshot.conversation.specification_id.as_deref() != Some(specification_id) {
        return Err(WorkbenchError::Unavailable(
            "The discussion is not in this specification.".into(),
        ));
    }
    let run = workbench
        .find_agent_run(run_id)?
        .ok_or_else(|| WorkbenchError::Unavailable("The agent run is unavailable.".into()))?;
    if run.conversation_id != conversation_id
        || run.specification_id.as_deref() != Some(specification_id)
    {
        return Err(WorkbenchError::Unavailable(
            "The question is not in this discussion.".into(),
        ));
    }
    let draft = workbench.read_agent_question_draft(run_id, request_id)?;
    if draft.request.request_id != request_id
        || draft.request.approval.is_some()
        || draft.request.questions.iter().any(|question| question.is_secret)
    {
        return Err(WorkbenchError::Unavailable(
            "Only ordinary agent questions can be answered from a phone.".into(),
        ));
    }
    if !draft.submitted && !draft.is_live && !draft.request.is_async_message {
        return Err(WorkbenchError::Conflict(
            "This clarification request has expired or belongs to another turn.".into(),
        ));
    }
    answers.sort_by(|left, right| left.question_id.cmp(&right.question_id));
    if draft.submitted && draft.answers != answers {
        return Err(WorkbenchError::Conflict(
            "Different answers were already submitted for this question.".into(),
        ));
    }
    // A retry may carry a revision from before an earlier durable draft save. If that draft already
    // contains exactly these answers, use its current revision; a different revision remains a
    // normal stale-input conflict and cannot overwrite another answer.
    let answer_revision = if draft.answers == answers {
        draft.revision
    } else {
        expected_revision
    };
    let answered_revision = answer_agent_questions(
        workbench,
        run_id,
        request_id,
        answer_revision,
        answers,
        admission,
    )?;
    Ok(json!({
        "answered": true,
        "run_id": run_id,
        "request_id": request_id,
        "revision": answered_revision,
    }))
}

fn answer_agent_questions(
    workbench: &Workbench,
    run_id: &str,
    request_id: &str,
    revision: i64,
    answers: Vec<AgentAnswer>,
    admission: Option<&dyn SubmissionAdmission>,
) -> Result<i64, WorkbenchError> {
    workbench.answer_agent_questions_from_phone(run_id, request_id, revision, answers, admission)
}

fn selectable_models(
    workbench: &Workbench,
    state: Option<&WriterSection<'_>>,
) -> Result<Vec<AgentModel>, WorkbenchError> {
    let picker = match state {
        Some(state) => workbench.model_picker_state_read_only_in_writer(state)?,
        None => workbench.model_picker_state_read_only()?,
    };
    let mut models = Vec::new();
    for model in picker.models {
        #[cfg(test)]
        if model.provider == ProviderKind::Fake {
            models.push(model);
            continue;
        }
        if workbench.provider_program(model.provider)?.enabled {
            models.push(model);
        }
    }
    Ok(models)
}

fn composer_options(
    workbench: &Workbench,
    specification_id: &str,
    conversation_id: Option<&str>,
) -> Result<Value, WorkbenchError> {
    let (selection, editing_allowed, commands_allowed) = match conversation_id {
        Some(id) => {
            let conversation = workbench.read_conversation(id)?;
            if conversation.specification_id.as_deref() != Some(specification_id) {
                return Err(WorkbenchError::Unavailable(
                    "The discussion is not in this specification.".into(),
                ));
            }
            let state = workbench.composer_state(id)?;
            (
                state.selection,
                Some(state.agent_mode_unavailable.is_none()),
                state.commands_allowed,
            )
        }
        // New phone drafts use new_draft_preferences, which never carries a discussion grant.
        None => (
            workbench.new_specification_composer_selection(specification_id)?,
            None,
            crate::conversations::ComposerPreferences::default().commands_allowed,
        ),
    };
    let models = selectable_models(workbench, None)?;
    let configured_selection = selection.as_ref().map(|selection| json!({
        "provider": selection.model.provider.id(),
        "model_id": selection.model.model_id,
        "effort": selection.reasoning_effort,
    }));
    let selection = selection.and_then(|selection| {
        models
            .iter()
            .find(|model| {
                model.is(&selection.model)
                    && model
                        .reasoning_efforts
                        .contains(&selection.reasoning_effort)
            })
            .map(|model| {
                json!({
                    "provider": model.provider.id(),
                    "model_id": model.id,
                    "effort": selection.reasoning_effort,
                })
            })
    });
    Ok(json!({
        "models": models.into_iter().map(|model| json!({
            "provider": model.provider.id(),
            "model_id": model.id,
            "label": model.display_name,
            "efforts": model.reasoning_efforts,
            "default_effort": model.default_reasoning_effort,
        })).collect::<Vec<_>>(),
        "selection": selection,
        "configured_selection": configured_selection,
        "editing_allowed": editing_allowed,
        "commands_allowed": commands_allowed,
        "chat_available": true,
    }))
}

fn send(
    workbench: &Workbench,
    specification_id: &str,
    conversation_id: Option<&str>,
    request_id: &str,
    text: &str,
    mode: SendMode,
    choice: Option<PhoneChoice>,
    document_path: Option<&str>,
    uploads: Vec<super::images::Upload>,
    admission: Option<&dyn SubmissionAdmission>,
) -> Result<Value, WorkbenchError> {
    if matches!(mode, SendMode::Chat) && choice.is_some() {
        return Err(WorkbenchError::InvalidInput(
            "Chat does not use an agent model or reasoning choice.".into(),
        ));
    }
    if let Some(path) = document_path {
        require_path(path)?;
        if conversation_id.is_some() {
            return Err(WorkbenchError::InvalidInput(
                "Document context is only valid for a new phone conversation.".into(),
            ));
        }
        if matches!(mode, SendMode::Chat) {
            return Err(WorkbenchError::InvalidInput(
                "Document context requires an agent conversation.".into(),
            ));
        }
    }
    let uploads = super::images::inspect_uploads(uploads)?;
    let content_digest = phone_content_digest(
        specification_id,
        conversation_id,
        &mode,
        text,
        choice.as_ref(),
        document_path,
        &uploads,
    );
    let selected = choice.as_ref().map(PhoneChoice::defaults).transpose()?;
    // A replay must not touch the source again: the original message already owns its frozen
    // viewer context, even when the document was moved or changed after delivery.
    if let Some(receipt) = workbench.submission_replay(request_id, &content_digest)? {
        return Ok(json!({ "id": receipt.conversation_id }));
    }
    let document_context = document_path
        .map(|path| phone_document_context(workbench, specification_id, path))
        .transpose()?;
    let agent_choice = selected.as_ref().map(|selected| AgentChoice {
        model: selected.model.clone(),
        reasoning_effort: selected.reasoning_effort.clone(),
        integrations: None,
    });
    let recipient = match mode {
        SendMode::Explain | SendMode::Refine => ComposerRecipient::OwnAgent,
        SendMode::Chat => ComposerRecipient::Chat,
    };
    let owner = DiscussionOwner::specification(specification_id);
    let mut attachments = Vec::with_capacity(uploads.len());
    if !uploads.is_empty() {
        // Keep object I/O outside the writer. As for desktop drafts, a later refusal leaves
        // only an unreferenced object for the existing sweep, never a readable attachment.
        {
            let reads = workbench.core.reads()?;
            owner.require_available(&reads)?;
            let visibility = match conversation_id {
                Some(id) => {
                    let conversation = crate::conversations::required_conversation(&reads, id)?;
                    if conversation.specification_id.as_deref() != Some(specification_id) {
                        return Err(WorkbenchError::Unavailable(
                            "The discussion is not in this specification.".into(),
                        ));
                    }
                    conversation.visibility
                }
                None => crate::conversations::DiscussionVisibility::Everyone,
            };
            if let Some(reason) = crate::attachments::unavailable(&reads, Some(specification_id), visibility)? {
                return Err(crate::attachments::attachments_refusal(reason));
            }
        }
        for upload in uploads {
            drop(admission.map(SubmissionAdmission::acquire).transpose()?);
            workbench.core.objects().install(&upload.candidate.digest, &upload.bytes)?;
            attachments.push(upload.candidate);
        }
    }
    let mut draft = PhoneBuiltDraft {
        workbench,
        specification_id,
        conversation_id,
        draft_id: phone_draft_id(request_id),
        text,
        selected,
        document_context,
        attachments,
    };
    let receipt = workbench.submit_built_from_phone(
        SubmissionAction {
            submission_id: request_id,
            content_digest: &content_digest,
            to: &recipient,
            answer_only: matches!(mode, SendMode::Explain),
            choice: agent_choice.as_ref(),
            refinement_id: None,
        },
        &owner,
        &mut draft,
        conversation_id,
        admission,
    )?;
    Ok(json!({ "id": receipt.conversation_id }))
}

/// Captures a new document-started message's private context before the submission writer lock.
/// The digest/replay check in [`send`] must run first so an already admitted request never reads
/// a source that may have been renamed or changed since its original delivery.
fn phone_document_context(
    workbench: &Workbench,
    specification_id: &str,
    document_path: &str,
) -> Result<crate::plugins::ask_context::ViewerRequestContext, WorkbenchError> {
    let path = crate::spec_path::SpecPath::parse(document_path)?;
    if path.file_name().chars().count()
        > crate::plugins::ask_context::MAXIMUM_CONTEXT_LABEL_CHARACTERS
    {
        return Err(WorkbenchError::Limit(
            "The phone document name is too long for viewer context.".into(),
        ));
    }
    Ok(crate::plugins::ask_context::ViewerRequestContext {
        plugin_id: "phone".to_owned(),
        relative_path: path.as_str().to_owned(),
        source_revision: workbench.document_revision(specification_id, path.as_str())?,
        selection: crate::plugins::ask_context::ViewerSourceSelection::Document,
        label: path.file_name().to_owned(),
        instructions: None,
        snapshot: None,
    })
}

/// Input retained until the workbench builds the phone draft in its submission transaction.
struct PhoneBuiltDraft<'a> {
    workbench: &'a Workbench,
    specification_id: &'a str,
    conversation_id: Option<&'a str>,
    draft_id: String,
    text: &'a str,
    selected: Option<InlineChatDefaults>,
    document_context: Option<crate::plugins::ask_context::ViewerRequestContext>,
    attachments: Vec<crate::attachments::Candidate>,
}

impl BuiltDraft for PhoneBuiltDraft<'_> {
    fn build(
        &mut self,
        state: &WriterSection<'_>,
        transaction: &Connection,
    ) -> Result<(String, i64), WorkbenchError> {
        // The project may have closed while preparing attachments or document context.
        require_visible_spec(transaction, self.specification_id)?;
        if let Some(selected) = &self.selected {
            let selectable = selectable_models(self.workbench, Some(state))?;
            if !selectable.iter().any(|model| {
                model.provider == selected.model.provider
                    && model.id == selected.model.model_id
                    && model.reasoning_efforts.contains(&selected.reasoning_effort)
            }) {
                return Err(WorkbenchError::Unavailable(
                    "The selected phone model or effort is no longer available on the computer."
                        .into(),
                ));
            }
        }
        let (draft_id, revision) = self.workbench.build_phone_draft(
            state,
            transaction,
            self.specification_id,
            self.conversation_id,
            &self.draft_id,
            self.text,
            self.selected.as_ref(),
        )?;
        let holder = crate::attachments::Holder::Draft {
            draft_id: &draft_id,
            revision,
        };
        if !self.attachments.is_empty() {
            let draft = crate::conversations::required_draft(transaction, &draft_id)?;
            if let Some(reason) = crate::attachments::unavailable(
                transaction, draft.specification_id.as_deref(), draft.visibility,
            )? {
                return Err(crate::attachments::attachments_refusal(reason));
            }
            let files = self.attachments.iter()
                .map(|candidate| crate::attachments::record(transaction, candidate))
                .collect::<Result<Vec<_>, _>>()?;
            crate::attachments::append(transaction, holder, &files)?;
        }
        if let Some(context) = &self.document_context {
            let existing = crate::plugins::ask_context::list(transaction, holder)?;
            match existing.as_slice() {
                [] => crate::plugins::ask_context::append(transaction, holder, &[context.clone()])?,
                [already] if already == context => {}
                _ => {
                    return Err(WorkbenchError::Conflict(
                        "The phone draft already has different document context.".into(),
                    ));
                }
            }
        }
        Ok((draft_id, revision))
    }

    fn posted(
        &mut self,
        _transaction: &Connection,
        _posted: &crate::conversations::Submission,
    ) -> Result<(), WorkbenchError> {
        Ok(())
    }
}

/// Binds a retry identity to every semantic input that can change the resulting submission.
fn phone_content_digest<'a>(
    specification_id: &str,
    conversation_id: Option<&str>,
    mode: &SendMode,
    text: &str,
    choice: Option<&PhoneChoice>,
    document_path: Option<&str>,
    uploads: impl IntoIterator<Item = &'a super::images::CheckedUpload>,
) -> String {
    let mode = match mode {
        SendMode::Explain => "explain",
        SendMode::Refine => "refine",
        SendMode::Chat => "chat",
    };
    let mut bytes = Vec::with_capacity(
        specification_id.len() + conversation_id.map_or(0, str::len) + mode.len() + text.len() + 64,
    );
    for value in [specification_id, conversation_id.unwrap_or(""), mode, text] {
        bytes.extend_from_slice(&(value.len() as u64).to_be_bytes());
        bytes.extend_from_slice(value.as_bytes());
    }
    if let Some(choice) = choice {
        for value in [
            "explicit-choice",
            &choice.provider,
            &choice.model_id,
            &choice.effort,
        ] {
            bytes.extend_from_slice(&(value.len() as u64).to_be_bytes());
            bytes.extend_from_slice(value.as_bytes());
        }
    }
    if let Some(path) = document_path {
        for value in ["document-path", path] {
            bytes.extend_from_slice(&(value.len() as u64).to_be_bytes());
            bytes.extend_from_slice(value.as_bytes());
        }
    }
    for upload in uploads {
        // Unnamed photos retain the exact existing retry identity, including across upgrades.
        let kind = if upload.name.is_some() { "file" } else { "image" };
        for value in std::iter::once(kind)
            .chain(upload.name.as_deref())
            .chain(std::iter::once(upload.candidate.digest.as_str()))
        {
            bytes.extend_from_slice(&(value.len() as u64).to_be_bytes());
            bytes.extend_from_slice(value.as_bytes());
        }
    }
    format!("phone:{}", crate::files::digest(&bytes))
}

fn require_question_request_id(value: &str) -> Result<(), WorkbenchError> {
    if value.is_empty()
        || value.len() > MAX_QUESTION_REQUEST_ID_BYTES
        || value.chars().any(|character| {
            character.is_control()
                || super::is_display_spoof_control(character)
                || matches!(character, '\u{2028}' | '\u{2029}')
        })
    {
        return Err(WorkbenchError::InvalidInput(
            "The phone question request identifier is invalid.".into(),
        ));
    }
    Ok(())
}

fn validate_phone_answers(answers: &[AgentAnswer]) -> Result<(), WorkbenchError> {
    if answers.is_empty() {
        return Err(WorkbenchError::InvalidInput(
            "A phone answer must contain a response to every question.".into(),
        ));
    }
    let mut total = 0usize;
    for answer in answers {
        if answer.question_id.is_empty() || answer.question_id.len() > MAX_ID_BYTES {
            return Err(WorkbenchError::InvalidInput(
                "A phone answer names an invalid question.".into(),
            ));
        }
        if answer.answers.is_empty() || answer.answers.len() > 8 {
            return Err(WorkbenchError::InvalidInput(
                "A phone answer must contain 1–8 values.".into(),
            ));
        }
        for value in &answer.answers {
            if value.trim().is_empty() || value.len() > MAX_PHONE_ANSWER_BYTES {
                return Err(WorkbenchError::InvalidInput(
                    "A phone answer must contain 1–16384 bytes of text.".into(),
                ));
            }
            if has_unsupported_message_control(value) {
                return Err(WorkbenchError::InvalidInput(
                    "A phone answer contains an unsupported control character.".into(),
                ));
            }
            total = total.checked_add(value.len()).ok_or_else(|| {
                WorkbenchError::Limit("Phone question answers exceed their size limit.".into())
            })?;
        }
    }
    if total > MAX_PHONE_ANSWERS_BYTES {
        return Err(WorkbenchError::Limit(
            "Phone question answers are limited to 32768 bytes.".into(),
        ));
    }
    Ok(())
}

fn require_id(value: &str, label: &str) -> Result<(), WorkbenchError> {
    if value.is_empty()
        || value.len() > MAX_ID_BYTES
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(WorkbenchError::InvalidInput(format!(
            "The {label} identifier is invalid."
        )));
    }
    Ok(())
}

pub(super) fn require_path(value: &str) -> Result<(), WorkbenchError> {
    let invalid_component = value
        .split('/')
        .any(|component| component.is_empty() || component == "." || component == "..");
    if value.is_empty()
        || value.len() > MAX_PATH_BYTES
        || value.starts_with('/')
        || value.contains('\\')
        || value.contains(':')
        || value.chars().any(super::is_display_spoof_control)
        || invalid_component
    {
        return Err(WorkbenchError::InvalidInput(
            "The phone document path is invalid.".into(),
        ));
    }
    Ok(())
}

fn has_unsupported_message_control(value: &str) -> bool {
    value.chars().any(|character| {
        let allowed = matches!(character, '\t' | '\n' | '\r');
        !allowed
            && (character.is_control()
                || super::is_display_spoof_control(character)
                || matches!(character, '\u{2028}' | '\u{2029}'))
    })
}

fn require_uuid(value: &str) -> Result<(), WorkbenchError> {
    let uuid = uuid::Uuid::parse_str(value).map_err(|_| {
        WorkbenchError::InvalidInput("The phone request ID must be a canonical UUID.".into())
    })?;
    if uuid.to_string() != value {
        return Err(WorkbenchError::InvalidInput(
            "The phone request ID must be a canonical UUID.".into(),
        ));
    }
    Ok(())
}

fn require_cursor(value: Option<i64>) -> Result<Option<i64>, WorkbenchError> {
    match value {
        Some(value) if value >= 0 => Ok(Some(value)),
        Some(_) => Err(WorkbenchError::InvalidInput(
            "A phone page cursor cannot be negative.".into(),
        )),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        SendMode, has_unsupported_message_control, phone_content_digest, require_cursor,
        require_id, require_path, require_question_request_id, require_uuid,
        validate_phone_answers,
    };
    use crate::agent::submission::{SubmissionAdmission, SubmissionAdmissionGuard};
    use crate::agent::{
        AgentActionIntent, AgentAnswer, AgentQuestion, AgentQuestionDraft, AgentQuestionOption,
        AgentQuestionRequest, AgentModel, AgentRunStatus, InputSupport, ModelRef, ProviderKind,
        phone_draft_id,
    };
    use crate::conversations::{
        ComposerPreferences, DiscussionScope, DiscussionVisibility, Draft,
        draft_has_unsubmitted_content,
    };
    use crate::preferences::InlineChatDefaults;
    use crate::review::test_support::ProposalFixture;
    use crate::{Cancellation, WorkbenchError};
    use serde_json::json;
    use std::time::Duration;

    struct DenyAdmission;

    impl SubmissionAdmission for DenyAdmission {
        fn acquire(&self) -> Result<Box<dyn SubmissionAdmissionGuard + '_>, WorkbenchError> {
            Err(WorkbenchError::Unavailable("phone is not admitted".into()))
        }
    }

    fn fake_model() -> AgentModel {
        AgentModel {
            provider: ProviderKind::Fake,
            id: "fake-model".into(),
            display_name: "Fake model".into(),
            description: "Scripted test provider".into(),
            reasoning_efforts: vec!["standard".into()],
            default_reasoning_effort: "standard".into(),
            image_input: InputSupport::Supported,
            resolved_id: None,
        }
    }

    #[test]
    fn phone_thread_splits_escaped_messages_at_real_ordinals_in_both_directions() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut page = app.latest_message_page(&fixture.conversation_id).unwrap();
        let mut row = page.messages.remove(0);
        // Raw bodies fit together. Quoting and the UTF-8 encoding put the pair over budget.
        row.body = "é\"".repeat(550_000);
        page.after = 6;
        page.messages = [9_i64, 31]
            .map(|ordinal| {
                let mut message = row.clone();
                message.id = ordinal.to_string();
                message.ordinal = ordinal;
                message
            })
            .into();
        let data = json!({"title": "Review", "messages": []});
        let latest = super::fit_thread(data.clone(), page.clone(), true).unwrap();
        let first = super::fit_thread(data.clone(), page.clone(), false).unwrap();
        assert_eq!(first["after"], 6);
        assert_eq!(first["next_after"], 9);
        assert_eq!(first["has_more"], true);
        assert_eq!(first["messages"].as_array().unwrap().len(), 1);
        assert_eq!(first["messages"][0]["ordinal"], 9);
        assert_eq!(first["messages"][0]["text"], row.body);
        assert_eq!(latest["after"], first["next_after"]);
        assert_eq!(latest["next_after"], 31);
        assert_eq!(latest["has_more"], false);
        assert_eq!(latest["messages"].as_array().unwrap().len(), 1);
        assert_eq!(latest["messages"][0]["ordinal"], 31);
        page.after = 9;
        page.messages.remove(0);
        assert_eq!(super::fit_thread(data, page, false).unwrap(), latest);
    }

    #[test]
    fn phone_thread_counts_the_envelope_and_refuses_an_indivisible_message() {
        use crate::phone_access::{success_response, transport::MAX_RESPONSE_BYTES};
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut page = app.latest_message_page(&fixture.conversation_id).unwrap();
        let data = json!({"title": "Review", "messages": []});
        page.messages[0].body.clear();
        let empty = super::fit_thread(data.clone(), page.clone(), true).unwrap();
        let overhead = success_response(empty).len();
        page.messages[0].body = "x".repeat(MAX_RESPONSE_BYTES - overhead);
        let exact = super::fit_thread(data.clone(), page.clone(), true).unwrap();
        assert_eq!(success_response(exact).len(), MAX_RESPONSE_BYTES);
        page.messages[0].body.push('x');
        assert!(matches!(
            super::fit_thread(data, page, true),
            Err(WorkbenchError::Limit(_))
        ));
        let failure = success_response(json!({"source": "x".repeat(MAX_RESPONSE_BYTES)}));
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&failure).unwrap(),
            json!({"ok": false, "error": "limit reached"})
        );
    }

    #[test]
    fn phone_thread_reports_terminal_outcomes_without_provider_diagnostics() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let db = fixture.database();
        let private_error = "a provider diagnostic containing private machine details";
        for (status, phase) in [
            ("Completed", None),
            ("Interrupted", Some("interrupted")),
            ("Stopped", Some("stopped")),
            ("Failed", Some("failed")),
        ] {
            db.execute(
                "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status',?2,'$.error',?3) WHERE id=?1",
                rusqlite::params![fixture.run_id, status, private_error],
            )
            .unwrap();
            let payload = super::thread(&app, &fixture.specification_id, &fixture.conversation_id, None)
                .unwrap();
            assert_eq!(payload["status"], "open");
            assert_eq!(payload["agent_activity"]["phase"].as_str(), phase);
            assert!(!payload.to_string().contains(private_error));
        }
        app.dismiss_run_failure(&fixture.run_id).unwrap();
        let dismissed = super::thread(&app, &fixture.specification_id, &fixture.conversation_id, None)
            .unwrap();
        assert!(dismissed["agent_activity"].is_null());
    }

    #[test]
    fn phone_thread_prefers_current_questions_then_falls_back_to_older_async_questions() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let base_run = app.agent_run(&fixture.run_id).unwrap();
        let current_run = fixture.turn(&app, &base_run.context_id, "Explain");
        let db = fixture.database();

        let question = |request_id: &str, is_async_message: bool| AgentQuestionRequest {
            request_id: request_id.into(),
            questions: vec![AgentQuestion {
                id: "scope".into(),
                header: "Scope".into(),
                question: format!("Which scope belongs to {request_id}?"),
                options: vec![AgentQuestionOption {
                    label: "This discussion".into(),
                    description: "Keep the answer in this discussion.".into(),
                }],
                is_secret: false,
                is_other: false,
            }],
            is_blocking: !is_async_message,
            is_async_message,
            approval: None,
        };
        let insert = |run_id: &str, request: AgentQuestionRequest| {
            db.execute(
                "INSERT INTO agent_question_drafts(run_id,request_id,request,answers) VALUES(?1,?2,?3,?4)",
                rusqlite::params![
                    run_id,
                    request.request_id.clone(),
                    serde_json::to_string(&request).unwrap(),
                    "[]"
                ],
            )
            .unwrap();
        };
        insert(&fixture.run_id, question("older-async", true));
        insert(&current_run.run_id, question("current-turn", false));

        let current = super::thread(
            &app,
            &fixture.specification_id,
            &fixture.conversation_id,
            None,
        )
        .unwrap();
        assert_eq!(current["question"]["run_id"], current_run.run_id);
        assert_eq!(current["question"]["request_id"], "current-turn");

        db.execute(
            "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','Completed') WHERE id=?1",
            [&current_run.run_id],
        )
        .unwrap();
        let fallback = super::thread(
            &app,
            &fixture.specification_id,
            &fixture.conversation_id,
            None,
        )
        .unwrap();
        assert_eq!(fallback["question"]["run_id"], fixture.run_id);
        assert_eq!(fallback["question"]["request_id"], "older-async");
    }

    #[test]
    fn phone_question_wire_contains_only_ordinary_portable_fields() {
        let draft = AgentQuestionDraft {
            run_id: "run-1".into(),
            request: AgentQuestionRequest {
                request_id: "request-1".into(),
                questions: vec![AgentQuestion {
                    id: "scope".into(),
                    header: "Scope".into(),
                    question: "Which scope should I use?".into(),
                    options: vec![AgentQuestionOption {
                        label: "This specification".into(),
                        description: "Keep the answer local.".into(),
                    }],
                    is_secret: false,
                    is_other: true,
                }],
                is_blocking: true,
                is_async_message: false,
                approval: None,
            },
            revision: 4,
            answers: Vec::new(),
            submitted: false,
            is_live: true,
            delivery: None,
            answer_message_id: None,
            continuation_pending: false,
        };
        assert!(super::ordinary_pending_question(&draft));
        let wire = super::phone_question(&draft);
        assert_eq!(wire["run_id"], "run-1");
        assert_eq!(wire["request_id"], "request-1");
        assert_eq!(wire["revision"], 4);
        assert_eq!(wire["questions"][0]["question"], "Which scope should I use?");
        assert_eq!(wire["questions"][0]["options"][0]["label"], "This specification");
        assert!(wire["questions"][0]["is_secret"].is_null());
        assert!(wire["questions"][0]["approval"].is_null());
    }

    #[test]
    fn phone_question_wire_omits_approval_and_secret_requests() {
        let mut request = AgentQuestionRequest {
            request_id: "request-1".into(),
            questions: vec![AgentQuestion {
                id: "question".into(),
                header: String::new(),
                question: "Question".into(),
                options: Vec::new(),
                is_secret: false,
                is_other: true,
            }],
            is_blocking: true,
            is_async_message: false,
            approval: None,
        };
        let mut draft = AgentQuestionDraft {
            run_id: "run-1".into(),
            request: request.clone(),
            revision: 0,
            answers: Vec::new(),
            submitted: false,
            is_live: true,
            delivery: None,
            answer_message_id: None,
            continuation_pending: false,
        };
        request.approval = Some(crate::agent::AgentApprovalRequest {
            kind: crate::agent::AgentApprovalKind::Command,
            command: Some("tool".into()),
            tool: None,
            input: None,
            cwd: None,
            paths: Vec::new(),
            network_host: None,
            reason: None,
        });
        draft.request = request;
        assert!(!super::ordinary_pending_question(&draft));
        draft.request.approval = None;
        draft.request.questions[0].is_secret = true;
        assert!(!super::ordinary_pending_question(&draft));
        draft.request.questions[0].is_secret = false;
        draft.request.questions[0].question.push('\u{202e}');
        assert!(!super::ordinary_pending_question(&draft));
    }

    #[test]
    fn request_ids_must_be_lowercase_canonical_uuids() {
        assert!(require_uuid("00000000-0000-0000-0000-000000000000").is_ok());
        assert!(require_uuid("00000000-0000-0000-0000-00000000000A").is_err());
        assert!(require_uuid("00000000000000000000000000000000").is_err());
    }

    #[test]
    fn paths_reject_absolute_and_windows_forms() {
        assert!(require_path("requirements.md").is_ok());
        assert!(require_path("nested/secret.txt").is_ok());
        assert!(require_path("مواصفات/متطلبات.md").is_ok());
        assert!(require_path("C:/secret.txt").is_err());
        assert!(require_path("C:\\secret.txt").is_err());
        assert!(require_path("/secret.txt").is_err());
        assert!(require_path("../secret.txt").is_err());
        assert!(require_path("requirements\u{202E}.md").is_err());
    }

    #[test]
    fn ids_reject_punctuation_and_oversized_values() {
        assert!(require_id("spec-1", "specification").is_ok());
        assert!(require_id("spec/1", "specification").is_err());
        assert!(require_id("spec\u{202E}1", "specification").is_err());
        assert!(require_id(&"a".repeat(129), "specification").is_err());
    }

    #[test]
    fn page_cursors_are_optional_or_nonnegative() {
        assert_eq!(require_cursor(None).unwrap(), None);
        assert_eq!(require_cursor(Some(0)).unwrap(), Some(0));
        assert!(require_cursor(Some(-1)).is_err());
    }

    #[test]
    fn phone_question_request_ids_allow_provider_identities_but_reject_display_controls() {
        assert!(require_question_request_id("async:question-1").is_ok());
        assert!(require_question_request_id("0").is_ok());
        assert!(require_question_request_id("question\u{202e}1").is_err());
        assert!(require_question_request_id(&"a".repeat(4097)).is_err());
    }

    #[test]
    fn phone_question_answers_are_bounded_and_keep_controls_out_of_the_wire() {
        let valid = [AgentAnswer {
            question_id: "question".into(),
            answers: vec!["A clear answer".into()],
        }];
        assert!(validate_phone_answers(&valid).is_ok());
        assert!(validate_phone_answers(&[]).is_err());
        assert!(validate_phone_answers(&[AgentAnswer {
            question_id: "question".into(),
            answers: vec!["x\u{0000}".into()],
        }])
        .is_err());
        assert!(validate_phone_answers(&[AgentAnswer {
            question_id: "question".into(),
            answers: vec!["x".repeat(16 * 1024 + 1)],
        }])
        .is_err());
        assert!(validate_phone_answers(&[
            AgentAnswer {
                question_id: "one".into(),
                answers: vec!["x".repeat(16 * 1024)],
            },
            AgentAnswer {
                question_id: "two".into(),
                answers: vec!["x".repeat(16 * 1024 + 1)],
            },
        ])
        .is_err());
    }

    #[test]
    fn phone_question_answers_recheck_admission_before_committing() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        app.save_provider_program(
            ProviderKind::Codex,
            crate::agent::ProviderProgram {
                enabled: true,
                executable_path: Some(crate::test_support::absolute(
                    "/missing/peer-spec-fake-provider-codex",
                )),
            },
        )
        .unwrap();
        app.configure_agent(InlineChatDefaults {
            model: ModelRef {
                provider: ProviderKind::Fake,
                model_id: "fake-model".into(),
            },
            reasoning_effort: "standard".into(),
        })
        .unwrap();
        let trigger = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        let run = app
            .begin_agent_action(
                &fixture.conversation_id,
                &uuid::Uuid::new_v4().to_string(),
                app.read_conversation(&fixture.conversation_id)
                    .unwrap()
                    .message_version,
                &trigger.id,
                AgentActionIntent::RequestEdit,
                None,
            )
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let waiting = loop {
            let current = app.agent_run(&run.run_id).unwrap();
            if current.status == AgentRunStatus::WaitingForAnswers {
                break current;
            }
            assert!(std::time::Instant::now() < deadline, "run did not ask: {current:?}");
            std::thread::sleep(Duration::from_millis(5));
        };
        let request = waiting.question_request.clone().unwrap();
        let draft = app
            .read_agent_question_draft(&run.run_id, &request.request_id)
            .unwrap();
        let result = super::answer_question(
            &app,
            &fixture.specification_id,
            &fixture.conversation_id,
            &run.run_id,
            &request.request_id,
            draft.revision,
            vec![AgentAnswer {
                question_id: request.questions[0].id.clone(),
                answers: vec!["answer".into()],
            }],
            Some(&DenyAdmission),
        );
        assert!(matches!(
            result,
            Err(WorkbenchError::Unavailable(message)) if message == "phone is not admitted"
        ));
        let draft = app
            .read_agent_question_draft(&run.run_id, &request.request_id)
            .unwrap();
        assert_eq!(draft.revision, 0);
        assert!(draft.answers.is_empty());
        assert!(!draft.submitted);
    }

    #[test]
    fn messages_preserve_multilingual_text_code_and_allowed_line_controls() {
        assert!(!has_unsupported_message_control(
            "Привет بالعربية\n\r\tfn main() { println!(\"ok\"); }"
        ));
        assert!(has_unsupported_message_control("safe\u{0000}text"));
        assert!(has_unsupported_message_control("safe\u{001B}[31mtext"));
        assert!(has_unsupported_message_control("safe\u{2028}text"));
        assert!(has_unsupported_message_control("safe\u{202E}text"));
    }

    #[test]
    fn phone_digest_binds_target_mode_and_text() {
        let first = phone_content_digest("spec", None, &SendMode::Explain, "same", None, None, None);
        assert_ne!(
            first,
            phone_content_digest("other", None, &SendMode::Explain, "same", None, None, None)
        );
        assert_ne!(
            first,
            phone_content_digest("spec", None, &SendMode::Refine, "same", None, None, None)
        );
        assert_ne!(
            first,
            phone_content_digest("spec", Some("thread"), &SendMode::Explain, "same", None, None, None)
        );
        assert_ne!(
            first,
            phone_content_digest("spec", None, &SendMode::Explain, "changed", None, None, None)
        );
        let explicit = super::PhoneChoice {
            provider: "fake".into(),
            model_id: "fake-model".into(),
            effort: "standard".into(),
        };
        let chosen =
            phone_content_digest("spec", None, &SendMode::Explain, "same", Some(&explicit), None, None);
        assert_ne!(first, chosen);
        assert_eq!(
            first,
            phone_content_digest("spec", None, &SendMode::Explain, "same", None, None, None)
        );
        let with_document = phone_content_digest(
            "spec",
            None,
            &SendMode::Explain,
            "same",
            None,
            Some("README.md"),
            None,
        );
        assert_ne!(first, with_document);
        assert_eq!(
            with_document,
            phone_content_digest(
                "spec",
                None,
                &SendMode::Explain,
                "same",
                None,
                Some("README.md"),
                None,
            )
        );
        assert_ne!(
            with_document,
            phone_content_digest(
                "spec",
                None,
                &SendMode::Explain,
                "same",
                None,
                Some("other.md"),
                None,
            )
        );
        let mut different_effort = explicit.clone();
        different_effort.effort = "high".into();
        assert_ne!(
            chosen,
            phone_content_digest(
                "spec",
                None,
                &SendMode::Explain,
                "same",
                Some(&different_effort),
                None,
                None,
            )
        );
    }

    #[test]
    fn phone_choice_rejects_control_text_and_unknown_provider() {
        let valid = super::PhoneChoice {
            provider: "fake".into(),
            model_id: "fake-model".into(),
            effort: "standard".into(),
        };
        assert!(valid.defaults().is_ok());
        for model_id in ["", " ", "fake\nmodel", "fake\u{202E}model"] {
            let mut choice = valid.clone();
            choice.model_id = model_id.into();
            assert!(matches!(
                choice.defaults(),
                Err(WorkbenchError::InvalidInput(_))
            ));
        }
        for effort in ["", "\t", "stan\u{2028}dard", "stan\u{0000}dard"] {
            let mut choice = valid.clone();
            choice.effort = effort.into();
            assert!(matches!(
                choice.defaults(),
                Err(WorkbenchError::InvalidInput(_))
            ));
        }
        let mut unknown = valid;
        unknown.provider = "other".into();
        assert!(matches!(
            unknown.defaults(),
            Err(WorkbenchError::InvalidInput(_))
        ));
    }

    #[test]
    fn phone_draft_identity_is_a_stable_domain_separated_uuid() {
        let request_id = "00000000-0000-0000-0000-000000000001";
        let draft_id = phone_draft_id(request_id);
        assert_eq!(draft_id, phone_draft_id(request_id));
        assert_ne!(draft_id, request_id);
        assert!(uuid::Uuid::parse_str(&draft_id).is_ok());
    }

    #[test]
    fn phone_send_dispatches_and_records_uuid_draft_and_digest() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        app.configure_agent(InlineChatDefaults {
            model: ModelRef {
                provider: ProviderKind::Fake,
                model_id: "fake-model".into(),
            },
            reasoning_effort: "standard".into(),
        })
        .unwrap();
        let request_id = uuid::Uuid::new_v4().to_string();
        let request = json!({
            "op": "send",
            "spec": fixture.specification_id.clone(),
            "id": null,
            "request_id": request_id.clone(),
            "text": "Explain this specification from the phone.",
            "mode": "explain",
            "document_path": "README.md"
        });
        let first = super::dispatch(&app, request.clone()).unwrap();
        let conversation_id = first["id"].as_str().unwrap().to_owned();
        assert!(uuid::Uuid::parse_str(&conversation_id).is_ok());
        let message = app
            .list_messages(&conversation_id, 0)
            .unwrap()
            .into_iter()
            .find(|message| message.body == "Explain this specification from the phone.")
            .expect("phone message");
        assert_eq!(message.viewer_contexts.len(), 1);
        assert_eq!(message.viewer_contexts[0].label, "README.md");
        assert_eq!(message.viewer_contexts[0].relative_path, "README.md");
        assert!(!message.body.contains("About "));

        // A retry returns the durable receipt without posting a second message.
        assert_eq!(super::dispatch(&app, request.clone()).unwrap(), first);
        app.stop_all_agents().unwrap();
        assert!(
            app.wait_for_agents_to_stop(Duration::from_secs(10))
                .unwrap()
        );
        std::fs::rename(
            fixture.root.join("spec/README.md"),
            fixture.root.join("spec/README.moved.md"),
        )
        .unwrap();
        assert_eq!(
            super::dispatch(&app, request).unwrap(),
            first,
            "a receipt replay does not reread a moved document"
        );
        let (digest, receipt) = app
            .submission_receipt_and_digest(&request_id)
            .unwrap()
            .unwrap();
        assert_eq!(receipt.draft_id, phone_draft_id(&request_id));
        assert!(digest.starts_with("phone:"));
        assert!(digest.len() <= 128);
    }

    #[test]
    fn phone_retained_ids_do_not_grant_access_to_a_closed_project() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let db = fixture.database();
        let spec = &fixture.specification_id;
        let discussion = &fixture.conversation_id;
        let thread = json!({"op":"thread", "spec":spec, "id":discussion});
        assert!(super::dispatch(&app, thread.clone()).is_ok());

        db.execute(
            "INSERT INTO projects(id,identity,path,label,roots,ordinal,trust,opened)
             VALUES('closed','closed',?1,'Closed','[]',0,'Untrusted',0)",
            [fixture.root.to_str().unwrap()],
        )
        .unwrap();
        db.execute("UPDATE specifications SET project_id='closed' WHERE id=?1", [spec])
            .unwrap();
        let request_id = uuid::Uuid::new_v4().to_string();
        for request in [
            thread.clone(),
            json!({"op":"discussions", "spec":spec}),
            json!({"op":"files", "spec":spec}),
            json!({"op":"document", "spec":spec, "path":"README.md"}),
            json!({"op":"composer_options", "spec":spec, "id":discussion}),
            json!({"op":"send", "spec":spec, "id":discussion, "request_id":request_id,
                   "text":"Keep this local.", "mode":"chat"}),
        ] {
            assert!(matches!(
                super::dispatch(&app, request),
                Err(WorkbenchError::Unavailable(_))
            ));
        }
        assert!(app.submission_receipt(&request_id).unwrap().is_none());
        db.execute("UPDATE projects SET opened=1 WHERE id='closed'", []).unwrap();
        assert!(super::dispatch(&app, thread).is_ok());
    }

    #[test]
    fn phone_chat_posts_once_without_an_agent_and_keeps_the_phone_fence() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let request_id = uuid::Uuid::new_v4().to_string();
        let request = json!({
            "op": "send",
            "spec": fixture.specification_id,
            "id": null,
            "request_id": request_id,
            "text": "A note from the phone.",
            "mode": "chat",
        });
        assert!(matches!(
            super::dispatch_with_admission(&app, request.clone(), &Cancellation::new(), Some(&DenyAdmission)),
            Err(WorkbenchError::Unavailable(message)) if message == "phone is not admitted"
        ));
        assert!(app.submission_receipt(&request_id).unwrap().is_none());

        let posted = super::dispatch(&app, request.clone()).unwrap();
        let thread = posted["id"].as_str().unwrap();
        let commands_allowed = |op: &str, id: Option<&str>| {
            let payload = super::dispatch(
                &app,
                json!({"op":op, "spec":fixture.specification_id, "id":id}),
            ).unwrap();
            payload["commands_allowed"].as_bool().unwrap()
        };
        assert!(!commands_allowed("composer_options", None));
        assert!(!commands_allowed("composer_options", Some(thread)));
        assert!(!commands_allowed("thread", Some(thread)));
        assert_eq!(super::dispatch(&app, request.clone()).unwrap(), posted);
        assert_eq!(app.list_messages(thread, 0).unwrap().len(), 1);
        assert!(app.list_agent_runs(thread).unwrap().is_empty());
        assert!(matches!(
            app.submission_receipt(&request_id).unwrap().unwrap().action,
            crate::agent::submission::SubmitAction::None
        ));

        let mut follow_up = request;
        follow_up["id"] = json!(thread);
        follow_up["request_id"] = json!(uuid::Uuid::new_v4().to_string());
        follow_up["text"] = json!("A follow-up without an agent.");
        {
            let state = app.writer().unwrap();
            crate::conversations::preferences::allow_commands(&state.store.connection, thread).unwrap();
        }
        assert!(commands_allowed("composer_options", Some(thread)));
        assert!(commands_allowed("thread", Some(thread)));
        assert!(!commands_allowed("composer_options", None));
        let mut with_agent = follow_up.clone();
        with_agent["mode"] = json!("explain");
        assert!(matches!(
            super::dispatch(&app, with_agent.clone()),
            Err(WorkbenchError::Conflict(message)) if message.contains("command auto-approval")
        ));
        assert_eq!(super::dispatch(&app, follow_up.clone()).unwrap(), posted);
        assert!(matches!(
            super::dispatch(&app, with_agent),
            Err(WorkbenchError::InvalidInput(message)) if message.contains("Submission reused with different content")
        ));
        assert_eq!(app.list_messages(thread, 0).unwrap().len(), 2);
        assert!(app.list_agent_runs(thread).unwrap().is_empty());

        follow_up["request_id"] = json!(uuid::Uuid::new_v4().to_string());
        let other_path = fixture.root.join("other");
        std::fs::create_dir(&other_path).unwrap();
        std::fs::write(other_path.join("README.md"), "# Another specification\n").unwrap();
        let other = app.open_specification(other_path.to_str().unwrap()).unwrap();
        let mut out_of_scope = follow_up.clone();
        out_of_scope["spec"] = json!(other.id);
        assert!(matches!(super::dispatch(&app, out_of_scope), Err(WorkbenchError::Unavailable(_))));
        follow_up["choice"] = json!({"provider": "fake", "model_id": "fake-model", "effort": "standard"});
        assert!(matches!(super::dispatch(&app, follow_up), Err(WorkbenchError::InvalidInput(_))));
        assert_eq!(app.list_messages(thread, 0).unwrap().len(), 2);
    }

    #[test]
    fn explicit_phone_choice_changes_only_the_target_chat_and_replays_after_retirement() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let model = InlineChatDefaults {
            model: ModelRef {
                provider: ProviderKind::Fake,
                model_id: "fake-model".into(),
            },
            reasoning_effort: "standard".into(),
        };
        app.configure_agent(model.clone()).unwrap();
        app.record_test_models(vec![fake_model()]);
        let send = |id: Option<&str>, request_id: &str, choice: Option<serde_json::Value>| {
            super::dispatch(
                &app,
                json!({
                    "op": "send",
                    "spec": fixture.specification_id,
                    "id": id,
                    "request_id": request_id,
                    "text": "Explain the current specification.",
                    "mode": "explain",
                    "choice": choice,
                }),
            )
        };
        let first_request = uuid::Uuid::new_v4().to_string();
        let first_id = send(None, &first_request, None).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let second_request = uuid::Uuid::new_v4().to_string();
        let second_id = send(None, &second_request, None).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        app.stop_all_agents().unwrap();
        assert!(
            app.wait_for_agents_to_stop(Duration::from_secs(10))
                .unwrap()
        );

        // Both chats deliberately have no stored choice. A phone choice must update only one.
        for request_id in [&first_request, &second_request] {
            let draft_id = phone_draft_id(request_id);
            let mut preferences = app.read_draft(&draft_id).unwrap().composer_preferences;
            preferences.model = None;
            app.save_composer_preferences(&draft_id, preferences)
                .unwrap();
        }
        let choice = json!({ "provider": "fake", "model_id": "fake-model", "effort": "standard" });
        let denied_request = uuid::Uuid::new_v4().to_string();
        let cancellation = Cancellation::new();
        assert!(matches!(
            super::dispatch_with_admission(
                &app,
                json!({
                    "op": "send",
                    "spec": fixture.specification_id,
                    "id": first_id,
                    "request_id": denied_request,
                    "text": "Admission was revoked.",
                    "mode": "explain",
                    "choice": choice,
                }),
                &cancellation,
                Some(&DenyAdmission),
            ),
            Err(WorkbenchError::Unavailable(_))
        ));
        {
            let state = app.writer().unwrap();
            let first = crate::conversations::preferences::for_conversation(
                &state.store.connection,
                &first_id,
            )
            .unwrap();
            assert_eq!(first.model, None);
        }
        assert!(app.submission_receipt(&denied_request).unwrap().is_none());
        let chosen_request = uuid::Uuid::new_v4().to_string();
        let chosen = send(Some(&first_id), &chosen_request, Some(choice.clone())).unwrap();
        assert_eq!(chosen["id"], first_id);
        {
            let state = app.writer().unwrap();
            let first = crate::conversations::preferences::for_conversation(
                &state.store.connection,
                &first_id,
            )
            .unwrap();
            let second = crate::conversations::preferences::for_conversation(
                &state.store.connection,
                &second_id,
            )
            .unwrap();
            assert_eq!(first.model, Some(model.clone()));
            assert_eq!(second.model, None);
        }
        assert_eq!(
            crate::preferences::inline_chat_defaults_at(app.core.directory()).unwrap(),
            None
        );
        assert_eq!(
            crate::agent::saved_default_model(&app.writer().unwrap().store).unwrap(),
            Some(model)
        );

        let other_dir = fixture.root.join("other-specification");
        std::fs::create_dir_all(&other_dir).unwrap();
        std::fs::write(other_dir.join("README.md"), "# Another specification\n").unwrap();
        std::fs::write(other_dir.join("rules.yaml"), "enabled: false\n").unwrap();
        let other_spec = app.open_specification(other_dir.to_str().unwrap()).unwrap();
        let wrong_owner_request = uuid::Uuid::new_v4().to_string();
        assert!(matches!(
            super::dispatch(
                &app,
                json!({
                    "op": "send",
                    "spec": other_spec.id,
                    "id": first_id,
                    "request_id": wrong_owner_request,
                    "text": "Wrong specification.",
                    "mode": "explain",
                    "choice": { "provider": "fake", "model_id": "fake-model", "effort": "standard" },
                })
            ),
            Err(WorkbenchError::Unavailable(_))
        ));
        assert!(
            app.submission_receipt(&wrong_owner_request)
                .unwrap()
                .is_none()
        );
        assert!(
            app.read_draft(&phone_draft_id(&wrong_owner_request))
                .is_err()
        );

        // Retry identity includes the explicit choice, but replay never needs a current catalog.
        app.record_test_models(Vec::new());
        assert_eq!(
            send(Some(&first_id), &chosen_request, Some(choice)).unwrap(),
            chosen
        );
        let changed_choice =
            json!({ "provider": "fake", "model_id": "retired", "effort": "standard" });
        assert!(matches!(
            send(Some(&first_id), &chosen_request, Some(changed_choice)),
            Err(WorkbenchError::InvalidInput(_))
        ));
        app.stop_all_agents().unwrap();
        assert!(
            app.wait_for_agents_to_stop(Duration::from_secs(10))
                .unwrap()
        );
    }

    #[test]
    fn phone_rejects_choices_outside_the_computer_picker_without_saving_a_draft() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        app.configure_agent(InlineChatDefaults {
            model: ModelRef {
                provider: ProviderKind::Fake,
                model_id: "fake-model".into(),
            },
            reasoning_effort: "standard".into(),
        })
        .unwrap();
        app.record_test_models(vec![fake_model()]);
        let request_id = uuid::Uuid::new_v4().to_string();
        let request = json!({
            "op": "send",
            "spec": fixture.specification_id,
            "id": null,
            "request_id": request_id,
            "text": "Explain this specification.",
            "mode": "explain",
            "choice": { "provider": "fake", "model_id": "fake-model", "effort": "high" },
        });
        assert!(matches!(
            super::dispatch(&app, request),
            Err(WorkbenchError::Unavailable(_))
        ));
        assert!(app.read_draft(&phone_draft_id(&request_id)).is_err());
        assert!(app.submission_receipt(&request_id).unwrap().is_none());

        let real = app
            .discovered_models()
            .into_iter()
            .find(|model| model.provider == ProviderKind::Fake && model.id == "fake-model")
            .unwrap();
        let mut other = real.clone();
        other.id = "other-model".into();
        app.record_test_models(vec![real, other]);
        app.toggle_model_visibility(
            ModelRef {
                provider: ProviderKind::Fake,
                model_id: "fake-model".into(),
            },
            None,
            false,
        )
        .unwrap();
        let hidden_request_id = uuid::Uuid::new_v4().to_string();
        let hidden_request = json!({
            "op": "send",
            "spec": fixture.specification_id,
            "id": null,
            "request_id": hidden_request_id,
            "text": "Explain this specification.",
            "mode": "explain",
            "choice": { "provider": "fake", "model_id": "fake-model", "effort": "standard" },
        });
        assert!(matches!(
            super::dispatch(&app, hidden_request),
            Err(WorkbenchError::Unavailable(_))
        ));
        assert!(
            app.submission_receipt(&hidden_request_id)
                .unwrap()
                .is_none()
        );
        assert!(app.read_draft(&phone_draft_id(&hidden_request_id)).is_err());
    }

    #[test]
    fn phone_send_admission_fence_rejects_before_recording_a_receipt() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        app.configure_agent(InlineChatDefaults {
            model: ModelRef {
                provider: ProviderKind::Fake,
                model_id: "fake-model".into(),
            },
            reasoning_effort: "standard".into(),
        })
        .unwrap();
        let request_id = uuid::Uuid::new_v4().to_string();
        let request = json!({
            "op": "send",
            "spec": fixture.specification_id.clone(),
            "id": null,
            "request_id": request_id.clone(),
            "text": "This request must be fenced before admission.",
            "mode": "explain"
        });
        let deny = DenyAdmission;
        let cancellation = Cancellation::new();
        let error =
            super::dispatch_with_admission(&app, request, &cancellation, Some(&deny)).unwrap_err();
        assert!(
            matches!(error, WorkbenchError::Unavailable(message) if message == "phone is not admitted")
        );
        assert!(
            app.submission_receipt_and_digest(&request_id)
                .unwrap()
                .is_none()
        );
        assert!(app.read_draft(&phone_draft_id(&request_id)).is_err());
        app.stop_all_agents().unwrap();
        assert!(
            app.wait_for_agents_to_stop(Duration::from_secs(10))
                .unwrap()
        );
    }

    #[test]
    fn phone_send_preserves_richer_desktop_drafts() {
        let mut draft = Draft {
            composer_preferences: ComposerPreferences::default(),
            scope: DiscussionScope::Global,
            visibility: DiscussionVisibility::Everyone,
            id: "draft".into(),
            specification_id: Some("spec".into()),
            project_id: None,
            conversation_id: None,
            revision: 1,
            title: String::new(),
            body: String::new(),
            attachments: Vec::new(),
            excerpt_replies: Vec::new(),
            viewer_contexts: Vec::new(),
            side_chat_parent: None,
        };
        assert!(!draft_has_unsubmitted_content(&draft, None, "phone body"));
        draft.title = "desktop title".into();
        assert!(draft_has_unsubmitted_content(&draft, None, "phone body"));
        draft.title.clear();
        draft.body = "desktop body".into();
        assert!(draft_has_unsubmitted_content(&draft, None, "phone body"));
        draft.body = "phone body".into();
        assert!(!draft_has_unsubmitted_content(&draft, None, "phone body"));
        draft
            .excerpt_replies
            .push(crate::conversations::ExcerptReply {
                source_message_id: "message".into(),
                excerpt: "quoted".into(),
                note: String::new(),
                source_withdrawn: false,
            });
        assert!(draft_has_unsubmitted_content(&draft, None, "phone body"));
        draft.excerpt_replies.clear();
        draft
            .viewer_contexts
            .push(crate::plugins::ViewerContextLabel {
                label: "selection".into(),
                relative_path: "README.md".into(),
            });
        assert!(draft_has_unsubmitted_content(&draft, None, "phone body"));
    }

    #[test]
    fn reply_conversation_title_is_not_treated_as_unsubmitted_draft_content() {
        let draft = Draft {
            composer_preferences: ComposerPreferences::default(),
            scope: DiscussionScope::Global,
            visibility: DiscussionVisibility::Everyone,
            id: "draft".into(),
            specification_id: Some("spec".into()),
            project_id: None,
            conversation_id: Some("thread".into()),
            revision: 1,
            title: "conversation title".into(),
            body: String::new(),
            attachments: Vec::new(),
            excerpt_replies: Vec::new(),
            viewer_contexts: Vec::new(),
            side_chat_parent: None,
        };
        assert!(!draft_has_unsubmitted_content(
            &draft,
            Some("conversation title"),
            "phone body"
        ));
        assert!(draft_has_unsubmitted_content(
            &draft,
            Some("renamed on desktop"),
            "phone body"
        ));
    }
}
