//! A limited scan must preserve retained state and keep other configured roots usable.
use peer_spec_core::Workbench;
use std::path::PathBuf;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("peer-spec-limits-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn path(&self, relative: &str) -> PathBuf {
        self.0.join(relative)
    }
    fn write(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn limited_root_preserves_prior_rows_and_other_root_progress_until_a_complete_refresh() {
    let fixture = Fixture::new();
    fixture.write("project/specs/Retained/README.md", "# Retained\n");
    fixture.write("project/.specs/First/README.md", "# First\n");
    let app = Workbench::new(fixture.path("data").to_str().unwrap()).unwrap();
    let added = app
        .add_project(
            fixture.path("project").to_str().unwrap(),
            "Project",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap();
    let retained_id = added.catalog.projects[0]
        .specifications
        .iter()
        .find(|row| row.title == "Retained")
        .unwrap()
        .id
        .clone();
    std::fs::remove_file(fixture.path("project/specs/Retained/README.md")).unwrap();
    // The production 10,000-entry bound is exceeded, without changing test-only limits.
    for index in 0..10_000 {
        std::fs::write(fixture.path(&format!("project/specs/entry-{index}")), []).unwrap();
    }
    fixture.write("project/.specs/Second/README.md", "# Second\n");
    let partial = app.refresh_project(&added.project_id).unwrap();
    let project = &partial.projects[0];
    assert!(
        project
            .warnings
            .iter()
            .any(|warning| warning.contains("10,000") && warning.contains("narrower"))
    );
    assert!(
        project
            .specifications
            .iter()
            .any(|row| row.id == retained_id && row.available)
    );
    assert!(
        project
            .specifications
            .iter()
            .any(|row| row.title == "Second" && row.available)
    );
    drop(app);
    let reopened = Workbench::new(fixture.path("data").to_str().unwrap()).unwrap();
    assert!(
        reopened.list_catalog().unwrap().projects[0]
            .specifications
            .iter()
            .any(|row| row.id == retained_id && row.available)
    );
    for index in 0..10_000 {
        std::fs::remove_file(fixture.path(&format!("project/specs/entry-{index}"))).unwrap();
    }
    let complete = reopened.refresh_project(&added.project_id).unwrap();
    assert!(complete.projects[0].warnings.is_empty());
    assert!(
        complete.projects[0]
            .specifications
            .iter()
            .any(|row| row.id == retained_id && !row.available)
    );
}
