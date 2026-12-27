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

#[test]
fn specification_changes_come_along_only_when_both_commits_agree_on_them() {
    let fixture = Fixture::new();
    let main = repository(
        &fixture.repo,
        &[
            (".specs/plan/README.md", "# Plan\n"),
            (".specs/notes/README.md", "# Notes\n"),
            ("src/lib.rs", ""),
        ],
    );
    run(&fixture.repo, &["switch", "-c", "feature/x"]);
    std::fs::write(fixture.repo.join(".specs/plan/README.md"), "# Plan v2\n").unwrap();
    run(&fixture.repo, &["commit", "-am", "Plan v2"]);
    let feature = run(&fixture.repo, &["rev-parse", "HEAD"]);
    run(&fixture.repo, &["switch", "main"]);
    let carry = |target: &str| {
        switch_carry(
            &fixture.data,
            &fixture.repo,
            &[fixture.repo.join(".specs")],
            target,
            &Cancellation::new(),
        )
    };
    assert_eq!(
        carry(&feature).unwrap().unwrap(),
        SwitchCarry {
            outside_changes: false,
            carried: 0,
            conflicting: Vec::new(),
            outside_conflicting: Vec::new(),
        }
    );

    // A file both commits agree on and a new file come along; one they differ on is in the way.
    std::fs::write(
        fixture.repo.join(".specs/notes/README.md"),
        "# Notes, edited\n",
    )
    .unwrap();
    std::fs::write(
        fixture.repo.join(".specs/plan/README.md"),
        "# Plan, edited\n",
    )
    .unwrap();
    std::fs::create_dir_all(fixture.repo.join(".specs/new")).unwrap();
    std::fs::write(fixture.repo.join(".specs/new/README.md"), "# New\n").unwrap();
    assert!(!fixture.state().outside_spec_changes);
    assert_eq!(
        carry(&feature).unwrap().unwrap(),
        SwitchCarry {
            outside_changes: false,
            carried: 2,
            conflicting: vec![".specs/plan/README.md".into()],
            outside_conflicting: Vec::new(),
        }
    );
    assert_eq!(
        carry(&main).unwrap().unwrap().conflicting,
        Vec::<String>::new()
    );

    // Code changes are reported as outside changes, and a commit the repository lacks is refused.
    std::fs::write(fixture.repo.join("src/lib.rs"), "fn main() {}\n").unwrap();
    assert!(carry(&feature).unwrap().unwrap().outside_changes);
    let missing = carry(&"f".repeat(40));
    assert!(
        matches!(missing, Err(WorkbenchError::Conflict(_))),
        "{missing:?}"
    );
}

#[test]
fn outside_changes_are_in_the_way_only_where_the_commits_differ() {
    let fixture = Fixture::new();
    repository(
        &fixture.repo,
        &[("same.txt", "same\n"), ("moved.txt", "one\n")],
    );
    run(&fixture.repo, &["switch", "-c", "feature/x"]);
    std::fs::write(fixture.repo.join("moved.txt"), "two\n").unwrap();
    std::fs::write(fixture.repo.join("added.txt"), "theirs\n").unwrap();
    run(&fixture.repo, &["add", "."]);
    run(&fixture.repo, &["commit", "-m", "Second"]);
    let feature = run(&fixture.repo, &["rev-parse", "HEAD"]);
    run(&fixture.repo, &["switch", "main"]);
    let carry = || {
        switch_carry(
            &fixture.data,
            &fixture.repo,
            &[fixture.repo.join(".specs")],
            &feature,
            &Cancellation::new(),
        )
        .unwrap()
        .unwrap()
    };

    // An edit both commits agree on, a new file and a linked worktree inside the folder: Git
    // switches, so nothing is in the way.
    std::fs::write(fixture.repo.join("same.txt"), "edited\n").unwrap();
    std::fs::write(fixture.repo.join("[a]*.txt"), "mine\n").unwrap();
    run(
        &fixture.repo,
        &["worktree", "add", "-b", "other", "trees/other"],
    );
    let free = carry();
    assert!(free.outside_changes);
    assert_eq!(free.outside_conflicting, Vec::<String>::new());
    run(&fixture.repo, &["switch", "feature/x"]);
    run(&fixture.repo, &["switch", "main"]);

    // More paths than one command line holds are still all compared.
    for index in 0..400 {
        std::fs::write(
            fixture.repo.join(format!("{index:03}-{}", "x".repeat(60))),
            "",
        )
        .unwrap();
    }
    // An edited file and an untracked one that the other commit has differently are named.
    std::fs::write(fixture.repo.join("moved.txt"), "mine\n").unwrap();
    std::fs::write(fixture.repo.join("added.txt"), "mine\n").unwrap();
    assert_eq!(carry().outside_conflicting, ["added.txt", "moved.txt"]);
    assert_eq!(carry().conflicting, Vec::<String>::new());
}

#[test]
fn the_layout_lists_live_worktrees_and_whether_a_remote_exists() {
    let fixture = Fixture::new();
    repository(&fixture.repo, &[("README.md", "x\n")]);
    let layout = || {
        repository_layout(&fixture.data, &fixture.repo, &Cancellation::new())
            .unwrap()
            .unwrap()
    };
    let first = layout();
    assert_eq!(first.worktrees.len(), 1);
    assert_eq!(first.worktrees[0].branch.as_deref(), Some("main"));
    assert!(!first.has_remote);

    let other = fixture.base.join("other");
    run(
        &fixture.repo,
        &[
            "worktree",
            "add",
            "-b",
            "feature/x",
            other.to_str().unwrap(),
        ],
    );
    run(
        &fixture.repo,
        &[
            "remote",
            "add",
            "origin",
            "https://example.invalid/repo.git",
        ],
    );
    let second = layout();
    assert!(second.has_remote);
    assert_eq!(
        second
            .worktrees
            .iter()
            .map(|worktree| worktree.branch.as_deref())
            .collect::<Vec<_>>(),
        vec![Some("main"), Some("feature/x")]
    );

    // A worktree whose folder is gone is left out.
    std::fs::remove_dir_all(&other).unwrap();
    assert_eq!(layout().worktrees.len(), 1);
}
