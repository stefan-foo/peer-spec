//! Immutable proposal evidence and independent source-operation outcomes.
use serde::{Deserialize, Serialize};

/// Agent-authored replacement text references a captured source revision, never an absolute path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedEdit {
    pub relative_path: String,
    pub expected_revision: String,
    pub after_source: String,
}

/// A decision does not resolve its originating conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProposalStatus {
    Pending,
    Accepted,
    Rejected,
    Conflicted,
}

/// Filesystem preparation and recovery are distinct from the proposal's review decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceOperationStatus {
    Preparing,
    Applied,
    Failed,
    RecoveryRequired,
}

/// Bounded history rows retain the exact immutable version and acceptance-group identity.
#[derive(Clone, Debug, Serialize, Deserialize)]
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
    /// Transcript placement; the committed run answer takes precedence over this publication anchor.
    #[serde(default)]
    pub after_message_id: Option<String>,
}

/// Exact UTF-8 source preserves line endings; bounded core diffs have presentation authority only.
#[derive(Clone, Debug, Serialize)]
pub struct ProposalFile {
    pub relative_path: String,
    pub before_source: String,
    pub after_source: String,
    pub after_html: Option<String>,
    pub before_revision: String,
    pub after_revision: String,
    pub blocks: Vec<ProposalBlock>,
}

/// One contiguous line edit in the displayed preview, identified by its exact bytes and offsets.
/// Context rows are presentation only; acceptance revalidates the ID and complete preview digest.
#[derive(Clone, Debug, Serialize)]
pub struct ProposalBlock {
    pub id: String,
    pub before_start: u64,
    pub before_end: u64,
    pub after_source: String,
    pub rows: Vec<crate::source_diff::ProposalDiffRow>,
}

/// A review reads retained objects even when the canonical folder is unavailable or has changed.
#[derive(Clone, Debug, Serialize)]
pub struct ProposalDetail {
    pub summary: ProposalSummary,
    pub files: Vec<ProposalFile>,
    pub current_files: Vec<ProposalCurrentFile>,
    /// Present only for a current, applicable preview; binds the exact target identities and bytes.
    pub acceptance_digest: Option<String>,
    pub changed_paths: Vec<String>,
    pub acceptance_diagnostic: Option<String>,
    pub accepted_block_count: u64,
}

/// First stable conflict observation retains raw bytes, including invalid UTF-8 or an absent file.
#[derive(Clone, Debug, Serialize)]
pub struct ProposalCurrentFile {
    pub relative_path: String,
    pub bytes: Option<Vec<u8>>,
    pub revision: Option<String>,
}

/// Complete captured source inventory, including files the proposal does not edit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SourceEntry {
    pub relative_path: String,
    pub digest: String,
    pub identity: String,
    pub size: usize,
}

/// Immutable proposal authorship; source operations separately retain accepted blocks and remaining work.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Proposal {
    pub summary: ProposalSummary,
    pub root_identity: String,
    pub inventory: Vec<SourceEntry>,
    pub replacements: Vec<Replacement>,
}

/// Byte references are content-addressed objects installed before the proposal transaction commits.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Replacement {
    pub relative_path: String,
    pub before_digest: String,
    pub after_digest: String,
}

/// Durable exchange intent keeps both filesystem identities across an interrupted atomic swap.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Exchange {
    pub relative_path: String,
    pub parent_identity: String,
    pub stage_name: String,
    pub stage_identity: Option<String>,
    #[serde(default)]
    pub cleaned: bool,
}

/// A source reservation remains owned until verified application or an all-before failure.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct SourceOperation {
    pub id: String,
    pub proposal_id: String,
    pub specification_id: String,
    pub root_path: String,
    pub exchanges: Vec<Exchange>,
    pub status: SourceOperationStatus,
    pub diagnostic: Option<String>,
    /// Identity of the private `.peer-spec/<operation ID>` directory; only these operations clean up.
    #[serde(default)]
    pub staging_directory_identity: Option<String>,
    #[serde(default)]
    pub cleanup_complete: bool,
    #[serde(default)]
    pub cleanup_diagnostic: Option<String>,
    /// Current target-only before/after evidence. Older journals retain their full captured inventory.
    #[serde(default)]
    pub application: Option<SourceApplication>,
    /// Residual exact evidence after this decision; None denotes a legacy whole-group decision.
    #[serde(default)]
    pub remaining: Option<Vec<Replacement>>,
    /// Cumulative confirmed blocks, committed with this operation's source outcome.
    #[serde(default)]
    pub accepted_block_count: u64,
}

/// Exact application evidence is separate from immutable agent authorship and survives recovery.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct SourceApplication {
    pub inventory: Vec<SourceEntry>,
    pub replacements: Vec<Replacement>,
}

impl SourceOperation {
    /// Projects journalled application bytes without changing the original proposal record.
    pub(super) fn application_proposal(&self, proposal: &Proposal) -> Proposal {
        let mut result = proposal.clone();
        if let Some(application) = &self.application {
            result.inventory = application.inventory.clone();
            result.replacements = application.replacements.clone();
        }
        result
    }
}

/// Frozen refinement references retain immutable objects without copying/rendering them under admission.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RefinementSource {
    pub relative_path: String,
    pub before_revision: String,
    pub after_revision: String,
}
/// Selected proposal attribution and exact object references are copied into immutable admission input.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RefinementEvidence {
    pub summary: ProposalSummary,
    pub files: Vec<RefinementSource>,
}
