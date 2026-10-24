//! Sync facts of a snapshot (upstream, ahead/behind, last fetch, per-branch upstream and tip
//! time) and recent branches from the HEAD reflog, against real repositories and a local bare
//! remote.
use super::*;
use crate::test_support::git::{command, repository, run};
use std::path::PathBuf;

/// A disposable repository registered as a project, with an optional bare remote beside it.
struct Fixture {
    base: PathBuf,
    repo: PathBuf,
    app: Workbench,
    project_id: String,
}

impl Fixture {
    fn new() -> Self {
        let base = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-git-sync-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        let base = crate::platform::canonicalize(&base).unwrap();
        let repo = base.join("subject");
        std::fs::create_dir_all(&repo).unwrap();
        repository(&repo, &[(".specs/a/README.md", "# A\n")]);
        let app = Workbench::new(base.join("state").to_str().unwrap()).unwrap();
        let project_id = app
            .add_project(
                repo.to_str().unwrap(),
                "Subject",
                crate::ProjectTrust::Trusted,
            )
            .unwrap()
            .project_id;
        Self {
            base,
            repo,
            app,
            project_id,
        }
    }

    /// A bare `origin` holding `main`, which the subject tracks.
    fn with_remote(&self) -> PathBuf {
        let remote = self.base.join("remote.git");
        run(
            &self.base,
            &[
                "init",
                "--bare",
                "--initial-branch=main",
                remote.to_str().unwrap(),
            ],
        );
        run(
            &self.repo,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        run(&self.repo, &["push", "--set-upstream", "origin", "main"]);
        remote
    }

    /// Another clone of `remote` that commits and pushes `main` once.
    fn push_from_another_clone(&self, remote: &Path) {
        let other = self.base.join("other");
        run(
            &self.base,
            &["clone", remote.to_str().unwrap(), other.to_str().unwrap()],
        );
        commit(&other, "Elsewhere");
        run(&other, &["push", "origin", "main"]);
    }

    fn snapshot(&self) -> RepositorySnapshot {
        self.app
            .repository_snapshot(&self.project_id, &Cancellation::new())
            .unwrap()
            .unwrap()
    }

    fn recent(&self, limit: usize) -> Result<Vec<RecentBranch>, WorkbenchError> {
        self.app
            .repository_recent_branches(&self.project_id, limit, &Cancellation::new())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn commit(root: &Path, message: &str) {
    run(root, &["commit", "--allow-empty", "-m", message]);
}

fn counts(snapshot: &RepositorySnapshot) -> (u32, u32) {
    (snapshot.ahead, snapshot.behind)
}

fn local(name: &str) -> RecentBranch {
    RecentBranch {
        reference: format!("refs/heads/{name}"),
        name: name.into(),
        remote: false,
    }
}

#[test]
fn ahead_and_behind_follow_the_upstream_as_of_the_last_fetch() {
    let f = Fixture::new();
    let remote = f.with_remote();
    let tracking = f.snapshot();
    assert_eq!(tracking.upstream.as_deref(), Some("origin/main"));
    assert_eq!(counts(&tracking), (0, 0));

    commit(&f.repo, "Local");
    assert_eq!(counts(&f.snapshot()), (1, 0), "ahead only");

    f.push_from_another_clone(&remote);
    assert_eq!(
        counts(&f.snapshot()),
        (1, 0),
        "a push elsewhere counts only after a fetch"
    );
    run(&f.repo, &["fetch", "origin"]);
    assert_eq!(counts(&f.snapshot()), (1, 1), "diverged");

    run(&f.repo, &["reset", "--hard", "HEAD~1"]);
    assert_eq!(counts(&f.snapshot()), (0, 1), "behind only");
}

#[test]
fn last_fetch_is_absent_until_a_fetch_and_reading_never_fetches() {
    let f = Fixture::new();
    let remote = f.with_remote();
    f.push_from_another_clone(&remote);
    let fetch_head = f.repo.join(".git/FETCH_HEAD");
    let never = f.snapshot();
    assert_eq!(never.last_fetch, None);
    assert_eq!(counts(&never), (0, 0));
    f.app
        .repository_recent_branches(&f.project_id, 5, &Cancellation::new())
        .unwrap();
    assert!(!fetch_head.exists(), "reading wrote FETCH_HEAD");

    run(&f.repo, &["fetch", "origin"]);
    let written = std::fs::metadata(&fetch_head).unwrap().modified().unwrap();
    let fetched = f.snapshot();
    assert_eq!(
        fetched.last_fetch,
        Some(
            written
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64
        )
    );
    assert_eq!(counts(&fetched), (0, 1));
    assert_eq!(
        std::fs::metadata(&fetch_head).unwrap().modified().unwrap(),
        written,
        "reading changed FETCH_HEAD"
    );
}

#[test]
fn a_fetch_from_a_linked_worktree_counts_as_the_last_fetch() {
    let f = Fixture::new();
    f.with_remote();
    let linked = f.base.join("linked");
    run(
        &f.repo,
        &["worktree", "add", "-b", "side", linked.to_str().unwrap()],
    );
    run(&linked, &["fetch", "origin"]);
    assert!(!f.repo.join(".git/FETCH_HEAD").exists());
    assert!(f.snapshot().last_fetch.is_some());
}

#[test]
fn no_upstream_detached_and_gone_upstream_count_nothing() {
    let f = Fixture::new();
    let untracked = f.snapshot();
    assert_eq!(untracked.upstream, None);
    assert_eq!(counts(&untracked), (0, 0));
    assert_eq!(untracked.last_fetch, None);

    f.with_remote();
    run(&f.repo, &["switch", "--detach"]);
    let detached = f.snapshot();
    assert_eq!(detached.upstream, None);
    assert_eq!(counts(&detached), (0, 0));

    run(&f.repo, &["switch", "main"]);
    commit(&f.repo, "Local");
    run(&f.repo, &["update-ref", "-d", "refs/remotes/origin/main"]);
    let gone = f.snapshot();
    assert_eq!(
        gone.upstream.as_deref(),
        Some("origin/main"),
        "a configured upstream stays named"
    );
    assert_eq!(counts(&gone), (0, 0));
}

#[test]
fn branches_report_their_upstream_and_tip_commit_time() {
    let f = Fixture::new();
    f.with_remote();
    run(&f.repo, &["switch", "-c", "dated"]);
    let output = command(&f.repo)
        .env("GIT_COMMITTER_DATE", "1700000000 +0000")
        .args(["commit", "--allow-empty", "-m", "Dated"])
        .output()
        .unwrap();
    assert!(output.status.success());
    run(&f.repo, &["switch", "main"]);
    let snapshot = f.snapshot();
    let branch = |reference: &str| {
        snapshot
            .branches
            .iter()
            .find(|branch| branch.reference == reference)
            .unwrap_or_else(|| panic!("{reference} is listed"))
    };
    let dated = branch("refs/heads/dated");
    assert_eq!(dated.committed_at, 1_700_000_000);
    assert_eq!(dated.upstream, None);
    let main = branch("refs/heads/main");
    assert_eq!(main.upstream.as_deref(), Some("origin/main"));
    let tracking = branch("refs/remotes/origin/main");
    assert_eq!(tracking.upstream, None);
    assert_eq!(tracking.committed_at, main.committed_at);
    assert!(main.committed_at > 0);
}

#[test]
fn recent_branches_follow_checkouts_made_outside_the_app() {
    let f = Fixture::new();
    for args in [
        &["switch", "-c", "a"][..],
        &["switch", "-c", "b"],
        &["switch", "a"],
        &["switch", "-c", "c"],
    ] {
        run(&f.repo, args);
    }
    commit(&f.repo, "On c");
    run(&f.repo, &["switch", "main"]);
    assert_eq!(
        f.recent(5).unwrap(),
        vec![local("c"), local("a"), local("b")],
        "newest first, deduplicated, the current branch left out"
    );
    assert_eq!(f.recent(2).unwrap(), vec![local("c"), local("a")]);
}

#[test]
fn recent_branches_drop_deleted_and_detached_checkouts_and_keep_remote_only_names() {
    let f = Fixture::new();
    f.with_remote();
    run(&f.repo, &["switch", "-c", "doomed"]);
    run(&f.repo, &["switch", "main"]);
    run(&f.repo, &["branch", "-D", "doomed"]);
    let head = run(&f.repo, &["rev-parse", "HEAD"]);
    run(&f.repo, &["checkout", &head]);
    run(&f.repo, &["checkout", "HEAD~0"]);
    run(&f.repo, &["switch", "main"]);
    run(&f.repo, &["push", "origin", "main:shared"]);
    run(&f.repo, &["checkout", "origin/shared"]);
    run(&f.repo, &["switch", "-c", "keep"]);
    assert_eq!(
        f.recent(5).unwrap(),
        vec![
            RecentBranch {
                reference: "refs/remotes/origin/shared".into(),
                name: "origin/shared".into(),
                remote: true,
            },
            local("main"),
        ]
    );
}

#[test]
fn recent_branches_refuse_a_zero_limit_and_are_empty_without_history() {
    let f = Fixture::new();
    assert!(matches!(f.recent(0), Err(WorkbenchError::InvalidInput(_))));
    assert_eq!(f.recent(5).unwrap(), Vec::new());

    let unborn = f.base.join("unborn");
    std::fs::create_dir(&unborn).unwrap();
    run(&unborn, &["init", "--initial-branch=main"]);
    let project = f
        .app
        .add_project(
            unborn.to_str().unwrap(),
            "Unborn",
            crate::ProjectTrust::Trusted,
        )
        .unwrap()
        .project_id;
    assert_eq!(
        f.app
            .repository_recent_branches(&project, 5, &Cancellation::new())
            .unwrap(),
        Vec::new()
    );

    let plain = f.base.join("plain");
    std::fs::create_dir(&plain).unwrap();
    let project = f
        .app
        .add_project(
            plain.to_str().unwrap(),
            "Plain",
            crate::ProjectTrust::Trusted,
        )
        .unwrap()
        .project_id;
    assert!(matches!(
        f.app
            .repository_recent_branches(&project, 5, &Cancellation::new()),
        Err(WorkbenchError::Unavailable(_))
    ));
}

#[test]
fn recent_branches_of_a_linked_worktree_follow_its_own_reflog_and_skip_symbolic_refs() {
    let f = Fixture::new();
    f.with_remote();
    run(&f.repo, &["remote", "set-head", "origin", "main"]);
    run(&f.repo, &["branch", "a"]);
    run(&f.repo, &["branch", "b"]);
    let linked = f.base.join("linked");
    run(&f.repo, &["worktree", "add", linked.to_str().unwrap(), "a"]);
    run(&linked, &["switch", "b"]);
    run(&linked, &["checkout", "origin/HEAD"]);
    run(&linked, &["switch", "a"]);
    // A stray file beside the linked worktrees' Git directories is not one of them.
    std::fs::write(
        PathBuf::from(&f.snapshot().common_directory).join("worktrees/stray"),
        "",
    )
    .unwrap();
    let project = f
        .app
        .add_project(
            linked.to_str().unwrap(),
            "Linked",
            crate::ProjectTrust::Trusted,
        )
        .unwrap()
        .project_id;
    assert_eq!(
        f.app
            .repository_recent_branches(&project, 5, &Cancellation::new())
            .unwrap(),
        vec![local("b")]
    );
    assert_eq!(f.recent(5).unwrap(), Vec::new());
    assert_eq!(f.snapshot().last_fetch, None);
}
