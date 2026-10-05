//! Operation cancellation and scan supersession (REQ-050.3; SCN-200). Rendezvous use channels
//! with a bounded wait and the observation hook, never sleeps.
use super::*;
use crate::execution::tests::block_on;
use crate::review::test_support::ProposalFixture;
use crate::{CatalogSnapshot, Workbench};
use std::sync::{Arc, mpsc};
use std::time::Duration;

/// Bound for a rendezvous that only times out when the behavior under test regressed.
const WAIT: Duration = Duration::from_secs(30);

/// A disposable directory with one project holding one specification, removed on drop.
struct Project {
    root: PathBuf,
}
impl Project {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("peer-spec-operations-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("project/specs/First")).unwrap();
        std::fs::write(root.join("project/specs/First/README.md"), "# First\n").unwrap();
        Self {
            root: crate::platform::canonicalize(&root).unwrap(),
        }
    }
    fn app(&self) -> Workbench {
        Workbench::new(self.root.join("state").to_str().unwrap()).unwrap()
    }
    fn add(&self, app: &Workbench) -> String {
        app.add_project(
            self.root.join("project").to_str().unwrap(),
            "Project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap()
        .project_id
    }
    fn write_specification(&self, name: &str) {
        let folder = self.root.join("project/specs").join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("README.md"), format!("# {name}\n")).unwrap();
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Pauses this thread's next project walk until `resume` receives, after reporting `started`.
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

fn id(value: &str) -> OperationId {
    OperationId::new(value).unwrap()
}

#[test]
fn operation_identifiers_are_bounded_and_unique_while_running() {
    assert!(OperationId::new("").is_err());
    assert!(OperationId::new("x".repeat(129)).is_err());
    assert!(OperationId::new("line\nbreak").is_err());
    let registry = OperationRegistry::new();
    let first = registry.register(id("scan"), Lane::External).unwrap();
    assert!(matches!(
        registry.register(id("scan"), Lane::External),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(registry.active(), vec![(id("scan"), Lane::External)]);
    drop(first);
    assert!(registry.active().is_empty());
    assert!(registry.register(id("scan"), Lane::External).is_ok());
}

#[test]
fn cancelling_is_idempotent_and_reaches_an_operation_that_starts_later() {
    let registry = OperationRegistry::new();
    let running = registry.register(id("running"), Lane::External).unwrap();
    registry.cancel(&id("running"));
    registry.cancel(&id("running"));
    assert!(running.cancellation().is_cancelled());
    drop(running);
    // A finished or unknown identifier is accepted without effect.
    registry.cancel(&id("finished-or-unknown"));
    // A cancel that overtook its operation's start cancels it as soon as it registers.
    registry.cancel(&id("not-started"));
    let late = registry
        .register(id("not-started"), Lane::Interactive)
        .unwrap();
    assert!(late.cancellation().is_cancelled());
    let unrelated = registry
        .register(id("unrelated"), Lane::Interactive)
        .unwrap();
    assert!(!unrelated.cancellation().is_cancelled());
}

#[test]
fn supersession_keys_separate_background_scans_from_user_mutations() {
    let registry = OperationRegistry::new();
    let path = Path::new("/work/project");
    let root_save = Cancellation::new();
    let _root_save = registry.begin_scan(ScanKind::UserMutation, "p", path, &root_save);
    let refresh = Cancellation::new();
    let _refresh = registry.begin_scan(ScanKind::Background, "p", path, &refresh);
    assert!(
        !root_save.is_cancelled(),
        "a background refresh never cancels a root save"
    );
    let newer = Cancellation::new();
    let _newer = registry.begin_scan(ScanKind::Background, "p", path, &newer);
    assert!(refresh.is_cancelled(), "a newer background scan supersedes");
    assert!(!newer.is_cancelled() && !root_save.is_cancelled());
    let other = Cancellation::new();
    let _other = registry.begin_scan(ScanKind::Background, "q", Path::new("/work/q"), &other);
    let second_save = Cancellation::new();
    let _second_save = registry.begin_scan(ScanKind::UserMutation, "p", path, &second_save);
    assert!(
        newer.is_cancelled(),
        "a user mutation supersedes background scans"
    );
    assert!(root_save.is_cancelled(), "and an older user mutation");
    assert!(!other.is_cancelled() && !second_save.is_cancelled());
    registry.cancel_project_scans("q");
    assert!(other.is_cancelled());
}

#[test]
fn checkout_roots_cancel_scans_by_path_component() {
    let registry = OperationRegistry::new();
    let nested = Cancellation::new();
    let root = Cancellation::new();
    let sibling = Cancellation::new();
    let finished = Cancellation::new();
    let _nested = registry.begin_scan(
        ScanKind::Background,
        "nested",
        Path::new("/work/repo/sub"),
        &nested,
    );
    let _root = registry.begin_scan(
        ScanKind::UserMutation,
        "root",
        Path::new("/work/repo"),
        &root,
    );
    let _sibling = registry.begin_scan(
        ScanKind::Background,
        "sibling",
        Path::new("/work/repository"),
        &sibling,
    );
    drop(registry.begin_scan(
        ScanKind::Background,
        "finished",
        Path::new("/work/repo/done"),
        &finished,
    ));
    registry.cancel_scans_under(Path::new("/work/repo"));
    assert!(nested.is_cancelled() && root.is_cancelled());
    assert!(
        !sibling.is_cancelled(),
        "a shared name prefix is not a path prefix"
    );
    assert!(
        !finished.is_cancelled(),
        "a settled scan is no longer registered"
    );
}

/// SCN-200: cancelling a project scan by its operation identifier while the scan is walking
/// settles it as cancelled, and the published catalog keeps only already-committed state.
#[test]
fn a_scan_cancelled_by_its_operation_identifier_commits_nothing() {
    let project = Project::new();
    let app = Arc::new(project.app());
    let project_id = project.add(&app);
    project.write_specification("Second");
    let before = app.core.published_catalog();
    let (started, observing) = mpsc::channel();
    let (resume, resumed) = mpsc::channel();
    let operation = {
        let app = app.clone();
        std::thread::spawn(move || {
            let worker = app.clone();
            block_on(
                app.run_operation(Lane::External, id("scan-1"), move |cancellation| {
                    // Installed on the lane thread that runs the scan.
                    pause_during_observation(started, resumed);
                    worker.refresh_project_with_cancellation(&project_id, &cancellation)
                }),
            )
        })
    };
    observing.recv_timeout(WAIT).unwrap();
    assert_eq!(
        app.active_operations(),
        vec![(id("scan-1"), Lane::External)]
    );
    block_on(app.cancel_operation(id("scan-1"))).unwrap();
    resume.send(()).unwrap();
    let result = operation.join().unwrap();
    assert!(
        matches!(result, Err(WorkbenchError::Cancelled(_))),
        "{result:?}"
    );
    let after = app.core.published_catalog();
    assert_eq!(after.generation, before.generation, "nothing was published");
    assert_eq!(titles(&app.list_catalog().unwrap()), vec!["First"]);
    assert!(app.active_operations().is_empty());
    // Cancelling the settled operation again has no effect.
    block_on(app.cancel_operation(id("scan-1"))).unwrap();
}

/// SCN-200: a storage cleanup cancelled by its operation identifier removes nothing further.
#[test]
fn a_cleanup_cancelled_by_its_operation_identifier_removes_nothing() {
    let fixture = ProposalFixture::new();
    let app = Arc::new(fixture.app());
    let run_folder = fixture.root.join("state/agent-runs").join(&fixture.run_id);
    assert!(run_folder.exists());
    let (started, running) = mpsc::channel();
    let (resume, resumed) = mpsc::channel::<()>();
    let operation = {
        let app = app.clone();
        std::thread::spawn(move || {
            let worker = app.clone();
            block_on(
                app.run_operation(Lane::External, id("cleanup"), move |cancellation| {
                    started.send(()).unwrap();
                    resumed.recv_timeout(WAIT).unwrap();
                    worker.clear_temporary_storage(&cancellation)
                }),
            )
        })
    };
    running.recv_timeout(WAIT).unwrap();
    block_on(app.cancel_operation(id("cleanup"))).unwrap();
    resume.send(()).unwrap();
    let result = operation.join().unwrap();
    assert!(
        matches!(result, Err(WorkbenchError::Cancelled(_))),
        "{result:?}"
    );
    assert!(run_folder.exists(), "the cancelled cleanup removed nothing");
}

/// A background refresh that runs while a root save is discovering never cancels the save.
#[test]
fn a_background_refresh_never_cancels_a_root_save() {
    let project = Project::new();
    let app = project.app();
    let project_id = project.add(&app);
    std::fs::create_dir_all(project.root.join("project/more/Third")).unwrap();
    std::fs::write(
        project.root.join("project/more/Third/README.md"),
        "# Third\n",
    )
    .unwrap();
    let (started, observing) = mpsc::channel();
    let (resume, resumed) = mpsc::channel();
    std::thread::scope(|scope| {
        let app = &app;
        let project_id = &project_id;
        let save = scope.spawn(move || {
            pause_during_observation(started, resumed);
            app.set_project_roots(project_id, vec!["specs".into(), "more".into()])
        });
        // The roots are saved and the save's discovery is walking.
        observing.recv_timeout(WAIT).unwrap();
        app.refresh_project(project_id).unwrap();
        resume.send(()).unwrap();
        let saved = save.join().unwrap().unwrap();
        assert_eq!(saved.projects[0].roots, vec!["specs", "more"]);
        assert_eq!(titles(&saved), vec!["First", "Third"]);
    });
}

/// A root save cancels the project's running background refresh, which commits nothing.
#[test]
fn a_root_save_supersedes_a_running_background_refresh() {
    let project = Project::new();
    let app = project.app();
    let project_id = project.add(&app);
    project.write_specification("Second");
    let (started, observing) = mpsc::channel();
    let (resume, resumed) = mpsc::channel();
    std::thread::scope(|scope| {
        let app = &app;
        let project_id = &project_id;
        let refresh = scope.spawn(move || {
            pause_during_observation(started, resumed);
            app.refresh_project(project_id)
        });
        observing.recv_timeout(WAIT).unwrap();
        let saved = app
            .set_project_roots(project_id, vec!["specs".into()])
            .unwrap();
        assert_eq!(titles(&saved), vec!["First", "Second"]);
        resume.send(()).unwrap();
        let superseded = refresh.join().unwrap();
        assert!(
            matches!(superseded, Err(WorkbenchError::Cancelled(_))),
            "{superseded:?}"
        );
    });
}
