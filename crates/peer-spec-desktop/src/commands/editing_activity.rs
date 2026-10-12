//! The editing activity of one specification: its mode, the durable request queue, per-specification
//! options and the commands that act on them. The core owns every rule (which request may move,
//! run now or be removed, what blocks a paused queue, whether Compact is available, the revision
//! and version checks); these commands only forward its calls on the lane the native app's FFI
//! uses. Each returns the activity snapshot the core computed after the change, or nothing where the
//! core returns nothing. Reading starts no provider and wakes no dispatcher; queue changes arrive
//! as `EditingChanged` notices and nothing here polls.

use peer_spec_core::agent::AgentRun;
use peer_spec_core::agent::scheduling::{EditingActivity, EditingMode, EditingOptions};
use peer_spec_core::review::ProposalDetail;
use peer_spec_core::{Lane, WorkbenchFailure};
use tauri::State;

use super::{submit, workbench};
use crate::state::LaunchedWorkbench;

/// The specification's mode, queue and effective options, with each request's position, eligibility
/// flags and state.
#[tauri::command(rename_all = "snake_case")]
pub async fn editing_activity(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<EditingActivity, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.editing_activity(&specification_id)
    })
    .await
}

/// Why the specification's queue dispatcher stopped without recording a pause since the queue was
/// last resumed, or `null`. Reads memory only; a `RecoveryChanged` notice announces a new reason.
#[tauri::command(rename_all = "snake_case")]
pub async fn editing_dispatch_failure(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<Option<String>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        Ok(workbench.editing_dispatch_failure(&specification_id))
    })
    .await
}

/// Saves the specification's own options, or `null` to use the app defaults again; `revision` is
/// the activity revision the person saw.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_specification_editing_options(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    options: Option<EditingOptions>,
    revision: i64,
) -> Result<EditingActivity, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_specification_editing_options(&specification_id, options, revision)
    })
    .await
}

/// Saves the specification's own "Auto-accept edits", or `null` to follow the app's edit approval
/// again, without pinning its other options; `revision` is the activity revision the person saw.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_specification_automatic_edit_approval(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    value: Option<bool>,
    revision: i64,
) -> Result<EditingActivity, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_specification_automatic_edit_approval(&specification_id, value, revision)
    })
    .await
}

/// Selects the agent mode; the core applies it when existing editing work settles.
#[tauri::command(rename_all = "snake_case")]
pub async fn select_editing_mode(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    mode: EditingMode,
    revision: i64,
) -> Result<EditingActivity, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.select_editing_mode(&specification_id, mode, revision)
    })
    .await
}

/// Pauses the ordered queue after the request that is running.
#[tauri::command(rename_all = "snake_case")]
pub async fn pause_editing_queue(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    revision: i64,
) -> Result<EditingActivity, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.pause_editing_queue(&specification_id, revision)
    })
    .await
}

/// Resumes the queue; with `continue_after_failure` the core first skips the ended requests that
/// hold it.
#[tauri::command(rename_all = "snake_case")]
pub async fn resume_editing_queue(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    revision: i64,
    continue_after_failure: bool,
) -> Result<EditingActivity, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.resume_editing_queue(&specification_id, revision, continue_after_failure)
    })
    .await
}

/// Puts the waiting requests in `job_ids` order; the core refuses an order that places a request
/// before its required result.
#[tauri::command(rename_all = "snake_case")]
pub async fn reorder_editing_queue(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    revision: i64,
    job_ids: Vec<String>,
) -> Result<EditingActivity, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.reorder_editing_queue(&specification_id, revision, job_ids)
    })
    .await
}

/// Withdraws a waiting request (Remove); its posted comment stays in the discussion.
#[tauri::command(rename_all = "snake_case")]
pub async fn cancel_queued_edit(
    launched: State<'_, LaunchedWorkbench>,
    job_id: String,
    version: i64,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| {
        workbench.cancel_queued_edit(&job_id, version)
    })
    .await
}

/// Runs a request that ended without a result again (Retry) under the interface-chosen `new_id`
/// (a UUID): the same input at the same queue position. The core resumes the queue when nothing
/// else holds it and the person did not pause it.
#[tauri::command(rename_all = "snake_case")]
pub async fn retry_editing_job(
    launched: State<'_, LaunchedWorkbench>,
    job_id: String,
    version: i64,
    new_id: String,
) -> Result<EditingActivity, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.retry_editing_job(&job_id, version, &new_id)
    })
    .await
}

/// Starts one eligible waiting Sequential request now, alongside other sessions, keeping its
/// frozen input. The core checks the request's version, prerequisites, a pending mode change,
/// capacity and source fences again.
#[tauri::command(rename_all = "snake_case")]
pub async fn run_queued_edit_now(
    launched: State<'_, LaunchedWorkbench>,
    job_id: String,
    version: i64,
) -> Result<AgentRun, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.run_queued_edit_now(&job_id, version)
    })
    .await
}

/// Chooses the worker context of the next submitted request: Fresh, or Compact where the worker's
/// provider can compact. Starts no provider.
#[tauri::command(rename_all = "snake_case")]
pub async fn next_worker_context(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    revision: i64,
    compact: bool,
) -> Result<EditingActivity, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.next_worker_context(&specification_id, revision, compact)
    })
    .await
}

/// Supersedes a request that has not settled with a revised one under the interface-chosen
/// `new_id` (a UUID), keeping the original version and attribution.
#[tauri::command(rename_all = "snake_case")]
pub async fn revise_queued_edit(
    launched: State<'_, LaunchedWorkbench>,
    job_id: String,
    version: i64,
    queue_revision: i64,
    new_id: String,
    instruction: String,
    requires: Option<String>,
) -> Result<EditingActivity, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.revise_queued_edit(
            &job_id,
            version,
            queue_revision,
            &new_id,
            &instruction,
            requires.as_deref(),
        )
    })
    .await
}

/// The changes a proposal retained, previewed against the current files; changes no source.
#[tauri::command(rename_all = "snake_case")]
pub async fn preview_proposal(
    launched: State<'_, LaunchedWorkbench>,
    proposal_id: String,
) -> Result<ProposalDetail, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.preview_proposal(&proposal_id)
    })
    .await
}
