//! Behavioral checks exercise the same persisted commands exposed to the native application.
use peer_spec_core::{SearchScope, Workbench, WorkbenchError};
use std::path::{Path, PathBuf};

struct Fixture {
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("peer-spec-flow-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        Self {
            root: std::fs::canonicalize(root).unwrap(),
        }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
    fn write(&self, name: &str, bytes: &[u8]) {
        let path = self.path(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap()
    }
    fn app(&self) -> Workbench {
        Workbench::new(self.path("app-data").to_str().unwrap()).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).unwrap()
    }
}
fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

#[test]
fn discovers_both_roots_filters_cached_catalog_and_reopens_exact_source() {
    let fixture = Fixture::new();
    let source = "\u{feff}# Café 🚀\r\n\r\n| A | B |\r\n| - | - |\r\n| 1 | 2 |\r\n\r\n<script>alert('x')</script>\r\n\r\n```mermaid\r\nflowchart LR\r\n A --> B\r\n```\r\n";
    fixture.write("project/.specs/Retry policy/README.md", source.as_bytes());
    fixture.write("project/specs/Accounts/design.markdown", b"# Accounts\n");
    fixture.write("outside/Secret/README.md", b"# Outside\n");
    std::os::unix::fs::symlink(
        fixture.path("outside"),
        fixture.path("project/.specs/linked"),
    )
    .unwrap();
    let app = fixture.app();
    let added = app
        .add_project(text(&fixture.path("project")), "Páyments")
        .unwrap();
    assert_eq!(added.catalog.projects[0].specifications.len(), 2);
    assert_eq!(
        app.filter_catalog("PAYMENTS", SearchScope::Projects)
            .unwrap()
            .projects[0]
            .specifications
            .len(),
        2
    );
    let filtered = app
        .filter_catalog("retry policy", SearchScope::Specifications)
        .unwrap();
    assert_eq!(filtered.projects[0].specifications.len(), 1);
    let specification = filtered.projects[0].specifications[0].clone();
    let read = app.read_document(&specification.id, "README.md").unwrap();
    assert_eq!(read.source.as_bytes(), source.as_bytes());
    assert!(read.html.contains("<table>"));
    assert!(!read.html.contains("<script>"));
    assert!(read.html.contains("&lt;script&gt;"));
    assert_eq!(read.outline[0].title, "Café 🚀");
    assert_eq!(read.outline[0].start_utf8, 3);
    assert!(read.html.contains("language-mermaid"));
    assert!(
        app.read_document(&specification.id, "../../outside/Secret/README.md")
            .is_err()
    );
    drop(app);
    let reopened = fixture.app();
    assert_eq!(
        reopened.list_catalog().unwrap().projects[0].id,
        added.project_id
    );
    assert_eq!(
        reopened
            .read_document(&specification.id, "README.md")
            .unwrap()
            .revision,
        read.revision
    );
}

#[test]
fn preserves_identity_across_aliases_replacement_and_explicit_locate() {
    let fixture = Fixture::new();
    fixture.write("project/specs/One/README.md", b"# Original\n");
    std::os::unix::fs::symlink(fixture.path("project"), fixture.path("alias")).unwrap();
    let app = fixture.app();
    let first = app
        .add_project(text(&fixture.path("project")), "Project")
        .unwrap();
    let alias = app
        .add_project(text(&fixture.path("alias")), "Alias")
        .unwrap();
    assert_eq!(first.project_id, alias.project_id);
    let old = first.catalog.projects[0].specifications[0].clone();
    std::fs::rename(
        fixture.path("project/specs/One"),
        fixture.path("retained-original"),
    )
    .unwrap();
    fixture.write("project/specs/One/README.md", b"# Replacement\n");
    let refreshed = app.refresh_project(&first.project_id).unwrap();
    let rows = &refreshed.projects[0].specifications;
    assert!(rows.iter().any(|s| s.id == old.id && !s.available));
    let replacement = rows.iter().find(|s| s.id != old.id && s.available).unwrap();
    assert!(matches!(
        app.read_document(&old.id, "README.md"),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(
        app.repair_specification(&old.id, &replacement.path)
            .is_err()
    );
    let located = app
        .repair_specification(&old.id, text(&fixture.path("retained-original")))
        .unwrap();
    assert_eq!(located.id, old.id);
    assert!(located.available);
    assert_eq!(
        app.read_document(&old.id, "README.md").unwrap().source,
        "# Original\n"
    );
}

#[test]
fn creation_requires_current_parent_preview_and_never_overwrites() {
    let fixture = Fixture::new();
    std::fs::create_dir(fixture.path("project")).unwrap();
    let app = fixture.app();
    let project = app
        .add_project(text(&fixture.path("project")), "Project")
        .unwrap();
    let preview = app
        .preview_creation(&project.project_id, ".specs", "New")
        .unwrap();
    assert_eq!(
        preview.parents_to_create,
        vec![text(&fixture.path("project/.specs")).to_owned()]
    );
    std::fs::create_dir(fixture.path("project/.specs")).unwrap();
    assert!(matches!(
        app.create_specification(
            &project.project_id,
            ".specs",
            "New",
            "New",
            &preview.plan_id
        ),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(!fixture.path("project/.specs/New").exists());
    let fresh = app
        .preview_creation(&project.project_id, ".specs", "New")
        .unwrap();
    let specification = app
        .create_specification(
            &project.project_id,
            ".specs",
            "A * title",
            "New",
            &fresh.plan_id,
        )
        .unwrap();
    assert_eq!(
        app.read_document(&specification.id, "README.md")
            .unwrap()
            .source,
        "# A \\* title\n"
    );
    assert!(
        app.preview_creation(&project.project_id, ".specs", "New")
            .is_err()
    );
    assert!(
        app.set_project_roots(
            &project.project_id,
            vec!["specs".into(), "specs/nested".into()]
        )
        .is_err()
    );
    assert_eq!(
        app.list_catalog().unwrap().projects[0].roots,
        vec![".specs", "specs"]
    );
}

#[test]
fn captures_asset_bytes_and_rejects_invalid_source_without_modifying_it() {
    let fixture = Fixture::new();
    fixture.write("spec/README.md", b"# Image\n\n![Original](image.png)\n");
    fixture.write("spec/image.png", b"original raster fixture");
    fixture.write("spec/invalid.md", &[0xff, 0xfe, 0x00]);
    let app = fixture.app();
    let spec = app.open_specification(text(&fixture.path("spec"))).unwrap();
    let document = app.read_document(&spec.id, "README.md").unwrap();
    let resource = document
        .html
        .split("peerspec-asset://")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    fixture.write("spec/image.png", b"external replacement");
    assert_eq!(
        app.read_captured_asset(resource).unwrap().bytes,
        b"original raster fixture"
    );
    assert!(matches!(
        app.read_document(&spec.id, "invalid.md"),
        Err(WorkbenchError::InvalidEncoding(_))
    ));
    assert_eq!(
        std::fs::read(fixture.path("spec/invalid.md")).unwrap(),
        [0xff, 0xfe, 0x00]
    );
}

#[test]
fn upgrades_existing_catalog_with_recoverable_backup_and_rejects_future_schema() {
    let fixture = Fixture::new();
    fixture.write("spec/README.md", b"# Kept source\n");
    let app = fixture.app();
    let spec = app.open_specification(text(&fixture.path("spec"))).unwrap();
    let original = app.read_document(&spec.id, "README.md").unwrap();
    drop(app);
    let database = fixture.path("app-data/workbench.sqlite");
    let connection = rusqlite::Connection::open(&database).unwrap();
    // Reconstruct the previous table shape while retaining actual catalog and objects.
    connection
        .execute_batch(
            "ALTER TABLE creation_operations DROP COLUMN title;
        ALTER TABLE creation_operations DROP COLUMN readme_digest;
        PRAGMA user_version=1;",
        )
        .unwrap();
    drop(connection);
    let upgraded = fixture.app();
    assert_eq!(
        upgraded
            .read_document(&spec.id, "README.md")
            .unwrap()
            .revision,
        original.revision
    );
    let backup = std::fs::read_dir(fixture.path("app-data/migration-backups"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let saved = rusqlite::Connection::open(backup.join("workbench.sqlite")).unwrap();
    assert_eq!(
        saved
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        saved
            .query_row("SELECT id FROM specifications", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        spec.id
    );
    assert_eq!(
        std::fs::read(backup.join("objects").join(&original.revision)).unwrap(),
        b"# Kept source\n"
    );
    drop(upgraded);
    let future = rusqlite::Connection::open(&database).unwrap();
    future.pragma_update(None, "user_version", 999).unwrap();
    drop(future);
    assert!(matches!(
        Workbench::new(text(&fixture.path("app-data"))),
        Err(WorkbenchError::Storage(_))
    ));
    let unchanged = rusqlite::Connection::open(&database).unwrap();
    assert_eq!(
        unchanged
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        999
    );
    assert_eq!(
        std::fs::read(fixture.path("spec/README.md")).unwrap(),
        b"# Kept source\n"
    );
}

#[test]
fn restart_finishes_only_unchanged_published_creation_once() {
    for external_edit in [false, true] {
        let fixture = Fixture::new();
        std::fs::create_dir(fixture.path("project")).unwrap();
        let app = fixture.app();
        let project = app
            .add_project(text(&fixture.path("project")), "Project")
            .unwrap();
        let preview = app
            .preview_creation(&project.project_id, ".specs", "Created")
            .unwrap();
        let db = rusqlite::Connection::open(fixture.path("app-data/workbench.sqlite")).unwrap();
        db.execute_batch("CREATE TRIGGER interrupt_registration BEFORE INSERT ON specifications BEGIN SELECT RAISE(FAIL, 'Injected registration failure'); END;").unwrap();
        assert!(matches!(
            app.create_specification(
                &project.project_id,
                ".specs",
                "Created",
                "Created",
                &preview.plan_id
            ),
            Err(WorkbenchError::Storage(_))
        ));
        assert_eq!(
            db.query_row("SELECT state FROM creation_operations", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "ready"
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM specifications", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        db.execute_batch("DROP TRIGGER interrupt_registration;")
            .unwrap();
        drop(db);
        drop(app);
        if external_edit {
            fixture.write("project/.specs/Created/README.md", b"External edit\r\n");
        }
        let reopened = fixture.app();
        let catalog = reopened.list_catalog().unwrap();
        if external_edit {
            assert_eq!(catalog.projects[0].specifications.len(), 0);
            assert!(!catalog.projects[0].warnings.is_empty());
            assert_eq!(
                std::fs::read(fixture.path("project/.specs/Created/README.md")).unwrap(),
                b"External edit\r\n"
            );
        } else {
            assert_eq!(catalog.projects[0].specifications.len(), 1);
            let id = catalog.projects[0].specifications[0].id.clone();
            assert_eq!(
                reopened.read_document(&id, "README.md").unwrap().source,
                "# Created\n"
            );
            drop(reopened);
            assert_eq!(
                fixture.app().list_catalog().unwrap().projects[0].specifications[0].id,
                id
            );
        }
    }
}

#[test]
fn missing_root_retains_history_and_locate_rejects_overlapping_authority() {
    let fixture = Fixture::new();
    fixture.write("project/specs/Original/README.md", b"# Original\n");
    fixture.write("enclosing/README.md", b"# Other specification\n");
    let app = fixture.app();
    let project = app
        .add_project(text(&fixture.path("project")), "Project")
        .unwrap();
    let original = project.catalog.projects[0].specifications[0].clone();
    std::fs::rename(fixture.path("project/specs"), fixture.path("moved-root")).unwrap();
    let refreshed = app.refresh_project(&project.project_id).unwrap();
    assert_eq!(refreshed.projects[0].specifications[0].id, original.id);
    assert!(!refreshed.projects[0].specifications[0].available);
    assert!(!refreshed.projects[0].warnings.is_empty());
    let enclosing = app
        .open_specification(text(&fixture.path("enclosing")))
        .unwrap();
    std::fs::rename(
        fixture.path("moved-root/Original"),
        fixture.path("enclosing/nested"),
    )
    .unwrap();
    assert!(matches!(
        app.repair_specification(&original.id, text(&fixture.path("enclosing/nested"))),
        Err(WorkbenchError::Conflict(_))
    ));
    let unchanged = app.list_catalog().unwrap();
    assert_eq!(unchanged.projects[0].specifications[0].path, original.path);
    assert_eq!(unchanged.standalone_specs[0].id, enclosing.id);
    assert!(
        app.set_project_roots(
            &project.project_id,
            vec!["specs".into(), "specs/nested".into()]
        )
        .is_err()
    );
    assert_eq!(
        app.list_catalog().unwrap().projects[0].roots,
        vec![".specs", "specs"]
    );
}
