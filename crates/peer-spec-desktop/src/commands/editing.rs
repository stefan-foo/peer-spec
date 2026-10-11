//! The app-wide defaults for agent edits: the approval default (`agent-edits.json`) and the
//! `EditingOptions` the specifications use unless they override them (table `editing_defaults`).
//! The core owns both formats and their validation; these commands only forward its calls on the
//! lane the native app's FFI uses. A save replaces the whole value, so the interface reads the
//! current value, changes one field and saves the result.

use peer_spec_core::agent::scheduling::EditingOptions;
use peer_spec_core::preferences::AgentEditPreferences;
use peer_spec_core::{Lane, WorkbenchFailure};
use tauri::State;

use super::{submit, workbench};
use crate::state::LaunchedWorkbench;

/// The saved approval default for agent edits; explicit review when none is saved.
#[tauri::command(rename_all = "snake_case")]
pub async fn agent_edit_preferences(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<AgentEditPreferences, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.agent_edit_preferences()
    })
    .await
}

/// Replaces the approval default for requests made from now on.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_agent_edit_preferences(
    launched: State<'_, LaunchedWorkbench>,
    preferences: AgentEditPreferences,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_agent_edit_preferences(preferences)
    })
    .await
}

/// The app defaults for how specifications run agent edits.
#[tauri::command(rename_all = "snake_case")]
pub async fn editing_options(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<EditingOptions, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.editing_options()).await
}

/// Validates and replaces the app defaults for jobs submitted from now on; queued jobs keep the
/// choices they were submitted with.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_editing_options(
    launched: State<'_, LaunchedWorkbench>,
    options: EditingOptions,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_editing_options(options)
    })
    .await
}

#[cfg(test)]
mod tests {
    use peer_spec_core::agent::scheduling::{ConflictPolicy, EditingMode, EditingOptions};
    use serde_json::json;

    /// The interface sends the app defaults as JSON in the core's wire format (D28): enums by
    /// their variant names, an absent worker as `null`, and no field dropped silently.
    #[test]
    fn editing_options_use_the_core_wire_format() {
        let options: EditingOptions = serde_json::from_value(json!({
            "default_mode": "SingleWorker", "conflict_policy": "CleanMerge", "fresh_context": true,
            "worker_model": {"provider": "Codex", "model_id": "m"},
            "worker_reasoning": "high", "idle_context_minutes": 60
        }))
        .unwrap();
        assert_eq!(options.default_mode, EditingMode::SingleWorker);
        assert_eq!(options.conflict_policy, ConflictPolicy::CleanMerge);
        assert_eq!(options.idle_context_minutes, Some(60));
        assert!(
            serde_json::from_value::<EditingOptions>(json!({
                "default_mode": "SingleWorker", "conflict_policy": "clean_merge",
                "fresh_context": false, "worker_model": null, "worker_reasoning": null
            }))
            .is_err()
        );
    }
}
