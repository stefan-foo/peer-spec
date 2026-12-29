//! Specification-owned provider continuity rotates from verified receipts without copying private chat history.
use super::*;

/// Returns a specification-owned context without changing an originating chat's Ask continuity.
///
/// The worker context rotates when the person asked for a fresh one, when the provider changed (a
/// provider context is bound to one provider) and when the current context cannot continue
/// ([`continuity::unusable`]): a context fenced by an ended turn or refused by its provider is
/// replaced instead of refusing the job. Another model, reasoning effort or session switch of the
/// same provider continues the context, as a discussion's does; the new configuration is saved.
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
    let unusable = match &context {
        Some(current) => continuity::unusable(
            &state.store.connection,
            continuity::Owner::Worker(&id),
            current,
            Some(run_id),
        )?,
        None => false,
    };
    let saved_provider = saved
        .as_deref()
        .map(serde_json::from_str::<AgentConfiguration>)
        .transpose()?
        .map(|saved| saved.model.provider);
    let other_provider = saved_provider != Some(configuration.model.provider);
    let rotates = frozen.fresh_worker_context() || other_provider || unusable;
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
                } else if unusable && !other_provider {
                    "Fresh context after an ended turn"
                } else {
                    "Fresh context for provider"
                }
            ],
        )?;
    }
    state.store.connection.execute("UPDATE editing_specs SET worker_provider_thread_id=CASE WHEN worker_context_id=?2 THEN worker_provider_thread_id ELSE NULL END,worker_context_id=?2,worker_configuration=?3 WHERE specification_id=?1",params![id,context,desired])?;
    Ok(Some(context))
}

/// Records that the provider compacted the worker context of `run` by itself. Nothing for a run in
/// another context.
pub(in crate::agent) fn worker_context_compacted(
    connection: &rusqlite::Connection,
    run: &super::AgentRun,
) -> Result<(), WorkbenchError> {
    connection.execute(
        "INSERT INTO editing_context_events(specification_id,run_id,kind)
         SELECT specification_id,id,'Provider compacted context' FROM editing_jobs
         WHERE id=?1 AND mode='SingleWorker'",
        [&run.run_id],
    )?;
    Ok(())
}
