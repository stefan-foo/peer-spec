//! Project lifecycle contracts use real catalog, conversation and recovery persistence.
use peer_spec_core::{SearchScope, Workbench, WorkbenchError, anchors::Utf16Range};
use rusqlite::{Connection, params};
use std::path::PathBuf;

struct Fixture {
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("peer-spec-project-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("project/specs/Original")).unwrap();
        std::fs::write(
            root.join("project/specs/Original/README.md"),
            "# Original\n",
        )
        .unwrap();
        Self { root }
    }
    fn app(&self) -> Workbench {
        Workbench::new(self.root.join("state").to_str().unwrap()).unwrap()
    }
    fn database(&self) -> Connection {
        Connection::open(self.root.join("state/workbench.sqlite")).unwrap()
    }
    fn path(&self, relative: &str) -> String {
        self.root.join(relative).to_str().unwrap().into()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn rename_is_persistent_label_only_and_rejects_blank_or_stale_commands() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let added = app
        .add_project(&fixture.path("project"), "Original label")
        .unwrap();
    let project = &added.catalog.projects[0];
    let specification = &project.specifications[0];
    let source = app.read_document(&specification.id, "README.md").unwrap();
    let renamed = app
        .rename_project(&project.id, "  Renamed café  ", project.catalog_generation)
        .unwrap();
    let current = &renamed.projects[0];
    assert_eq!(current.label, "Renamed café");
    assert_eq!(current.id, project.id);
    assert_eq!(current.path, project.path);
    assert_eq!(current.roots, project.roots);
    assert_eq!(current.specifications[0].id, specification.id);
    assert!(current.catalog_generation > project.catalog_generation);
    assert_eq!(
        app.filter_catalog("renamed cafe", SearchScope::Projects)
            .unwrap()
            .projects
            .len(),
        1
    );
    assert!(
        app.filter_catalog("Original label", SearchScope::Projects)
            .unwrap()
            .projects
            .is_empty()
    );
    assert!(matches!(
        app.rename_project(&project.id, " \n ", current.catalog_generation),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(matches!(
        app.rename_project(&project.id, "Stale", project.catalog_generation),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(matches!(
        app.remove_project(&project.id, project.catalog_generation),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(
        app.read_document(&specification.id, "README.md")
            .unwrap()
            .revision,
        source.revision
    );
    drop(app);

    let reopened = fixture.app();
    assert_eq!(
        reopened.list_catalog().unwrap().projects[0].label,
        "Renamed café"
    );
    assert!(std::path::Path::new(&project.path).is_dir());
    assert!(!fixture.root.join("Renamed café").exists());
}

#[test]
fn remove_and_reopen_preserve_identity_configuration_discussions_and_other_projects() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let added = app
        .add_project(&fixture.path("project"), "Retained label")
        .unwrap();
    let project_id = &added.project_id;
    let configured = app
        .set_project_roots(project_id, vec!["specs".into()])
        .unwrap();
    let project = &configured.projects[0];
    let spec_id = &project.specifications[0].id;
    let source = app.read_document(spec_id, "README.md").unwrap();
    let draft = app
        .start_discussion_draft(
            spec_id,
            &uuid::Uuid::new_v4().to_string(),
            "README.md",
            &source.revision,
            Utf16Range::new(2, 10),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Question", "Original question")
        .unwrap();
    let submitted = app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let message = app
        .list_messages(&submitted.conversation_id, 0)
        .unwrap()
        .remove(0);
    app.correct_message(&message.id, message.version, "Corrected question")
        .unwrap();
    let draft = app.read_draft(&draft.id).unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, "Unsubmitted reply")
        .unwrap();
    std::fs::create_dir_all(fixture.root.join("other")).unwrap();
    let other = app
        .add_project(&fixture.path("other"), "Other project")
        .unwrap();
    let preview = app
        .preview_creation(project_id, "specs", "Pending preview")
        .unwrap();

    let removed = app
        .remove_project(project_id, project.catalog_generation)
        .unwrap();
    assert_eq!(removed.projects.len(), 1);
    assert_eq!(removed.projects[0].id, other.project_id);
    assert!(removed.standalone_specs.is_empty());
    assert!(matches!(
        app.refresh_project(project_id),
        Err(WorkbenchError::Unavailable(_))
    ));
    assert!(matches!(
        app.open_specification(&fixture.path("project/specs/Original")),
        Err(WorkbenchError::Unavailable(_))
    ));
    assert_eq!(app.read_draft(&draft.id).unwrap(), draft);
    drop(app);

    let app = fixture.app();
    assert_eq!(app.list_catalog().unwrap().projects.len(), 1);
    assert!(app.list_catalog().unwrap().standalone_specs.is_empty());
    let restored = app
        .add_project(&fixture.path("project"), "Ignored replacement label")
        .unwrap();
    assert_eq!(restored.project_id, *project_id);
    let restored = restored
        .catalog
        .projects
        .iter()
        .find(|p| p.id == *project_id)
        .unwrap();
    assert_eq!(restored.label, "Retained label");
    assert_eq!(restored.roots, vec!["specs"]);
    assert_eq!(restored.specifications.len(), 1);
    assert_eq!(restored.specifications[0].id, *spec_id);
    assert!(restored.catalog_generation > project.catalog_generation);
    assert_eq!(app.read_draft(&draft.id).unwrap(), draft);
    assert_eq!(app.message_history(&message.id, 0).unwrap().len(), 2);
    assert_eq!(
        app.list_messages(&submitted.conversation_id, 0).unwrap()[0].body,
        "Corrected question"
    );
    assert_eq!(
        app.read_document(spec_id, "README.md").unwrap().revision,
        source.revision
    );
    assert!(matches!(
        app.create_specification(
            project_id,
            "specs",
            "Pending preview",
            "Pending preview",
            &preview.plan_id
        ),
        Err(WorkbenchError::Conflict(_))
    ));
    let database = fixture.database();
    assert_eq!(
        database
            .query_row("SELECT COUNT(*) FROM projects", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(
        database
            .query_row(
                "SELECT project_id FROM specifications WHERE id=?",
                [spec_id],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        *project_id
    );
    assert_eq!(
        database
            .query_row("SELECT COUNT(*) FROM discussion_anchors", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[test]
fn migration_from_v4_keeps_catalog_conversation_evidence_and_a_verified_backup() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let added = app
        .add_project(&fixture.path("project"), "Legacy label")
        .unwrap();
    let spec = &added.catalog.projects[0].specifications[0];
    let source = app.read_document(&spec.id, "README.md").unwrap();
    let draft = app
        .start_discussion_draft(
            &spec.id,
            &uuid::Uuid::new_v4().to_string(),
            "README.md",
            &source.revision,
            Utf16Range::new(2, 10),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Legacy question", "Saved input")
        .unwrap();
    drop(app);
    let database = fixture.database();
    database.execute_batch("DROP TABLE deleted_drafts; DROP TABLE discussion_deletions; DROP TABLE agent_reservations; DROP TABLE agent_admissions; DROP TABLE source_reservations; DROP TABLE source_operations; DROP TABLE proposal_conflicts; DROP TABLE agent_result_receipts; DROP TABLE proposals; DROP TABLE agent_question_drafts; DROP TABLE agent_answers; DROP TABLE agent_runs; DROP TABLE agent_captures; DROP TABLE agent_continuity; DROP TABLE agent_contexts; DROP TABLE agent_settings; DROP TABLE discussion_reattachments; DROP TABLE conversation_anchors; ALTER TABLE drafts DROP COLUMN scope; ALTER TABLE conversations DROP COLUMN scope; ALTER TABLE conversations DROP COLUMN read_message_version; DROP TABLE source_identity_bindings; DROP TABLE creation_identity_bindings; ALTER TABLE projects DROP COLUMN opened; ALTER TABLE projects DROP COLUMN catalog_generation; PRAGMA user_version=4;").unwrap();
    drop(database);

    let upgraded = fixture.app();
    let catalog = upgraded.list_catalog().unwrap();
    assert_eq!(catalog.projects[0].id, added.project_id);
    assert_eq!(catalog.projects[0].label, "Legacy label");
    assert_eq!(catalog.projects[0].catalog_generation, 0);
    assert_eq!(catalog.projects[0].specifications[0].id, spec.id);
    assert_eq!(upgraded.read_draft(&draft.id).unwrap(), draft);
    let backups: Vec<_> = std::fs::read_dir(fixture.root.join("state/migration-backups"))
        .unwrap()
        .map(|r| r.unwrap().path())
        .collect();
    assert_eq!(backups.len(), 1);
    let backup = Connection::open(backups[0].join("workbench.sqlite")).unwrap();
    assert_eq!(
        backup
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        4
    );
    assert_eq!(
        backup
            .query_row(
                "SELECT source_revision FROM discussion_anchors WHERE draft_id=?",
                [&draft.id],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        source.revision
    );
    assert_eq!(
        std::fs::read(backups[0].join("objects").join(&source.revision)).unwrap(),
        source.source.as_bytes()
    );
    let database = fixture.database();
    assert_eq!(
        database
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        14
    );
    assert!(
        database
            .query_row("SELECT opened FROM projects", [], |r| r.get::<_, bool>(0))
            .unwrap()
    );
    drop(upgraded);
    database.pragma_update(None, "user_version", 999).unwrap();
    assert!(matches!(
        Workbench::new(&fixture.path("state")),
        Err(WorkbenchError::Storage(_))
    ));
    assert_eq!(
        database
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        999
    );
}

#[test]
fn pending_creation_blocks_removal_and_retained_recovery_ignores_tree_visibility() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let added = app
        .add_project(&fixture.path("project"), "Project")
        .unwrap();
    let project = &added.catalog.projects[0];
    let preview = app
        .preview_creation(&project.id, "specs", "Created")
        .unwrap();
    let database = fixture.database();
    database.execute_batch("CREATE TRIGGER interrupt_registration BEFORE INSERT ON specifications BEGIN SELECT RAISE(FAIL, 'Injected registration failure'); END;").unwrap();
    assert!(matches!(
        app.create_specification(&project.id, "specs", "Created", "Created", &preview.plan_id),
        Err(WorkbenchError::Storage(_))
    ));
    assert!(matches!(
        app.remove_project(&project.id, project.catalog_generation),
        Err(WorkbenchError::RecoveryRequired(_))
    ));
    assert_eq!(app.list_catalog().unwrap().projects[0].id, project.id);
    assert_eq!(
        database
            .query_row("SELECT state FROM creation_operations", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "ready"
    );
    database
        .execute_batch("DROP TRIGGER interrupt_registration;")
        .unwrap();
    // A retained journal must remain recoverable independently of the current tree projection.
    database
        .execute(
            "UPDATE projects SET opened=0,catalog_generation=catalog_generation+1 WHERE id=?",
            [&project.id],
        )
        .unwrap();
    drop(app);
    let restarted = fixture.app();
    assert!(restarted.list_catalog().unwrap().projects.is_empty());
    assert!(
        restarted
            .list_catalog()
            .unwrap()
            .standalone_specs
            .is_empty()
    );
    assert_eq!(
        database
            .query_row("SELECT state FROM creation_operations", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "complete"
    );
    let restored = restarted
        .add_project(&fixture.path("project"), "Ignored")
        .unwrap();
    assert_eq!(restored.catalog.projects[0].specifications.len(), 2);
    assert_eq!(
        std::fs::read(fixture.root.join("project/specs/Created/README.md")).unwrap(),
        b"# Created\n"
    );
    assert_eq!(
        database
            .query_row(
                "SELECT count(*) FROM specifications WHERE project_id=?1 AND title=?2",
                params![project.id, "Created"],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
}

#[test]
fn failed_removal_keeps_the_opened_catalog_and_current_creation_preview() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let added = app
        .add_project(&fixture.path("project"), "Project")
        .unwrap();
    let project = &added.catalog.projects[0];
    let preview = app
        .preview_creation(&project.id, "specs", "Created")
        .unwrap();
    let database = fixture.database();
    database.execute_batch("CREATE TRIGGER prevent_removal BEFORE UPDATE OF opened ON projects BEGIN SELECT RAISE(FAIL, 'Injected removal failure'); END;").unwrap();
    assert!(matches!(
        app.remove_project(&project.id, project.catalog_generation),
        Err(WorkbenchError::Storage(_))
    ));
    let current = app.list_catalog().unwrap().projects.remove(0);
    assert_eq!(current.catalog_generation, project.catalog_generation);
    database
        .execute_batch("DROP TRIGGER prevent_removal;")
        .unwrap();
    app.create_specification(&project.id, "specs", "Created", "Created", &preview.plan_id)
        .unwrap();
    assert_eq!(
        app.list_catalog().unwrap().projects[0].specifications.len(),
        2
    );
}
