//! How the native app shows one proposal: decision eligibility, transcript and document placement
//! and inert markup. Mapping only: the core owns every rule (`core::review`, presentation module);
//! the interface maps the typed values to controls and text.
use crate::review::ProposalDetail;
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{Lane, review as core};

/// Why a decision cannot be made from the displayed evidence.
#[derive(uniffi::Enum)]
pub enum DecisionBlocker {
    AlreadyDecided,
    SourceOperationPreparing,
    RecoveryRequired,
    NoCurrentPreview,
}
impl From<core::DecisionBlocker> for DecisionBlocker {
    fn from(value: core::DecisionBlocker) -> Self {
        match value {
            core::DecisionBlocker::AlreadyDecided => Self::AlreadyDecided,
            core::DecisionBlocker::SourceOperationPreparing => Self::SourceOperationPreparing,
            core::DecisionBlocker::RecoveryRequired => Self::RecoveryRequired,
            core::DecisionBlocker::NoCurrentPreview => Self::NoCurrentPreview,
        }
    }
}

/// Whether one decision is possible from the displayed evidence.
#[derive(uniffi::Enum)]
pub enum DecisionAvailability {
    Available,
    Blocked { reason: DecisionBlocker },
}
impl From<core::DecisionAvailability> for DecisionAvailability {
    fn from(value: core::DecisionAvailability) -> Self {
        match value {
            core::DecisionAvailability::Available => Self::Available,
            core::DecisionAvailability::Blocked { reason } => Self::Blocked {
                reason: reason.into(),
            },
        }
    }
}

/// The decisions one proposal currently offers. The decision commands revalidate every one.
#[derive(uniffi::Record)]
pub struct ProposalDecisions {
    pub accept_all: DecisionAvailability,
    pub accept_block: DecisionAvailability,
    pub reject: DecisionAvailability,
    pub refresh: DecisionAvailability,
}
impl From<core::ProposalDecisions> for ProposalDecisions {
    fn from(value: core::ProposalDecisions) -> Self {
        Self {
            accept_all: value.accept_all.into(),
            accept_block: value.accept_block.into(),
            reject: value.reject.into(),
            refresh: value.refresh.into(),
        }
    }
}

/// Where a suggestion sits in its discussion's transcript and what its inline controls offer.
#[derive(uniffi::Record)]
pub struct ProposalTranscriptPlacement {
    pub after_message_id: String,
    pub has_following_person_message: bool,
    pub starts_collapsed: bool,
    pub offers_inline_decisions: bool,
}
impl From<core::ProposalTranscriptPlacement> for ProposalTranscriptPlacement {
    fn from(value: core::ProposalTranscriptPlacement) -> Self {
        Self {
            after_message_id: value.after_message_id,
            has_following_person_message: value.has_following_person_message,
            starts_collapsed: value.starts_collapsed,
            offers_inline_decisions: value.offers_inline_decisions,
        }
    }
}

/// One changed passage placed over a source span of the document; `markup` is escaped, inert HTML.
#[derive(uniffi::Record)]
pub struct InlinePassage {
    pub block_id: String,
    pub span_index: u32,
    pub markup: String,
}
impl From<core::InlinePassage> for InlinePassage {
    fn from(value: core::InlinePassage) -> Self {
        Self {
            block_id: value.block_id,
            span_index: value.span_index,
            markup: value.markup,
        }
    }
}

/// Why a file's passages cannot be placed inline in the open document.
#[derive(uniffi::Enum)]
pub enum InlineUnplacedReason {
    NotOutstanding,
    DocumentUnavailable { code: String, message: String },
    WrongDocument,
    StaleRevision,
    SourceMismatch,
    NoChanges,
    WholeFileChange,
    TooManyPassages { count: u64, maximum: u64 },
    NoSourceSpans,
    NoAdjacentSpan { block_id: String },
    MarkupTooLarge { block_id: String },
}
impl From<core::InlineUnplacedReason> for InlineUnplacedReason {
    fn from(value: core::InlineUnplacedReason) -> Self {
        use core::InlineUnplacedReason as Core;
        match value {
            Core::NotOutstanding => Self::NotOutstanding,
            Core::DocumentUnavailable { code, message } => {
                Self::DocumentUnavailable { code, message }
            }
            Core::WrongDocument => Self::WrongDocument,
            Core::StaleRevision => Self::StaleRevision,
            Core::SourceMismatch => Self::SourceMismatch,
            Core::NoChanges => Self::NoChanges,
            Core::WholeFileChange => Self::WholeFileChange,
            Core::TooManyPassages { count, maximum } => Self::TooManyPassages { count, maximum },
            Core::NoSourceSpans => Self::NoSourceSpans,
            Core::NoAdjacentSpan { block_id } => Self::NoAdjacentSpan { block_id },
            Core::MarkupTooLarge { block_id } => Self::MarkupTooLarge { block_id },
        }
    }
}

/// Inline placement of one file's changed passages.
#[derive(uniffi::Enum)]
pub enum InlinePlacement {
    Placed {
        document_revision: String,
        passages: Vec<InlinePassage>,
    },
    Unplaced {
        reason: InlineUnplacedReason,
    },
}
impl From<core::InlinePlacement> for InlinePlacement {
    fn from(value: core::InlinePlacement) -> Self {
        match value {
            core::InlinePlacement::Placed {
                document_revision,
                passages,
            } => Self::Placed {
                document_revision,
                passages: passages.into_iter().map(Into::into).collect(),
            },
            core::InlinePlacement::Unplaced { reason } => Self::Unplaced {
                reason: reason.into(),
            },
        }
    }
}

/// The displayed form of one affected file.
#[derive(uniffi::Record)]
pub struct ProposalFilePresentation {
    pub relative_path: String,
    pub placement: InlinePlacement,
}
impl From<core::ProposalFilePresentation> for ProposalFilePresentation {
    fn from(value: core::ProposalFilePresentation) -> Self {
        Self {
            relative_path: value.relative_path,
            placement: value.placement.into(),
        }
    }
}

/// One proposal as the interface shows it: exact evidence plus every derived rule.
#[derive(uniffi::Record)]
pub struct ProposalPresentation {
    pub detail: ProposalDetail,
    pub decisions: ProposalDecisions,
    pub transcript: ProposalTranscriptPlacement,
    /// One entry per `detail.files`, in the same order.
    pub files: Vec<ProposalFilePresentation>,
    /// The rejected proposal whose edits this one may still contain.
    pub may_contain_rejected: Option<String>,
    /// The change card's file, section, counts and first lines; `None` without files.
    pub overview: Option<ProposalOverview>,
    /// Whether this person may accept or reject it at all (only an Editor of a joined
    /// specification).
    pub may_decide: bool,
}

/// What a change card shows of a proposal (core `ProposalOverview`).
#[derive(uniffi::Record)]
pub struct ProposalOverview {
    pub relative_path: String,
    pub kind: ProposalOverviewKind,
    pub file_count: u64,
    pub section: Vec<String>,
    pub added: u64,
    pub removed: u64,
    pub excerpt: Vec<crate::review::ProposalDiffRow>,
}
/// How the first file of a change card changes (core `ProposalOverviewKind`).
#[derive(uniffi::Enum)]
pub enum ProposalOverviewKind {
    Modified,
    Added,
    Deleted,
    Renamed { from: String },
}
impl From<core::ProposalOverviewKind> for ProposalOverviewKind {
    fn from(value: core::ProposalOverviewKind) -> Self {
        match value {
            core::ProposalOverviewKind::Modified => Self::Modified,
            core::ProposalOverviewKind::Added => Self::Added,
            core::ProposalOverviewKind::Deleted => Self::Deleted,
            core::ProposalOverviewKind::Renamed { from } => Self::Renamed { from },
        }
    }
}
impl From<core::ProposalOverview> for ProposalOverview {
    fn from(value: core::ProposalOverview) -> Self {
        Self {
            relative_path: value.relative_path,
            kind: value.kind.into(),
            file_count: value.file_count,
            section: value.section,
            added: value.added,
            removed: value.removed,
            excerpt: value.excerpt.into_iter().map(Into::into).collect(),
        }
    }
}
impl From<core::ProposalPresentation> for ProposalPresentation {
    fn from(value: core::ProposalPresentation) -> Self {
        Self {
            detail: value.detail.into(),
            decisions: value.decisions.into(),
            transcript: value.transcript.into(),
            files: value.files.into_iter().map(Into::into).collect(),
            may_contain_rejected: value.may_contain_rejected,
            overview: value.overview.map(Into::into),
            may_decide: value.may_decide,
        }
    }
}

#[uniffi::export]
impl Workbench {
    /// Reads one proposal for display: its current preview (retained evidence once decided), the
    /// decisions it offers, its place in the discussion and each affected file's inline
    /// placement. Decisions still go through the decision commands, which revalidate.
    pub async fn proposal_presentation(
        &self,
        proposal_id: String,
    ) -> Result<ProposalPresentation, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.proposal_presentation(&proposal_id)
        })
        .await?
        .into())
    }
}
