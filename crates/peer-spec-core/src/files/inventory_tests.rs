//! Inventory robustness (SPEC-008 T1.13, REQ-048.6, SCN-157): an entry that cannot be opened,
//! read as a name or turned into a specification path is skipped with a warning naming it.
use super::*;
use crate::platform::fixtures;

struct Specification(PathBuf);

impl Specification {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("peer-spec-inventory-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(path.join("notes")).unwrap();
        std::fs::write(path.join("README.md"), "# Readable\n").unwrap();
        std::fs::write(path.join("notes/Other.md"), "# Other\n").unwrap();
        Self(path)
    }

    fn root(&self) -> File {
        open_root(&self.0, None).unwrap()
    }

    fn inventory(&self) -> Inventory {
        inventory_with_cancellation(&self.root(), &Cancellation::new()).unwrap()
    }
}

impl Drop for Specification {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn paths(inventory: &Inventory) -> Vec<&str> {
    inventory
        .files
        .iter()
        .map(|entry| entry.relative.as_str())
        .collect()
}

#[test]
fn streaming_copies_and_hashes_files_above_the_buffered_read_limit() {
    let specification = Specification::new();
    let path = SpecPath::parse("large.bin").unwrap();
    let mut source = File::create(specification.0.join(path.as_str())).unwrap();
    let size = ASSET_LIMIT + 1;
    source.set_len(size).unwrap();
    source.write_all(b"large source prefix").unwrap();
    let expected_identity = identity(&source).unwrap();
    let mut output = File::create(specification.0.join("copy.bin")).unwrap();
    let streamed = stream_verified_with_cancellation(
        &specification.root(),
        &path,
        &mut output,
        &Cancellation::new(),
    )
    .unwrap();
    drop(output);

    let expected = std::fs::read(specification.0.join(path.as_str())).unwrap();
    let copied = std::fs::read(specification.0.join("copy.bin")).unwrap();
    assert!(copied == expected);
    assert_eq!(streamed.size, size);
    assert_eq!(streamed.identity, expected_identity);
    assert_eq!(streamed.digest, digest(&expected));
}

#[test]
fn streaming_refuses_a_growing_source_after_a_bounded_read() {
    struct GrowingOutput {
        source: File,
        written: u64,
    }
    impl Write for GrowingOutput {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if self.written == 0 {
                self.source.set_len(1024 * 1024)?;
            }
            self.written += bytes.len() as u64;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let specification = Specification::new();
    let path = SpecPath::parse("growing.bin").unwrap();
    let source = File::create(specification.0.join(path.as_str())).unwrap();
    let initial_size = 128 * 1024;
    source.set_len(initial_size).unwrap();
    let mut output = GrowingOutput { source, written: 0 };
    let result = stream_verified_with_cancellation(
        &specification.root(),
        &path,
        &mut output,
        &Cancellation::new(),
    );
    assert!(matches!(result, Err(WorkbenchError::Conflict(_))));
    assert_eq!(output.written, initial_size + 1);
}

#[test]
fn streaming_cancellation_stops_between_chunks() {
    let specification = Specification::new();
    let path = SpecPath::parse("large.bin").unwrap();
    File::create(specification.0.join(path.as_str()))
        .unwrap()
        .set_len(ASSET_LIMIT + 1)
        .unwrap();
    let mut output = Vec::new();
    let result = stream_verified_with_cancellation(
        &specification.root(),
        &path,
        &mut output,
        &Cancellation::after_checkpoints(2),
    );
    assert!(matches!(result, Err(WorkbenchError::Cancelled(_))));
    assert!(!output.is_empty());
    assert!(output.len() <= 64 * 1024);
}

/// `html` and `htm` files are designs, in any letter case; they are listed like other documents.
#[test]
fn html_files_are_designs_and_listed() {
    for (name, expected_design) in [
        ("a.html", true),
        ("b.HTM", true),
        ("c.htm", true),
        ("d.xhtml", false),
        ("e.md", false),
    ] {
        assert_eq!(
            matches!(kind(name), DocumentKind::Design),
            expected_design,
            "{name}"
        );
    }
    assert!(kind("a.html").is_text() && kind("a.json").is_text() && kind("a.md").is_text());
    assert!(!kind("a.png").is_text() && !kind("a.xhtml").is_text());
    let specification = Specification::new();
    std::fs::write(specification.0.join("notes/page.html"), "<p>x</p>").unwrap();
    assert_eq!(
        paths(&specification.inventory()),
        ["README.md", "notes/Other.md", "notes/page.html"]
    );
}

/// `.canvas` files are canvases (SPEC-024 REQ-231.1), in any letter case: text for the
/// byte-level rules and listed like other documents.
#[test]
fn canvas_files_are_canvases_and_listed() {
    for (name, expected_canvas) in [
        ("app.canvas", true),
        ("flow.CANVAS", true),
        ("app.canvas.json", false),
        ("canvas", false),
    ] {
        assert_eq!(
            matches!(kind(name), DocumentKind::Canvas),
            expected_canvas,
            "{name}"
        );
    }
    assert!(kind("app.canvas").is_text());
    let specification = Specification::new();
    std::fs::write(specification.0.join("notes/app.canvas"), "{}").unwrap();
    assert_eq!(
        paths(&specification.inventory()),
        ["README.md", "notes/Other.md", "notes/app.canvas"]
    );
}

#[test]
fn an_unreadable_entry_leaves_the_other_documents_readable() {
    let specification = Specification::new();
    std::fs::write(specification.0.join("notes/Locked.md"), "# Locked\n").unwrap();
    let _held = fixtures::make_unreadable(&specification.0.join("notes/Locked.md"));
    let inventory = specification.inventory();
    assert_eq!(paths(&inventory), ["README.md", "notes/Other.md"]);
    assert_eq!(inventory.warnings.len(), 1);
    assert!(inventory.warnings[0].starts_with("notes/Locked.md: "));
    let bytes = read_verified_with_cancellation(
        &specification.root(),
        &SpecPath::parse("notes/Other.md").unwrap(),
        TEXT_LIMIT,
        &Cancellation::new(),
    )
    .unwrap();
    assert_eq!(bytes, b"# Other\n");
}

/// A backslash is a legal file name character on macOS and Linux and never a path separator.
#[cfg_attr(not(unix), ignore = "Windows file names cannot contain a backslash")]
#[test]
fn a_name_with_a_backslash_is_a_warning_not_a_failure() {
    let specification = Specification::new();
    let name = fixtures::create_file_with_backslash(&specification.0.join("notes"), "# Odd\n");
    let inventory = specification.inventory();
    assert_eq!(paths(&inventory), ["README.md", "notes/Other.md"]);
    assert_eq!(inventory.warnings.len(), 1);
    assert!(inventory.warnings[0].starts_with(&format!("notes/{name}: ")));
}

/// SCN-157 / DR-29: Latin-1 on Unix, an unpaired surrogate on Windows. APFS may refuse it.
#[test]
fn a_non_unicode_name_is_skipped_with_a_typed_warning_and_the_other_documents_read() {
    let specification = Specification::new();
    if !fixtures::create_non_unicode_file(&specification.0, "# Latin\n") {
        eprintln!("this filesystem refuses non-Unicode names");
        return;
    }
    let inventory = specification.inventory();
    assert_eq!(paths(&inventory), ["README.md", "notes/Other.md"]);
    assert_eq!(inventory.warnings.len(), 1);
    assert!(inventory.warnings[0].contains("caf"));
    let listing = listing_with_cancellation(&specification.root(), &Cancellation::new()).unwrap();
    assert!(
        matches!(listing.warnings.as_slice(), [EntryWarning::InvalidEncoding(name)] if name.starts_with("caf"))
    );
    let candidate =
        inspect_candidate_with_cancellation(&specification.root(), 0, &mut 0, &Cancellation::new())
            .unwrap();
    assert!(candidate.has_files);
    assert_eq!(candidate.warnings, inventory.warnings);
    assert!(matches!(
        inventory.into_complete(),
        Err(WorkbenchError::Io(_))
    ));
    assert!(
        inventory_entry(
            &specification.root(),
            &SpecPath::parse("README.md").unwrap(),
            &Cancellation::new()
        )
        .unwrap()
        .is_some()
    );
}

#[test]
fn membership_of_one_path_does_not_visit_other_entries() {
    let specification = Specification::new();
    std::fs::write(specification.0.join("notes/Locked.md"), "# Locked\n").unwrap();
    let _held = fixtures::make_unreadable(&specification.0.join("notes/Locked.md"));
    let root = specification.root();
    let cancellation = Cancellation::new();
    let entry = inventory_entry(
        &root,
        &SpecPath::parse("notes/Other.md").unwrap(),
        &cancellation,
    )
    .unwrap()
    .unwrap();
    assert_eq!(entry.relative.as_str(), "notes/Other.md");
    for absent in [
        "notes/Missing.md",
        "notes",
        "missing/Other.md",
        ".git/config",
    ] {
        assert!(
            inventory_entry(&root, &SpecPath::parse(absent).unwrap(), &cancellation)
                .unwrap()
                .is_none(),
            "{absent}"
        );
    }
}

#[test]
fn case_collisions_use_the_directory_policy_and_skip_every_member() {
    for case in [NameCase::Sensitive, NameCase::Insensitive] {
        let mut listing = DirectoryListing {
            names: vec!["README.md".into(), "Readme.md".into(), "other.md".into()],
            warnings: Vec::new(),
        };
        listing.exclude_case_collisions(case);
        if case == NameCase::Sensitive {
            assert_eq!(listing.names, ["other.md"]);
            assert_eq!(
                listing.warnings,
                [
                    EntryWarning::CaseCollision("README.md".into()),
                    EntryWarning::CaseCollision("Readme.md".into()),
                ]
            );
        } else {
            assert_eq!(listing.names, ["README.md", "Readme.md", "other.md"]);
            assert!(listing.warnings.is_empty());
        }
    }
}

#[test]
fn a_case_sensitive_directory_reports_colliding_files_and_folders_without_traversing_them() {
    let specification = Specification::new();
    let folder = specification.0.join("collision");
    std::fs::create_dir(&folder).unwrap();
    if let Err(error) = fixtures::make_case_sensitive(&folder) {
        if platform::HOST_OS != platform::HostOs::Windows
            && error.kind() == std::io::ErrorKind::Unsupported
        {
            eprintln!("case-collision fixture unavailable: {error}");
            return;
        }
        panic!("enable directory case sensitivity: {error}");
    }
    assert_eq!(
        name_case(&platform::open_directory(&folder).unwrap()).unwrap(),
        NameCase::Sensitive
    );
    for name in ["README.md", "Readme.md", "readme.MD", "other.md"] {
        std::fs::write(folder.join(name), format!("# {name}\n")).unwrap();
    }
    for name in ["Docs", "docs"] {
        std::fs::create_dir(folder.join(name)).unwrap();
        std::fs::write(folder.join(name).join("hidden.md"), "# Hidden\n").unwrap();
    }
    let inventory = specification.inventory();
    assert_eq!(
        paths(&inventory),
        ["README.md", "collision/other.md", "notes/Other.md"]
    );
    assert_eq!(inventory.warnings.len(), 5);
    for name in ["Docs", "README.md", "Readme.md", "docs", "readme.MD"] {
        assert!(
            inventory
                .warnings
                .iter()
                .any(|warning| warning.starts_with(&format!("collision/{name}: ")))
        );
        assert!(
            inventory_entry(
                &specification.root(),
                &SpecPath::parse(&format!("collision/{name}")).unwrap(),
                &Cancellation::new()
            )
            .unwrap()
            .is_none()
        );
    }
    let candidate =
        inspect_candidate_with_cancellation(&specification.root(), 0, &mut 0, &Cancellation::new())
            .unwrap();
    assert_eq!(candidate.warnings, inventory.warnings);
    assert!(matches!(
        inventory.into_complete(),
        Err(WorkbenchError::Io(_))
    ));
}

#[test]
fn os_metadata_is_excluded_from_inventory_and_discovery() {
    let specification = Specification::new();
    for name in [".DS_Store", "Thumbs.db", "Desktop.INI"] {
        std::fs::write(specification.0.join(name), "metadata").unwrap();
        assert!(skipped(name));
        assert!(
            inventory_entry(
                &specification.root(),
                &SpecPath::parse(name).unwrap(),
                &Cancellation::new()
            )
            .unwrap()
            .is_none()
        );
    }
    let inventory = specification.inventory();
    assert_eq!(paths(&inventory), ["README.md", "notes/Other.md"]);
    assert!(inventory.warnings.is_empty());
}
