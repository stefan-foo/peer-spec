//! Typed local repository snapshots and explicit worktree/branch commands.
//! Core lanes and operations own execution and cancellation; Swift never starts Git processes.
//! A branch switch or worktree deletion cancels the scans under its checkout root in the core.
use super::{AddProjectResult, CatalogSnapshot, Workbench, WorkbenchError, run};
use peer_spec_core::{Lane, OperationId, repository as core};

/// Current checkout and registered worktrees for the enclosing repository of one project.
#[derive(uniffi::Record)]
pub struct RepositorySnapshot {
    pub root: String,
    pub common_directory: String,
    pub project_relative_path: String,
    pub revision: String,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub has_changes: bool,
    pub branches: Vec<RepositoryBranch>,
    pub worktrees: Vec<RepositoryWorktree>,
}
/// An exact selectable Git ref, with the worktree already using a local branch when applicable.
#[derive(uniffi::Record)]
pub struct RepositoryBranch {
    pub reference: String,
    pub name: String,
    pub remote: bool,
    pub worktree_path: Option<String>,
}
/// A registered Git worktree; missing and bare entries stay explicit and cannot be silently opened.
#[derive(uniffi::Record)]
pub struct RepositoryWorktree {
    pub path: String,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub bare: bool,
    pub locked: bool,
    pub prunable: bool,
}
impl From<core::RepositorySnapshot> for RepositorySnapshot {
    fn from(v: core::RepositorySnapshot) -> Self {
        Self {
            root: v.root,
            common_directory: v.common_directory,
            project_relative_path: v.project_relative_path,
            revision: v.revision,
            branch: v.branch,
            head: v.head,
            has_changes: v.has_changes,
            branches: v
                .branches
                .into_iter()
                .map(|b| RepositoryBranch {
                    reference: b.reference,
                    name: b.name,
                    remote: b.remote,
                    worktree_path: b.worktree_path,
                })
                .collect(),
            worktrees: v
                .worktrees
                .into_iter()
                .map(|w| RepositoryWorktree {
                    path: w.path,
                    branch: w.branch,
                    head: w.head,
                    bare: w.bare,
                    locked: w.locked,
                    prunable: w.prunable,
                })
                .collect(),
        }
    }
}
#[uniffi::export]
impl Workbench {
    /// Reads the exact removable target for native confirmation; never deletes files.
    pub async fn preview_repository_worktree_deletion(
        &self,
        project_id: String,
        path: String,
    ) -> Result<RepositorySnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::External, move |c| {
            inner.preview_repository_worktree_deletion(&project_id, &path, &c)
        })
        .await?
        .into())
    }
    /// Removes a confirmed clean linked worktree while retaining its branch and application history.
    pub async fn delete_repository_worktree(
        &self,
        operation_id: String,
        project_id: String,
        expected_generation: u64,
        expected_revision: String,
        path: String,
        expected_worktree_revision: String,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(self
            .run_operation(Lane::External, operation_id, move |c| {
                inner.delete_repository_worktree(
                    &project_id,
                    expected_generation,
                    &expected_revision,
                    &path,
                    &expected_worktree_revision,
                    &c,
                )
            })
            .await?
            .into())
    }
    /// Returns None for non-Git projects; never opens, scans or creates another worktree.
    pub async fn repository_snapshot(
        &self,
        project_id: String,
    ) -> Result<Option<RepositorySnapshot>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::External, move |c| {
            inner.repository_snapshot(&project_id, &c)
        })
        .await?
        .map(Into::into))
    }
    /// Executes one generation/revision-checked branch switch after native draft flushing.
    /// Progress arrives as `OperationProgressed` notices for `operation_id`.
    pub async fn switch_repository_branch(
        &self,
        operation_id: String,
        project_id: String,
        expected_generation: u64,
        expected_revision: String,
        reference: String,
        new_branch: Option<String>,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        let operation = OperationId::new(operation_id)?;
        let reported = operation.clone();
        Ok(self
            .inner
            .run_operation(Lane::External, operation, move |c| {
                inner.switch_repository_branch(
                    &project_id,
                    expected_generation,
                    &expected_revision,
                    &reference,
                    new_branch.as_deref(),
                    &reported,
                    &c,
                )
            })
            .await?
            .into())
    }
    /// Explicitly registers/discovers a Git-listed worktree, retaining its independent history.
    pub async fn open_repository_worktree(
        &self,
        operation_id: String,
        project_id: String,
        path: String,
    ) -> Result<AddProjectResult, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(self
            .run_operation(Lane::External, operation_id, move |c| {
                inner.open_repository_worktree(&project_id, &path, &c)
            })
            .await?
            .into())
    }
    /// Creates a worktree in an automatically allocated folder when destination is absent.
    /// Explicit destinations must not exist; detached copies remain explicit.
    pub async fn create_repository_worktree(
        &self,
        operation_id: String,
        project_id: String,
        expected_generation: u64,
        expected_revision: String,
        reference: String,
        expected_branch_head: String,
        relative_paths: Option<Vec<String>>,
        destination: Option<String>,
        new_branch: Option<String>,
        detached: bool,
    ) -> Result<AddProjectResult, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(self
            .run_operation(Lane::External, operation_id, move |c| {
                inner.create_repository_worktree(
                    &project_id,
                    expected_generation,
                    &expected_revision,
                    &reference,
                    &expected_branch_head,
                    relative_paths,
                    destination.as_deref(),
                    new_branch.as_deref(),
                    detached,
                    &c,
                )
            })
            .await?
            .into())
    }
}

/// An explicit subset of sidebar specifications for one project/worktree. Absence means all.
#[derive(uniffi::Record)]
pub struct ProjectSpecificationSelection {
    pub project_id: String,
    pub relative_paths: Vec<String>,
}

#[uniffi::export]
impl Workbench {
    pub async fn project_specification_selections(
        &self,
    ) -> Result<Vec<ProjectSpecificationSelection>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.project_specification_selections()
        })
        .await?
        .into_iter()
        .map(|s| ProjectSpecificationSelection {
            project_id: s.project_id,
            relative_paths: s.relative_paths,
        })
        .collect())
    }
    pub async fn save_project_specification_selection(
        &self,
        project_id: String,
        relative_paths: Option<Vec<String>>,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            inner.save_project_specification_selection(&project_id, relative_paths)
        })
        .await
    }
}

/// Committed specifications at one exact branch commit, before any filesystem checkout.
#[derive(uniffi::Record)]
pub struct RepositoryBranchPreview {
    pub reference: String,
    pub head: String,
    pub relative_paths: Vec<String>,
}
#[uniffi::export]
impl Workbench {
    pub async fn repository_branch_preview(
        &self,
        project_id: String,
        reference: String,
    ) -> Result<RepositoryBranchPreview, WorkbenchError> {
        let inner = self.inner.clone();
        let p = run(Lane::External, move |c| {
            inner.repository_branch_preview(&project_id, &reference, &c)
        })
        .await?;
        Ok(RepositoryBranchPreview {
            reference: p.reference,
            head: p.head,
            relative_paths: p.relative_paths,
        })
    }
}

#[uniffi::export]
impl Workbench {
    /// Fetch is an explicit user command; snapshot/view loading never starts network access.
    /// Progress arrives as `OperationProgressed` notices for `operation_id`.
    pub async fn fetch_repository_branches(
        &self,
        operation_id: String,
        project_id: String,
    ) -> Result<RepositorySnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        let operation = OperationId::new(operation_id)?;
        let reported = operation.clone();
        Ok(self
            .inner
            .run_operation(Lane::External, operation, move |c| {
                inner.fetch_repository_branches(&project_id, &reported, &c)
            })
            .await?
            .into())
    }
}
