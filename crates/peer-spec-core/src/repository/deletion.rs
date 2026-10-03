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
        let state = self.state()?;
        removable_worktree(&source, path, &state.store.directory, cancellation)
    }

    /// Removes only a clean, unlocked linked worktree after confirmation. Never forces removal or
    /// deletes branches. Serializes admission against agents, source recovery and spec creation;
    /// retained projects close and source availability changes only after Git reports success.
    pub fn delete_repository_worktree(
        &self,
        project_id: &str,
        expected_generation: u64,
        expected_revision: &str,
        path: &str,
        expected_worktree_revision: &str,
        cancellation: &Cancellation,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let mut state = self.state()?;
        let row = project(&state, project_id)?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        projects::require_generation(&state.store, project_id, expected_generation)?;
        files::open_root(
            Path::new(&row.path),
            Some(&state.store.project_identity(project_id)?),
        )?;
        let source = require_snapshot(Path::new(&row.path), expected_revision, cancellation)?;
        let target = removable_worktree(&source, path, &state.store.directory, cancellation)?;
        if target.revision != expected_worktree_revision {
            return Err(WorkbenchError::Conflict(
                "The worktree changed after confirmation. Refresh and review it again.".into(),
            ));
        }
        let retained = state.store.retained_catalog()?;
        let affected = retained
            .projects
            .iter()
            .filter(|p| Path::new(&p.path).starts_with(path))
            .collect::<Vec<_>>();
        let specifications = retained
            .projects
            .iter()
            .flat_map(|p| &p.specifications)
            .chain(&retained.standalone_specs)
            .filter(|s| Path::new(&s.path).starts_with(path))
            .map(|s| s.id.clone())
            .collect::<Vec<_>>();
        self.require_no_agent_for_specifications(&specifications, &state.store)?;
        for id in &specifications {
            crate::review::require_no_reservation(&state.store, id)?;
        }
        for p in &affected {
            crate::creation::require_no_pending(&state.store, &p.id)?;
        }
        cancellation.check()?;
        // Even an interrupted filesystem mutation invalidates in-flight catalog scans.
        for p in &affected {
            transaction.execute(
                "UPDATE projects SET catalog_generation=?1 WHERE id=?2",
                params![projects::next_generation(p.catalog_generation)?, p.id],
            )?;
        }
        let result = process::run(
            Path::new(&source.root),
            &["worktree".into(), "remove".into(), "--".into(), path.into()],
            cancellation,
            true,
        );
        if result.is_ok() {
            for p in &affected {
                transaction.execute("UPDATE projects SET opened=0 WHERE id=?1", [&p.id])?;
            }
            for id in &specifications {
                transaction.execute("UPDATE specifications SET available=0 WHERE id=?1", [id])?;
            }
        }
        transaction.commit().map_err(|e| WorkbenchError::RecoveryRequired(format!(
            "Git removal was attempted for {path}, but catalog reconciliation failed. Restart and refresh the repository. {e}")))?;
        state
            .creation_previews
            .retain(|_, p| !affected.iter().any(|row| row.id == p.project_id));
        reload(&mut state)?;
        result.map_err(|e| {
            WorkbenchError::Conflict(format!(
                "Could not finish deleting worktree {path}. Refresh its status before retrying. {e}"
            ))
        })?;
        Ok(state.catalog.clone())
    }
}

fn removable_worktree(
    source: &RepositorySnapshot,
    path: &str,
    state_directory: &Path,
    cancellation: &Cancellation,
) -> Result<RepositorySnapshot, WorkbenchError> {
    let tree = source
        .worktrees
        .iter()
        .find(|w| w.path == path)
        .ok_or_else(|| {
            WorkbenchError::Conflict(
                "This worktree is no longer registered. Refresh the repository.".into(),
            )
        })?;
    let refusal = if path == source.root {
        Some("Open another worktree before deleting the current worktree.")
    } else if source.worktrees.first().is_some_and(|w| w.path == path) || tree.bare {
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
    let root = Path::new(path);
    if Path::new(&source.root).starts_with(root)
        || Path::new(&source.common_directory).starts_with(root)
        || state_directory.canonicalize()?.starts_with(root)
        || source
            .worktrees
            .iter()
            .any(|w| w.path != path && Path::new(&w.path).starts_with(root))
    {
        return Err(WorkbenchError::Conflict(
            "This worktree contains another worktree or Peer Spec's state and cannot be deleted."
                .into(),
        ));
    }
    let target = inspect(root, cancellation)?.ok_or_else(non_git)?;
    if target.root != path || target.common_directory != source.common_directory {
        return Err(WorkbenchError::Conflict(
            "The worktree's repository identity changed. Refresh the repository.".into(),
        ));
    }
    let status = process::run(
        root,
        &[
            "status".into(),
            "--porcelain=v1".into(),
            "-z".into(),
            "--untracked-files=all".into(),
            "--ignored=matching".into(),
        ],
        cancellation,
        false,
    )?;
    if !status.is_empty() {
        return Err(WorkbenchError::Conflict("This worktree contains local changes, untracked or ignored files. Commit, stash, move or remove them before deleting the worktree.".into()));
    }
    if target.branch.is_none() {
        let reachable = process::text(
            root,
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
