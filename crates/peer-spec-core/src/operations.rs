//! Interface-cancellable long operations and project-scan supersession (design §3.3; REQ-050.3).
//!
//! An interface names each long command with an [`OperationId`] it chose itself and can cancel it
//! later with [`Workbench::cancel_operation`], which runs on the control lane. The registry maps
//! the identifier to the command's [`Cancellation`] and lane while it runs; the entry is removed
//! when the command settles or its future is dropped. Work checks the token between steps and
//! before its commit, so a cancelled operation commits nothing new and returns
//! [`WorkbenchError::Cancelled`].
//!
//! Long commands: project scans (add or refresh a project, set roots, open a worktree,
//! standalone refresh), storage usage and cleanup, Git fetch, switch and worktree add or delete,
//! provider and skill discovery, skill validation, prompt refinement and document reads.
//!
//! Scan supersession is owned here too, with separate keys for background scans and user
//! mutations of a project:
//!
//! - a newer background scan of a project cancels the older background scan of that project;
//! - a user mutation (saving roots, adding or reopening the project) cancels the project's
//!   background scans and any older user mutation of it;
//! - a background scan never cancels a user mutation, so a refresh cannot cancel a root save;
//! - renaming or removing a project cancels every scan of it;
//! - a branch switch or worktree deletion cancels every scan of a project whose folder lies under
//!   the affected checkout root (component-wise path comparison).
//!
//! Dependencies: execution lanes and the workbench's shared state; nothing depends on this module
//! except the commands that register here.
use crate::execution::{self, Lane, recover_lock};
use crate::{Cancellation, ChangeKind, OperationOutcome, Workbench, WorkbenchError};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Upper bound on an interface-chosen operation identifier, in bytes.
const OPERATION_ID_LIMIT: usize = 128;
/// Cancellations received for identifiers that were not (yet) running, kept so that a cancel that
/// overtakes its own operation's start still cancels it.
const EARLY_CANCELLATIONS: usize = 256;

/// An identifier chosen by the interface for one long operation, unique per request (for example
/// a UUID). Reusing an identifier after a cancel was sent for it cancels the reuse.
///
/// On the interface wire it is a JSON string; deserializing applies the same rules as
/// [`OperationId::new`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct OperationId(String);

impl<'de> serde::Deserialize<'de> for OperationId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(<String as serde::Deserialize>::deserialize(deserializer)?)
            .map_err(serde::de::Error::custom)
    }
}

impl OperationId {
    /// Accepts 1 to 128 bytes without control characters.
    pub fn new(value: impl Into<String>) -> Result<Self, WorkbenchError> {
        let value = value.into();
        if value.is_empty()
            || value.len() > OPERATION_ID_LIMIT
            || value.chars().any(char::is_control)
        {
            return Err(WorkbenchError::InvalidInput(
                "An operation identifier must have 1 to 128 bytes and no control characters."
                    .into(),
            ));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Running operations and scans of one workbench.
///
/// Ownership: part of the workbench's shared state, so run workers and dispatchers see the same
/// registry. Invariant: an identifier maps to at most one running operation; scan entries and
/// operation entries are removed by their registrations' drops.
pub(crate) struct OperationRegistry {
    state: Mutex<RegistryState>,
}

#[derive(Default)]
struct RegistryState {
    active: HashMap<OperationId, ActiveOperation>,
    cancelled_early: VecDeque<OperationId>,
    scans: Vec<ActiveScan>,
    next_scan: u64,
}

struct ActiveOperation {
    cancellation: Cancellation,
    lane: Lane,
}

/// Which supersession key a scan holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScanKind {
    /// A refresh started without a user command, for example after a file-system event.
    Background,
    /// A scan that belongs to a user's change of the project, such as saving its roots.
    UserMutation,
}

struct ActiveScan {
    id: u64,
    kind: ScanKind,
    project_id: String,
    path: PathBuf,
    cancellation: Cancellation,
}

/// A running operation's entry; removed on drop.
pub(crate) struct OperationRegistration<'a> {
    registry: &'a OperationRegistry,
    id: OperationId,
    cancellation: Cancellation,
}

/// A running scan's supersession entry; removed on drop.
pub(crate) struct ScanRegistration<'a> {
    registry: &'a OperationRegistry,
    id: u64,
}

impl OperationRegistry {
    pub(crate) fn new() -> Self {
        Self {
            state: Mutex::new(RegistryState::default()),
        }
    }

    /// Registers a new operation with a fresh token. Refuses an identifier that is still running.
    /// An identifier cancelled before it started is registered already cancelled.
    pub(crate) fn register(
        &self,
        id: OperationId,
        lane: Lane,
    ) -> Result<OperationRegistration<'_>, WorkbenchError> {
        let mut state = recover_lock(&self.state);
        if state.active.contains_key(&id) {
            return Err(WorkbenchError::Conflict(format!(
                "Operation {} is already running.",
                id.as_str()
            )));
        }
        let cancellation = Cancellation::new();
        if let Some(index) = state.cancelled_early.iter().position(|early| *early == id) {
            state.cancelled_early.remove(index);
            cancellation.cancel();
        }
        state.active.insert(
            id.clone(),
            ActiveOperation {
                cancellation: cancellation.clone(),
                lane,
            },
        );
        Ok(OperationRegistration {
            registry: self,
            id,
            cancellation,
        })
    }

    /// Cancels a running operation. Unknown or finished identifiers are accepted, so cancelling
    /// is idempotent; the identifier is remembered in case its operation has not started yet.
    pub(crate) fn cancel(&self, id: &OperationId) {
        let mut state = recover_lock(&self.state);
        match state.active.get(id) {
            Some(operation) => operation.cancellation.cancel(),
            None => {
                if !state.cancelled_early.contains(id) {
                    if state.cancelled_early.len() == EARLY_CANCELLATIONS {
                        state.cancelled_early.pop_front();
                    }
                    state.cancelled_early.push_back(id.clone());
                }
            }
        }
    }

    fn active(&self) -> Vec<(OperationId, Lane)> {
        recover_lock(&self.state)
            .active
            .iter()
            .map(|(id, operation)| (id.clone(), operation.lane))
            .collect()
    }

    /// Registers a scan of `project_id` at `path` under `kind` and cancels the scans it
    /// supersedes (see the module rules). `cancellation` is the scan's own token.
    pub(crate) fn begin_scan(
        &self,
        kind: ScanKind,
        project_id: &str,
        path: &Path,
        cancellation: &Cancellation,
    ) -> ScanRegistration<'_> {
        let mut state = recover_lock(&self.state);
        for scan in state.scans.iter().filter(|scan| {
            scan.project_id == project_id
                && (kind == ScanKind::UserMutation || scan.kind == ScanKind::Background)
        }) {
            scan.cancellation.cancel();
        }
        let id = state.next_scan;
        state.next_scan += 1;
        state.scans.push(ActiveScan {
            id,
            kind,
            project_id: project_id.into(),
            path: path.into(),
            cancellation: cancellation.clone(),
        });
        ScanRegistration { registry: self, id }
    }

    /// Cancels every running scan of `project_id`, background or user.
    pub(crate) fn cancel_project_scans(&self, project_id: &str) {
        for scan in recover_lock(&self.state)
            .scans
            .iter()
            .filter(|scan| scan.project_id == project_id)
        {
            scan.cancellation.cancel();
        }
    }

    /// Cancels every running scan of a project whose folder is `root` or lies under it.
    pub(crate) fn cancel_scans_under(&self, root: &Path) {
        for scan in recover_lock(&self.state)
            .scans
            .iter()
            .filter(|scan| scan.path.starts_with(root))
        {
            scan.cancellation.cancel();
        }
    }
}

impl OperationRegistration<'_> {
    pub(crate) fn cancellation(&self) -> &Cancellation {
        &self.cancellation
    }
}

impl Drop for OperationRegistration<'_> {
    fn drop(&mut self) {
        // Identifiers are unique while running, so the entry under this identifier is ours.
        recover_lock(&self.registry.state).active.remove(&self.id);
    }
}

impl Drop for ScanRegistration<'_> {
    fn drop(&mut self) {
        recover_lock(&self.registry.state)
            .scans
            .retain(|scan| scan.id != self.id);
    }
}

impl Workbench {
    /// Runs a long command under an interface-chosen identifier on `lane`, with the adapter
    /// retry budget of [`execution::submit`]. `job` receives the operation's token and must
    /// check it between steps and before committing. Fails with
    /// [`WorkbenchError::Conflict`] when `operation` is already running.
    ///
    /// When the command settles (after its registration was removed), an `OperationSettled`
    /// notice with its outcome is published, so another interface observing the operation learns
    /// the result without polling. A refused registration publishes nothing.
    pub async fn run_operation<T, F>(
        &self,
        lane: Lane,
        operation: OperationId,
        job: F,
    ) -> Result<T, WorkbenchError>
    where
        T: Send + 'static,
        F: FnOnce(Cancellation) -> Result<T, WorkbenchError> + Send + 'static,
    {
        let operation_id = operation.as_str().to_owned();
        let registration = self.core.operations().register(operation, lane)?;
        let result = execution::submit(lane, registration.cancellation().clone(), job).await;
        drop(registration);
        let outcome = match &result {
            Ok(_) => OperationOutcome::Succeeded,
            Err(WorkbenchError::Cancelled(_)) => OperationOutcome::Cancelled,
            Err(error) => OperationOutcome::Failed {
                code: error.code().to_owned(),
            },
        };
        // No commit belongs to the settlement itself; the command's own commits were published
        // by their writer sections before this point.
        self.core.changes().publish(ChangeKind::OperationSettled {
            operation_id,
            outcome,
        });
        result
    }

    /// Cancels the operation named `operation`, on the control lane. Idempotent: an unknown or
    /// finished identifier succeeds without effect, and an identifier whose operation has not
    /// started yet is cancelled as soon as it starts.
    pub async fn cancel_operation(&self, operation: OperationId) -> Result<(), WorkbenchError> {
        let core = self.core.clone();
        execution::submit(Lane::Control, Cancellation::new(), move |_| {
            core.operations().cancel(&operation);
            Ok(())
        })
        .await
    }

    /// The operations running now, with their lanes, for shutdown preparation and diagnostics.
    pub fn active_operations(&self) -> Vec<(OperationId, Lane)> {
        self.core.operations().active()
    }
}

#[cfg(test)]
mod tests;
