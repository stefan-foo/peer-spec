//! One captured-policy reconciliation attempt retains original instructions and refreshes only source.
//! Correspondence failures may trigger it; source authority, bounds and uncertain delivery cannot.
use super::{
    AgentCaptureState, AgentRun, AgentRunStatus, capture, persistence, scheduling::ConflictPolicy,
};
use crate::{Cancellation, CoreState, WorkbenchError};
use rusqlite::{OptionalExtension, params};
use std::sync::{Arc, mpsc};

pub(super) fn execute(
    state: &Arc<CoreState>,
    origin: &AgentRun,
    cancellation: &Cancellation,
) -> Result<(), WorkbenchError> {
    cancellation.check()?;
    let core = state;
    let proposal = {
        let state = core.writer().map_err(|_| {
            WorkbenchError::RecoveryRequired("Workbench storage unavailable.".into())
        })?;
        let identity = capture::identity(&state, origin)?;
        if identity.conflict_policy != ConflictPolicy::ReconcileOverlap
            || identity.reconciliation.is_some()
        {
            return Ok(());
        }
        let proposal: Option<String> = state
            .store
            .connection
            .query_row(
                "SELECT proposal_id FROM agent_result_receipts WHERE run_id=?1",
                [&origin.run_id],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        let Some(proposal) = proposal else {
            return Ok(());
        };
        proposal
    };
    // The eligibility preview reads source files without the writer.
    if !crate::review::permits_agent_reconciliation(core, &proposal)? {
        return Ok(());
    }
    let prepared = {
        let state = core.writer().map_err(|_| {
            WorkbenchError::RecoveryRequired("Workbench storage unavailable.".into())
        })?;
        let tx = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_reconciliation_requests WHERE origin_run_id=?1)",
            [&origin.run_id],
            |r| r.get(0),
        )?;
        if exists {
            return Ok(());
        }
        cancellation.check()?;
        crate::conversations::deletion::require_live(&tx, &origin.conversation_id)?;
        let specification_id = origin.require_specification()?;
        super::scheduling::generation(&state, specification_id)?;
        super::scheduling::require_available(&state, specification_id)?;
        let count: i64 =
            tx.query_row("SELECT COUNT(*) FROM agent_reservations", [], |r| r.get(0))?;
        if count >= 4 {
            return Err(WorkbenchError::Unavailable("Reconciliation has no provider capacity. Original proposal is retained for review.".into()));
        }
        let run_id = uuid::Uuid::new_v4().to_string();
        let lease = super::ownership::RunLease::acquire(&state.store.directory, &run_id)?
            .ok_or_else(|| {
                WorkbenchError::Conflict("Reconciliation identity already owned.".into())
            })?;
        let mut frozen = persistence::admission(&tx, &origin.run_id)?;
        frozen.reconcile(&state, origin, &proposal)?;
        let mut run = origin.clone();
        run.run_id = run_id.clone();
        run.context_id = uuid::Uuid::new_v4().to_string();
        run.status = AgentRunStatus::Preparing;
        run.capture = AgentCaptureState::Pending;
        run.error = None;
        run.provisional_text = String::new();
        run.question_request = None;
        tx.execute(
            "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
            params![run_id, run.conversation_id, serde_json::to_string(&run)?],
        )?;
        let input = serde_json::to_string(&frozen)?;
        tx.execute(
            "INSERT INTO agent_admissions(run_id,input,digest) VALUES(?1,?2,?3)",
            params![run_id, input, crate::files::digest(input.as_bytes())],
        )?;
        tx.execute("INSERT INTO agent_reconciliation_requests(origin_run_id,proposal_id,run_id) VALUES(?1,?2,?3)",params![origin.run_id,proposal,run_id])?;
        // The replacement has a fresh personal context; neither the original Ask nor worker transcript is copied.
        // A private binding is selected by continuity through the reconciliation receipt below.
        tx.execute("INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id,editing_worker) VALUES(?1,?2,?3,?4,1)",params![run_id,run.conversation_id,run.specification_id,lease.token])?;
        tx.execute("UPDATE editing_jobs SET reconciliation_run_id=?2,reconciliation_proposal_id=?3 WHERE id=?1",params![origin.run_id,run_id,proposal])?;
        tx.commit()?;
        persistence::publish_run(&state, &run_id)?;
        (run, frozen, state.store.directory.clone(), lease)
    };
    let (run, input, directory, lease) = prepared;
    let (_sender, receiver) = mpsc::sync_channel(4);
    // The attempt's fresh context gets its own workspace, synchronized at preparation (SPEC-016
    // DD-02 step 4); it has no record to reserve before then.
    let owner = super::workspace::WorkspaceOwner::Reconciliation(run.run_id.clone());
    super::prepare_run(
        state.clone(),
        run,
        input,
        Some(owner),
        directory,
        lease,
        cancellation.clone(),
        receiver,
    )
}
