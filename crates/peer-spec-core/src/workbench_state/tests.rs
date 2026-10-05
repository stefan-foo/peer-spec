//! Concurrency checks for the split core state: snapshot publication, prepare → commit and the
//! checkout reservation. Rendezvous use channels with a bounded wait, never sleeps.
use super::*;
use crate::review::test_support::ProposalFixture;
use crate::{Workbench, WorkbenchError};
use std::sync::mpsc;
use std::time::Duration;

/// Bound for a rendezvous that only times out when the behavior under test regressed.
const WAIT: Duration = Duration::from_secs(30);

/// A disposable data directory and projects, removed on drop.
struct Projects {
    root: PathBuf,
}
impl Projects {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("peer-spec-core-state-{}", uuid::Uuid::new_v4()));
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
    fn app(&self) -> Workbench {
        Workbench::new(self.root.join("state").to_str().unwrap()).unwrap()
    }
    fn path(&self, relative: &str) -> String {
        self.root.join(relative).to_str().unwrap().to_owned()
    }
}
impl Drop for Projects {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Installs a hook that reports when this thread's project walk starts and then waits.
fn pause_during_observation(started: mpsc::Sender<()>, resume: mpsc::Receiver<()>) {
    crate::catalog::DURING_OBSERVATION.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            started.send(()).unwrap();
            resume.recv_timeout(WAIT).unwrap();
        }))
    });
}

fn titles(catalog: &CatalogSnapshot) -> Vec<String> {
    let mut titles: Vec<_> = catalog
        .projects
        .iter()
        .flat_map(|p| &p.specifications)
        .filter(|s| s.available)
        .map(|s| s.title.clone())
        .collect();
    titles.sort();
    titles
}

/// SCN-204: two scans observe concurrently and commit one after the other; the published
/// catalog contains both changes and its generation advanced once per publication.
#[test]
fn concurrent_scans_publish_both_changes_with_increasing_generations() {
    let projects = Projects::new();
    projects.write("one/specs/First/README.md", b"# First\n");
    projects.write("two/specs/Second/README.md", b"# Second\n");
    let app = projects.app();
    let one = app
        .add_project(&projects.path("one"), "One", crate::ProjectTrust::Trusted)
        .unwrap()
        .project_id;
    let two = app
        .add_project(&projects.path("two"), "Two", crate::ProjectTrust::Trusted)
        .unwrap()
        .project_id;
    projects.write("one/specs/Added one/README.md", b"# Added one\n");
    projects.write("two/specs/Added two/README.md", b"# Added two\n");
    let (started, observing) = mpsc::channel();
    let (resume_one, resumed_one) = mpsc::channel();
    let (resume_two, resumed_two) = mpsc::channel();
    let (results, initial) = std::thread::scope(|scope| {
        let app = &app;
        let started_one = started.clone();
        let first = scope.spawn(move || {
            pause_during_observation(started_one, resumed_one);
            app.refresh_project(&one)
        });
        let second = scope.spawn(move || {
            pause_during_observation(started, resumed_two);
            app.refresh_project(&two)
        });
        // Both walks run at the same time: neither holds the writer while observing.
        observing.recv_timeout(WAIT).unwrap();
        observing.recv_timeout(WAIT).unwrap();
        let initial = app.core.published_catalog().generation;
        resume_one.send(()).unwrap();
        resume_two.send(()).unwrap();
        (
            [
                first.join().unwrap().unwrap(),
                second.join().unwrap().unwrap(),
            ],
            initial,
        )
    });
    let published = app.core.published_catalog();
    assert_eq!(published.generation, initial + 2);
    let expected = vec!["Added one", "Added two", "First", "Second"];
    assert_eq!(titles(&published.snapshot), expected);
    assert_eq!(titles(&app.list_catalog().unwrap()), expected);
    // The later publication includes the earlier commit; neither scan's view can lose the other.
    assert!(results.iter().any(|catalog| titles(catalog) == expected));
}

/// A project walk holds no lock: catalog and document reads, and a writer command, complete
/// while the walk is paused mid-observation.
#[test]
fn project_walk_does_not_block_reads_or_the_writer() {
    let projects = Projects::new();
    projects.write("project/specs/Walked/README.md", b"# Walked\n");
    let app = projects.app();
    let added = app
        .add_project(
            &projects.path("project"),
            "Project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap();
    let specification = added.catalog.projects[0].specifications[0].clone();
    let (started, observing) = mpsc::channel();
    let (resume, resumed) = mpsc::channel();
    std::thread::scope(|scope| {
        let app = &app;
        let project_id = added.project_id.clone();
        let walk = scope.spawn(move || {
            pause_during_observation(started, resumed);
            app.refresh_project(&project_id)
        });
        observing.recv_timeout(WAIT).unwrap();
        let (done, finished) = mpsc::channel();
        let specification_id = specification.id.clone();
        scope.spawn(move || {
            let outcome = (|| {
                app.list_catalog()?;
                app.read_document(&specification_id, "README.md")?;
                app.document_revision(&specification_id, "README.md")?;
                app.rename_specification(&specification_id, "Renamed while walking")
            })();
            done.send(outcome.map(|catalog| titles(&catalog))).unwrap();
        });
        let renamed = finished
            .recv_timeout(WAIT)
            .expect("reads and the writer stay available during a walk")
            .unwrap();
        assert_eq!(renamed, ["Renamed while walking"]);
        resume.send(()).unwrap();
        walk.join().unwrap().unwrap();
    });
    assert_eq!(
        titles(&app.list_catalog().unwrap()),
        ["Renamed while walking"]
    );
}

fn object_files(directory: &Path) -> usize {
    let mut count = 0;
    for shard in std::fs::read_dir(directory.join("objects")).unwrap() {
        let shard = shard.unwrap();
        if shard.file_type().unwrap().is_dir() {
            count += std::fs::read_dir(shard.path()).unwrap().count();
        }
    }
    count
}

fn captured_asset_rows(app: &Workbench) -> i64 {
    app.writer()
        .unwrap()
        .store
        .connection
        .query_row("SELECT COUNT(*) FROM captured_assets", [], |row| row.get(0))
        .unwrap()
}

/// SCN-202: checking, reading and rendering never store objects or captured assets; the revision
/// changes only when the saved bytes change, and equals the rendered revision.
#[test]
fn revision_checks_and_reads_store_nothing() {
    let projects = Projects::new();
    projects.write(
        "spec/README.md",
        b"# Images\n\n![Diagram](images/diagram.png)\n",
    );
    projects.write("spec/images/diagram.png", b"raster fixture");
    let app = projects.app();
    let spec = app.open_specification(&projects.path("spec")).unwrap();
    let data = projects.root.join("state");
    let revision = app.document_revision(&spec.id, "README.md").unwrap();
    for _ in 0..3 {
        let document = app.read_document(&spec.id, "README.md").unwrap();
        assert_eq!(document.revision, revision);
        let asset = app.read_asset(&spec.id, "images/diagram.png").unwrap();
        assert_eq!(asset.bytes, b"raster fixture");
        assert!(document.html.contains(&format!(
            "data-ps-asset=\"images/diagram.png\" data-ps-asset-spec=\"{}\" data-ps-asset-revision=\"{}\"",
            spec.id, asset.revision
        )));
        assert_eq!(
            app.document_revision(&spec.id, "README.md").unwrap(),
            revision
        );
    }
    assert_eq!(object_files(&data), 0);
    assert_eq!(captured_asset_rows(&app), 0);

    // Saving identical bytes is not a change; new bytes are, and match the rendered revision.
    projects.write(
        "spec/README.md",
        b"# Images\n\n![Diagram](images/diagram.png)\n",
    );
    assert_eq!(
        app.document_revision(&spec.id, "README.md").unwrap(),
        revision
    );
    projects.write("spec/README.md", b"# Changed\n");
    let changed = app.document_revision(&spec.id, "README.md").unwrap();
    assert_ne!(changed, revision);
    assert_eq!(
        app.read_document(&spec.id, "README.md").unwrap().revision,
        changed
    );
    assert!(matches!(
        app.document_revision(&spec.id, "images/diagram.png"),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert_eq!(object_files(&data), 0);
}

/// A checkout reservation refuses agent admission for paths under its root and is released
/// when its holder unwinds.
#[test]
fn checkout_reservation_refuses_admission_and_is_released_on_panic() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let trigger = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let version = app
        .read_conversation(&fixture.conversation_id)
        .unwrap()
        .message_version;
    let admit = || {
        app.begin_agent_action(
            &fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            version,
            &trigger.id,
            crate::agent::AgentActionIntent::Answer,
            None,
        )
    };
    // Registered paths are canonical (the temporary directory may be behind a symbolic link).
    let root = crate::platform::canonicalize(&fixture.root).unwrap();
    let reservation = app.writer().unwrap().reserve_checkout(&root).unwrap();
    assert!(matches!(
        admit(),
        Err(WorkbenchError::Conflict(message)) if message.contains("Git checkout")
    ));
    assert!(
        app.writer()
            .unwrap()
            .reserve_checkout(&root.join("spec"))
            .is_err()
    );
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _held = reservation;
        panic!("The Git process failed unexpectedly.");
    }));
    assert!(unwound.is_err());
    // Released: a new admission is no longer refused by the checkout (it may fail later for
    // the fixture's missing provider configuration).
    assert!(!matches!(
        admit(),
        Err(WorkbenchError::Conflict(message)) if message.contains("Git checkout")
    ));
    app.writer()
        .unwrap()
        .reserve_checkout(&root)
        .unwrap()
        .release(&mut app.writer().unwrap());
}

/// A panic inside a writer section that left a transaction open poisons the writer; the next
/// section rolls that transaction back and continues on the same connection (design §3.2).
#[test]
fn a_writer_poisoned_with_an_open_transaction_rolls_back_and_continues() {
    let projects = Projects::new();
    let app = projects.app();
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let state = app.writer().unwrap();
        state
            .store
            .connection
            .execute_batch(
                "BEGIN IMMEDIATE; CREATE TABLE poison_probe(x INTEGER); INSERT INTO poison_probe VALUES(1);",
            )
            .unwrap();
        panic!("fault injected inside a writer section");
    }));
    assert!(unwound.is_err());
    assert!(app.core.writer.is_poisoned());
    let state = app.writer().unwrap();
    assert!(!app.core.writer.is_poisoned());
    assert!(state.store.connection.is_autocommit());
    let probes: i64 = state
        .store
        .connection
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name='poison_probe'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(probes, 0, "the interrupted transaction did not commit");
    drop(state);
    projects.write("project/specs/First/README.md", b"# First\n");
    app.add_project(
        &projects.path("project"),
        "Project",
        crate::ProjectTrust::Trusted,
    )
    .unwrap();
}

/// Every writer section is recorded in the hold-time histogram (REQ-072.4).
#[test]
fn writer_sections_are_recorded_in_the_hold_time_histogram() {
    let projects = Projects::new();
    let app = projects.app();
    app.reset_writer_hold_times();
    drop(app.writer().unwrap());
    assert_eq!(app.writer_hold_times().count, 1);
    projects.write("project/specs/First/README.md", b"# First\n");
    app.add_project(
        &projects.path("project"),
        "Project",
        crate::ProjectTrust::Trusted,
    )
    .unwrap();
    let holds = app.writer_hold_times();
    assert!(holds.count > 1);
    assert_eq!(holds.bucket_counts.iter().sum::<u64>(), holds.count);
    app.reset_writer_hold_times();
    assert_eq!(app.writer_hold_times().count, 0);
}
