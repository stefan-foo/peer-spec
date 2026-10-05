//! One owned dispatcher per specification, fair provider admission and verified predecessor settlement.
use super::*;
/// Core owns only explicitly authorized live queue lifetimes; drop cancels and joins dispatchers.
#[derive(Default)]
pub(crate) struct SchedulingRuntime {
    tasks: Mutex<HashMap<String, QueueTask>>,
}
/// One dispatcher retains a specification OS lease; it exits when paused, empty or blocked.
struct QueueTask {
    cancellation: Cancellation,
    thread: JoinHandle<()>,
}
impl SchedulingRuntime {
    pub(crate) fn stop_and_join(&self) -> Result<(), WorkbenchError> {
        let mut tasks = crate::execution::recover_lock(&self.tasks);
        for task in tasks.values() {
            task.cancellation.cancel();
        }
        for (_, task) in tasks.drain() {
            task.thread.join().map_err(|_| {
                WorkbenchError::RecoveryRequired("Editing dispatcher stopped unexpectedly.".into())
            })?;
        }
        Ok(())
    }
}
impl Drop for SchedulingRuntime {
    /// Cancels and joins every dispatcher, also after a panic poisoned the task map: dispatchers
    /// write to the store, so none is ever detached.
    fn drop(&mut self) {
        let tasks = self
            .tasks
            .get_mut()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for task in tasks.values() {
            task.cancellation.cancel();
        }
        for (_, task) in tasks.drain() {
            let _ = task.thread.join();
        }
    }
}
impl Workbench {
    pub(super) fn wake_editing_queue(&self, id: &str) -> Result<(), WorkbenchError> {
        // Entries are revalidated below (finished threads are dropped), so a poisoned map is usable.
        let mut tasks = crate::execution::recover_lock(&self.scheduling.tasks);
        tasks.retain(|_, task| !task.thread.is_finished());
        if tasks.contains_key(id) {
            return Ok(());
        }
        let core = self.core.clone();
        let agents = self.agents.clone();
        let data_directory = self.data_directory.clone();
        let spec = id.to_owned();
        let cancellation = Cancellation::new();
        let stop = cancellation.clone();
        let thread = std::thread::Builder::new()
            .name("peer-editing-queue".into())
            .spawn(move || {
                let app = Workbench { core, agents, scheduling: SchedulingRuntime::default(), data_directory };
                let directory = app.core.directory().to_path_buf();
                let _lease = match super::ownership::RunLease::acquire(&directory, &spec) {
                    Ok(Some(lease)) => lease,
                    _ => return,
                };
                while stop.check().is_ok() {
                    match app.dispatch_editing_head(&spec) {
                        Ok(true) => std::thread::sleep(std::time::Duration::from_millis(150)),
                        Ok(false) => return,
                        Err(error) => {
                            if let Ok(state) = app.writer() {
                                if let Ok(generation) = generation(&state, &spec) {
                                    let _ = state.store.connection.execute(
                                        "UPDATE editing_specs SET paused=1,reason=?2,revision=revision+1 WHERE specification_id=?1 AND generation=?3",
                                        params![spec, error.to_string(), generation],
                                    );
                                }
                            }
                            return;
                        }
                    }
                }
            })?;
        tasks.insert(
            id.into(),
            QueueTask {
                cancellation,
                thread,
            },
        );
        Ok(())
    }
    pub(super) fn dispatch_editing_head(&self, id: &str) -> Result<bool, WorkbenchError> {
        let next = {
            let state = self.writer()?;
            generation(&state, id)?;
            persistence::recover(&state.store)?;
            settle_mode_transition(&state.store, id)?;
            let mut view = activity(&state, id, false)?;
            if view.paused {
                return Ok(false);
            }
            let tx = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let queued_ids = tx
                .prepare("SELECT id FROM editing_jobs WHERE specification_id=?1")?
                .query_map([id], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            view.jobs.retain(|j| queued_ids.contains(&j.job_id));
            // Explicitly bypassed requests retain their logical job for dependency provenance.
            // Their parallel review/failure must not become an ordered predecessor barrier.
            for job in view
                .jobs
                .iter()
                .filter(|j| j.mode == EditingMode::ParallelSessions)
            {
                let changed = tx.execute(
                    "UPDATE editing_jobs SET state=?2,version=version+1 WHERE id=?1 AND state!=?2",
                    params![job.job_id, encoded(&job.state)?],
                )?;
                if changed != 0 {
                    tx.execute(
                        "UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?1",
                        [id],
                    )?;
                }
            }
            view.jobs
                .retain(|j| j.mode != EditingMode::ParallelSessions);
            for job in &mut view.jobs {
                if job.state == EditingJobState::Running
                    || job.state == EditingJobState::WaitingForReview
                    || job.state == EditingJobState::NeedsClarification
                {
                    if job.run.status.is_active() {
                        return Ok(true);
                    }
                    if super::ownership::RunLease::acquire(&state.store.directory, &job.job_id)?
                        .is_none()
                    {
                        return Ok(true);
                    }
                    let settled = settlement(&state, job)?;
                    if settled != job.state {
                        tx.execute(
                            "UPDATE editing_jobs SET state=?2,version=version+1 WHERE id=?1",
                            params![job.job_id, encoded(&settled)?],
                        )?;
                        tx.execute(
                        "UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?1",
                        [id],
                    )?;
                    }
                    if settled == EditingJobState::WaitingForReview {
                        tx.commit()?;
                        return Ok(true);
                    }
                    if !matches!(
                        settled,
                        EditingJobState::Applied
                            | EditingJobState::AlreadySatisfied
                            | EditingJobState::NoChanges
                    ) {
                        let receipt = source_receipt(&state, job, settled)?;
                        tx.execute("INSERT OR REPLACE INTO editing_worker_receipts(job_id,receipt) VALUES(?1,?2)",params![job.job_id,serde_json::to_string(&receipt)?])?;
                        tx.execute(
                            "UPDATE editing_specs SET paused=1,reason=?2 WHERE specification_id=?1",
                            params![id, format!("Predecessor needs attention: {:?}", settled)],
                        )?;
                        tx.commit()?;
                        settle_mode_transition(&state.store, id)?;
                        return Ok(false);
                    }
                    job.state = settled;
                    tx.execute("INSERT INTO editing_context_events(specification_id,run_id,kind) VALUES(?1,?2,'Job settled')",params![id,job.run.run_id])?;
                    let receipt = source_receipt(&state, job, settled)?;
                    tx.execute("INSERT OR REPLACE INTO editing_worker_receipts(job_id,receipt) VALUES(?1,?2)",params![job.job_id,serde_json::to_string(&receipt)?])?;
                }
            }
            if view.jobs.iter().any(|j| {
                matches!(
                    j.state,
                    EditingJobState::Failed
                        | EditingJobState::Rejected
                        | EditingJobState::Cancelled
                        | EditingJobState::RecoveryRequired
                        | EditingJobState::NeedsClarification
                )
            }) {
                tx.execute("UPDATE editing_specs SET paused=1,reason='Predecessor needs attention' WHERE specification_id=?1",[id])?;
                tx.commit()?;
                return Ok(false);
            }
            let Some(job) = view.jobs.iter().find(|j| {
                matches!(
                    j.state,
                    EditingJobState::Queued | EditingJobState::NeedsResubmission
                )
            }) else {
                tx.commit()?;
                settle_mode_transition(&state.store, id)?;
                return Ok(false);
            };
            if job.mode != view.effective_mode {
                tx.execute("UPDATE editing_jobs SET state='NeedsResubmission',version=version+1 WHERE id=?1 AND state!='NeedsResubmission'",[&job.job_id])?;
                tx.execute("UPDATE editing_specs SET paused=1,reason='Waiting request needs explicit resubmission for this editing mode',revision=revision+1 WHERE specification_id=?1",[id])?;
                tx.commit()?;
                return Ok(false);
            }
            if let Some(required) = &job.requires_job_id {
                let prerequisite: EditingJobState = decoded(tx.query_row(
                    "SELECT state FROM editing_jobs WHERE id=?1 AND specification_id=?2",
                    params![required, id],
                    |r| r.get(0),
                )?)?;
                if !prerequisite.fulfilled() {
                    tx.execute("UPDATE editing_specs SET paused=1,reason='A required predecessor result is not fulfilled',revision=revision+1 WHERE specification_id=?1",[id])?;
                    tx.commit()?;
                    return Ok(false);
                }
            }
            require_available(&state, id)?;
            crate::conversations::deletion::require_live(&tx, &job.conversation_id)?;
            crate::review::require_no_reservation(&state.store.connection, id)?;
            let (count,busy):(i64,bool)=tx.query_row("SELECT (SELECT COUNT(*) FROM agent_reservations),EXISTS(SELECT 1 FROM agent_reservations r JOIN agent_admissions a ON a.run_id=r.run_id WHERE (r.conversation_id=?1 AND r.editing_worker=CASE WHEN (SELECT mode FROM editing_jobs WHERE id=?3)='SingleWorker' THEN 1 ELSE 0 END) OR (r.specification_id=?2 AND json_extract(a.input,'$.manifest.action.intent')='RequestEdit'))",params![job.conversation_id,id,job.job_id],|r|Ok((r.get(0)?,r.get(1)?)))?;
            if count >= 4 || busy {
                tx.commit()?;
                return Ok(true);
            }
            // Round-robin eligible specification heads; blocked review/recovery heads do not take turns.
            let first: Option<String> = tx.query_row("SELECT e.specification_id FROM editing_specs e WHERE e.paused=0 AND EXISTS(SELECT 1 FROM editing_jobs j WHERE j.specification_id=e.specification_id AND j.state IN('Queued','NeedsResubmission') AND j.mode=e.effective_mode AND (j.requires_job_id IS NULL OR EXISTS(SELECT 1 FROM editing_jobs p WHERE p.id=j.requires_job_id AND p.state IN('Applied','AlreadySatisfied')))) AND NOT EXISTS(SELECT 1 FROM editing_jobs j WHERE j.specification_id=e.specification_id AND j.mode!='ParallelSessions' AND j.state IN('Running','WaitingForReview','RecoveryRequired','Failed','Cancelled','Rejected','NeedsClarification')) AND NOT EXISTS(SELECT 1 FROM source_reservations s WHERE s.specification_id=e.specification_id) AND NOT EXISTS(SELECT 1 FROM agent_reservations a JOIN agent_admissions i ON i.run_id=a.run_id WHERE a.specification_id=e.specification_id AND json_extract(i.input,'$.manifest.action.intent')='RequestEdit') AND NOT EXISTS(SELECT 1 FROM specifications s JOIN projects p ON p.id=s.project_id WHERE s.id=e.specification_id AND p.opened=0) ORDER BY e.last_dispatch_order,e.specification_id LIMIT 1",[],|r|r.get(0)).optional()?;
            if first.as_deref().is_some_and(|first| first != id) {
                tx.commit()?;
                return Ok(true);
            }
            tx.execute("UPDATE editing_specs SET last_dispatch_order=(SELECT MAX(last_dispatch_order)+1 FROM editing_specs) WHERE specification_id=?1",[id])?;
            let mut frozen = persistence::admission(&tx, &job.job_id)?;
            frozen.dispatch_generation(view.generation);
            if job.mode == EditingMode::SingleWorker {
                let receipts=tx.prepare("SELECT receipt FROM editing_worker_receipts r JOIN editing_jobs j ON j.id=r.job_id WHERE j.specification_id=?1 ORDER BY j.ordinal DESC LIMIT 20")?.query_map([id],|r|r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
                frozen.include_worker_checkpoint(
                    receipts
                        .into_iter()
                        .map(|s| serde_json::from_str(&s))
                        .collect::<Result<Vec<_>, _>>()?,
                );
            }
            tx.execute("UPDATE editing_jobs SET state='Running',generation=?2,version=version+1 WHERE id=?1 AND state IN('Queued','NeedsResubmission')",params![job.job_id,view.generation])?;
            tx.execute(
                "UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?1",
                [id],
            )?;
            tx.commit()?;
            Some((job.clone(), frozen))
        };
        if let Some((job, frozen)) = next {
            let identity = frozen.identity();
            if let Err(error) = self.begin_captured_action(
                &job.conversation_id,
                &job.job_id,
                job.run.captured_message_version,
                identity.selected_refinement_proposal_id.as_deref(),
                (
                    AgentActionIntent::RequestEdit,
                    &identity.action.trigger_message_id,
                ),
                Some(frozen),
                None,
            ) {
                let state = self.writer()?;
                // Capacity may change after the short claim transaction. An unstarted admission remains retryable.
                if persistence::load(&state.store.connection, &job.job_id)?
                    .is_some_and(|r| r.status == AgentRunStatus::Queued)
                    && matches!(error, WorkbenchError::AgentCapacity(_))
                {
                    state.store.connection.execute(
                        "UPDATE editing_jobs SET state='Queued',version=version+1 WHERE id=?1",
                        [&job.job_id],
                    )?;
                    return Ok(true);
                }
                state.store.connection.execute("UPDATE editing_jobs SET state='Failed',diagnostic=?2,version=version+1 WHERE id=?1",params![job.job_id,error.to_string()])?;
                if let Some(mut run) = persistence::load(&state.store.connection, &job.job_id)? {
                    if run.status == AgentRunStatus::Queued {
                        run.status = AgentRunStatus::Failed;
                        run.error = Some(error.to_string());
                        persistence::save(&state.store.connection, &run)?;
                    }
                }
                return Err(error);
            }
        }
        Ok(true)
    }
}
