//! Saved text and rendered-selection contracts at the public workbench boundary.
use peer_spec_core::{DocumentKind, RenderedSelection, SourceSpanKind, Workbench, WorkbenchError};
use std::path::PathBuf;

struct Fixture {
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("peer-reader-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("spec")).unwrap();
        Self { root }
    }
    fn write(&self, path: &str, bytes: &[u8]) {
        std::fs::write(self.root.join("spec").join(path), bytes).unwrap();
    }
    fn app(&self) -> (Workbench, String) {
        let app = Workbench::new(self.root.join("state").to_str().unwrap()).unwrap();
        let spec = app
            .open_specification(self.root.join("spec").to_str().unwrap())
            .unwrap();
        (app, spec.id)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn document_listing_and_small_reads_ignore_total_content_size() {
    let fixture = Fixture::new();
    fixture.write("README.md", b"# Readable\n");
    let large_size = 201 * 1024 * 1024;
    std::fs::File::create(fixture.root.join("spec/large.json"))
        .unwrap()
        .set_len(large_size)
        .unwrap();
    let (app, spec) = fixture.app();
    let entries = app.list_documents(&spec).unwrap();
    assert_eq!(entries.len(), 2);
    let large = entries
        .iter()
        .find(|entry| entry.relative_path == "large.json")
        .unwrap();
    assert_eq!(large.size, large_size);
    assert!(matches!(large.kind, DocumentKind::SourceText));
    assert_eq!(
        app.read_document(&spec, "README.md").unwrap().source,
        "# Readable\n"
    );
    assert!(matches!(
        app.read_document(&spec, "large.json"),
        Err(WorkbenchError::Limit(_))
    ));
}

#[test]
fn document_listing_and_small_reads_ignore_capture_file_count() {
    let fixture = Fixture::new();
    fixture.write("README.md", b"# Readable\n");
    for index in 0..2_000 {
        fixture.write(&format!("file-{index:04}.md"), b"");
    }
    let (app, spec) = fixture.app();
    let entries = app.list_documents(&spec).unwrap();
    assert_eq!(entries.len(), 2_001);
    assert_eq!(entries.first().unwrap().relative_path, "README.md");
    assert_eq!(entries.last().unwrap().relative_path, "file-1999.md");
    assert_eq!(
        app.read_document(&spec, "README.md").unwrap().source,
        "# Readable\n"
    );
}

#[test]
fn configuration_files_keep_exact_source_and_inert_content() {
    let fixture = Fixture::new();
    let json = "\u{feff}{\"title\":\"🚀\",\"html\":\"<script>x()</script>\"}\r\n";
    let yaml = "title: Café\r\n# config\r\n";
    fixture.write("settings.JSON", json.as_bytes());
    fixture.write("config.yml", yaml.as_bytes());
    fixture.write("application.CONFIG", b"enabled=true\n");
    fixture.write("bad.yaml", &[0xff, 0]);
    fixture.write("binary.json", b"hello\0world");
    fixture.write("archive.zip", b"PK\x03\x04");
    fixture.write("README.md", b"[JSON](settings.JSON)\n");
    let (app, spec) = fixture.app();
    let entries = app.list_documents(&spec).unwrap();
    assert!(matches!(
        entries
            .iter()
            .find(|e| e.relative_path == "settings.JSON")
            .unwrap()
            .kind,
        DocumentKind::SourceText
    ));
    let first = app.read_document(&spec, "settings.JSON").unwrap();
    assert_eq!(first.source.as_bytes(), json.as_bytes());
    assert!(!first.html.contains("<script>"));
    assert!(first.html.contains("&lt;script&gt;"));
    assert!(first.outline.is_empty());
    let config_draft = app
        .start_inline_discussion_draft(
            &spec,
            &uuid::Uuid::new_v4().to_string(),
            "settings.JSON",
            &first.revision,
            peer_spec_core::anchors::Utf16Range::new(0, json.encode_utf16().count() as u64),
            peer_spec_core::anchors::AnchorKind::Passage,
            None,
        )
        .unwrap();
    assert_eq!(
        app.read_discussion_anchor(&config_draft.id, None)
            .unwrap()
            .unwrap()
            .original
            .selected_source(),
        json
    );
    assert_eq!(app.read_document(&spec, "config.yml").unwrap().source, yaml);
    assert!(matches!(
        entries
            .iter()
            .find(|e| e.relative_path == "application.CONFIG")
            .unwrap()
            .kind,
        DocumentKind::SourceText
    ));
    assert_eq!(
        app.read_document(&spec, "application.CONFIG")
            .unwrap()
            .source,
        "enabled=true\n"
    );
    for path in ["bad.yaml", "binary.json"] {
        assert!(matches!(
            app.read_document(&spec, path),
            Err(WorkbenchError::InvalidEncoding(_))
        ));
    }
    assert!(matches!(
        app.read_document(&spec, "archive.zip"),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(
        app.read_document(&spec, "README.md")
            .unwrap()
            .html
            .contains("data-ps-doc=\"settings.JSON\"")
    );
    assert_eq!(
        std::fs::read(fixture.root.join("spec/settings.JSON")).unwrap(),
        json.as_bytes()
    );
}

#[test]
fn dot_config_files_are_discovered_and_rendered_as_inert_plaintext() {
    let fixture = Fixture::new();
    let source = "# Café 🚀\r\nenabled=true\r\n<script>x()</script>\r\n";
    std::fs::create_dir(fixture.root.join("spec/nested")).unwrap();
    std::fs::create_dir(fixture.root.join("spec/uppercase")).unwrap();
    let paths = [".config", "nested/.config", "uppercase/.CONFIG"];
    for path in paths {
        fixture.write(path, source.as_bytes());
    }
    fixture.write(".otherconfig", b"unsupported\n");
    let (app, spec) = fixture.app();
    let entries = app.list_documents(&spec).unwrap();
    for path in paths {
        assert!(matches!(
            entries
                .iter()
                .find(|e| e.relative_path == path)
                .unwrap()
                .kind,
            DocumentKind::SourceText
        ));
        let snapshot = app.read_document(&spec, path).unwrap();
        assert_eq!(snapshot.source.as_bytes(), source.as_bytes());
        assert_eq!(
            snapshot.html,
            "<pre><code># Café 🚀\r\nenabled=true\r\n&lt;script&gt;x()&lt;/script&gt;\r\n</code></pre>"
        );
        assert!(snapshot.outline.is_empty());
        assert_eq!(
            std::fs::read(fixture.root.join("spec").join(path)).unwrap(),
            source.as_bytes()
        );
    }
    assert!(matches!(
        app.read_document(&spec, ".otherconfig"),
        Err(WorkbenchError::InvalidInput(_))
    ));
    for bytes in [&[0xff][..], b"hello\0world"] {
        fixture.write(".config", bytes);
        assert!(matches!(
            app.read_document(&spec, ".config"),
            Err(WorkbenchError::InvalidEncoding(_))
        ));
        assert_eq!(
            std::fs::read(fixture.root.join("spec/.config")).unwrap(),
            bytes
        );
    }
}

#[test]
fn rendered_unicode_and_diagram_selections_bind_exact_revision_ranges() {
    let fixture = Fixture::new();
    let source = "# Title\n\nCafé 🚀 **important** text &amp; more.\n\n```mermaid\nflowchart LR\n A --> B\n```\n";
    fixture.write("README.md", source.as_bytes());
    let (app, spec) = fixture.app();
    let snapshot = app.read_document(&spec, "README.md").unwrap();
    let start = snapshot
        .source_spans
        .iter()
        .position(|s| s.text == "Café 🚀 ")
        .unwrap() as u32;
    let end = snapshot
        .source_spans
        .iter()
        .position(|s| s.text == "important")
        .unwrap() as u32;
    let request = RenderedSelection {
        start_span: start,
        start_offset: 5,
        end_span: end,
        end_offset: 9,
    };
    let resolved = app
        .resolve_rendered_selection(&spec, "README.md", &snapshot.revision, request.clone())
        .unwrap();
    let selected: String = String::from_utf16(
        &source.encode_utf16().collect::<Vec<_>>()
            [resolved.start_utf16 as usize..resolved.end_utf16 as usize],
    )
    .unwrap();
    assert_eq!(selected, "🚀 **important");
    let mut invalid = request.clone();
    invalid.start_offset = 6;
    assert!(
        app.resolve_rendered_selection(&spec, "README.md", &snapshot.revision, invalid)
            .is_err()
    );
    let diagram = snapshot
        .source_spans
        .iter()
        .position(|s| s.kind == SourceSpanKind::Diagram)
        .unwrap() as u32;
    let diagram_selection = app
        .resolve_rendered_selection(
            &spec,
            "README.md",
            &snapshot.revision,
            RenderedSelection {
                start_span: diagram,
                end_span: diagram,
                start_offset: 0,
                end_offset: 0,
            },
        )
        .unwrap();
    assert_eq!(diagram_selection.kind, SourceSpanKind::Diagram);
    let draft = app
        .start_inline_discussion_draft(
            &spec,
            &uuid::Uuid::new_v4().to_string(),
            "README.md",
            &snapshot.revision,
            peer_spec_core::anchors::Utf16Range::new(
                diagram_selection.start_utf16,
                diagram_selection.end_utf16,
            ),
            peer_spec_core::anchors::AnchorKind::WholeDiagram,
            None,
        )
        .unwrap();
    assert!(
        app.read_discussion_anchor(&draft.id, None)
            .unwrap()
            .unwrap()
            .original
            .selected_source()
            .ends_with("```")
    );
    fixture.write("README.md", b"# Changed externally\n");
    assert!(matches!(
        app.resolve_rendered_selection(&spec, "README.md", &snapshot.revision, request),
        Err(WorkbenchError::Conflict(_))
    ));
}

#[test]
fn source_content_cannot_forge_renderer_locations() {
    let fixture = Fixture::new();
    fixture.write(
        "README.md",
        b"<span data-ps-source=\"9999\">invented</span>\n\n`hello` &amp; done\n",
    );
    let (app, spec) = fixture.app();
    let snapshot = app.read_document(&spec, "README.md").unwrap();
    assert!(!snapshot.html.contains("<span data-ps-source=\"9999\">"));
    assert!(
        snapshot
            .html
            .contains("&lt;span data-ps-source=&quot;9999&quot;&gt;")
    );
    let request = RenderedSelection {
        start_span: 9999,
        end_span: 9999,
        start_offset: 0,
        end_offset: 1,
    };
    assert!(
        app.resolve_rendered_selection(&spec, "README.md", &snapshot.revision, request)
            .is_err()
    );
}

#[test]
fn rendered_selection_expands_only_the_transformed_spans_it_touches() {
    let fixture = Fixture::new();
    let source = "Before `a🚀b` middle `a🚀b` after.\n";
    fixture.write("design.md", source.as_bytes());
    let (app, spec) = fixture.app();
    let snapshot = app.read_document(&spec, "design.md").unwrap();
    let resolve = |start_span, start_offset, end_span, end_offset| {
        app.resolve_rendered_selection(
            &spec,
            "design.md",
            &snapshot.revision,
            RenderedSelection {
                start_span,
                start_offset,
                end_span,
                end_offset,
            },
        )
    };
    // A partial selection in the second of two identical inline code spans stays there.
    let range = resolve(3, 1, 3, 3).unwrap();
    assert_eq!(
        range.start_utf16,
        "Before `a🚀b` middle ".encode_utf16().count() as u64
    );
    let draft = app
        .start_inline_discussion_draft(
            &spec,
            &uuid::Uuid::new_v4().to_string(),
            "design.md",
            &snapshot.revision,
            peer_spec_core::anchors::Utf16Range::new(range.start_utf16, range.end_utf16),
            peer_spec_core::anchors::AnchorKind::Passage,
            None,
        )
        .unwrap();
    assert_eq!(
        app.read_discussion_anchor(&draft.id, None)
            .unwrap()
            .unwrap()
            .original
            .selected_source(),
        "`a🚀b`"
    );

    let utf16: Vec<_> = source.encode_utf16().collect();
    for (start, from, end, to, expected) in [
        (0, 3, 1, 1, "ore `a🚀b`"),
        (1, 3, 2, 4, "`a🚀b` mid"),
        (1, 3, 3, 1, "`a🚀b` middle `a🚀b`"),
        (1, 4, 3, 0, " middle "),
    ] {
        let range = resolve(start, from, end, to).unwrap();
        let selected = &utf16[range.start_utf16 as usize..range.end_utf16 as usize];
        assert_eq!(String::from_utf16(selected).unwrap(), expected);
    }

    // Widening must not legitimize collapsed, reversed, split-surrogate or out-of-bounds offsets.
    for (from, to) in [(1, 1), (3, 1), (2, 3), (1, 5)] {
        assert!(matches!(
            resolve(1, from, 1, to),
            Err(WorkbenchError::InvalidInput(_))
        ));
    }
}

#[test]
fn rendered_selection_limit_applies_after_expanding_inline_code() {
    let fixture = Fixture::new();
    let code = "x".repeat(peer_spec_core::anchors::SOURCE_ANCHOR_SELECTION_BYTES);
    fixture.write("README.md", format!("`{code}`").as_bytes());
    let (app, spec) = fixture.app();
    let snapshot = app.read_document(&spec, "README.md").unwrap();
    let partial = RenderedSelection {
        start_span: 0,
        end_span: 0,
        start_offset: 1,
        end_offset: 3,
    };
    assert!(matches!(
        app.resolve_rendered_selection(&spec, "README.md", &snapshot.revision, partial),
        Err(WorkbenchError::InvalidInput(message)) if message.contains("size limit")
    ));
}
