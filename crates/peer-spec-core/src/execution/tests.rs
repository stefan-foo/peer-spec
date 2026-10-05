//! Lane admission, panic containment and the retry budget (REQ-050.2, 050.5; SCN-201).
use super::*;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::task::Wake;

/// Wakes a parked test thread.
struct ThreadWaker(std::thread::Thread);
impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Drives a future on the calling thread; futures here never block their poller.
pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        std::thread::park();
    }
}

fn small(admission_wait: Duration, retry_backoff: Vec<Duration>) -> Arc<Executor> {
    let one = LaneLimits {
        threads: 1,
        queue: 1,
    };
    Arc::new(
        Executor::start(ExecutorConfig {
            interactive: one,
            mutation: one,
            external: one,
            admission_wait,
            retry_backoff,
        })
        .unwrap(),
    )
}

/// Occupies `lane`'s only worker and its only queue place until the returned sender is dropped.
/// Returns the submitting threads so that the test can join them.
fn fill(
    executor: &Arc<Executor>,
    lane: Lane,
) -> (
    mpsc::Sender<()>,
    Vec<std::thread::JoinHandle<Result<(), WorkbenchError>>>,
) {
    let (release, gate) = mpsc::channel::<()>();
    let gate = Arc::new(Mutex::new(gate));
    let (started, running) = mpsc::channel();
    let mut threads = Vec::new();
    for index in 0..2 {
        let executor = executor.clone();
        let gate = gate.clone();
        let started = started.clone();
        threads.push(std::thread::spawn(move || {
            block_on(executor.submit(lane, Cancellation::new(), move |_| {
                // The second job starts after the test stopped listening.
                let _ = started.send(index);
                // Disconnection releases the gate.
                let _ = gate.lock().unwrap().recv();
                Ok(())
            }))
        }));
        if index == 0 {
            // The first job is running, so the second one stays queued.
            assert_eq!(running.recv_timeout(Duration::from_secs(5)).unwrap(), 0);
        }
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while recover_lock(&executor.lanes[lane.index()].state)
        .jobs
        .is_empty()
    {
        assert!(Instant::now() < deadline, "the second job was not queued");
        std::thread::yield_now();
    }
    (release, threads)
}

#[test]
fn design_sizes_and_budget_are_the_defaults() {
    let config = ExecutorConfig::default();
    assert_eq!(
        (config.interactive.threads, config.interactive.queue),
        (4, 64)
    );
    assert_eq!((config.mutation.threads, config.mutation.queue), (2, 32));
    assert_eq!((config.external.threads, config.external.queue), (2, 16));
    assert_eq!(config.admission_wait, Duration::from_secs(2));
    assert_eq!(
        config.retry_backoff,
        [50, 200, 800].map(Duration::from_millis).to_vec()
    );
}

#[test]
fn a_panicking_job_returns_recovery_required_and_the_lane_keeps_its_workers() {
    let executor = small(Duration::from_millis(100), Vec::new());
    let before = executor.live_workers(Lane::Mutation);
    assert_eq!(before, 1);
    let panicked = block_on(executor.submit(
        Lane::Mutation,
        Cancellation::new(),
        |_| -> Result<(), WorkbenchError> { panic!("fault injected by the test") },
    ));
    assert!(
        matches!(&panicked, Err(WorkbenchError::RecoveryRequired(message)) if message.contains("fault injected")),
        "{panicked:?}"
    );
    for value in 0..3 {
        assert_eq!(
            block_on(executor.submit(Lane::Mutation, Cancellation::new(), move |_| Ok(value)))
                .unwrap(),
            value
        );
    }
    assert_eq!(executor.live_workers(Lane::Mutation), before);
}

#[test]
fn a_full_lane_refuses_without_running_the_job() {
    let executor = small(Duration::from_millis(100), Vec::new());
    let (release, threads) = fill(&executor, Lane::Interactive);
    let ran = Arc::new(AtomicBool::new(false));
    let marker = ran.clone();
    let refused = block_on(
        executor.submit(Lane::Interactive, Cancellation::new(), move |_| {
            marker.store(true, Ordering::SeqCst);
            Ok(())
        }),
    );
    assert!(
        matches!(refused, Err(WorkbenchError::NotAdmitted(_))),
        "{refused:?}"
    );
    assert_eq!(refused.unwrap_err().code(), "not_admitted");
    drop(release);
    for thread in threads {
        thread.join().unwrap().unwrap();
    }
    assert!(!ran.load(Ordering::SeqCst), "a refused job never runs");
    assert_eq!(executor.refused_admissions(Lane::Interactive), 1);
}

#[test]
fn a_waiting_caller_is_admitted_when_a_place_frees_within_the_bound() {
    let executor = small(Duration::from_secs(5), Vec::new());
    let (release, threads) = fill(&executor, Lane::External);
    let waiting = {
        let executor = executor.clone();
        std::thread::spawn(move || {
            block_on(executor.submit(Lane::External, Cancellation::new(), |_| Ok(7)))
        })
    };
    std::thread::sleep(Duration::from_millis(50));
    drop(release);
    assert_eq!(waiting.join().unwrap().unwrap(), 7);
    for thread in threads {
        thread.join().unwrap().unwrap();
    }
    assert_eq!(executor.refused_admissions(Lane::External), 0);
}

#[test]
fn the_control_lane_admits_while_every_other_lane_is_full() {
    let executor = small(Duration::from_millis(100), Vec::new());
    let mut held = Vec::new();
    for lane in [Lane::Interactive, Lane::Mutation, Lane::External] {
        held.push(fill(&executor, lane));
    }
    for value in 0..20 {
        assert_eq!(
            block_on(executor.submit(Lane::Control, Cancellation::new(), move |_| Ok(value)))
                .unwrap(),
            value
        );
    }
    assert_eq!(executor.refused_admissions(Lane::Control), 0);
    for (release, threads) in held {
        drop(release);
        for thread in threads {
            thread.join().unwrap().unwrap();
        }
    }
}

#[test]
fn not_admitted_is_returned_after_three_transparent_retries() {
    let backoff = [10, 20, 40].map(Duration::from_millis).to_vec();
    let executor = small(Duration::from_millis(30), backoff.clone());
    let (release, threads) = fill(&executor, Lane::Mutation);
    let started = Instant::now();
    let refused = block_on(executor.submit(Lane::Mutation, Cancellation::new(), |_| Ok(())));
    assert!(matches!(refused, Err(WorkbenchError::NotAdmitted(_))));
    assert_eq!(
        executor.refused_admissions(Lane::Mutation),
        4,
        "one attempt and three retries"
    );
    assert!(started.elapsed() >= Duration::from_millis(4 * 30 + 10 + 20 + 40));
    drop(release);
    for thread in threads {
        thread.join().unwrap().unwrap();
    }
}

#[test]
fn dropping_a_waiting_submission_discards_its_job_and_dropping_a_running_one_cancels_it() {
    let executor = small(Duration::from_secs(5), Vec::new());
    let (release, threads) = fill(&executor, Lane::Interactive);
    let ran = Arc::new(AtomicBool::new(false));
    let marker = ran.clone();
    {
        let mut waiting =
            std::pin::pin!(
                executor.submit(Lane::Interactive, Cancellation::new(), move |_| {
                    marker.store(true, Ordering::SeqCst);
                    Ok(())
                })
            );
        let mut context = Context::from_waker(Waker::noop());
        assert!(waiting.as_mut().poll(&mut context).is_pending());
    }
    drop(release);
    for thread in threads {
        thread.join().unwrap().unwrap();
    }
    // Every queued job has run; the dropped one was never queued.
    block_on(executor.submit(Lane::Interactive, Cancellation::new(), |_| Ok(()))).unwrap();
    assert!(!ran.load(Ordering::SeqCst));

    let (started, running) = mpsc::channel();
    let (stopped, observed) = mpsc::channel();
    {
        let mut admitted = std::pin::pin!(executor.submit(
            Lane::Interactive,
            Cancellation::new(),
            move |cancellation| {
                started.send(()).unwrap();
                while !cancellation.is_cancelled() {
                    std::thread::yield_now();
                }
                stopped.send(()).unwrap();
                Ok(())
            }
        ));
        let mut context = Context::from_waker(Waker::noop());
        assert!(admitted.as_mut().poll(&mut context).is_pending());
        running.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    observed.recv_timeout(Duration::from_secs(5)).unwrap();
}

#[test]
fn a_job_cancelled_while_queued_does_not_run() {
    let executor = small(Duration::from_secs(5), Vec::new());
    let cancellation = Cancellation::new();
    cancellation.cancel();
    let result = block_on(executor.submit(
        Lane::External,
        cancellation,
        |_| -> Result<(), WorkbenchError> { panic!("a cancelled job must not run") },
    ));
    assert!(
        matches!(result, Err(WorkbenchError::Cancelled(_))),
        "{result:?}"
    );
}

#[test]
fn queue_wait_is_recorded_per_lane() {
    let executor = small(Duration::from_secs(1), Vec::new());
    executor.reset_queue_wait();
    for _ in 0..3 {
        block_on(executor.submit(Lane::Interactive, Cancellation::new(), |_| Ok(()))).unwrap();
    }
    assert_eq!(executor.queue_wait(Lane::Interactive).count, 3);
    assert_eq!(executor.queue_wait(Lane::Mutation).count, 0);
    executor.reset_queue_wait();
    assert_eq!(executor.queue_wait(Lane::Interactive).count, 0);
}
