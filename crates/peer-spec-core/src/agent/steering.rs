//! Explicit posted-comment delivery to an existing live turn. Persistence owns retry identity;
//! the run worker alone claims and sends requests, and recovery never replays uncertain input.
use super::{AgentRun, AgentRunStatus, AgentSteering, AgentSteeringStatus, persistence};
use crate::{Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension, params};

pub(crate) const SCHEMA: &str = "
CREATE TABLE agent_live_turns (
 run_id TEXT PRIMARY KEY REFERENCES agent_runs(id), thread_id TEXT NOT NULL, turn_id TEXT NOT NULL);
CREATE TABLE agent_steering (
 ordinal INTEGER PRIMARY KEY AUTOINCREMENT, request_id TEXT NOT NULL UNIQUE,
 run_id TEXT NOT NULL REFERENCES agent_runs(id), message_id TEXT NOT NULL, message_version INTEGER NOT NULL,
 body TEXT NOT NULL, thread_id TEXT NOT NULL, turn_id TEXT NOT NULL,
 status TEXT NOT NULL CHECK(status IN ('Queued','Sending','Delivered','Rejected','Uncertain')), detail TEXT);
CREATE INDEX agent_steering_run ON agent_steering(run_id, status, ordinal);";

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
        let state = self.state()?;
        let db = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if let Some(receipt) = load(&db, request_id)? {
            if receipt.run_id != run_id
                || receipt.message_id != message_id
                || receipt.message_version != expected_message_version
            {
                return Err(WorkbenchError::Conflict(
                    "This steering identity belongs to another comment or turn.".into(),
                ));
            }
            return Ok(receipt);
        }
        let run = persistence::load(&db, run_id)?
            .ok_or_else(|| WorkbenchError::Unavailable("Agent run is unavailable.".into()))?;
        crate::conversations::deletion::require_live(&db, &run.conversation_id)?;
        if run.status != AgentRunStatus::Running
            || persistence::cancellation_requested(&db, run_id)?
        {
            return Err(WorkbenchError::Conflict("This turn is not accepting steering. The comment remains posted; no new turn was started.".into()));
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
                    "Wait for Codex to acknowledge the active turn before steering.".into(),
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
        let templates = super::prompts::load(&state.store.directory)?;
        let body = if templates.steer.contains("{{repository_path}}")
            || templates.steer.contains("{{specification_path}}")
        {
            let spec = crate::specification(&state, &run.specification_id)?;
            let repository = super::repository::RepositoryContext::resolve(
                &state,
                &spec.id,
                std::path::Path::new(&spec.path),
            )?;
            super::prompts::render(
                &templates.steer,
                &body,
                &repository.root.to_string_lossy(),
                &repository.working_directory.to_string_lossy(),
            )?
        } else {
            super::prompts::render(&templates.steer, &body, "", "")?
        };
        db.execute("INSERT INTO agent_steering(request_id,run_id,message_id,message_version,body,thread_id,turn_id,status) VALUES(?1,?2,?3,?4,?5,?6,?7,'Queued')",params![request_id,run_id,message_id,expected_message_version,body,thread,turn])?;
        let result = load(&db, request_id)?
            .ok_or_else(|| WorkbenchError::Storage("Steering receipt was not retained.".into()))?;
        db.commit()?;
        Ok(result)
    }

    /// Reads a retained receipt without sending, retrying or starting provider activity.
    pub fn agent_steering(
        &self,
        request_id: &str,
    ) -> Result<Option<AgentSteering>, WorkbenchError> {
        load(&self.state()?.store.connection, request_id)
    }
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
            let guard = app.state().unwrap();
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
        let claimed = claim(&app.state().unwrap().store.connection, &run.run_id)
            .unwrap()
            .unwrap();
        assert_eq!(claimed.receipt.request_id, sending);
        app.steer_agent(&run.run_id, &queued, &message.id, message.version)
            .unwrap();
        run.status = AgentRunStatus::Interrupted;
        persistence::save(&app.state().unwrap().store.connection, &run).unwrap();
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
            claim(&app.state().unwrap().store.connection, &run.run_id)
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
            let state = app.state().unwrap();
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
        let delivery = claim(&app.state().unwrap().store.connection, &run.run_id)
            .unwrap()
            .unwrap();
        assert_eq!(delivery.body, format!("Frozen {} suffix", selected.body));
        assert_eq!(delivery.receipt.message_version, selected.version);
        assert!(
            claim(&app.state().unwrap().store.connection, &run.run_id)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn schema_upgrades_preserve_existing_discussion_and_run() {
        for version in [1, 2] {
            let fixture = ProposalFixture::new();
            let app = fixture.app();
            let before = app.list_messages(&fixture.conversation_id, 0).unwrap();
            {
                let guard = app.state().unwrap();
                if version == 1 {
                    guard.store.connection.execute_batch("DROP TABLE agent_steering; DROP TABLE agent_live_turns; ALTER TABLE agent_question_drafts DROP COLUMN resolved;").unwrap();
                }
                guard.store.connection.execute_batch("ALTER TABLE agent_answers DROP COLUMN delivery; ALTER TABLE agent_answers DROP COLUMN message_id; ALTER TABLE conversations DROP COLUMN title_origin; ALTER TABLE specifications DROP COLUMN modified_at; DROP TRIGGER specification_message_activity; DROP TRIGGER specification_resolution_activity; ALTER TABLE specifications DROP COLUMN last_activity_at;").unwrap();
                guard
                    .store
                    .connection
                    .pragma_update(None, "user_version", version)
                    .unwrap();
            }
            drop(app);
            let app = fixture.app();
            assert_eq!(
                app.list_messages(&fixture.conversation_id, 0).unwrap()[0].body,
                before[0].body
            );
            assert_eq!(
                app.agent_run(&fixture.run_id).unwrap().run_id,
                fixture.run_id
            );
            let guard = app.state().unwrap();
            assert_eq!(
                guard
                    .store
                    .connection
                    .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                    .unwrap(),
                5
            );
            assert!(
                guard
                    .store
                    .connection
                    .prepare("SELECT resolved FROM agent_question_drafts")
                    .is_ok()
            );
            assert!(
                guard
                    .store
                    .connection
                    .prepare("SELECT * FROM agent_steering")
                    .is_ok()
            );
        }
    }
}
