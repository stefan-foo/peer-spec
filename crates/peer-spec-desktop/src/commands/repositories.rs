//! Read-only repository inspection: one project's Git snapshot (branches, worktrees, local
//! changes) and a branch's committed specifications. The core runs Git with its inspection
//! policy and refuses Git older than its minimum (`Unavailable`); nothing here fetches, switches
//! or changes a worktree.

use peer_spec_core::repository::{RepositoryBranchPreview, RepositorySnapshot};
use peer_spec_core::{Lane, WorkbenchFailure};
use tauri::State;

use super::{submit, workbench};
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
