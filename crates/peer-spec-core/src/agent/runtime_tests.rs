//! Runtime-drop bounds with a worker that ignores cancellation and a provider that ignores EOF.
use super::*;
use crate::test_support::{fake_provider, wait_until};

/// Windows cannot ignore TerminateJobObject. The harder runtime case is a worker that never
/// reaches teardown: drop must detach it at its bound, even while its child remains alive.
#[test]
fn runtime_drop_is_bounded_when_a_worker_ignores_cancellation() {
    let root = std::env::temp_dir().join(format!("peer-runtime-drop-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let ready = root.join("ready");
    let executable = fake_provider::install(
        &root,
        "provider",
        &serde_json::json!({
            "start": [{"touch": ready}, {"stall": true}]
        }),
    );
    let (started, start) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let (finished, finish) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let mut command = std::process::Command::new(executable);
        command.stdin(std::process::Stdio::piped());
        let mut tree = crate::platform::ProcessTree::spawn(&mut command).unwrap();
        started.send(tree.child().id()).unwrap();
        // Deliberately ignore the runtime cancellation, as a wedged worker would.
        let _ = released.recv();
        tree.kill();
        tree.child_mut().wait().unwrap();
        finished.send(()).unwrap();
        Ok(())
    });
    let pid = start.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(wait_until(Duration::from_secs(5), || ready.exists()));
    let cancellation = Cancellation::new();
    let (commands, _receiver) = mpsc::sync_channel(1);
    let runtime = AgentRuntime::default();
    runtime.active.lock().unwrap().insert(
        "wedged-worker".into(),
        ActiveRun {
            lane: crate::agent::RunLane::Turn,
            project_id: None,
            automatic: false,
            answer: false,
            conversation_id: "discussion".into(),
            specification_id: Some("specification".into()),
            cancellation: cancellation.clone(),
            commands,
            worker,
            phase: Arc::new(WorkerPhase::default()),
        },
    );
    let (returned, returns) = mpsc::channel();
    let dropping = std::thread::spawn(move || {
        let started = Instant::now();
        drop(runtime);
        returned.send(started.elapsed()).unwrap();
    });
    let result = returns.recv_timeout(SHUTDOWN_JOIN_BOUND + Duration::from_secs(2));
    let child_still_running = !crate::platform::fixtures::process_is_gone(pid);
    // Always release the worker, including when the deadline assertion below fails.
    drop(release);
    finish.recv_timeout(Duration::from_secs(5)).unwrap();
    dropping.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
    let elapsed = result.expect("AgentRuntime::drop exceeded its bound");
    assert!(elapsed >= SHUTDOWN_JOIN_BOUND);
    assert!(
        elapsed < SHUTDOWN_JOIN_BOUND + Duration::from_secs(2),
        "{elapsed:?}"
    );
    assert!(
        child_still_running,
        "drop returned by detaching, not by waiting for this child"
    );
    assert!(cancellation.check().is_err());
    assert!(crate::platform::fixtures::process_is_gone(pid));
}
