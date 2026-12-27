//! Repository inspection and the explicit Git commands: one project's Git snapshot (branches,
//! worktrees, local changes), a branch's committed specifications, and fetch, branch switch,
//! fast-forward and worktree create, open and delete. The core runs Git with its policy and refuses Git older than
//! its minimum (`Unavailable`); it owns the identity and revision checks, the agent and recovery
//! admission, progress (`OperationProgressed` notices) and the leftover-lock guidance in the
//! error of a stopped command. The long commands run on the external lane under an
//! interface-chosen operation identifier that `cancel_operation` can reach.

use peer_spec_core::repository::{
    CommitSource, RecentBranch, RepositoryBranchPreview, RepositoryChangeDiff, RepositoryChanges,
    RepositorySnapshot, SwitchCarry,
};
use peer_spec_core::{AddProjectResult, CatalogSnapshot, Lane, OperationId, WorkbenchFailure};
use tauri::State;

use super::{failure, run_operation, submit, workbench};
use crate::state::LaunchedWorkbench;

/// The enclosing repository of `project_id` as Git reports it now, or `null` when the project is
/// not in a Git repository. Reading starts no fetch, hook or agent.
#[tauri::command(rename_all = "snake_case")]
pub async fn repository_snapshot(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
) -> Result<Option<RepositorySnapshot>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |cancellation| {
        workbench.repository_snapshot(&project_id, &cancellation)
    })
    .await
}

/// At most `limit` branches recently checked out in the project's worktree, newest first, from
/// its HEAD reflog (a switch made outside PeerSpec counts). Reading starts no fetch or hook.
#[tauri::command(rename_all = "snake_case")]
pub async fn repository_recent_branches(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
    limit: u32,
) -> Result<Vec<RecentBranch>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |cancellation| {
        workbench.repository_recent_branches(&project_id, limit as usize, &cancellation)
    })
    .await
}

/// The uncommitted files of the checkout that holds the project. Reading changes nothing.
#[tauri::command(rename_all = "snake_case")]
pub async fn repository_changes(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
) -> Result<RepositoryChanges, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |cancellation| {
        workbench.repository_changes(&project_id, &cancellation)
    })
    .await
}

/// What changed in one uncommitted file (`path` as `repository_changes` lists it) since HEAD.
#[tauri::command(rename_all = "snake_case")]
pub async fn repository_change_diff(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
    path: String,
) -> Result<RepositoryChangeDiff, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |cancellation| {
        workbench.repository_change_diff(&project_id, &path, &cancellation)
    })
    .await
}

/// The specifications committed at `reference` (an exact ref of the snapshot), read from Git
/// objects without a checkout.
#[tauri::command(rename_all = "snake_case")]
pub async fn repository_branch_preview(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
    reference: String,
) -> Result<RepositoryBranchPreview, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |cancellation| {
        workbench.repository_branch_preview(&project_id, &reference, &cancellation)
    })
    .await
}

/// What switching or fast-forwarding the project's checkout to the full commit `commit` would do
/// with its uncommitted work (outside changes, files carried along or in the way). Passive
/// inspection, never the network; the interface reads it after a person chose to check out a
/// branch or to match another person's version.
#[tauri::command(rename_all = "snake_case")]
pub async fn repository_switch_carry(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
    commit: String,
) -> Result<SwitchCarry, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |cancellation| {
        workbench.repository_switch_carry(&project_id, &commit, &cancellation)
    })
    .await
}

/// Where the full commit `commit`, last seen on a branch named `branch` (`null`: detached), can be
/// checked out from in the project's repository: the ref at the commit, the commit itself, or the
/// branch as a remote has it. Reads refs and objects only, never the network.
#[tauri::command(rename_all = "snake_case")]
pub async fn repository_commit_source(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
    branch: Option<String>,
    commit: String,
) -> Result<CommitSource, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |cancellation| {
        workbench.repository_commit_source(&project_id, branch.as_deref(), &commit, &cancellation)
    })
    .await
}

/// Reads, without changing any file, what deleting the linked worktree at `path` would remove:
/// the worktree's own snapshot, whose `revision` the deletion must present. Fails when the
/// worktree is the main one or holds local data or unreachable commits.
#[tauri::command(rename_all = "snake_case")]
pub async fn preview_repository_worktree_deletion(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
    path: String,
) -> Result<RepositorySnapshot, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |cancellation| {
        workbench.preview_repository_worktree_deletion(&project_id, &path, &cancellation)
    })
    .await
}

/// Fetches the remotes of the project's repository: an explicit network command, never started by
/// reading. Cancellable under `operation_id`; Git's progress arrives as `OperationProgressed`
/// notices for it. Returns the repository as Git reports it afterwards.
#[tauri::command(rename_all = "snake_case")]
pub async fn fetch_repository_branches(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
    project_id: String,
) -> Result<RepositorySnapshot, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let operation = OperationId::new(operation_id).map_err(failure)?;
    let reported = operation.clone();
    let runner = workbench.clone();
    runner
        .run_operation(Lane::External, operation, move |cancellation| {
            workbench.fetch_repository_branches(&project_id, &reported, &cancellation)
        })
        .await
        .map_err(failure)
}

/// Switches the project's checkout to `reference`, or creates `new_branch` from it when named,
/// against the generation and snapshot revision the interface displayed. Cancellable under
/// `operation_id`, with progress as for fetch. Returns the catalog afterwards.
#[tauri::command(rename_all = "snake_case")]
pub async fn switch_repository_branch(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
    project_id: String,
    expected_generation: u64,
    expected_revision: String,
    reference: String,
    new_branch: Option<String>,
) -> Result<CatalogSnapshot, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let operation = OperationId::new(operation_id).map_err(failure)?;
    let reported = operation.clone();
    let runner = workbench.clone();
    runner
        .run_operation(Lane::External, operation, move |cancellation| {
            workbench.switch_repository_branch(
                &project_id,
                expected_generation,
                &expected_revision,
                &reference,
                new_branch.as_deref(),
                &reported,
                &cancellation,
            )
        })
        .await
        .map_err(failure)
}

/// Moves the project's current branch forward to the full commit `commit` (`git merge
/// --ff-only`), against the generation and snapshot revision the interface displayed; refused
/// when the branch has commits `commit` lacks. Cancellable under `operation_id`, with progress as
/// for fetch. Returns the catalog afterwards.
#[tauri::command(rename_all = "snake_case")]
pub async fn fast_forward_repository_branch(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
    project_id: String,
    expected_generation: u64,
    expected_revision: String,
    commit: String,
) -> Result<CatalogSnapshot, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let operation = OperationId::new(operation_id).map_err(failure)?;
    let reported = operation.clone();
    let runner = workbench.clone();
    runner
        .run_operation(Lane::External, operation, move |cancellation| {
            workbench.fast_forward_repository_branch(
                &project_id,
                expected_generation,
                &expected_revision,
                &commit,
                &reported,
                &cancellation,
            )
        })
        .await
        .map_err(failure)
}

/// Opens a worktree Git lists as its own project, keeping its catalog identity and history.
/// Cancellable under `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn open_repository_worktree(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
    project_id: String,
    path: String,
) -> Result<AddProjectResult, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| {
            workbench.open_repository_worktree(&project_id, &path, &cancellation)
        },
    )
    .await
}

/// Creates a worktree of `reference` in a folder the core allocates (or the explicit absolute
/// `destination`, which must not exist), as a new branch or a detached copy when asked, and opens
/// it as a project. `relative_paths` are the specifications to show (all when `null`) and
/// `expected_branch_head` is the commit of the preview the person saw. Cancellable under
/// `operation_id`.
#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::too_many_arguments)] // The command's arguments are the core's, named by the interface.
pub async fn create_repository_worktree(
    launched: State<'_, LaunchedWorkbench>,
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
) -> Result<AddProjectResult, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| {
            workbench.create_repository_worktree(
                &project_id,
                expected_generation,
                &expected_revision,
                &reference,
                &expected_branch_head,
                relative_paths,
                destination.as_deref(),
                new_branch.as_deref(),
                detached,
                &cancellation,
            )
        },
    )
    .await
}

/// Creates a detached worktree at the full commit `commit` in a folder the core allocates and opens
/// it as a project, as for `create_repository_worktree`. Cancellable under `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn create_commit_worktree(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
    project_id: String,
    expected_generation: u64,
    expected_revision: String,
    commit: String,
) -> Result<AddProjectResult, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| {
            workbench.create_commit_worktree(
                &project_id,
                expected_generation,
                &expected_revision,
                &commit,
                &cancellation,
            )
        },
    )
    .await
}

/// Removes the clean linked worktree at `path` that an earlier preview described
/// (`expected_worktree_revision`), keeping its branch and the application's history. Cancellable
/// under `operation_id`. Returns the catalog afterwards; the projects inside the worktree close.
#[tauri::command(rename_all = "snake_case")]
pub async fn delete_repository_worktree(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
    project_id: String,
    expected_generation: u64,
    expected_revision: String,
    path: String,
    expected_worktree_revision: String,
) -> Result<CatalogSnapshot, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| {
            workbench.delete_repository_worktree(
                &project_id,
                expected_generation,
                &expected_revision,
                &path,
                &expected_worktree_revision,
                &cancellation,
            )
        },
    )
    .await
}
