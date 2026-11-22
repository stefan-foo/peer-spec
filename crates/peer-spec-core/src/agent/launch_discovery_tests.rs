//! SPEC-014 D12: the launch discovers once, and every window adopts its result without starting
//! another discovery or waiting forever.
use super::*;
use crate::agent::{ModelRef, ProviderKind};
use crate::execution::tests::block_on;
use crate::preferences::InlineChatDefaults;
use crate::review::test_support::ProposalFixture;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::Wake;

/// Settings whose default model is the test provider's and whose Codex does not exist, so a
/// discovery settles at once with an unavailable Codex and starts no process.
fn configure(app: &Workbench) {
    configure_executable(
        app,
        crate::test_support::absolute("/missing/peer-spec-launch-codex"),
    );
}

/// Settings whose default model is the test provider's, with `executable` as the saved Codex.
fn configure_executable(app: &Workbench, executable: String) {
    app.save_provider_program(
        crate::agent::ProviderKind::Codex,
        crate::agent::ProviderProgram {
            enabled: true,
            executable_path: Some(executable),
        },
    )
    .unwrap();
    app.configure_agent(InlineChatDefaults {
        model: ModelRef {
            provider: ProviderKind::Fake,
            model_id: crate::agent::providers::fake::models()[0].id.clone(),
        },
        reasoning_effort: "standard".into(),
    })
    .unwrap();
}

/// Counts its wakes.
#[derive(Default)]
struct CountingWaker(AtomicUsize);
impl Wake for CountingWaker {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn windows_adopt_the_launch_discovery_without_starting_another() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    configure(&app);
    // Nothing ran yet: a window offers its manual discovery.
    assert!(block_on(app.latest_agent_setup()).is_none());

    let launch = app.discover_agent_at_launch();
    // A second start (another window, a retry) discovers nothing more.
    block_on(app.discover_agent_at_launch()).unwrap();
    // A window that opens while the launch discovery runs waits for it.
    let adopted = std::thread::scope(|scope| {
        let window = scope.spawn(|| block_on(app.latest_agent_setup()));
        block_on(launch).unwrap();
        window.join().unwrap()
    })
    .expect("the window adopts the launch discovery");
    assert!(!adopted.available, "the configured Codex does not exist");
    assert!(adopted.diagnostic.is_some());
    // A window opened later reads the same result.
    let later = block_on(app.latest_agent_setup()).unwrap();
    assert_eq!(later.diagnostic, adopted.diagnostic);
}

/// Refresh models records its result for windows opened later, also without a launch discovery;
/// a launch future dropped before it ran settles, so no window waits for it.
#[test]
fn a_refresh_is_the_latest_setup_and_a_dropped_launch_settles() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    configure(&app);
    drop(app.discover_agent_at_launch());
    assert!(block_on(app.latest_agent_setup()).is_none());
    let refreshed = app.discover_agent().unwrap();
    let latest = block_on(app.latest_agent_setup()).expect("the refresh is recorded");
    assert_eq!(latest.diagnostic, refreshed.diagnostic);
    assert_eq!(latest.models.len(), refreshed.models.len());
}

/// SPEC-021: every change of the latest setup is announced, so every window adopts it; a provider
/// read without a settled setup discovers every provider rather than recording that one alone.
#[test]
fn setup_changes_are_announced_and_a_provider_read_without_a_setup_discovers_all() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    configure(&app);
    let announced = |after: u64| {
        app.core
            .changes()
            .notices_after(after)
            .iter()
            .any(|notice| notice.kind == crate::ChangeKind::AgentSetupChanged {})
    };
    assert!(block_on(app.latest_agent_setup()).is_none());
    let before = app.latest_change_sequence();
    let codex = app
        .check_provider(ProviderKind::Codex, &crate::Cancellation::new())
        .unwrap();
    let latest = block_on(app.latest_agent_setup()).expect("the check is recorded");
    assert_eq!(latest.providers.len(), ProviderKind::all().len());
    assert!(latest.providers.contains(&codex));
    assert!(!latest.available, "the configured Codex does not exist");
    assert!(announced(before));

    let before = app.latest_change_sequence();
    app.discover_agent().unwrap();
    assert!(announced(before));
}

/// SPEC-021: a provider read while the launch discovery runs is not lost: it applies to the
/// launch's setup when that settles, which may have read the provider before the change.
#[test]
fn a_provider_change_during_the_launch_discovery_applies_to_its_setup() {
    let discovery = LatestDiscovery::default();
    let changes = crate::change_feed::ChangeFeed::new();
    discovery.begin().expect("the launch starts");
    assert!(
        discovery
            .update(
                |setup| setup.diagnostic = Some("checked again".into()),
                &changes
            )
            .is_none()
    );
    discovery.record(
        &AgentSetup {
            available: true,
            diagnostic: None,
            models: Vec::new(),
            configuration: None,
            providers: Vec::new(),
        },
        &changes,
    );
    match &recover_lock(&discovery.slot).state {
        State::Settled(Some(setup)) => {
            assert_eq!(setup.diagnostic.as_deref(), Some("checked again"));
        }
        _ => panic!("the launch settled with its setup"),
    }
    // Without a settled setup nothing is recorded; the caller discovers every provider.
    let empty = LatestDiscovery::default();
    assert!(
        empty
            .update(|setup| setup.available = true, &changes)
            .is_some()
    );
}

/// A host that will start the launch discovery schedules it first: a window opened in between
/// waits for it instead of finding nothing, and closing releases it when the discovery never starts.
#[test]
fn a_scheduled_launch_makes_a_window_wait_and_closing_releases_it() {
    let discovery = LatestDiscovery::default();
    let waker = Waker::from(Arc::new(CountingWaker::default()));
    let mut context = Context::from_waker(&waker);
    // Nothing scheduled: a window finds nothing at once.
    assert!(matches!(
        discovery.poll_settled(&mut context),
        Poll::Ready(None)
    ));
    discovery.schedule();
    assert!(discovery.poll_settled(&mut context).is_pending());
    // The scheduled launch begins once; it settles with its setup for every window.
    assert!(discovery.begin().is_some());
    assert!(discovery.begin().is_none(), "a launch discovers once");
    assert!(discovery.poll_settled(&mut context).is_pending());

    let closed = LatestDiscovery::default();
    closed.schedule();
    assert!(closed.poll_settled(&mut context).is_pending());
    closed.cancel();
    assert!(matches!(
        closed.poll_settled(&mut context),
        Poll::Ready(None)
    ));
    assert!(
        closed.begin().is_none(),
        "a closed workbench starts no launch"
    );
}

#[test]
fn a_waiting_window_is_woken_and_a_discarded_launch_never_leaves_it_waiting() {
    let discovery = LatestDiscovery::default();
    let cancellation = discovery.begin().expect("the first launch starts");
    assert!(discovery.begin().is_none(), "a launch discovers once");
    let counter = Arc::new(CountingWaker::default());
    let waker = Waker::from(Arc::clone(&counter));
    let mut context = Context::from_waker(&waker);
    assert!(discovery.poll_settled(&mut context).is_pending());
    assert!(discovery.poll_settled(&mut context).is_pending());

    // Shutdown cancels the running discovery's token and waits, within its bound, for it to end.
    discovery.cancel();
    assert!(cancellation.is_cancelled());
    assert!(!discovery.wait_until_settled(std::time::Instant::now()));

    // The launch ends without a setup (cancelled, or discarded before it ran): the window wakes
    // once and offers its manual discovery.
    discovery.settle(None, false);
    assert_eq!(counter.0.load(Ordering::SeqCst), 1);
    assert!(discovery.wait_until_settled(std::time::Instant::now()));
    assert!(matches!(
        discovery.poll_settled(&mut context),
        Poll::Ready(None)
    ));
}

/// Quitting while the launch discovery waits on a provider that never answers ends that provider
/// and the discovery within the close bound: close does not wait for the provider's own timeout,
/// and no window is left waiting.
#[test]
fn close_ends_a_running_launch_discovery_and_its_provider() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let started = fixture.root.join("provider-started");
    let executable = crate::test_support::fake_provider::install(
        &fixture.root,
        "launch-provider",
        &serde_json::json!({"start": [{"touch": started.to_str().unwrap()}, {"stall": true}]}),
    );
    configure_executable(&app, executable.to_string_lossy().into_owned());
    let launch = app.discover_agent_at_launch();
    let outcome = std::thread::scope(|scope| {
        let running = scope.spawn(|| block_on(launch));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !started.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "the provider never started"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let closing = std::time::Instant::now();
        app.close().unwrap();
        assert!(
            closing.elapsed() < std::time::Duration::from_secs(10),
            "close waited {:?}",
            closing.elapsed()
        );
        running.join().unwrap()
    });
    assert!(
        matches!(outcome, Err(WorkbenchError::Cancelled(_))),
        "{outcome:?}"
    );
    assert!(block_on(app.latest_agent_setup()).is_none());
}
