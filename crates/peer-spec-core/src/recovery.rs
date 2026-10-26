//! Recovery blockers: what needs a user decision after a failed or interrupted operation
//! (REQ-049.2–049.4, design §4.2–4.3).
//!
//! Startup recovers each source operation, own change, creation journal, agent run and editing-queue
//! activation independently; one failure becomes a blocker for its specification, project or
//! discussion and never prevents the workbench from opening. Blockers come from two places:
//!
//! - durable records: source operations that hold a reservation and need a decision, and failed
//!   creations of opened projects (owned by `review` and `creation`);
//! - this session's [`RecoveryRegistry`]: records whose recovery could not even record a blocker,
//!   agent runs that could not be recovered, and queues whose activation failed. These are
//!   observations of this process and are reported again by the next launch if they persist.
//!
//! Commands: [`Workbench::recovery_blockers`] (a read), [`Workbench::resolve_source_operation`]
//! (in `review`) and [`Workbench::discard_creation`]. Changes publish `RecoveryChanged` for a
//! specification or `CatalogChanged` for a project's creations.
//!
//! Dependency direction: depends on `review`, `creation` and the core state; nothing depends on
//! it except the workbench entry points.
use crate::review::{SourceRecoveryAction, SourceRecoveryKind};
use crate::{Workbench, WorkbenchError, creation, execution::recover_lock, own_changes, review};
use std::sync::Mutex;

/// What a blocker is attached to.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum RecoveryScope {
    Specification {
        specification_id: String,
    },
    /// A project's failed specification creation (the specification does not exist yet).
    Project {
        project_id: String,
    },
    Discussion {
        conversation_id: String,
    },
}

/// What needs recovery.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum RecoveryBlockerKind {
    /// A proposal application, or a person's own change (`proposal_id` is then `None`), holds
    /// its specification's source reservation.
    SourceOperation {
        operation_id: String,
        proposal_id: Option<String>,
        recovery: SourceRecoveryKind,
    },
    /// A specification creation failed; `destination` is project-relative.
    Creation {
        operation_id: String,
        destination: String,
    },
    /// An agent run could not be recovered at startup; it is retried at the next launch.
    AgentRun { run_id: String },
    /// The specification's editing queue could not be activated after restart.
    QueueActivation,
}

/// A confirmed action that resolves a blocker. Source operations take
/// [`Workbench::resolve_source_operation`] with the matching [`SourceRecoveryAction`]; creations
/// take [`Workbench::discard_creation`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum RecoveryAction {
    Complete,
    Revert,
    /// Abandon (keep files).
    Abandon,
    /// Discard a failed creation.
    Discard,
}

impl From<SourceRecoveryAction> for RecoveryAction {
    fn from(action: SourceRecoveryAction) -> Self {
        match action {
            SourceRecoveryAction::Complete => Self::Complete,
            SourceRecoveryAction::Revert => Self::Revert,
            SourceRecoveryAction::Abandon => Self::Abandon,
        }
    }
}

/// One blocker with the actions it offers. A source reservation and a failed creation always
/// offer at least one action; agent-run and queue-activation blockers are informational (the
/// queue keeps its own Resume control).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RecoveryBlocker {
    pub scope: RecoveryScope,
    pub kind: RecoveryBlockerKind,
    pub diagnostic: String,
    pub actions: Vec<RecoveryAction>,
}

/// An agent run whose recovery failed.
#[derive(Clone, Debug)]
pub(crate) struct RunRecoveryFailure {
    pub run_id: String,
    pub conversation_id: String,
    pub specification_id: Option<String>,
    pub diagnostic: String,
}

/// Recovery facts of this session that have no durable record.
///
/// Ownership: part of the shared core state; filled by startup recovery and by agent recovery at
/// dispatch, read by [`Workbench::recovery_blockers`]. Its lock is a leaf: it is never held while
/// taking another lock.
#[derive(Default)]
pub(crate) struct RecoveryRegistry {
    state: Mutex<RegistryState>,
}

#[derive(Default, Clone)]
pub(crate) struct RegistryState {
    /// (specification, operation, diagnostic) of reservations whose blocker was not recorded.
    pub operations: Vec<(String, String, String)>,
    /// (project, operation, diagnostic) of creations that could not be marked failed.
    pub creations: Vec<(String, String, String)>,
    pub runs: Vec<RunRecoveryFailure>,
    /// (specification, diagnostic) of queues whose activation failed.
    pub activations: Vec<(String, String)>,
}

impl RecoveryRegistry {
    pub(crate) fn new(state: RegistryState) -> Self {
        Self {
            state: Mutex::new(state),
        }
    }

    fn snapshot(&self) -> RegistryState {
        recover_lock(&self.state).clone()
    }

    /// Records (or replaces) a run whose recovery failed. Returns whether this changed the
    /// blocker (a new run or a different diagnostic), so repeated passes publish nothing new.
    pub(crate) fn run_failed(&self, failure: RunRecoveryFailure) -> bool {
        let mut state = recover_lock(&self.state);
        if state
            .runs
            .iter()
            .any(|run| run.run_id == failure.run_id && run.diagnostic == failure.diagnostic)
        {
            return false;
        }
        state.runs.retain(|run| run.run_id != failure.run_id);
        state.runs.push(failure);
        true
    }

    /// Forgets a run that has since been recovered. Returns the blocker it had, when it had one,
    /// so the caller can announce the change.
    pub(crate) fn run_recovered(&self, run_id: &str) -> Option<RunRecoveryFailure> {
        let mut state = recover_lock(&self.state);
        let position = state.runs.iter().position(|run| run.run_id == run_id)?;
        Some(state.runs.remove(position))
    }

    /// Whether startup could not record a blocker for this source operation, which is therefore
    /// known not to be in flight.
    pub(crate) fn unrecorded_operation(&self, operation_id: &str) -> bool {
        recover_lock(&self.state)
            .operations
            .iter()
            .any(|(_, id, _)| id == operation_id)
    }

    /// Records a reservation whose outcome could not be recorded, so that it stays listed with
    /// Abandon (keep files) for the rest of this session.
    pub(crate) fn operation_unrecorded(
        &self,
        specification_id: &str,
        operation_id: &str,
        diagnostic: &str,
    ) {
        let mut state = recover_lock(&self.state);
        state.operations.retain(|(_, id, _)| id != operation_id);
        state.operations.push((
            specification_id.to_owned(),
            operation_id.to_owned(),
            diagnostic.to_owned(),
        ));
    }

    pub(crate) fn operation_resolved(&self, operation_id: &str) {
        recover_lock(&self.state)
            .operations
            .retain(|(_, id, _)| id != operation_id);
    }

    pub(crate) fn unrecorded_creation(&self, operation_id: &str) -> bool {
        recover_lock(&self.state)
            .creations
            .iter()
            .any(|(_, id, _)| id == operation_id)
    }

    /// Drops the activation failure of `specification_id` once its queue was resumed (the queue
    /// runs again, so "could not be restored" no longer holds). Returns whether one was kept.
    pub(crate) fn activation_resolved(&self, specification_id: &str) -> bool {
        let mut state = recover_lock(&self.state);
        let before = state.activations.len();
        state.activations.retain(|(id, _)| id != specification_id);
        state.activations.len() != before
    }

    pub(crate) fn creation_resolved(&self, operation_id: &str) {
        recover_lock(&self.state)
            .creations
            .retain(|(_, id, _)| id != operation_id);
    }
}

impl Workbench {
    /// Every recovery blocker, in a stable order: source operations, creations, agent runs, queue
    /// activations. Reads committed records through the read pool; touches no file.
    pub fn recovery_blockers(&self) -> Result<Vec<RecoveryBlocker>, WorkbenchError> {
        let session = self.core.recovery().snapshot();
        let (sources, own_changes, creations) = {
            let reads = self.core.reads()?;
            (
                review::source_blockers(&reads, &session.operations)?,
                own_changes::blockers(&reads, &session.operations)?,
                creation::blockers(&reads)?,
            )
        };
        let mut blockers = Vec::new();
        for source in sources {
            blockers.push(RecoveryBlocker {
                scope: RecoveryScope::Specification {
                    specification_id: source.specification_id,
                },
                actions: source.kind.actions().into_iter().map(Into::into).collect(),
                kind: RecoveryBlockerKind::SourceOperation {
                    operation_id: source.operation_id,
                    proposal_id: source.proposal_id,
                    recovery: source.kind,
                },
                diagnostic: source.diagnostic,
            });
        }
        // An own change holds the source reservation like an acceptance and takes the same
        // actions through `resolve_source_operation`; it has no proposal.
        for own_change in own_changes {
            blockers.push(RecoveryBlocker {
                scope: RecoveryScope::Specification {
                    specification_id: own_change.specification_id,
                },
                actions: own_change
                    .kind
                    .actions()
                    .into_iter()
                    .map(Into::into)
                    .collect(),
                kind: RecoveryBlockerKind::SourceOperation {
                    operation_id: own_change.operation_id,
                    proposal_id: None,
                    recovery: own_change.kind,
                },
                diagnostic: own_change.diagnostic,
            });
        }
        for creation in creations {
            blockers.push(RecoveryBlocker {
                scope: RecoveryScope::Project {
                    project_id: creation.project_id,
                },
                kind: RecoveryBlockerKind::Creation {
                    operation_id: creation.operation_id,
                    destination: creation.destination,
                },
                diagnostic: creation.diagnostic,
                actions: vec![RecoveryAction::Discard],
            });
        }
        for (project_id, operation_id, diagnostic) in session.creations {
            blockers.push(RecoveryBlocker {
                scope: RecoveryScope::Project { project_id },
                kind: RecoveryBlockerKind::Creation {
                    operation_id,
                    destination: String::new(),
                },
                diagnostic,
                actions: vec![RecoveryAction::Discard],
            });
        }
        for run in session.runs {
            blockers.push(RecoveryBlocker {
                scope: RecoveryScope::Discussion {
                    conversation_id: run.conversation_id,
                },
                kind: RecoveryBlockerKind::AgentRun { run_id: run.run_id },
                diagnostic: run.diagnostic,
                actions: Vec::new(),
            });
        }
        for (specification_id, diagnostic) in session.activations {
            blockers.push(RecoveryBlocker {
                scope: RecoveryScope::Specification { specification_id },
                kind: RecoveryBlockerKind::QueueActivation,
                diagnostic,
                actions: Vec::new(),
            });
        }
        Ok(blockers)
    }

    /// Discards a failed specification creation (REQ-049.3). Its private stage folder is removed
    /// only for journal-owned manifest entries; any other file is kept as found. The
    /// creation then no longer appears as a blocker. Publishes `CatalogChanged`.
    ///
    /// Errors: `Conflict` when the creation is in progress or already settled.
    pub fn discard_creation(&self, operation_id: &str) -> Result<(), WorkbenchError> {
        uuid::Uuid::parse_str(operation_id)
            .map_err(|_| WorkbenchError::InvalidInput("Invalid creation identity.".into()))?;
        let interrupted = self.core.recovery().unrecorded_creation(operation_id);
        creation::discard(&self.core, operation_id, interrupted)?;
        self.core.recovery().creation_resolved(operation_id);
        self.writer()?.publish_catalog()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
