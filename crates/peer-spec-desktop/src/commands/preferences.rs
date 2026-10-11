//! Saved presentation preferences (`presentation.json`), including the catalog orders, the
//! layout and the reading choices, and the reading history (`reading-history.json`).

use peer_spec_core::preferences::{DocumentReading, PresentationPreferences, ReadingHistory};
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

/// The documents read most recently, newest first, with where each was left.
#[tauri::command(rename_all = "snake_case")]
pub async fn reading_history(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<ReadingHistory, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.reading_history()).await
}

/// The last document read in each registered specification, newest first.
#[tauri::command(rename_all = "snake_case")]
pub async fn recent_specifications(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<Vec<DocumentReading>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.recent_specifications()
    })
    .await
}

/// Records where a document was read; the core keeps the newest position per document and
/// forgets the oldest documents beyond its limit.
#[tauri::command(rename_all = "snake_case")]
pub async fn record_document_reading(
    launched: State<'_, LaunchedWorkbench>,
    reading: DocumentReading,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.record_document_reading(reading)
    })
    .await
}
