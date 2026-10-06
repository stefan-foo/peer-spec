//! Core execution lanes shared by every interface adapter (design §3.2, ADR-001; REQ-050.2, 050.5).
//!
//! An [`Executor`] owns four lanes of dedicated threads. Adapters submit each request to the lane
//! that matches its kind of work, through [`submit`] (the process-wide executor) or
//! [`Executor::submit`]. Classification is part of this API: an adapter names the lane with the
//! typed [`Lane`] value, following this table.
//!
//! | Lane | Threads, queue | Requests |
//! |---|---|---|
//! | [`Lane::Interactive`] | 4, 64 | Reads: catalog, documents, assets, document revisions, selections, discussions, drafts and messages, proposals and their previews and diffs, agent runs, questions and steering, editing activity and revisions, settings, references, creation previews, diagnostics export (bounded file reads and one small write; it must not wait behind Git) |
//! | [`Lane::Mutation`] | 2, 32 | Drafts, posts, corrections, resolutions, renames, settings saves, proposal decisions, editing-queue commands, agent admission (`submit_and_act`, `begin_agent_action`, steering, answers), specification registration and creation, project removal |
//! | [`Lane::External`] | 2, 16 | Git (snapshot, preview, fetch, switch, worktree open, add and delete), scans (add or refresh a project, set roots, standalone refresh), location completion, storage usage and cleanup, provider discovery and configuration, skill discovery and validation, prompt refinement, opening and closing a data directory (`close` joins stopped workers) |
//! | [`Lane::Control`] | 1, never full | `stop_agent`, `stop_all_agents` (both signal and return), operation cancellation, `cancel_queued_edit`, shutdown preparation (`prepare_shutdown`) |
//!
//! Admission: a bounded lane whose queue is full makes the caller wait asynchronously, with its
//! waker registered on the lane, until a queued job starts or the admission bound (2 s) passes.
//! It then returns [`WorkbenchError::NotAdmitted`], which guarantees that the job did not run.
//! [`Executor::submit`] retries `NotAdmitted` three times after 50, 200 and 800 ms (REQ-050.9)
//! before returning it, so every adapter gets the same budget. The control lane admits every
//! request. No future blocks its poller: waiting uses wakers, and deadlines are woken by one timer
//! thread per executor.
//!
//! Panic containment and poisoned locks: each job runs inside `catch_unwind`. A panic resolves
//! that request with [`WorkbenchError::RecoveryRequired`]; the worker thread continues, so the
//! lane keeps its thread count, and the caller is always woken. A lock poisoned by such a panic is
//! recovered with [`recover_lock`] wherever its contents stay valid or are revalidated on use; the
//! SQLite writer additionally rolls back an open transaction (`CoreState::writer`).
//!
//! Dropping a submission before admission discards its job without running it. Dropping it after
//! admission cancels the job's [`Cancellation`]; the job observes it at its next checkpoint.
//!
//! Dependencies: this module uses only the error type, [`Cancellation`] and the instrumentation
//! histograms. It knows nothing about the workbench.
use crate::instrumentation::{Histogram, HistogramSnapshot};
use crate::{Cancellation, WorkbenchError};
use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::task::{Context, Poll, Waker};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The kind of work a request performs, which selects the lane it runs on (see the module table).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum Lane {
    /// Reads that should answer quickly while other work runs.
    Interactive,
    /// Commands that change durable state in short writer transactions.
    Mutation,
    /// Git, scans, storage maintenance and provider processes.
    External,
    /// Stop, cancel and shutdown preparation. Always admitted.
    Control,
}

impl Lane {
    const ALL: [Lane; 4] = [
        Lane::Interactive,
        Lane::Mutation,
        Lane::External,
        Lane::Control,
    ];

    fn index(self) -> usize {
        match self {
            Self::Interactive => 0,
            Self::Mutation => 1,
            Self::External => 2,
            Self::Control => 3,
        }
    }

    /// A stable lowercase name, used in thread names and messages.
    pub fn name(self) -> &'static str {
        match self {
            Self::Interactive => "interactive",
            Self::Mutation => "mutation",
            Self::External => "external",
            Self::Control => "control",
        }
    }
}

/// Thread count and queue bound of one bounded lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneLimits {
    /// Worker threads; at least one.
    pub threads: usize,
    /// Admitted jobs waiting for a worker, not counting running jobs.
    pub queue: usize,
}

/// Sizes and admission policy of an [`Executor`]. [`Default`] holds the design values; tests use
/// smaller lanes and shorter waits. The control lane always has one thread and no bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutorConfig {
    pub interactive: LaneLimits,
    pub mutation: LaneLimits,
    pub external: LaneLimits,
    /// How long a caller waits for room in a full lane before one attempt is refused.
    pub admission_wait: Duration,
    /// Delay before each transparent retry of a refused attempt; its length is the retry count.
    pub retry_backoff: Vec<Duration>,
}

impl Default for ExecutorConfig {
    fn default() -> Self {
        Self {
            interactive: LaneLimits {
                threads: 4,
                queue: 64,
            },
            mutation: LaneLimits {
                threads: 2,
                queue: 32,
            },
            external: LaneLimits {
                threads: 2,
                queue: 16,
            },
            admission_wait: Duration::from_secs(2),
            retry_backoff: vec![
                Duration::from_millis(50),
                Duration::from_millis(200),
                Duration::from_millis(800),
            ],
        }
    }
}

/// Bounded lanes of dedicated worker threads plus one timer thread for admission and retry
/// deadlines.
///
/// Ownership: the process-wide instance ([`Executor::shared`]) lives for the whole process.
/// Other instances (tests) stop their threads on drop, after their queued jobs ran. Isolation:
/// every method takes `&self` and may be called from any thread; futures returned by
/// [`Executor::submit`] borrow the executor, so it cannot be dropped while one is pending.
pub struct Executor {
    lanes: [Arc<LaneQueue>; 4],
    timer: Arc<Timer>,
    admission_wait: Duration,
    retry_backoff: Vec<Duration>,
    threads: Vec<JoinHandle<()>>,
}

/// One lane's queue, admission waiters and measurements, shared by its workers and submitters.
///
/// Invariant: a job is in `jobs` only after it was admitted, and admission never exceeds
/// `capacity`. Waiters are woken whenever a worker takes a job, which frees one place.
struct LaneQueue {
    /// `None` for the control lane, which admits every job.
    capacity: Option<usize>,
    state: Mutex<LaneState>,
    work_available: Condvar,
    queue_wait: Histogram,
    live_workers: AtomicUsize,
    refused: AtomicU64,
    next_waiter: AtomicU64,
}

struct LaneState {
    jobs: VecDeque<QueuedJob>,
    admission_waiters: Vec<(u64, Waker)>,
    closed: bool,
}

struct QueuedJob {
    run: Box<dyn FnOnce() + Send>,
    admitted_at: Instant,
}

/// Recovers a lock poisoned by a panic in another thread.
///
/// Use it only for state whose contents stay valid after any partial update or that callers
/// revalidate on use (queues, waiter lists, lifecycle maps whose entries are rechecked). The
/// SQLite writer has its own recovery, because a panic can leave a transaction open there.
pub(crate) fn recover_lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| {
        mutex.clear_poison();
        poisoned.into_inner()
    })
}

/// Runs `job` on the process-wide executor ([`Executor::shared`]) under the adapter retry budget.
pub async fn submit<T, F>(
    lane: Lane,
    cancellation: Cancellation,
    job: F,
) -> Result<T, WorkbenchError>
where
    T: Send + 'static,
    F: FnOnce(Cancellation) -> Result<T, WorkbenchError> + Send + 'static,
{
    Executor::shared()?.submit(lane, cancellation, job).await
}

impl Executor {
    /// The process-wide executor with the design sizes, started on first use.
    pub fn shared() -> Result<&'static Executor, WorkbenchError> {
        static SHARED: OnceLock<Result<Executor, String>> = OnceLock::new();
        SHARED
            .get_or_init(|| Executor::start(ExecutorConfig::default()).map_err(|e| e.to_string()))
            .as_ref()
            .map_err(|message| {
                WorkbenchError::RecoveryRequired(format!(
                    "The core workers could not start: {message}"
                ))
            })
    }

    /// Starts the lanes and the timer thread. Fails when a lane has no thread or a thread cannot
    /// be started; threads already started are stopped again.
    pub fn start(config: ExecutorConfig) -> Result<Self, WorkbenchError> {
        let bounded = [config.interactive, config.mutation, config.external];
        if bounded.iter().any(|limits| limits.threads == 0) {
            return Err(WorkbenchError::InvalidInput(
                "Every execution lane needs at least one thread.".into(),
            ));
        }
        let lanes = Lane::ALL.map(|lane| {
            Arc::new(LaneQueue {
                capacity: (lane != Lane::Control).then(|| bounded[lane.index().min(2)].queue),
                state: Mutex::new(LaneState {
                    jobs: VecDeque::new(),
                    admission_waiters: Vec::new(),
                    closed: false,
                }),
                work_available: Condvar::new(),
                queue_wait: Histogram::new(),
                live_workers: AtomicUsize::new(0),
                refused: AtomicU64::new(0),
                next_waiter: AtomicU64::new(0),
            })
        });
        let mut executor = Self {
            lanes,
            timer: Arc::new(Timer {
                state: Mutex::new(TimerState {
                    alarms: BTreeMap::new(),
                    next: 0,
                    closed: false,
                }),
                changed: Condvar::new(),
            }),
            admission_wait: config.admission_wait,
            retry_backoff: config.retry_backoff,
            threads: Vec::new(),
        };
        let timer = executor.timer.clone();
        executor.threads.push(
            std::thread::Builder::new()
                .name("peer-core-timer".into())
                .spawn(move || timer.run())?,
        );
        for lane in Lane::ALL {
            let threads = match lane {
                Lane::Control => 1,
                _ => bounded[lane.index()].threads,
            };
            for index in 0..threads {
                let queue = executor.lanes[lane.index()].clone();
                queue.live_workers.fetch_add(1, Ordering::SeqCst);
                let spawned = std::thread::Builder::new()
                    .name(format!("peer-core-{}-{index}", lane.name()))
                    .spawn(move || work(queue));
                match spawned {
                    Ok(handle) => executor.threads.push(handle),
                    Err(error) => {
                        executor.lanes[lane.index()]
                            .live_workers
                            .fetch_sub(1, Ordering::SeqCst);
                        return Err(error.into());
                    }
                }
            }
        }
        Ok(executor)
    }

    /// Runs `job` on `lane` and returns its result.
    ///
    /// A full lane is retried after each [`ExecutorConfig::retry_backoff`] delay; when every
    /// attempt was refused the result is [`WorkbenchError::NotAdmitted`] and the job did not run.
    /// A job that was cancelled before it started, including while it waited to be retried, is not
    /// run and resolves to
    /// [`WorkbenchError::Cancelled`]; a panicking job resolves to
    /// [`WorkbenchError::RecoveryRequired`]. Dropping the returned future before admission
    /// discards the job; after admission it cancels `cancellation`.
    pub async fn submit<T, F>(
        &self,
        lane: Lane,
        cancellation: Cancellation,
        job: F,
    ) -> Result<T, WorkbenchError>
    where
        T: Send + 'static,
        F: FnOnce(Cancellation) -> Result<T, WorkbenchError> + Send + 'static,
    {
        let mut job = job;
        let mut backoff = self.retry_backoff.iter();
        loop {
            // A request cancelled while it waits for a full lane stops retrying; it never ran.
            if cancellation.is_cancelled() {
                return Err(Cancellation::cancelled());
            }
            match self.admission(lane, cancellation.clone(), job).await {
                AdmissionOutcome::Admitted(running) => return running.await.and_then(|r| r),
                AdmissionOutcome::Refused(returned) => job = returned,
                AdmissionOutcome::Spent => {
                    return Err(WorkbenchError::RecoveryRequired(
                        "A core request was polled after it completed.".into(),
                    ));
                }
            }
            match backoff.next() {
                Some(delay) => Sleep::new(&self.timer, *delay).await,
                None => {
                    return Err(WorkbenchError::NotAdmitted(format!(
                        "Peer Spec is busy with other {} work; the request did not run. Try again shortly.",
                        lane.name()
                    )));
                }
            }
        }
    }

    /// Queue wait (admission to start) of `lane` since start or the last reset.
    pub fn queue_wait(&self, lane: Lane) -> HistogramSnapshot {
        self.lanes[lane.index()].queue_wait.snapshot()
    }

    /// Clears the queue-wait histograms of every lane.
    pub fn reset_queue_wait(&self) {
        for lane in &self.lanes {
            lane.queue_wait.reset();
        }
    }

    /// Worker threads of `lane` that are currently able to take jobs.
    pub fn live_workers(&self, lane: Lane) -> usize {
        self.lanes[lane.index()].live_workers.load(Ordering::SeqCst)
    }

    /// Attempts refused on `lane` because its queue stayed full for the admission bound.
    pub fn refused_admissions(&self, lane: Lane) -> u64 {
        self.lanes[lane.index()].refused.load(Ordering::SeqCst)
    }

    /// A future that completes after `delay`. It occupies no lane worker and no thread while
    /// pending: this executor's timer thread wakes it at its deadline.
    pub(crate) fn sleep(&self, delay: Duration) -> Sleep<'_> {
        Sleep::new(&self.timer, delay)
    }

    fn admission<T, F>(
        &self,
        lane: Lane,
        cancellation: Cancellation,
        job: F,
    ) -> Admission<'_, T, F> {
        let queue = &self.lanes[lane.index()];
        Admission {
            waiter: queue.next_waiter.fetch_add(1, Ordering::Relaxed),
            lane: queue,
            timer: &self.timer,
            job: Some(job),
            cancellation,
            deadline: Instant::now() + self.admission_wait,
            alarm: None,
            output: PhantomData,
        }
    }
}

impl Drop for Executor {
    fn drop(&mut self) {
        for lane in &self.lanes {
            recover_lock(&lane.state).closed = true;
            lane.work_available.notify_all();
        }
        recover_lock(&self.timer.state).closed = true;
        self.timer.changed.notify_all();
        for thread in self.threads.drain(..) {
            // A worker contains job panics itself; a join error has nothing left to report.
            let _ = thread.join();
        }
    }
}

/// Takes admitted jobs until the executor closes and the queue is empty.
fn work(lane: Arc<LaneQueue>) {
    loop {
        let (job, waiters) = {
            let mut state = recover_lock(&lane.state);
            loop {
                if let Some(job) = state.jobs.pop_front() {
                    break (job, std::mem::take(&mut state.admission_waiters));
                }
                if state.closed {
                    lane.live_workers.fetch_sub(1, Ordering::SeqCst);
                    return;
                }
                state = lane
                    .work_available
                    .wait(state)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
        };
        // Taking a job freed one place; every waiter rechecks for it.
        for (_, waker) in waiters {
            waker.wake();
        }
        lane.queue_wait.record(job.admitted_at.elapsed());
        // The job has its own unwind boundary and always completes its caller. This one keeps the
        // worker alive even if dropping the job's captured values panics.
        let _ = catch_unwind(AssertUnwindSafe(job.run));
    }
}

/// Runs a job after checking that it was not cancelled while queued.
fn execute<R, F>(job: F, cancellation: Cancellation) -> Result<R, WorkbenchError>
where
    F: FnOnce(Cancellation) -> R,
{
    if cancellation.is_cancelled() {
        return Err(Cancellation::cancelled());
    }
    catch_unwind(AssertUnwindSafe(move || job(cancellation))).map_err(|payload| {
        let detail = payload
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "no detail".into());
        WorkbenchError::RecoveryRequired(format!(
            "A core operation stopped unexpectedly ({detail}). Retry it; if it fails again, restart Peer Spec."
        ))
    })
}

enum AdmissionOutcome<R, F> {
    Admitted(Running<R>),
    /// The lane stayed full for the admission bound. The job is returned unrun.
    Refused(F),
    /// Polled again after it completed.
    Spent,
}

/// One admission attempt. Holds the job until it is queued; dropping it before then discards
/// the job unrun.
struct Admission<'a, R, F> {
    lane: &'a LaneQueue,
    timer: &'a Timer,
    job: Option<F>,
    cancellation: Cancellation,
    deadline: Instant,
    waiter: u64,
    alarm: Option<AlarmKey>,
    output: PhantomData<fn() -> R>,
}

// The job is moved, never pinned: `poll` only takes it out of its `Option`.
impl<R, F> Unpin for Admission<'_, R, F> {}

impl<R, F> Future for Admission<'_, R, F>
where
    R: Send + 'static,
    F: FnOnce(Cancellation) -> R + Send + 'static,
{
    type Output = AdmissionOutcome<R, F>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let Some(job) = this.job.take() else {
            return Poll::Ready(AdmissionOutcome::Spent);
        };
        let mut state = recover_lock(&this.lane.state);
        let full = this
            .lane
            .capacity
            .is_some_and(|capacity| state.jobs.len() >= capacity);
        if !full {
            let (running, queued) = queue_job(job, this.cancellation.clone());
            state.jobs.push_back(queued);
            state.admission_waiters.retain(|(id, _)| *id != this.waiter);
            drop(state);
            this.lane.work_available.notify_one();
            this.disarm();
            return Poll::Ready(AdmissionOutcome::Admitted(running));
        }
        if Instant::now() >= this.deadline {
            state.admission_waiters.retain(|(id, _)| *id != this.waiter);
            drop(state);
            this.lane.refused.fetch_add(1, Ordering::SeqCst);
            this.disarm();
            return Poll::Ready(AdmissionOutcome::Refused(job));
        }
        match state
            .admission_waiters
            .iter_mut()
            .find(|(id, _)| *id == this.waiter)
        {
            Some((_, waker)) if waker.will_wake(context.waker()) => {}
            Some((_, waker)) => *waker = context.waker().clone(),
            None => state
                .admission_waiters
                .push((this.waiter, context.waker().clone())),
        }
        drop(state);
        this.job = Some(job);
        this.alarm = Some(
            this.timer
                .arm(this.alarm.take(), this.deadline, context.waker()),
        );
        Poll::Pending
    }
}

impl<R, F> Admission<'_, R, F> {
    fn disarm(&mut self) {
        if let Some(alarm) = self.alarm.take() {
            self.timer.disarm(alarm);
        }
    }
}

impl<R, F> Drop for Admission<'_, R, F> {
    fn drop(&mut self) {
        if self.job.is_some() {
            recover_lock(&self.lane.state)
                .admission_waiters
                .retain(|(id, _)| *id != self.waiter);
        }
        self.disarm();
    }
}

/// Wraps an admitted job so that it always completes its [`Running`] future.
fn queue_job<R, F>(job: F, cancellation: Cancellation) -> (Running<R>, QueuedJob)
where
    R: Send + 'static,
    F: FnOnce(Cancellation) -> R + Send + 'static,
{
    let completion = Arc::new(Mutex::new(CompletionState {
        outcome: None,
        waker: None,
    }));
    let completer = Completer {
        completion: Some(completion.clone()),
    };
    let job_cancellation = cancellation.clone();
    (
        Running {
            completion,
            cancellation,
            settled: false,
        },
        QueuedJob {
            run: Box::new(move || completer.finish(execute(job, job_cancellation))),
            admitted_at: Instant::now(),
        },
    )
}

struct CompletionState<R> {
    outcome: Option<Result<R, WorkbenchError>>,
    waker: Option<Waker>,
}

/// The worker's side of one request. Dropping it unfinished (a job discarded without running)
/// still wakes the caller with an error, so no caller waits forever.
struct Completer<R> {
    completion: Option<Arc<Mutex<CompletionState<R>>>>,
}

impl<R> Completer<R> {
    fn finish(mut self, outcome: Result<R, WorkbenchError>) {
        if let Some(completion) = self.completion.take() {
            complete(&completion, outcome);
        }
    }
}

impl<R> Drop for Completer<R> {
    fn drop(&mut self) {
        if let Some(completion) = self.completion.take() {
            complete(
                &completion,
                Err(WorkbenchError::RecoveryRequired(
                    "A core worker stopped before completing the request. Retry it.".into(),
                )),
            );
        }
    }
}

fn complete<R>(completion: &Mutex<CompletionState<R>>, outcome: Result<R, WorkbenchError>) {
    let waker = {
        let mut state = recover_lock(completion);
        state.outcome = Some(outcome);
        state.waker.take()
    };
    if let Some(waker) = waker {
        waker.wake();
    }
}

/// The caller's side of an admitted job. Dropping it before the result arrives cancels the job.
struct Running<R> {
    completion: Arc<Mutex<CompletionState<R>>>,
    cancellation: Cancellation,
    settled: bool,
}

impl<R> Future for Running<R> {
    type Output = Result<R, WorkbenchError>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let outcome = {
            let mut state = recover_lock(&self.completion);
            match state.outcome.take() {
                Some(outcome) => Some(outcome),
                None => {
                    state.waker = Some(context.waker().clone());
                    None
                }
            }
        };
        match outcome {
            Some(outcome) => {
                self.settled = true;
                Poll::Ready(outcome)
            }
            None => Poll::Pending,
        }
    }
}

impl<R> Drop for Running<R> {
    fn drop(&mut self) {
        if !self.settled {
            self.cancellation.cancel();
        }
    }
}

/// Wakes futures at their deadlines from one thread. Alarms are keyed by deadline and a sequence
/// number, so the earliest alarm is the first map entry.
struct Timer {
    state: Mutex<TimerState>,
    changed: Condvar,
}

struct TimerState {
    alarms: BTreeMap<(Instant, u64), Waker>,
    next: u64,
    closed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AlarmKey(Instant, u64);

impl Timer {
    /// Arms (or re-arms) an alarm that wakes `waker` at `deadline`.
    fn arm(&self, previous: Option<AlarmKey>, deadline: Instant, waker: &Waker) -> AlarmKey {
        let mut state = recover_lock(&self.state);
        if let Some(AlarmKey(at, sequence)) = previous {
            if at == deadline {
                if let Some(armed) = state.alarms.get_mut(&(at, sequence)) {
                    if !armed.will_wake(waker) {
                        *armed = waker.clone();
                    }
                    return AlarmKey(at, sequence);
                }
            } else {
                state.alarms.remove(&(at, sequence));
            }
        }
        let sequence = state.next;
        state.next += 1;
        state.alarms.insert((deadline, sequence), waker.clone());
        let earliest = state.alarms.keys().next() == Some(&(deadline, sequence));
        drop(state);
        if earliest {
            self.changed.notify_one();
        }
        AlarmKey(deadline, sequence)
    }

    fn disarm(&self, AlarmKey(at, sequence): AlarmKey) {
        recover_lock(&self.state).alarms.remove(&(at, sequence));
    }

    fn run(&self) {
        let mut state = recover_lock(&self.state);
        loop {
            if state.closed {
                return;
            }
            let now = Instant::now();
            let mut due = Vec::new();
            while let Some(entry) = state.alarms.first_entry() {
                if entry.key().0 > now {
                    break;
                }
                due.push(entry.remove());
            }
            if !due.is_empty() {
                drop(state);
                for waker in due {
                    waker.wake();
                }
                state = recover_lock(&self.state);
                continue;
            }
            state = match state.alarms.keys().next().map(|(at, _)| *at) {
                Some(at) => {
                    let wait = at.saturating_duration_since(now);
                    match self.changed.wait_timeout(state, wait) {
                        Ok((state, _)) => state,
                        Err(poisoned) => poisoned.into_inner().0,
                    }
                }
                None => self
                    .changed
                    .wait(state)
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
            };
        }
    }
}

/// Completes after a delay without occupying a thread. Dropping it disarms its alarm.
pub(crate) struct Sleep<'a> {
    timer: &'a Timer,
    deadline: Instant,
    alarm: Option<AlarmKey>,
}

impl<'a> Sleep<'a> {
    fn new(timer: &'a Timer, delay: Duration) -> Self {
        Self {
            timer,
            deadline: Instant::now() + delay,
            alarm: None,
        }
    }
}

impl Future for Sleep<'_> {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        if Instant::now() >= self.deadline {
            if let Some(alarm) = self.alarm.take() {
                self.timer.disarm(alarm);
            }
            return Poll::Ready(());
        }
        let previous = self.alarm.take();
        let deadline = self.deadline;
        self.alarm = Some(self.timer.arm(previous, deadline, context.waker()));
        Poll::Pending
    }
}

impl Drop for Sleep<'_> {
    fn drop(&mut self) {
        if let Some(alarm) = self.alarm.take() {
            self.timer.disarm(alarm);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
