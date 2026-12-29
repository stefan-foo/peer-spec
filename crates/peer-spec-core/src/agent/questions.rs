//! Durable clarification metadata, versioned drafts and explicit answer admission.
//! Provider delivery remains in the run worker; saving or reading input never starts that worker.
use super::AgentAnswerDelivery;
use super::{
    ACTIVE_RUN, AgentAnswer, AgentChoice, AgentQuestionAnswer, AgentQuestionDraft,
    AgentQuestionRequest, AgentRun, PostedQuestionAnswers, TurnPreparation, WORKER_RUN,
    approvals, asks::ASK_RUN, capture, persistence, runner,
    submission::{Effect, SubmissionAdmission, started_or_queued},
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
/// request has not been resolved and has no submitted answer. Callers add
/// [`ACTIVE_RUN`](super::ACTIVE_RUN) for live blocking requests; an asynchronous request may stay
/// eligible after its run settles.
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
    let continuation_pending = !run.status.is_active()
        && delivery == Some(AgentAnswerDelivery::Posted)
        && pending_continuation(connection, run_id)?
            .iter()
            .any(|(_, message_id)| {
                receipt.as_ref().and_then(|(_, id)| id.as_ref()) == Some(message_id)
            });
    Ok(AgentQuestionDraft {
        run_id: run_id.into(),
        request: serde_json::from_str(&row.0)?,
        revision: row.1,
        answers: serde_json::from_str(&row.2)?,
        submitted: submitted_answers(connection, run_id, request_id)?.is_some(),
        is_live: !row.3 && run.status.is_active(),
        delivery,
        answer_message_id: receipt.and_then(|(_, message_id)| message_id),
        continuation_pending,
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

/// Reads submitted payloads, never mutable draft input, for the transcript's question cards.
pub(super) fn posted_answers(
    connection: &Connection,
    run_id: &str,
) -> Result<Vec<PostedQuestionAnswers>, WorkbenchError> {
    let mut query = connection.prepare(
        "SELECT a.message_id,d.request,a.answers FROM agent_question_drafts d
         JOIN agent_answers a ON a.run_id=d.run_id AND a.request_id=d.request_id
         WHERE d.run_id=?1 AND a.message_id IS NOT NULL ORDER BY d.ordinal",
    )?;
    query
        .query_map([run_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .map(|row| {
            let (message_id, request, answers) = row?;
            let request: AgentQuestionRequest = serde_json::from_str(&request)?;
            let answers: Vec<AgentAnswer> = serde_json::from_str(&answers)?;
            let questions = request
                .questions
                .into_iter()
                .map(|question| {
                    let answer = answers
                        .iter()
                        .find(|answer| answer.question_id == question.id)
                        .ok_or_else(|| {
                            WorkbenchError::RecoveryRequired(
                                "A submitted question has no retained answer.".into(),
                            )
                        })?;
                    Ok(AgentQuestionAnswer {
                        header: question.header,
                        question: question.question,
                        answers: answer.answers.clone(),
                    })
                })
                .collect::<Result<Vec<_>, WorkbenchError>>()?;
            Ok(PostedQuestionAnswers {
                message_id,
                questions,
            })
        })
        .collect()
}

/// Retains an admitted command known not to have reached its provider turn, including stale
/// question ownership after a session replacement. Lost acknowledgements remain Uncertain.
pub(super) fn retain_unsent_answer(
    connection: &Connection,
    run_id: &str,
    request_id: &str,
    admission_id: &str,
) -> Result<(), WorkbenchError> {
    connection.execute("UPDATE agent_answers SET delivery='posted'
        WHERE run_id=?1 AND request_id=?2 AND admission_id=?3 AND delivery IN ('queued','uncertain')
        AND message_id IS NOT NULL AND EXISTS(SELECT 1 FROM agent_question_drafts d
            WHERE d.run_id=?1 AND d.request_id=?2 AND json_extract(d.request,'$.is_async_message')=1)",
        params![run_id, request_id, admission_id])?;
    Ok(())
}

/// Definitely-unsent posted answers that no continuation has claimed. Addressing and admission
/// commit together, so several answers can be captured by one continuation without replay.
/// An ordinary human-triggered admission also claims its frozen input; automatic checks/fixes
/// merely reading the same transcript do not satisfy the requested conversation continuation.
fn pending_continuation(
    connection: &Connection,
    run_id: &str,
) -> Result<Vec<(String, String)>, WorkbenchError> {
    Ok(connection
        .prepare(
            "SELECT a.admission_id,a.message_id FROM agent_answers a
        JOIN messages m ON m.id=a.message_id
        WHERE a.run_id=?1 AND a.delivery='posted' AND m.addressed_agent_owner IS NULL
        AND NOT EXISTS(SELECT 1 FROM agent_runs r WHERE r.id=a.admission_id)
        AND NOT EXISTS(SELECT 1 FROM agent_admissions captured
            JOIN agent_runs r ON r.id=captured.run_id
            JOIN messages trigger ON trigger.id=json_extract(captured.input,'$.manifest.action.trigger_message_id'),
            json_each(captured.input,'$.manifest.messages') input_message
            WHERE r.conversation_id=m.conversation_id AND trigger.actor='local-human'
            AND NOT EXISTS(SELECT 1 FROM companion_runs q WHERE q.run_id=r.id)
            AND json_extract(captured.input,'$.manifest.correction') IS NULL
            AND json_extract(input_message.value,'$.id')=m.id
            AND json_extract(input_message.value,'$.version')>=m.version)
        ORDER BY m.ordinal",
        )?
        .query_map([run_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?)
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
    /// Finds the first unanswered draft in a personal run of one conversation and specification.
    ///
    /// The current personal run is preferred for live questions. A question from an older run is
    /// eligible only when the provider marked it asynchronous, so a settled blocking turn can
    /// never become answerable merely because a newer run hid it. Candidate identities are read
    /// in one ordered query and the existing draft loader supplies the durable request, answer,
    /// and delivery state before the caller applies its presentation policy.
    pub(crate) fn first_agent_question_draft_for_conversation<F>(
        &self,
        conversation_id: &str,
        specification_id: &str,
        current_run_id: Option<&str>,
        mut eligible: F,
    ) -> Result<Option<AgentQuestionDraft>, WorkbenchError>
    where
        F: FnMut(&AgentQuestionDraft) -> bool,
    {
        let reads = self.core.reads()?;
        let transaction = reads.unchecked_transaction()?;
        let query = format!(
            "SELECT d.run_id,d.request_id
             FROM agent_question_drafts d
             JOIN agent_runs r ON r.id=d.run_id
             WHERE r.conversation_id=?1
               AND json_extract(r.snapshot,'$.specification_id')=?2
               AND NOT {worker_run}
               AND NOT {ask_run}
               AND ({awaiting_answer})
               AND ((r.id=?3 AND {active_run})
                    OR json_extract(d.request,'$.is_async_message')=1)
             ORDER BY CASE WHEN r.id=?3 THEN 0 ELSE 1 END,
                      r.ordinal DESC,d.ordinal ASC",
            worker_run = WORKER_RUN,
            ask_run = ASK_RUN,
            awaiting_answer = AWAITING_ANSWER,
            active_run = ACTIVE_RUN,
        );
        let candidates = {
            let mut statement = transaction.prepare(&query)?;
            statement
                .query_map(
                    params![conversation_id, specification_id, current_run_id],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                )?
                .collect::<Result<Vec<_>, _>>()?
        };
        for (run_id, request_id) in candidates {
            let draft = load(&transaction, &run_id, &request_id)?;
            if eligible(&draft) {
                return Ok(Some(draft));
            }
        }
        Ok(None)
    }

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

    /// Retries pending answer admissions after a run's settlement.
    pub(super) fn resume_conversation_question_answers(
        &self,
        settled_run: &str,
    ) -> Result<(), WorkbenchError> {
        let origins = {
            let reads = self.core.reads()?;
            let run = persistence::load(&reads, settled_run)?
                .ok_or_else(|| WorkbenchError::Unavailable("Agent run is unavailable.".into()))?;
            if run.status != super::AgentRunStatus::Completed {
                return Ok(());
            }
            reads
                .prepare(
                    "SELECT DISTINCT r.id FROM agent_runs r JOIN agent_answers a ON a.run_id=r.id
                JOIN messages m ON m.id=a.message_id
                WHERE r.conversation_id=?1 AND json_extract(r.snapshot,'$.status')='Completed'
                AND a.delivery='posted' AND m.addressed_agent_owner IS NULL ORDER BY r.ordinal",
                )?
                .query_map([&run.conversation_id], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?
        };
        for origin in origins {
            self.resume_posted_question_answers(&origin, true)?;
        }
        Ok(())
    }

    /// Continues definitely-unsent answers after terminal settlement, using their existing
    /// message and receipt identity. Automatic settlement never restarts a stopped/closing run;
    /// explicit retry keeps admission errors visible on the retained question form.
    pub(super) fn resume_posted_question_answers(
        &self,
        run_id: &str,
        automatic: bool,
    ) -> Result<(), WorkbenchError> {
        let run = {
            let reads = self.core.reads()?;
            let run = persistence::load(&reads, run_id)?
                .ok_or_else(|| WorkbenchError::Unavailable("Agent run is unavailable.".into()))?;
            if run.status.is_active()
                || (automatic && run.status != super::AgentRunStatus::Completed)
                || pending_continuation(&reads, run_id)?.is_empty()
            {
                return Ok(());
            }
            run
        };
        let turn = TurnPreparation::prepare(
            &self.core,
            capture::AdmissionContext::prepare(&self.core, &run.conversation_id),
            Some(AgentChoice {
                model: run.requested_model.clone(),
                reasoning_effort: run.requested_reasoning_effort.clone(),
                integrations: None,
            }),
        );
        let state = self.writer()?;
        if self.agents.is_closing()
            || (automatic
                && crate::execution::recover_lock(&self.agents.active)
                    .get(run_id)
                    .is_some_and(|worker| worker.cancellation.is_cancelled()))
        {
            return Ok(());
        }
        let current = persistence::load(&state.store.connection, run_id)?
            .ok_or_else(|| WorkbenchError::Unavailable("Agent run is unavailable.".into()))?;
        if current.status.is_active()
            || (automatic && current.status != super::AgentRunStatus::Completed)
        {
            return Ok(());
        }
        let transaction = state.store.connection.unchecked_transaction()?;
        let pending = pending_continuation(&transaction, run_id)?;
        let Some((admission_id, message_id)) = pending.last() else {
            return Ok(());
        };
        let intent = capture::identity(&state, &current)?.action.intent;
        let conversation =
            crate::conversations::required_conversation(&transaction, &current.conversation_id)?;
        for (_, message_id) in &pending {
            crate::conversations::mark_sent_to_own_agent(&transaction, message_id, intent)?;
        }
        let (_, effect) = started_or_queued(
            self.act(
                &state,
                &transaction,
                admission_id,
                (
                    &current.conversation_id,
                    message_id,
                    conversation.message_version,
                ),
                intent,
                None,
                Some(turn),
            )?,
            None,
        );
        transaction.commit()?;
        persistence::publish_run(&state, run_id)?;
        self.apply_effect(state, effect)
    }

    /// Equal retries acknowledge the admitted payload without duplicating messages or runs.
    /// An asynchronous answer steers its live turn, or atomically posts and admits the next turn
    /// with the originating run's intent and model. Admission failure retains the unanswered form.
    /// An "Allow for this discussion" answer a live turn takes also allows the discussion's
    /// unconfined commands, in the answer's transaction (`approvals::ALLOW_FOR_DISCUSSION`).
    pub fn answer_agent_questions(
        &self,
        run_id: &str,
        request_id: &str,
        expected_draft_revision: i64,
    ) -> Result<(), WorkbenchError> {
        self.answer_agent_questions_with_admission(
            run_id,
            request_id,
            expected_draft_revision,
            None,
            None,
        )
        .map(|_| ())
    }

    /// Answers a phone-surfaced ordinary question with its admission fence checked in the answer
    /// transaction immediately before commit. The guard is released before any continuation can
    /// start; the candidate draft and answer commit together, so revocation leaves both unchanged.
    pub(crate) fn answer_agent_questions_from_phone(
        &self,
        run_id: &str,
        request_id: &str,
        expected_draft_revision: i64,
        answers: Vec<AgentAnswer>,
        admission: Option<&dyn SubmissionAdmission>,
    ) -> Result<i64, WorkbenchError> {
        self.answer_agent_questions_with_admission(
            run_id,
            request_id,
            expected_draft_revision,
            admission,
            Some(answers),
        )
    }

    fn answer_agent_questions_with_admission(
        &self,
        run_id: &str,
        request_id: &str,
        expected_draft_revision: i64,
        admission: Option<&dyn SubmissionAdmission>,
        phone_answers: Option<Vec<AgentAnswer>>,
    ) -> Result<i64, WorkbenchError> {
        self.before_automatic_runs(|| {
            self.answer_agent_questions_once(
                run_id,
                request_id,
                expected_draft_revision,
                admission,
                phone_answers.clone(),
            )
        })
    }

    fn answer_agent_questions_once(
        &self,
        run_id: &str,
        request_id: &str,
        expected_draft_revision: i64,
        admission: Option<&dyn SubmissionAdmission>,
        phone_answers: Option<Vec<AgentAnswer>>,
    ) -> Result<i64, WorkbenchError> {
        // The turn may finish before the writer is acquired. Prepare a possible continuation
        // outside the writer; live answers never consume it or surface its admission errors.
        let turn = {
            let reads = self.core.reads()?;
            let run = persistence::load(&reads, run_id)?
                .ok_or_else(|| WorkbenchError::Unavailable("Agent run is unavailable.".into()))?;
            let draft = load(&reads, run_id, request_id)?;
            drop(reads);
            if draft.request.is_async_message && !draft.submitted {
                self.await_ended_turns(&run.conversation_id)?;
            }
            (draft.request.is_async_message && !draft.submitted).then(|| {
                TurnPreparation::prepare(
                    &self.core,
                    capture::AdmissionContext::prepare(&self.core, &run.conversation_id),
                    Some(AgentChoice {
                        model: run.requested_model,
                        reasoning_effort: run.requested_reasoning_effort,
                        integrations: None,
                    }),
                )
            })
        };
        let state = self.writer()?;
        let saved_run = persistence::load(&state.store.connection, run_id)?
            .ok_or_else(|| WorkbenchError::Unavailable("Agent run is unavailable.".into()))?;
        crate::conversations::deletion::require_live(
            &state.store.connection,
            &saved_run.conversation_id,
        )?;
        let mut draft = load(&state.store.connection, run_id, request_id)?;
        let mut phone_answers = phone_answers;
        if let Some(answers) = phone_answers.as_mut() {
            if draft.request.approval.is_some()
                || draft.request.questions.iter().any(|question| question.is_secret)
            {
                return Err(WorkbenchError::Unavailable(
                    "Only ordinary agent questions can be answered from a phone.".into(),
                ));
            }
            answers.sort_by(|left, right| left.question_id.cmp(&right.question_id));
            validate_draft(&draft.request, answers)?;
            if draft.revision != expected_draft_revision {
                return Err(WorkbenchError::Conflict(
                    "The displayed answers changed. Review the saved draft before submitting."
                        .into(),
                ));
            }
        }
        let active = crate::execution::recover_lock(&self.agents.active);
        let transaction = state.store.connection.unchecked_transaction()?;
        if let Some(phone_answers) = phone_answers {
            if draft.submitted {
                let previous = submitted_answers(&transaction, run_id, request_id)?;
                if previous.as_ref() != Some(&phone_answers) {
                    return Err(WorkbenchError::Conflict(
                        "Different answers were already submitted for this question.".into(),
                    ));
                }
            } else if draft.answers != phone_answers {
                let revision = draft.revision.checked_add(1).ok_or_else(|| {
                    WorkbenchError::Limit("Question draft version overflowed.".into())
                })?;
                transaction.execute(
                    "UPDATE agent_question_drafts SET revision=?3,answers=?4 WHERE run_id=?1 AND request_id=?2",
                    params![
                        run_id,
                        request_id,
                        revision,
                        serde_json::to_string(&phone_answers)?
                    ],
                )?;
                draft = load(&transaction, run_id, request_id)?;
            }
        } else if draft.revision != expected_draft_revision {
            return Err(WorkbenchError::Conflict(
                "The displayed answers changed. Review the saved draft before submitting.".into(),
            ));
        }
        let answers = draft.answers.clone();
        if let Some(previous) = submitted_answers(&transaction, run_id, request_id)? {
            return if previous == answers {
                if draft.continuation_pending {
                    // A duplicate phone retry can resume an already admitted answer, but it must
                    // recheck the paired admission before requesting any new provider work.
                    let continuation_guard =
                        admission.map(SubmissionAdmission::acquire).transpose()?;
                    drop(continuation_guard);
                    drop(transaction);
                    drop(active);
                    drop(state);
                    self.resume_posted_question_answers(run_id, false)
                        .map(|_| draft.revision)
                } else {
                    Ok(draft.revision)
                }
            } else {
                Err(WorkbenchError::Conflict(
                    "Different answers were already submitted for this question.".into(),
                ))
            };
        }
        let run = persistence::load(&transaction, run_id)?
            .ok_or_else(|| WorkbenchError::Unavailable("Agent run is unavailable.".into()))?;
        validate_answers(&transaction, &run, request_id, &answers)?;
        let worker_commands = if run.status.is_active() {
            Some(
                active
                    .get(run_id)
                    .filter(|worker| !worker.worker.is_finished())
                    .ok_or_else(|| {
                        WorkbenchError::Conflict(
                            "This question no longer has a live provider turn.".into(),
                        )
                    })?
                    .commands
                    .clone(),
            )
        } else {
            None
        };
        let admission_id = uuid::Uuid::new_v4().to_string();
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
        let delivery = if worker_commands.is_some() {
            "queued"
        } else {
            "posted"
        };
        transaction.execute(
            "INSERT INTO agent_answers(run_id,request_id,answers,admission_id,delivery,message_id) VALUES(?1,?2,?3,?4,?5,?6)",
            params![run_id, request_id, serde_json::to_string(&answers)?, admission_id, delivery, message_id],
        )?;
        let live = worker_commands.is_some();
        drop(active);
        // Only an answer a live turn takes changes the discussion: the request it allows is
        // still waiting, and later ones of this turn read the flag when they arrive.
        let allows_commands = live
            && !approvals::is_phone_origin(&transaction, &run.run_id, &run.conversation_id)?
            && approvals::allows_for_discussion(&draft.request, &answers);
        if allows_commands {
            crate::conversations::preferences::allow_commands(&transaction, &run.conversation_id)?;
        }
        let effect = if !live && let Some(message_id) = message_id {
            let conversation =
                crate::conversations::required_conversation(&transaction, &run.conversation_id)?;
            let intent = capture::identity(&state, &run)?.action.intent;
            let (_, effect) = started_or_queued(
                self.act(
                    &state,
                    &transaction,
                    &admission_id,
                    (
                        &run.conversation_id,
                        &message_id,
                        conversation.message_version,
                    ),
                    intent,
                    None,
                    turn,
                )?,
                None,
            );
            effect
        } else {
            Effect::None
        };
        // Match the submission path's lock order: acquire only after all writer work is ready,
        // hold the registry guard through the durable answer commit, then release it before
        // publication or a provider continuation can start. Queue the live command under the
        // same fence so a rejected commit cannot leave a provider wake-up for rolled-back data.
        let admission_guard = admission.map(SubmissionAdmission::acquire).transpose()?;
        if let Some(commands) = worker_commands {
            commands.try_send(runner::Command::Answers { request_id: request_id.into(), admission_id: admission_id.clone() })
                .map_err(|_| WorkbenchError::Conflict("This response could not be queued. Your input is retained; recheck the live request.".into()))?;
        }
        transaction.commit()?;
        drop(admission_guard);
        persistence::publish_run(&state, run_id)?;
        if allows_commands {
            crate::conversations::publish_changed(&state, &run.conversation_id)?;
        }
        self.apply_effect(state, effect)?;
        Ok(draft.revision)
    }
}
