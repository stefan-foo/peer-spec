//! Explicit linked-worktree removal. Git owns filesystem deletion; catalog identities and history
//! remain retained. Native confirmation binds to the inspected target identity and HEAD.
use super::*;

impl Workbench {
    /// Inspects a removable linked worktree without changing files. Ignored and untracked files
    /// count as local data; detached commits must remain reachable from a branch or tag.
    pub fn preview_repository_worktree_deletion(
        &self,
        project_id: &str,
        path: &str,
        cancellation: &Cancellation,
    ) -> Result<RepositorySnapshot, WorkbenchError> {
        let source = self
            .repository_snapshot(project_id, cancellation)?
            .ok_or_else(non_git)?;
        removable_worktree(
            &self.git()?,
            &source,
            path,
            self.core.directory(),
            cancellation,
        )
    }

    /// Removes only a clean, unlocked linked worktree after confirmation. Never forces removal or
    /// deletes branches. A short admission transaction rechecks agents, source recovery and spec
    /// creation and reserves the worktree path; Git runs without the writer, and retained projects
    /// close and source availability changes only after Git reports success.
    pub fn delete_repository_worktree(
        &self,
        project_id: &str,
        expected_generation: u64,
        expected_revision: &str,
        path: &str,
        expected_worktree_revision: &str,
        cancellation: &Cancellation,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let row = project(&self.core.catalog(), project_id)?;
        let identity = storage::project_identity(&*self.core.reads()?, project_id)?;
        files::open_root(Path::new(&row.path), Some(&identity))?;
        let git = self.git()?;
        let source = require_snapshot(&git, Path::new(&row.path), expected_revision, cancellation)?;
        let target = removable_worktree(&git, &source, path, self.core.directory(), cancellation)?;
        let location = worktree_location(path)?;
        if target.revision != expected_worktree_revision {
            return Err(WorkbenchError::Conflict(
                "The worktree changed after confirmation. Refresh and review it again.".into(),
            ));
        }
        let (affected, specifications, reservation) = self.before_automatic_runs(|| {
            let mut state = self.writer()?;
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            projects::require_generation(&state.store, project_id, expected_generation)?;
            state.checkouts.require_unreserved(&location)?;
            let retained = state.store.retained_catalog()?;
            let affected = retained
                .projects
                .iter()
                .filter(|p| Path::new(&p.path).starts_with(&location))
                .map(|p| (p.id.clone(), p.catalog_generation))
                .collect::<Vec<_>>();
            let specifications = retained
                .projects
                .iter()
                .flat_map(|p| &p.specifications)
                .chain(&retained.standalone_specs)
                .filter(|s| Path::new(&s.path).starts_with(&location))
                .map(|s| s.id.clone())
                .collect::<Vec<_>>();
            self.require_no_agent_for_specifications(&specifications, &state.store)?;
            for id in &specifications {
                crate::review::require_no_reservation(&state.store.connection, id)?;
            }
            for (id, _) in &affected {
                crate::creation::require_no_creation_in_progress(&state.store, id)?;
            }
            let projects: Vec<&String> = affected.iter().map(|(id, _)| id).collect();
            self.require_no_automatic_run(&transaction, |run| {
                run.works_for(&specifications, &projects)
            })?;
            cancellation.check()?;
            // Even an interrupted filesystem mutation invalidates in-flight catalog scans.
            for (id, generation) in &affected {
                transaction.execute(
                    "UPDATE projects SET catalog_generation=?1 WHERE id=?2",
                    params![projects::next_generation(*generation)?, id],
                )?;
            }
            transaction.commit()?;
            state
                .creation_previews
                .retain(|_, p| !affected.iter().any(|(id, _)| id == &p.project_id));
            state.publish_catalog()?;
            // Still under the same writer section, so the path checked above is free.
            let reservation = state.reserve_checkout(&location)?;
            Ok((affected, specifications, reservation))
        })?;
        // Scans under the removed worktree can no longer publish; stop them now.
        self.core.operations().cancel_scans_under(&location);
        let result = git
            .at(
                Path::new(&source.root),
                GitAccess::UserCommand(super::UserOperation::WorktreeDeletion),
                cancellation,
            )
            .and_then(|repository| {
                repository.run(
                    &[
                        "worktree".into(),
                        "remove".into(),
                        "--".into(),
                        files::path_string(&location)?,
                    ],
                    cancellation,
                )
            });
        let mut state = self.writer()?;
        let reconciled = (|| {
            if result.is_ok() {
                let transaction = state.store.connection.unchecked_transaction()?;
                for (id, _) in &affected {
                    transaction.execute("UPDATE projects SET opened=0 WHERE id=?1", [id])?;
                }
                for id in &specifications {
                    transaction
                        .execute("UPDATE specifications SET available=0 WHERE id=?1", [id])?;
                }
                transaction.commit()?;
            }
            Ok::<_, WorkbenchError>(())
        })();
        reservation.release(&mut state);
        reconciled.map_err(|e| WorkbenchError::RecoveryRequired(format!(
            "Git removal was attempted for {path}, but catalog reconciliation failed. Restart and refresh the repository. {e}")))?;
        state.publish_catalog()?;
        result.map_err(|error| match error {
            // Keep Git's classification (network, conflict, interrupted) for the interface.
            WorkbenchError::GitFailed { kind, detail } => WorkbenchError::GitFailed {
                kind,
                detail: format!(
                    "Could not finish deleting worktree {path}. Refresh its status before retrying. {detail}"
                ),
            },
            other => WorkbenchError::Conflict(format!(
                "Could not finish deleting worktree {path}. Refresh its status before retrying. {other}"
            )),
        })?;
        Ok((*state.catalog()).clone())
    }
}

fn removable_worktree(
    git: &Git,
    source: &RepositorySnapshot,
    path: &str,
    state_directory: &Path,
    cancellation: &Cancellation,
) -> Result<RepositorySnapshot, WorkbenchError> {
    let tree = registered_worktree(&source.worktrees, path)?.ok_or_else(|| {
        WorkbenchError::Conflict(
            "This worktree is no longer registered. Refresh the repository.".into(),
        )
    })?;
    // Git reports worktrees as it recorded them; existing folders compare in canonical spelling.
    let root = worktree_location(path)?;
    let refusal = if root == Path::new(&source.root) {
        Some("Open another worktree before deleting the current worktree.")
    } else if source
        .worktrees
        .first()
        .is_some_and(|w| std::ptr::eq(w, tree))
        || tree.bare
    {
        Some("The main worktree cannot be deleted here.")
    } else if tree.locked {
        Some("This worktree is locked. Unlock it in Git before deleting it.")
    } else if tree.prunable {
        Some("This worktree is missing. Use Git worktree prune to clean up its registration.")
    } else {
        None
    };
    if let Some(message) = refusal {
        return Err(WorkbenchError::Conflict(message.into()));
    }
    let mut contains_other = Path::new(&source.root).starts_with(&root)
        || Path::new(&source.common_directory).starts_with(&root)
        || crate::platform::canonicalize(state_directory)?.starts_with(&root);
    for other in source.worktrees.iter().filter(|w| !std::ptr::eq(*w, tree)) {
        contains_other |= worktree_location(&other.path)?.starts_with(&root);
    }
    if contains_other {
        return Err(WorkbenchError::Conflict(
            "This worktree contains another worktree or PeerSpec's state and cannot be deleted."
                .into(),
        ));
    }
    let target = inspect_checkout(git, &root, cancellation)?;
    if Path::new(&target.root) != root || target.common_directory != source.common_directory {
        return Err(WorkbenchError::Conflict(
            "The worktree's repository identity changed. Refresh the repository.".into(),
        ));
    }
    let repository = git.at(&root, GitAccess::Inspection, cancellation)?;
    let status = repository.run(
        &[
            "status".into(),
            "--porcelain=v1".into(),
            "-z".into(),
            "--untracked-files=all".into(),
            "--ignored=matching".into(),
        ],
        cancellation,
    )?;
    if !status.is_empty() {
        return Err(WorkbenchError::Conflict("This worktree contains local changes, untracked or ignored files. Commit, stash, move or remove them before deleting the worktree.".into()));
    }
    if target.branch.is_none() {
        let reachable = repository.text(
            &[
                "for-each-ref",
                "--contains",
                "HEAD",
                "--format=%(refname)",
                "refs/heads",
                "refs/remotes",
                "refs/tags",
            ],
            cancellation,
        )?;
        if reachable.trim().is_empty() {
            return Err(WorkbenchError::Conflict(
                "Create a branch or tag for this detached worktree's commits before deleting it."
                    .into(),
            ));
        }
    }
    Ok(target)
}
