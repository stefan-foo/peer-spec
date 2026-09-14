//! Versioned filesystem identity migration preserves retained histories without path-based authority.
use peer_spec_core::{
    Workbench, WorkbenchError,
    anchors::{AnchorResolution, UnattachedReason, Utf16Range},
    discussions::DiscussionAttachment,
};
use rusqlite::{Connection, params};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

struct Fixture {
    root: PathBuf,
    project_id: String,
    specification_id: String,
}
impl Fixture {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("peer-spec-identities-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("project/specs/Original")).unwrap();
        std::fs::write(
            root.join("project/specs/Original/README.md"),
            "# Original\n",
        )
        .unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let project = app
            .add_project(root.join("project").to_str().unwrap(), "Retained label")
            .unwrap();
        Self {
            root,
            project_id: project.project_id,
            specification_id: project.catalog.projects[0].specifications[0].id.clone(),
        }
    }
    fn path(&self, relative: &str) -> String {
        self.root.join(relative).to_str().unwrap().into()
    }
    fn app(&self) -> Workbench {
        Workbench::new(&self.path("state")).unwrap()
    }
    fn database(&self) -> Connection {
        Connection::open(self.root.join("state/workbench.sqlite")).unwrap()
    }
    fn downgrade(&self) {
        let database = self.database();
        database
            .execute(
                "UPDATE projects SET identity=?1 WHERE id=?2",
                params![legacy(&self.root.join("project")), self.project_id],
            )
            .unwrap();
        database
            .execute(
                "UPDATE specifications SET identity=?1 WHERE id=?2",
                params![
                    legacy(&self.root.join("project/specs/Original")),
                    self.specification_id
                ],
            )
            .unwrap();
        database.execute_batch("DROP TABLE deleted_drafts; DROP TABLE discussion_deletions; DROP TABLE agent_reservations; DROP TABLE agent_admissions; DROP TABLE source_reservations; DROP TABLE source_operations; DROP TABLE proposal_conflicts; DROP TABLE agent_result_receipts; DROP TABLE proposals; DROP TABLE agent_question_drafts; DROP TABLE agent_answers; DROP TABLE agent_runs; DROP TABLE agent_captures; DROP TABLE agent_continuity; DROP TABLE agent_contexts; DROP TABLE agent_settings; DROP TABLE discussion_reattachments; DROP TABLE conversation_anchors; ALTER TABLE drafts DROP COLUMN scope; ALTER TABLE conversations DROP COLUMN scope; ALTER TABLE conversations DROP COLUMN read_message_version; DROP TABLE source_identity_bindings; DROP TABLE creation_identity_bindings; PRAGMA user_version=5;").unwrap();
    }
    fn discussion(&self) -> (String, String) {
        let app = self.app();
        let source = app
            .read_document(&self.specification_id, "README.md")
            .unwrap();
        let draft = app
            .start_discussion_draft(
                &self.specification_id,
                &uuid::Uuid::new_v4().to_string(),
                "README.md",
                &source.revision,
                Utf16Range::new(2, 10),
            )
            .unwrap();
        let draft = app
            .save_draft(
                &draft.id,
                draft.revision,
                "Question",
                "Keep this discussion",
            )
            .unwrap();
        let receipt = app
            .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        (draft.id, receipt.conversation_id)
    }
    fn legacy_anchor(&self, draft_id: &str, identity: &str) -> String {
        let database = self.database();
        let encoded: String = database
            .query_row(
                "SELECT original_evidence FROM discussion_anchors WHERE draft_id=?",
                [draft_id],
                |row| row.get(0),
            )
            .unwrap();
        let mut anchor: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        anchor["original_file_identity"] = identity.into();
        let encoded = serde_json::to_string(&anchor).unwrap();
        database
            .execute(
                "UPDATE discussion_anchors SET original_evidence=?1 WHERE draft_id=?2",
                params![encoded, draft_id],
            )
            .unwrap();
        encoded
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}
fn legacy(path: &Path) -> String {
    let metadata = std::fs::metadata(path).unwrap();
    format!("{}:{}", metadata.dev(), metadata.ino())
}
fn remounted_legacy(path: &Path) -> String {
    let metadata = std::fs::metadata(path).unwrap();
    format!("{}:{}", metadata.dev() + 100, metadata.ino())
}

#[test]
fn v5_exact_identity_upgrade_keeps_ids_conversations_and_immutable_anchor_evidence() {
    let fixture = Fixture::new();
    let (draft_id, conversation_id) = fixture.discussion();
    let original = fixture.legacy_anchor(
        &draft_id,
        &legacy(&fixture.root.join("project/specs/Original/README.md")),
    );
    fixture.downgrade();
    let original_project_identity = legacy(&fixture.root.join("project"));

    let app = fixture.app();
    let catalog = app.list_catalog().unwrap();
    assert_eq!(catalog.projects[0].id, fixture.project_id);
    assert_eq!(catalog.projects[0].label, "Retained label");
    assert_eq!(
        catalog.projects[0].specifications[0].id,
        fixture.specification_id
    );
    assert_eq!(
        app.list_messages(&conversation_id, 0).unwrap()[0].body,
        "Keep this discussion"
    );
    let anchor = app
        .read_discussion_anchor(&draft_id, None)
        .unwrap()
        .unwrap();
    assert!(matches!(
        anchor.current,
        DiscussionAttachment::Located(AnchorResolution::Attached(_))
    ));
    let database = fixture.database();
    assert_eq!(
        database
            .query_row(
                "SELECT original_evidence FROM discussion_anchors WHERE draft_id=?",
                [&draft_id],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
        original
    );
    assert!(
        database
            .query_row(
                "SELECT identity FROM projects WHERE id=?",
                [&fixture.project_id],
                |row| row.get::<_, String>(0)
            )
            .unwrap()
            .starts_with("macos-v1:")
    );
    assert_eq!(
        database
            .query_row(
                "SELECT count(*) FROM source_identity_bindings WHERE specification_id=?",
                [&fixture.specification_id],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
    let backup = std::fs::read_dir(fixture.root.join("state/migration-backups"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let backup = Connection::open(backup.join("workbench.sqlite")).unwrap();
    assert_eq!(
        backup
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        5
    );
    assert_eq!(
        backup
            .query_row(
                "SELECT identity FROM projects WHERE id=?",
                [&fixture.project_id],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
        original_project_identity
    );
    assert_eq!(
        backup
            .query_row(
                "SELECT original_evidence FROM discussion_anchors WHERE draft_id=?",
                [&draft_id],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
        original
    );
    drop(app);
    let restarted = fixture.app();
    assert_eq!(
        restarted
            .add_project(&fixture.path("project"), "Ignored")
            .unwrap()
            .project_id,
        fixture.project_id
    );
    assert!(matches!(
        restarted
            .read_discussion_anchor(&draft_id, None)
            .unwrap()
            .unwrap()
            .current,
        DiscussionAttachment::Located(AnchorResolution::Attached(_))
    ));
}

#[test]
fn same_inode_on_a_different_legacy_device_cannot_upgrade_or_merge_parent_and_child_history() {
    let fixture = Fixture::new();
    let (draft_id, conversation_id) = fixture.discussion();
    let original = fixture.legacy_anchor(
        &draft_id,
        &legacy(&fixture.root.join("project/specs/Original/README.md")),
    );
    fixture.downgrade();
    let unverified = remounted_legacy(&fixture.root.join("project"));
    let database = fixture.database();
    database
        .execute(
            "UPDATE projects SET identity=?1 WHERE id=?2",
            params![unverified, fixture.project_id],
        )
        .unwrap();

    let app = fixture.app();
    let retained = app.list_catalog().unwrap();
    assert!(!retained.projects[0].warnings.is_empty());
    assert!(!retained.projects[0].specifications[0].available);
    assert!(matches!(
        app.read_document(&fixture.specification_id, "README.md"),
        Err(WorkbenchError::Unavailable(_))
    ));
    assert_eq!(
        database
            .query_row(
                "SELECT identity FROM projects WHERE id=?",
                [&fixture.project_id],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
        unverified
    );
    assert_eq!(
        database
            .query_row(
                "SELECT identity FROM specifications WHERE id=?",
                [&fixture.specification_id],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
        legacy(&fixture.root.join("project/specs/Original"))
    );
    assert_eq!(
        database
            .query_row("SELECT count(*) FROM source_identity_bindings", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap(),
        0
    );
    let current = app
        .add_project(&fixture.path("project"), "Current verified folder")
        .unwrap();
    assert_ne!(current.project_id, fixture.project_id);
    assert_eq!(current.catalog.projects.len(), 2);
    assert_eq!(
        app.list_messages(&conversation_id, 0).unwrap()[0].body,
        "Keep this discussion"
    );
    assert_eq!(
        database
            .query_row(
                "SELECT original_evidence FROM discussion_anchors WHERE draft_id=?",
                [&draft_id],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
        original
    );
}

#[test]
fn an_unverified_original_file_identity_remains_unattached_even_when_its_text_is_unchanged() {
    let fixture = Fixture::new();
    let (draft_id, _) = fixture.discussion();
    fixture.legacy_anchor(
        &draft_id,
        &remounted_legacy(&fixture.root.join("project/specs/Original/README.md")),
    );
    fixture.downgrade();
    let app = fixture.app();
    assert!(matches!(
        app.read_discussion_anchor(&draft_id, None)
            .unwrap()
            .unwrap()
            .current,
        DiscussionAttachment::Located(AnchorResolution::Unattached(
            UnattachedReason::UnverifiedFileIdentity
        ))
    ));
    assert_eq!(
        fixture
            .database()
            .query_row("SELECT count(*) FROM source_identity_bindings", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap(),
        0
    );
}

#[test]
fn an_existing_stable_record_prevents_legacy_identity_collision_without_merging_records() {
    let fixture = Fixture::new();
    let database = fixture.database();
    let stable: String = database
        .query_row(
            "SELECT identity FROM projects WHERE id=?",
            [&fixture.project_id],
            |row| row.get(0),
        )
        .unwrap();
    let legacy_id = uuid::Uuid::new_v4().to_string();
    let old = legacy(&fixture.root.join("project"));
    database.execute("INSERT INTO projects(id,identity,path,label,roots,ordinal,opened,catalog_generation) SELECT ?1,?2,path,'Legacy owner',roots,ordinal+1,opened,catalog_generation FROM projects WHERE id=?3", params![legacy_id,old,fixture.project_id]).unwrap();
    database.execute_batch("DROP TABLE deleted_drafts; DROP TABLE discussion_deletions; DROP TABLE agent_reservations; DROP TABLE agent_admissions; DROP TABLE source_reservations; DROP TABLE source_operations; DROP TABLE proposal_conflicts; DROP TABLE agent_result_receipts; DROP TABLE proposals; DROP TABLE agent_question_drafts; DROP TABLE agent_answers; DROP TABLE agent_runs; DROP TABLE agent_captures; DROP TABLE agent_continuity; DROP TABLE agent_contexts; DROP TABLE agent_settings; DROP TABLE discussion_reattachments; DROP TABLE conversation_anchors; ALTER TABLE drafts DROP COLUMN scope; ALTER TABLE conversations DROP COLUMN scope; ALTER TABLE conversations DROP COLUMN read_message_version; DROP TABLE source_identity_bindings; DROP TABLE creation_identity_bindings; PRAGMA user_version=5;").unwrap();
    let app = fixture.app();
    assert_eq!(app.list_catalog().unwrap().projects.len(), 2);
    assert_eq!(
        database
            .query_row(
                "SELECT identity FROM projects WHERE id=?",
                [&legacy_id],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
        old
    );
    assert_eq!(
        database
            .query_row(
                "SELECT identity FROM projects WHERE id=?",
                [&fixture.project_id],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
        stable
    );
    assert_eq!(
        app.add_project(&fixture.path("project"), "Ignored")
            .unwrap()
            .project_id,
        fixture.project_id
    );
}

#[test]
fn pending_creation_recovers_only_when_every_legacy_owner_is_verified_without_rewriting_its_journal()
 {
    for parent_state in ["verified", "changed", "missing"] {
        let unverified_parent = parent_state != "verified";
        let fixture = Fixture::new();
        let app = fixture.app();
        let plan = app
            .preview_creation(&fixture.project_id, "specs", "Created")
            .unwrap();
        let database = fixture.database();
        database.execute_batch("CREATE TRIGGER fail_registration BEFORE INSERT ON specifications BEGIN SELECT RAISE(FAIL, 'Injected registration failure'); END;").unwrap();
        assert!(
            app.create_specification(
                &fixture.project_id,
                "specs",
                "Created",
                "Created",
                &plan.plan_id
            )
            .is_err()
        );
        database
            .execute_batch("DROP TRIGGER fail_registration;")
            .unwrap();
        drop(app);
        let parent = if unverified_parent {
            remounted_legacy(&fixture.root.join("project/specs"))
        } else {
            legacy(&fixture.root.join("project/specs"))
        };
        let parents = if parent_state == "missing" {
            "[]".to_owned()
        } else {
            serde_json::to_string(&vec![("specs", parent, false)]).unwrap()
        };
        let stage_identity = legacy(&fixture.root.join("project/specs/Created"));
        database
            .execute(
                "UPDATE creation_operations SET parents=?1,stage_identity=?2",
                params![parents, stage_identity],
            )
            .unwrap();
        fixture.downgrade();

        let app = fixture.app();
        let state: String = database
            .query_row("SELECT state FROM creation_operations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(
            state,
            if unverified_parent {
                "ready"
            } else {
                "complete"
            }
        );
        assert_eq!(
            database
                .query_row("SELECT parents FROM creation_operations", [], |row| row
                    .get::<_, String>(
                    0
                ))
                .unwrap(),
            parents
        );
        assert_eq!(
            database
                .query_row(
                    "SELECT stage_identity FROM creation_operations",
                    [],
                    |row| row.get::<_, String>(0)
                )
                .unwrap(),
            stage_identity
        );
        assert_eq!(
            database
                .query_row(
                    "SELECT count(*) FROM creation_identity_bindings",
                    [],
                    |row| row.get::<_, i64>(0)
                )
                .unwrap(),
            if unverified_parent { 0 } else { 2 }
        );
        assert_eq!(
            std::fs::read(fixture.root.join("project/specs/Created/README.md")).unwrap(),
            b"# Created\n"
        );
        if unverified_parent {
            assert!(!app.list_catalog().unwrap().projects[0].warnings.is_empty());
        } else {
            assert_eq!(
                app.list_catalog().unwrap().projects[0].specifications.len(),
                2
            );
        }
    }
}

#[test]
fn failed_upgrade_keeps_v5_and_its_backup_before_any_identity_change_commits() {
    let fixture = Fixture::new();
    fixture.downgrade();
    let database = fixture.database();
    database.execute_batch("CREATE TRIGGER fail_identity_update BEFORE UPDATE OF identity ON projects BEGIN SELECT RAISE(FAIL, 'Injected identity update failure'); END;").unwrap();
    assert!(matches!(
        Workbench::new(&fixture.path("state")),
        Err(WorkbenchError::Storage(_))
    ));
    assert_eq!(
        database
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        5
    );
    assert_eq!(
        database
            .query_row(
                "SELECT identity FROM projects WHERE id=?",
                [&fixture.project_id],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
        legacy(&fixture.root.join("project"))
    );
    assert_eq!(
        database
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name='source_identity_bindings'",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    let backup = std::fs::read_dir(fixture.root.join("state/migration-backups"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let backup = Connection::open(backup.join("workbench.sqlite")).unwrap();
    assert_eq!(
        backup
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        5
    );
}
