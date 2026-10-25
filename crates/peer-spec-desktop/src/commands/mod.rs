//! Application commands, one module per feature area (design §7.1). A command only forwards to
//! the core and maps its result; domain rules stay in the core. Every command returns
//! [`peer_spec_core::WorkbenchFailure`] as its error, in the core's wire format (D28), takes its
//! arguments in snake_case (`rename_all = "snake_case"`, D28), and is listed once in `names.rs`,
//! which registers it with Tauri and declares it so the window capabilities gate it.
//!
//! Commands await the core's execution futures on Tauri's async runtime: the job runs on a core
//! lane thread and the command's task is suspended until it settles, so no runtime thread blocks.
//! The core's own admission retry budget applies once; the host adds no second `NotAdmitted`
//! retry (DR-27), and `not_admitted` reaches the interface as a failure it can offer to repeat.
//!
//! The interface's TypeScript types are generated from these signatures' types by [`crate::bindings`]
//! into `desktop/src/generated/`; the typed call wrappers in `desktop/src/ipc/` are written by hand
//! because no tauri-specta release supports Tauri 3 (T2.2 deviation from D27).

use std::sync::Arc;

use peer_spec_core::{
    Cancellation, Lane, OperationId, Workbench, WorkbenchError, WorkbenchFailure, execution,
};

use crate::state::LaunchedWorkbench;

pub(crate) mod agent_runs;
pub(crate) mod agent_settings;
pub(crate) mod app;
pub(crate) mod attachments;
pub(crate) mod catalog;
pub(crate) mod changes;
pub(crate) mod clipboard;
pub(crate) mod collaboration;
pub(crate) mod composer;
pub(crate) mod content;
pub(crate) mod diagnostics;
pub(crate) mod discussions;
pub(crate) mod documents;
pub(crate) mod editing;
pub(crate) mod editing_activity;
pub(crate) mod folders;
pub(crate) mod locations;
pub(crate) mod operations;
pub(crate) mod plugins;
pub(crate) mod preferences;
pub(crate) mod projects;
pub(crate) mod prompts;
pub(crate) mod recovery;
pub(crate) mod references;
pub(crate) mod repositories;
pub(crate) mod review;
pub(crate) mod shutdown;
pub(crate) mod specifications;
pub(crate) mod startup;
pub(crate) mod storage;
pub(crate) mod usage;
pub(crate) mod window_selection;

// `application_commands!` and `COMMANDS`, the list of every application command, shared with
// `build.rs`.
include!("names.rs");

/// The open workbench, shared so a lane job can own it, or the failure that refused it at launch.
fn workbench(launched: &LaunchedWorkbench) -> Result<Arc<Workbench>, WorkbenchFailure> {
    launched.workbench()
}

fn failure(error: WorkbenchError) -> WorkbenchFailure {
    WorkbenchFailure::from(&error)
}

/// Runs `job` on `lane` with the core's admission budget and maps its error.
async fn submit<T, F>(lane: Lane, job: F) -> Result<T, WorkbenchFailure>
where
    T: Send + 'static,
    F: FnOnce(Cancellation) -> Result<T, WorkbenchError> + Send + 'static,
{
    execution::submit(lane, Cancellation::new(), job)
        .await
        .map_err(failure)
}

/// Runs a long, cancellable `job` on `workbench`, registered under the interface-chosen
/// `operation_id`; see `Workbench::run_operation`. `cancel_operation` with the same identifier
/// cancels it.
async fn run_operation<T, F>(
    workbench: Arc<Workbench>,
    lane: Lane,
    operation_id: String,
    job: F,
) -> Result<T, WorkbenchFailure>
where
    T: Send + 'static,
    F: FnOnce(&Workbench, Cancellation) -> Result<T, WorkbenchError> + Send + 'static,
{
    let operation = OperationId::new(operation_id).map_err(failure)?;
    let job_workbench = Arc::clone(&workbench);
    workbench
        .run_operation(lane, operation, move |cancellation| {
            job(&job_workbench, cancellation)
        })
        .await
        .map_err(failure)
}

#[cfg(test)]
mod tests {
    use super::COMMANDS;

    /// The main capability grants exactly the declared commands, so a new command is neither
    /// silently denied nor granted without review.
    #[test]
    fn the_capability_grants_exactly_the_declared_commands() {
        let capability: serde_json::Value =
            serde_json::from_str(include_str!("../../capabilities/main.json"))
                .expect("capabilities/main.json is JSON");
        let mut granted: Vec<String> = capability["permissions"]
            .as_array()
            .expect("the capability lists permissions")
            .iter()
            .map(|permission| permission.as_str().expect("a permission name").to_owned())
            .collect();
        let mut declared: Vec<String> = COMMANDS
            .iter()
            .map(|command| format!("allow-{}", command.replace('_', "-")))
            .collect();
        granted.sort();
        declared.sort();
        assert_eq!(granted, declared);
    }
}
