//! Core watch set checks (REQ-047.5; SCN-213): component-wise event matching, debounce and
//! maximum wait on a virtual clock, fencing, the open-document check and the detached task. Time
//! is driven by passing instants to the pure coalescer and to `note_at` / `take_due_at`; nothing
//! here sleeps or depends on the real timer.
use super::*;
use crate::execution::tests::block_on;
use crate::{ChangeNotice, ProjectRow, Workbench};
use std::sync::mpsc;

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn project_owner(id: &str) -> WatchOwner {
    WatchOwner::Project {
        project_id: id.into(),
    }
}

fn current(owner: &WatchOwner, fence: Fence) -> HashMap<WatchOwner, Fence> {
    HashMap::from([(owner.clone(), fence)])
}

// ---------------------------------------------------------------------------------------------
// Coalescer
// ---------------------------------------------------------------------------------------------

/// Events within the debounce window collapse into one refresh, 300 ms after the last of them.
#[test]
fn a_burst_fires_once_after_the_debounce() {
    let start = Instant::now();
    let owner = project_owner("p");
    let fence = Fence(1);
    let mut coalescer = Coalescer::new(DEBOUNCE, MAX_WAIT);
    for at in [0, 50, 120] {
        coalescer.note(owner.clone(), fence, start + ms(at));
    }
    assert_eq!(coalescer.next_deadline(), Some(start + ms(420)));
    let early = coalescer.take_due(start + ms(419), &current(&owner, fence));
    assert!(early.run.is_empty() && early.dropped.is_empty());
    let due = coalescer.take_due(start + ms(420), &current(&owner, fence));
    assert_eq!(due.run, [owner]);
    assert_eq!(coalescer.next_deadline(), None);
}

/// SCN-213: a process that rewrites a file every 100 ms never lets the debounce expire, yet the
/// refresh fires once per maximum wait for the whole minute.
#[test]
fn a_steady_writer_triggers_a_refresh_every_maximum_wait() {
    let start = Instant::now();
    let owner = project_owner("p");
    let fence = Fence(1);
    let mut coalescer = Coalescer::new(DEBOUNCE, MAX_WAIT);
    let mut fired = Vec::new();
    let mut elapsed = 0;
    while elapsed <= 60_000 {
        let now = start + ms(elapsed);
        // The timer fires at each deadline that passed before this event arrives.
        while let Some(deadline) = coalescer
            .next_deadline()
            .filter(|deadline| *deadline <= now)
        {
            let due = coalescer.take_due(deadline, &current(&owner, fence));
            assert_eq!(due.run, std::slice::from_ref(&owner));
            fired.push(deadline);
            coalescer.finish(&owner);
        }
        coalescer.note(owner.clone(), fence, now);
        elapsed += 100;
    }
    assert_eq!(fired.len(), 30, "one refresh per 2 s over one minute");
    assert_eq!(fired[0], start + MAX_WAIT);
    assert!(
        fired.windows(2).all(|pair| pair[1] - pair[0] == MAX_WAIT),
        "no refresh is postponed beyond the maximum wait"
    );
}

/// A refresh that outlasts the maximum wait is not started a second time while it runs; the
/// events that arrived meanwhile fire as soon as it finishes.
#[test]
fn a_running_refresh_is_not_repeated_until_it_finishes() {
    let start = Instant::now();
    let owner = project_owner("p");
    let fence = Fence(1);
    let mut coalescer = Coalescer::new(DEBOUNCE, MAX_WAIT);
    coalescer.note(owner.clone(), fence, start);
    assert_eq!(
        coalescer
            .take_due(start + DEBOUNCE, &current(&owner, fence))
            .run,
        std::slice::from_ref(&owner)
    );
    for at in [400, 1_500, 2_900] {
        coalescer.note(owner.clone(), fence, start + ms(at));
    }
    // Past every deadline, but the first refresh is still running.
    assert_eq!(coalescer.next_deadline(), None);
    let busy = coalescer.take_due(start + ms(10_000), &current(&owner, fence));
    assert!(busy.run.is_empty() && busy.dropped.is_empty());
    coalescer.finish(&owner);
    assert!(coalescer.next_deadline().is_some());
    let next = coalescer.take_due(start + ms(10_000), &current(&owner, fence));
    assert_eq!(next.run, [owner]);
}

/// Owners are independent: a quiet one is not held back by a steady one.
#[test]
fn owners_coalesce_independently() {
    let start = Instant::now();
    let (steady, quiet) = (project_owner("steady"), project_owner("quiet"));
    let mut coalescer = Coalescer::new(DEBOUNCE, MAX_WAIT);
    let fences = HashMap::from([(steady.clone(), Fence(1)), (quiet.clone(), Fence(2))]);
    coalescer.note(steady.clone(), Fence(1), start);
    coalescer.note(quiet.clone(), Fence(2), start + ms(100));
    coalescer.note(steady.clone(), Fence(1), start + ms(350));
    let due = coalescer.take_due(start + ms(400), &fences);
    assert_eq!(due.run, [quiet]);
    assert_eq!(coalescer.next_deadline(), Some(start + ms(650)));
}

/// Events noted under a fence that is no longer current are dropped, as are events of an owner
/// that no longer exists; events noted under a newer fence replace older pending ones.
#[test]
fn events_of_a_stale_fence_are_dropped() {
    let start = Instant::now();
    let owner = project_owner("p");
    let mut coalescer = Coalescer::new(DEBOUNCE, MAX_WAIT);
    coalescer.note(owner.clone(), Fence(1), start);
    let due = coalescer.take_due(start + DEBOUNCE, &current(&owner, Fence(2)));
    assert!(due.run.is_empty());
    assert_eq!(due.dropped, std::slice::from_ref(&owner));
    assert_eq!(coalescer.next_deadline(), None);

    coalescer.note(owner.clone(), Fence(1), start);
    let gone = coalescer.take_due(start + DEBOUNCE, &HashMap::new());
    assert_eq!(gone.dropped, std::slice::from_ref(&owner));

    coalescer.note(owner.clone(), Fence(1), start);
    coalescer.note(owner.clone(), Fence(2), start + ms(1_000));
    assert_eq!(coalescer.next_deadline(), Some(start + ms(1_300)));
    let due = coalescer.take_due(start + ms(1_300), &current(&owner, Fence(2)));
    assert_eq!(due.run, [owner]);
}

// ---------------------------------------------------------------------------------------------
// Resolution
// ---------------------------------------------------------------------------------------------

fn row(id: &str, path: &str, roots: &[&str]) -> ProjectRow {
    ProjectRow {
        id: id.into(),
        label: id.into(),
        path: path.into(),
        roots: roots.iter().map(|root| (*root).into()).collect(),
        specifications: Vec::new(),
        warnings: Vec::new(),
        catalog_generation: 1,
        trust: crate::ProjectTrust::Trusted,
        design_system: None,
    }
}

fn standalone(id: &str, path: &str) -> SpecificationRow {
    SpecificationRow {
        id: id.into(),
        project_id: None,
        title: id.into(),
        path: path.into(),
        relative_path: String::new(),
        available: true,
        modified_at: None,
        last_activity_at: None,
    }
}

fn affected(owners: &[ResolvedOwner], path: &str) -> Vec<WatchOwner> {
    let event = normalized(path).expect("absolute path");
    owners
        .iter()
        .filter(|owner| owner.is_affected_by(&event))
        .map(|owner| owner.owner.clone())
        .collect()
}

/// An event affects an owner when it equals a source, lies under one or contains one; a sibling
/// whose name merely starts with the source's name does not.
#[test]
fn events_match_sources_by_path_components() {
    let a = crate::test_support::absolute;
    let catalog = CatalogSnapshot {
        projects: vec![
            row("p", &a("/work/p"), &["specs", "docs/api"]),
            row("q", &a("/work/pq"), &["specs"]),
            row("none", &a("/work/none"), &[]),
        ],
        standalone_specs: vec![standalone("s", &a("/solo/Spec"))],
    };
    let owners = resolve_owners(&catalog);
    assert_eq!(owners.len(), 3, "an owner without sources is not resolved");
    let p = project_owner("p");
    let q = project_owner("q");
    let solo = WatchOwner::StandaloneSpecifications;

    assert_eq!(
        affected(&owners, &a("/work/p/specs/A/README.md")),
        std::slice::from_ref(&p)
    );
    assert_eq!(
        affected(&owners, &a("/work/p/specs")),
        std::slice::from_ref(&p)
    );
    assert_eq!(
        affected(&owners, &a("/work/p/docs/api/x.md")),
        std::slice::from_ref(&p)
    );
    // An ancestor of a source: a removed or recreated parent.
    assert_eq!(
        affected(&owners, &a("/work/p/docs")),
        std::slice::from_ref(&p)
    );
    assert_eq!(affected(&owners, &a("/work/p")), std::slice::from_ref(&p));
    assert_eq!(affected(&owners, &a("/work")), [p.clone(), q.clone()]);
    // Component-wise: `specs-old` is not `specs`, and `/work/pq` is not `/work/p`.
    assert!(affected(&owners, &a("/work/p/specs-old/x")).is_empty());
    assert!(affected(&owners, &a("/work/p/docs/apix")).is_empty());
    assert_eq!(affected(&owners, &a("/work/pq/specs/x")), [q]);
    assert!(affected(&owners, &a("/work/p2/specs/x")).is_empty());
    assert_eq!(
        affected(&owners, &a("/solo/Spec/README.md")),
        std::slice::from_ref(&solo)
    );
    assert_eq!(affected(&owners, &a("/solo")), [solo]);
    assert!(affected(&owners, &a("/solo/Specs")).is_empty());
    // Dot segments are resolved lexically before comparing.
    assert_eq!(
        affected(&owners, &a("/work/p/specs/../../pq/specs/x")),
        [project_owner("q")]
    );
}

#[test]
fn the_fence_changes_with_the_watched_sources_only() {
    let a = crate::test_support::absolute;
    let fence_of = |catalog: &CatalogSnapshot, id: &str| {
        resolve_owners(catalog)
            .into_iter()
            .find(|owner| owner.owner == project_owner(id))
            .map(|owner| owner.fence)
    };
    let original = CatalogSnapshot {
        projects: vec![row("p", &a("/work/p"), &["specs"])],
        standalone_specs: Vec::new(),
    };
    let mut renamed = original.clone();
    renamed.projects[0].label = "Renamed".into();
    renamed.projects[0].catalog_generation = 2;
    assert_eq!(fence_of(&original, "p"), fence_of(&renamed, "p"));
    let mut rerooted = original.clone();
    rerooted.projects[0].roots = vec!["docs".into()];
    assert_ne!(fence_of(&original, "p"), fence_of(&rerooted, "p"));
    let mut moved = original.clone();
    moved.projects[0].path = a("/elsewhere/p");
    assert_ne!(fence_of(&original, "p"), fence_of(&moved, "p"));
    assert_eq!(fence_of(&CatalogSnapshot::default(), "p"), None);
}

#[test]
fn relative_or_unsupported_event_paths_are_not_absolute() {
    let a = crate::test_support::absolute;
    assert_eq!(normalized("relative/path"), None);
    assert_eq!(normalized(""), None);
    assert_eq!(
        normalized(&a("/a/./b/../c")),
        Some(PathBuf::from(a("/a/c")))
    );
    assert_eq!(normalized(&a("/a/b/")), Some(PathBuf::from(a("/a/b"))));
    assert_eq!(normalized(&a("/../a")), Some(PathBuf::from(a("/a"))));
}

// ---------------------------------------------------------------------------------------------
// Open documents
// ---------------------------------------------------------------------------------------------

#[test]
fn open_documents_are_bounded_and_unique() {
    let watch = ProjectWatchSet::new();
    let document = |index: usize| OpenDocument {
        specification_id: "s".into(),
        relative_path: format!("doc-{index}.md"),
        revision: "r".into(),
    };
    assert!(
        watch
            .set_open_documents_for_view("main", (0..OPEN_DOCUMENT_LIMIT).map(document).collect())
            .is_ok()
    );
    assert!(matches!(
        watch
            .set_open_documents_for_view("main", (0..=OPEN_DOCUMENT_LIMIT).map(document).collect()),
        Err(WorkbenchError::Limit(_))
    ));
    assert!(matches!(
        watch.set_open_documents_for_view("main", vec![document(1), document(1)]),
        Err(WorkbenchError::InvalidInput(_))
    ));
    // A refused list leaves the previous one in place.
    assert_eq!(
        watch.lock().open_documents["main"].len(),
        OPEN_DOCUMENT_LIMIT
    );
}

#[test]
fn open_document_views_do_not_replace_each_other_and_release_on_close() {
    let watch = ProjectWatchSet::new();
    let document = OpenDocument {
        specification_id: "s".into(),
        relative_path: "tasks.md".into(),
        revision: "r".into(),
    };
    watch
        .set_open_documents_for_view("main", vec![document.clone()])
        .unwrap();
    watch
        .set_open_documents_for_view("discussion", vec![document.clone()])
        .unwrap();
    watch
        .set_open_documents_for_view("main", Vec::new())
        .unwrap();
    assert_eq!(watch.lock().open_documents["discussion"], vec![document]);
    assert!(!watch.lock().open_documents.contains_key("main"));
    assert!(matches!(
        watch.set_open_documents_for_view(
            "main",
            (0..OPEN_DOCUMENT_LIMIT)
                .map(|i| OpenDocument {
                    specification_id: "s".into(),
                    relative_path: format!("{i}.md"),
                    revision: "r".into(),
                })
                .collect()
        ),
        Err(WorkbenchError::Limit(_))
    ));
    assert_eq!(watch.lock().open_documents.len(), 1);
}

// ---------------------------------------------------------------------------------------------
// Detached tasks
// ---------------------------------------------------------------------------------------------

/// A future that completes when `open` is called, remembering the waker it was polled with.
struct Gate(Arc<Mutex<(bool, Option<Waker>)>>);

impl Future for Gate {
    type Output = ();
    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        let mut state = self.0.lock().unwrap();
        if state.0 {
            Poll::Ready(())
        } else {
            state.1 = Some(context.waker().clone());
            Poll::Pending
        }
    }
}

/// A detached task is polled once when spawned and again by the wake-up that follows, with no
/// runtime and no thread of its own; a panic while polling is contained.
#[test]
fn a_detached_task_runs_on_its_wakeups() {
    let gate = Arc::new(Mutex::new((false, None)));
    let (sender, receiver) = mpsc::channel();
    let waiting = Gate(gate.clone());
    spawn_detached(async move {
        waiting.await;
        sender.send(()).unwrap();
    });
    assert!(
        receiver.try_recv().is_err(),
        "the task waits for its wake-up"
    );
    let waker = {
        let mut state = gate.lock().unwrap();
        state.0 = true;
        state.1.take().expect("the task registered its waker")
    };
    waker.wake();
    assert!(
        receiver.try_recv().is_ok(),
        "the wake-up polled the task to completion"
    );

    // A panicking task neither unwinds into the caller nor blocks later tasks.
    spawn_detached(async { panic!("contained") });
    let (sender, receiver) = mpsc::channel();
    spawn_detached(async move { sender.send(()).unwrap() });
    assert!(receiver.try_recv().is_ok());
}

// ---------------------------------------------------------------------------------------------
// Workbench flows
// ---------------------------------------------------------------------------------------------

/// A disposable data directory with one project folder and one standalone folder.
struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("peer-spec-watch-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let fixture = Self {
            root: crate::platform::canonicalize(&root).unwrap(),
        };
        fixture.write("project/specs/First/README.md", b"# First\n");
        fixture.write("solo/Spec/README.md", b"# Solo\n");
        fixture
    }

    fn write(&self, relative: &str, bytes: &[u8]) {
        let path = self.root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    /// The native path of a `/`-separated fixture path, as the core reports paths.
    fn path(&self, relative: &str) -> String {
        relative
            .split('/')
            .fold(self.root.clone(), |path, name| path.join(name))
            .to_str()
            .unwrap()
            .to_owned()
    }

    fn app(&self) -> Workbench {
        Workbench::new(self.root.join("state").to_str().unwrap()).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn notices(app: &Workbench, after: u64) -> Vec<ChangeNotice> {
    block_on(app.wait_for_changes(after, Duration::ZERO)).unwrap()
}

/// Runs the batch that is due `after` the first event, as the timer would, and returns its owners.
fn run_due(app: &Workbench, now: Instant) -> Vec<WatchOwner> {
    let due = app.core.watch().take_due_at(&app.core, now);
    for owner in &due.run {
        app.core
            .watch()
            .refresh_owner(&app.core, owner, &Cancellation::new())
            .unwrap();
        app.core.watch().lock().coalescer.finish(owner);
    }
    due.run
}

/// A due batch scans the project (background scan) and, because the open document's saved bytes
/// changed, publishes `DocumentChanged` with the revision `document_revision` reports. A second
/// refresh without a further change publishes no second `DocumentChanged`.
#[test]
fn a_due_batch_refreshes_the_project_and_reports_changed_open_documents() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let added = app
        .add_project(
            &fixture.path("project"),
            "Project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap();
    let specification_id = added.catalog.projects[0].specifications[0].id.clone();
    let displayed = app
        .document_revision(&specification_id, "README.md")
        .unwrap();
    app.set_open_documents_for_view(
        "main",
        vec![OpenDocument {
            specification_id: specification_id.clone(),
            relative_path: "README.md".into(),
            revision: displayed.clone(),
        }],
    )
    .unwrap();
    // Another window of the same file must not duplicate the notice or lose its registration.
    app.set_open_documents_for_view(
        "discussion",
        vec![OpenDocument {
            specification_id: specification_id.clone(),
            relative_path: "README.md".into(),
            revision: displayed.clone(),
        }],
    )
    .unwrap();
    let start = app.latest_change_sequence();

    fixture.write("project/specs/Second/README.md", b"# Second\n");
    fixture.write("project/specs/First/README.md", b"# First, edited\n");
    let started = Instant::now();
    app.core
        .watch()
        .note_at(
            &app.core,
            &[fixture.path("project/specs/Second/README.md")],
            started,
        )
        .unwrap();
    assert!(
        run_due(&app, started + DEBOUNCE - ms(1)).is_empty(),
        "nothing fires before the debounce"
    );
    assert_eq!(
        run_due(&app, started + DEBOUNCE),
        [project_owner(&added.project_id)]
    );

    assert_eq!(
        app.list_catalog().unwrap().projects[0].specifications.len(),
        2
    );
    let edited = app
        .document_revision(&specification_id, "README.md")
        .unwrap();
    assert_ne!(edited, displayed);
    let published = notices(&app, start);
    assert!(
        published
            .iter()
            .any(|notice| matches!(notice.kind, ChangeKind::CatalogChanged { .. }))
    );
    let changed: Vec<_> = published
        .iter()
        .filter_map(|notice| match &notice.kind {
            ChangeKind::DocumentChanged {
                specification_id,
                relative_path,
                revision,
            } => Some((
                specification_id.as_str(),
                relative_path.as_str(),
                revision.as_str(),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        changed,
        [(specification_id.as_str(), "README.md", edited.as_str())]
    );

    let after_first = app.latest_change_sequence();
    app.core
        .watch()
        .note_at(
            &app.core,
            &[fixture.path("project/specs")],
            started + ms(5_000),
        )
        .unwrap();
    assert_eq!(run_due(&app, started + ms(6_000)).len(), 1);
    assert!(
        notices(&app, after_first)
            .iter()
            .all(|notice| !matches!(notice.kind, ChangeKind::DocumentChanged { .. })),
        "an unchanged document is not announced again"
    );
}

/// A specification without any Markdown file appears when its first file is written and is
/// unavailable again when that file is removed: the watch reacts to every file, not to `.md`.
#[test]
fn a_non_markdown_file_makes_a_specification_appear_and_disappear() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let added = app
        .add_project(
            &fixture.path("project"),
            "Project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap();
    let available = |app: &Workbench| {
        app.list_catalog().unwrap().projects[0]
            .specifications
            .iter()
            .filter(|specification| specification.available)
            .count()
    };
    assert_eq!(available(&app), 1);

    let started = Instant::now();
    let file = fixture.path("project/specs/Data/export.csv");
    fixture.write("project/specs/Data/export.csv", b"a,b");
    app.core
        .watch()
        .note_at(&app.core, std::slice::from_ref(&file), started)
        .unwrap();
    assert_eq!(
        run_due(&app, started + DEBOUNCE),
        [project_owner(&added.project_id)]
    );
    assert_eq!(available(&app), 2);

    std::fs::remove_file(&file).unwrap();
    let removed = started + ms(10_000);
    app.core
        .watch()
        .note_at(&app.core, std::slice::from_ref(&file), removed)
        .unwrap();
    run_due(&app, removed + DEBOUNCE);
    assert_eq!(available(&app), 1);
}

/// Standalone specifications are refreshed as one owner, and their open documents are checked.
#[test]
fn a_standalone_batch_refreshes_standalone_specifications_and_open_documents() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let opened = app.open_specification(&fixture.path("solo/Spec")).unwrap();
    let displayed = app.document_revision(&opened.id, "README.md").unwrap();
    app.set_open_documents_for_view(
        "main",
        vec![OpenDocument {
            specification_id: opened.id.clone(),
            relative_path: "README.md".into(),
            revision: displayed,
        }],
    )
    .unwrap();
    let start = app.latest_change_sequence();

    fixture.write("solo/Spec/README.md", b"# Solo, edited\n");
    let started = Instant::now();
    app.core
        .watch()
        .note_at(&app.core, &[fixture.path("solo/Spec/README.md")], started)
        .unwrap();
    assert_eq!(
        run_due(&app, started + DEBOUNCE),
        [WatchOwner::StandaloneSpecifications]
    );
    let edited = app.document_revision(&opened.id, "README.md").unwrap();
    assert!(notices(&app, start).iter().any(|notice| matches!(
        &notice.kind,
        ChangeKind::DocumentChanged { revision, .. } if *revision == edited
    )));
}

/// Events noted before the project's roots changed belong to the old configuration: the batch
/// drops them, and so it does for a project that was removed meanwhile.
#[test]
fn events_noted_before_a_configuration_change_are_dropped() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let added = app
        .add_project(
            &fixture.path("project"),
            "Project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap();
    let owner = project_owner(&added.project_id);
    let event = [fixture.path("project/specs/First/README.md")];

    let started = Instant::now();
    app.core
        .watch()
        .note_at(&app.core, &event, started)
        .unwrap();
    app.set_project_roots(&added.project_id, vec!["docs".into()])
        .unwrap();
    let due = app.core.watch().take_due_at(&app.core, started + DEBOUNCE);
    assert!(due.run.is_empty());
    assert_eq!(due.dropped, std::slice::from_ref(&owner));

    // The new roots are watched: an event under them is accepted, then dropped by a removal.
    let later = started + ms(10_000);
    app.core
        .watch()
        .note_at(&app.core, &[fixture.path("project/docs/x.md")], later)
        .unwrap();
    let generation = app.list_catalog().unwrap().projects[0].catalog_generation;
    app.remove_project(&added.project_id, generation).unwrap();
    let due = app.core.watch().take_due_at(&app.core, later + DEBOUNCE);
    assert!(due.run.is_empty());
    assert_eq!(due.dropped, [owner]);
}

/// A rename changes the project's generation but not what is watched, so its events survive.
#[test]
fn a_rename_does_not_discard_pending_events() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let added = app
        .add_project(
            &fixture.path("project"),
            "Project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap();
    let started = Instant::now();
    app.core
        .watch()
        .note_at(
            &app.core,
            &[fixture.path("project/specs/First/README.md")],
            started,
        )
        .unwrap();
    let generation = app.list_catalog().unwrap().projects[0].catalog_generation;
    app.rename_project(&added.project_id, "Renamed", generation)
        .unwrap();
    assert_eq!(
        app.core
            .watch()
            .take_due_at(&app.core, started + DEBOUNCE)
            .run,
        [project_owner(&added.project_id)]
    );
}

#[test]
fn unrelated_and_relative_event_paths_are_handled_explicitly() {
    let fixture = Fixture::new();
    let app = fixture.app();
    app.add_project(
        &fixture.path("project"),
        "Project",
        crate::ProjectTrust::Trusted,
    )
    .unwrap();
    let started = Instant::now();
    // An absolute path outside every source is ignored.
    app.core
        .watch()
        .note_at(
            &app.core,
            &[
                fixture.path("elsewhere/file.md"),
                fixture.path("project/specs-old/x"),
            ],
            started,
        )
        .unwrap();
    assert!(
        app.core
            .watch()
            .take_due_at(&app.core, started + MAX_WAIT)
            .run
            .is_empty()
    );
    // A relative path is refused as a whole and records nothing.
    assert!(matches!(
        app.note_file_events(&[fixture.path("project/specs/x"), "specs/x".into()]),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert_eq!(app.core.watch().lock().coalescer.next_deadline(), None);
}

/// Watch roots resolve to the deepest existing directory of each configured root, so a root that
/// is created later is noticed through its parent; standalone specifications are watched through
/// their parent folder.
#[test]
fn watch_roots_name_the_deepest_existing_directory_of_each_root() {
    let fixture = Fixture::new();
    let app = fixture.app();
    // Only `specs` exists. Missing roots share a single watch on the project.
    let added = app
        .add_project(
            &fixture.path("project"),
            "Project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap();
    app.open_specification(&fixture.path("solo/Spec")).unwrap();
    let roots = app.watch_roots();
    assert_eq!(
        roots.catalog_generation,
        app.core.published_catalog().generation
    );
    assert_eq!(
        roots.roots,
        [
            WatchRoot {
                owner: project_owner(&added.project_id),
                paths: vec![fixture.path("project"), fixture.path("project/specs")],
            },
            WatchRoot {
                owner: WatchOwner::StandaloneSpecifications,
                paths: vec![fixture.path("solo")],
            },
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// The core-owned file-event source (T1.16), on the real timer and the platform's events
// ---------------------------------------------------------------------------------------------

/// A project with one open document whose displayed revision is current, and a running source.
fn watched_project(fixture: &Fixture, app: &Workbench) -> String {
    let added = app
        .add_project(
            &fixture.path("project"),
            "Project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap();
    let specification_id = added.catalog.projects[0].specifications[0].id.clone();
    let revision = app
        .document_revision(&specification_id, "README.md")
        .unwrap();
    app.set_open_documents_for_view(
        "main",
        vec![OpenDocument {
            specification_id: specification_id.clone(),
            relative_path: "README.md".into(),
            revision,
        }],
    )
    .unwrap();
    app.start_file_events().unwrap();
    let root = PathBuf::from(fixture.path("project"));
    assert!(
        crate::test_support::wait_until(Duration::from_secs(5), || {
            recover_lock(&app.core.watch().source)
                .as_ref()
                .unwrap()
                .is_watched(&root)
        }),
        "the project watch was not registered"
    );
    specification_id
}

/// Waits until a `DocumentChanged` notice for `specification_id` follows `after`, or `limit`
/// passes, and returns how long it took.
fn wait_for_document_changed(
    app: &Workbench,
    specification_id: &str,
    after: u64,
    limit: Duration,
) -> Option<Duration> {
    let started = Instant::now();
    let mut cursor = after;
    while let Some(remaining) = limit.checked_sub(started.elapsed()) {
        for notice in block_on(app.wait_for_changes(cursor, remaining)).unwrap() {
            cursor = notice.sequence;
            if matches!(&notice.kind, ChangeKind::DocumentChanged { specification_id: id, .. } if id == specification_id)
            {
                return Some(started.elapsed());
            }
        }
    }
    None
}

/// A change under a watch root, with no call to `note_file_events`, publishes `DocumentChanged`
/// after the debounce and well inside the maximum wait.
#[test]
fn a_change_under_a_watch_root_publishes_document_changed() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let specification_id = watched_project(&fixture, &app);
    let start = app.latest_change_sequence();

    fixture.write("project/specs/First/README.md", b"# First, edited\n");
    let waited = wait_for_document_changed(&app, &specification_id, start, MAX_WAIT)
        .expect("the platform event reached the watch set within the window");
    assert!(
        waited >= DEBOUNCE - ms(100),
        "the debounce applied: {waited:?}"
    );
}

/// SCN-213 through the real source: a writer that never pauses for the debounce still gets its
/// refresh within the maximum wait (plus scheduling slack), while it is still writing.
#[test]
fn a_steady_writer_is_refreshed_within_the_maximum_wait() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let specification_id = watched_project(&fixture, &app);
    let start = app.latest_change_sequence();

    let stop = Arc::new(AtomicBool::new(false));
    let path = fixture.path("project/specs/First/README.md");
    let writer = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut counter = 0;
            while !stop.load(Ordering::SeqCst) {
                counter += 1;
                std::fs::write(&path, format!("# First, edit {counter}\n")).unwrap();
                std::thread::sleep(ms(100));
            }
        })
    };
    let waited = wait_for_document_changed(&app, &specification_id, start, MAX_WAIT + ms(1_500));
    stop.store(true, Ordering::SeqCst);
    writer.join().unwrap();
    let waited = waited.expect("a refresh arrived although events never paused");
    assert!(
        waited > DEBOUNCE + ms(200),
        "the debounce never expired, so this was the maximum wait: {waited:?}"
    );
}
