//! Local Git inspection and explicit checkout commands. Rust owns subprocesses and file authority;
//! native clients receive snapshots and explicitly choose which worktrees to open in the catalog.
mod changes;
mod checkout;
pub(crate) mod checkpoints;
mod deletion;
mod locks;
mod policy;
mod process;
mod selection;
pub use changes::{
    RepositoryChange, RepositoryChangeDiff, RepositoryChangeHunk, RepositoryChangeKind,
    RepositoryChanges,
};
pub use checkout::SwitchCarry;
pub(crate) use checkout::{
    CheckoutState, HeadPresence, checkout_state, inspect_repository, repository_identity,
    repository_layout,
};
pub use selection::ProjectSpecificationSelection;
#[cfg(test)]
mod hardening_tests;
#[cfg(test)]
mod sync_tests;
#[cfg(test)]
mod tests;

use crate::spec_path::SpecPath;
use crate::{
    AddProjectResult, Cancellation, CatalogSnapshot, ChangeKind, OperationId, OperationProgress,
    Workbench, WorkbenchError, files, platform, project, projects, storage,
};
use policy::{GitAccess, UserOperation};
use process::{Git, RepositoryGit};
use rusqlite::params;
use std::path::{Path, PathBuf};

/// A fresh Git view of one registered project's enclosing worktree. Revision binds mutations to
/// its exact root identity, shared repository identity, HEAD and attached branch; absence means non-Git.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RepositorySnapshot {
    pub root: String,
    pub common_directory: String,
    pub project_relative_path: String,
    pub revision: String,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub has_changes: bool,
    /// The current branch's configured upstream as Git abbreviates it (`origin/feature/x`);
    /// `None` when HEAD is detached or the branch has no upstream configured. It stays named
    /// when its remote-tracking ref is gone (deleted on the remote and pruned).
    pub upstream: Option<String>,
    /// Commits on HEAD that are not on the upstream, as of the last fetch (`git rev-list
    /// --left-right --count HEAD...upstream`). 0 without an upstream, on an unborn HEAD, or when
    /// the upstream's remote-tracking ref is gone.
    pub ahead: u32,
    /// Commits on the upstream that are not on HEAD; 0 in the same cases as `ahead`.
    pub behind: u32,
    /// When this repository last fetched (unix seconds): the newest modification time of
    /// `FETCH_HEAD` in the common directory and in each linked worktree's Git directory, since
    /// Git writes it per worktree while remote-tracking refs are shared. `None` when no
    /// worktree ever fetched.
    pub last_fetch: Option<i64>,
    pub branches: Vec<RepositoryBranch>,
    pub worktrees: Vec<RepositoryWorktree>,
}

/// One exact local or remote ref. A checked-out local branch names the worktree already owning it.
/// A ref whose tip peels to no commit cannot be checked out and is not listed.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RepositoryBranch {
    pub reference: String,
    pub name: String,
    pub remote: bool,
    pub worktree_path: Option<String>,
    /// A local branch's configured upstream as Git abbreviates it, also when its
    /// remote-tracking ref is gone; always `None` for a remote-tracking ref.
    pub upstream: Option<String>,
    /// The committer time of the tip commit (unix seconds); an annotated tag tip is peeled.
    pub committed_at: i64,
}

/// A branch recently checked out in the project's worktree, read from its HEAD reflog by
/// [`Workbench::repository_recent_branches`].
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RecentBranch {
    /// The exact existing ref: `refs/heads/<name>`, or `refs/remotes/<name>` for a
    /// remote-tracking branch that was checked out detached.
    pub reference: String,
    pub name: String,
    pub remote: bool,
}

/// Git's registered worktree, including missing/prunable entries and detached HEADs.
/// Bare entries cannot be opened as source projects. A locked entry remains readable.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RepositoryWorktree {
    pub path: String,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub bare: bool,
    pub locked: bool,
    pub prunable: bool,
}

/// Committed specifications on one branch, previewed before worktree creation. The commit binds
/// the selected relative paths so a moving remote/local ref cannot change the requested checkout.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RepositoryBranchPreview {
    pub reference: String,
    pub head: String,
    pub relative_paths: Vec<String>,
}

/// Where a commit known by its branch name and full commit name can be checked out from in one
/// repository, as read by [`Workbench::repository_commit_source`].
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CommitSource {
    /// The exact ref to check out: among the local branch of that name and each remote's
    /// tracking branch of that name (local first, then remotes in Git's order), the first whose
    /// tip is the commit; when none is and the repository lacks the commit, the first tracking
    /// branch, else the local branch, of that name. `None` when no ref of that name exists, or
    /// when the repository holds the commit but no ref of that name points at it (check the
    /// commit out instead).
    pub reference: Option<String>,
    /// Whether `reference`'s tip is the commit itself.
    pub reference_at_commit: bool,
    /// Whether this repository holds the commit, so it can be checked out by its name.
    pub commit_present: bool,
}

/// What a new worktree checks out.
enum WorktreeSource<'a> {
    /// A branch of the snapshot, whose tip must still be `expected_head`; `detached` checks out a
    /// detached copy of it, and `new_branch` names a new branch at it.
    Branch {
        reference: &'a str,
        expected_head: &'a str,
        detached: bool,
        new_branch: Option<&'a str>,
    },
    /// A commit the repository holds (a full commit name), checked out detached.
    Commit { commit: &'a str },
}

impl Workbench {
    /// Local Git for one operation, with its empty hooks folder under this data directory.
    fn git(&self) -> Result<Git, WorkbenchError> {
        Git::open(self.core.directory())
    }

    /// Publishes a Git progress sample of the registered `operation` (DR-18).
    fn publish_progress(&self, operation: &OperationId, progress: OperationProgress) {
        self.core
            .changes()
            .publish(ChangeKind::OperationProgressed {
                operation_id: operation.as_str().into(),
                progress,
            });
    }

    /// Reads only the enclosing repository's Git metadata and status. Never opens other worktrees,
    /// fetches, runs hooks or the repository's own drivers, or starts agents; non-Git projects
    /// return None.
    pub fn repository_snapshot(
        &self,
        project_id: &str,
        cancellation: &Cancellation,
    ) -> Result<Option<RepositorySnapshot>, WorkbenchError> {
        let row = project(&self.core.catalog(), project_id)?;
        let identity = storage::project_identity(&*self.core.reads()?, project_id)?;
        let path = Path::new(&row.path);
        files::open_root(path, Some(&identity))?;
        let Some((project_path, root)) = locate_checkout(path)? else {
            return Ok(None);
        };
        inspect_root(&self.git()?, &project_path, &root, cancellation).map(Some)
    }

    /// At most `limit` branches recently checked out in the project's worktree, newest first,
    /// from its HEAD reflog (`git reflog show --format=%gs -n 200 HEAD`), so a switch made
    /// outside PeerSpec counts (D11). Each `checkout: moving from A to B` entry contributes B
    /// and then A. A name counts once, when it is a valid branch name naming an existing local
    /// branch (`refs/heads/<name>`) or, failing that, an existing remote-tracking branch
    /// (`refs/remotes/<name>`, a detached checkout of it); the current branch, commit ids,
    /// revision expressions and deleted branches are left out. An unborn HEAD or an empty
    /// reflog gives an empty list. Reads only (no fetch, ref change or hook); `InvalidInput`
    /// when `limit` is 0, `Unavailable` outside Git, as the other repository reads.
    pub fn repository_recent_branches(
        &self,
        project_id: &str,
        limit: usize,
        cancellation: &Cancellation,
    ) -> Result<Vec<RecentBranch>, WorkbenchError> {
        if limit == 0 {
            return Err(WorkbenchError::InvalidInput(
                "Ask for at least one recent branch.".into(),
            ));
        }
        let row = project(&self.core.catalog(), project_id)?;
        let identity = storage::project_identity(&*self.core.reads()?, project_id)?;
        files::open_root(Path::new(&row.path), Some(&identity))?;
        let (project_path, _) = files::canonical_directory(Path::new(&row.path))?;
        let root = enclosing_root(&project_path)?.ok_or_else(non_git)?;
        let git = self.git()?;
        let repository = git.at(&root, GitAccess::Inspection, cancellation)?;
        if repository
            .optional_text(&["rev-parse", "--verify", "--quiet", "HEAD"], cancellation)?
            .is_none()
        {
            return Ok(Vec::new());
        }
        let reflog = repository.text(
            &["reflog", "show", "--format=%gs", "-n", "200", "HEAD"],
            cancellation,
        )?;
        // `%(HEAD)` marks the branch checked out in this worktree, so no separate symbolic-ref.
        // Symbolic refs (`origin/HEAD`) are skipped, as the snapshot's branch list skips them.
        let refs = repository.text(
            &[
                "for-each-ref",
                "--format=%(HEAD)%(refname)%00%(symref)",
                "refs/heads",
                "refs/remotes",
            ],
            cancellation,
        )?;
        let mut current = None;
        let mut existing = std::collections::HashSet::new();
        for line in refs.lines().filter(|line| !line.is_empty()) {
            let (marker, reference, symbolic) = line
                .split_at_checked(1)
                .and_then(|(marker, rest)| {
                    rest.split_once('\0')
                        .map(|(reference, symbolic)| (marker, reference, symbolic))
                })
                .ok_or_else(|| {
                    WorkbenchError::InvalidEncoding("Git returned an invalid branch record.".into())
                })?;
            if !symbolic.is_empty() {
                continue;
            }
            if marker == "*" {
                current = reference.strip_prefix("refs/heads/");
            }
            existing.insert(reference);
        }
        let mut recent: Vec<RecentBranch> = Vec::new();
        for name in checked_out_names(&reflog) {
            if recent.len() == limit {
                break;
            }
            if current == Some(name)
                || !branch_name(name)
                || crate::collaboration::protocol::presence::is_commit(name)
                || recent.iter().any(|branch| branch.name == name)
            {
                continue;
            }
            let Some((reference, remote)) = [
                (format!("refs/heads/{name}"), false),
                (format!("refs/remotes/{name}"), true),
            ]
            .into_iter()
            .find(|(reference, _)| existing.contains(reference.as_str())) else {
                continue;
            };
            recent.push(RecentBranch {
                reference,
                name: name.into(),
                remote,
            });
        }
        Ok(recent)
    }

    /// Lists immediate specification directories under this project's configured roots at a
    /// committed branch. Reads Git objects only; it does not check out files or enumerate siblings.
    pub fn repository_branch_preview(
        &self,
        project_id: &str,
        reference: &str,
        cancellation: &Cancellation,
    ) -> Result<RepositoryBranchPreview, WorkbenchError> {
        let row = project(&self.core.catalog(), project_id)?;
        let snapshot = self
            .repository_snapshot(project_id, cancellation)?
            .ok_or_else(non_git)?;
        require_branch(&snapshot, reference)?;
        let git = self.git()?;
        let repository = git.at(
            Path::new(&snapshot.root),
            GitAccess::Inspection,
            cancellation,
        )?;
        let head = repository.text(
            &["rev-parse", "--verify", &format!("{reference}^{{commit}}")],
            cancellation,
        )?;
        let relative_paths =
            branch_specifications(&repository, &snapshot, &row.roots, &head, cancellation)?;
        Ok(RepositoryBranchPreview {
            reference: reference.into(),
            head,
            relative_paths,
        })
    }

    /// What switching (or fast-forwarding) the project's checkout to the commit `commit` (a full
    /// commit name the repository holds) would do with its uncommitted work: see [`SwitchCarry`].
    /// The specification roots are those of every opened project in the checkout. Passive
    /// inspection, no network; `Conflict` when the repository lacks the commit, `Unavailable`
    /// outside Git. Advisory: Git's own protection of local changes applies again when the
    /// command runs.
    pub fn repository_switch_carry(
        &self,
        project_id: &str,
        commit: &str,
        cancellation: &Cancellation,
    ) -> Result<SwitchCarry, WorkbenchError> {
        let row = project(&self.core.catalog(), project_id)?;
        let identity = storage::project_identity(&*self.core.reads()?, project_id)?;
        files::open_root(Path::new(&row.path), Some(&identity))?;
        let snapshot = self
            .repository_snapshot(project_id, cancellation)?
            .ok_or_else(non_git)?;
        let roots = checkout_specification_roots(&self.core.catalog(), Path::new(&snapshot.root));
        checkout::switch_carry(
            self.core.directory(),
            Path::new(&snapshot.root),
            &roots,
            commit,
            cancellation,
        )?
        .ok_or_else(non_git)
    }

    /// Whether an agent turn is reserved or running for a specification inside the checkout at
    /// `root`, which a switch or fast-forward there would refuse (read without Git).
    pub(crate) fn agent_working_in_checkout(&self, root: &Path) -> Result<bool, WorkbenchError> {
        let catalog = self.core.catalog();
        let specifications: Vec<String> = catalog
            .projects
            .iter()
            .flat_map(|project| &project.specifications)
            .chain(&catalog.standalone_specs)
            .filter(|specification| Path::new(&specification.path).starts_with(root))
            .map(|specification| specification.id.clone())
            .collect();
        self.agent_active_for_specifications(&specifications, &*self.core.reads()?)
    }

    /// Where the commit `commit` (a full commit name), last seen checked out on a branch named
    /// `branch` (`None`: detached), can be checked out from in the project's repository: see
    /// [`CommitSource`]. Reads refs and objects only; never fetches. A branch name that is not a
    /// valid local branch name has no refs. `InvalidInput` unless `commit` is a full commit name
    /// (an abbreviation or a ref name is refused); `Unavailable` outside Git.
    pub fn repository_commit_source(
        &self,
        project_id: &str,
        branch: Option<&str>,
        commit: &str,
        cancellation: &Cancellation,
    ) -> Result<CommitSource, WorkbenchError> {
        let snapshot = self
            .repository_snapshot(project_id, cancellation)?
            .ok_or_else(non_git)?;
        let git = self.git()?;
        let repository = git.at(
            Path::new(&snapshot.root),
            GitAccess::Inspection,
            cancellation,
        )?;
        let commit_present = resolve_commit(&repository, commit, cancellation)?;
        let mut candidates = Vec::new();
        if let Some(branch) = branch.filter(|name| branch_name(name)) {
            candidates.push(format!("refs/heads/{branch}"));
            for remote in remotes(&repository, cancellation)? {
                candidates.push(format!("refs/remotes/{remote}/{branch}"));
            }
        }
        let tips = ref_tips(&repository, &candidates, cancellation)?;
        let existing = || {
            candidates
                .iter()
                .filter_map(|reference| tips.get(reference).map(|tip| (reference, tip)))
        };
        let at_commit = existing().find(|(_, tip)| tip.as_str() == commit);
        let reference = match at_commit {
            Some((reference, _)) => Some(reference.clone()),
            None if commit_present => None,
            None => existing()
                .map(|(reference, _)| reference)
                .find(|reference| reference.starts_with("refs/remotes/"))
                .or_else(|| existing().map(|(reference, _)| reference).next())
                .cloned(),
        };
        Ok(CommitSource {
            reference_at_commit: at_commit.is_some(),
            reference,
            commit_present,
        })
    }

    /// Explicitly fetches each configured remote without checking out or changing source.
    /// Authentication uses Git's normal credential helpers, askpass and SSH configuration (D33);
    /// interactive terminal prompts are disabled. Every remote is attempted and the first failure
    /// is returned, except that an interrupted fetch stops at once. An untrusted project refuses
    /// it with `ProjectNotTrusted` before any Git process starts (D39), as do switch and worktree
    /// creation.
    ///
    /// Fetch has no fixed time limit (R-10): it runs until Git finishes or `cancellation` stops
    /// it, gracefully first. Git's progress is published as `OperationProgressed` notices for
    /// `operation`, the identifier the command is registered under. A stopped fetch is
    /// `GitFailed` with kind `Interrupted`, naming the fetch and any lock files Git left.
    pub fn fetch_repository_branches(
        &self,
        project_id: &str,
        operation: &OperationId,
        cancellation: &Cancellation,
    ) -> Result<RepositorySnapshot, WorkbenchError> {
        projects::require_trusted_project(&*self.core.reads()?, project_id)?;
        let snapshot = self
            .repository_snapshot(project_id, cancellation)?
            .ok_or_else(non_git)?;
        let git = self.git()?;
        let root = Path::new(&snapshot.root);
        let remotes = remotes(
            &git.at(root, GitAccess::Inspection, cancellation)?,
            cancellation,
        )?;
        let repository = git.at(
            root,
            GitAccess::UserCommand(UserOperation::Fetch),
            cancellation,
        )?;
        let mut first_failure = None;
        for remote in &remotes {
            cancellation.check()?;
            match repository.run_reporting(
                &policy::fetch_arguments(remote)?,
                &mut |progress| self.publish_progress(operation, progress),
                cancellation,
            ) {
                Ok(_) => {}
                Err(
                    error @ WorkbenchError::GitFailed {
                        kind: crate::GitFailureKind::Interrupted,
                        ..
                    },
                ) => return Err(error),
                Err(error) => {
                    first_failure.get_or_insert(error);
                }
            }
        }
        if let Some(error) = first_failure {
            return Err(error);
        }
        self.repository_snapshot(project_id, &Cancellation::new())?
            .ok_or_else(non_git)
    }

    /// Switches an existing ref or creates a named branch from it, with Git's normal protection
    /// for local changes. Never forces, stashes, resets or steals a branch from another worktree.
    /// Native callers first flush/freeze affected drafts.
    ///
    /// Git runs without the writer. Admission is one short transaction that rechecks durable
    /// source, agent and creation reservations and then reserves the checkout root; while the
    /// reservation is held, new source, agent, creation and checkout admissions for paths under
    /// the root are refused. The reservation is released after Git finishes, including on error.
    ///
    /// Like fetch, the switch has no fixed time limit, publishes Git's progress for `operation`
    /// and reports a stop as `Interrupted` with any leftover lock files.
    #[allow(clippy::too_many_arguments)]
    pub fn switch_repository_branch(
        &self,
        project_id: &str,
        expected_generation: u64,
        expected_revision: &str,
        reference: &str,
        new_branch: Option<&str>,
        operation: &OperationId,
        cancellation: &Cancellation,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let row = project(&self.core.catalog(), project_id)?;
        let identity = {
            let reads = self.core.reads()?;
            projects::require_trusted_project(&reads, project_id)?;
            storage::project_identity(&reads, project_id)?
        };
        files::open_root(Path::new(&row.path), Some(&identity))?;
        let git = self.git()?;
        let snapshot =
            require_snapshot(&git, Path::new(&row.path), expected_revision, cancellation)?;
        let branch = require_branch(&snapshot, reference)?;
        let inspection = git.at(
            Path::new(&snapshot.root),
            GitAccess::Inspection,
            cancellation,
        )?;
        let mut args = vec![
            "switch".to_owned(),
            "--no-overwrite-ignore".into(),
            "--progress".into(),
        ];
        if let Some(name) = new_branch {
            validate_branch(&inspection, name, cancellation)?;
            args.extend(["--no-track".into(), "-c".into(), name.into()]);
        } else if branch.remote {
            let name = remote_local_name(branch)?;
            validate_branch(&inspection, name, cancellation)?;
            args.extend(["--track".into(), "-c".into(), name.into()]);
        }
        args.extend([
            "--".into(),
            if new_branch.is_none() && !branch.remote {
                branch.name.clone()
            } else {
                reference.into()
            },
        ]);
        self.run_in_checkout(
            project_id,
            expected_generation,
            &snapshot,
            &args,
            UserOperation::Switch,
            operation,
            cancellation,
        )
    }

    /// Moves the checkout's current branch forward to the commit `commit` (a full commit name
    /// the repository holds), as `git merge --ff-only` does: never a merge commit, a reset or a
    /// stash. Uncommitted work has Git's normal protection: a file that is the same in both
    /// commits comes along, and anything else makes Git refuse. `Conflict` when the checkout is
    /// detached or its branch has commits that `commit` does not contain (only another worktree
    /// can reach it then). Admission, reservation, progress, cancellation and the refreshed
    /// catalog are as for [`Self::switch_repository_branch`].
    pub fn fast_forward_repository_branch(
        &self,
        project_id: &str,
        expected_generation: u64,
        expected_revision: &str,
        commit: &str,
        operation: &OperationId,
        cancellation: &Cancellation,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let row = project(&self.core.catalog(), project_id)?;
        let identity = {
            let reads = self.core.reads()?;
            projects::require_trusted_project(&reads, project_id)?;
            storage::project_identity(&reads, project_id)?
        };
        files::open_root(Path::new(&row.path), Some(&identity))?;
        let git = self.git()?;
        let snapshot =
            require_snapshot(&git, Path::new(&row.path), expected_revision, cancellation)?;
        let (Some(branch), Some(head)) = (&snapshot.branch, &snapshot.head) else {
            return Err(WorkbenchError::Conflict(
                "Your checkout isn't on a branch, so there is nothing to move forward.".into(),
            ));
        };
        let inspection = git.at(
            Path::new(&snapshot.root),
            GitAccess::Inspection,
            cancellation,
        )?;
        require_commit(&inspection, commit, cancellation)?;
        if !checkout::is_ancestor(&inspection, head, commit, cancellation)? {
            return Err(WorkbenchError::Conflict(format!(
                "Your {branch} has commits that their version doesn't have, so it can't simply move to their commit. Open their version in a new worktree instead."
            )));
        }
        let args = vec![
            "merge".to_owned(),
            "--ff-only".into(),
            "--progress".into(),
            commit.into(),
        ];
        self.run_in_checkout(
            project_id,
            expected_generation,
            &snapshot,
            &args,
            UserOperation::FastForward,
            operation,
            cancellation,
        )
    }

    /// Runs the user command `args` (`kind`) that changes the files of the checkout of
    /// `snapshot` in place (a switch or a fast-forward), then refreshes every project inside it.
    ///
    /// Git runs without the writer. Admission is one short transaction that rechecks durable
    /// source, agent and creation reservations and then reserves the checkout root; while the
    /// reservation is held, new source, agent, creation and checkout admissions for paths under
    /// the root are refused. The reservation is released after Git finishes, including on error.
    #[allow(clippy::too_many_arguments)]
    fn run_in_checkout(
        &self,
        project_id: &str,
        expected_generation: u64,
        snapshot: &RepositorySnapshot,
        args: &[String],
        kind: UserOperation,
        operation: &OperationId,
        cancellation: &Cancellation,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let git = self.git()?;
        let root = PathBuf::from(&snapshot.root);
        let (affected, reservation) = self.before_automatic_runs(|| {
            let mut state = self.writer()?;
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            projects::require_generation(&state.store, project_id, expected_generation)?;
            state.checkouts.require_unreserved(&root)?;
            let retained = state.store.retained_catalog()?;
            let affected = retained
                .projects
                .iter()
                .filter(|p| Path::new(&p.path).starts_with(&root))
                .map(|p| p.id.clone())
                .collect::<Vec<_>>();
            let specifications = retained
                .projects
                .iter()
                .flat_map(|p| &p.specifications)
                .chain(&retained.standalone_specs)
                .filter(|s| Path::new(&s.path).starts_with(&root))
                .map(|s| s.id.clone())
                .collect::<Vec<_>>();
            self.require_no_agent_for_specifications(&specifications, &state.store)?;
            for id in &specifications {
                crate::review::require_no_reservation(&state.store.connection, id)?;
                // An in-place turn's folder changes only through its turn or beside it.
                self.core.in_place_turns().require_free(id)?;
            }
            for id in &affected {
                crate::creation::require_no_creation_in_progress(&state.store, id)?;
            }
            self.require_no_automatic_run(&transaction, |run| {
                run.works_for(&specifications, &affected)
            })?;
            cancellation.check()?;
            // Advance all overlapping project generations even after a refused/partial checkout.
            // Filesystem changes cannot be rolled back by a SQLite transaction.
            for p in retained
                .projects
                .iter()
                .filter(|p| affected.contains(&p.id))
            {
                transaction.execute(
                    "UPDATE projects SET catalog_generation=?1 WHERE id=?2",
                    params![projects::next_generation(p.catalog_generation)?, p.id],
                )?;
            }
            transaction.commit()?;
            state
                .creation_previews
                .retain(|_, p| !affected.contains(&p.project_id));
            state.publish_catalog()?;
            // Still under the same writer section, so the root checked above is free.
            Ok((affected, state.reserve_checkout(&root)?))
        })?;
        // Scans under the root can no longer publish; stop them instead of letting them fail late.
        self.core.operations().cancel_scans_under(&root);
        #[cfg(test)]
        DURING_CHECKOUT.with(|hook| {
            if let Some(hook) = hook.borrow_mut().take() {
                hook();
            }
        });
        let result = git
            .at(&root, GitAccess::UserCommand(kind), cancellation)
            .and_then(|repository| {
                repository.run_reporting(
                    args,
                    &mut |progress| self.publish_progress(operation, progress),
                    cancellation,
                )
            });
        reservation.release(&mut self.writer()?);
        result?;
        let mut catalog = self.list_catalog()?;
        for id in affected {
            if catalog.projects.iter().any(|p| p.id == id) {
                catalog = self.refresh_project(&id).map_err(|e| WorkbenchError::RecoveryRequired(
                    format!("Git changed the checkout, but specification discovery failed. Refresh the project. {e}")))?;
            }
        }
        self.refresh_standalone_specifications(&Cancellation::new())
    }

    /// Explicitly opens one Git-listed worktree as a separate project, preserving existing catalog
    /// identity and settings on reopen. A subdirectory project maps to that same relative path.
    pub fn open_repository_worktree(
        &self,
        project_id: &str,
        path: &str,
        cancellation: &Cancellation,
    ) -> Result<AddProjectResult, WorkbenchError> {
        let source = project(&self.core.catalog(), project_id)?;
        let snapshot = self
            .repository_snapshot(project_id, cancellation)?
            .ok_or_else(non_git)?;
        let tree = registered_worktree(&snapshot.worktrees, path)?
            .filter(|w| !w.bare)
            .ok_or_else(|| {
                WorkbenchError::Conflict(
                    "This worktree is no longer registered. Refresh the repository.".into(),
                )
            })?;
        let destination = project_location(Path::new(&tree.path), &snapshot.project_relative_path)?;
        let target = inspect_checkout(&self.git()?, &destination, cancellation)?;
        // Git reports the worktree as it recorded it; the folder is the same when its identity is.
        if target.common_directory != snapshot.common_directory
            || files::canonical_directory(Path::new(&target.root))?.1
                != files::canonical_directory(Path::new(&tree.path))?.1
        {
            return Err(WorkbenchError::Conflict(
                "The selected folder no longer belongs to this repository.".into(),
            ));
        }
        self.register_repository_worktree(&source, &destination, tree, cancellation)
    }

    /// Checks out a chosen ref and opens its project. With no destination, allocates a unique
    /// folder under the application data directory’s worktrees folder; explicit paths must not exist. Detached is explicit, for inspecting a branch already checked out elsewhere.
    /// No worktree is removed on failure: errors retain its path for inspection/reopening.
    /// Git runs without the writer while the new checkout path is reserved. It has no fixed time
    /// limit and stops only when `cancellation` stops it; `git worktree add` reports no progress.
    pub fn create_repository_worktree(
        &self,
        project_id: &str,
        expected_generation: u64,
        expected_revision: &str,
        reference: &str,
        expected_branch_head: &str,
        relative_paths: Option<Vec<String>>,
        destination: Option<&str>,
        new_branch: Option<&str>,
        detached: bool,
        cancellation: &Cancellation,
    ) -> Result<AddProjectResult, WorkbenchError> {
        self.create_worktree(
            project_id,
            expected_generation,
            expected_revision,
            WorktreeSource::Branch {
                reference,
                expected_head: expected_branch_head,
                detached,
                new_branch,
            },
            relative_paths,
            destination,
            cancellation,
        )
    }

    /// [`Self::create_repository_worktree`] for a commit the repository holds (a full commit
    /// name), as another person's detached HEAD gives it: a detached checkout in a folder this
    /// application allocates, showing every specification. `Conflict` when the repository lacks
    /// the commit.
    pub fn create_commit_worktree(
        &self,
        project_id: &str,
        expected_generation: u64,
        expected_revision: &str,
        commit: &str,
        cancellation: &Cancellation,
    ) -> Result<AddProjectResult, WorkbenchError> {
        self.create_worktree(
            project_id,
            expected_generation,
            expected_revision,
            WorktreeSource::Commit { commit },
            None,
            None,
            cancellation,
        )
    }

    /// The worktree creation both public commands share; see [`Self::create_repository_worktree`].
    #[allow(clippy::too_many_arguments)]
    fn create_worktree(
        &self,
        project_id: &str,
        expected_generation: u64,
        expected_revision: &str,
        worktree_source: WorktreeSource<'_>,
        relative_paths: Option<Vec<String>>,
        destination: Option<&str>,
        cancellation: &Cancellation,
    ) -> Result<AddProjectResult, WorkbenchError> {
        let source = project(&self.core.catalog(), project_id)?;
        let identity = {
            let reads = self.core.reads()?;
            projects::require_trusted_project(&reads, project_id)?;
            storage::project_identity(&reads, project_id)?
        };
        files::open_root(Path::new(&source.path), Some(&identity))?;
        let git = self.git()?;
        let snapshot = require_snapshot(
            &git,
            Path::new(&source.path),
            expected_revision,
            cancellation,
        )?;
        let inspection = git.at(
            Path::new(&snapshot.root),
            GitAccess::Inspection,
            cancellation,
        )?;
        let branch_head = match worktree_source {
            WorktreeSource::Branch {
                reference,
                expected_head,
                ..
            } => {
                require_branch(&snapshot, reference)?;
                let head = inspection.text(
                    &["rev-parse", "--verify", &format!("{reference}^{{commit}}")],
                    cancellation,
                )?;
                if head != expected_head {
                    return Err(WorkbenchError::Conflict("The selected branch changed after its specification preview. Refresh the preview before creating a worktree.".into()));
                }
                head
            }
            WorktreeSource::Commit { commit } => {
                require_commit(&inspection, commit, cancellation)?;
                commit.to_owned()
            }
        };
        if let Some(paths) = &relative_paths {
            selection::validate(project_id, paths)?;
            let available = branch_specifications(
                &inspection,
                &snapshot,
                &source.roots,
                &branch_head,
                cancellation,
            )?;
            if paths.iter().any(|p| !available.contains(p)) {
                return Err(WorkbenchError::Conflict(
                    "A selected specification is not in the branch preview. Refresh the preview."
                        .into(),
                ));
            }
        }
        cancellation.check()?;
        let managed_destination;
        let path = if let Some(destination) = destination {
            Path::new(destination)
        } else {
            let directory = platform::canonicalize(self.core.directory())?;
            let worktrees = directory.join("worktrees");
            std::fs::create_dir_all(&worktrees)?;
            let worktrees = platform::canonicalize(&worktrees)?;
            if worktrees != directory.join("worktrees") {
                return Err(WorkbenchError::Conflict(
                    "The managed worktree folder must remain inside PeerSpec's data directory."
                        .into(),
                ));
            }
            let name = Path::new(&snapshot.root).file_name().ok_or_else(|| {
                WorkbenchError::InvalidInput("The repository root has no folder name.".into())
            })?;
            let mut folder = name.to_os_string();
            folder.push(format!("-{}", uuid::Uuid::new_v4()));
            managed_destination = worktrees.join(folder);
            &managed_destination
        };
        if !path.is_absolute() || path.file_name().is_none() {
            return Err(WorkbenchError::InvalidInput(
                "Choose an absolute destination for the new worktree.".into(),
            ));
        }
        let (parent, _) = files::canonical_directory(path.parent().ok_or_else(|| {
            WorkbenchError::InvalidInput(
                "Choose a destination with an existing parent folder.".into(),
            )
        })?)?;
        let target = parent.join(
            path.file_name()
                .ok_or_else(|| WorkbenchError::InvalidInput("Choose a folder name.".into()))?,
        );
        match std::fs::symlink_metadata(&target) {
            Ok(_) => {
                return Err(WorkbenchError::Conflict(
                    "The destination already exists. Choose a new folder.".into(),
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let mut overlapping = false;
        for worktree in &snapshot.worktrees {
            let location = worktree_location(&worktree.path)?;
            overlapping |= target.starts_with(&location) || location.starts_with(&target);
        }
        if overlapping {
            return Err(WorkbenchError::InvalidInput(
                "Choose a destination outside the repository's existing worktrees.".into(),
            ));
        }
        let target_text = files::path_string(&target)?;
        let mut args = vec!["worktree".into(), "add".into()];
        let checked_out = match worktree_source {
            WorktreeSource::Branch {
                reference,
                detached,
                new_branch,
                ..
            } => {
                let branch = require_branch(&snapshot, reference)?;
                if detached {
                    if new_branch.is_some() {
                        return Err(WorkbenchError::InvalidInput(
                            "A detached copy cannot also create a branch.".into(),
                        ));
                    }
                    args.push("--detach".into());
                } else if let Some(name) = new_branch {
                    validate_branch(&inspection, name, cancellation)?;
                    args.extend(["--no-track".into(), "-b".into(), name.into()]);
                } else if branch.remote {
                    let name = remote_local_name(branch)?;
                    validate_branch(&inspection, name, cancellation)?;
                    args.extend(["--track".into(), "-b".into(), name.into()]);
                }
                if new_branch.is_none() && !branch.remote && !detached {
                    branch.name.clone()
                } else {
                    reference.into()
                }
            }
            WorktreeSource::Commit { commit } => {
                args.push("--detach".into());
                commit.into()
            }
        };
        args.extend(["--".into(), target_text.clone(), checked_out]);
        let reservation = {
            let state = self.writer()?;
            projects::require_generation(&state.store, project_id, expected_generation)?;
            state.reserve_checkout(&target)?
        };
        let result = git
            .at(
                Path::new(&snapshot.root),
                GitAccess::UserCommand(UserOperation::WorktreeCreation),
                cancellation,
            )
            .and_then(|repository| repository.run(&args, cancellation));
        reservation.release(&mut self.writer()?);
        result.map_err(|e|
            WorkbenchError::RecoveryRequired(format!("Could not finish checkout at {target_text}. Inspect that folder and refresh worktrees before retrying. {e}")))?;
        let opened = self.open_repository_worktree(project_id, &target_text, &Cancellation::new())
            .map_err(|e| WorkbenchError::RecoveryRequired(format!(
                "The worktree was created at {} but could not be opened. Open it again after resolving this error. {e}", target.display())))?;
        self.save_project_specification_selection(&opened.project_id, relative_paths).map_err(|e|
            WorkbenchError::RecoveryRequired(format!("The worktree is open at {}, but its sidebar selection could not be saved. Choose its visible specifications again. {e}", target.display())))?;
        Ok(opened)
    }

    fn register_repository_worktree(
        &self,
        source: &crate::ProjectRow,
        destination: &Path,
        tree: &RepositoryWorktree,
        cancellation: &Cancellation,
    ) -> Result<AddProjectResult, WorkbenchError> {
        cancellation.check()?;
        let (canonical, identity) = files::canonical_directory(destination)?;
        let suffix = tree
            .branch
            .as_deref()
            .or_else(|| Path::new(&tree.path).file_name().and_then(|n| n.to_str()))
            .ok_or_else(|| {
                WorkbenchError::InvalidEncoding("The worktree has no displayable name.".into())
            })?;
        let id = {
            let mut state = self.writer()?;
            let transaction = state.store.connection.unchecked_transaction()?;
            let existing: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM projects WHERE identity=?)",
                [&identity],
                |r| r.get(0),
            )?;
            let id = projects::register_project(
                &state.store,
                &canonical,
                &identity,
                &format!("{} · {suffix}", source.label),
                source.trust,
            )?;
            if !existing {
                transaction.execute(
                    "UPDATE projects SET roots=?1 WHERE id=?2",
                    params![serde_json::to_string(&source.roots)?, id],
                )?;
            }
            transaction.commit()?;
            state.publish_catalog()?;
            id
        };
        Ok(AddProjectResult {
            catalog: self.scan_project(
                crate::operations::ScanKind::UserMutation,
                &id,
                cancellation,
            )?,
            project_id: id,
        })
    }
}

// Runs once on the switching thread while its checkout reservation is held (tests only).
#[cfg(test)]
thread_local! {
    pub(crate) static DURING_CHECKOUT: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

fn branch_specifications(
    repository: &RepositoryGit,
    snapshot: &RepositorySnapshot,
    roots: &[String],
    head: &str,
    cancellation: &Cancellation,
) -> Result<Vec<String>, WorkbenchError> {
    let mut paths = std::collections::BTreeSet::new();
    for root in roots {
        let root = SpecPath::parse(root)?;
        // Git paths are `/`-separated on every OS, so the pathspec is a specification path too.
        let prefix = if snapshot.project_relative_path.is_empty() {
            root.clone()
        } else {
            SpecPath::parse(&snapshot.project_relative_path)?.join_path(&root)
        };
        let bytes = repository.run(
            &[
                "--literal-pathspecs".into(),
                "ls-tree".into(),
                "-r".into(),
                "-z".into(),
                "--full-tree".into(),
                head.into(),
                "--".into(),
                format!("{prefix}/"),
            ],
            cancellation,
        )?;
        let text = std::str::from_utf8(&bytes).map_err(|_| {
            WorkbenchError::InvalidEncoding("Git specification paths are not UTF-8.".into())
        })?;
        for (index, entry) in text.split('\0').filter(|s| !s.is_empty()).enumerate() {
            cancellation.check()?;
            if index >= 10_000 {
                return Err(WorkbenchError::Limit(
                    "The branch preview reached 10,000 source entries per configured root.".into(),
                ));
            }
            let (metadata, path) = entry.split_once('\t').ok_or_else(|| {
                WorkbenchError::InvalidEncoding("Git returned an invalid tree entry.".into())
            })?;
            // Symlinks and submodules are not ordinary captured source files.
            if !(metadata.starts_with("100644 blob ") || metadata.starts_with("100755 blob ")) {
                continue;
            }
            let relative = path
                .strip_prefix(prefix.as_str())
                .and_then(|rest| rest.strip_prefix('/'))
                .ok_or_else(|| {
                    WorkbenchError::Conflict(
                        "Git returned source outside the configured root.".into(),
                    )
                })?;
            let names = relative.split('/').collect::<Vec<_>>();
            if names.len() < 2 {
                continue;
            }
            if names.len() > 22 {
                return Err(WorkbenchError::Limit(
                    "The branch preview exceeded 20 nested specification directories.".into(),
                ));
            }
            if names.iter().copied().any(files::skipped) {
                continue;
            }
            // A folder name that is not a specification path on every OS (a backslash) cannot be
            // opened as a specification, like the symlinks and submodules skipped above.
            let Ok(specification) = root.join(names[0]) else {
                continue;
            };
            paths.insert(specification.into_string());
        }
    }
    if paths.len() > 10_000 {
        return Err(WorkbenchError::Limit(
            "The branch contains more than 10,000 specifications.".into(),
        ));
    }
    Ok(paths.into_iter().collect())
}

/// The project folder at `project_relative_path` (empty for the root) inside a worktree.
fn project_location(
    worktree: &Path,
    project_relative_path: &str,
) -> Result<PathBuf, WorkbenchError> {
    if project_relative_path.is_empty() {
        return Ok(worktree.to_path_buf());
    }
    Ok(files::os_path(
        worktree,
        &SpecPath::parse(project_relative_path)?,
    ))
}

/// The registered worktree at `path`, compared by canonical location so a spelling that differs
/// from Git's record (letter case, verbatim prefix, separators) finds the same entry.
pub(super) fn registered_worktree<'a>(
    worktrees: &'a [RepositoryWorktree],
    path: &str,
) -> Result<Option<&'a RepositoryWorktree>, WorkbenchError> {
    let location = worktree_location(path)?;
    for worktree in worktrees {
        if worktree_location(&worktree.path)? == location {
            return Ok(Some(worktree));
        }
    }
    Ok(None)
}

/// A Git-reported worktree path in the canonical spelling when the folder exists, so letter case
/// and verbatim prefixes compare equal (SCN-229). A missing (prunable) worktree keeps Git's
/// spelling: nothing on disk can be compared.
pub(super) fn worktree_location(path: &str) -> Result<PathBuf, WorkbenchError> {
    match platform::canonicalize(Path::new(path)) {
        Ok(location) => Ok(location),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(PathBuf::from(path)),
        Err(error) => Err(error.into()),
    }
}

/// The names of the repository's configured remotes, in Git's order.
fn remotes(
    repository: &RepositoryGit,
    cancellation: &Cancellation,
) -> Result<Vec<String>, WorkbenchError> {
    Ok(repository
        .text(&["remote"], cancellation)?
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}

/// Whether the repository holds the commit `commit`, which must be a full commit name (the
/// spelling presence carries); anything else, an abbreviation or a ref name, is refused.
fn resolve_commit(
    repository: &RepositoryGit,
    commit: &str,
    cancellation: &Cancellation,
) -> Result<bool, WorkbenchError> {
    if !crate::collaboration::protocol::presence::is_commit(commit) {
        return Err(WorkbenchError::InvalidInput(
            "Give a full commit name.".into(),
        ));
    }
    let object = format!("{commit}^{{commit}}");
    Ok(repository
        .optional_text(&["rev-parse", "--verify", "--quiet", &object], cancellation)?
        .is_some())
}

/// Refuses a commit the repository lacks (or that is not a full commit name).
fn require_commit(
    repository: &RepositoryGit,
    commit: &str,
    cancellation: &Cancellation,
) -> Result<(), WorkbenchError> {
    if resolve_commit(repository, commit, cancellation)? {
        Ok(())
    } else {
        Err(WorkbenchError::Conflict(
            "This repository doesn't have that commit. Fetch, then try again.".into(),
        ))
    }
}

/// Whether `name` can name a local branch (`git check-ref-format --branch` without Git's
/// `@{-n}` shorthand), so `refs/heads/<name>` and `refs/remotes/<remote>/<name>` are exact ref
/// names and never an option, a pattern or a revision expression. A name another device sent
/// that fails is treated as having no refs.
fn branch_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name != "HEAD"
        && !name.ends_with('/')
        && !name.ends_with('.')
        && !name.contains("..")
        && !name.contains("@{")
        && !name.contains("//")
        && name.chars().all(|character| {
            !character.is_control()
                && !matches!(character, ' ' | '~' | '^' | ':' | '?' | '*' | '[' | '\\')
        })
        && name
            .split('/')
            .all(|part| !part.starts_with('.') && !part.ends_with(".lock"))
}

/// The tips of those of `references` (exact ref names) that exist, by ref name.
fn ref_tips(
    repository: &RepositoryGit,
    references: &[String],
    cancellation: &Cancellation,
) -> Result<std::collections::HashMap<String, String>, WorkbenchError> {
    if references.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let mut args = vec![
        "for-each-ref".to_owned(),
        "--format=%(refname)%00%(objectname)".into(),
    ];
    args.extend(references.iter().cloned());
    let bytes = repository.run(&args, cancellation)?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| WorkbenchError::InvalidEncoding("Git returned an invalid ref.".into()))?;
    let mut tips = std::collections::HashMap::new();
    for line in text.lines().filter(|line| !line.is_empty()) {
        let (reference, tip) = line.split_once('\0').ok_or_else(|| {
            WorkbenchError::InvalidEncoding("Git returned an invalid ref record.".into())
        })?;
        // A pattern also matches refs below it (`refs/heads/x` matches `refs/heads/x/y`).
        if references.iter().any(|asked| asked == reference) {
            tips.insert(reference.to_owned(), tip.to_owned());
        }
    }
    Ok(tips)
}

/// The specification roots inside a checkout at `root`: those of every opened project in it, or
/// the roots a newly added project would get when none is.
pub(crate) fn checkout_specification_roots(catalog: &CatalogSnapshot, root: &Path) -> Vec<PathBuf> {
    let roots: Vec<PathBuf> = catalog
        .projects
        .iter()
        .filter(|project| Path::new(&project.path).starts_with(root))
        .flat_map(|project| {
            project
                .roots
                .iter()
                .map(|relative| Path::new(&project.path).join(relative))
        })
        .collect();
    if roots.is_empty() {
        projects::DEFAULT_ROOTS
            .iter()
            .map(|relative| root.join(relative))
            .collect()
    } else {
        roots
    }
}

fn non_git() -> WorkbenchError {
    WorkbenchError::Unavailable("This project is not in a Git worktree.".into())
}

fn require_snapshot(
    git: &Git,
    path: &Path,
    revision: &str,
    cancellation: &Cancellation,
) -> Result<RepositorySnapshot, WorkbenchError> {
    let snapshot = inspect_checkout(git, path, cancellation)?;
    if snapshot.revision != revision {
        return Err(WorkbenchError::Conflict(
            "The repository checkout changed. Refresh branches and worktrees before trying again."
                .into(),
        ));
    }
    Ok(snapshot)
}

fn require_branch<'a>(
    snapshot: &'a RepositorySnapshot,
    reference: &str,
) -> Result<&'a RepositoryBranch, WorkbenchError> {
    snapshot
        .branches
        .iter()
        .find(|b| b.reference == reference)
        .ok_or_else(|| {
            WorkbenchError::Conflict(
                "That branch is no longer available. Refresh the repository.".into(),
            )
        })
}

fn remote_local_name(branch: &RepositoryBranch) -> Result<&str, WorkbenchError> {
    branch
        .name
        .split_once('/')
        .map(|(_, n)| n)
        .ok_or_else(|| WorkbenchError::InvalidInput("The remote ref has no branch name.".into()))
}

fn validate_branch(
    repository: &RepositoryGit,
    name: &str,
    cancellation: &Cancellation,
) -> Result<(), WorkbenchError> {
    if name.is_empty() || name.starts_with('-') || name == "HEAD" {
        return Err(WorkbenchError::InvalidInput(
            "Choose a valid new branch name.".into(),
        ));
    }
    // check-ref-format --branch interprets @{-n}; use literal refs/heads validation instead.
    repository.run(
        &["check-ref-format".into(), format!("refs/heads/{name}")],
        cancellation,
    )?;
    Ok(())
}

/// The canonical project folder and its enclosing worktree root, when there is a candidate.
fn locate_checkout(path: &Path) -> Result<Option<(PathBuf, PathBuf)>, WorkbenchError> {
    let (project_path, _) = files::canonical_directory(path)?;
    Ok(enclosing_root(&project_path)?.map(|root| (project_path, root)))
}

fn inspect_checkout(
    git: &Git,
    path: &Path,
    cancellation: &Cancellation,
) -> Result<RepositorySnapshot, WorkbenchError> {
    let (project_path, root) = locate_checkout(path)?.ok_or_else(non_git)?;
    inspect_root(git, &project_path, &root, cancellation)
}

fn inspect_root(
    git: &Git,
    project_path: &Path,
    root: &Path,
    cancellation: &Cancellation,
) -> Result<RepositorySnapshot, WorkbenchError> {
    let (_, root_identity) = files::canonical_directory(root)?;
    let repository = git.at(root, GitAccess::Inspection, cancellation)?;
    let common = repository.text(
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        cancellation,
    )?;
    let (common_path, common_identity) = files::canonical_directory(Path::new(&common))?;
    let branch = repository.optional_text(
        &["symbolic-ref", "--quiet", "--short", "HEAD"],
        cancellation,
    )?;
    let head =
        repository.optional_text(&["rev-parse", "--verify", "--quiet", "HEAD"], cancellation)?;
    let worktrees_bytes = repository.run(
        &[
            "worktree".into(),
            "list".into(),
            "--porcelain".into(),
            "-z".into(),
        ],
        cancellation,
    )?;
    let worktrees = parse_worktrees(&worktrees_bytes)?;
    let refs = repository.text(
        &[
            "for-each-ref",
            "--format=%(refname)%00%(symref)%00%(upstream)%00%(upstream:short)%00%(committerdate:unix)%00%(*committerdate:unix)",
            "refs/heads",
            "refs/remotes",
        ],
        cancellation,
    )?;
    let invalid_record =
        || WorkbenchError::InvalidEncoding("Git returned an invalid branch record.".into());
    let mut branches = Vec::new();
    // The current branch's configured upstream: its full ref and the name Git abbreviates it to.
    let mut current_upstream: Option<(&str, &str)> = None;
    for line in refs.lines().filter(|s| !s.is_empty()) {
        let fields: Vec<&str> = line.split('\0').collect();
        let [
            reference,
            symbolic,
            upstream_ref,
            upstream,
            committed,
            peeled_committed,
        ] = fields[..]
        else {
            return Err(invalid_record());
        };
        if !symbolic.is_empty() {
            continue;
        }
        let Some(committed) = [committed, peeled_committed]
            .into_iter()
            .find(|time| !time.is_empty())
        else {
            continue;
        };
        let committed_at = committed.parse::<i64>().map_err(|_| invalid_record())?;
        let (name, remote) = if let Some(n) = reference.strip_prefix("refs/heads/") {
            (n, false)
        } else if let Some(n) = reference.strip_prefix("refs/remotes/") {
            (n, true)
        } else {
            return Err(WorkbenchError::InvalidEncoding(
                "Git returned an unexpected branch ref.".into(),
            ));
        };
        if !remote && branch.as_deref() == Some(name) && !upstream_ref.is_empty() {
            current_upstream = Some((upstream_ref, upstream));
        }
        branches.push(RepositoryBranch {
            upstream: (!remote && !upstream.is_empty()).then(|| upstream.to_owned()),
            committed_at,
            reference: reference.into(),
            name: name.into(),
            remote,
            worktree_path: if remote {
                None
            } else {
                worktrees
                    .iter()
                    .find(|w| w.branch.as_deref() == Some(name))
                    .map(|w| w.path.clone())
            },
        });
    }
    let (ahead, behind) = match current_upstream {
        Some((reference, _))
            if head.is_some() && branches.iter().any(|b| b.reference == reference) =>
        {
            commit_counts(&repository, &format!("HEAD...{reference}"), cancellation)?
        }
        _ => (0, 0),
    };
    let last_fetch = last_fetch(&common_path)?;
    let has_changes = !repository
        .run(
            &[
                "status".into(),
                "--porcelain=v1".into(),
                "-z".into(),
                "--untracked-files=normal".into(),
            ],
            cancellation,
        )?
        .is_empty();
    let root_text = files::path_string(root)?;
    let common_directory = files::path_string(&common_path)?;
    let revision = files::digest(&serde_json::to_vec(&(
        &root_text,
        root_identity,
        &common_directory,
        common_identity,
        &branch,
        &head,
    ))?);
    let relative = project_path.strip_prefix(root).map_err(|_| {
        WorkbenchError::Conflict("The project moved outside its repository.".into())
    })?;
    // The repository root itself is the empty path; anything below is a specification path.
    let project_relative_path = if relative.as_os_str().is_empty() {
        String::new()
    } else {
        files::spec_path(relative)?.into_string()
    };
    Ok(RepositorySnapshot {
        root: root_text,
        common_directory,
        project_relative_path,
        revision,
        branch,
        head,
        has_changes,
        upstream: current_upstream.map(|(_, short)| short.to_owned()),
        ahead,
        behind,
        last_fetch,
        branches,
        worktrees,
    })
}

/// `git rev-list --left-right --count <range>` for a symmetric `left...right` range, as
/// `(left only, right only)`.
fn commit_counts(
    repository: &RepositoryGit,
    range: &str,
    cancellation: &Cancellation,
) -> Result<(u32, u32), WorkbenchError> {
    let counts = repository.text(
        &["rev-list", "--left-right", "--count", range],
        cancellation,
    )?;
    let mut fields = counts.split_whitespace().map(str::parse::<u32>);
    match (fields.next(), fields.next(), fields.next()) {
        (Some(Ok(left)), Some(Ok(right)), None) => Ok((left, right)),
        _ => Err(WorkbenchError::InvalidEncoding(
            "Git returned an invalid commit count.".into(),
        )),
    }
}

/// The newest modification time (unix seconds) of `FETCH_HEAD` in the common directory and in
/// each linked worktree's Git directory below it (`worktrees/<name>`), or `None` when there is
/// none.
fn last_fetch(common: &Path) -> Result<Option<i64>, WorkbenchError> {
    let mut directories = vec![common.to_path_buf()];
    match std::fs::read_dir(common.join("worktrees")) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry?;
                // Only directories are linked worktrees' Git directories; a stray file is not.
                if entry.file_type()?.is_dir() {
                    directories.push(entry.path());
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let mut newest = None;
    for directory in directories {
        match std::fs::metadata(directory.join("FETCH_HEAD")) {
            Ok(metadata) => {
                let seconds = platform::modified_time(&metadata).seconds;
                newest = Some(newest.map_or(seconds, |known: i64| known.max(seconds)));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(newest)
}

/// The branch names of the reflog subjects `reflog` (newest first) that record a checkout,
/// `checkout: moving from <from> to <to>`, as `to` and then `from` per entry. Other subjects
/// (commits, resets, rebases) are skipped.
fn checked_out_names(reflog: &str) -> impl Iterator<Item = &str> {
    reflog.lines().flat_map(|subject| {
        subject
            .strip_prefix("checkout: moving from ")
            .and_then(|moved| moved.rsplit_once(" to "))
            .map(|(from, to)| [to, from])
            .into_iter()
            .flatten()
    })
}

/// The files of the Git working tree whose root is the canonical `root`, tracked and untracked
/// but not ignored (`git ls-files -z --cached --others --exclude-standard`), root-relative and
/// `/`-joined, each once; `None` when `root` is not the root of a Git working tree. Reads only,
/// within the inspection limits (output size and time); runs no hook or driver.
///
/// Errors: `Unavailable` without a usable Git, Git's failures and limits, a path that is not
/// UTF-8 (`InvalidEncoding`), cancellation.
pub(crate) fn working_tree_files(
    data_directory: &Path,
    root: &Path,
    cancellation: &Cancellation,
) -> Result<Option<Vec<String>>, WorkbenchError> {
    if enclosing_root(root)?.as_deref() != Some(root) {
        return Ok(None);
    }
    let git = Git::open(data_directory)?;
    let listing = git.at(root, GitAccess::Inspection, cancellation)?.text(
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
        cancellation,
    )?;
    let mut paths: Vec<String> = listing
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect();
    // An unmerged path is listed once per stage.
    paths.sort_unstable();
    paths.dedup();
    Ok(Some(paths))
}

/// The nearest ancestor with a candidate checkout. Git skips empty `.git` directories during
/// discovery. Let Git diagnose nonempty metadata and gitfiles, and refuse irregular entries.
fn enclosing_root(directory: &Path) -> Result<Option<PathBuf>, WorkbenchError> {
    for ancestor in directory.ancestors() {
        let marker = ancestor.join(".git");
        match std::fs::symlink_metadata(&marker) {
            Ok(m) if m.is_dir() => {
                if std::fs::read_dir(&marker)?.next().transpose()?.is_some() {
                    return Ok(Some(ancestor.to_path_buf()));
                }
            }
            Ok(m) if m.is_file() => return Ok(Some(ancestor.to_path_buf())),
            Ok(_) => {
                return Err(WorkbenchError::InvalidInput(
                    "The .git entry is not a regular file or directory.".into(),
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(None)
}

fn parse_worktrees(bytes: &[u8]) -> Result<Vec<RepositoryWorktree>, WorkbenchError> {
    let text = std::str::from_utf8(bytes).map_err(|_| {
        WorkbenchError::InvalidEncoding("Git worktree paths are not valid UTF-8.".into())
    })?;
    let mut trees = Vec::new();
    let mut current: Option<RepositoryWorktree> = None;
    for field in text.split('\0') {
        if field.is_empty() {
            if let Some(tree) = current.take() {
                trees.push(tree);
            }
            continue;
        }
        if let Some(path) = field.strip_prefix("worktree ") {
            let path = platform::reported_path(path);
            if current.is_some() || !path.is_absolute() {
                return Err(WorkbenchError::InvalidEncoding(
                    "Git returned an invalid worktree path.".into(),
                ));
            }
            current = Some(RepositoryWorktree {
                path: files::path_string(&path)?,
                branch: None,
                head: None,
                bare: false,
                locked: false,
                prunable: false,
            });
        } else if let Some(tree) = current.as_mut() {
            if let Some(head) = field.strip_prefix("HEAD ") {
                tree.head = Some(head.into());
            } else if let Some(branch) = field.strip_prefix("branch refs/heads/") {
                tree.branch = Some(branch.into());
            } else if field == "bare" {
                tree.bare = true;
            } else if field == "locked" || field.starts_with("locked ") {
                tree.locked = true;
            } else if field == "prunable" || field.starts_with("prunable ") {
                tree.prunable = true;
            }
        } else {
            return Err(WorkbenchError::InvalidEncoding(
                "Git returned a worktree field without a path.".into(),
            ));
        }
    }
    if let Some(tree) = current {
        trees.push(tree);
    }
    Ok(trees)
}
