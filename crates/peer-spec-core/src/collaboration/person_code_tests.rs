//! Where the host acts on another person's code, on a real repository and a loopback share.
use super::*;
use crate::collaboration::hosting::{GeneralAccess, ShareOptions};
use crate::collaboration::identity::DeviceIdentity;
use crate::collaboration::pairing::JoinMode;
use crate::test_support::git::{repository, run};
use std::path::{Path, PathBuf};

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
            .join(format!("peer-person-code-{}", uuid::Uuid::new_v4()));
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
        app.set_collaboration_enabled(true).unwrap();
        app.core.shares.use_for_tests(DeviceIdentity::ephemeral());
        Self {
            root,
            repo,
            app,
            project_id: added.project_id,
            specification_id,
        }
    }

    fn share(&self, specification_id: &str) {
        self.app
            .share_specification(
                specification_id,
                ShareOptions {
                    general_access: GeneralAccess::PeopleWithAccess,
                    join_mode: JoinMode::Secured,
                    auto_apply: true,
                    host_label: "Alex".into(),
                    include_existing_discussions: false,
                },
            )
            .unwrap();
    }

    fn checkout(&self, branch: Option<&str>) -> SharedCheckout {
        self.app
            .shared_checkout(&self.specification_id, branch, &Cancellation::new())
            .unwrap()
    }

    fn blocker(&self, branch: Option<&str>) -> Option<SwitchBlocker> {
        match self.checkout(branch) {
            SharedCheckout::Ready { switch_blocker, .. } => switch_blocker,
            other => panic!("not ready: {other:?}"),
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // A test that did not share it has nothing to stop.
        let _ = self.app.stop_sharing(&self.specification_id);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn the_host_acts_on_the_shared_specifications_project_and_says_why_a_switch_would_be_refused() {
    let fixture = Fixture::new();
    // Nothing is read for a specification that is not shared now.
    assert!(matches!(
        fixture.app.shared_checkout(
            &fixture.specification_id,
            Some("feature/x"),
            &Cancellation::new()
        ),
        Err(WorkbenchError::Unavailable(_))
    ));
    fixture.share(&fixture.specification_id);

    assert_eq!(
        fixture.checkout(Some("feature/x")),
        SharedCheckout::Ready {
            project_id: fixture.project_id.clone(),
            has_remote: false,
            switch_blocker: None,
        }
    );
    assert_eq!(fixture.blocker(None), Some(SwitchBlocker::NoBranch));
    assert_eq!(
        fixture.blocker(Some("main")),
        Some(SwitchBlocker::AlreadyOnBranch)
    );

    // A branch another worktree holds is never taken from it.
    let other = fixture.root.join("other worktree");
    run(
        &fixture.repo,
        &["worktree", "add", other.to_str().unwrap(), "feature/x"],
    );
    assert!(matches!(
        fixture.blocker(Some("feature/x")),
        Some(SwitchBlocker::CheckedOutElsewhere { path }) if Path::new(&path).ends_with("other worktree")
    ));

    // Local changes, untracked files included, would travel along.
    std::fs::write(fixture.repo.join("src/new.rs"), "").unwrap();
    assert_eq!(
        fixture.blocker(Some("feature/y")),
        Some(SwitchBlocker::UncommittedChanges)
    );
    std::fs::remove_file(fixture.repo.join("src/new.rs")).unwrap();

    // A remote makes a fetch worth trying.
    run(
        &fixture.repo,
        &[
            "remote",
            "add",
            "origin",
            "https://example.invalid/repo.git",
        ],
    );
    assert!(matches!(
        fixture.checkout(Some("feature/y")),
        SharedCheckout::Ready {
            has_remote: true,
            switch_blocker: None,
            ..
        }
    ));

    // An untrusted project refuses network Git and checkouts (D39), so nothing is offered.
    fixture
        .app
        .set_project_trust(&fixture.project_id, ProjectTrust::Untrusted)
        .unwrap();
    assert_eq!(
        fixture.checkout(Some("feature/x")),
        SharedCheckout::Unavailable {
            reason: CheckoutUnavailable::Untrusted
        }
    );
}

#[test]
fn an_independent_folder_has_no_project_to_act_on() {
    let fixture = Fixture::new();
    let folder = fixture.root.join("independent");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("README.md"), "# Independent\n").unwrap();
    let specification_id = fixture
        .app
        .open_specification(folder.to_str().unwrap())
        .unwrap()
        .id;
    fixture.share(&specification_id);
    assert_eq!(
        fixture
            .app
            .shared_checkout(&specification_id, Some("main"), &Cancellation::new())
            .unwrap(),
        SharedCheckout::Unavailable {
            reason: CheckoutUnavailable::NotInProject
        }
    );
    fixture.app.stop_sharing(&specification_id).unwrap();
}
