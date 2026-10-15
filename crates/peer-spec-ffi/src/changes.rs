//! Change notices for the native app's long-poll; see `core::change_feed`. Mapping only: the core
//! owns publication, sequencing, retention, resynchronization and the wait itself.
use crate::{Workbench, WorkbenchError};
use peer_spec_core as core;
use std::time::Duration;

/// One published change, numbered in publication order. Handle notices in `sequence` order and
/// pass the last handled `sequence` to the next `wait_for_changes`.
#[derive(uniffi::Record)]
pub struct ChangeNotice {
    pub sequence: u64,
    pub kind: ChangeKind,
}

/// What changed; re-read the named state. Versions are committed values that a re-read returns at
/// least.
#[derive(uniffi::Enum)]
pub enum ChangeKind {
    /// Creation review is desktop-only until native adoption; re-read a visible transcript.
    CreationProposalChanged {
        conversation_id: String,
        proposal_id: String,
    },
    CatalogChanged {
        generation: u64,
    },
    DocumentChanged {
        specification_id: String,
        relative_path: String,
        revision: String,
    },
    ConversationChanged {
        conversation_id: String,
        version: u64,
    },
    RunChanged {
        run_id: String,
        version: u64,
    },
    SteeringChanged {
        run_id: String,
        version: u64,
    },
    /// A discussion's follow-ups changed. The native app does not show follow-ups yet
    /// (SPEC-008 D42; see `mac-session.md`).
    FollowUpsChanged {
        conversation_id: String,
        version: u64,
    },
    /// `revision` is the value `editing_queue_revision` returns.
    EditingChanged {
        specification_id: String,
        revision: u64,
    },
    OperationSettled {
        operation_id: String,
        outcome: OperationOutcome,
    },
    /// A long operation reported progress (fetch and branch switch). Not versioned; a later
    /// notice for the same operation supersedes an earlier one.
    OperationProgressed {
        operation_id: String,
        progress: OperationProgress,
    },
    RecoveryChanged {
        specification_id: String,
    },
    /// An application setting was saved; re-read the settings of `area`. Not versioned.
    SettingsChanged {
        area: SettingsArea,
    },
    /// Group or attention changed; re-read the inbox/counts and destination's discussion lists.
    /// Standalone specifications have no project; a later project discussion has no specification.
    DiscussionGroupChanged {
        project_id: Option<String>,
        specification_id: Option<String>,
    },
    /// A provider's account limits changed (SPEC-012); re-read `provider_limits`. Not versioned.
    ProviderLimitsChanged {
        provider: crate::agent::ProviderKind,
    },
    /// A shared specification's presence changed (SPEC-018 ADR-001). Presence is not presented
    /// natively yet, so the app ignores it; it is never a resync (REQ-118.7).
    PresenceChanged {
        specification_id: String,
        version: u64,
    },
    /// Notices were missed; re-read every visible snapshot, then continue from this notice's
    /// sequence.
    Resync,
}

/// The saved settings a `SettingsChanged` notice names.
#[derive(uniffi::Enum)]
pub enum SettingsArea {
    Presentation,
    Agent,
    InlineChatDefaults,
    DiagramRepairDefaults,
    AgentEdits,
    Prompts,
    PromptRefinement,
    Collaboration,
    /// "Let others talk to my agent" and its per-person overrides (SPEC-018 T9).
    AgentTalk,
}

/// How a long operation registered under an interface-chosen identifier settled.
#[derive(uniffi::Enum)]
pub enum OperationOutcome {
    Succeeded,
    Cancelled,
    /// `code` is the stable `WorkbenchError` code.
    Failed {
        code: String,
    },
}

/// One progress sample of a running operation: Git's phase name (English), units done and,
/// once Git counted them, units in the phase.
#[derive(uniffi::Record)]
pub struct OperationProgress {
    pub phase: String,
    pub completed: u64,
    pub total: Option<u64>,
}

impl From<core::ChangeNotice> for ChangeNotice {
    fn from(notice: core::ChangeNotice) -> Self {
        Self {
            sequence: notice.sequence,
            kind: notice.kind.into(),
        }
    }
}

impl From<core::ChangeKind> for ChangeKind {
    fn from(kind: core::ChangeKind) -> Self {
        match kind {
            // Native capability controls follow in the dated mac-session record. Keep the
            // existing Swift enum compilable; its resync refreshes adopted snapshots.
            core::ChangeKind::CollaborationChanged { .. } => Self::Resync,
            // Sharing is not presented natively yet; a resync refreshes adopted snapshots.
            core::ChangeKind::ShareChanged { .. } => Self::Resync,
            core::ChangeKind::PresenceChanged {
                specification_id,
                version,
            } => Self::PresenceChanged {
                specification_id,
                version,
            },
            core::ChangeKind::CatalogChanged { generation } => Self::CatalogChanged { generation },
            core::ChangeKind::DocumentChanged {
                specification_id,
                relative_path,
                revision,
            } => Self::DocumentChanged {
                specification_id,
                relative_path,
                revision,
            },
            core::ChangeKind::ConversationChanged {
                conversation_id,
                version,
            } => Self::ConversationChanged {
                conversation_id,
                version,
            },
            core::ChangeKind::RunChanged { run_id, version } => {
                Self::RunChanged { run_id, version }
            }
            core::ChangeKind::SteeringChanged { run_id, version } => {
                Self::SteeringChanged { run_id, version }
            }
            core::ChangeKind::FollowUpsChanged {
                conversation_id,
                version,
            } => Self::FollowUpsChanged {
                conversation_id,
                version,
            },
            core::ChangeKind::EditingChanged {
                specification_id,
                revision,
            } => Self::EditingChanged {
                specification_id,
                revision,
            },
            core::ChangeKind::OperationSettled {
                operation_id,
                outcome,
            } => Self::OperationSettled {
                operation_id,
                outcome: outcome.into(),
            },
            core::ChangeKind::OperationProgressed {
                operation_id,
                progress,
            } => Self::OperationProgressed {
                operation_id,
                progress: OperationProgress {
                    phase: progress.phase,
                    completed: progress.completed,
                    total: progress.total,
                },
            },
            core::ChangeKind::RecoveryChanged { specification_id } => {
                Self::RecoveryChanged { specification_id }
            }
            core::ChangeKind::SettingsChanged { area } => Self::SettingsChanged {
                area: match area {
                    core::SettingsArea::Presentation => SettingsArea::Presentation,
                    core::SettingsArea::Agent => SettingsArea::Agent,
                    core::SettingsArea::InlineChatDefaults => SettingsArea::InlineChatDefaults,
                    core::SettingsArea::DiagramRepairDefaults => {
                        SettingsArea::DiagramRepairDefaults
                    }
                    core::SettingsArea::AgentEdits => SettingsArea::AgentEdits,
                    core::SettingsArea::Prompts => SettingsArea::Prompts,
                    core::SettingsArea::PromptRefinement => SettingsArea::PromptRefinement,
                    core::SettingsArea::Collaboration => SettingsArea::Collaboration,
                    core::SettingsArea::AgentTalk => SettingsArea::AgentTalk,
                },
            },
            core::ChangeKind::DiscussionGroupChanged {
                project_id,
                specification_id,
            } => Self::DiscussionGroupChanged {
                project_id,
                specification_id,
            },
            core::ChangeKind::CreationProposalChanged {
                conversation_id,
                proposal_id,
            } => Self::CreationProposalChanged {
                conversation_id,
                proposal_id,
            },
            core::ChangeKind::ProviderLimitsChanged { provider } => Self::ProviderLimitsChanged {
                provider: provider.into(),
            },
            core::ChangeKind::Resync => Self::Resync,
        }
    }
}

impl From<core::OperationOutcome> for OperationOutcome {
    fn from(outcome: core::OperationOutcome) -> Self {
        match outcome {
            core::OperationOutcome::Succeeded => Self::Succeeded,
            core::OperationOutcome::Cancelled => Self::Cancelled,
            core::OperationOutcome::Failed { code } => Self::Failed { code },
        }
    }
}

#[uniffi::export]
impl Workbench {
    /// Long-polls for the change notices published after `after_sequence` (the last handled
    /// sequence; start from `latest_change_sequence`). Returns available notices at once, or one
    /// `Resync` when notices were missed; otherwise completes on the next notice, or with an empty
    /// list after `timeout_ms` (at most 600,000). Occupies no core worker or thread while waiting,
    /// so callers loop on it instead of polling.
    pub async fn wait_for_changes(
        &self,
        after_sequence: u64,
        timeout_ms: u64,
    ) -> Result<Vec<ChangeNotice>, WorkbenchError> {
        Ok(self
            .inner
            .wait_for_changes(after_sequence, Duration::from_millis(timeout_ms))
            .await?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// The sequence of the newest change notice (0 before the first). Read it before loading the
    /// visible snapshots, then wait after it.
    pub fn latest_change_sequence(&self) -> u64 {
        self.inner.latest_change_sequence()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_presence_notice_is_its_own_kind_and_never_a_resync() {
        let kind = ChangeKind::from(core::ChangeKind::PresenceChanged {
            specification_id: "s".into(),
            version: 3,
        });
        assert!(matches!(
            kind,
            ChangeKind::PresenceChanged { specification_id, version: 3 } if specification_id == "s"
        ));
    }
}
