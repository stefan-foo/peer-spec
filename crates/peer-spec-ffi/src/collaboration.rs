//! Optional collaboration capability snapshots and explicit preference changes for native clients.
//! The shared core owns admission, persistence and resource teardown; this boundary starts no resources.
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{Lane, collaboration::lifecycle as core};

/// A fail-closed reason supplied by the shared collaboration lifecycle.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum CollaborationFailure {
    MissingStoredState,
    InvalidStoredState,
    PreferenceWrite,
    GenerationExhausted,
    ComponentShutdown,
}

/// Installation-local lifecycle phase. Only EnabledIdle and Active admit collaboration work.
#[derive(uniffi::Enum)]
pub enum CollaborationPhase {
    Disabled,
    EnabledIdle,
    Active,
    ShuttingDown,
    Failed { reason: CollaborationFailure },
}

/// Current capability state; invalid persisted state has no known generation.
#[derive(uniffi::Record)]
pub struct CollaborationState {
    pub phase: CollaborationPhase,
    pub generation: Option<u64>,
}

#[uniffi::export]
impl Workbench {
    /// Reads local state without provider discovery, identity creation or network activity.
    pub async fn collaboration_state(&self) -> Result<CollaborationState, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| inner.collaboration_state())
            .await?
            .into())
    }

    /// Persists an explicit choice on the control lane, fencing and stopping owned collaboration
    /// before returning. Enabling leaves the installation idle and never resumes network activity.
    pub async fn set_collaboration_enabled(
        &self,
        enabled: bool,
    ) -> Result<CollaborationState, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Control, move |_| {
            inner.set_collaboration_enabled(enabled)
        })
        .await?
        .into())
    }
}

impl From<core::CollaborationState> for CollaborationState {
    fn from(state: core::CollaborationState) -> Self {
        Self {
            generation: state.generation,
            phase: match state.phase {
                core::CollaborationPhase::Disabled => CollaborationPhase::Disabled,
                core::CollaborationPhase::EnabledIdle => CollaborationPhase::EnabledIdle,
                core::CollaborationPhase::Active => CollaborationPhase::Active,
                core::CollaborationPhase::ShuttingDown => CollaborationPhase::ShuttingDown,
                core::CollaborationPhase::Failed(reason) => CollaborationPhase::Failed {
                    reason: match reason {
                        core::CollaborationFailure::MissingStoredState => {
                            CollaborationFailure::MissingStoredState
                        }
                        core::CollaborationFailure::InvalidStoredState => {
                            CollaborationFailure::InvalidStoredState
                        }
                        core::CollaborationFailure::PreferenceWrite => {
                            CollaborationFailure::PreferenceWrite
                        }
                        core::CollaborationFailure::GenerationExhausted => {
                            CollaborationFailure::GenerationExhausted
                        }
                        core::CollaborationFailure::ComponentShutdown => {
                            CollaborationFailure::ComponentShutdown
                        }
                    },
                },
            },
        }
    }
}
