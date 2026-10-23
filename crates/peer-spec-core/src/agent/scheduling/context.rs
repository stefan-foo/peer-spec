//! Specification-owned provider continuity rotates from verified receipts without copying private chat history.
use super::*;

/// The worker context a Single worker job's turn runs in ([`worker_context`]).
pub(crate) struct WorkerContext {
    pub id: String,
    /// The neutral notice of a turn that starts a new provider session on its own: the
    /// configuration changed, or the previous context could not continue. `None` when the turn
    /// continues the context, starts the first one or the person asked for a fresh one.
    pub notice: Option<String>,
}

/// Returns a specification-owned context without changing an originating chat's Ask continuity.
///
/// The worker context rotates when the person asked for a fresh one, when the configuration
/// (provider, model, reasoning) changed, and when the current context cannot continue
/// ([`continuity::unusable`]): a provider context is bound to one provider, and a
/// context fenced by an ended turn or refused by its provider is replaced instead of refusing the
/// job.
pub(crate) fn worker_context(
    state: &WriterSection<'_>,
    run_id: &str,
    configuration: &AgentConfiguration,
) -> Result<Option<WorkerContext>, WorkbenchError> {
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
        Some(current) => continuity::unusable(&state.store.connection, current, run_id)?,
        None => false,
    };
    let reconfigured = saved.as_ref() != Some(&desired);
    let rotates = frozen.fresh_worker_context() || reconfigured || unusable;
    let notice = (rotates && !frozen.fresh_worker_context() && context.is_some())
        .then(|| continuity::new_session_notice(configuration.model.provider));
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
                } else if unusable && !reconfigured {
                    "Fresh context after an ended turn"
                } else {
                    "Fresh context for configuration"
                }
            ],
        )?;
    }
    state.store.connection.execute("UPDATE editing_specs SET worker_provider_thread_id=CASE WHEN worker_context_id=?2 THEN worker_provider_thread_id ELSE NULL END,worker_context_id=?2,worker_configuration=?3 WHERE specification_id=?1",params![id,context,desired])?;
    Ok(Some(WorkerContext {
        id: context,
        notice,
    }))
}
