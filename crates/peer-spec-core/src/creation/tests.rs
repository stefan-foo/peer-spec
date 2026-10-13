//! Crash at every journaled creation step, restart and classification; failed creations never
//! block the project and can be discarded (REQ-049.3, REQ-049.7, REQ-072.3; SCN-160).
use crate::journal::{Phase, StepKind, faults};
use crate::{RecoveryAction, RecoveryBlockerKind, RecoveryScope, Workbench, WorkbenchError};
use std::path::PathBuf;

/// A disposable project with no `specs` folder yet, so creation also creates its parent.
struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("peer-spec-creation-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("project")).unwrap();
        Self { root }
    }

    fn app(&self) -> Workbench {
        Workbench::new(self.root.join("state").to_str().unwrap()).unwrap()
    }

    fn project(&self, app: &Workbench) -> String {
        app.add_project(
            self.root.join("project").to_str().unwrap(),
            "Project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap()
        .project_id
    }

    fn create(
        &self,
        app: &Workbench,
        project_id: &str,
        folder: &str,
    ) -> Result<String, WorkbenchError> {
        let plan = app.preview_creation(project_id, "specs", folder)?;
        app.create_specification(project_id, "specs", folder, folder, &plan.plan_id)
            .map(|row| row.id)
    }

    fn state(&self) -> Vec<String> {
        let database =
            rusqlite::Connection::open(self.root.join("state/workbench.sqlite")).unwrap();
        let mut query = database
            .prepare("SELECT state FROM creation_operations ORDER BY rowid")
            .unwrap();
        query
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn stages(&self) -> Vec<PathBuf> {
        match std::fs::read_dir(self.root.join("project/specs")) {
            Ok(entries) => entries
                .map(|entry| entry.unwrap().path())
                .filter(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.starts_with(".peer-spec-create-"))
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expected {
    /// The crash rolled back the journal row: nothing was recorded.
    NotAdmitted,
    /// Nothing was published; app-owned staging was removed.
    Abandoned,
    /// The folder was (or is now) published and registered.
    Registered,
}

#[test]
fn an_interrupted_schema_15_readme_creation_recovers_after_the_manifest_upgrade() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let project = fixture.project(&app);
    let crash = faults::arm(
        app.data_directory(),
        StepKind::PublishIntent,
        Phase::AfterRecord,
        1,
    );
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || fixture.create(&app, &project, "Old")
        ))
        .is_err()
    );
    assert!(crash.fired());
    drop(app);
    let database = fixture.root.join("state/workbench.sqlite");
    let historical = fixture.root.join("schema-15.sqlite");
    let db = rusqlite::Connection::open(&historical).unwrap();
    crate::storage::create_schema_15_fixture(&db);
    db.execute(
        "ATTACH DATABASE ?1 AS current",
        [database.to_str().unwrap()],
    )
    .unwrap();
    // Copy the interrupted creation into a genuine old schema; relabelling the current
    // database as 15 would leave later tables behind and invalidate the upgrade fixture.
    db.execute_batch(
        "BEGIN IMMEDIATE;
        INSERT INTO projects(id,identity,path,label,roots,ordinal,opened,catalog_generation,trust)
            SELECT id,identity,path,label,roots,ordinal,opened,catalog_generation,trust FROM current.projects;
        INSERT INTO creation_operations(id,project_id,target,stage,state,parents,title,readme_digest,diagnostic)
            SELECT id,project_id,target,stage,state,parents,title,json_extract(manifest,'$[0].digest'),diagnostic
            FROM current.creation_operations;
        INSERT INTO operation_steps(operation_id,sequence,kind,relative_path,observed,recorded_at)
            SELECT operation_id,sequence,kind,relative_path,observed,recorded_at FROM current.operation_steps
            WHERE kind!='Verified';
        COMMIT; DETACH DATABASE current;",
    )
    .unwrap();
    drop(db);
    std::fs::remove_file(&database).unwrap();
    std::fs::rename(historical, database).unwrap();
    let app = fixture.app();
    assert_eq!(fixture.state(), ["complete"]);
    assert_eq!(
        std::fs::read(fixture.root.join("project/specs/Old/README.md")).unwrap(),
        b"# Old\n"
    );
    assert_eq!(
        app.list_catalog().unwrap().projects[0].specifications.len(),
        1
    );
}

const CRASH_POINTS: [(StepKind, Phase, Expected); 16] = [
    (
        StepKind::Reserved,
        Phase::BeforeRecord,
        Expected::NotAdmitted,
    ),
    (StepKind::Reserved, Phase::AfterRecord, Expected::Abandoned),
    (
        StepKind::ParentIntent,
        Phase::AfterRecord,
        Expected::Abandoned,
    ),
    (
        StepKind::ParentCreated,
        Phase::BeforeRecord,
        Expected::Abandoned,
    ),
    (
        StepKind::ParentCreated,
        Phase::AfterRecord,
        Expected::Abandoned,
    ),
    (
        StepKind::StagingIntent,
        Phase::AfterRecord,
        Expected::Abandoned,
    ),
    (
        StepKind::StagingCreated,
        Phase::BeforeRecord,
        Expected::Abandoned,
    ),
    (
        StepKind::StagingCreated,
        Phase::AfterRecord,
        Expected::Abandoned,
    ),
    (
        StepKind::StageIntent,
        Phase::AfterRecord,
        Expected::Abandoned,
    ),
    (StepKind::Staged, Phase::BeforeRecord, Expected::Abandoned),
    (StepKind::Staged, Phase::AfterRecord, Expected::Abandoned),
    (
        StepKind::PublishIntent,
        Phase::AfterRecord,
        Expected::Registered,
    ),
    (
        StepKind::Published,
        Phase::BeforeRecord,
        Expected::Registered,
    ),
    (
        StepKind::Published,
        Phase::AfterRecord,
        Expected::Registered,
    ),
    (
        StepKind::SettleIntent,
        Phase::BeforeRecord,
        Expected::Registered,
    ),
    (StepKind::Settled, Phase::AfterRecord, Expected::Registered),
];

#[test]
fn a_crash_at_every_journaled_creation_step_is_classified_after_restart() {
    for (kind, phase, expected) in CRASH_POINTS {
        let point = format!("{kind:?} {phase:?}");
        let fixture = Fixture::new();
        let app = fixture.app();
        let project = fixture.project(&app);
        let crash = faults::arm(app.data_directory(), kind, phase, 1);
        let created = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            fixture.create(&app, &project, "Created")
        }));
        assert!(created.is_err(), "{point} did not crash");
        assert!(crash.fired(), "{point} never fired");
        drop(app);
        let app = fixture.app();
        assert!(fixture.stages().is_empty(), "{point}: staging remains");
        let registered = app.list_catalog().unwrap().projects[0]
            .specifications
            .iter()
            .any(|row| row.title == "Created");
        match expected {
            Expected::NotAdmitted => assert!(fixture.state().is_empty(), "{point}"),
            Expected::Abandoned => {
                assert_eq!(fixture.state(), ["abandoned"], "{point}");
                assert!(!registered, "{point}");
                assert!(
                    !fixture.root.join("project/specs/Created").exists(),
                    "{point}"
                );
            }
            Expected::Registered => {
                assert_eq!(fixture.state(), ["complete"], "{point}");
                assert!(registered, "{point}");
                assert_eq!(
                    std::fs::read(fixture.root.join("project/specs/Created/README.md")).unwrap(),
                    b"# Created\n",
                    "{point}"
                );
            }
        }
        assert!(app.recovery_blockers().unwrap().is_empty(), "{point}");
        // A settled creation never blocks the next one.
        fixture.create(&app, &project, "Next").unwrap();
    }
}

#[test]
fn a_failed_creation_is_offered_for_discard_and_blocks_neither_creation_nor_removal() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let project = fixture.project(&app);
    let crash = faults::arm(
        app.data_directory(),
        StepKind::Staged,
        Phase::AfterRecord,
        1,
    );
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            fixture.create(&app, &project, "Created")
        }))
        .is_err()
    );
    assert!(crash.fired());
    drop(app);
    // A file the creation did not write makes the stage unclassifiable.
    let stage = fixture.stages().remove(0);
    std::fs::write(stage.join("notes.txt"), "Keep me").unwrap();
    let app = fixture.app();
    assert_eq!(fixture.state(), ["failed"]);
    let blockers = app.recovery_blockers().unwrap();
    assert_eq!(blockers.len(), 1);
    assert_eq!(
        blockers[0].scope,
        RecoveryScope::Project {
            project_id: project.clone()
        }
    );
    assert_eq!(blockers[0].actions, [RecoveryAction::Discard]);
    let RecoveryBlockerKind::Creation {
        operation_id,
        destination,
    } = blockers[0].kind.clone()
    else {
        panic!("expected a creation blocker");
    };
    assert_eq!(destination, "specs/Created");
    // SCN-160: retrying creation is not blocked.
    fixture.create(&app, &project, "Retry").unwrap();
    app.discard_creation(&operation_id).unwrap();
    assert!(app.recovery_blockers().unwrap().is_empty());
    assert_eq!(fixture.state()[0], "abandoned");
    // Files the creation did not write are kept.
    assert_eq!(
        std::fs::read_to_string(stage.join("notes.txt")).unwrap(),
        "Keep me"
    );
    assert!(matches!(
        app.discard_creation(&operation_id),
        Err(WorkbenchError::Conflict(_))
    ));
    let generation = app.list_catalog().unwrap().projects[0].catalog_generation;
    app.remove_project(&project, generation).unwrap();
}

#[test]
fn os_metadata_does_not_block_cleanup_or_publication_of_an_owned_stage() {
    for (kind, expected) in [
        (StepKind::Staged, Expected::Abandoned),
        (StepKind::PublishIntent, Expected::Registered),
    ] {
        let fixture = Fixture::new();
        let app = fixture.app();
        let project = fixture.project(&app);
        let crash = faults::arm(app.data_directory(), kind, Phase::AfterRecord, 1);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                fixture.create(&app, &project, "Created")
            }))
            .is_err()
        );
        assert!(crash.fired());
        drop(app);
        let stage = fixture.stages().remove(0);
        for name in [".DS_Store", "Thumbs.db", "Desktop.INI"] {
            std::fs::write(stage.join(name), "OS metadata").unwrap();
        }
        let app = fixture.app();
        assert!(fixture.stages().is_empty());
        assert!(app.recovery_blockers().unwrap().is_empty());
        match expected {
            Expected::Abandoned => assert_eq!(fixture.state(), ["abandoned"]),
            Expected::Registered => {
                assert_eq!(fixture.state(), ["complete"]);
                let target = fixture.root.join("project/specs/Created");
                assert_eq!(
                    std::fs::read(target.join("README.md")).unwrap(),
                    b"# Created\n"
                );
                for name in [".DS_Store", "Thumbs.db", "Desktop.INI"] {
                    assert_eq!(
                        std::fs::read_to_string(target.join(name)).unwrap(),
                        "OS metadata"
                    );
                }
            }
            Expected::NotAdmitted => unreachable!(),
        }
    }
}

#[test]
fn a_bad_creation_journal_opens_with_a_discardable_blocker() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let project = fixture.project(&app);
    drop(app);
    let database = rusqlite::Connection::open(fixture.root.join("state/workbench.sqlite")).unwrap();
    let operation = uuid::Uuid::new_v4().to_string();
    database
        .execute(
            "INSERT INTO creation_operations(id,project_id,target,stage,state,parents,title,manifest)
             VALUES(?1,?2,'specs/Broken','specs/.peer-spec-create-x','preparing','not json','Broken','[]')",
            rusqlite::params![operation, project],
        )
        .unwrap();
    drop(database);
    // SCN-161 for creations: the app opens with one blocker for the project.
    let app = fixture.app();
    let blockers = app.recovery_blockers().unwrap();
    assert_eq!(blockers.len(), 1);
    assert_eq!(blockers[0].actions, [RecoveryAction::Discard]);
    fixture.create(&app, &project, "Healthy").unwrap();
    app.discard_creation(&operation).unwrap();
    assert!(app.recovery_blockers().unwrap().is_empty());
}
