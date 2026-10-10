use peer_spec_core::{Cancellation, Workbench, WorkbenchError};
use std::path::PathBuf;

struct Fixture {
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("peer-spec-cancellation-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        Self { root }
    }
    fn path(&self, value: &str) -> PathBuf {
        self.root.join(value)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn active_scan_cancellation_preserves_the_last_published_catalog() {
    let fixture = Fixture::new();
    std::fs::create_dir_all(fixture.path("project/specs/Retained")).unwrap();
    std::fs::write(
        fixture.path("project/specs/Retained/README.md"),
        "# Retained\n",
    )
    .unwrap();
    let workbench = Workbench::new(fixture.path("data").to_str().unwrap()).unwrap();
    let added = workbench
        .add_project(
            fixture.path("project").to_str().unwrap(),
            "Project",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap();
    let retained = added.catalog.projects[0].specifications[0].clone();

    std::fs::remove_file(fixture.path("project/specs/Retained/README.md")).unwrap();
    std::fs::create_dir_all(fixture.path("project/specs/Replacement")).unwrap();
    std::fs::write(
        fixture.path("project/specs/Replacement/README.md"),
        "# Replacement\n",
    )
    .unwrap();
    // The budget reaches the directory enumeration after the refresh has begun.
    let cancellation = Cancellation::after_checkpoints(5);

    assert!(matches!(
        workbench.refresh_project_with_cancellation(&added.project_id, &cancellation),
        Err(WorkbenchError::Cancelled(_))
    ));
    let catalog = workbench.list_catalog().unwrap();
    assert_eq!(catalog.projects[0].specifications.len(), 1);
    assert_eq!(catalog.projects[0].specifications[0].id, retained.id);
    assert!(catalog.projects[0].specifications[0].available);
}
