//! One owned dispatcher per specification, fair provider admission and verified predecessor settlement.
//!
//! Wake-ups (REQ-050.10, design §3.2): a dispatcher re-checks its queue head when its
//! specification's signal in [`QueueWakeups`] is raised, and otherwise after
//! [`FALLBACK_RECHECK`]. Signals are raised after the commits that can make a head eligible:
//!
//! - every commit that advances the specification's editing revision (admission, resume,
//!   revision, withdrawal, mode or option changes, job settlement and a queued job's run reaching
//!   a terminal status), through `publish_editing`;
//! - review decisions and source recovery, which release the holds of a waiting job;
//! - released provider capacity: any run reaching a terminal status (its reservation is deleted
//!   in the same commit) raises every dispatcher, and so does every dispatch claim, which changes
//!   the round-robin order of the other specifications;
//! - lifted admission fences: a discussion's compaction ending and a Git checkout reservation
//!   being released raise every dispatcher.
//!
//! The fallback covers changes no commit of this workbench signals. No dispatcher starts when the
//! workbench opens: activation pauses every queue that holds unsettled work, and such a queue stays
//! paused until Resume. Reading activity or the queue revision never starts or wakes a dispatcher.
use super::*;
use presentation::PERSONAL_CAPACITY_ASK;
use std::time::Duration;

/// Whether job `j` needs a conversation reservation another turn still holds.
const DISCUSSION_BUSY: &str = "EXISTS(
    SELECT 1 FROM agent_reservations r WHERE r.conversation_id=j.conversation_id
    AND ((r.ask=0 AND r.companion_id IS NULL AND r.editing_worker=(j.mode='SingleWorker'))
        OR (r.ask=1 AND j.mode!='SingleWorker'
            AND json_extract(j.input,'$.manifest.action.intent')='Answer'))
)";

/// How long an idle dispatcher waits for a wake signal before it re-checks its head anyway.
#[cfg(not(test))]
const FALLBACK_RECHECK: Duration = Duration::from_secs(5);
/// Longer than any test's bound, so a test observes a wake-up rather than the fallback.
#[cfg(test)]
const FALLBACK_RECHECK: Duration = Duration::from_secs(60);

/// Core owns only explicitly authorized live queue lifetimes; drop cancels and joins dispatchers.
///
/// The workbench owns the runtime. Threads that act for the workbench after a command returned
/// (queue dispatchers, and run workers settling a discussion's follow-ups) hold a
/// [`Self::shared`] handle on the same dispatchers: a queue they wake is started in, stopped with
/// and joined by the owner, and dropping a handle stops or joins nothing.
pub(crate) struct SchedulingRuntime {
    tasks: Arc<Mutex<HashMap<String, QueueTask>>>,
    /// Only the owner cancels and joins the dispatchers when it is dropped.
    owner: bool,
}
impl Default for SchedulingRuntime {
    fn default() -> Self {
        Self {
            tasks: Arc::default(),
            owner: true,
        }
    }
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

    /// Wakes every running dispatcher, after provider capacity or an admission fence may have
    /// been released.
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
pub(super) enum HeadClaim {
    /// Nothing to dispatch now; the dispatcher exits (paused, empty or blocked).
    Idle,
    /// The head waits for a running job, review, capacity or its round-robin turn.
    Wait,
    /// The head job was claimed as running; admit it to a provider.
    Dispatch(Box<(EditingJob, capture::FrozenInput)>),
}

impl SchedulingRuntime {
    /// A handle on this runtime's dispatchers that never stops or joins them when dropped.
    pub(crate) fn shared(&self) -> Self {
        Self {
            tasks: self.tasks.clone(),
            owner: false,
        }
    }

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
        if self.owner {
            self.shut_down();
        }
    }
}
impl SchedulingRuntime {
    /// Whether this is the workbench's own runtime rather than a [`Self::shared`] handle.
    pub(crate) fn is_owner(&self) -> bool {
        self.owner
    }

    /// Cancels and joins every dispatcher now, also after a panic poisoned the task map:
    /// dispatchers write to the store, so none is ever detached. The owning workbench calls it
    /// when it is dropped, before it joins the run workers, so no dispatcher admits a turn after
    /// that join.
    pub(crate) fn shut_down(&self) {
        // Taken out of the map first, so a shared handle never waits for the map while a join runs.
        let tasks: Vec<QueueTask> = crate::execution::recover_lock(&self.tasks)
            .drain()
            .map(|(_, task)| task)
            .collect();
        for task in &tasks {
            task.cancellation.cancel();
            task.signal.raise();
        }
        for task in tasks {
            // A dispatcher that panicked has nothing left to stop; joining only reaps it.
            let _ = task.thread.join();
        }
    }
}
impl Workbench {
    /// Starts the dispatcher of `id`, or wakes the running one. Called only by commands that
    /// authorize dispatch (admission and resume). Once the workbench is closing no dispatcher
    /// starts: the queued job stays queued, and the queue is paused when the store opens again.
    pub(in crate::agent) fn wake_editing_queue(&self, id: &str) -> Result<(), WorkbenchError> {
        // Entries are revalidated below (exited dispatchers are joined), so a poisoned map is usable.
        let mut tasks = crate::execution::recover_lock(&self.scheduling.tasks);
        // Checked under the task map: closing is set before the owner drains it.
        if self.agents.is_closing() {
            return Ok(());
        }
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
        let scheduling = self.scheduling.shared();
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
                    scheduling,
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
            [specification_id],
            |row| row.get(0),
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
            let claim = claim_head(&state, &self.agents.compactions, id);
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
        #[cfg(test)]
        crate::agent::companion::tests::meanwhile();
        if let Err(error) = self.begin_captured_action(
            super::CapturedRequest {
                conversation_id: &job.conversation_id,
                run_id: &job.job_id,
                expected_message_version: job.run.captured_message_version,
                refinement_proposal_id: identity.selected_refinement_proposal_id.as_deref(),
                action: (identity.action.intent, &identity.action.trigger_message_id),
                queued: Some(frozen),
            },
            None,
        ) {
            let state = self.writer()?;
            let tx = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            // Capacity and the conversation's reservation can change after the short claim.
            // An unstarted admission keeps its place.
            if persistence::load(&tx, &job.job_id)?
                .is_some_and(|r| r.status == AgentRunStatus::Queued)
                && (matches!(
                    error,
                    WorkbenchError::AgentCapacity(_) | WorkbenchError::AutomaticRuns(_)
                ) || matches!(error, WorkbenchError::Conflict(_))
                    && tx.query_row(
                        &format!("SELECT {DISCUSSION_BUSY} FROM editing_jobs j WHERE j.id=?1"),
                        [&job.job_id],
                        |row| row.get::<_, bool>(0),
                    )?)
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
            // The request failed to start: it records why and pauses the queue for Retry or
            // Resume, as a request that failed while running does.
            fail_unstarted_job(&tx, &job.job_id, &error.to_string())?;
            let ordered = job.mode != EditingMode::ParallelSessions;
            if ordered {
                pause_queue(&tx, id, QueuePauseReason::RequestFailed)?;
            }
            tx.commit()?;
            persistence::publish_run(&state, &job.job_id)?;
            publish_editing(&state, id)?;
            return Ok(!ordered);
        }
        Ok(true)
    }
}

/// Marks a job that never started `Failed` with `diagnostic`, and its run too while it is still
/// queued, and advances the queue revision. The caller commits, pauses and publishes.
fn fail_unstarted_job(
    tx: &rusqlite::Connection,
    job_id: &str,
    diagnostic: &str,
) -> Result<(), WorkbenchError> {
    let specification_id: String = tx.query_row(
        "UPDATE editing_jobs SET state='Failed',diagnostic=?2,version=version+1 WHERE id=?1 RETURNING specification_id",
        params![job_id, diagnostic],
        |row| row.get(0),
    )?;
    bump_revision(tx, &specification_id)?;
    if let Some(mut run) = persistence::load(tx, job_id)?
        && run.status == AgentRunStatus::Queued
    {
        run.status = AgentRunStatus::Failed;
        run.error = Some(diagnostic.to_owned());
        persistence::save(tx, &run)?;
    }
    Ok(())
}

/// Whether the specification can take a dispatch now. An unavailable specification, a closed
/// project or a source operation holding the specification are temporary: the head waits for
/// the next pass instead of pausing the queue. Other errors are returned.
fn dispatch_available(state: &WriterSection<'_>, id: &str) -> Result<bool, WorkbenchError> {
    match require_available(state, id) {
        Ok(()) => {}
        Err(WorkbenchError::Unavailable(_)) => return Ok(false),
        Err(error) => return Err(error),
    }
    let reserved: bool = state.store.connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM source_reservations WHERE specification_id=?1)",
        [id],
        |row| row.get(0),
    )?;
    Ok(!reserved)
}

/// The claim transaction of one dispatcher pass; see [`Workbench::dispatch_editing_head`].
/// `compactions` are the discussions compacting now, whose turn-holding head waits.
pub(super) fn claim_head(
    state: &WriterSection<'_>,
    compactions: &crate::agent::compaction::Compactions,
    id: &str,
) -> Result<HeadClaim, WorkbenchError> {
    generation(state, id)?;
    persistence::recover_published(state)?;
    if session_controls::settle_stops(state, id)? {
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
        .filter(|j| j.mode == EditingMode::ParallelSessions && j.state != EditingJobState::Queued)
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
        .retain(|j| j.mode != EditingMode::ParallelSessions || j.state == EditingJobState::Queued);
    let mut personal_asks_waiting = false;
    if view.effective_mode != EditingMode::ParallelSessions {
        let asks = tx
            .prepare(&format!(
                "SELECT j.id, {DISCUSSION_BUSY} FROM editing_jobs j
            WHERE j.specification_id=?1 AND j.state='Queued' AND {PERSONAL_CAPACITY_ASK}
            ORDER BY j.ordinal"
            ))?
            .query_map([id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        if let Some((ask, _)) = asks.iter().find(|(_, busy)| !busy)
            && let Some(job) = view.jobs.iter().find(|job| &job.job_id == ask)
        {
            return claim_job(state, tx, compactions, id, &view, job, true);
        }
        // Personal asks with a busy conversation do not hold the ordered editing head.
        personal_asks_waiting = !asks.is_empty();
        view.jobs
            .retain(|job| !asks.iter().any(|(ask, _)| &job.job_id == ask));
    }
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
                job.version = tx.query_row(
                    "UPDATE editing_jobs SET state=?2,version=version+1 WHERE id=?1 RETURNING version",
                    params![job.job_id, encoded(&settled)?],
                    |row| row.get(0),
                )?;
                bump_revision(&tx, id)?;
            }
            if settled == EditingJobState::WaitingForReview {
                // Its revision runs in its place (SPEC-016 REQ-102.8); the job keeps waiting.
                let revised: bool = tx.query_row(
                    &format!("SELECT {REVISION_PENDING} FROM editing_jobs j WHERE j.id=?1"),
                    [&job.job_id],
                    |row| row.get(0),
                )?;
                if revised {
                    continue;
                }
                tx.commit()?;
                return Ok(HeadClaim::Wait);
            }
            let receipt = source_receipt(state, job, settled)?;
            tx.execute(
                "INSERT OR REPLACE INTO editing_worker_receipts(job_id,receipt) VALUES(?1,?2)",
                params![job.job_id, serde_json::to_string(&receipt)?],
            )?;
            // Only a refusal before delivery is safe to repeat. The ordinary
            // dispatch path rotates the unusable discussion or worker context.
            if settled == EditingJobState::Failed
                && job.run.failure_kind == Some(crate::agent::RunFailureKind::ContextRefused)
                && job.mode == view.effective_mode
                && !view.mode_change_pending
                && crate::agent::retries::can_repeat_action(&tx, &job.run)?
            {
                let retry = Workbench::retry_refused_job(state, &tx, job)?;
                tx.commit()?;
                persistence::publish_run(state, &job.job_id)?;
                persistence::publish_run(state, &retry)?;
                return Ok(HeadClaim::Wait);
            }
            // A failure, a question or a recovery pauses the queue; a rejected result (the
            // person's own decision) and a stopped request (Stop, Quit) let the next one start.
            if let Some(reason) = settled.pause_reason() {
                pause_queue(&tx, id, reason)?;
                tx.commit()?;
                settle_mode_transition(&state.store, id)?;
                return Ok(HeadClaim::Idle);
            }
            job.state = settled;
            let event = if settled == EditingJobState::Cancelled {
                "Job stopped"
            } else {
                "Job settled"
            };
            tx.execute(
                "INSERT INTO editing_context_events(specification_id,run_id,kind) VALUES(?1,?2,?3)",
                params![id, job.run.run_id, event],
            )?;
        }
    }
    if let Some(reason) = view.jobs.iter().find_map(|j| j.state.pause_reason()) {
        pause_queue(&tx, id, reason)?;
        tx.commit()?;
        return Ok(HeadClaim::Idle);
    }
    // A revision that settled in this pass without publishing hands the head back to the job it
    // revised, which keeps waiting for review (SCN-332).
    let waiting: bool = tx.query_row(
        &format!(
            "SELECT EXISTS(SELECT 1 FROM editing_jobs j WHERE j.specification_id=?1
             AND j.mode!='ParallelSessions' AND j.state='WaitingForReview' AND NOT {REVISION_PENDING})"
        ),
        [id],
        |row| row.get(0),
    )?;
    if waiting {
        tx.commit()?;
        return Ok(HeadClaim::Wait);
    }
    let Some(job) = view.jobs.iter().find(|j| {
        matches!(
            j.state,
            EditingJobState::Queued | EditingJobState::NeedsResubmission
        )
    }) else {
        tx.commit()?;
        settle_mode_transition(&state.store, id)?;
        return Ok(if personal_asks_waiting {
            HeadClaim::Wait
        } else {
            HeadClaim::Idle
        });
    };
    claim_job(state, tx, compactions, id, &view, job, false)
}

/// Claims a queue head after checking source, conversation and provider admission fences.
fn claim_job(
    state: &WriterSection<'_>,
    tx: rusqlite::Transaction<'_>,
    compactions: &crate::agent::compaction::Compactions,
    id: &str,
    view: &EditingActivity,
    job: &EditingJob,
    personal_ask: bool,
) -> Result<HeadClaim, WorkbenchError> {
    if job.mode != view.effective_mode && !personal_ask {
        tx.execute("UPDATE editing_jobs SET state='NeedsResubmission',version=version+1 WHERE id=?1 AND state!='NeedsResubmission'",[&job.job_id])?;
        pause_queue(&tx, id, QueuePauseReason::NeedsResubmission)?;
        tx.commit()?;
        return Ok(HeadClaim::Idle);
    }
    if let Some(required) = &job.requires_job_id {
        let prerequisite: EditingJobState = decoded(tx.query_row(
            "SELECT state FROM editing_jobs WHERE id=?1 AND specification_id=?2",
            params![required, id],
            |r| r.get(0),
        )?)?;
        if prerequisite.unsettled() {
            tx.commit()?;
            return Ok(HeadClaim::Wait);
        }
        if !prerequisite.fulfilled() {
            // The required result can no longer arrive (its request ended without one, or was
            // removed or skipped). The request fails visibly instead of holding the queue, so
            // Retry (without the prerequisite) or Resume is offered.
            fail_unstarted_job(
                &tx,
                &job.job_id,
                "The request it requires ended without a saved result.",
            )?;
            pause_queue(&tx, id, QueuePauseReason::RequestFailed)?;
            tx.commit()?;
            persistence::publish_run(state, &job.job_id)?;
            return Ok(HeadClaim::Idle);
        }
    }
    if !dispatch_available(state, id)? {
        tx.commit()?;
        return Ok(HeadClaim::Wait);
    }
    let deleted: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=?1)",
        [&job.conversation_id],
        |row| row.get(0),
    )?;
    if deleted {
        // A deleted discussion never returns, so its waiting request is withdrawn rather than
        // holding the queue; the next pass takes the request after it.
        withdraw_waiting_job(
            &tx,
            &job.job_id,
            "Its discussion was deleted before it started",
        )?;
        tx.commit()?;
        persistence::publish_run(state, &job.job_id)?;
        return Ok(HeadClaim::Wait);
    }
    // The fences admission re-checks after the claim are temporary: the head waits for them to
    // lift (their release raises the dispatchers) instead of failing and pausing the queue. A
    // compaction holds the discussion's turn, which the Single worker's run does not take.
    let compacting =
        job.mode != EditingMode::SingleWorker && compactions.contains(&job.conversation_id);
    let checkout = !compacting && !state.checkouts.is_empty() && {
        let path: String =
            tx.query_row("SELECT path FROM specifications WHERE id=?1", [id], |row| {
                row.get(0)
            })?;
        state.checkouts.reserves(std::path::Path::new(&path))
    };
    if compacting || checkout {
        tx.commit()?;
        return Ok(HeadClaim::Wait);
    }
    let (count, busy): (i64, bool) = tx.query_row(
        &format!(
            "SELECT (SELECT COUNT(*) FROM agent_reservations),
            {DISCUSSION_BUSY} OR (j.mode!='ParallelSessions' AND EXISTS(
                SELECT 1 FROM agent_reservations r JOIN agent_admissions a ON a.run_id=r.run_id
                WHERE r.specification_id=j.specification_id
                AND json_extract(a.input,'$.manifest.action.intent')='RequestEdit'))
            FROM editing_jobs j WHERE j.id=?1"
        ),
        [&job.job_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if count >= crate::agent::AGENT_CAPACITY || busy {
        tx.commit()?;
        return Ok(HeadClaim::Wait);
    }
    // Round-robin eligible specification heads; blocked review/recovery heads do not take turns.
    // A job waiting for review whose revision is pending does not hold its head (REQ-102.8).
    if !personal_ask
        && first_ready_specification(&tx)?
            .as_deref()
            .is_some_and(|first| first != id)
    {
        tx.commit()?;
        return Ok(HeadClaim::Wait);
    }
    tx.execute("UPDATE editing_specs SET last_dispatch_order=(SELECT MAX(last_dispatch_order)+1 FROM editing_specs) WHERE specification_id=?1",[id])?;
    let mut frozen = persistence::admission(&tx, &job.job_id)?;
    // Older queued follow-ups recorded their predecessor but did not freeze its review boundary.
    // A predecessor with a published proposal keeps that boundary even if review settled meanwhile.
    let revises_proposal: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM editing_jobs j JOIN agent_result_receipts r
         ON r.run_id=j.supersedes_job_id WHERE j.id=?1 AND r.proposal_id IS NOT NULL)",
        [&job.job_id],
        |row| row.get(0),
    )?;
    if revises_proposal {
        frozen.require_revision_review();
    }
    frozen.dispatch_generation(view.generation);
    if job.mode == EditingMode::SingleWorker {
        frozen.use_worker_context();
        // REQ-054.2: a worker job's model and effort are frozen at dispatch from the
        // specification's worker configuration; the admission persists this refreshed input.
        frozen.apply_worker_selection(&view.options);
        let next: Option<String> = tx.query_row(
            "SELECT next_context_action FROM editing_specs WHERE specification_id=?1",
            [id],
            |row| row.get(0),
        )?;
        frozen.worker_context_action(next.as_deref())?;
        tx.execute(
            "UPDATE editing_specs SET next_context_action=NULL WHERE specification_id=?1",
            [id],
        )?;
        let receipts=tx.prepare("SELECT receipt FROM editing_worker_receipts r JOIN editing_jobs j ON j.id=r.job_id WHERE j.specification_id=?1 ORDER BY j.ordinal DESC LIMIT 20")?.query_map([id],|r|r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
        frozen.include_worker_checkpoint(
            receipts
                .into_iter()
                .map(|s| serde_json::from_str(&s))
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    // Retain a claimed context action if admission must retry after a capacity race.
    let input = serde_json::to_string(&frozen)?;
    tx.execute(
        "UPDATE agent_admissions SET input=?2,digest=?3 WHERE run_id=?1",
        params![job.job_id, input, crate::files::digest(input.as_bytes())],
    )?;
    tx.execute("UPDATE editing_jobs SET state='Running',generation=?2,version=version+1 WHERE id=?1 AND state IN('Queued','NeedsResubmission')",params![job.job_id,view.generation])?;
    bump_revision(&tx, id)?;
    tx.commit()?;
    Ok(HeadClaim::Dispatch(Box::new((job.clone(), frozen))))
}

/// Round-robin among specifications whose actual editing head can take a turn.
fn first_ready_specification(tx: &rusqlite::Connection) -> Result<Option<String>, WorkbenchError> {
    Ok(tx.query_row(&format!("SELECT e.specification_id FROM editing_specs e
        JOIN editing_jobs j ON j.id=(
            SELECT j.id FROM editing_jobs j WHERE j.specification_id=e.specification_id
            AND j.state IN('Queued','NeedsResubmission')
            AND (e.effective_mode='ParallelSessions' OR NOT ({PERSONAL_CAPACITY_ASK}))
            ORDER BY j.ordinal LIMIT 1
        )
        WHERE e.paused=0 AND j.mode=e.effective_mode AND NOT {DISCUSSION_BUSY}
        AND (j.requires_job_id IS NULL OR EXISTS(SELECT 1 FROM editing_jobs p
            WHERE p.id=j.requires_job_id AND p.state IN('Applied','AlreadySatisfied')))
        AND NOT EXISTS(SELECT 1 FROM editing_jobs j WHERE j.specification_id=e.specification_id
            AND j.mode!='ParallelSessions' AND (j.state IN('Running','RecoveryRequired','Failed','NeedsClarification')
                OR (j.state='WaitingForReview' AND NOT {REVISION_PENDING})))
        AND NOT EXISTS(SELECT 1 FROM source_reservations s WHERE s.specification_id=e.specification_id)
        AND (e.effective_mode='ParallelSessions' OR NOT EXISTS(
            SELECT 1 FROM agent_reservations a JOIN agent_admissions i ON i.run_id=a.run_id
            WHERE a.specification_id=e.specification_id AND json_extract(i.input,'$.manifest.action.intent')='RequestEdit'))
        AND NOT EXISTS(SELECT 1 FROM specifications s JOIN projects p ON p.id=s.project_id
            WHERE s.id=e.specification_id AND p.opened=0)
        ORDER BY e.last_dispatch_order,e.specification_id LIMIT 1"), [], |row| row.get(0)).optional()?)
}
