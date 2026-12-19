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
    assert_eq!(latest.providers.len(), ProviderKind::offered().count());
    assert!(latest.providers.contains(&codex));
    assert!(!latest.available, "the configured Codex does not exist");
    assert!(announced(before));

    let before = app.latest_change_sequence();
    app.discover_agent().unwrap();
    assert!(announced(before));
}

/// A long-running Refresh models cannot put a provider back in the picker after another
/// window turned it off and checked it. Both the initiating and observing windows see the
/// same result.
#[test]
fn an_older_manual_refresh_preserves_a_newer_provider_check() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    configure(&app);
    app.discover_agent().unwrap();

    let started = fixture.root.join("refresh-started");
    let release = fixture.root.join("release-refresh");
    let executable = crate::test_support::fake_provider::install(
        &fixture.root,
        "slow-refresh",
        &serde_json::json!({"start": [
            {"touch": started}, {"wait_file": release}, {"exit": 1}
        ]}),
    );
    configure_executable(&app, executable.to_string_lossy().into_owned());
    let (checked, refreshed) = std::thread::scope(|scope| {
        let refreshing = scope.spawn(|| app.discover_agent());
        let deadline = Instant::now() + std::time::Duration::from_secs(20);
        while !started.exists() {
            assert!(Instant::now() < deadline, "the refresh never reached Codex");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let mut program = app.provider_program(ProviderKind::Codex).unwrap();
        program.enabled = false;
        app.save_provider_program(ProviderKind::Codex, program)
            .unwrap();
        let checked = app.check_provider(ProviderKind::Codex, &Cancellation::new());
        std::fs::write(&release, "").unwrap();
        (checked.unwrap(), refreshing.join().unwrap().unwrap())
    });
    assert_eq!(checked.state, crate::agent::InstallState::Disabled);
    let latest = block_on(app.latest_agent_setup()).unwrap();
    for setup in [refreshed, latest] {
        assert!(
            setup.providers.contains(&checked),
            "a stale refresh replaced the checked status"
        );
        assert!(
            setup
                .models
                .iter()
                .all(|model| model.provider != ProviderKind::Codex)
        );
        assert!(
            setup
                .providers
                .iter()
                .any(|status| status.provider == ProviderKind::Fake)
        );
    }
}

/// SPEC-021: a provider read while the launch discovery runs is not lost: it applies to the
/// launch's setup when that settles, which may have read the provider before the change.
#[test]
fn a_provider_change_during_the_launch_discovery_applies_to_its_setup() {
    let discovery = LatestDiscovery::default();
    let changes = crate::change_feed::ChangeFeed::new();
    let (cancellation, launch) = discovery.begin().expect("the launch starts");
    let checked = crate::agent::ProviderStatus::disabled(ProviderKind::Codex);
    let (accepted, needs_setup) = discovery.update(
        discovery.next_read(),
        checked.clone(),
        Some((Vec::new(), None)),
        &changes,
    );
    assert_eq!(accepted, checked);
    assert!(
        !needs_setup,
        "the launch will supply the rest of the catalog"
    );
    let older = crate::agent::ProviderStatus::new(
        ProviderKind::Codex,
        true,
        None,
        None,
        crate::agent::InstallState::NotInstalled,
        crate::agent::SignInState::NotRequired,
    );
    let snapshot = discovery.record(launch, vec![(older, Vec::new())], None, &changes);
    assert!(snapshot.providers.contains(&checked));
    assert!(snapshot.diagnostic.is_none());

    // Publishing the catalog does not release ownership of the launch's actual worker.
    discovery.cancel();
    assert!(cancellation.is_cancelled());
    assert!(!discovery.wait_until_settled(Instant::now()));
    discovery.finish_launch();
    assert!(discovery.wait_until_settled(Instant::now()));
    assert!(recover_lock(&discovery.slot).complete);

    let empty = LatestDiscovery::default();
    let (_, needs_setup) = empty.update(empty.next_read(), checked, None, &changes);
    assert!(
        needs_setup,
        "a check before launch must supply the other providers"
    );
}

/// Signing in supplies a status, not a model list. A catalog can still fill its models without
/// overwriting the newer account status, even if the catalog belongs to that sign-in itself.
#[test]
fn an_account_status_and_the_first_model_list_merge_independently() {
    let discovery = LatestDiscovery::default();
    let changes = crate::change_feed::ChangeFeed::new();
    let catalog = discovery.next_read();
    let sign_in = discovery.next_read();
    let provider = ProviderKind::Fake;
    let signed_in = crate::agent::ProviderStatus::new(
        provider,
        true,
        None,
        None,
        crate::agent::InstallState::Ready,
        crate::agent::SignInState::NotRequired,
    );
    let (_, needs_setup) = discovery.update(sign_in, signed_in.clone(), None, &changes);
    assert!(needs_setup);
    let models = crate::agent::providers::fake::models();
    let stale = crate::agent::ProviderStatus::disabled(provider);
    let first = discovery.record(
        catalog,
        vec![(stale.clone(), models.clone())],
        None,
        &changes,
    );
    assert!(first.providers.contains(&signed_in));
    assert_eq!(first.models.len(), models.len());
    let same_read = discovery.record(sign_in, vec![(stale, models.clone())], None, &changes);
    assert!(same_read.providers.contains(&signed_in));
    let (accepted, _) = discovery.update(
        catalog,
        crate::agent::ProviderStatus::disabled(provider),
        Some((Vec::new(), None)),
        &changes,
    );
    assert_eq!(accepted, signed_in);
    assert_eq!(discovery.models().len(), models.len());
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
    let (cancellation, _) = discovery.begin().expect("the first launch starts");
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
    discovery.finish_launch();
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
