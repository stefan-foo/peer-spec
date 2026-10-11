//! Specification-owned provider continuity rotates from verified receipts without copying private chat history.
use super::*;
/// Returns a specification-owned context without changing an originating chat's Ask continuity.
pub(crate) fn worker_context(
    state: &WriterSection<'_>,
    run_id: &str,
    configuration: &AgentConfiguration,
) -> Result<Option<String>, WorkbenchError> {
    let row: Option<(String, String)> = state
        .store
        .connection
        .query_row(
            "SELECT specification_id,mode FROM editing_jobs WHERE id=?1",
            [run_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((id, mode)) = row else {
        return Ok(None);
    };
    if mode != "SingleWorker" {
        return Ok(None);
    }
    let frozen = persistence::admission(&state.store.connection, run_id)?;
    let desired = serde_json::to_string(configuration)?;
    let (context,saved):(Option<String>,Option<String>)=state.store.connection.query_row("SELECT worker_context_id,worker_configuration FROM editing_specs WHERE specification_id=?1",[&id],|r|Ok((r.get(0)?,r.get(1)?)))?;
    let rotates = frozen.fresh_worker_context() || saved.as_ref() != Some(&desired);
    if rotates
        && !frozen.fresh_worker_context()
        && let Some(current) = &context
    {
        let uncertain:bool=state.store.connection.query_row("SELECT EXISTS(SELECT 1 FROM agent_continuity WHERE context_id=?1 AND pending_run_id IS NOT NULL)",[current],|r|r.get(0))?;
        if uncertain {
            return Err(super::continuity::refused());
        }
    }
    let context = if rotates {
        uuid::Uuid::new_v4().to_string()
    } else {
        context.unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
    };
    if rotates {
        state.store.connection.execute(
            "INSERT INTO editing_context_events(specification_id,run_id,kind) VALUES(?1,?2,?3)",
            params![
                id,
                run_id,
                if frozen.fresh_worker_context() {
                    "Fresh context requested"
                } else {
                    "Fresh context for configuration"
                }
            ],
        )?;
    }
    state.store.connection.execute("UPDATE editing_specs SET worker_provider_thread_id=CASE WHEN worker_context_id=?2 THEN worker_provider_thread_id ELSE NULL END,worker_context_id=?2,worker_configuration=?3 WHERE specification_id=?1",params![id,context,desired])?;
    Ok(Some(context))
}
