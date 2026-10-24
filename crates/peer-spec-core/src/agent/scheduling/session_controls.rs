//! Settlement of explicit session stops. Rust owns stop deadlines and queue continuation.
use super::*;

/// Settles the explicit session stops of `spec`: a stop whose cancellation is confirmed becomes
/// `Cancelled` inside its continuation window and `Skipped` after it; a stop that ended any other
/// way (completion, failure, source recovery) only loses its window and keeps its normal
/// settlement. Commits and publishes `EditingChanged` only when a job changed.
///
/// Returns `true` while a stop holds the queue: its provider or lease is still owned, or a
/// confirmed stop is inside its continuation window.
pub(super) fn settle_stops(state: &WriterSection<'_>, spec: &str) -> Result<bool, WorkbenchError> {
    if !state.store.connection.prepare("SELECT 1 FROM editing_jobs WHERE specification_id=?1 AND session_stop_until IS NOT NULL")?.exists([spec])? { return Ok(false); }
    let tx = rusqlite::Transaction::new_unchecked(
        &state.store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    let jobs: Vec<(String, String, bool)> = tx.prepare("SELECT id,COALESCE(reconciliation_run_id,id),session_stop_until<=julianday('now') FROM editing_jobs WHERE specification_id=?1 AND session_stop_until IS NOT NULL")?.query_map([spec], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?.collect::<Result<_,_>>()?;
    let source_busy: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM source_reservations WHERE specification_id=?1)",
        [spec],
        |r| r.get(0),
    )?;
    let mut holding = false;
    let mut changed = false;
    for (id, target, expired) in jobs {
        let run = persistence::load(&tx, &target)?.ok_or_else(stale)?;
        let lease = ownership::RunLease::acquire(&state.store.directory, &target)?;
        if run.status.is_active() || lease.is_none() {
            holding = true;
            continue;
        }
        if run.status == AgentRunStatus::Stopped && !source_busy {
            let status = if expired { "Skipped" } else { "Cancelled" };
            changed |= tx.execute("UPDATE editing_jobs SET state=?2,version=version+1,diagnostic='Stopped in chat; continue within five seconds or this job is skipped' WHERE id=?1 AND state!=?2", params![id,status])? != 0;
            if expired {
                tx.execute(
                    "UPDATE editing_jobs SET session_stop_until=NULL WHERE id=?1",
                    [&id],
                )?;
                changed = true;
            } else {
                holding = true;
            }
        } else {
            // Completion, failure and source recovery keep their normal settlement/review contracts.
            tx.execute(
                "UPDATE editing_jobs SET session_stop_until=NULL,version=version+1 WHERE id=?1",
                [&id],
            )?;
            changed = true;
        }
    }
    if changed {
        bump_revision(&tx, spec)?;
        tx.commit()?;
        publish_editing(state, spec)?;
    }
    Ok(holding)
}
