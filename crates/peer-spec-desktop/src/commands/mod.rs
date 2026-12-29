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
pub(crate) mod app_views;
pub(crate) mod attachments;
pub(crate) mod canvas;
pub(crate) mod catalog;
pub(crate) mod changes;
pub(crate) mod clipboard;
pub(crate) mod collaboration;
pub(crate) mod composer;
pub(crate) mod content;
pub(crate) mod design;
pub(crate) mod diagnostics;
pub(crate) mod dictation;
pub(crate) mod discussions;
pub(crate) mod documents;
pub(crate) mod editing;
pub(crate) mod editing_activity;
pub(crate) mod folders;
pub(crate) mod history;
pub(crate) mod locations;
pub(crate) mod operations;
pub(crate) mod pages;
pub(crate) mod phone;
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
pub(crate) mod updates;
pub(crate) mod usage;
pub(crate) mod window_selection;

// `application_commands!` and `COMMANDS`, the list of every application command, shared with
// `build.rs`.
include!("names.rs");

/// What the end-to-end command log writes before a command's name (`scripts/e2e/` reads it).
const END_TO_END_COMMAND_PREFIX: &str = "peer-spec e2e command: ";

/// Wraps the application's invoke handler with the end-to-end command log.
///
/// In a debug build driven by the end-to-end harness (`web_engine::driven_by_end_to_end_harness`)
/// every application command that reaches this handler, that is, one that passed Tauri's invoke
/// key, Isolation decryption and capability checks, is written to standard error as
/// [`END_TO_END_COMMAND_PREFIX`] and its name, so a scenario can show from the app's log that a
/// frame invoked no command (SPEC-024 T1.4). Names only, never arguments. In any other build or
/// process the handler runs unchanged.
pub(crate) fn with_end_to_end_command_log<R: tauri::Runtime>(
    handler: impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    #[cfg(all(debug_assertions, any(target_os = "windows", target_os = "linux")))]
    let logged = crate::web_engine::driven_by_end_to_end_harness();
    #[cfg(not(all(debug_assertions, any(target_os = "windows", target_os = "linux"))))]
    let logged = false;
    move |invoke| {
        if logged {
            eprintln!("{END_TO_END_COMMAND_PREFIX}{}", invoke.message.command());
        }
        handler(invoke)
    }
}

/// The open workbench, shared so a lane job can own it, or the failure that refused it at launch.
fn workbench(launched: &LaunchedWorkbench) -> Result<Arc<Workbench>, WorkbenchFailure> {
    launched.workbench()
}

fn failure(error: WorkbenchError) -> WorkbenchFailure {
    WorkbenchFailure::from(&error)
}

/// Raw IPC uploads use a big-endian u32 header length, bounded UTF-8 JSON header,
/// and untouched payload. The caller selects its exact header type and payload limits.
fn split_frame<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<(T, &[u8]), WorkbenchError> {
    const MAXIMUM_HEADER_BYTES: usize = 4_096;
    let malformed = |reason: &str| WorkbenchError::InvalidInput(format!("The upload {reason}."));
    let (length, rest) = body
        .split_first_chunk::<4>()
        .ok_or_else(|| malformed("has no header"))?;
    let length = usize::try_from(u32::from_be_bytes(*length))
        .map_err(|_| malformed("has a header that is too long"))?;
    if length > MAXIMUM_HEADER_BYTES || length > rest.len() {
        return Err(malformed("has a header that does not fit"));
    }
    let (header, payload) = rest.split_at(length);
    let header = serde_json::from_slice(header)
        .map_err(|error| malformed(&format!("has a damaged header ({error})")))?;
    Ok((header, payload))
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

    /// The windows a capability file names and the permissions it grants.
    fn capability(json: &str) -> (Vec<String>, Vec<String>) {
        let capability: serde_json::Value =
            serde_json::from_str(json).expect("the capability is JSON");
        let names = |key: &str| {
            capability[key]
                .as_array()
                .unwrap_or_else(|| panic!("the capability lists {key}"))
                .iter()
                .map(|name| name.as_str().expect("a name").to_owned())
                .collect()
        };
        (names("windows"), names("permissions"))
    }

    /// Together the application capabilities grant each declared command exactly once, so a new
    /// command is neither silently denied nor granted without review. Phone access is granted to
    /// the main window alone, never to a discussion window.
    #[test]
    fn the_capabilities_grant_exactly_the_declared_commands() {
        let (_, mut granted) = capability(include_str!("../../capabilities/main.json"));
        let (phone_windows, phone) =
            capability(include_str!("../../capabilities/phone-settings.json"));
        assert_eq!(phone_windows, ["main"]);
        granted.extend(phone);
        let mut declared: Vec<String> = COMMANDS
            .iter()
            .map(|command| format!("allow-{}", command.replace('_', "-")))
            .collect();
        granted.sort();
        declared.sort();
        assert_eq!(granted, declared);
    }
}
