//! Recovery blockers and their confirmed actions; see `core::recovery`. Mapping only: the core
//! classifies, journals and settles every operation.
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{self as core, Lane, review};

/// What a blocker is attached to.
#[derive(uniffi::Enum)]
pub enum RecoveryScope {
    Specification {
        specification_id: String,
    },
    /// A project's failed specification creation.
    Project {
        project_id: String,
    },
    Discussion {
        conversation_id: String,
    },
}
impl From<core::RecoveryScope> for RecoveryScope {
    fn from(value: core::RecoveryScope) -> Self {
        match value {
            core::RecoveryScope::Specification { specification_id } => {
                Self::Specification { specification_id }
            }
            core::RecoveryScope::Project { project_id } => Self::Project { project_id },
            core::RecoveryScope::Discussion { conversation_id } => {
                Self::Discussion { conversation_id }
            }
        }
    }
}

/// Why a source operation needs a decision; it fixes the offered actions.
#[derive(uniffi::Enum)]
pub enum SourceRecoveryKind {
    /// Complete, Revert and Abandon (keep files).
    PartiallyApplied,
    /// Abandon (keep files) only.
    Unobservable,
}
impl From<review::SourceRecoveryKind> for SourceRecoveryKind {
    fn from(value: review::SourceRecoveryKind) -> Self {
        match value {
            review::SourceRecoveryKind::PartiallyApplied => Self::PartiallyApplied,
            review::SourceRecoveryKind::Unobservable => Self::Unobservable,
        }
    }
}

/// What needs recovery.
#[derive(uniffi::Enum)]
pub enum RecoveryBlockerKind {
    SourceOperation {
        operation_id: String,
        proposal_id: Option<String>,
        recovery: SourceRecoveryKind,
    },
    /// `destination` is project-relative; empty when the journal could not be read.
    Creation {
        operation_id: String,
        destination: String,
    },
    AgentRun {
        run_id: String,
    },
    QueueActivation,
}
impl From<core::RecoveryBlockerKind> for RecoveryBlockerKind {
    fn from(value: core::RecoveryBlockerKind) -> Self {
        match value {
            core::RecoveryBlockerKind::SourceOperation {
                operation_id,
                proposal_id,
                recovery,
            } => Self::SourceOperation {
                operation_id,
                proposal_id,
                recovery: recovery.into(),
            },
            core::RecoveryBlockerKind::Creation {
                operation_id,
                destination,
            } => Self::Creation {
                operation_id,
                destination,
            },
            core::RecoveryBlockerKind::AgentRun { run_id } => Self::AgentRun { run_id },
            core::RecoveryBlockerKind::QueueActivation => Self::QueueActivation,
        }
    }
}

/// A confirmed action that resolves a blocker: Complete, Revert and Abandon go to
/// `resolve_source_operation`, Discard to `discard_creation`.
#[derive(uniffi::Enum)]
pub enum RecoveryAction {
    Complete,
    Revert,
    Abandon,
    Discard,
}
impl From<core::RecoveryAction> for RecoveryAction {
    fn from(value: core::RecoveryAction) -> Self {
        match value {
            core::RecoveryAction::Complete => Self::Complete,
            core::RecoveryAction::Revert => Self::Revert,
            core::RecoveryAction::Abandon => Self::Abandon,
            core::RecoveryAction::Discard => Self::Discard,
        }
    }
}

/// A resolve action for a source operation.
#[derive(uniffi::Enum)]
pub enum SourceRecoveryAction {
    Complete,
    Revert,
    /// Abandon (keep files).
    Abandon,
}
impl From<SourceRecoveryAction> for review::SourceRecoveryAction {
    fn from(value: SourceRecoveryAction) -> Self {
        match value {
            SourceRecoveryAction::Complete => Self::Complete,
            SourceRecoveryAction::Revert => Self::Revert,
            SourceRecoveryAction::Abandon => Self::Abandon,
        }
    }
}

/// One blocker; an empty `actions` list is informational.
#[derive(uniffi::Record)]
pub struct RecoveryBlocker {
    pub scope: RecoveryScope,
    pub kind: RecoveryBlockerKind,
    pub diagnostic: String,
    pub actions: Vec<RecoveryAction>,
}
impl From<core::RecoveryBlocker> for RecoveryBlocker {
    fn from(value: core::RecoveryBlocker) -> Self {
        Self {
            scope: value.scope.into(),
            kind: value.kind.into(),
            diagnostic: value.diagnostic,
            actions: value.actions.into_iter().map(Into::into).collect(),
        }
    }
}

#[uniffi::export]
impl Workbench {
    /// Every recovery blocker. Re-read after `RecoveryChanged` or `CatalogChanged`.
    pub async fn recovery_blockers(&self) -> Result<Vec<RecoveryBlocker>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| inner.recovery_blockers())
            .await?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// Resolves a source operation's blocker with a confirmed action.
    pub async fn resolve_source_operation(
        &self,
        operation_id: String,
        action: SourceRecoveryAction,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            inner.resolve_source_operation(&operation_id, action.into())
        })
        .await
    }

    /// Discards a failed specification creation.
    pub async fn discard_creation(&self, operation_id: String) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            inner.discard_creation(&operation_id)
        })
        .await
    }
}
