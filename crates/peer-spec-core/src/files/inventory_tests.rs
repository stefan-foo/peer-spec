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

/// SCN-155 and SCN-219 (REQ-048.5): a placeholder whose data is not on this device is listed as
/// online only with guidance and never opened; a file that became one after the inventory is
/// refused by the read with the same guidance; single-path membership reports it too. Runs where
/// the platform can model a placeholder (Windows, through the offline attribute).
#[test]
fn online_only_entries_are_reported_with_guidance_and_never_read() {
    let specification = Specification::new();
    std::fs::write(specification.0.join("notes/Remote.md"), "# Remote\n").unwrap();
    if !fixtures::make_online_only(&specification.0.join("notes/Remote.md")) {
        eprintln!("this platform cannot model an online-only file");
        return;
    }
    let inventory = specification.inventory();
    assert_eq!(paths(&inventory), ["README.md", "notes/Other.md"]);
    assert_eq!(
        inventory.online_only,
        [SpecPath::parse("notes/Remote.md").unwrap()]
    );
    assert_eq!(inventory.warnings.len(), 1);
    assert!(
        inventory.warnings[0].starts_with("notes/Remote.md: The file is online only"),
        "{:?}",
        inventory.warnings
    );
    let root = specification.root();
    let remote = SpecPath::parse("notes/Remote.md").unwrap();
    assert!(matches!(
        inventory_entry(&root, &remote, &Cancellation::new()),
        Err(WorkbenchError::Unavailable(message)) if message.starts_with("notes/Remote.md: ")
    ));
    // Present when the inventory was taken, dehydrated before the read (SCN-219).
    let other = SpecPath::parse("notes/Other.md").unwrap();
    assert!(fixtures::make_online_only(
        &specification.0.join("notes/Other.md")
    ));
    assert!(matches!(
        read_verified_with_cancellation(&root, &other, TEXT_LIMIT, &Cancellation::new()),
        Err(WorkbenchError::Unavailable(message)) if message.contains("online only")
    ));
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
    assert!(candidate.has_markdown);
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
            online_only: HashSet::from(["Readme.md".to_owned()]),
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
            // A skipped member is no longer an online-only name of the listing either.
            assert!(listing.online_only.is_empty());
        } else {
            assert_eq!(listing.names, ["README.md", "Readme.md", "other.md"]);
            assert!(listing.warnings.is_empty());
            assert_eq!(listing.online_only.len(), 1);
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

/// Proof P6's core side (SPEC-008 T1.12): only `scripts/proof.py p6` runs it, against a disposable
/// folder in a real OneDrive whose files that script made online only. It never changes the
/// folder; it prints one `P6 <check>: <observed>` line per check for the report.
///
/// - `PEER_SPEC_P6_PHASE=inventory`: `online.md` and `image.png` are online only, `present.md` and
///   `README.md` are local. The inventory lists the placeholders with guidance, a read of
///   `online.md` is refused, and `README.md` renders `image.png` as unavailable with guidance.
/// - `PEER_SPEC_P6_PHASE=read`: `present.md`, local during the inventory phase, was made online
///   only since (SCN-219); the read re-checks the handle and is refused.
#[test]
#[ignore = "proof P6 only: needs a OneDrive folder prepared by scripts/proof.py p6"]
fn p6_core_reads_of_a_onedrive_folder() {
    let folder = PathBuf::from(std::env::var_os("PEER_SPEC_P6_DIR").expect("PEER_SPEC_P6_DIR"));
    let phase = std::env::var("PEER_SPEC_P6_PHASE").expect("PEER_SPEC_P6_PHASE");
    let root = open_root(&folder, None).unwrap();
    let path = |text: &str| SpecPath::parse(text).unwrap();
    let read = |text: &str| match read_verified_with_cancellation(
        &root,
        &path(text),
        TEXT_LIMIT,
        &Cancellation::new(),
    ) {
        Ok(bytes) => format!("read {} bytes", bytes.len()),
        Err(error) => error.to_string(),
    };
    match phase.as_str() {
        "inventory" => {
            let inventory = inventory_with_cancellation(&root, &Cancellation::new()).unwrap();
            println!("P6 inventory files: {:?}", paths(&inventory));
            println!("P6 inventory online only: {:?}", inventory.online_only);
            println!("P6 inventory warnings: {:?}", inventory.warnings);
            let online = read("online.md");
            println!("P6 read online.md: {online}");
            let html = crate::reader::render_with_cancellation(
                &root,
                "p6",
                "README.md",
                &Cancellation::new(),
            )
            .unwrap()
            .html;
            let image_guidance = html.contains("image.png: The file is online only");
            println!(
                "P6 render README.md: image reference {}, online-only guidance {}",
                if html.contains("data-ps-asset=\"image.png\"") {
                    "present"
                } else {
                    "absent"
                },
                if image_guidance { "shown" } else { "missing" }
            );
            assert_eq!(paths(&inventory), ["README.md", "present.md"]);
            assert_eq!(
                inventory.online_only,
                [path("image.png"), path("online.md")]
            );
            assert!(online.contains("online only"), "{online}");
            assert!(image_guidance, "{html}");
        }
        "read" => {
            let present = read("present.md");
            println!("P6 read present.md after dehydration: {present}");
            assert!(present.contains("online only"), "{present}");
        }
        other => panic!("unknown P6 phase {other}"),
    }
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
