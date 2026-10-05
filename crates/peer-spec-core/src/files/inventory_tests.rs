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

/// SCN-157. APFS refuses a Latin-1 name, so the fixture reports that and the test ends there.
#[cfg_attr(not(unix), ignore = "the Windows fixtures create no non-Unicode names")]
#[test]
fn a_latin_1_name_is_skipped_with_a_warning_and_the_other_documents_read() {
    let specification = Specification::new();
    if !fixtures::create_non_unicode_file(&specification.0, "# Latin\n") {
        eprintln!("this filesystem refuses non-Unicode names");
        return;
    }
    let inventory = specification.inventory();
    assert_eq!(paths(&inventory), ["README.md", "notes/Other.md"]);
    assert_eq!(inventory.warnings.len(), 1);
    assert!(inventory.warnings[0].contains("caf"));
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
