//! SPEC-014 D12: the launch discovers once, and every window adopts its result without starting
//! another discovery or waiting forever.
use super::*;
use crate::agent::{AgentConfiguration, ModelRef, ProviderKind};
use crate::execution::tests::block_on;
use crate::review::test_support::ProposalFixture;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::Wake;

/// Settings whose default model is the test provider's and whose Codex does not exist, so a
/// discovery settles at once with an unavailable Codex and starts no process.
fn configure(app: &Workbench) {
    app.configure_agent(AgentConfiguration {
        executable_path: crate::test_support::absolute("/missing/peer-spec-launch-codex"),
        model: ModelRef {
            provider: ProviderKind::Fake,
            model_id: crate::agent::providers::fake::models()[0].id.clone(),
        },
        reasoning_effort: "standard".into(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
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
    assert_eq!(later.executable_path, adopted.executable_path);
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

    // Shutdown cancels the running discovery's token.
    discovery.cancel();
    assert!(cancellation.is_cancelled());

    // The launch ends without a setup (cancelled, or discarded before it ran): the window wakes
    // once and offers its manual discovery.
    discovery.settle(None, false);
    assert_eq!(counter.0.load(Ordering::SeqCst), 1);
    assert!(matches!(
        discovery.poll_settled(&mut context),
        Poll::Ready(None)
    ));
}
