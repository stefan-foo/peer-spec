//! Folder completion preserves project authority and has no catalog or filesystem side effects.
use peer_spec_core::{Cancellation, Workbench, WorkbenchError};
use std::path::PathBuf;

struct Fixture {
    root: PathBuf,
    app: Workbench,
    project_id: String,
    /// Declared last: fields drop in order, so the workbench closes its files before the folder
    /// is removed (Windows cannot remove files that are still open).
    _cleanup: RemoveOnDrop,
}

struct RemoveOnDrop(PathBuf);
impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

impl Fixture {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("peer-spec-completion-{}", uuid::Uuid::new_v4()));
        for name in [
            ".specs",
            "docs/team one",
            "docs/team two",
            "docs/日本語",
            ".git",
            ".build",
            "node_modules",
        ] {
            std::fs::create_dir_all(root.join("project").join(name)).unwrap();
        }
        std::fs::write(root.join("project/docs/team.txt"), b"not a folder").unwrap();
        std::fs::create_dir(root.join("outside")).unwrap();
        symlink(root.join("outside"), root.join("project/docs/team-link"));
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let project_id = app
            .add_project(
                root.join("project").to_str().unwrap(),
                "Completion",
                peer_spec_core::ProjectTrust::Trusted,
            )
            .unwrap()
            .project_id;
        Self {
            _cleanup: RemoveOnDrop(root.clone()),
            root,
            app,
            project_id,
        }
    }

    fn complete(&self, prefix: &str) -> Result<Vec<String>, WorkbenchError> {
        self.app
            .complete_project_location(&self.project_id, prefix, &Cancellation::new())
    }
}

#[test]
fn location_completion_lists_only_matching_directories_without_saving() {
    let fixture = Fixture::new();
    let before = fixture.app.list_catalog().unwrap();
    assert_eq!(fixture.complete("").unwrap(), [".specs/", "docs/"]);
    assert_eq!(fixture.complete(".sp").unwrap(), [".specs/"]);
    assert_eq!(
        fixture.complete("docs/tea").unwrap(),
        ["docs/team one/", "docs/team two/"]
    );
    assert_eq!(fixture.complete("docs/日").unwrap(), ["docs/日本語/"]);
    assert_eq!(
        fixture.complete("docs/team one/").unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(fixture.complete("absent").unwrap(), Vec::<String>::new());
    let after = fixture.app.list_catalog().unwrap();
    assert_eq!(after.projects[0].roots, before.projects[0].roots);
    assert_eq!(
        after.projects[0].catalog_generation,
        before.projects[0].catalog_generation
    );
    assert_eq!(
        after.projects[0].specifications.len(),
        before.projects[0].specifications.len()
    );
    assert!(!fixture.root.join("project/absent").exists());
}

#[test]
fn location_completion_rejects_escape_links_missing_parents_and_replaced_projects() {
    let fixture = Fixture::new();
    // A backslash is refused on every OS (one rule for specification paths, SPEC-008 REQ-048.3).
    for prefix in [
        "/tmp/",
        "../",
        "docs/../../",
        "..",
        "docs/\0",
        ".git/",
        r"docs\tea",
        r"docs\team one\",
    ] {
        assert!(
            matches!(
                fixture.complete(prefix),
                Err(WorkbenchError::InvalidInput(_))
            ),
            "{prefix:?}"
        );
    }
    assert!(fixture.complete("docs/team-link/").is_err());
    assert!(matches!(
        fixture.complete("missing/"),
        Err(WorkbenchError::NotFound(_))
    ));
    let cancellation = Cancellation::new();
    cancellation.cancel();
    assert!(matches!(
        fixture
            .app
            .complete_project_location(&fixture.project_id, "", &cancellation),
        Err(WorkbenchError::Cancelled(_))
    ));
    std::fs::rename(fixture.root.join("project"), fixture.root.join("original")).unwrap();
    std::fs::create_dir(fixture.root.join("project")).unwrap();
    assert!(matches!(
        fixture.complete(""),
        Err(WorkbenchError::Conflict(_))
    ));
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
