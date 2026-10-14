//! Messages steered into a live turn (Steer now, SPEC-016 DD-13a): one behaviour for every
//! provider. Persistence owns retry identity; the run worker alone claims and sends requests; a
//! provider adapter only delivers one message and reports evidence ([`settle`]), and recovery
//! never replays uncertain input.
//!
//! A request carries either a posted comment ([`SteeringSource::Posted`]: `steer_agent` and a
//! composer steer, which post before admission) or a queued follow-up row
//! ([`SteeringSource::FollowUp`]). A follow-up row stays unposted and shows as sending while its
//! request is `Queued` or `Sending`; delivery evidence posts it with the row's id at that point of
//! the transcript and removes the row. A row whose request ends `Rejected` (a confirmed cancel, or
//! never sent) is waiting again; one whose request ends `Uncertain` is held (`DeliveryRefused`)
//! and never re-sent.
//!
//! Admission commits a `Queued` row (the durable record for receipts and recovery) and then sends
//! a `Command::Steering` wake-up on the run's channel, so the worker claims it promptly instead of
//! polling the database (C-06).
//!
//! Whether a provider session takes messages at all is recorded per run when its session starts
//! ([`record_session`]): a capable session registers its live turn; one that is not records why,
//! and the follow-up list shows that reason on Steer now.
use super::{
    AgentRun, AgentRunStatus, AgentSteering, AgentSteeringStatus, Capability, persistence,
};
use crate::conversations::DiscussionOwner;
use crate::{CoreState, Workbench, WorkbenchError, WriterSection};
use rusqlite::{Connection, OptionalExtension, params};

pub(crate) const SCHEMA: &str = "
CREATE TABLE agent_live_turns (
 run_id TEXT PRIMARY KEY REFERENCES agent_runs(id), thread_id TEXT NOT NULL, turn_id TEXT NOT NULL);
CREATE TABLE agent_steering (
 ordinal INTEGER PRIMARY KEY AUTOINCREMENT, request_id TEXT NOT NULL UNIQUE,
 run_id TEXT NOT NULL REFERENCES agent_runs(id), message_id TEXT NOT NULL, message_version INTEGER NOT NULL,
 body TEXT NOT NULL, thread_id TEXT NOT NULL, turn_id TEXT NOT NULL,
 status TEXT NOT NULL CHECK(status IN ('Queued','Sending','Delivered','Rejected','Uncertain')), detail TEXT);
CREATE INDEX agent_steering_run ON agent_steering(run_id, status, ordinal);
-- SteeringChanged notices carry the run's steering_version: each admitted request and each
-- committed status change advances it.
CREATE TRIGGER agent_steering_admitted AFTER INSERT ON agent_steering BEGIN
 UPDATE agent_runs SET steering_version=steering_version+1 WHERE id=NEW.run_id;
END;
CREATE TRIGGER agent_steering_changed AFTER UPDATE OF status,detail ON agent_steering BEGIN
 UPDATE agent_runs SET steering_version=steering_version+1 WHERE id=NEW.run_id;
END;";

/// SQL condition, for a follow-up row aliased `f`, that a steering request is sending it.
pub(crate) const SENDING_FOLLOW_UP: &str = "EXISTS(SELECT 1 FROM agent_steering s WHERE s.message_id=f.id AND s.status IN ('Queued','Sending'))";
/// The run snapshot key recording why the run's provider session takes no messages; every
/// snapshot save keeps it (`persistence::RECORDED_KEYS`).
pub(super) const UNAVAILABLE_KEY: &str = "$.steering_unavailable";
/// Detail of a confirmed cancel: the message never reached the turn.
pub(super) const RETURNED: &str = "Returned to the list.";
/// Detail of a request still waiting to be sent when its turn ended.
const ENDED_UNSENT: &str = "The turn ended before this message was sent.";
/// Detail of a request sent without confirmation before its turn ended; it is never re-sent.
pub(super) const ENDED_UNCONFIRMED: &str =
    "The agent did not confirm delivery before the turn ended. This message will not be resent.";

/// Exact input captured at admission. Provider IDs are never taken from native selection state.
pub(super) struct Delivery {
    pub receipt: AgentSteering,
    pub body: String,
    pub source_body: String,
    pub thread_id: String,
    pub turn_id: String,
}

/// The message one steering request delivers.
#[derive(Clone, Copy, Debug)]
pub(super) enum SteeringSource<'a> {
    /// A comment already posted, at its version.
    Posted { message_id: &'a str, version: i64 },
    /// A follow-up row of the run's discussion; delivery evidence posts it with the row's id.
    FollowUp { follow_up_id: &'a str },
}

impl SteeringSource<'_> {
    /// The message identity the request records: a follow-up becomes version 1 of a message with
    /// the row's id.
    fn message(&self) -> (&str, i64) {
        match *self {
            Self::Posted {
                message_id,
                version,
            } => (message_id, version),
            Self::FollowUp { follow_up_id } => (follow_up_id, 1),
        }
    }
}

fn load(db: &Connection, id: &str) -> Result<Option<AgentSteering>, WorkbenchError> {
    db.query_row("SELECT request_id,run_id,message_id,message_version,status,detail FROM agent_steering WHERE request_id=?1", [id], |r| {
        Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,i64>(3)?,r.get::<_,String>(4)?,r.get::<_,Option<String>>(5)?))
    }).optional()?.map(|(request_id,run_id,message_id,message_version,status,detail)| Ok(AgentSteering {
        request_id,run_id,message_id,message_version,
        status: serde_json::from_value(serde_json::Value::String(status))?,detail
    })).transpose()
}

pub(super) fn register(
    db: &Connection,
    run: &AgentRun,
    thread: &str,
    turn: &str,
) -> Result<(), WorkbenchError> {
    if thread.is_empty() || turn.is_empty() {
        return Err(WorkbenchError::Unavailable(
            "Provider turn identity is empty.".into(),
        ));
    }
    db.execute(
        "INSERT INTO agent_live_turns(run_id,thread_id,turn_id) VALUES(?1,?2,?3)",
        params![run.run_id, thread, turn],
    )?;
    Ok(())
}

/// Records, inside the caller's transaction, whether the session `run` started takes messages
/// during its turn ([`ProviderKind::steer_turn`] of the `capabilities` it reported): a capable
/// session registers `thread`/`turn` as the run's live turn; any other records the reason Steer
/// now is disabled. Either way its discussion's follow-up list advances (the list shows the
/// turn's reason), so the caller publishes it ([`crate::agent::publish_follow_ups`]) after the
/// commit. Returns whether the list changed.
pub(super) fn record_session(
    db: &Connection,
    run: &AgentRun,
    capabilities: &[String],
    thread: &str,
    turn: &str,
) -> Result<bool, WorkbenchError> {
    let provider = run.requested_model.provider;
    if provider.steer_turn(capabilities) == Capability::Available {
        register(db, run, thread, turn)?;
    } else {
        db.execute(
            &format!(
                "UPDATE agent_runs SET snapshot=json_set(snapshot,'{UNAVAILABLE_KEY}',?2) WHERE id=?1"
            ),
            params![run.run_id, provider.steering_unavailable_reason()],
        )?;
    }
    Ok(db.execute(
        "UPDATE discussion_follow_up_versions SET version=version+1 WHERE conversation_id=?1",
        [&run.conversation_id],
    )? > 0)
}

/// Why `run_id`'s provider session takes no messages during its turn, when its start said so.
pub(crate) fn unavailable_reason(
    db: &Connection,
    run_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(db
        .query_row(
            &format!(
                "SELECT json_extract(snapshot,'{UNAVAILABLE_KEY}') FROM agent_runs WHERE id=?1"
            ),
            [run_id],
            |row| row.get(0),
        )
        .optional()?
        .flatten())
}

/// The steering template and, when it needs paths, the run's repository context, prepared
/// without the writer. Admission requires the run's owner to be the prepared one.
pub(super) struct PreparedSteering {
    templates: super::prompts::AgentPromptTemplates,
    repository: Option<(DiscussionOwner, super::repository::RepositoryContext)>,
    /// The data directory, where the run's workspace is (SPEC-016 REQ-110.6).
    data_directory: std::path::PathBuf,
}

impl PreparedSteering {
    /// Loads the template file and, when it names repository paths, walks the run's repository
    /// (a specification's, or a project discussion's repository root).
    pub(super) fn prepare(core: &CoreState, run_id: &str) -> Result<Self, WorkbenchError> {
        let templates = super::prompts::load(core.directory())?;
        let repository = if templates.steer.contains("{{repository_path}}")
            || templates.steer.contains("{{specification_path}}")
        {
            let owner = persistence::load(&*core.reads()?, run_id)?
                .map(|run| run.owner())
                .transpose()?;
            match owner {
                Some(owner) => {
                    let repository =
                        super::repository::RepositoryContext::resolve_owner(core, &owner)?;
                    Some((owner, repository))
                }
                None => None,
            }
        } else {
            None
        };
        Ok(Self {
            templates,
            repository,
            data_directory: core.directory().to_owned(),
        })
    }
}

/// The result of admitting a steering request inside the caller's transaction.
pub(super) enum SteeringAdmission {
    /// The request is retained (new `Queued`, or the stored receipt of an equal retry).
    Admitted(AgentSteering),
    /// The target run reached a terminal status; nothing was written.
    Ended,
}

impl Workbench {
    /// Captures one posted human comment for explicit steering. An equal UUID retry returns its
    /// existing delivery state; stale versions, completed turns and deleted discussions are refused.
    pub fn steer_agent(
        &self,
        run_id: &str,
        request_id: &str,
        message_id: &str,
        expected_message_version: i64,
    ) -> Result<AgentSteering, WorkbenchError> {
        for id in [run_id, request_id, message_id] {
            crate::conversations::valid_id(id)?;
        }
        let prepared = PreparedSteering::prepare(&self.core, run_id)?;
        let state = self.writer()?;
        let db = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let source = SteeringSource::Posted {
            message_id,
            version: expected_message_version,
        };
        let result = match admit(&db, &prepared, run_id, request_id, source)? {
            SteeringAdmission::Admitted(receipt) => receipt,
            SteeringAdmission::Ended => return Err(not_accepting()),
        };
        db.commit()?;
        persistence::publish_run(&state, run_id)?;
        drop(state);
        self.wake_steering(run_id);
        Ok(result)
    }

    /// Reads a retained receipt without sending, retrying or starting provider activity.
    pub fn agent_steering(
        &self,
        request_id: &str,
    ) -> Result<Option<AgentSteering>, WorkbenchError> {
        load(&self.writer()?.store.connection, request_id)
    }
}

/// The refusal for a turn that is not taking messages now; nothing was sent.
fn not_accepting() -> WorkbenchError {
    WorkbenchError::Conflict(
        "The agent's turn is not taking messages now. Nothing was sent to it.".into(),
    )
}

/// Admits one steering request for `run_id` inside the caller's open transaction: an equal retry
/// returns its receipt, a terminal run returns [`SteeringAdmission::Ended`], and an active run that
/// cannot take the message (a session without message delivery, stopping, waiting for answers, not
/// yet acknowledged) is refused with the reason. A follow-up row being sent is refused; admitting
/// one advances its version, so the list shows it as sending.
pub(super) fn admit(
    db: &Connection,
    prepared: &PreparedSteering,
    run_id: &str,
    request_id: &str,
    source: SteeringSource<'_>,
) -> Result<SteeringAdmission, WorkbenchError> {
    let (message_id, message_version) = source.message();
    if let Some(receipt) = load(db, request_id)? {
        if receipt.run_id != run_id
            || receipt.message_id != message_id
            || receipt.message_version != message_version
        {
            return Err(WorkbenchError::Conflict(
                "This steering identity belongs to another message or turn.".into(),
            ));
        }
        return Ok(SteeringAdmission::Admitted(receipt));
    }
    let run = persistence::load(db, run_id)?
        .ok_or_else(|| WorkbenchError::Unavailable("Agent run is unavailable.".into()))?;
    crate::conversations::deletion::require_live(db, &run.conversation_id)?;
    if !run.status.is_active() && run.status != AgentRunStatus::Queued {
        return Ok(SteeringAdmission::Ended);
    }
    if let Some(reason) = unavailable_reason(db, run_id)? {
        return Err(WorkbenchError::Conflict(reason));
    }
    if run.status != AgentRunStatus::Running || persistence::cancellation_requested(db, run_id)? {
        return Err(not_accepting());
    }
    let (thread, turn): (String, String) = db
        .query_row(
            "SELECT thread_id,turn_id FROM agent_live_turns WHERE run_id=?1",
            [run_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| {
            WorkbenchError::Conflict(
                "Wait for the agent to start its turn before sending a message into it.".into(),
            )
        })?;
    let body: String = match source {
        SteeringSource::Posted { .. } => db.query_row("SELECT v.body FROM messages m JOIN message_versions v ON v.message_id=m.id AND v.version=m.version WHERE m.id=?1 AND m.conversation_id=?2 AND m.version=?3 AND v.actor='local-human'",params![message_id,run.conversation_id,message_version],|r|r.get(0)).optional()?
            .ok_or_else(|| WorkbenchError::Conflict("The selected human comment changed or belongs to another discussion.".into()))?,
        SteeringSource::FollowUp { follow_up_id } => {
            let (body, sending): (String, bool) = db
                .query_row(
                    &format!("SELECT f.body,{SENDING_FOLLOW_UP} FROM discussion_follow_ups f WHERE f.id=?1 AND f.conversation_id=?2"),
                    params![follow_up_id, run.conversation_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?
                .ok_or_else(|| WorkbenchError::NotFound("This follow-up was already sent or removed.".into()))?;
            if sending {
                return Err(sending_refusal());
            }
            body
        }
    };
    if body.len() > 256 * 1024 {
        return Err(WorkbenchError::Limit(
            "A steering message is limited to 256 KiB.".into(),
        ));
    }
    let count: i64 = db.query_row(
        "SELECT COUNT(*) FROM agent_steering WHERE run_id=?1",
        [run_id],
        |r| r.get(0),
    )?;
    if count >= 100 {
        return Err(WorkbenchError::Limit(
            "A turn supports at most 100 steering requests.".into(),
        ));
    }
    let templates = &prepared.templates;
    let body = if templates.steer.contains("{{repository_path}}")
        || templates.steer.contains("{{specification_path}}")
    {
        let repository = match &prepared.repository {
            Some((owner, repository)) if *owner == run.owner()? => repository,
            _ => {
                return Err(WorkbenchError::Conflict(
                    "The turn changed while steering was prepared. Try again.".into(),
                ));
            }
        };
        // The run's workspace, when it holds one, is its specification (REQ-110.6).
        let workspace =
            super::workspace::held_working_directory(db, &prepared.data_directory, &run)?;
        super::prompts::render(
            &templates.steer,
            &body,
            &repository.root.to_string_lossy(),
            &workspace
                .as_deref()
                .unwrap_or(&repository.working_directory)
                .to_string_lossy(),
        )?
    } else {
        super::prompts::render(&templates.steer, &body, "", "")?
    };
    db.execute("INSERT INTO agent_steering(request_id,run_id,message_id,message_version,body,thread_id,turn_id,status) VALUES(?1,?2,?3,?4,?5,?6,?7,'Queued')",params![request_id,run_id,message_id,message_version,body,thread,turn])?;
    if let SteeringSource::FollowUp { follow_up_id } = source {
        db.execute(
            "UPDATE discussion_follow_ups SET version=version+1 WHERE id=?1",
            [follow_up_id],
        )?;
    }
    let result = load(db, request_id)?
        .ok_or_else(|| WorkbenchError::Storage("Steering receipt was not retained.".into()))?;
    Ok(SteeringAdmission::Admitted(result))
}

/// The refusal to change or send again a follow-up that is being sent.
pub(super) fn sending_refusal() -> WorkbenchError {
    WorkbenchError::Conflict(
        "This follow-up is being sent to the agent. Wait until it is delivered or returned to the list."
            .into(),
    )
}

/// Whether `run_id` has steering waiting to be claimed. A read for the worker's fallback re-check.
pub(super) fn has_queued(db: &Connection, run_id: &str) -> Result<bool, WorkbenchError> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_steering WHERE run_id=?1 AND status='Queued')",
        [run_id],
        |row| row.get(0),
    )?)
}

/// A Sending marker commits before writing to the transport. Only the run's lease owner calls this.
pub(super) fn claim(db: &Connection, run_id: &str) -> Result<Option<Delivery>, WorkbenchError> {
    let tx = db.unchecked_transaction()?;
    let row: Option<(String,String,String,String)> = tx.query_row("SELECT request_id,body,thread_id,turn_id FROM agent_steering WHERE run_id=?1 AND status='Queued' ORDER BY ordinal LIMIT 1",[run_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
    let Some((id, body, thread_id, turn_id)) = row else {
        return Ok(None);
    };
    tx.execute(
        "UPDATE agent_steering SET status='Sending' WHERE request_id=?1",
        [&id],
    )?;
    let receipt = load(&tx, &id)?
        .ok_or_else(|| WorkbenchError::Storage("Steering receipt is missing.".into()))?;
    // A follow-up has no posted version yet: its row holds the text.
    let source_body = tx.query_row(
        "SELECT COALESCE((SELECT body FROM message_versions WHERE message_id=?1 AND version=?2),
                         (SELECT body FROM discussion_follow_ups WHERE id=?1))",
        params![receipt.message_id, receipt.message_version],
        |row| row.get::<_, Option<String>>(0),
    )?
    .ok_or_else(|| WorkbenchError::Storage("The steered message is missing.".into()))?;
    tx.commit()?;
    Ok(Some(Delivery {
        receipt,
        body,
        source_body,
        thread_id,
        turn_id,
    }))
}

/// Records a `Sending` request's outcome in one transaction, with what it means for its message:
/// `Delivered` posts a follow-up row with its id and removes the row (a posted comment stays as it
/// is) and adds the message to the context's sent messages; `Rejected` makes a follow-up row
/// waiting again; `Uncertain` holds it as a refused delivery with `detail`, never re-sent. The
/// caller publishes ([`settle`] does both).
pub(super) fn complete(
    db: &Connection,
    id: &str,
    status: AgentSteeringStatus,
    detail: Option<&str>,
) -> Result<(), WorkbenchError> {
    let transaction = db.unchecked_transaction()?;
    let receipt = load(&transaction, id)?
        .ok_or_else(|| WorkbenchError::Storage("Steering receipt is missing.".into()))?;
    if status == AgentSteeringStatus::Delivered {
        let run = persistence::load(&transaction, &receipt.run_id)?
            .ok_or_else(|| WorkbenchError::Storage("Steering run is missing.".into()))?;
        let follow_up: Option<String> = transaction
            .query_row(
                "SELECT body FROM discussion_follow_ups WHERE id=?1 AND conversation_id=?2",
                params![receipt.message_id, run.conversation_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(body) = follow_up {
            crate::conversations::post_question_answer(
                &transaction,
                &run.conversation_id,
                &receipt.message_id,
                &body,
            )?;
            transaction.execute(
                "DELETE FROM discussion_follow_ups WHERE id=?1",
                [&receipt.message_id],
            )?;
        }
        let sent: String = transaction.query_row(
            "SELECT sent_messages FROM agent_continuity WHERE context_id=?1",
            [&run.context_id],
            |r| r.get(0),
        )?;
        let mut messages: Vec<(String, i64)> = serde_json::from_str(&sent)?;
        let version = (receipt.message_id.clone(), receipt.message_version);
        if !messages.contains(&version) {
            messages.push(version);
        }
        transaction.execute(
            "UPDATE agent_continuity SET sent_messages=?2 WHERE context_id=?1",
            params![run.context_id, serde_json::to_string(&messages)?],
        )?;
    }
    let stored = serde_json::to_value(status)?;
    let changed = transaction.execute(
        "UPDATE agent_steering SET status=?2,detail=?3 WHERE request_id=?1 AND status='Sending'",
        params![id, stored.as_str(), detail],
    )?;
    if changed != 1 {
        return Err(WorkbenchError::Conflict(
            "Steering delivery was already reconciled.".into(),
        ));
    }
    follow_up_outcome(&transaction, &receipt.message_id, status, detail)?;
    transaction.commit()?;
    Ok(())
}

/// [`complete`] on the section's writer, then publishes the run, its discussion and its
/// follow-ups.
pub(super) fn settle(
    state: &WriterSection<'_>,
    run_id: &str,
    id: &str,
    status: AgentSteeringStatus,
    detail: Option<&str>,
) -> Result<(), WorkbenchError> {
    complete(&state.store.connection, id, status, detail)?;
    persistence::publish_run(state, run_id)?;
    let conversation_id: String = state.store.connection.query_row(
        "SELECT conversation_id FROM agent_runs WHERE id=?1",
        [run_id],
        |r| r.get(0),
    )?;
    super::follow_ups::publish_follow_ups(state, &conversation_id)
}

/// What a request that is no longer sending means for its follow-up row, if `message_id` is one:
/// waiting again after `Rejected`, held as a refused delivery after `Uncertain`.
fn follow_up_outcome(
    db: &Connection,
    message_id: &str,
    status: AgentSteeringStatus,
    detail: Option<&str>,
) -> Result<(), WorkbenchError> {
    match status {
        AgentSteeringStatus::Rejected => {
            db.execute(
                "UPDATE discussion_follow_ups SET version=version+1 WHERE id=?1",
                [message_id],
            )?;
        }
        AgentSteeringStatus::Uncertain => {
            db.execute(
                "UPDATE discussion_follow_ups SET hold_reason='DeliveryRefused',hold_detail=?2,version=version+1 WHERE id=?1",
                params![message_id, detail],
            )?;
        }
        AgentSteeringStatus::Queued
        | AgentSteeringStatus::Sending
        | AgentSteeringStatus::Delivered => {}
    }
    Ok(())
}

/// Terminal run persistence and owner-loss recovery retire open requests without replaying them:
/// a request still `Queued` is `Rejected` (its follow-up row waits for the next turn) and one
/// `Sending` without confirmation is `Uncertain` (its row is held). Runs in the terminal save,
/// before the discussion's follow-ups are settled.
pub(super) fn finish(db: &Connection, run_id: &str) -> Result<(), WorkbenchError> {
    let open: Vec<(String, String, String)> = db
        .prepare("SELECT request_id,message_id,status FROM agent_steering WHERE run_id=?1 AND status IN ('Queued','Sending')")?
        .query_map([run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (request_id, message_id, status) in open {
        let (status, detail) = if status == "Queued" {
            (AgentSteeringStatus::Rejected, ENDED_UNSENT)
        } else {
            (AgentSteeringStatus::Uncertain, ENDED_UNCONFIRMED)
        };
        let stored = serde_json::to_value(status)?;
        db.execute(
            "UPDATE agent_steering SET status=?2,detail=?3 WHERE request_id=?1",
            params![request_id, stored.as_str(), detail],
        )?;
        follow_up_outcome(db, &message_id, status, Some(detail))?;
    }
    db.execute("DELETE FROM agent_live_turns WHERE run_id=?1", [run_id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::ProviderKind;
    use crate::review::test_support::ProposalFixture;

    fn posted(message: &crate::conversations::Message) -> SteeringSource<'_> {
        SteeringSource::Posted {
            message_id: &message.id,
            version: message.version,
        }
    }

    #[test]
    fn rejected_and_uncertain_steering_are_retained_without_replay() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        run.status = AgentRunStatus::Running;
        {
            let guard = app.writer().unwrap();
            persistence::save(&guard.store.connection, &run).unwrap();
            register(&guard.store.connection, &run, "thread", "turn").unwrap();
        }
        let message = app
            .latest_human_message(&run.conversation_id)
            .unwrap()
            .unwrap();
        assert!(
            app.steer_agent(
                &run.run_id,
                &uuid::Uuid::new_v4().to_string(),
                &message.id,
                message.version + 1
            )
            .is_err()
        );
        let queued = uuid::Uuid::new_v4().to_string();
        let sending = uuid::Uuid::new_v4().to_string();
        app.steer_agent(&run.run_id, &sending, &message.id, message.version)
            .unwrap();
        let claimed = claim(&app.writer().unwrap().store.connection, &run.run_id)
            .unwrap()
            .unwrap();
        assert_eq!(claimed.receipt.request_id, sending);
        app.steer_agent(&run.run_id, &queued, &message.id, message.version)
            .unwrap();
        run.status = AgentRunStatus::Interrupted;
        persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
        let sent = app.agent_steering(&sending).unwrap().unwrap();
        assert_eq!(sent.status, AgentSteeringStatus::Uncertain);
        assert_eq!(sent.detail.as_deref(), Some(ENDED_UNCONFIRMED));
        let unsent = app.agent_steering(&queued).unwrap().unwrap();
        assert_eq!(unsent.status, AgentSteeringStatus::Rejected);
        assert_eq!(unsent.detail.as_deref(), Some(ENDED_UNSENT));
        assert_eq!(
            app.steer_agent(&run.run_id, &sending, &message.id, message.version)
                .unwrap()
                .status,
            AgentSteeringStatus::Uncertain
        );
        assert!(
            claim(&app.writer().unwrap().store.connection, &run.run_id)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn steering_retry_keeps_admitted_template_after_settings_change() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        run.status = AgentRunStatus::Running;
        {
            let state = app.writer().unwrap();
            persistence::save(&state.store.connection, &run).unwrap();
            register(&state.store.connection, &run, "thread", "turn").unwrap();
        }
        let selected = app
            .latest_human_message(&run.conversation_id)
            .unwrap()
            .unwrap();
        app.save_agent_prompt_templates(super::super::prompts::AgentPromptTemplates {
            steer: "Frozen {{comment}} suffix".into(),
            ..Default::default()
        })
        .unwrap();
        let request = uuid::Uuid::new_v4().to_string();
        app.steer_agent(&run.run_id, &request, &selected.id, selected.version)
            .unwrap();
        app.save_agent_prompt_templates(super::super::prompts::AgentPromptTemplates {
            steer: "Later {{comment}}".into(),
            ..Default::default()
        })
        .unwrap();
        app.steer_agent(&run.run_id, &request, &selected.id, selected.version)
            .unwrap();
        let delivery = claim(&app.writer().unwrap().store.connection, &run.run_id)
            .unwrap()
            .unwrap();
        assert_eq!(delivery.body, format!("Frozen {} suffix", selected.body));
        assert_eq!(delivery.receipt.message_version, selected.version);
        assert!(
            claim(&app.writer().unwrap().store.connection, &run.run_id)
                .unwrap()
                .is_none()
        );
    }

    /// SPEC-016 DD-13a: a session that reported no message delivery refuses steering with the
    /// recorded reason; a capable one registers its live turn.
    #[test]
    fn a_session_without_message_delivery_refuses_with_its_reason() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        run.status = AgentRunStatus::Running;
        run.requested_model.provider = ProviderKind::ClaudeCode;
        {
            let state = app.writer().unwrap();
            persistence::save(&state.store.connection, &run).unwrap();
            record_session(
                &state.store.connection,
                &run,
                &["interrupt_receipt_v1".into()],
                "session",
                &run.run_id,
            )
            .unwrap();
            // A later snapshot save keeps the recorded reason.
            persistence::save(&state.store.connection, &run).unwrap();
        }
        let message = app
            .latest_human_message(&run.conversation_id)
            .unwrap()
            .unwrap();
        let prepared = PreparedSteering::prepare(&app.core, &run.run_id).unwrap();
        let state = app.writer().unwrap();
        let error = admit(
            &state.store.connection,
            &prepared,
            &run.run_id,
            &uuid::Uuid::new_v4().to_string(),
            posted(&message),
        )
        .err()
        .unwrap();
        assert_eq!(
            error.to_string(),
            WorkbenchError::Conflict(ProviderKind::ClaudeCode.steering_unavailable_reason())
                .to_string()
        );
        state
            .store
            .connection
            .execute(
                &format!(
                    "UPDATE agent_runs SET snapshot=json_remove(snapshot,'{UNAVAILABLE_KEY}')"
                ),
                [],
            )
            .unwrap();
        record_session(
            &state.store.connection,
            &run,
            &["msg_lifecycle_v1".into()],
            "session",
            &run.run_id,
        )
        .unwrap();
        assert!(matches!(
            admit(
                &state.store.connection,
                &prepared,
                &run.run_id,
                &uuid::Uuid::new_v4().to_string(),
                posted(&message),
            )
            .unwrap(),
            SteeringAdmission::Admitted(_)
        ));
    }
}
