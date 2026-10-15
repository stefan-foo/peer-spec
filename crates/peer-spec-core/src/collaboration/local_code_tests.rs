//! The host's own code for a shared specification, read from a real repository.
use super::*;
use crate::collaboration::code_context::{host_local_code, local_checkout_state};
use crate::test_support::git::{repository, run};
use crate::{ProjectTrust, Workbench};

struct Fixture {
    root: PathBuf,
    repo: PathBuf,
    app: Workbench,
    project_id: String,
    specification_id: String,
}

impl Fixture {
    /// A trusted project on `main` with one specification, and a `feature/x` branch.
    fn new() -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-local-code-{}", uuid::Uuid::new_v4()));
        let repo = root.join("repo");
        repository(
            &repo,
            &[(".specs/plan/README.md", "# Plan\n"), ("src/lib.rs", "")],
        );
        run(&repo, &["branch", "feature/x"]);
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let added = app
            .add_project(repo.to_str().unwrap(), "Repo", ProjectTrust::Trusted)
            .unwrap();
        let specification_id = added
            .catalog
            .projects
            .iter()
            .find(|project| project.id == added.project_id)
            .unwrap()
            .specifications[0]
            .id
            .clone();
        Self {
            root,
            repo,
            app,
            project_id: added.project_id,
            specification_id,
        }
    }

    fn local_of(&self, specification_id: &str) -> LocalCode {
        let cancellation = Cancellation::new();
        let state = local_checkout_state(&self.app.core, specification_id, &cancellation).unwrap();
        host_local_code(
            &self.app.core,
            specification_id,
            state.as_ref(),
            &cancellation,
        )
        .unwrap()
    }

    fn local(&self) -> LocalCode {
        self.local_of(&self.specification_id)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn the_hosts_checkout_lists_its_worktrees_with_the_projects_opened_in_them() {
    let fixture = Fixture::new();
    let canonical =
        |path: &Path| files::path_string(&platform::canonicalize(path).unwrap()).unwrap();
    let local = fixture.local();
    assert_eq!(
        local.checkout,
        LocalCheckout::Ready {
            project_id: fixture.project_id.clone(),
            project_label: "Repo".into(),
            root: canonical(&fixture.repo),
            agent_running: false,
        }
    );
    assert_eq!(local.worktrees.len(), 1);
    assert!(local.worktrees[0].current);
    assert_eq!(
        local.worktrees[0].project_id.as_deref(),
        Some(fixture.project_id.as_str())
    );
    assert!(!local.has_remote);
    assert!(local.candidates.is_empty());

    // Another worktree is listed, with the project opened in it once there is one.
    let other = fixture.root.join("other worktree");
    run(
        &fixture.repo,
        &["worktree", "add", other.to_str().unwrap(), "feature/x"],
    );
    let on_feature = |local: &LocalCode| {
        local
            .worktrees
            .iter()
            .find(|worktree| worktree.branch.as_deref() == Some("feature/x"))
            .cloned()
            .unwrap()
    };
    let listed = on_feature(&fixture.local());
    assert!(!listed.current);
    assert_eq!(listed.project_id, None);
    let opened = fixture
        .app
        .add_project(other.to_str().unwrap(), "Other", ProjectTrust::Trusted)
        .unwrap()
        .project_id;
    let listed = on_feature(&fixture.local());
    assert_eq!(listed.project_id, Some(opened));
    assert_eq!(listed.project_label.as_deref(), Some("Other"));

    run(
        &fixture.repo,
        &[
            "remote",
            "add",
            "origin",
            "https://example.invalid/repo.git",
        ],
    );
    assert!(fixture.local().has_remote);

    // An untrusted project's checkout is never acted on (D39).
    fixture
        .app
        .set_project_trust(&fixture.project_id, ProjectTrust::Untrusted)
        .unwrap();
    assert_eq!(
        fixture.local(),
        LocalCode::missing(
            CheckoutMissing::Untrusted {
                project_id: fixture.project_id.clone(),
                project_label: "Repo".into(),
            },
            Vec::new()
        )
    );
}

#[test]
fn a_worktree_inside_another_belongs_to_its_own_project() {
    let fixture = Fixture::new();
    // Linked worktrees live under `.claude/worktrees`, inside the main worktree's folder.
    let nested = fixture.repo.join(".claude").join("worktrees").join("x");
    run(
        &fixture.repo,
        &["worktree", "add", nested.to_str().unwrap(), "feature/x"],
    );
    let opened = fixture
        .app
        .add_project(nested.to_str().unwrap(), "Nested", ProjectTrust::Trusted)
        .unwrap()
        .project_id;
    let local = fixture.local();
    let project_of = |branch: &str| {
        local
            .worktrees
            .iter()
            .find(|worktree| worktree.branch.as_deref() == Some(branch))
            .and_then(|worktree| worktree.project_id.clone())
    };
    assert_eq!(project_of("main"), Some(fixture.project_id.clone()));
    assert_eq!(project_of("feature/x"), Some(opened));
}

#[test]
fn an_independent_folder_has_no_checkout() {
    let fixture = Fixture::new();
    let folder = fixture.root.join("independent");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("README.md"), "# Independent\n").unwrap();
    let specification_id = fixture
        .app
        .open_specification(folder.to_str().unwrap())
        .unwrap()
        .id;
    assert_eq!(
        fixture.local_of(&specification_id),
        LocalCode::missing(CheckoutMissing::NotInProject, Vec::new())
    );
}
