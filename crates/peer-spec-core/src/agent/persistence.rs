//! Agent schema and transitions share the workbench's single serialized SQLite writer.
use super::{
    AgentCaptureState, AgentConfiguration, AgentRun, AgentRunStatus, capture::FrozenInput,
    ownership::RunLease,
};
use crate::{WorkbenchError, storage::Store};
use rusqlite::{Connection, OptionalExtension, params};

pub(crate) fn upgrade(store: &Store) -> Result<(), WorkbenchError> {
    let transaction = store.connection.unchecked_transaction()?;
    transaction.execute_batch("CREATE TABLE agent_settings (id INTEGER PRIMARY KEY CHECK(id=1), configuration TEXT NOT NULL);
    CREATE TABLE agent_contexts (conversation_id TEXT PRIMARY KEY REFERENCES conversations(id), context_id TEXT NOT NULL, provider_thread_id TEXT);
    CREATE TABLE agent_runs (ordinal INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE, conversation_id TEXT NOT NULL REFERENCES conversations(id), snapshot TEXT NOT NULL);
    CREATE INDEX agent_runs_conversation ON agent_runs(conversation_id,ordinal);
    CREATE TABLE agent_captures (run_id TEXT PRIMARY KEY, manifest TEXT NOT NULL,digest TEXT NOT NULL);
    CREATE TABLE agent_answers (run_id TEXT NOT NULL REFERENCES agent_runs(id),request_id TEXT NOT NULL,answers TEXT NOT NULL,PRIMARY KEY(run_id,request_id));")?;
    transaction.pragma_update(None, "user_version", 8)?;
    transaction.commit()?;
    Ok(())
}
/// v11 retains immutable admission input separately from published source captures.
pub(crate) fn upgrade_admissions(store: &Store) -> Result<(), WorkbenchError> {
    let transaction = store.connection.unchecked_transaction()?;
    transaction.execute_batch("CREATE TABLE agent_admissions (
        run_id TEXT PRIMARY KEY REFERENCES agent_runs(id), input TEXT NOT NULL, digest TEXT NOT NULL);
        CREATE TABLE agent_reservations (
        run_id TEXT PRIMARY KEY REFERENCES agent_runs(id), conversation_id TEXT NOT NULL UNIQUE REFERENCES conversations(id),
        specification_id TEXT NOT NULL REFERENCES specifications(id), owner_id TEXT NOT NULL,
        cancel_requested INTEGER NOT NULL DEFAULT 0 CHECK(cancel_requested IN (0,1)));
        CREATE INDEX agent_reservations_specification ON agent_reservations(specification_id);")?;
    transaction.pragma_update(None, "user_version", 11)?;
    transaction.commit()?;
    Ok(())
}
pub(super) fn admission(
    connection: &Connection,
    run_id: &str,
) -> Result<FrozenInput, WorkbenchError> {
    let (input, digest): (String, String) = connection.query_row(
        "SELECT input,digest FROM agent_admissions WHERE run_id=?1",
        [run_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if crate::files::digest(input.as_bytes()) != digest {
        return Err(WorkbenchError::RecoveryRequired(
            "The immutable agent admission failed verification.".into(),
        ));
    }
    Ok(serde_json::from_str(&input)?)
}
pub(super) fn cancellation_requested(
    connection: &Connection,
    run_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT cancel_requested FROM agent_reservations WHERE run_id=?1",
            [run_id],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(false))
}
pub(super) fn require_reservation(
    connection: &Connection,
    run_id: &str,
    owner: &str,
) -> Result<(), WorkbenchError> {
    let permitted: bool=connection.query_row("SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE run_id=?1 AND owner_id=?2 AND cancel_requested=0)",params![run_id,owner],|row|row.get(0))?;
    if !permitted {
        return Err(WorkbenchError::Conflict(
            "The run no longer owns an uncancelled preparation.".into(),
        ));
    }
    Ok(())
}

pub(super) fn configuration(
    connection: &Connection,
) -> Result<Option<AgentConfiguration>, WorkbenchError> {
    connection
        .query_row(
            "SELECT configuration FROM agent_settings WHERE id=1",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .map(|value| serde_json::from_str(&value).map_err(Into::into))
        .transpose()
}
pub(super) fn load(connection: &Connection, id: &str) -> Result<Option<AgentRun>, WorkbenchError> {
    connection
        .query_row("SELECT snapshot FROM agent_runs WHERE id=?1", [id], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
        .map(|value| serde_json::from_str(&value).map_err(Into::into))
        .transpose()
}
pub(super) fn save(connection: &Connection, run: &AgentRun) -> Result<(), WorkbenchError> {
    let transaction = if connection.is_autocommit() {
        Some(connection.unchecked_transaction()?)
    } else {
        None
    };
    connection.execute(
        "UPDATE agent_runs SET snapshot=?2 WHERE id=?1",
        params![run.run_id, serde_json::to_string(run)?],
    )?;
    if !run.status.is_active() {
        connection.execute(
            "DELETE FROM agent_reservations WHERE run_id=?1",
            [&run.run_id],
        )?;
    }
    if let Some(transaction) = transaction {
        transaction.commit()?;
    }
    Ok(())
}
/// Recovery never interrupts a live lease owner or starts a provider. Unowned activity is retained
/// as Interrupted; only incomplete application-owned capture files may be discarded.
pub(crate) fn recover(store: &Store) -> Result<(), WorkbenchError> {
    let transaction = rusqlite::Transaction::new_unchecked(
        &store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    let snapshots = {
        let mut query = transaction.prepare("SELECT snapshot FROM agent_runs WHERE json_extract(snapshot,'$.status') IN ('Preparing','Running','WaitingForAnswers') ORDER BY ordinal")?;
        query
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?
    };
    let mut leases = Vec::new();
    for snapshot in snapshots {
        let mut run: AgentRun = serde_json::from_str(&snapshot)?;
        if !run.status.is_active() {
            continue;
        }
        let Some(lease) = RunLease::acquire(&store.directory, &run.run_id)? else {
            continue;
        };
        if run.capture == AgentCaptureState::Pending {
            super::capture::discard_pending(&store.directory, &run.run_id)?;
        }
        run.status = AgentRunStatus::Interrupted;
        run.question_request = None;
        run.error=Some("The run owner stopped before a confirmed outcome. Its admitted input is retained; a retry returns this outcome without recapturing or restarting.".into());
        save(&transaction, &run)?;
        leases.push(lease);
    }
    transaction.commit()?;
    Ok(())
}
