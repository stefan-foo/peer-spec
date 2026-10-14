//! Native review values expose immutable exact source; only explicit decisions invoke file authority.
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{Lane, review as core};

/// Current outstanding versions and remaining affected files, including resolved discussions.
#[derive(uniffi::Record)]
pub struct OutstandingProposals {
    pub proposals: Vec<ProposalSummary>,
    pub affected_paths: Vec<String>,
}

#[uniffi::export]
impl Workbench {
    /// Reads retained evidence only; source placement and decisions are separate core operations.
    pub async fn outstanding_proposals(
        &self,
        specification_id: String,
    ) -> Result<OutstandingProposals, WorkbenchError> {
        let inner = self.inner.clone();
        let result = run(Lane::Interactive, move |_| {
            inner.outstanding_proposals(&specification_id)
        })
        .await?;
        Ok(OutstandingProposals {
            proposals: result.proposals.into_iter().map(Into::into).collect(),
            affected_paths: result.affected_paths,
        })
    }
}

/// A proposal decision is independent of conversation resolution and source recovery.
#[derive(uniffi::Enum)]
pub enum ProposalStatus {
    Pending,
    Accepted,
    Rejected,
    Conflicted,
}
impl From<core::ProposalStatus> for ProposalStatus {
    fn from(value: core::ProposalStatus) -> Self {
        match value {
            core::ProposalStatus::Pending => Self::Pending,
            core::ProposalStatus::Accepted => Self::Accepted,
            core::ProposalStatus::Rejected => Self::Rejected,
            core::ProposalStatus::Conflicted => Self::Conflicted,
        }
    }
}
/// Native recovery status never treats a database failure as accepted source. `Reverted` and
/// `Abandoned` are settled by the user's recovery actions.
#[derive(uniffi::Enum)]
pub enum SourceOperationStatus {
    Preparing,
    Applied,
    Failed,
    RecoveryRequired,
    Reverted,
    Abandoned,
}
impl From<core::SourceOperationStatus> for SourceOperationStatus {
    fn from(value: core::SourceOperationStatus) -> Self {
        match value {
            core::SourceOperationStatus::Preparing => Self::Preparing,
            core::SourceOperationStatus::Applied => Self::Applied,
            core::SourceOperationStatus::Failed => Self::Failed,
            core::SourceOperationStatus::RecoveryRequired => Self::RecoveryRequired,
            core::SourceOperationStatus::Reverted => Self::Reverted,
            core::SourceOperationStatus::Abandoned => Self::Abandoned,
        }
    }
}
/// Where a proposal came from: a local agent run, or a shared specification member's agent edit
/// received by this host (SPEC-009 D12). Shown as "‹provider› · ‹person›'s agent".
#[derive(uniffi::Enum)]
pub enum ProposalOrigin {
    LocalRun {
        run_id: String,
    },
    PeerPublication {
        person_id: String,
        person_label: String,
        agent_provider: String,
        agent_model: String,
        session: String,
        operation: String,
    },
    /// The inverse of an accepted proposal, composed when a person chose Revert (SPEC-016 DD-05).
    Revert {
        reverted_proposal_id: String,
        actor_person_id: String,
    },
}
impl From<core::ProposalOrigin> for ProposalOrigin {
    fn from(value: core::ProposalOrigin) -> Self {
        match value {
            core::ProposalOrigin::LocalRun { run_id } => Self::LocalRun { run_id },
            core::ProposalOrigin::PeerPublication { publication } => Self::PeerPublication {
                person_id: publication.person_id,
                person_label: publication.person_label,
                agent_provider: publication.agent_provider,
                agent_model: publication.agent_model,
                session: publication.session,
                operation: publication.operation,
            },
            core::ProposalOrigin::Revert {
                reverted_proposal_id,
                actor_person_id,
            } => Self::Revert {
                reverted_proposal_id,
                actor_person_id,
            },
        }
    }
}
/// A paged immutable version row links review back to its originating discussion and origin.
#[derive(uniffi::Record)]
pub struct ProposalSummary {
    pub ordinal: i64,
    pub proposal_id: String,
    pub predecessor_id: Option<String>,
    pub conversation_id: String,
    pub specification_id: String,
    pub origin: ProposalOrigin,
    pub rationale: String,
    pub group_digest: String,
    pub base_revision: String,
    pub affected_paths: Vec<String>,
    pub status: ProposalStatus,
    pub operation_status: Option<SourceOperationStatus>,
    pub diagnostic: Option<String>,
    pub after_message_id: Option<String>,
    /// The message the suggestion follows in its discussion (the core's placement rule: the answer,
    /// else the last message at publication, else the run), for grouping without a presentation read.
    pub placement_message_id: String,
    /// The proposal is pending or conflicted, so decisions may be possible; a decided proposal needs
    /// no presentation read to be shown.
    pub is_outstanding: bool,
}
impl From<core::ProposalSummary> for ProposalSummary {
    fn from(v: core::ProposalSummary) -> Self {
        let placement_message_id = core::presentation::placement_message_id(&v).to_owned();
        let is_outstanding = core::presentation::is_outstanding(v.status);
        Self {
            ordinal: v.ordinal,
            proposal_id: v.proposal_id,
            predecessor_id: v.predecessor_id,
            conversation_id: v.conversation_id,
            specification_id: v.specification_id,
            origin: v.origin.into(),
            rationale: v.rationale,
            group_digest: v.group_digest,
            base_revision: v.base_revision,
            affected_paths: v.affected_paths,
            status: v.status.into(),
            operation_status: v.operation_status.map(Into::into),
            diagnostic: v.diagnostic,
            after_message_id: v.after_message_id,
            placement_message_id,
            is_outstanding,
        }
    }
}
/// The kind of one affected file.
#[derive(uniffi::Enum)]
pub enum ProposalEntryKind {
    Modified,
    Added,
    Deleted,
}
impl From<core::EntryKind> for ProposalEntryKind {
    fn from(value: core::EntryKind) -> Self {
        match value {
            core::EntryKind::Modified => Self::Modified,
            core::EntryKind::Added => Self::Added,
            core::EntryKind::Deleted => Self::Deleted,
        }
    }
}

/// Exact source retains its Unicode and line endings; diff computation is presentation only.
///
/// `kind` says which side exists: an `Added` file has empty before source and revision, a
/// `Deleted` file empty after source and revision (the core reports them as absent).
#[derive(uniffi::Record)]
pub struct ProposalFile {
    pub relative_path: String,
    pub kind: ProposalEntryKind,
    pub before_source: String,
    pub after_source: String,
    pub after_html: Option<String>,
    pub before_revision: String,
    pub after_revision: String,
    /// Set on the `Added` half of a rename: the deleted path whose bytes it carries.
    pub renamed_from: Option<String>,
    pub blocks: Vec<ProposalBlock>,
}
impl From<core::ProposalFile> for ProposalFile {
    fn from(v: core::ProposalFile) -> Self {
        Self {
            relative_path: v.relative_path,
            kind: v.kind.into(),
            before_source: v.before_source.unwrap_or_default(),
            after_source: v.after_source.unwrap_or_default(),
            after_html: v.after_html,
            before_revision: v.before_revision.unwrap_or_default(),
            after_revision: v.after_revision.unwrap_or_default(),
            renamed_from: v.renamed_from,
            blocks: v.blocks.into_iter().map(Into::into).collect(),
        }
    }
}
/// One exact selectable block, with presentation context supplied by the core comparison.
#[derive(uniffi::Record)]
pub struct ProposalBlock {
    pub id: String,
    pub before_start: u64,
    pub before_end: u64,
    pub after_source: String,
    pub rows: Vec<ProposalDiffRow>,
}
impl From<core::ProposalBlock> for ProposalBlock {
    fn from(v: core::ProposalBlock) -> Self {
        Self {
            id: v.id,
            before_start: v.before_start,
            before_end: v.before_end,
            after_source: v.after_source,
            rows: v.rows.into_iter().map(Into::into).collect(),
        }
    }
}

/// Retained comparison content is inspectable after decisions, source divergence and restart.
#[derive(uniffi::Record)]
pub struct ProposalDetail {
    pub summary: ProposalSummary,
    pub files: Vec<ProposalFile>,
    pub current_files: Vec<ProposalCurrentFile>,
    pub acceptance_digest: Option<String>,
    pub changed_paths: Vec<String>,
    pub acceptance_diagnostic: Option<String>,
    pub accepted_block_count: u64,
}
impl From<core::ProposalDetail> for ProposalDetail {
    fn from(v: core::ProposalDetail) -> Self {
        Self {
            summary: v.summary.into(),
            files: v.files.into_iter().map(Into::into).collect(),
            current_files: v.current_files.into_iter().map(Into::into).collect(),
            acceptance_digest: v.acceptance_digest,
            changed_paths: v.changed_paths,
            acceptance_diagnostic: v.acceptance_diagnostic,
            accepted_block_count: v.accepted_block_count,
        }
    }
}
/// Whether an applied proposal can be reverted now (SPEC-016 A5); host-only.
#[derive(uniffi::Enum)]
pub enum Revertibility {
    Revertible,
    Changed { files: Vec<String> },
    MissingEvidence,
    NotApplied,
    Unsettled,
    NotAvailableHere,
}
impl From<core::Revertibility> for Revertibility {
    fn from(value: core::Revertibility) -> Self {
        match value {
            core::Revertibility::Revertible => Self::Revertible,
            core::Revertibility::Changed { files } => Self::Changed { files },
            core::Revertibility::MissingEvidence => Self::MissingEvidence,
            core::Revertibility::NotApplied => Self::NotApplied,
            core::Revertibility::Unsettled => Self::Unsettled,
            core::Revertibility::NotAvailableHere => Self::NotAvailableHere,
        }
    }
}

#[uniffi::export]
impl Workbench {
    pub async fn list_proposals(
        &self,
        conversation_id: String,
        after_ordinal: i64,
    ) -> Result<Vec<ProposalSummary>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.list_proposals(&conversation_id, after_ordinal)
        })
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
    }
    /// Reads the exact newest version, regardless of how much history the native list has loaded.
    pub async fn latest_proposal(
        &self,
        conversation_id: String,
    ) -> Result<Option<ProposalSummary>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.latest_proposal(&conversation_id)
        })
        .await?
        .map(Into::into))
    }
    /// Reads the result of this exact run; an earlier conversation suggestion is never substituted.
    pub async fn agent_run_proposal(
        &self,
        run_id: String,
    ) -> Result<Option<ProposalSummary>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.agent_run_proposal(&run_id)
        })
        .await?
        .map(Into::into))
    }
    /// Computes a current, target-only review, preserving the original proposal's immutable identity.
    pub async fn preview_proposal(
        &self,
        proposal_id: String,
    ) -> Result<ProposalDetail, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.preview_proposal(&proposal_id)
        })
        .await?
        .into())
    }

    /// Accepts only the exact reviewed target bytes; a changed target requires another preview.
    pub async fn accept_reviewed_proposal(
        &self,
        proposal_id: String,
        group_digest: String,
        expected_base_revision: String,
        acceptance_digest: String,
    ) -> Result<ProposalDetail, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.accept_reviewed_proposal(
                &proposal_id,
                &group_digest,
                &expected_base_revision,
                &acceptance_digest,
            )
        })
        .await?
        .into())
    }
    /// Accepts exactly one block from the current reviewed preview.
    pub async fn accept_proposal_block(
        &self,
        proposal_id: String,
        group_digest: String,
        expected_base_revision: String,
        acceptance_digest: String,
        relative_path: String,
        block_id: String,
    ) -> Result<ProposalDetail, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.accept_proposal_block(
                &proposal_id,
                &group_digest,
                &expected_base_revision,
                &acceptance_digest,
                &relative_path,
                &block_id,
            )
        })
        .await?
        .into())
    }

    /// Whether an applied proposal can be reverted now, or why not. Reads only.
    pub async fn proposal_revertibility(
        &self,
        proposal_id: String,
    ) -> Result<Revertibility, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.proposal_revertibility(&proposal_id)
        })
        .await?
        .into())
    }

    /// Publishes the inverse of an applied proposal and accepts it; returns the inverse.
    pub async fn revert_proposal(
        &self,
        proposal_id: String,
    ) -> Result<ProposalDetail, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(
            run(Lane::Mutation, move |_| inner.revert_proposal(&proposal_id))
                .await?
                .into(),
        )
    }

    pub async fn reject_proposal(
        &self,
        proposal_id: String,
        group_digest: String,
        expected_base_revision: String,
    ) -> Result<ProposalDetail, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.reject_proposal(&proposal_id, &group_digest, &expected_base_revision)
        })
        .await?
        .into())
    }
}

/// Retained conflict bytes remain exact even when the external content is not UTF-8.
#[derive(uniffi::Record)]
pub struct ProposalCurrentFile {
    pub relative_path: String,
    pub bytes: Option<Vec<u8>>,
    pub revision: Option<String>,
}
impl From<core::ProposalCurrentFile> for ProposalCurrentFile {
    fn from(value: core::ProposalCurrentFile) -> Self {
        Self {
            relative_path: value.relative_path,
            bytes: value.bytes,
            revision: value.revision,
        }
    }
}

/// Semantic state of one bounded, byte-sensitive proposal diff row.
#[derive(uniffi::Enum)]
pub enum ProposalDiffRowKind {
    Context,
    Removed,
    Added,
}
impl From<peer_spec_core::source_diff::ProposalDiffRowKind> for ProposalDiffRowKind {
    fn from(value: peer_spec_core::source_diff::ProposalDiffRowKind) -> Self {
        match value {
            peer_spec_core::source_diff::ProposalDiffRowKind::Context => Self::Context,
            peer_spec_core::source_diff::ProposalDiffRowKind::Removed => Self::Removed,
            peer_spec_core::source_diff::ProposalDiffRowKind::Added => Self::Added,
        }
    }
}

/// Exact source line terminator retained separately from its displayed text.
#[derive(uniffi::Enum)]
pub enum ProposalDiffLineEnding {
    Lf,
    Crlf,
    None,
}
impl From<peer_spec_core::source_diff::ProposalDiffLineEnding> for ProposalDiffLineEnding {
    fn from(value: peer_spec_core::source_diff::ProposalDiffLineEnding) -> Self {
        match value {
            peer_spec_core::source_diff::ProposalDiffLineEnding::Lf => Self::Lf,
            peer_spec_core::source_diff::ProposalDiffLineEnding::Crlf => Self::Crlf,
            peer_spec_core::source_diff::ProposalDiffLineEnding::None => Self::None,
        }
    }
}

/// One proposal diff row returned to native presentation without source authority.
#[derive(uniffi::Record)]
pub struct ProposalDiffRow {
    pub kind: ProposalDiffRowKind,
    pub before_line_number: Option<u64>,
    pub after_line_number: Option<u64>,
    pub source: String,
    pub line_ending: ProposalDiffLineEnding,
}
impl From<peer_spec_core::source_diff::ProposalDiffRow> for ProposalDiffRow {
    fn from(value: peer_spec_core::source_diff::ProposalDiffRow) -> Self {
        Self {
            kind: value.kind.into(),
            before_line_number: value.before_line_number,
            after_line_number: value.after_line_number,
            source: value.source,
            line_ending: value.line_ending.into(),
        }
    }
}

/// A changed passage of a complete diff with its context rows; `id` is the index of its first row.
#[derive(uniffi::Record)]
pub struct ProposalHunk {
    pub id: u64,
    pub rows: Vec<ProposalDiffRow>,
}
impl From<peer_spec_core::source_diff::ProposalDiffHunk> for ProposalHunk {
    fn from(value: peer_spec_core::source_diff::ProposalDiffHunk) -> Self {
        Self {
            id: value.id,
            rows: value.rows.into_iter().map(Into::into).collect(),
        }
    }
}

/// A bounded proposal diff or an explicit reason to show exact source instead.
#[derive(uniffi::Record)]
pub struct ProposalDiffOutput {
    pub rows: Option<Vec<ProposalDiffRow>>,
    pub hunks: Option<Vec<ProposalHunk>>,
    pub diagnostic: Option<String>,
}
impl From<peer_spec_core::source_diff::ProposalDiffOutput> for ProposalDiffOutput {
    fn from(value: peer_spec_core::source_diff::ProposalDiffOutput) -> Self {
        Self {
            rows: value
                .rows
                .map(|rows| rows.into_iter().map(Into::into).collect()),
            hunks: value
                .hunks
                .map(|hunks| hunks.into_iter().map(Into::into).collect()),
            diagnostic: value.diagnostic,
        }
    }
}

/// Computes presentation-only proposal rows on the bounded native worker pool.
#[uniffi::export]
pub async fn proposal_diff(
    before_source: String,
    after_source: String,
) -> Result<ProposalDiffOutput, WorkbenchError> {
    run(Lane::Interactive, move |_| {
        Ok(peer_spec_core::source_diff::proposal_diff(&before_source, &after_source).into())
    })
    .await
}
