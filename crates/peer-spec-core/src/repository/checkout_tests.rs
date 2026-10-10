//! Repository identity and outside-specification changes on real fixture repositories.
use super::*;
use crate::test_support::git::{repository, run};

struct Fixture {
    base: PathBuf,
    repo: PathBuf,
    data: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let base = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-checkout-{}", uuid::Uuid::new_v4()));
        let repo = base.join("repo");
        let data = base.join("data");
        std::fs::create_dir_all(&data).unwrap();
        Self { base, repo, data }
    }

    fn state(&self) -> CheckoutState {
        checkout_state(
            &self.data,
            &self.repo,
            &[self.repo.join(".specs"), self.repo.join("specs")],
            &Cancellation::new(),
        )
        .unwrap()
        .unwrap()
    }

    fn identity(&self) -> Option<String> {
        repository_identity(&self.data, &self.repo, &Cancellation::new())
            .unwrap()
            .map(|(_, identity)| identity)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

#[test]
fn the_identity_is_the_root_commit_and_the_smallest_of_several() {
    let fixture = Fixture::new();
    let first = repository(
        &fixture.repo,
        &[(".specs/plan/README.md", "# Plan\n"), ("src/lib.rs", "")],
    );
    run(&fixture.repo, &["commit", "--allow-empty", "-m", "Second"]);
    assert_eq!(fixture.identity(), Some(first.clone()));

    // An unrelated history merged in adds a second root commit.
    run(&fixture.repo, &["switch", "--orphan", "other"]);
    std::fs::write(fixture.repo.join("other.md"), "other\n").unwrap();
    run(&fixture.repo, &["add", "other.md"]);
    run(&fixture.repo, &["commit", "-m", "Other root"]);
    let other = run(&fixture.repo, &["rev-parse", "HEAD"]);
    run(&fixture.repo, &["switch", "main"]);
    run(
        &fixture.repo,
        &[
            "merge",
            "--allow-unrelated-histories",
            "-m",
            "Merge",
            "other",
        ],
    );
    assert_eq!(fixture.identity(), Some(first.clone().min(other)));

    // Any folder inside the repository names the same identity.
    let (root, identity) = repository_identity(
        &fixture.data,
        &fixture.repo.join(".specs"),
        &Cancellation::new(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(root, crate::platform::canonicalize(&fixture.repo).unwrap());
    assert_eq!(Some(identity), fixture.identity());
}

#[test]
fn no_identity_outside_git_or_before_the_first_commit() {
    let fixture = Fixture::new();
    std::fs::create_dir_all(&fixture.repo).unwrap();
    assert_eq!(fixture.identity(), None);
    assert_eq!(
        checkout_state(&fixture.data, &fixture.repo, &[], &Cancellation::new()).unwrap(),
        None
    );
    run(&fixture.repo, &["init", "--initial-branch=main"]);
    assert_eq!(fixture.identity(), None);
    let state = fixture.state();
    assert_eq!((state.branch.as_deref(), state.head), (Some("main"), None));
}

#[test]
fn only_changes_outside_the_specification_roots_count() {
    let fixture = Fixture::new();
    let head = repository(
        &fixture.repo,
        &[
            (".specs/plan/README.md", "# Plan\n"),
            ("specs/other/README.md", "# Other\n"),
            ("src/lib.rs", "fn main() {}\n"),
        ],
    );
    let clean = fixture.state();
    assert_eq!(clean.branch.as_deref(), Some("main"));
    assert_eq!(clean.head.as_deref(), Some(head.as_str()));
    assert!(!clean.outside_spec_changes);

    // Edits and new files in the specification roots never count.
    std::fs::write(fixture.repo.join(".specs/plan/README.md"), "# Changed\n").unwrap();
    std::fs::create_dir_all(fixture.repo.join(".specs/new")).unwrap();
    std::fs::write(fixture.repo.join(".specs/new/README.md"), "# New\n").unwrap();
    std::fs::write(fixture.repo.join("specs/other/notes.md"), "notes\n").unwrap();
    assert!(!fixture.state().outside_spec_changes);

    // A sibling whose name only starts like a root is outside it.
    std::fs::write(fixture.repo.join(".specs-old.md"), "old\n").unwrap();
    assert!(fixture.state().outside_spec_changes);
    std::fs::remove_file(fixture.repo.join(".specs-old.md")).unwrap();
    assert!(!fixture.state().outside_spec_changes);

    // An untracked file elsewhere counts, and so does an edit to a tracked one.
    std::fs::create_dir_all(fixture.repo.join("src/deep")).unwrap();
    std::fs::write(fixture.repo.join("src/deep/new.rs"), "").unwrap();
    assert!(fixture.state().outside_spec_changes);
    std::fs::remove_dir_all(fixture.repo.join("src/deep")).unwrap();
    std::fs::write(fixture.repo.join("src/lib.rs"), "fn main() { }\n").unwrap();
    assert!(fixture.state().outside_spec_changes);

    // A rename out of a specification root counts by its new path.
    run(&fixture.repo, &["checkout", "--", "src/lib.rs"]);
    run(&fixture.repo, &["mv", "specs/other/README.md", "OTHER.md"]);
    assert!(fixture.state().outside_spec_changes);
}

#[test]
fn a_detached_head_has_no_branch() {
    let fixture = Fixture::new();
    let head = repository(&fixture.repo, &[("README.md", "x\n")]);
    run(&fixture.repo, &["switch", "--detach", "HEAD"]);
    let state = fixture.state();
    assert_eq!(state.branch, None);
    assert_eq!(state.head, Some(head));
}
