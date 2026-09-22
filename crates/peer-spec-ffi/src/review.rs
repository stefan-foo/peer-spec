//! Native review values expose immutable exact source; only explicit decisions invoke file authority.
use crate::{Workbench, WorkbenchError, dispatch};
use peer_spec_core::{Cancellation, review as core};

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
/// Native recovery status never treats a database failure as accepted source.
#[derive(uniffi::Enum)]
pub enum SourceOperationStatus {
    Preparing,
    Applied,
    Failed,
    RecoveryRequired,
}
impl From<core::SourceOperationStatus> for SourceOperationStatus {
    fn from(value: core::SourceOperationStatus) -> Self {
        match value {
            core::SourceOperationStatus::Preparing => Self::Preparing,
            core::SourceOperationStatus::Applied => Self::Applied,
            core::SourceOperationStatus::Failed => Self::Failed,
            core::SourceOperationStatus::RecoveryRequired => Self::RecoveryRequired,
        }
    }
}
/// A paged immutable version row links review back to its originating discussion and run.
#[derive(uniffi::Record)]
pub struct ProposalSummary {
    pub ordinal: i64,
    pub proposal_id: String,
    pub predecessor_id: Option<String>,
    pub conversation_id: String,
    pub specification_id: String,
    pub run_id: String,
    pub rationale: String,
    pub group_digest: String,
    pub base_revision: String,
    pub affected_paths: Vec<String>,
    pub status: ProposalStatus,
    pub operation_status: Option<SourceOperationStatus>,
    pub diagnostic: Option<String>,
    pub after_message_id: Option<String>,
}
impl From<core::ProposalSummary> for ProposalSummary {
    fn from(v: core::ProposalSummary) -> Self {
        Self {
            ordinal: v.ordinal,
            proposal_id: v.proposal_id,
            predecessor_id: v.predecessor_id,
            conversation_id: v.conversation_id,
            specification_id: v.specification_id,
            run_id: v.run_id,
            rationale: v.rationale,
            group_digest: v.group_digest,
            base_revision: v.base_revision,
            affected_paths: v.affected_paths,
            status: v.status.into(),
            operation_status: v.operation_status.map(Into::into),
            diagnostic: v.diagnostic,
            after_message_id: v.after_message_id,
        }
    }
}
/// Exact source retains its Unicode and line endings; diff computation is presentation only.
#[derive(uniffi::Record)]
pub struct ProposalFile {
    pub relative_path: String,
    pub before_source: String,
    pub after_source: String,
    pub after_html: Option<String>,
    pub before_revision: String,
    pub after_revision: String,
    pub blocks: Vec<ProposalBlock>,
}
impl From<core::ProposalFile> for ProposalFile {
    fn from(v: core::ProposalFile) -> Self {
        Self {
            relative_path: v.relative_path,
            before_source: v.before_source,
            after_source: v.after_source,
            after_html: v.after_html,
            before_revision: v.before_revision,
            after_revision: v.after_revision,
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
#[uniffi::export]
impl Workbench {
    pub async fn list_proposals(
        &self,
        conversation_id: String,
        after_ordinal: i64,
    ) -> Result<Vec<ProposalSummary>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.list_proposals(&conversation_id, after_ordinal)?)
        })?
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
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.latest_proposal(&conversation_id)?)
        })?
        .await?
        .map(Into::into))
    }
    /// Reads the result of this exact run; an earlier conversation suggestion is never substituted.
    pub async fn agent_run_proposal(
        &self,
        run_id: String,
    ) -> Result<Option<ProposalSummary>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.agent_run_proposal(&run_id)?)
        })?
        .await?
        .map(Into::into))
    }
    pub async fn read_proposal(
        &self,
        proposal_id: String,
    ) -> Result<ProposalDetail, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.read_proposal(&proposal_id)?)
        })?
        .await?
        .into())
    }
    /// Names the exact displayed version, digest and base. Cancellation cannot abandon a prepared journal.
    pub async fn accept_proposal(
        &self,
        proposal_id: String,
        group_digest: String,
        expected_base_revision: String,
    ) -> Result<ProposalDetail, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.accept_proposal(&proposal_id, &group_digest, &expected_base_revision)?)
        })?
        .await?
        .into())
    }
    /// Computes a current, target-only review, preserving the original proposal's immutable identity.
    pub async fn preview_proposal(
        &self,
        proposal_id: String,
    ) -> Result<ProposalDetail, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.preview_proposal(&proposal_id)?)
        })?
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
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.accept_reviewed_proposal(
                &proposal_id,
                &group_digest,
                &expected_base_revision,
                &acceptance_digest,
            )?)
        })?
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
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.accept_proposal_block(
                &proposal_id,
                &group_digest,
                &expected_base_revision,
                &acceptance_digest,
                &relative_path,
                &block_id,
            )?)
        })?
        .await?
        .into())
    }

    pub async fn reject_proposal(
        &self,
        proposal_id: String,
        group_digest: String,
        expected_base_revision: String,
    ) -> Result<ProposalDetail, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.reject_proposal(&proposal_id, &group_digest, &expected_base_revision)?)
        })?
        .await?
        .into())
    }
    pub async fn recover_source_review(
        &self,
        specification_id: String,
    ) -> Result<Vec<ProposalSummary>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.recover_source_review(&specification_id)?)
        })?
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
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

/// A bounded proposal diff or an explicit reason to show exact source instead.
#[derive(uniffi::Record)]
pub struct ProposalDiffOutput {
    pub rows: Option<Vec<ProposalDiffRow>>,
    pub diagnostic: Option<String>,
}
impl From<peer_spec_core::source_diff::ProposalDiffOutput> for ProposalDiffOutput {
    fn from(value: peer_spec_core::source_diff::ProposalDiffOutput) -> Self {
        Self {
            rows: value
                .rows
                .map(|rows| rows.into_iter().map(Into::into).collect()),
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
    dispatch(Cancellation::new(), move |_| {
        Ok(peer_spec_core::source_diff::proposal_diff(&before_source, &after_source).into())
    })?
    .await
}
