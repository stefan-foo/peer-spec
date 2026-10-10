//! Recovery blockers (REQ-049.2–049.4, REQ-048.8): what needs a person's decision after an
//! interrupted or failed operation, and the confirmed actions that settle it. The core owns every
//! rule: startup classifies each operation on its own (one failure becomes a blocker for its
//! specification, project or discussion and never keeps the workbench from opening), it decides
//! which actions a blocker offers (Complete, Revert and Abandon for a partly applied source change,
//! including the Windows state between moving a target aside and installing its stage; Abandon
//! alone for one it cannot observe; Discard for a failed creation), and it revalidates the files
//! before acting. These commands only forward on the lane the native app's FFI uses: the read on
//! the interactive lane, the actions on the mutation lane. Actions publish `RecoveryChanged` or
//! `CatalogChanged`; nothing here polls.

use peer_spec_core::review::SourceRecoveryAction;
use peer_spec_core::{Lane, RecoveryBlocker, WorkbenchFailure};
use tauri::State;

use super::{submit, workbench};
use crate::state::LaunchedWorkbench;

/// Every recovery blocker, in the core's stable order. Reading touches no file.
#[tauri::command(rename_all = "snake_case")]
pub async fn recovery_blockers(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<Vec<RecoveryBlocker>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.recovery_blockers()).await
}

/// Resolves a source operation's blocker with the person's confirmed action. The core refuses an
/// action the blocker does not offer, or one a changed file makes unsafe, and keeps the blocker.
#[tauri::command(rename_all = "snake_case")]
pub async fn resolve_source_operation(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
    action: SourceRecoveryAction,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.resolve_source_operation(&operation_id, action)
    })
    .await
}

/// Discards a failed specification creation after the person confirmed it.
#[tauri::command(rename_all = "snake_case")]
pub async fn discard_creation(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.discard_creation(&operation_id)
    })
    .await
}
