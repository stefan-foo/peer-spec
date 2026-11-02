//! Quit flow commands (T3.5, REQ-046.5): what quitting would interrupt, stopping every agent, and
//! releasing the data directory before the process exits. The core decides what counts as work in
//! flight ([`ShutdownPreparation`] and its predicates); the interface words the warning and asks;
//! the host only forwards and, once the core released the directory, exits.
//!
//! The order: `prepare_shutdown`, the person's
//! confirmation, `stop_all_agents`, the interface saves its drafts, `stop_all_agents` again (a
//! submission admitted meanwhile), then `release_and_quit`. Nothing is inferred from timing: the
//! release waits on the core's own bounded join and reports when a worker has not stopped.
//!
//! SPEC-013 runs the same flow before an update installs (D40, DR-21); it needs no other seam.

use peer_spec_core::agent::ShutdownPreparation;
use peer_spec_core::{Lane, WorkbenchError, WorkbenchFailure};
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, State};

use super::{failure, submit, workbench};
use crate::state::LaunchedWorkbench;

/// What quitting would stop or interrupt, with the core's two answers about it, so that the
/// interface never decides itself whether work is in flight.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct ShutdownReport {
    #[serde(flatten)]
    pub preparation: ShutdownPreparation,
    /// Running turns or editing jobs exist: confirming stops agent sessions and pauses queues
    /// ([`ShutdownPreparation::requires_agent_stop`]).
    pub requires_agent_stop: bool,
    /// Nothing at all is in flight; quitting needs no confirmation
    /// ([`ShutdownPreparation::is_idle`]).
    pub idle: bool,
}

impl From<ShutdownPreparation> for ShutdownReport {
    fn from(preparation: ShutdownPreparation) -> Self {
        Self {
            requires_agent_stop: preparation.requires_agent_stop(),
            idle: preparation.is_idle(),
            preparation,
        }
    }
}

/// Lists what quitting would interrupt, without changing anything (control lane).
#[tauri::command(rename_all = "snake_case")]
pub async fn prepare_shutdown(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<ShutdownReport, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| workbench.prepare_shutdown())
        .await
        .map(ShutdownReport::from)
}

/// Stops every agent for quitting, without waiting (control lane): queues with unsettled jobs are
/// paused, not cancelled, and stay paused after the next launch until resumed.
#[tauri::command(rename_all = "snake_case")]
pub async fn stop_all_agents(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| workbench.stop_all_agents()).await
}

/// Releases the data directory ([`LaunchedWorkbench::release`]) and, once it is released, exits
/// the application. On failure the application keeps running with storage open and the failure
/// is returned, so the interface can offer to keep working or to quit anyway
/// (`quit_application`, whose exit releases the directory regardless).
#[tauri::command(rename_all = "snake_case")]
pub async fn release_and_quit<R: Runtime>(app: AppHandle<R>) -> Result<(), WorkbenchFailure> {
    release_workbench(&app).await?;
    app.exit(0);
    Ok(())
}

/// Releases the data directory ([`LaunchedWorkbench::release`]) without exiting; shared with the
/// update install, which starts its installer instead.
pub(crate) async fn release_workbench<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<(), WorkbenchFailure> {
    let releasing = app.clone();
    // The core's close joins workers within its own bound; it blocks, so it runs off the
    // runtime's threads.
    tauri::async_runtime::spawn_blocking(move || releasing.state::<LaunchedWorkbench>().release())
        .await
        .map_err(|error| failure(WorkbenchError::Unavailable(error.to_string())))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idle() -> ShutdownPreparation {
        ShutdownPreparation {
            running_turns: Vec::new(),
            editing_queues: Vec::new(),
            git_checkouts: Vec::new(),
            source_operations: Vec::new(),
            unsaved_drafts: Vec::new(),
            operations: Vec::new(),
            submissions_in_flight: Vec::new(),
            refinements_in_flight: 0,
        }
    }

    /// The report carries the core's answers unchanged, flattened beside the preparation, so the
    /// interface reads one object in the core's wire format.
    #[test]
    fn the_report_carries_the_cores_answers_beside_the_preparation() {
        let report = ShutdownReport::from(idle());
        assert!(report.idle);
        assert!(!report.requires_agent_stop);

        let mut checkout = idle();
        checkout.git_checkouts.push("/repo".into());
        let report = ShutdownReport::from(checkout);
        assert!(!report.idle, "a Git operation needs a warning");
        assert!(!report.requires_agent_stop, "but stops no agent");

        let json = serde_json::to_value(&report).expect("the report serializes");
        assert_eq!(json["git_checkouts"], serde_json::json!(["/repo"]));
        assert_eq!(json["idle"], serde_json::json!(false));
        assert_eq!(json["requires_agent_stop"], serde_json::json!(false));
    }
}
