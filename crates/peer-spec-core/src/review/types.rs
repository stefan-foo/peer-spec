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
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ProposalStatus {
    Pending,
    Accepted,
    Rejected,
    Conflicted,
}

/// Filesystem preparation and recovery are distinct from the proposal's review decision.
///
/// `Preparing` is an operation in flight (or interrupted, until startup classifies it).
/// `RecoveryRequired` holds the specification's source reservation until the user resolves it
/// (see [`SourceRecoveryAction`]). The remaining states are settled and released the reservation:
/// `Applied` (every file installed), `Failed` (no file changed), `Reverted` (installed files were
/// swapped back) and `Abandoned` (released by the user with every file kept as found).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SourceOperationStatus {
    Preparing,
    Applied,
    Failed,
    RecoveryRequired,
    Reverted,
    Abandoned,
}

/// Why an operation needs a decision, which also fixes the actions it offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SourceRecoveryKind {
    /// Some files were installed and others not, or an installed file no longer verifies:
    /// Complete, Revert and Abandon (keep files) apply.
    PartiallyApplied,
    /// The staging directory or the specification folder could not be observed, or a record is
    /// unreadable: only Abandon (keep files) applies.
    Unobservable,
}

impl SourceRecoveryKind {
    /// The resolve actions this kind offers; never empty, so a reservation always has an action.
    pub fn actions(self) -> Vec<SourceRecoveryAction> {
        match self {
            Self::PartiallyApplied => vec![
                SourceRecoveryAction::Complete,
                SourceRecoveryAction::Revert,
                SourceRecoveryAction::Abandon,
            ],
            Self::Unobservable => vec![SourceRecoveryAction::Abandon],
        }
    }
}

/// A user-confirmed resolution of an operation that needs recovery (REQ-049.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SourceRecoveryAction {
    /// Install the remaining files, then settle `Applied`.
    Complete,
    /// Swap every installed file back to its displaced original, then settle `Reverted`.
    Revert,
    /// Release the reservation and keep every file, including staging, exactly as found.
    Abandon,
}

/// Bounded history rows retain the exact immutable version and acceptance-group identity.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProposalSummary {
    pub ordinal: i64,
    pub proposal_id: String,
    pub predecessor_id: Option<String>,
    pub conversation_id: String,
    pub specification_id: String,
    /// Who proposed it. Flattened so that a local run's summary keeps its original `run_id`
    /// field in retained evidence and admission inputs.
    #[serde(flatten)]
    pub origin: ProposalOrigin,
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

/// Where an immutable proposal came from (SPEC-009 design, "Persistence and compatibility").
///
/// Serialized without a tag: a local run is the original `{"run_id": …}` shape of every proposal
/// retained before schema 23, and a peer publication is `{"publication": {…}}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ProposalOrigin {
    /// An agent run on this device (`proposals.run_id`, a real `agent_runs` row).
    LocalRun { run_id: String },
    /// An Editor's agent edit that the host of a shared specification received (D12). No local
    /// run exists; the submitter is authenticated, the agent is the submitter's claim.
    PeerPublication { publication: PeerPublication },
}

impl ProposalOrigin {
    /// The originating local run, `None` for a peer publication.
    pub fn run_id(&self) -> Option<&str> {
        match self {
            Self::LocalRun { run_id } => Some(run_id),
            Self::PeerPublication { .. } => None,
        }
    }

    /// The peer publication, `None` for a local run.
    pub fn publication(&self) -> Option<&PeerPublication> {
        match self {
            Self::LocalRun { .. } => None,
            Self::PeerPublication { publication } => Some(publication),
        }
    }
}

/// The evidence of a peer publication: the authenticated submitter as recorded when the host
/// received it, the agent the submitter claims wrote the edit, and the shared session operation
/// that carried it. Interfaces show the proposer as "‹provider› · ‹person›'s agent"; whoever
/// decides it on this device is the acceptor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PeerPublication {
    /// The submitter (`people.id`), never the own person.
    pub person_id: String,
    /// The submitter's name when the host received the edit.
    pub person_label: String,
    /// Claimed agent provider (stored provider id, for example `codex`).
    pub agent_provider: String,
    /// Claimed agent model.
    pub agent_model: String,
    /// The shared session (UUID) and the submitter's operation (UUID) that carried the edit.
    pub session: String,
    pub operation: String,
}

/// Current proposal versions and remaining affected files of one specification, from one database
/// snapshot. Includes resolved discussions and blocked decisions; excludes superseded versions.
/// File paths come from retained replacements, so discovery never reads canonical source.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct OutstandingProposals {
    pub proposals: Vec<ProposalSummary>,
    pub affected_paths: Vec<String>,
}

/// Exact UTF-8 source preserves line endings; bounded core diffs have presentation authority only.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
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
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProposalBlock {
    pub id: String,
    pub before_start: u64,
    pub before_end: u64,
    pub after_source: String,
    pub rows: Vec<crate::source_diff::ProposalDiffRow>,
}

/// A review reads retained objects even when the canonical folder is unavailable or has changed.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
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
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProposalCurrentFile {
    pub relative_path: String,
    pub bytes: Option<Vec<u8>>,
    pub revision: Option<String>,
}

/// One captured or affected source file: path, content digest, identity and size.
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

/// The planned exchange of one affected file: its parent's identity and the private stage name
/// inside `.peer-spec/<operation ID>/`. Observed identities live in the operation's journal steps.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Exchange {
    pub relative_path: String,
    pub parent_identity: String,
    pub stage_name: String,
}

/// One proposal application: its plan and settled state (`source_operations.journal`).
///
/// The filesystem progress (staging directory, stage files, exchanges, verification, cleanup) is
/// recorded only as append-only `operation_steps` rows (`crate::journal`); this record holds what
/// the steps do not: the plan, the review outcome, diagnostics and the decision state. Its
/// `status` changes only together with the matching settle step and reservation change.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct SourceOperation {
    pub id: String,
    pub proposal_id: String,
    pub specification_id: String,
    pub exchanges: Vec<Exchange>,
    pub status: SourceOperationStatus,
    pub diagnostic: Option<String>,
    /// Present exactly while `status` is `RecoveryRequired`.
    #[serde(default)]
    pub recovery: Option<SourceRecoveryKind>,
    /// Set while removal of app-owned staging is pending after settlement.
    #[serde(default)]
    pub cleanup_diagnostic: Option<String>,
    /// Exact affected-file before/after evidence of this application.
    pub application: SourceApplication,
    /// Residual exact evidence after this decision; None denotes a whole-group decision.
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
        result.inventory = self.application.inventory.clone();
        result.replacements = self.application.replacements.clone();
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
