//! Durable clarification metadata, versioned drafts and explicit answer admission.
//! Provider delivery remains in the run worker; saving or reading input never starts that worker.
use super::AgentAnswerDelivery;
use super::{
    AgentAnswer, AgentQuestionDraft, AgentQuestionRequest, AgentRun, ApprovalMode, approvals,
    persistence, runner,
};
use crate::{Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashSet;

#[cfg(test)]
mod tests;

pub(crate) const SCHEMA: &str = "
CREATE TABLE agent_question_drafts (
        ordinal INTEGER PRIMARY KEY AUTOINCREMENT,
        run_id TEXT NOT NULL REFERENCES agent_runs(id), request_id TEXT NOT NULL,
        request TEXT NOT NULL, revision INTEGER NOT NULL DEFAULT 0 CHECK(revision>=0),
        answers TEXT NOT NULL, resolved INTEGER NOT NULL DEFAULT 0 CHECK(resolved IN (0,1)),
        UNIQUE(run_id,request_id));
-- A run's clarification requests, drafts and answers are part of the state RunChanged notices
-- announce, so their committed changes advance the run's version as snapshot writes do.
CREATE TRIGGER agent_question_recorded AFTER INSERT ON agent_question_drafts BEGIN
        UPDATE agent_runs SET version=version+1 WHERE id=NEW.run_id;
END;
CREATE TRIGGER agent_question_changed AFTER UPDATE ON agent_question_drafts BEGIN
        UPDATE agent_runs SET version=version+1 WHERE id=NEW.run_id;
END;
CREATE TRIGGER agent_answer_admitted AFTER INSERT ON agent_answers BEGIN
        UPDATE agent_runs SET version=version+1 WHERE id=NEW.run_id;
END;
CREATE TRIGGER agent_answer_delivery AFTER UPDATE OF delivery ON agent_answers BEGIN
        UPDATE agent_runs SET version=version+1 WHERE id=NEW.run_id;
END;";

/// SQL condition, for an `agent_question_drafts` row aliased `d` whose run is aliased `r`, that the
/// request waits for the person's answer: it is live and nothing was submitted for it, which is
/// [`AgentQuestionDraft::is_live`] `&& !submitted` as [`load`] derives them. Liveness also needs the
/// run in progress, so callers add [`ACTIVE_RUN`](super::ACTIVE_RUN) for `r`.
pub(crate) const AWAITING_ANSWER: &str = "d.resolved=0 AND NOT EXISTS(SELECT 1 FROM agent_answers a WHERE a.run_id=d.run_id AND a.request_id=d.request_id)";

/// Publishes metadata with the WaitingForAnswers snapshot in the caller's transaction.
pub(super) fn record(connection: &Connection, run: &AgentRun) -> Result<(), WorkbenchError> {
    let request = run.question_request.as_ref().ok_or_else(|| {
        WorkbenchError::InvalidInput("The run has no clarification request.".into())
    })?;
    validate_request(request)?;
    let count: i64 = connection.query_row(
        "SELECT COUNT(*) FROM agent_question_drafts WHERE run_id=?1",
        [&run.run_id],
        |r| r.get(0),
    )?;
    if count >= 100 {
        return Err(WorkbenchError::Limit(
            "A turn is limited to 100 clarification requests.".into(),
        ));
    }
    let answers =
        submitted_answers(connection, &run.run_id, &request.request_id)?.unwrap_or_default();
    validate_draft(request, &answers)?;
    connection.execute(
        "INSERT INTO agent_question_drafts(run_id,request_id,request,answers) VALUES(?1,?2,?3,?4)",
        params![
            run.run_id,
            request.request_id,
            serde_json::to_string(request)?,
            serde_json::to_string(&answers)?
        ],
    )?;
    Ok(())
}

pub(super) fn submitted_answers(
    connection: &Connection,
    run_id: &str,
    request_id: &str,
) -> Result<Option<Vec<AgentAnswer>>, WorkbenchError> {
    connection
        .query_row(
            "SELECT answers FROM agent_answers WHERE run_id=?1 AND request_id=?2",
            params![run_id, request_id],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .map(|value| serde_json::from_str(&value).map_err(Into::into))
        .transpose()
}

/// A rolled-back queued command cannot borrow a later retry's committed receipt.
pub(super) fn admitted_answers(
    connection: &Connection,
    run_id: &str,
    request_id: &str,
    admission_id: &str,
) -> Result<Option<Vec<AgentAnswer>>, WorkbenchError> {
    connection.query_row(
        "SELECT answers FROM agent_answers WHERE run_id=?1 AND request_id=?2 AND admission_id=?3",
        params![run_id, request_id, admission_id], |r| r.get::<_, String>(0),
    ).optional()?.map(|value| serde_json::from_str(&value).map_err(Into::into)).transpose()
}

fn load(
    connection: &Connection,
    run_id: &str,
    request_id: &str,
) -> Result<AgentQuestionDraft, WorkbenchError> {
    let row = connection.query_row("SELECT request,revision,answers,resolved FROM agent_question_drafts WHERE run_id=?1 AND request_id=?2",
        params![run_id,request_id], |r| Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?,r.get::<_,bool>(3)?))).optional()?
        .ok_or_else(|| WorkbenchError::Unavailable("This clarification draft is unavailable.".into()))?;
    let run = persistence::load(connection, run_id)?
        .ok_or_else(|| WorkbenchError::Unavailable("Agent run is unavailable.".into()))?;
    let receipt = connection
        .query_row(
            "SELECT delivery,message_id FROM agent_answers WHERE run_id=?1 AND request_id=?2",
            params![run_id, request_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
        )
        .optional()?;
    let delivery = receipt
        .as_ref()
        .map(|(value, _)| parse_delivery(value))
        .transpose()?;
    Ok(AgentQuestionDraft {
        run_id: run_id.into(),
        request: serde_json::from_str(&row.0)?,
        revision: row.1,
        answers: serde_json::from_str(&row.2)?,
        submitted: submitted_answers(connection, run_id, request_id)?.is_some(),
        is_live: !row.3 && run.status.is_active(),
        delivery,
        answer_message_id: receipt.and_then(|(_, message_id)| message_id),
    })
}

fn validate_draft(
    request: &AgentQuestionRequest,
    answers: &[AgentAnswer],
) -> Result<(), WorkbenchError> {
    let mut ids = HashSet::new();
    if answers.len() > request.questions.len()
        || answers.iter().any(|answer| {
            !ids.insert(&answer.question_id)
                || !request.questions.iter().any(|q| q.id == answer.question_id)
                || answer.answers.len() > 8
                || answer.answers.iter().any(|text| text.len() > 64 * 1024)
        })
    {
        return Err(WorkbenchError::InvalidInput(
            "Answers must name this request's questions and stay within their text limits.".into(),
        ));
    }
    if answers
        .iter()
        .flat_map(|a| &a.answers)
        .map(String::len)
        .sum::<usize>()
        > 256 * 1024
    {
        return Err(WorkbenchError::Limit(
            "Clarification answers are limited to 256 KiB.".into(),
        ));
    }
    Ok(())
}

fn validate_request(request: &AgentQuestionRequest) -> Result<(), WorkbenchError> {
    let mut ids = HashSet::new();
    if request.request_id.is_empty()
        || request.request_id.len() > 4096
        || request.questions.is_empty()
        // Claude Code's question tool asks up to four at once; Codex's adapter admits three.
        || request.questions.len() > 4
        || request.questions.iter().any(|q| {
            let mut labels = HashSet::new();
            !ids.insert(&q.id)
                || q.id.is_empty()
                || q.id.len() > 1024
                || q.is_secret
                || q.question.trim().is_empty()
                || q.question.len() > 8192
                || q.header.len() > 256
                || q.options.len() > 8
                || q.options.iter().any(|o| {
                    o.label.trim().is_empty()
                        || !labels.insert(&o.label)
                        || o.label.len() > 1024
                        || o.description.len() > 8192
                })
        })
    {
        return Err(WorkbenchError::InvalidInput(
            "Clarification metadata is invalid or exceeds its bounds.".into(),
        ));
    }
    Ok(())
}

/// Validates against the durable request, independently of other pending questions.
pub(super) fn validate_answers(
    connection: &Connection,
    run: &AgentRun,
    request_id: &str,
    answers: &[AgentAnswer],
) -> Result<(), WorkbenchError> {
    let draft = load(connection, &run.run_id, request_id)?;
    if !draft.request.is_async_message && (!draft.is_live || !run.status.is_active()) {
        return Err(WorkbenchError::Conflict(
            "This clarification request has expired or belongs to another turn.".into(),
        ));
    }
    let request = &draft.request;
    validate_draft(request, answers)?;
    if answers.iter().any(|answer| {
        request
            .questions
            .iter()
            .find(|question| question.id == answer.question_id)
            .is_some_and(|question| {
                !question.is_other
                    && !question.options.is_empty()
                    && answer
                        .answers
                        .iter()
                        .any(|text| !question.options.iter().any(|option| option.label == *text))
            })
    }) {
        return Err(WorkbenchError::InvalidInput(
            "This question requires one of its offered answers.".into(),
        ));
    }
    if answers.len() != request.questions.len()
        || answers
            .iter()
            .any(|a| a.answers.is_empty() || a.answers.iter().any(|text| text.trim().is_empty()))
    {
        return Err(WorkbenchError::InvalidInput(
            "Explicit nonempty answers are required for every current question.".into(),
        ));
    }
    Ok(())
}

fn parse_delivery(value: &str) -> Result<AgentAnswerDelivery, WorkbenchError> {
    match value {
        "queued" => Ok(AgentAnswerDelivery::Queued),
        "delivered" => Ok(AgentAnswerDelivery::Delivered),
        "uncertain" => Ok(AgentAnswerDelivery::Uncertain),
        "posted" => Ok(AgentAnswerDelivery::Posted),
        _ => Err(WorkbenchError::RecoveryRequired(
            "Unknown question answer delivery state.".into(),
        )),
    }
}

/// Records provider acknowledgement separately from the durable local answer admission.
pub(super) fn mark_answer_delivery(
    connection: &Connection,
    run_id: &str,
    request_id: &str,
    delivery: AgentAnswerDelivery,
) -> Result<(), WorkbenchError> {
    let status = match delivery {
        AgentAnswerDelivery::Queued => "queued",
        AgentAnswerDelivery::Delivered => "delivered",
        AgentAnswerDelivery::Uncertain => "uncertain",
        AgentAnswerDelivery::Posted => "posted",
    };
    connection.execute("UPDATE agent_answers SET delivery=?3 WHERE run_id=?1 AND request_id=?2 AND delivery='queued'", params![run_id, request_id, status])?;
    Ok(())
}

fn answer_text(request: &AgentQuestionRequest, answers: &[AgentAnswer]) -> String {
    let mut text = String::from("Answers to the agent's questions:\n");
    for question in &request.questions {
        if let Some(answer) = answers
            .iter()
            .find(|answer| answer.question_id == question.id)
        {
            text.push_str(&format!(
                "\n{}\n{}\n",
                question.question,
                answer.answers.join("\n")
            ));
        }
    }
    text
}

/// Returns the exact question/answer text admitted for an explicit async response.
pub(super) fn formatted_answers(
    connection: &Connection,
    run_id: &str,
    request_id: &str,
) -> Result<String, WorkbenchError> {
    let draft = load(connection, run_id, request_id)?;
    let answers = submitted_answers(connection, run_id, request_id)?
        .ok_or_else(|| WorkbenchError::Conflict("These answers were not admitted.".into()))?;
    Ok(answer_text(&draft.request, &answers))
}

/// Marks provider clearance without claiming that a user answered it.
pub(super) fn resolve(
    connection: &Connection,
    run_id: &str,
    request_id: &str,
) -> Result<(), WorkbenchError> {
    connection.execute(
        "UPDATE agent_question_drafts SET resolved=1 WHERE run_id=?1 AND request_id=?2",
        params![run_id, request_id],
    )?;
    Ok(())
}

/// Terminal runs retain every draft but cannot accept further provider responses.
pub(super) fn finish(connection: &Connection, run_id: &str) -> Result<(), WorkbenchError> {
    connection.execute(
        "UPDATE agent_answers SET delivery='uncertain' WHERE run_id=?1 AND delivery='queued'",
        [run_id],
    )?;
    connection.execute(
        "UPDATE agent_question_drafts SET resolved=1 WHERE run_id=?1",
        [run_id],
    )?;
    Ok(())
}

impl Workbench {
    /// Lists retained requests in arrival order, including concurrent and resolved requests.
    pub fn list_agent_question_drafts(
        &self,
        run_id: &str,
    ) -> Result<Vec<AgentQuestionDraft>, WorkbenchError> {
        let state = self.writer()?;
        persistence::load(&state.store.connection, run_id)?
            .ok_or_else(|| WorkbenchError::Unavailable("Agent run is unavailable.".into()))?;
        let mut statement = state.store.connection.prepare(
            "SELECT request_id FROM agent_question_drafts WHERE run_id=?1 ORDER BY ordinal",
        )?;
        let ids = statement
            .query_map([run_id], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter()
            .map(|id| load(&state.store.connection, run_id, &id))
            .collect()
    }

    pub fn read_agent_question_draft(
        &self,
        run_id: &str,
        request_id: &str,
    ) -> Result<AgentQuestionDraft, WorkbenchError> {
        load(&self.writer()?.store.connection, run_id, request_id)
    }

    /// Saves incomplete local input by revision, independently of provider liveness. Submitted input is immutable.
    pub fn save_agent_question_draft(
        &self,
        run_id: &str,
        request_id: &str,
        expected_revision: i64,
        mut answers: Vec<AgentAnswer>,
    ) -> Result<AgentQuestionDraft, WorkbenchError> {
        let state = self.writer()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let run = persistence::load(&transaction, run_id)?
            .ok_or_else(|| WorkbenchError::Unavailable("Agent run is unavailable.".into()))?;
        crate::conversations::deletion::require_live(&transaction, &run.conversation_id)?;
        let draft = load(&transaction, run_id, request_id)?;
        validate_draft(&draft.request, &answers)?;
        answers.sort_by(|a, b| a.question_id.cmp(&b.question_id));
        if draft.submitted || draft.revision != expected_revision {
            return Err(WorkbenchError::Conflict("The question draft changed or its answers were already submitted. Your input remains local.".into()));
        }
        if draft.answers != answers {
            let revision = draft.revision.checked_add(1).ok_or_else(|| {
                WorkbenchError::Limit("Question draft version overflowed.".into())
            })?;
            transaction.execute("UPDATE agent_question_drafts SET revision=?3,answers=?4 WHERE run_id=?1 AND request_id=?2",
                params![run_id,request_id,revision,serde_json::to_string(&answers)?])?;
        }
        let saved = load(&transaction, run_id, request_id)?;
        transaction.commit()?;
        persistence::publish_run(&state, run_id)?;
        Ok(saved)
    }

    /// Equal retries acknowledge the admitted payload; they never enqueue it again or restart a provider.
    /// An Allow all answer a live turn takes also saves the run's provider as full access, once
    /// the answer is admitted (`approvals::ALLOW_ALL`).
    pub fn answer_agent_questions(
        &self,
        run_id: &str,
        request_id: &str,
        expected_draft_revision: i64,
    ) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        let saved_run = persistence::load(&state.store.connection, run_id)?
            .ok_or_else(|| WorkbenchError::Unavailable("Agent run is unavailable.".into()))?;
        crate::conversations::deletion::require_live(
            &state.store.connection,
            &saved_run.conversation_id,
        )?;
        let draft = load(&state.store.connection, run_id, request_id)?;
        if draft.revision != expected_draft_revision {
            return Err(WorkbenchError::Conflict(
                "The displayed answers changed. Review the saved draft before submitting.".into(),
            ));
        }
        let answers = draft.answers;
        if let Some(previous) = submitted_answers(&state.store.connection, run_id, request_id)? {
            return if previous == answers {
                Ok(())
            } else {
                Err(WorkbenchError::Conflict(
                    "Different answers were already submitted for this question.".into(),
                ))
            };
        }
        let run = persistence::load(&state.store.connection, run_id)?
            .ok_or_else(|| WorkbenchError::Unavailable("Agent run is unavailable.".into()))?;
        validate_answers(&state.store.connection, &run, request_id, &answers)?;
        let active = crate::execution::recover_lock(&self.agents.active);
        let worker = if run.status.is_active() {
            Some(
                active
                    .get(run_id)
                    .filter(|worker| !worker.worker.is_finished())
                    .ok_or_else(|| {
                        WorkbenchError::Conflict(
                            "This question no longer has a live provider turn.".into(),
                        )
                    })?,
            )
        } else {
            None
        };
        let admission_id = uuid::Uuid::new_v4().to_string();
        let transaction = state.store.connection.unchecked_transaction()?;
        let message_id = if draft.request.is_async_message {
            let message_id = uuid::Uuid::new_v4().to_string();
            crate::conversations::post_question_answer(
                &transaction,
                &run.conversation_id,
                &message_id,
                &answer_text(&draft.request, &answers),
            )?;
            Some(message_id)
        } else {
            None
        };
        let delivery = if worker.is_some() { "queued" } else { "posted" };
        transaction.execute(
            "INSERT INTO agent_answers(run_id,request_id,answers,admission_id,delivery,message_id) VALUES(?1,?2,?3,?4,?5,?6)",
            params![run_id, request_id, serde_json::to_string(&answers)?, admission_id, delivery, message_id],
        )?;
        if let Some(worker) = worker {
            worker.commands.try_send(runner::Command::Answers { request_id: request_id.into(), admission_id })
                .map_err(|_| WorkbenchError::Conflict("This response could not be queued. Your input is retained; recheck the live request.".into()))?;
        }
        let live = worker.is_some();
        transaction.commit()?;
        drop(active);
        persistence::publish_run(&state, run_id)?;
        if live && approvals::switches_to_full_access(&draft.request, &answers) {
            // Only an answer a live turn takes switches the provider. A failed save leaves the
            // mode unchanged; the admitted answer still allows this one request.
            persistence::save_approval_mode(
                &state.store,
                run.requested_model.provider,
                ApprovalMode::FullAccess,
            )?;
            state.publish_settings_changed(crate::SettingsArea::Agent)?;
        }
        Ok(())
    }
}
