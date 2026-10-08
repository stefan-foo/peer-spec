//! Change-feed checks: publication after commit with committed versions, nothing for a rolled-back
//! transaction, one `Resync` for a lost subscriber, and a long-poll that holds no lane
//! (REQ-050.4; SCN-163, SCN-204). Rendezvous use channels or the feed itself, never sleeps.
use super::*;
use crate::execution::tests::block_on;
use crate::execution::{ExecutorConfig, Lane, LaneLimits};
use crate::review::test_support::ProposalFixture;
use crate::{Cancellation, Workbench, WorkbenchError};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::task::Wake;
use std::time::Instant;

/// Bound for a rendezvous that only times out when the behavior under test regressed.
const WAIT: Duration = Duration::from_secs(30);

/// A disposable data directory and project folder, removed on drop.
struct Projects {
    root: PathBuf,
}
impl Projects {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("peer-spec-change-feed-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        Self {
            root: crate::platform::canonicalize(&root).unwrap(),
        }
    }
    fn write(&self, relative: &str, bytes: &[u8]) {
        let path = self.root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    fn path(&self, relative: &str) -> String {
        self.root.join(relative).to_str().unwrap().to_owned()
    }
    fn app(&self) -> Workbench {
        Workbench::new(self.root.join("state").to_str().unwrap()).unwrap()
    }
}
impl Drop for Projects {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The notices available after `after`, without waiting.
fn available(app: &Workbench, after: u64) -> Vec<ChangeNotice> {
    block_on(app.wait_for_changes(after, Duration::ZERO)).unwrap()
}

/// Counts wake-ups of a future polled by hand.
#[derive(Default)]
struct CountingWaker(AtomicUsize);
impl Wake for CountingWaker {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn recovery(id: &str) -> ChangeKind {
    ChangeKind::RecoveryChanged {
        specification_id: id.into(),
    }
}

/// A saved setting publishes one notice naming its area, a refused save publishes none, and the
/// provider switches save without a default model.
#[test]
fn settings_saves_publish_their_area() {
    let projects = Projects::new();
    let app = projects.app();
    let start = app.latest_change_sequence();
    app.save_presentation_preferences(Default::default())
        .unwrap();
    app.save_agent_switches(crate::agent::AgentSwitches {
        mcp_servers_enabled: false,
        ..Default::default()
    })
    .unwrap();
    let mut invalid = crate::preferences::PresentationPreferences::default();
    invalid.appearance = "neon".into();
    assert!(app.save_presentation_preferences(invalid).is_err());
    let kinds: Vec<ChangeKind> = available(&app, start)
        .into_iter()
        .map(|notice| notice.kind)
        .collect();
    assert_eq!(
        kinds,
        vec![
            ChangeKind::SettingsChanged {
                area: SettingsArea::Presentation
            },
            ChangeKind::SettingsChanged {
                area: SettingsArea::Agent
            },
        ]
    );
    assert!(!app.agent_switches().unwrap().mcp_servers_enabled);
    assert_eq!(app.agent_configuration().unwrap(), None);
}

/// SCN-204: each catalog commit publishes `CatalogChanged` after its commit, in commit order,
/// carrying the generation that the published catalog (a refetch) reports.
#[test]
fn catalog_notices_carry_the_generation_a_refetch_returns() {
    let projects = Projects::new();
    projects.write("project/specs/First/README.md", b"# First\n");
    let app = projects.app();
    let start = app.latest_change_sequence();
    let project = app
        .add_project(
            &projects.path("project"),
            "Project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap()
        .project_id;
    projects.write("project/specs/Second/README.md", b"# Second\n");
    app.refresh_project(&project).unwrap();
    let generations: Vec<u64> = available(&app, start)
        .into_iter()
        .filter_map(|notice| match notice.kind {
            ChangeKind::CatalogChanged { generation } => Some(generation),
            _ => None,
        })
        .collect();
    assert!(generations.len() >= 2, "{generations:?}");
    assert!(generations.windows(2).all(|pair| pair[0] < pair[1]));
    let refetched = app.core.published_catalog();
    assert_eq!(generations.last().copied(), Some(refetched.generation));
    assert!(
        refetched
            .snapshot
            .projects
            .iter()
            .flat_map(|p| &p.specifications)
            .any(|s| s.title == "Second")
    );
}

/// A posted message publishes `ConversationChanged` after its commit with the discussion's
/// committed version; a refetch returns that version and the posted message.
#[test]
fn a_conversation_post_publishes_the_version_a_refetch_returns() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let before = app.read_conversation(&fixture.conversation_id).unwrap();
    let start = app.latest_change_sequence();
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, "A later reply")
        .unwrap();
    let submission = app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let versions: Vec<u64> = available(&app, start)
        .into_iter()
        .filter_map(|notice| match notice.kind {
            ChangeKind::ConversationChanged {
                conversation_id,
                version,
            } if conversation_id == fixture.conversation_id => Some(version),
            _ => None,
        })
        .collect();
    assert_eq!(versions.len(), 1, "one notice per committed post");
    let committed: i64 = app
        .core
        .reads()
        .unwrap()
        .query_row(
            "SELECT version FROM conversations WHERE id=?1",
            [&fixture.conversation_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(versions[0], u64::try_from(committed).unwrap());
    let after = app.read_conversation(&fixture.conversation_id).unwrap();
    assert_eq!(after.message_version, before.message_version + 1);
    assert!(
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .iter()
            .any(|message| message.id == submission.message_id)
    );
    // Re-publishing without a new commit adds nothing.
    let latest = app.latest_change_sequence();
    crate::conversations::publish_changed(&app.writer().unwrap(), &fixture.conversation_id)
        .unwrap();
    assert_eq!(app.latest_change_sequence(), latest);
}

#[test]
fn an_unreadable_conversation_commit_publishes_one_resync() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let before = app.latest_change_sequence();
    crate::conversations::publish_changed(&app.writer().unwrap(), "missing-discussion").unwrap();
    let notices = available(&app, before);
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, ChangeKind::Resync);
}

/// A transaction that rolls back publishes nothing, and no notice can be appended while a
/// transaction is open.
#[test]
fn a_rolled_back_transaction_publishes_nothing() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, "Refused reply")
        .unwrap();
    let version = |app: &Workbench| -> i64 {
        app.core
            .reads()
            .unwrap()
            .query_row(
                "SELECT version FROM conversations WHERE id=?1",
                [&fixture.conversation_id],
                |row| row.get(0),
            )
            .unwrap()
    };
    let before = version(&app);
    app.writer()
        .unwrap()
        .store
        .connection
        .execute_batch(
            "CREATE TEMP TRIGGER refuse_submission BEFORE INSERT ON submissions BEGIN SELECT RAISE(ABORT,'Injected submission failure'); END;",
        )
        .unwrap();
    let start = app.latest_change_sequence();
    // The message and the discussion's version change inside the transaction, then it aborts.
    assert!(
        app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
            .is_err()
    );
    assert_eq!(app.latest_change_sequence(), start);
    assert_eq!(version(&app), before);
    // Publishing inside an open transaction is refused rather than announcing a change that may
    // still roll back.
    let state = app.writer().unwrap();
    let transaction = state.store.connection.unchecked_transaction().unwrap();
    assert!(matches!(
        state.publish(ChangeKind::Resync),
        Err(WorkbenchError::RecoveryRequired(_))
    ));
    drop(transaction);
    drop(state);
    assert_eq!(app.latest_change_sequence(), start);
}

/// A subscriber that falls more than the retained window behind receives exactly one `Resync`
/// carrying the latest sequence, then continues from there; a subscriber inside the window
/// receives its notices; a cursor from another feed is told to resynchronize.
#[test]
fn a_lost_subscriber_receives_exactly_one_resync() {
    let projects = Projects::new();
    let app = projects.app();
    let lost = app.latest_change_sequence();
    for _ in 0..SUBSCRIBER_QUEUE + 5 {
        app.core.changes().publish(recovery("spec"));
    }
    let latest = app.latest_change_sequence();
    assert_eq!(latest, lost + SUBSCRIBER_QUEUE as u64 + 5);
    assert_eq!(
        available(&app, lost),
        vec![ChangeNotice {
            sequence: latest,
            kind: ChangeKind::Resync
        }]
    );
    assert!(available(&app, latest).is_empty());
    let behind = available(&app, latest - 10);
    assert_eq!(behind.len(), 10);
    assert!(behind.iter().all(|notice| notice.kind == recovery("spec")));
    assert_eq!(behind.last().map(|notice| notice.sequence), Some(latest));
    // The oldest retained notice is still deliverable without a Resync.
    let oldest = latest - SUBSCRIBER_QUEUE as u64;
    assert_eq!(available(&app, oldest).len(), SUBSCRIBER_QUEUE);
    assert_eq!(
        available(&app, latest + 7),
        vec![ChangeNotice {
            sequence: latest,
            kind: ChangeKind::Resync
        }]
    );
}

/// Versioned notices are published once per committed version and never go backwards.
#[test]
fn versioned_notices_skip_versions_already_published() {
    let feed = ChangeFeed::new();
    let run = |version| ChangeKind::RunChanged {
        run_id: "run".into(),
        version,
    };
    assert!(feed.publish(run(2)));
    assert!(!feed.publish(run(2)));
    assert!(!feed.publish(run(1)));
    assert!(feed.publish(run(3)));
    assert!(feed.publish(ChangeKind::SteeringChanged {
        run_id: "run".into(),
        version: 1,
    }));
    // Unversioned notices are always published.
    assert!(feed.publish(recovery("spec")));
    assert!(feed.publish(recovery("spec")));
    // Five notices were published: runs 2 and 3, the steering notice and both recovery notices.
    assert_eq!(feed.latest_sequence(), 5);
}

/// A long-poll resolves empty at its timeout and early on a notice. While pending it holds no lane
/// worker: more waits than the lane's threads and queue are pending, yet a request on that lane
/// runs at once, nothing is refused and the lane keeps its single worker.
#[test]
fn a_waiting_call_holds_no_lane_and_resolves_on_a_notice_or_its_timeout() {
    let projects = Projects::new();
    let app = projects.app();
    let one = LaneLimits {
        threads: 1,
        queue: 1,
    };
    let executor = Executor::start(ExecutorConfig {
        interactive: one,
        mutation: one,
        external: one,
        admission_wait: Duration::from_millis(100),
        retry_backoff: Vec::new(),
    })
    .unwrap();
    let latest = app.latest_change_sequence();

    let started = Instant::now();
    let timed_out =
        block_on(app.wait_for_changes_on(&executor, latest, Duration::from_millis(50))).unwrap();
    assert!(timed_out.is_empty());
    assert!(started.elapsed() >= Duration::from_millis(50));

    let waker = Arc::new(CountingWaker::default());
    let waker_handle = Waker::from(waker.clone());
    let mut context = Context::from_waker(&waker_handle);
    let mut waits: Vec<_> = (0..8)
        .map(|_| Box::pin(app.wait_for_changes_on(&executor, latest, WAIT)))
        .collect();
    for wait in &mut waits {
        assert!(wait.as_mut().poll(&mut context).is_pending());
    }
    let answer = block_on(executor.submit(Lane::Interactive, Cancellation::new(), |_| Ok(7)));
    assert_eq!(answer.unwrap(), 7);
    assert_eq!(executor.live_workers(Lane::Interactive), 1);
    assert_eq!(executor.refused_admissions(Lane::Interactive), 0);

    app.core.changes().publish(recovery("spec"));
    assert!(waker.0.load(Ordering::SeqCst) >= 1);
    for wait in &mut waits {
        match wait.as_mut().poll(&mut context) {
            Poll::Ready(Ok(notices)) => {
                assert_eq!(notices.len(), 1);
                assert_eq!(notices[0].kind, recovery("spec"));
            }
            other => panic!("the wait did not resolve on the notice: {other:?}"),
        }
    }

    // A wait already pending on another thread resolves as soon as a notice is published, long
    // before its timeout.
    let cursor = app.latest_change_sequence();
    let (waiting, ready) = mpsc::channel();
    let started = Instant::now();
    let notices = std::thread::scope(|scope| {
        let app = &app;
        let executor = &executor;
        let waiter = scope.spawn(move || {
            let mut wait = Box::pin(app.wait_for_changes_on(executor, cursor, WAIT));
            let waker = Waker::from(Arc::new(CountingWaker::default()));
            assert!(
                wait.as_mut()
                    .poll(&mut Context::from_waker(&waker))
                    .is_pending()
            );
            waiting.send(()).unwrap();
            block_on(wait)
        });
        ready.recv_timeout(WAIT).unwrap();
        app.core.changes().publish(recovery("other"));
        waiter.join().unwrap().unwrap()
    });
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, recovery("other"));
    assert!(started.elapsed() < WAIT);
}

/// A wait longer than the bound is refused rather than truncated.
#[test]
fn an_overlong_wait_is_refused() {
    let projects = Projects::new();
    let app = projects.app();
    assert!(matches!(
        block_on(app.wait_for_changes(0, LONGEST_WAIT + Duration::from_secs(1))),
        Err(WorkbenchError::InvalidInput(_))
    ));
}
