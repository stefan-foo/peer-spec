//! Saved presentation preferences (`presentation.json`), including the catalog orders.

use peer_spec_core::preferences::PresentationPreferences;
use peer_spec_core::{Lane, WorkbenchFailure};
use tauri::State;

use super::{submit, workbench};
use crate::state::LaunchedWorkbench;

/// The saved presentation preferences, or the core's initial defaults when none are saved.
#[tauri::command(rename_all = "snake_case")]
pub async fn presentation_preferences(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<PresentationPreferences, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.presentation_preferences()
    })
    .await
}

/// Replaces the saved presentation preferences after the core validates them.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_presentation_preferences(
    launched: State<'_, LaunchedWorkbench>,
    preferences: PresentationPreferences,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_presentation_preferences(preferences)
    })
    .await
}
