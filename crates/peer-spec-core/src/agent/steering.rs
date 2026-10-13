//! Explicit posted-comment delivery to an existing live turn. Persistence owns retry identity;
//! the run worker alone claims and sends requests, and recovery never replays uncertain input.
//!
//! Admission commits a `Queued` row (the durable record for receipts and recovery) and then sends
//! a `Command::Steering` wake-up on the run's channel, so the worker claims it promptly instead of
//! polling the database (C-06).
use super::{AgentRun, AgentRunStatus, AgentSteering, AgentSteeringStatus, persistence};
use crate::conversations::DiscussionOwner;
use crate::{CoreState, Workbench, WorkbenchError};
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

/// Exact input captured at admission. Provider IDs are never taken from native selection state.
pub(super) struct Delivery {
    pub receipt: AgentSteering,
    pub body: String,
    pub source_body: String,
    pub thread_id: String,
    pub turn_id: String,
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
        let result = match admit(
            &db,
            &prepared,
            run_id,
            request_id,
            message_id,
            expected_message_version,
        )? {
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

/// The refusal for a turn that is not accepting steering; the comment stays posted.
fn not_accepting() -> WorkbenchError {
    WorkbenchError::Conflict(
        "This turn is not accepting steering. The comment remains posted; no new turn was started."
            .into(),
    )
}

/// Admits one steering request for `run_id` inside the caller's open transaction: an equal retry
/// returns its receipt, a terminal run returns [`SteeringAdmission::Ended`], and an active run that
/// cannot be steered (stopping, waiting for answers or not yet acknowledged) is refused.
pub(super) fn admit(
    db: &Connection,
    prepared: &PreparedSteering,
    run_id: &str,
    request_id: &str,
    message_id: &str,
    expected_message_version: i64,
) -> Result<SteeringAdmission, WorkbenchError> {
    if let Some(receipt) = load(db, request_id)? {
        if receipt.run_id != run_id
            || receipt.message_id != message_id
            || receipt.message_version != expected_message_version
        {
            return Err(WorkbenchError::Conflict(
                "This steering identity belongs to another comment or turn.".into(),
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
    if run.status != AgentRunStatus::Running || persistence::cancellation_requested(db, run_id)? {
        return Err(not_accepting());
    }
    let provider = run.requested_model.provider;
    if provider.steer_turn() == super::Capability::Unavailable {
        return Err(WorkbenchError::Conflict(format!(
            "{} turns cannot be steered yet. The comment remains posted; send it again after the turn ends.",
            provider.display_name()
        )));
    }
    let templates = &prepared.templates;
    let prepared_repository = &prepared.repository;
    {
        let (thread, turn): (String, String) = db
            .query_row(
                "SELECT thread_id,turn_id FROM agent_live_turns WHERE run_id=?1",
                [run_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| {
                WorkbenchError::Conflict(
                    "Wait for the agent to acknowledge the active turn before steering.".into(),
                )
            })?;
        let body: String = db.query_row("SELECT v.body FROM messages m JOIN message_versions v ON v.message_id=m.id AND v.version=m.version WHERE m.id=?1 AND m.conversation_id=?2 AND m.version=?3 AND v.actor='local-human'",params![message_id,run.conversation_id,expected_message_version],|r|r.get(0)).optional()?
            .ok_or_else(|| WorkbenchError::Conflict("The selected human comment changed or belongs to another discussion.".into()))?;
        if body.len() > 256 * 1024 {
            return Err(WorkbenchError::Limit(
                "A steering comment is limited to 256 KiB.".into(),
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
        let body = if templates.steer.contains("{{repository_path}}")
            || templates.steer.contains("{{specification_path}}")
        {
            let repository = match prepared_repository {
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
        db.execute("INSERT INTO agent_steering(request_id,run_id,message_id,message_version,body,thread_id,turn_id,status) VALUES(?1,?2,?3,?4,?5,?6,?7,'Queued')",params![request_id,run_id,message_id,expected_message_version,body,thread,turn])?;
        let result = load(db, request_id)?
            .ok_or_else(|| WorkbenchError::Storage("Steering receipt was not retained.".into()))?;
        Ok(SteeringAdmission::Admitted(result))
    }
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
    let source_body = tx.query_row(
        "SELECT body FROM message_versions WHERE message_id=?1 AND version=?2",
        params![receipt.message_id, receipt.message_version],
        |row| row.get(0),
    )?;
    tx.commit()?;
    Ok(Some(Delivery {
        receipt,
        body,
        source_body,
        thread_id,
        turn_id,
    }))
}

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
        let sent: String = transaction.query_row(
            "SELECT sent_messages FROM agent_continuity WHERE context_id=?1",
            [&run.context_id],
            |r| r.get(0),
        )?;
        let mut messages: Vec<(String, i64)> = serde_json::from_str(&sent)?;
        let version = (receipt.message_id, receipt.message_version);
        if !messages.contains(&version) {
            messages.push(version);
        }
        transaction.execute(
            "UPDATE agent_continuity SET sent_messages=?2 WHERE context_id=?1",
            params![run.context_id, serde_json::to_string(&messages)?],
        )?;
    }
    let status = serde_json::to_value(status)?;
    let changed = transaction.execute(
        "UPDATE agent_steering SET status=?2,detail=?3 WHERE request_id=?1 AND status='Sending'",
        params![id, status.as_str(), detail],
    )?;
    if changed != 1 {
        return Err(WorkbenchError::Conflict(
            "Steering delivery was already reconciled.".into(),
        ));
    }
    transaction.commit()?;
    Ok(())
}

/// Terminal run persistence and owner-loss recovery retire queued work without replaying it.
pub(super) fn finish(db: &Connection, run_id: &str) -> Result<(), WorkbenchError> {
    db.execute("UPDATE agent_steering SET status='Rejected',detail='The turn ended before this comment was sent.' WHERE run_id=?1 AND status='Queued'",[run_id])?;
    db.execute("UPDATE agent_steering SET status='Uncertain',detail='Codex did not acknowledge delivery before the turn ended. This request will not be resent.' WHERE run_id=?1 AND status='Sending'",[run_id])?;
    db.execute("DELETE FROM agent_live_turns WHERE run_id=?1", [run_id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::test_support::ProposalFixture;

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
        assert_eq!(
            app.agent_steering(&sending).unwrap().unwrap().status,
            AgentSteeringStatus::Uncertain
        );
        assert_eq!(
            app.agent_steering(&queued).unwrap().unwrap().status,
            AgentSteeringStatus::Rejected
        );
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
}
