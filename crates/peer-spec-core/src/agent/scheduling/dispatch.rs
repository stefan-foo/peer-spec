//! One owned dispatcher per specification, fair provider admission and verified predecessor settlement.
//!
//! Wake-ups (REQ-050.10, design §3.2): a dispatcher re-checks its queue head when its
//! specification's signal in [`QueueWakeups`] is raised, and otherwise after
//! [`FALLBACK_RECHECK`]. Signals are raised after the commits that can make a head eligible:
//!
//! - every commit that advances the specification's editing revision (admission, resume,
//!   reorder, revision, withdrawal, mode or option changes, job settlement and a queued job's run
//!   reaching a terminal status), through `publish_editing`;
//! - review decisions and source recovery, which release the holds of a waiting job;
//! - released provider capacity: any run reaching a terminal status (its reservation is deleted
//!   in the same commit) raises every dispatcher, and so does every dispatch claim, which changes
//!   the round-robin order of the other specifications.
//!
//! The fallback covers changes no commit of this workbench signals. No dispatcher starts when the
//! workbench opens. Explicit application activation starts retained eligible queues; error holds
//! remain in force. Reading activity or the queue revision never starts or wakes a dispatcher.
use super::*;
use std::time::Duration;

/// How long an idle dispatcher waits for a wake signal before it re-checks its head anyway.
#[cfg(not(test))]
const FALLBACK_RECHECK: Duration = Duration::from_secs(5);
/// Longer than any test's bound, so a test observes a wake-up rather than the fallback.
#[cfg(test)]
const FALLBACK_RECHECK: Duration = Duration::from_secs(60);

/// Core owns only explicitly authorized live queue lifetimes; drop cancels and joins dispatchers.
#[derive(Default)]
pub(crate) struct SchedulingRuntime {
    tasks: Mutex<HashMap<String, QueueTask>>,
}
/// One dispatcher retains a specification OS lease; it exits when paused, empty or blocked.
struct QueueTask {
    cancellation: Cancellation,
    signal: Arc<QueueSignal>,
    thread: JoinHandle<()>,
}

/// The wake signals of the running queue dispatchers, keyed by specification, and the diagnostics
/// of dispatchers that could not record why they stopped.
///
/// Ownership: part of the workbench's shared core state, so command paths, run workers and review
/// raise the same signals. Lock order: a leaf; no other lock is taken while its maps are held,
/// and signals are raised after the map lock is released.
#[derive(Default)]
pub(crate) struct QueueWakeups {
    signals: Mutex<HashMap<String, Arc<QueueSignal>>>,
    failures: Mutex<HashMap<String, String>>,
}

/// One dispatcher's wake signal.
///
/// Invariant: once `exited` is set the dispatcher takes no further pass, so raising the signal
/// reports `false` and the caller starts a new dispatcher instead.
#[derive(Default)]
struct QueueSignal {
    state: Mutex<SignalState>,
    changed: Condvar,
}

#[derive(Default)]
struct SignalState {
    raised: bool,
    /// The dispatcher is between passes, waiting for this signal or the fallback.
    waiting: bool,
    exited: bool,
}

impl QueueSignal {
    /// Asks for another pass. Returns `false` when the dispatcher has already exited.
    fn raise(&self) -> bool {
        let mut state = crate::execution::recover_lock(&self.state);
        if state.exited {
            return false;
        }
        state.raised = true;
        drop(state);
        self.changed.notify_all();
        true
    }

    /// Consumes a pending raise before a pass, so the pass observes every commit before it.
    fn begin_pass(&self) {
        crate::execution::recover_lock(&self.state).raised = false;
    }

    /// Waits until the signal is raised or `timeout` passes.
    fn wait(&self, timeout: Duration) {
        let mut state = crate::execution::recover_lock(&self.state);
        state.waiting = true;
        self.changed.notify_all();
        let deadline = std::time::Instant::now() + timeout;
        while !state.raised {
            let now = std::time::Instant::now();
            if now >= deadline {
                break;
            }
            state = match self.changed.wait_timeout(state, deadline - now) {
                Ok((state, _)) => state,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
        state.waiting = false;
    }

    /// Marks the dispatcher as exited unless a raise arrived since its last pass began. Returns
    /// whether it exited.
    fn exit_unless_raised(&self) -> bool {
        let mut state = crate::execution::recover_lock(&self.state);
        if state.raised {
            return false;
        }
        state.exited = true;
        true
    }

    fn exit(&self) {
        crate::execution::recover_lock(&self.state).exited = true;
        self.changed.notify_all();
    }
}

impl QueueWakeups {
    /// Wakes the dispatcher of `id`, if one is running. Never starts one.
    pub(crate) fn raise(&self, id: &str) {
        let signal = crate::execution::recover_lock(&self.signals)
            .get(id)
            .cloned();
        if let Some(signal) = signal {
            signal.raise();
        }
    }

    /// Wakes every running dispatcher, after provider capacity may have been released.
    pub(crate) fn raise_all(&self) {
        let signals: Vec<_> = crate::execution::recover_lock(&self.signals)
            .values()
            .cloned()
            .collect();
        for signal in signals {
            signal.raise();
        }
    }

    fn register(&self, id: &str, signal: &Arc<QueueSignal>) {
        crate::execution::recover_lock(&self.signals).insert(id.to_owned(), signal.clone());
    }

    /// Removes `signal` unless a newer dispatcher of `id` has replaced it.
    fn unregister(&self, id: &str, signal: &Arc<QueueSignal>) {
        let mut signals = crate::execution::recover_lock(&self.signals);
        if signals
            .get(id)
            .is_some_and(|registered| Arc::ptr_eq(registered, signal))
        {
            signals.remove(id);
        }
    }

    /// Why the dispatcher of `id` stopped without recording its pause, if it did.
    pub(crate) fn failure(&self, id: &str) -> Option<String> {
        crate::execution::recover_lock(&self.failures)
            .get(id)
            .cloned()
    }

    fn record_failure(&self, id: &str, diagnostic: String) {
        crate::execution::recover_lock(&self.failures).insert(id.to_owned(), diagnostic);
    }

    fn clear_failure(&self, id: &str) {
        crate::execution::recover_lock(&self.failures).remove(id);
    }

    /// Waits until the dispatcher of `id` finished a pass and waits for its signal.
    #[cfg(test)]
    pub(crate) fn await_waiting(&self, id: &str, timeout: Duration) -> bool {
        let Some(signal) = crate::execution::recover_lock(&self.signals)
            .get(id)
            .cloned()
        else {
            return false;
        };
        let state = crate::execution::recover_lock(&signal.state);
        let (state, _) = match signal
            .changed
            .wait_timeout_while(state, timeout, |state| !state.waiting && !state.exited)
        {
            Ok(result) => result,
            Err(poisoned) => poisoned.into_inner(),
        };
        state.waiting
    }
}

/// Marks a dispatcher exited and removes its signal when its thread ends, also by a panic.
struct DispatcherExit<'a> {
    wakeups: &'a QueueWakeups,
    id: &'a str,
    signal: &'a Arc<QueueSignal>,
}
impl Drop for DispatcherExit<'_> {
    fn drop(&mut self) {
        self.signal.exit();
        self.wakeups.unregister(self.id, self.signal);
    }
}

/// The outcome of one short claim transaction on a queue head.
enum HeadClaim {
    /// Nothing to dispatch now; the dispatcher exits (paused, empty or blocked).
    Idle,
    /// The head waits for a running job, review, capacity or its round-robin turn.
    Wait,
    /// The head job was claimed as running; admit it to a provider.
    Dispatch(Box<(EditingJob, capture::FrozenInput)>),
}

impl SchedulingRuntime {
    /// Dispatchers this runtime started and has not yet joined.
    #[cfg(test)]
    pub(super) fn dispatchers(&self) -> usize {
        crate::execution::recover_lock(&self.tasks).len()
    }

    /// Signals every dispatcher to stop after its current pass, without waiting (shutdown runs on
    /// the control lane). [`Self::join_finished`] joins them.
    pub(crate) fn stop(&self) {
        for task in crate::execution::recover_lock(&self.tasks).values() {
            task.cancellation.cancel();
            task.signal.raise();
        }
    }

    /// Joins every dispatcher that has finished and reports whether none remains. Never waits for
    /// a running one.
    pub(crate) fn join_finished(&self) -> Result<bool, WorkbenchError> {
        let mut tasks = crate::execution::recover_lock(&self.tasks);
        let finished: Vec<String> = tasks
            .iter()
            .filter(|(_, task)| task.thread.is_finished())
            .map(|(spec, _)| spec.clone())
            .collect();
        for spec in finished {
            if let Some(task) = tasks.remove(&spec) {
                task.thread.join().map_err(|_| {
                    WorkbenchError::RecoveryRequired(
                        "Editing dispatcher stopped unexpectedly.".into(),
                    )
                })?;
            }
        }
        Ok(tasks.is_empty())
    }

    #[cfg(test)]
    pub(crate) fn stop_and_join(&self) -> Result<(), WorkbenchError> {
        let mut tasks = crate::execution::recover_lock(&self.tasks);
        for task in tasks.values() {
            task.cancellation.cancel();
            task.signal.raise();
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
            task.signal.raise();
        }
        for (_, task) in tasks.drain() {
            // A dispatcher that panicked has nothing left to stop; joining only reaps it.
            let _ = task.thread.join();
        }
    }
}
impl Workbench {
    /// Starts retained queues after application setup, including queued submissions from earlier launches.
    /// Error holds remain durable. Dispatch rechecks ownership, source safety and uncertain provider outcomes.
    /// Repeated calls reuse each specification's owned lifetime and never replay a completed admission.
    pub fn start_editing_queues(&self) -> Result<(), WorkbenchError> {
        let ids = {
            let state = self.writer()?;
            state.store.connection.prepare(
                "SELECT e.specification_id FROM editing_specs e WHERE EXISTS(SELECT 1 FROM editing_jobs j WHERE j.specification_id=e.specification_id AND (j.session_stop_until IS NOT NULL OR j.state IN('Queued','Running','WaitingForReview','NeedsResubmission','RecoveryRequired','Failed','Rejected','NeedsClarification'))) AND NOT EXISTS(SELECT 1 FROM specifications s JOIN projects p ON p.id=s.project_id WHERE s.id=e.specification_id AND p.opened=0)",
            )?.query_map([], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?
        };
        for id in ids {
            self.wake_editing_queue(&id)?;
        }
        Ok(())
    }
    /// Starts the dispatcher of `id`, or wakes the running one. Called only by commands that
    /// authorize dispatch (admission and resume).
    pub(in crate::agent) fn wake_editing_queue(&self, id: &str) -> Result<(), WorkbenchError> {
        // Entries are revalidated below (exited dispatchers are joined), so a poisoned map is usable.
        let mut tasks = crate::execution::recover_lock(&self.scheduling.tasks);
        if tasks.get(id).is_some_and(|task| task.signal.raise()) {
            return Ok(());
        }
        let mut exited: Vec<String> = tasks
            .iter()
            .filter(|(_, task)| task.thread.is_finished())
            .map(|(spec, _)| spec.clone())
            .collect();
        if tasks.contains_key(id) && !exited.iter().any(|spec| spec == id) {
            exited.push(id.to_owned());
        }
        for spec in exited {
            if let Some(task) = tasks.remove(&spec) {
                // The dispatcher has exited or is returning: it takes no further pass and no lock
                // this map's holder could hold, so the join is short.
                task.thread.join().map_err(|_| {
                    WorkbenchError::RecoveryRequired(
                        "Editing dispatcher stopped unexpectedly.".into(),
                    )
                })?;
            }
        }
        let core = self.core.clone();
        let agents = self.agents.clone();
        let data_directory = self.data_directory.clone();
        let spec = id.to_owned();
        let cancellation = Cancellation::new();
        let stop = cancellation.clone();
        let signal = Arc::new(QueueSignal::default());
        let thread_signal = signal.clone();
        core.queue_wakeups().register(id, &signal);
        let spawned = std::thread::Builder::new()
            .name("peer-editing-queue".into())
            .spawn(move || {
                let app = Workbench {
                    core,
                    agents,
                    scheduling: SchedulingRuntime::default(),
                    data_directory,
                };
                app.run_dispatcher(&spec, &stop, &thread_signal);
            });
        let thread = match spawned {
            Ok(thread) => thread,
            Err(error) => {
                signal.exit();
                self.core.queue_wakeups().unregister(id, &signal);
                return Err(error.into());
            }
        };
        tasks.insert(
            id.into(),
            QueueTask {
                cancellation,
                signal,
                thread,
            },
        );
        Ok(())
    }

    /// Bounds the next wait by an explicit session-stop deadline; normal queue waits remain event driven.
    /// An expired stop whose provider still owns the run is rechecked until cancellation is confirmed.
    fn next_dispatch_wait(&self, specification_id: &str) -> Result<Duration, WorkbenchError> {
        let reads = self.core.reads()?;
        let remaining: Option<f64> = reads.query_row(
            "SELECT MIN((session_stop_until-julianday('now'))*86400.0) FROM editing_jobs WHERE specification_id=?1 AND session_stop_until IS NOT NULL",
            [specification_id], |row| row.get(0),
        )?;
        match remaining {
            None => Ok(FALLBACK_RECHECK),
            Some(seconds) if seconds.is_finite() => {
                Ok(Duration::from_secs_f64(seconds.max(0.1)).min(FALLBACK_RECHECK))
            }
            Some(_) => Err(WorkbenchError::RecoveryRequired(
                "The stored session-stop deadline is invalid.".into(),
            )),
        }
    }

    /// The dispatcher thread's loop: one pass per raise (or fallback interval) while the head
    /// waits, exit when the queue is idle, and pause the queue after a failed dispatch.
    fn run_dispatcher(&self, spec: &str, stop: &Cancellation, signal: &Arc<QueueSignal>) {
        let _exit = DispatcherExit {
            wakeups: self.core.queue_wakeups(),
            id: spec,
            signal,
        };
        let directory = self.core.directory().to_path_buf();
        let _lease = match super::ownership::RunLease::acquire(&directory, spec) {
            Ok(Some(lease)) => lease,
            // Another process's dispatcher owns this queue.
            Ok(None) => return,
            Err(error) => {
                self.report_stopped_dispatch(spec, &error);
                return;
            }
        };
        while !stop.is_cancelled() {
            signal.begin_pass();
            match self.dispatch_editing_head(spec) {
                Ok(true) => match self.next_dispatch_wait(spec) {
                    Ok(wait) => signal.wait(wait),
                    Err(error) => {
                        self.pause_after_failed_dispatch(spec, &error);
                        return;
                    }
                },
                Ok(false) => {
                    if signal.exit_unless_raised() {
                        return;
                    }
                }
                Err(error) => {
                    self.pause_after_failed_dispatch(spec, &error);
                    return;
                }
            }
        }
    }

    /// Pauses the queue with the dispatch failure as its reason. If that write fails, the failure
    /// is kept as the queue's dispatch diagnostic and announced as `RecoveryChanged`.
    fn pause_after_failed_dispatch(&self, id: &str, failure: &WorkbenchError) {
        let paused = (|| {
            let state = self.writer()?;
            let generation = generation(&state, id)?;
            state.store.connection.execute(
                "UPDATE editing_specs SET paused=1,reason=?2,revision=revision+1 WHERE specification_id=?1 AND generation=?3",
                params![id, failure.to_string(), generation],
            )?;
            publish_editing(&state, id)
        })();
        if let Err(error) = paused {
            self.report_stopped_dispatch(
                id,
                &WorkbenchError::RecoveryRequired(format!(
                    "The editing queue stopped after a dispatch failure ({failure}), but its pause could not be recorded: {error}"
                )),
            );
        }
    }

    /// Keeps why a dispatcher stopped without a recorded pause and publishes `RecoveryChanged`.
    /// No commit belongs to this notice, so it takes only the feed lock.
    fn report_stopped_dispatch(&self, id: &str, error: &WorkbenchError) {
        self.core
            .queue_wakeups()
            .record_failure(id, error.to_string());
        self.core.changes().publish(ChangeKind::RecoveryChanged {
            specification_id: id.to_owned(),
        });
    }

    /// Why the dispatcher of `specification_id` stopped without recording a pause, if it did since
    /// the queue was last resumed. Announced by a `RecoveryChanged` notice.
    pub fn editing_dispatch_failure(&self, specification_id: &str) -> Option<String> {
        self.core.queue_wakeups().failure(specification_id)
    }

    /// Clears a kept dispatch diagnostic when the user resumes the queue.
    pub(super) fn clear_editing_dispatch_failure(&self, specification_id: &str) {
        self.core.queue_wakeups().clear_failure(specification_id);
    }

    /// Takes one pass over the head of `id`: settles finished predecessors and claims the next
    /// eligible job in one short writer section, publishing the resulting editing revision, then
    /// admits a claimed job to a provider. Returns `false` when the dispatcher should exit.
    pub(in crate::agent) fn dispatch_editing_head(&self, id: &str) -> Result<bool, WorkbenchError> {
        let (job, frozen) = {
            let state = self.writer()?;
            let claim = claim_head(&state, id);
            // The claim's transaction has committed or rolled back; publish what committed.
            publish_editing(&state, id)?;
            match claim? {
                HeadClaim::Idle => return Ok(false),
                HeadClaim::Wait => return Ok(true),
                HeadClaim::Dispatch(claimed) => {
                    // The claim moved this specification behind the others in round-robin order.
                    state.queue_wakeups().raise_all();
                    *claimed
                }
            }
        };
        let identity = frozen.identity();
        if let Err(error) = self.begin_captured_action(
            super::CapturedRequest {
                conversation_id: &job.conversation_id,
                run_id: &job.job_id,
                expected_message_version: job.run.captured_message_version,
                refinement_proposal_id: identity.selected_refinement_proposal_id.as_deref(),
                action: (
                    AgentActionIntent::RequestEdit,
                    &identity.action.trigger_message_id,
                ),
                queued: Some(frozen),
                run_now_version: None,
            },
            None,
        ) {
            let state = self.writer()?;
            let tx = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            // Capacity may change after the short claim transaction. An unstarted admission remains retryable.
            if persistence::load(&tx, &job.job_id)?
                .is_some_and(|r| r.status == AgentRunStatus::Queued)
                && matches!(error, WorkbenchError::AgentCapacity(_))
            {
                tx.execute(
                    "UPDATE editing_jobs SET state='Queued',version=version+1 WHERE id=?1",
                    [&job.job_id],
                )?;
                bump_revision(&tx, id)?;
                tx.commit()?;
                publish_editing(&state, id)?;
                return Ok(true);
            }
            tx.execute(
                "UPDATE editing_jobs SET state='Failed',diagnostic=?2,version=version+1 WHERE id=?1",
                params![job.job_id, error.to_string()],
            )?;
            bump_revision(&tx, id)?;
            if let Some(mut run) = persistence::load(&tx, &job.job_id)? {
                if run.status == AgentRunStatus::Queued {
                    run.status = AgentRunStatus::Failed;
                    run.error = Some(error.to_string());
                    persistence::save(&tx, &run)?;
                }
            }
            tx.commit()?;
            persistence::publish_run(&state, &job.job_id)?;
            return Err(error);
        }
        Ok(true)
    }
}

/// The claim transaction of one dispatcher pass; see [`Workbench::dispatch_editing_head`].
fn claim_head(state: &WriterSection<'_>, id: &str) -> Result<HeadClaim, WorkbenchError> {
    generation(state, id)?;
    persistence::recover_published(state)?;
    let stopping = session_controls::settle_stops(state, id)?;
    let cancelled_owner_pending = release_cancelled_pause(state, id)?;
    if stopping || cancelled_owner_pending {
        return Ok(HeadClaim::Wait);
    }
    settle_mode_transition(&state.store, id)?;
    let mut view = activity(state, id, false)?;
    if view.paused {
        return Ok(HeadClaim::Idle);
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
            bump_revision(&tx, id)?;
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
                return Ok(HeadClaim::Wait);
            }
            if super::ownership::RunLease::acquire(&state.store.directory, &job.run.run_id)?
                .is_none()
            {
                return Ok(HeadClaim::Wait);
            }
            let settled = settlement(state, job)?;
            if settled != job.state {
                tx.execute(
                    "UPDATE editing_jobs SET state=?2,version=version+1 WHERE id=?1",
                    params![job.job_id, encoded(&settled)?],
                )?;
                bump_revision(&tx, id)?;
            }
            if settled == EditingJobState::WaitingForReview {
                tx.commit()?;
                return Ok(HeadClaim::Wait);
            }
            if !matches!(
                settled,
                EditingJobState::Applied
                    | EditingJobState::AlreadySatisfied
                    | EditingJobState::NoChanges
                    | EditingJobState::Cancelled
            ) {
                let receipt = source_receipt(state, job, settled)?;
                tx.execute(
                    "INSERT OR REPLACE INTO editing_worker_receipts(job_id,receipt) VALUES(?1,?2)",
                    params![job.job_id, serde_json::to_string(&receipt)?],
                )?;
                pause_queue(
                    &tx,
                    id,
                    &format!("Predecessor needs attention: {:?}", settled),
                )?;
                tx.commit()?;
                settle_mode_transition(&state.store, id)?;
                return Ok(HeadClaim::Idle);
            }
            job.state = settled;
            tx.execute("INSERT INTO editing_context_events(specification_id,run_id,kind) VALUES(?1,?2,'Job settled')",params![id,job.run.run_id])?;
            let receipt = source_receipt(state, job, settled)?;
            tx.execute(
                "INSERT OR REPLACE INTO editing_worker_receipts(job_id,receipt) VALUES(?1,?2)",
                params![job.job_id, serde_json::to_string(&receipt)?],
            )?;
        }
    }
    if view.jobs.iter().any(|j| {
        matches!(
            j.state,
            EditingJobState::Failed
                | EditingJobState::Rejected
                | EditingJobState::RecoveryRequired
                | EditingJobState::NeedsClarification
        )
    }) {
        pause_queue(&tx, id, "Predecessor needs attention")?;
        tx.commit()?;
        return Ok(HeadClaim::Idle);
    }
    let Some(job) = view.jobs.iter().find(|j| {
        matches!(
            j.state,
            EditingJobState::Queued | EditingJobState::NeedsResubmission
        )
    }) else {
        tx.commit()?;
        settle_mode_transition(&state.store, id)?;
        return Ok(HeadClaim::Idle);
    };
    if job.mode != view.effective_mode {
        tx.execute("UPDATE editing_jobs SET state='NeedsResubmission',version=version+1 WHERE id=?1 AND state!='NeedsResubmission'",[&job.job_id])?;
        pause_queue(
            &tx,
            id,
            "Waiting request needs explicit resubmission for this editing mode",
        )?;
        tx.commit()?;
        return Ok(HeadClaim::Idle);
    }
    if let Some(required) = &job.requires_job_id {
        let prerequisite: EditingJobState = decoded(tx.query_row(
            "SELECT state FROM editing_jobs WHERE id=?1 AND specification_id=?2",
            params![required, id],
            |r| r.get(0),
        )?)?;
        if !prerequisite.fulfilled() {
            pause_queue(&tx, id, "A required predecessor result is not fulfilled")?;
            tx.commit()?;
            return Ok(HeadClaim::Idle);
        }
    }
    require_available(state, id)?;
    crate::conversations::deletion::require_live(&tx, &job.conversation_id)?;
    crate::review::require_no_reservation(&state.store.connection, id)?;
    let (count,busy):(i64,bool)=tx.query_row("SELECT (SELECT COUNT(*) FROM agent_reservations),EXISTS(SELECT 1 FROM agent_reservations r JOIN agent_admissions a ON a.run_id=r.run_id WHERE (r.conversation_id=?1 AND r.editing_worker=CASE WHEN (SELECT mode FROM editing_jobs WHERE id=?3)='SingleWorker' THEN 1 ELSE 0 END) OR (r.specification_id=?2 AND json_extract(a.input,'$.manifest.action.intent')='RequestEdit'))",params![job.conversation_id,id,job.job_id],|r|Ok((r.get(0)?,r.get(1)?)))?;
    if count >= 4 || busy {
        tx.commit()?;
        return Ok(HeadClaim::Wait);
    }
    // Round-robin eligible specification heads; blocked review/recovery heads do not take turns.
    let first: Option<String> = tx.query_row("SELECT e.specification_id FROM editing_specs e WHERE e.paused=0 AND EXISTS(SELECT 1 FROM editing_jobs j WHERE j.specification_id=e.specification_id AND j.state IN('Queued','NeedsResubmission') AND j.mode=e.effective_mode AND (j.requires_job_id IS NULL OR EXISTS(SELECT 1 FROM editing_jobs p WHERE p.id=j.requires_job_id AND p.state IN('Applied','AlreadySatisfied')))) AND NOT EXISTS(SELECT 1 FROM editing_jobs j WHERE j.specification_id=e.specification_id AND j.mode!='ParallelSessions' AND j.state IN('Running','WaitingForReview','RecoveryRequired','Failed','Rejected','NeedsClarification')) AND NOT EXISTS(SELECT 1 FROM source_reservations s WHERE s.specification_id=e.specification_id) AND NOT EXISTS(SELECT 1 FROM agent_reservations a JOIN agent_admissions i ON i.run_id=a.run_id WHERE a.specification_id=e.specification_id AND json_extract(i.input,'$.manifest.action.intent')='RequestEdit') AND NOT EXISTS(SELECT 1 FROM specifications s JOIN projects p ON p.id=s.project_id WHERE s.id=e.specification_id AND p.opened=0) ORDER BY e.last_dispatch_order,e.specification_id LIMIT 1",[],|r|r.get(0)).optional()?;
    if first.as_deref().is_some_and(|first| first != id) {
        tx.commit()?;
        return Ok(HeadClaim::Wait);
    }
    tx.execute("UPDATE editing_specs SET last_dispatch_order=(SELECT MAX(last_dispatch_order)+1 FROM editing_specs) WHERE specification_id=?1",[id])?;
    let mut frozen = persistence::admission(&tx, &job.job_id)?;
    frozen.dispatch_generation(view.generation);
    if job.mode == EditingMode::SingleWorker {
        // REQ-054.2: a worker job's model and effort are frozen at dispatch from the
        // specification's worker configuration; the admission persists this refreshed input.
        frozen.apply_worker_selection(&view.options);
        let receipts=tx.prepare("SELECT receipt FROM editing_worker_receipts r JOIN editing_jobs j ON j.id=r.job_id WHERE j.specification_id=?1 ORDER BY j.ordinal DESC LIMIT 20")?.query_map([id],|r|r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
        frozen.include_worker_checkpoint(
            receipts
                .into_iter()
                .map(|s| serde_json::from_str(&s))
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    tx.execute("UPDATE editing_jobs SET state='Running',generation=?2,version=version+1 WHERE id=?1 AND state IN('Queued','NeedsResubmission')",params![job.job_id,view.generation])?;
    bump_revision(&tx, id)?;
    tx.commit()?;
    Ok(HeadClaim::Dispatch(Box::new((job.clone(), frozen))))
}

/// Repairs only legacy automatic cancellation pauses; other intervention holds stay intact.
/// Confirmed provider termination and released ownership precede any automatic dispatch.
fn release_cancelled_pause(state: &WriterSection<'_>, spec: &str) -> Result<bool, WorkbenchError> {
    let tx = state.store.connection.unchecked_transaction()?;
    let paused_for_cancellation: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM editing_specs WHERE specification_id=?1 AND paused=1 AND reason IN('Predecessor needs attention: Cancelled','Predecessor needs attention') AND EXISTS(SELECT 1 FROM editing_jobs WHERE specification_id=?1 AND mode!='ParallelSessions' AND state='Cancelled') AND NOT EXISTS(SELECT 1 FROM editing_jobs WHERE specification_id=?1 AND mode!='ParallelSessions' AND state IN('Running','WaitingForReview','Failed','Rejected','RecoveryRequired','NeedsClarification')))",
        [spec], |r| r.get(0),
    )?;
    if !paused_for_cancellation {
        return Ok(false);
    }
    let source_busy: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM source_reservations WHERE specification_id=?1)",
        [spec],
        |r| r.get(0),
    )?;
    if source_busy {
        return Ok(false);
    }

    let ids: Vec<String> = tx.prepare("SELECT COALESCE(reconciliation_run_id,id) FROM editing_jobs WHERE specification_id=?1 AND mode!='ParallelSessions' AND state='Cancelled'")?
        .query_map([spec], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let mut leases = Vec::new();
    for id in ids {
        let run = persistence::load(&tx, &id)?.ok_or_else(stale)?;
        if run.status != AgentRunStatus::Stopped {
            return Err(stale());
        }
        let Some(lease) = ownership::RunLease::acquire(&state.store.directory, &id)? else {
            return Ok(true);
        };
        leases.push(lease);
    }
    tx.execute("UPDATE editing_specs SET paused=0,reason=NULL,revision=revision+1 WHERE specification_id=?1", [spec])?;
    tx.commit()?;
    publish_editing(state, spec)?;
    Ok(false)
}
