//! Behavioral checks exercise the same persisted commands exposed to the interfaces.
use peer_spec_core::{
    Workbench, WorkbenchError,
    anchors::{AnchorKind, AnchorResolution, AttachmentBasis, UnattachedReason, Utf16Range},
};
use std::path::{Path, PathBuf};

struct Fixture {
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("peer-spec-flow-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        Self {
            root: canonical(root),
        }
    }
    /// The native path of a `/`-separated fixture path, as the core reports paths.
    fn path(&self, name: &str) -> PathBuf {
        name.split('/')
            .fold(self.root.clone(), |path, name| path.join(name))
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

/// The canonical spelling the core reports for an existing fixture folder: `realpath`, without
/// the Windows verbatim prefix (temporary fixture folders always have an ordinary spelling).
fn canonical(path: impl AsRef<Path>) -> PathBuf {
    let path = std::fs::canonicalize(path).unwrap();
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(ordinary) => PathBuf::from(ordinary),
        None => path,
    }
}

#[test]
fn discovers_both_roots_filters_cached_catalog_and_reopens_exact_source() {
    let fixture = Fixture::new();
    let source = "\u{feff}# Café 🚀\r\n\r\n| A | B |\r\n| - | - |\r\n| 1 | 2 |\r\n\r\n<script>alert('x')</script>\r\n\r\n```mermaid\r\nflowchart LR\r\n A --> B\r\n```\r\n";
    fixture.write("project/.specs/Retry policy/README.md", source.as_bytes());
    fixture.write("project/specs/Accounts/design.markdown", b"# Accounts\n");
    fixture.write("outside/Secret/README.md", b"# Outside\n");
    symlink(
        fixture.path("outside"),
        fixture.path("project/.specs/linked"),
    );
    let app = fixture.app();
    let added = app
        .add_project(
            text(&fixture.path("project")),
            "Páyments",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap();
    assert_eq!(added.catalog.projects[0].specifications.len(), 2);
    assert_eq!(
        app.filter_catalog("PAYMENTS").unwrap().projects[0]
            .specifications
            .len(),
        2
    );
    let filtered = app.filter_catalog("retry policy").unwrap();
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
fn default_locations_group_features_changes_and_current_specs_without_creating_folders() {
    let fixture = Fixture::new();
    fixture.write("project/.specs/Existing/requirements.md", b"# Original");
    fixture.write("project/specs/001-login/spec.md", b"# Login");
    fixture.write("project/specs/002-search/plan.md", b"# Search");
    let app = fixture.app();
    let add = || {
        app.add_project(
            text(&fixture.path("project")),
            "Mixed",
            peer_spec_core::ProjectTrust::Untrusted,
        )
        .unwrap()
    };
    let added = add();
    let project = &added.catalog.projects[0];
    assert_eq!(
        project.roots,
        [".specs", "specs", "openspec/changes", "openspec/specs"]
    );
    assert!(project.warnings.is_empty());
    assert_eq!(project.specifications.len(), 3);
    assert!(!fixture.path("project/openspec").exists());

    fixture.write("project/openspec/specs/login/spec.md", b"# Current");
    fixture.write("project/openspec/changes/login/proposal.md", b"# Proposal");
    fixture.write(
        "project/openspec/changes/login/specs/login/spec.md",
        b"# Proposed",
    );
    fixture.write("project/openspec/config.yaml", b"schema: spec-driven");
    let refreshed = app.refresh_project(&project.id).unwrap();
    let specs = &refreshed.projects[0].specifications;
    assert_eq!(specs.len(), 5);
    for (folder, file, expected) in [
        ("openspec/specs/login", "spec.md", "# Current"),
        (
            "openspec/changes/login",
            "specs/login/spec.md",
            "# Proposed",
        ),
    ] {
        let spec = specs.iter().find(|s| s.relative_path == folder).unwrap();
        assert_eq!(app.read_document(&spec.id, file).unwrap().source, expected);
    }

    let custom = vec!["specs".to_owned(), "docs/features".to_owned()];
    app.set_project_roots(&project.id, custom.clone()).unwrap();
    let reopened = add();
    assert_eq!(reopened.catalog.projects[0].roots, custom);
    assert_eq!(reopened.catalog.projects[0].specifications.len(), 2);
}

#[test]
fn catalog_search_matches_projects_and_specifications_without_rescanning_source() {
    let fixture = Fixture::new();
    fixture.write(
        "project/.specs/Rétry policy/README.md",
        b"# Content-only phrase\n",
    );
    fixture.write("project/specs/Accounts/README.md", b"# Accounts\n");
    fixture.write("standalone/Retry notes/README.md", b"# Notes\n");
    let app = fixture.app();
    let project = app
        .add_project(
            text(&fixture.path("project")),
            "Páyments",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap()
        .catalog
        .projects
        .remove(0);
    let standalone = app
        .open_specification(text(&fixture.path("standalone/Retry notes")))
        .unwrap();

    // Search uses the published catalog even before discovery reconciles a missing folder.
    std::fs::remove_dir_all(fixture.path("project")).unwrap();
    std::fs::remove_dir_all(fixture.path("standalone")).unwrap();

    let all = app.filter_catalog(" \n\t ").unwrap();
    assert_eq!(all.projects[0].specifications.len(), 2);
    assert_eq!(all.standalone_specs[0].id, standalone.id);

    let project_match = app.filter_catalog("PAYMENTS").unwrap();
    assert_eq!(project_match.projects[0].id, project.id);
    assert_eq!(project_match.projects[0].specifications.len(), 2);
    assert!(project_match.standalone_specs.is_empty());

    let specification_matches = app.filter_catalog(" RETRY ").unwrap();
    assert_eq!(specification_matches.projects[0].id, project.id);
    assert_eq!(specification_matches.projects[0].specifications.len(), 1);
    assert_eq!(
        specification_matches.projects[0].specifications[0].title,
        "Rétry policy"
    );
    assert_eq!(specification_matches.standalone_specs[0].id, standalone.id);

    let path_match = app.filter_catalog(".specs policy").unwrap();
    assert_eq!(path_match.projects[0].specifications.len(), 1);
    assert!(path_match.standalone_specs.is_empty());

    let no_match = app.filter_catalog("Content-only phrase").unwrap();
    assert!(no_match.projects.is_empty());
    assert!(no_match.standalone_specs.is_empty());
    assert_eq!(
        app.list_catalog().unwrap().projects[0].specifications.len(),
        2
    );
}

#[test]
fn renders_collision_safe_heading_aliases_and_rewrites_authored_fragments_once() {
    let fixture = Fixture::new();
    fixture.write(
        "spec/README.md",
        b"# Overview\n\n[Again](#Overview)\n\n# Overview\n\n# Caf\xC3\xA9 \xF0\x9F\x9A\x80\n\n[Unicode](#Caf%C3%A9%20%F0%9F%9A%80)\n\n# h-3\n\n[Offset-like title](#h-3)\n\n[Details](details.md#More%20Details)\n",
    );
    fixture.write("spec/details.md", b"# More Details\n");
    let app = fixture.app();
    let specification = app.open_specification(text(&fixture.path("spec"))).unwrap();

    let document = app.read_document(&specification.id, "README.md").unwrap();

    assert!(document.html.contains("id=\"md-overview\""));
    assert!(document.html.contains("id=\"md-overview-2\""));
    assert!(document.html.contains("id=\"md-café\""));
    assert!(document.html.contains("id=\"md-h-3\""));
    assert!(document.html.contains("href=\"#md-overview\""));
    assert!(document.html.contains("href=\"#md-caf%C3%A9\""));
    assert!(document.html.contains("href=\"#md-h-3\""));
    assert!(
        document
            .html
            .contains("<a data-ps-doc=\"details.md\" data-ps-doc-fragment=\"md-more-details\">")
    );
    // Rust emits scheme-neutral references only; the host's shim maps them to URLs (REQ-071.2).
    assert!(!document.html.contains("peerspec-"));
    assert!(
        document
            .outline
            .iter()
            .all(|entry| entry.anchor.starts_with("h-"))
    );
}

#[test]
fn renders_images_and_document_links_as_scheme_neutral_references() {
    let fixture = Fixture::new();
    fixture.write(
        "spec/README.md",
        b"# Refs\n\n![A *b* `c`](images/a.png \"Title\") ![Gone](missing.png)\n\n[Doc](notes/other.md \"Note\") [Plain](notes/other.md) [Up](#refs) [Out](https://example.com)\n",
    );
    fixture.write("spec/images/a.png", b"raster fixture");
    fixture.write("spec/notes/other.md", b"# Other\n");
    let app = fixture.app();
    let spec = app.open_specification(text(&fixture.path("spec"))).unwrap();
    let asset = app.read_asset(&spec.id, "images/a.png").unwrap();

    let html = app.read_document(&spec.id, "README.md").unwrap().html;

    assert!(
        html.contains(&format!(
            "<img data-ps-asset=\"images/a.png\" data-ps-asset-spec=\"{}\" data-ps-asset-revision=\"{}\" alt=\"A b c\" title=\"Title\">",
            spec.id, asset.revision
        )),
        "{html}"
    );
    // A refused image keeps no reference, only its alternative text and a visible notice.
    assert!(
        html.contains("<img alt=\"Gone\" title=\"Image unavailable; see source\">"),
        "{html}"
    );
    assert!(
        html.contains("<a data-ps-doc=\"notes/other.md\" title=\"Note\">"),
        "{html}"
    );
    assert!(
        html.contains("<a data-ps-doc=\"notes/other.md\">"),
        "{html}"
    );
    assert!(html.contains("href=\"#md-refs\""), "{html}");
    assert!(!html.contains("peerspec-"), "{html}");
    assert!(!html.contains("src="), "{html}");
}

/// Web and mail links, and files outside the specification, render as references the host acts on
/// (the core resolves the file when it is followed); every other scheme stays inert.
#[test]
fn renders_external_links_and_outside_files_as_references() {
    let fixture = Fixture::new();
    fixture.write(
        "spec/notes/README.md",
        b"# Links\n\n[Web](https://example.com/a?b=1 \"Site\") [Mail](mailto:team@example.com) <https://example.org>\n\n[Source](../../src/App.java) [Escaped](..%5C..%5Capp.rs) [Same](../README.md)\n\n[Script](javascript:alert(1)) [File](file:///etc/passwd) [Spoof](https://trusted.example@evil.example/)\n",
    );
    fixture.write("spec/README.md", b"# Root\n");
    let app = fixture.app();
    let spec = app.open_specification(text(&fixture.path("spec"))).unwrap();

    let html = app.read_document(&spec.id, "notes/README.md").unwrap().html;

    assert!(
        html.contains("<a data-ps-external=\"https://example.com/a?b=1\" title=\"Site\"><span data-ps-source=\"1\">Web</span></a>"),
        "{html}"
    );
    assert!(
        html.contains("<a data-ps-external=\"mailto:team@example.com\"><span data-ps-source=\"3\">Mail</span></a>"),
        "{html}"
    );
    assert!(
        html.contains("<a data-ps-external=\"https://example.org\">"),
        "{html}"
    );
    // A destination that leaves the specification is cited from the specification folder.
    assert!(
        html.contains(
            "<a data-ps-citation=\"../src/App.java\" data-ps-citation-line=\"1\"><span data-ps-source=\"6\">Source</span></a>"
        ),
        "{html}"
    );
    // A destination inside the specification is a document link, not a file citation.
    assert!(
        html.contains("<a data-ps-doc=\"README.md\"><span data-ps-source=\"10\">Same</span></a>"),
        "{html}"
    );
    // The scripted, local-file, user-information and backslash destinations carry no reference.
    assert_eq!(html.matches("data-ps-external=").count(), 3, "{html}");
    assert_eq!(html.matches("data-ps-citation=").count(), 1, "{html}");
    assert!(!html.contains("href=\"javascript:"), "{html}");
}

#[test]
fn captures_and_resolves_anchors_only_with_verified_file_identity() {
    let fixture = Fixture::new();
    let source = "🚀 before selected after";
    fixture.write("spec/requirements.md", source.as_bytes());
    let app = fixture.app();
    let specification = app.open_specification(text(&fixture.path("spec"))).unwrap();
    let revision = app
        .read_document(&specification.id, "requirements.md")
        .unwrap()
        .revision;
    let start = source[..source.find("selected").unwrap()]
        .encode_utf16()
        .count();
    let anchor = app
        .capture_source_anchor_utf16(
            &specification.id,
            "requirements.md",
            &revision,
            Utf16Range::new(start as u64, (start + "selected".len()) as u64),
            AnchorKind::Passage,
        )
        .unwrap();
    assert_eq!(anchor.selected_source(), "selected");
    assert!(
        app.capture_source_anchor_utf16(
            &specification.id,
            "requirements.md",
            "stale-rendered-revision",
            Utf16Range::new(start as u64, (start + "selected".len()) as u64),
            AnchorKind::Passage,
        )
        .is_err()
    );

    assert!(matches!(
        app.resolve_source_anchor(&specification.id, "requirements.md", &anchor)
            .unwrap(),
        AnchorResolution::Attached(attachment)
            if attachment.basis() == AttachmentBasis::SameRevision
    ));

    std::fs::rename(
        fixture.path("spec/requirements.md"),
        fixture.path("spec/renamed.md"),
    )
    .unwrap();
    assert!(matches!(
        app.resolve_source_anchor(&specification.id, "renamed.md", &anchor)
            .unwrap(),
        AnchorResolution::Attached(attachment)
            if attachment.relative_path() == "renamed.md"
    ));

    fixture.write(
        "spec/renamed.md",
        "Inserted\n🚀 before selected after changed".as_bytes(),
    );
    assert!(matches!(
        app.resolve_source_anchor(&specification.id, "renamed.md", &anchor).unwrap(),
        AnchorResolution::Attached(attachment) if attachment.range().start() == "Inserted\n🚀 before ".len() as u64
    ));
    std::fs::rename(
        fixture.path("spec/renamed.md"),
        fixture.path("original-source"),
    )
    .unwrap();
    fixture.write("spec/renamed.md", source.as_bytes());
    assert_eq!(
        app.resolve_source_anchor(&specification.id, "renamed.md", &anchor)
            .unwrap(),
        AnchorResolution::Unattached(UnattachedReason::DifferentFileIdentity)
    );
}

#[test]
fn preserves_identity_across_aliases_replacement_and_explicit_locate() {
    let fixture = Fixture::new();
    fixture.write("project/specs/One/README.md", b"# Original\n");
    symlink(fixture.path("project"), fixture.path("alias"));
    let app = fixture.app();
    let first = app
        .add_project(
            text(&fixture.path("project")),
            "Project",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap();
    let alias = app
        .add_project(
            text(&fixture.path("alias")),
            "Alias",
            peer_spec_core::ProjectTrust::Trusted,
        )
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
        .add_project(
            text(&fixture.path("project")),
            "Project",
            peer_spec_core::ProjectTrust::Trusted,
        )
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
        project.catalog.projects[0].roots
    );
}

#[test]
fn empty_specification_locations_disable_discovery_without_blocking_open() {
    let fixture = Fixture::new();
    fixture.write("project/specs/Discovered/README.md", b"# Discovered\n");
    fixture.write("standalone/README.md", b"# Standalone\n");
    let app = fixture.app();
    let project = app
        .add_project(
            text(&fixture.path("project")),
            "Project",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap();
    assert_eq!(project.catalog.projects[0].specifications.len(), 1);

    let disabled = app.set_project_roots(&project.project_id, vec![]).unwrap();

    assert!(disabled.projects[0].roots.is_empty());
    assert!(disabled.projects[0].specifications.is_empty());
    assert!(
        disabled
            .standalone_specs
            .iter()
            .any(|specification| specification.title == "Discovered")
    );
    assert!(
        app.open_specification(text(&fixture.path("standalone")))
            .is_ok()
    );
}

#[test]
fn references_live_asset_bytes_and_rejects_invalid_source_without_modifying_it() {
    let fixture = Fixture::new();
    fixture.write("spec/README.md", b"# Image\n\n![Original](image.png)\n");
    fixture.write("spec/image.png", b"original raster fixture");
    fixture.write("spec/invalid.md", &[0xff, 0xfe, 0x00]);
    let app = fixture.app();
    let spec = app.open_specification(text(&fixture.path("spec"))).unwrap();
    let document = app.read_document(&spec.id, "README.md").unwrap();
    let original = app.read_asset(&spec.id, "image.png").unwrap();
    assert_eq!(original.bytes, b"original raster fixture");
    // The reference is scheme-neutral (REQ-071.2): specification, raw path and revision, no URL.
    assert!(
        document.html.contains(&format!(
            "<img data-ps-asset=\"image.png\" data-ps-asset-spec=\"{}\" data-ps-asset-revision=\"{}\" alt=\"Original\">",
            spec.id, original.revision
        )),
        "{}",
        document.html
    );
    assert!(!document.html.contains("peerspec-"));
    assert!(!document.html.contains("src="));
    // The reference names live source: a replaced image is served with its new revision.
    fixture.write("spec/image.png", b"external replacement");
    let replaced = app.read_asset(&spec.id, "image.png").unwrap();
    assert_eq!(replaced.bytes, b"external replacement");
    assert_ne!(replaced.revision, original.revision);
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
fn restart_registers_a_failed_published_creation_once() {
    for external_edit in [false, true] {
        let fixture = Fixture::new();
        std::fs::create_dir(fixture.path("project")).unwrap();
        let app = fixture.app();
        let project = app
            .add_project(
                text(&fixture.path("project")),
                "Project",
                peer_spec_core::ProjectTrust::Trusted,
            )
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
            "failed"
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
        // The destination is the creation's own published folder, so restart registers it once,
        // keeping any edit made to it since (design §4.2).
        assert_eq!(catalog.projects[0].specifications.len(), 1);
        assert!(catalog.projects[0].warnings.is_empty());
        let id = catalog.projects[0].specifications[0].id.clone();
        assert_eq!(
            reopened.read_document(&id, "README.md").unwrap().source,
            if external_edit {
                "External edit\r\n"
            } else {
                "# Created\n"
            }
        );
        assert!(reopened.recovery_blockers().unwrap().is_empty());
        drop(reopened);
        assert_eq!(
            fixture.app().list_catalog().unwrap().projects[0].specifications[0].id,
            id
        );
    }
}

#[test]
fn missing_root_retains_history_and_locate_rejects_overlapping_authority() {
    let fixture = Fixture::new();
    fixture.write("project/specs/Original/README.md", b"# Original\n");
    fixture.write("enclosing/README.md", b"# Other specification\n");
    let app = fixture.app();
    let project = app
        .add_project(
            text(&fixture.path("project")),
            "Project",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap();
    let original = project.catalog.projects[0].specifications[0].clone();
    std::fs::rename(fixture.path("project/specs"), fixture.path("moved-root")).unwrap();
    let refreshed = app.refresh_project(&project.project_id).unwrap();
    assert_eq!(refreshed.projects[0].specifications[0].id, original.id);
    assert!(!refreshed.projects[0].specifications[0].available);
    assert!(refreshed.projects[0].warnings.is_empty());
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
        project.catalog.projects[0].roots
    );
}

#[test]
fn branch_removal_and_return_preserve_history_without_missing_root_warnings() {
    let fixture = Fixture::new();
    fixture.write("project/.specs/Feature/README.md", b"# Feature\n");
    let app = fixture.app();
    let added = app
        .add_project(
            text(&fixture.path("project")),
            "Project",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap();
    assert!(added.catalog.projects[0].warnings.is_empty());
    let original = added.catalog.projects[0].specifications[0].clone();
    let draft = app
        .start_chat_draft(
            &peer_spec_core::conversations::DiscussionOwner::specification(&original.id),
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    app.save_draft(&draft.id, draft.revision, "Review", "Retain this draft")
        .unwrap();

    std::fs::rename(fixture.path("project/.specs"), fixture.path("branch-specs")).unwrap();
    let missing = app.refresh_project(&added.project_id).unwrap();
    assert!(missing.projects[0].warnings.is_empty());
    assert!(!missing.projects[0].specifications[0].available);
    assert_eq!(app.read_draft(&draft.id).unwrap().body, "Retain this draft");
    drop(app);
    let app = fixture.app();
    assert!(!app.list_catalog().unwrap().projects[0].specifications[0].available);

    std::fs::rename(fixture.path("branch-specs"), fixture.path("project/.specs")).unwrap();
    let returned = app.refresh_project(&added.project_id).unwrap();
    assert!(returned.projects[0].warnings.is_empty());
    assert_eq!(returned.projects[0].specifications.len(), 1);
    assert_eq!(returned.projects[0].specifications[0].id, original.id);
    assert!(returned.projects[0].specifications[0].available);
    assert_eq!(app.read_draft(&draft.id).unwrap().body, "Retain this draft");

    // Git can recreate a directory at the same path: old history must not become its authority.
    std::fs::rename(
        fixture.path("project/.specs/Feature"),
        fixture.path("old-feature"),
    )
    .unwrap();
    fixture.write("project/.specs/Feature/README.md", b"# Recreated\n");
    let replaced = app.refresh_project(&added.project_id).unwrap();
    assert!(replaced.projects[0].warnings.is_empty());
    let rows = &replaced.projects[0].specifications;
    assert_eq!(rows.iter().filter(|s| s.available).count(), 1);
    assert!(rows.iter().any(|s| s.id == original.id && !s.available));
    assert_eq!(app.read_draft(&draft.id).unwrap().body, "Retain this draft");
}

#[test]
fn standalone_removal_and_recreation_reconcile_only_registered_paths() {
    let fixture = Fixture::new();
    fixture.write("standalone/README.md", b"# Standalone\n");
    let app = fixture.app();
    let original = app
        .open_specification(text(&fixture.path("standalone")))
        .unwrap();
    std::fs::rename(fixture.path("standalone"), fixture.path("moved")).unwrap();
    let missing = app
        .refresh_standalone_specifications(&peer_spec_core::Cancellation::new())
        .unwrap();
    assert_eq!(missing.standalone_specs.len(), 1);
    assert!(!missing.standalone_specs[0].available);
    fixture.write("standalone/README.md", b"# New folder\n");
    let recreated = app
        .refresh_standalone_specifications(&peer_spec_core::Cancellation::new())
        .unwrap();
    assert_eq!(recreated.standalone_specs.len(), 2);
    assert!(
        recreated
            .standalone_specs
            .iter()
            .any(|s| s.id == original.id && !s.available)
    );
    assert_eq!(
        recreated
            .standalone_specs
            .iter()
            .filter(|s| s.available)
            .count(),
        1
    );
    assert!(
        recreated
            .standalone_specs
            .iter()
            .all(|s| s.path == original.path)
    );
}

#[test]
fn specification_folder_names_refresh_until_explicitly_renamed() {
    let fixture = Fixture::new();
    fixture.write("project/specs/Original/README.md", b"# Source\n");
    let app = fixture.app();
    let added = app
        .add_project(
            text(&fixture.path("project")),
            "Project",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap();
    let original = added.catalog.projects[0].specifications[0].clone();
    let source = app.read_document(&original.id, "README.md").unwrap();
    std::fs::rename(
        fixture.path("project/specs/Original"),
        fixture.path("project/specs/Renamed"),
    )
    .unwrap();
    let refreshed = app.refresh_project(&added.project_id).unwrap();
    let renamed = &refreshed.projects[0].specifications[0];
    assert_eq!(renamed.id, original.id);
    assert_eq!(renamed.title, "Renamed");
    assert_eq!(renamed.relative_path, "specs/Renamed");
    assert!(app.filter_catalog("Original").unwrap().projects.is_empty());
    assert_eq!(
        app.filter_catalog("Renamed").unwrap().projects[0]
            .specifications
            .len(),
        1
    );
    // Saving the current folder name must still record explicit user intent.
    app.rename_specification(&original.id, "  Renamed  ")
        .unwrap();
    assert!(matches!(
        app.rename_specification(&original.id, " \n"),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(app.rename_specification("missing", "Name").is_err());
    std::fs::rename(
        fixture.path("project/specs/Renamed"),
        fixture.path("project/specs/Latest"),
    )
    .unwrap();
    let refreshed = app.refresh_project(&added.project_id).unwrap();
    assert_eq!(refreshed.projects[0].specifications[0].title, "Renamed");
    assert_eq!(
        refreshed.projects[0].specifications[0].relative_path,
        "specs/Latest"
    );
    assert_eq!(
        app.read_document(&original.id, "README.md")
            .unwrap()
            .revision,
        source.revision
    );
    drop(app);
    let app = fixture.app();
    assert_eq!(
        app.refresh_project(&added.project_id).unwrap().projects[0].specifications[0].title,
        "Renamed"
    );
    assert_eq!(
        app.read_document(&original.id, "README.md").unwrap().source,
        "# Source\n"
    );
}

#[test]
fn standalone_name_follows_verified_locate_and_created_title_remains_manual() {
    let fixture = Fixture::new();
    fixture.write("Standalone/README.md", b"# Source\n");
    std::fs::create_dir(fixture.path("project")).unwrap();
    let app = fixture.app();
    let original = app
        .open_specification(text(&fixture.path("Standalone")))
        .unwrap();
    std::fs::rename(fixture.path("Standalone"), fixture.path("Moved")).unwrap();
    let moved = app
        .repair_specification(&original.id, text(&fixture.path("Moved")))
        .unwrap();
    assert_eq!(moved.title, "Moved");
    assert_eq!(moved.id, original.id);
    let project = app
        .add_project(
            text(&fixture.path("project")),
            "Project",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap();
    let preview = app
        .preview_creation(&project.project_id, "specs", "Folder")
        .unwrap();
    let created = app
        .create_specification(
            &project.project_id,
            "specs",
            "Chosen title",
            "Folder",
            &preview.plan_id,
        )
        .unwrap();
    std::fs::rename(
        fixture.path("project/specs/Folder"),
        fixture.path("project/specs/New folder"),
    )
    .unwrap();
    let refreshed = app.refresh_project(&project.project_id).unwrap();
    assert_eq!(refreshed.projects[0].specifications[0].id, created.id);
    assert_eq!(
        refreshed.projects[0].specifications[0].title,
        "Chosen title"
    );
}

/// Creates a symbolic link at `link` to `target` (a directory link on Windows when the target
/// is a directory; Windows needs Developer Mode or the symbolic-link privilege).
fn symlink(target: impl AsRef<std::path::Path>, link: impl AsRef<std::path::Path>) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    if target.as_ref().is_dir() {
        std::os::windows::fs::symlink_dir(target, link).unwrap();
    } else {
        std::os::windows::fs::symlink_file(target, link).unwrap();
    }
}
