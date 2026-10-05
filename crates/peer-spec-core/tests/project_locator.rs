//! Project locator checks exercise identity-preserving reopen through the public workbench.
use peer_spec_core::Workbench;
use std::path::{Path, PathBuf};

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("peer-spec-locator-{}", uuid::Uuid::new_v4()));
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
        std::fs::write(path, bytes).unwrap();
    }

    fn app(&self) -> Workbench {
        Workbench::new(text(&self.path("app-data"))).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).unwrap();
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
fn reopening_a_moved_project_repairs_locators_without_transferring_identity() {
    let fixture = Fixture::new();
    let original_project = fixture.path("project");
    let moved_project = fixture.path("renamed-project");
    let alias = fixture.path("project-alias");
    let original_source = b"# Original\n";
    fixture.write("project/specs/Original/README.md", original_source);

    let app = fixture.app();
    let first = app
        .add_project(
            text(&original_project),
            "Original project",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap();
    let project_id = first.project_id;
    let specification_id = first.catalog.projects[0].specifications[0].id.clone();

    symlink(&original_project, &alias);
    let through_alias = app
        .add_project(
            text(&alias),
            "Alias label",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap();
    let aliased_project = through_alias
        .catalog
        .projects
        .iter()
        .find(|project| project.id == project_id)
        .unwrap();
    assert_eq!(through_alias.project_id, project_id);
    assert_eq!(aliased_project.path, text(&original_project));
    assert_eq!(aliased_project.label, "Original project");

    std::fs::rename(&original_project, &moved_project).unwrap();
    let reopened = app
        .add_project(
            text(&moved_project),
            "Renamed label",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap();
    let moved = reopened
        .catalog
        .projects
        .iter()
        .find(|project| project.id == project_id)
        .unwrap();
    assert_eq!(reopened.project_id, project_id);
    assert_eq!(moved.path, text(&moved_project));
    assert_eq!(moved.label, "Original project");
    assert_eq!(moved.specifications.len(), 1);
    assert_eq!(moved.specifications[0].id, specification_id);
    assert_eq!(
        moved.specifications[0].path,
        text(&fixture.path("renamed-project/specs/Original"))
    );
    assert!(moved.specifications[0].available);
    assert_eq!(
        app.read_document(&specification_id, "README.md")
            .unwrap()
            .source
            .as_bytes(),
        original_source
    );

    let replacement_source = b"# Replacement\n";
    fixture.write("project/specs/Replacement/README.md", replacement_source);
    let replacement = app
        .add_project(
            text(&original_project),
            "Replacement project",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap();
    assert_ne!(replacement.project_id, project_id);
    let original_after_replacement = replacement
        .catalog
        .projects
        .iter()
        .find(|project| project.id == project_id)
        .unwrap();
    let replacement_project = replacement
        .catalog
        .projects
        .iter()
        .find(|project| project.id == replacement.project_id)
        .unwrap();
    assert_eq!(original_after_replacement.path, text(&moved_project));
    assert_eq!(
        original_after_replacement.specifications[0].id,
        specification_id
    );
    assert_ne!(replacement_project.specifications[0].id, specification_id);
    assert_eq!(
        std::fs::read(moved_project.join("specs/Original/README.md")).unwrap(),
        original_source
    );
    assert_eq!(
        std::fs::read(original_project.join("specs/Replacement/README.md")).unwrap(),
        replacement_source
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
