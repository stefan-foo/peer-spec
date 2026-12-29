//! Immutable proposal evidence and independent source-operation outcomes.
use serde::{Deserialize, Serialize};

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
    /// The accepted `Revert` proposal that currently undoes this one, set when the summary is
    /// loaded (never part of the retained evidence). `None` when it was never reverted or the
    /// revert was itself reverted.
    #[serde(default)]
    pub reverted_by: Option<String>,
    /// Whether this is a **turn change** (SPEC-035 D5): the change an in-place turn's agent made
    /// directly in the specification's files, recorded `Accepted` when the turn ended. Sealed in
    /// the group digest. Undo, for the whole change or one file, reverses it
    /// ([`crate::Workbench::undo_turn_change`]).
    #[serde(default)]
    pub applied_in_place: bool,
    /// For a turn change, the files an accepted Undo changed back (an Undo that was itself
    /// reverted does not count), sorted; set when the summary is loaded, never part of the
    /// retained evidence. Empty for any other proposal.
    #[serde(default)]
    pub undone_paths: Vec<String>,
}

/// Where an immutable proposal came from (SPEC-009 design, "Persistence and compatibility").
///
/// Serialized without a tag: a local run is the original `{"run_id": …}` shape of every proposal
/// retained before schema 23, a peer publication is `{"publication": {…}}` and a revert is
/// `{"reverted_proposal_id": …, "actor_person_id": …}`. Untagged decoding goes by field names,
/// so no variant's fields overlap another's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ProposalOrigin {
    /// An agent run on this device (`proposals.run_id`, a real `agent_runs` row).
    LocalRun { run_id: String },
    /// An Editor's agent edit that the host of a shared specification received (D12). No local
    /// run exists; the submitter is authenticated, the agent is the submitter's claim.
    PeerPublication { publication: PeerPublication },
    /// The inverse of an accepted proposal, composed from its operation evidence when a person
    /// chose Revert (SPEC-016 DD-05). No run exists; `actor_person_id` is the person who reverted
    /// (`people.id`, `self` for the own person).
    Revert {
        reverted_proposal_id: String,
        actor_person_id: String,
    },
}

impl ProposalOrigin {
    /// The originating local run, `None` for any other origin.
    pub fn run_id(&self) -> Option<&str> {
        match self {
            Self::LocalRun { run_id } => Some(run_id),
            Self::PeerPublication { .. } | Self::Revert { .. } => None,
        }
    }

    /// The peer publication, `None` for any other origin.
    pub fn publication(&self) -> Option<&PeerPublication> {
        match self {
            Self::PeerPublication { publication } => Some(publication),
            Self::LocalRun { .. } | Self::Revert { .. } => None,
        }
    }

    /// The proposal a revert inverts, `None` for any other origin.
    pub fn reverted_proposal_id(&self) -> Option<&str> {
        match self {
            Self::Revert {
                reverted_proposal_id,
                ..
            } => Some(reverted_proposal_id),
            Self::LocalRun { .. } | Self::PeerPublication { .. } => None,
        }
    }

    /// The person the origin names (`proposals.person_id`): a peer publication's submitter or a
    /// revert's actor; `None` for a local run.
    pub(crate) fn person_id(&self) -> Option<&str> {
        match self {
            Self::LocalRun { .. } => None,
            Self::PeerPublication { publication } => Some(&publication.person_id),
            Self::Revert {
                actor_person_id, ..
            } => Some(actor_person_id),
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
///
/// The side a kind lacks is absent, never empty text: an `Added` file has no before source or
/// revision, a `Deleted` file no after source, revision or HTML. An `Added` or `Deleted` file has
/// one whole-file block; both halves of a rename carry the same block (SPEC-016 REQ-104.7).
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProposalFile {
    pub relative_path: String,
    pub kind: EntryKind,
    /// Whether bounded textual before/after source is available. Otherwise the retained bytes
    /// are still included and undoable as a whole file.
    pub text_diff_available: bool,
    pub before_source: Option<String>,
    pub after_source: Option<String>,
    pub after_html: Option<String>,
    pub before_revision: Option<String>,
    pub after_revision: Option<String>,
    /// Set on the `Added` half of a rename: the `Deleted` path whose bytes it carries unchanged.
    pub renamed_from: Option<String>,
    pub blocks: Vec<ProposalBlock>,
}

impl ProposalFile {
    /// The lines this file adds and removes: a modified file's changed rows, every line of an
    /// added or deleted file, none for a rename's added half (a rename changes no line).
    pub(super) fn line_changes(&self) -> LineChanges {
        if !self.text_diff_available {
            return LineChanges::default();
        }
        match self.kind {
            EntryKind::Modified => {
                LineChanges::of_rows(self.blocks.iter().flat_map(|block| &block.rows))
            }
            EntryKind::Added if self.renamed_from.is_some() => LineChanges::default(),
            EntryKind::Added => LineChanges {
                added: line_count(self.after_source.as_deref().unwrap_or_default()),
                removed: 0,
            },
            EntryKind::Deleted => LineChanges {
                added: 0,
                removed: line_count(self.before_source.as_deref().unwrap_or_default()),
            },
        }
    }
}

/// Lines a change adds and removes, as a change card and the held rule count them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct LineChanges {
    pub added: u64,
    pub removed: u64,
}

impl LineChanges {
    /// The added and removed rows of a comparison; context rows count for neither.
    pub(super) fn of_rows<'a>(
        rows: impl IntoIterator<Item = &'a crate::source_diff::ProposalDiffRow>,
    ) -> Self {
        use crate::source_diff::ProposalDiffRowKind;
        rows.into_iter().fold(Self::default(), |mut changes, row| {
            match row.kind {
                ProposalDiffRowKind::Added => changes.added += 1,
                ProposalDiffRowKind::Removed => changes.removed += 1,
                ProposalDiffRowKind::Context => {}
            }
            changes
        })
    }
}

/// The lines of `source`, a final line without a newline counted.
pub(super) fn line_count(source: &str) -> u64 {
    source.split_inclusive('\n').count() as u64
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
    /// How many times the agent tried to fix the problems validators find in this suggestion,
    /// set only once it has used every automatic fix and they still refuse it (SPEC-031 D44).
    pub exhausted_fix_attempts: Option<u32>,
    /// The invariants and rules this suggestion adds, changes or removes, as the validators of
    /// its files report them (SPEC-031 D45). Set only for a pending suggestion whose preview ran
    /// its validators, whether they accept it or not; empty otherwise.
    pub model_changes: Vec<crate::plugins::ModelChange>,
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
pub(crate) struct SourceEntry {
    pub relative_path: String,
    pub digest: String,
    pub identity: String,
    pub size: usize,
}

/// The kind of one affected file (SPEC-016 REQ-101.1). Interfaces name it `ProposalEntryKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename = "ProposalEntryKind")]
pub enum EntryKind {
    Modified,
    Added,
    Deleted,
}

impl EntryKind {
    /// The kind's name, as serialized and as the `proposal-entries-group` digests encode it.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Modified => "Modified",
            Self::Added => "Added",
            Self::Deleted => "Deleted",
        }
    }
}

/// One affected file of a proposal or an application (SPEC-016 A2). Its byte references are
/// content-addressed objects installed before the recording transaction commits. `before_digest`
/// is absent exactly for `Added`, `after_digest` exactly for `Deleted`; a `Deleted` and an `Added`
/// entry with the same digest are presented as a rename.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub relative_path: String,
    pub kind: EntryKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_digest: Option<String>,
}

impl Entry {
    /// A `Modified` entry: the file at `relative_path` changes from `before_digest` to
    /// `after_digest`.
    pub(crate) fn modified(
        relative_path: String,
        before_digest: String,
        after_digest: String,
    ) -> Self {
        Self {
            relative_path,
            kind: EntryKind::Modified,
            before_digest: Some(before_digest),
            after_digest: Some(after_digest),
        }
    }

    /// The before and after digests of a `Modified` entry; any other kind is an inconsistent
    /// record (callers match the kind first, or read evidence that holds only modifications).
    pub(super) fn modified_digests(&self) -> Result<(&str, &str), crate::WorkbenchError> {
        match self.kind {
            EntryKind::Modified => Ok((self.before()?, self.after()?)),
            EntryKind::Added | EntryKind::Deleted => {
                Err(crate::WorkbenchError::RecoveryRequired(format!(
                    "The {} entry {} is not a modification.",
                    self.kind.name(),
                    self.relative_path
                )))
            }
        }
    }

    /// The before digest: present for `Modified` and `Deleted` entries.
    pub(super) fn before(&self) -> Result<&str, crate::WorkbenchError> {
        self.before_digest
            .as_deref()
            .ok_or_else(|| self.missing("before"))
    }

    /// The after digest: present for `Modified` and `Added` entries.
    pub(super) fn after(&self) -> Result<&str, crate::WorkbenchError> {
        self.after_digest
            .as_deref()
            .ok_or_else(|| self.missing("after"))
    }

    fn missing(&self, side: &str) -> crate::WorkbenchError {
        crate::WorkbenchError::RecoveryRequired(format!(
            "The {} entry {} has no {side} digest.",
            self.kind.name(),
            self.relative_path
        ))
    }

    /// Whether the digests present match the kind.
    fn is_well_formed(&self) -> bool {
        match self.kind {
            EntryKind::Modified => self.before_digest.is_some() && self.after_digest.is_some(),
            EntryKind::Added => self.before_digest.is_none() && self.after_digest.is_some(),
            EntryKind::Deleted => self.before_digest.is_some() && self.after_digest.is_none(),
        }
    }
}

/// How a retained proposal stores its affected files; the shape also selects the group digest
/// domain (SPEC-016 A2), so it is kept with the evidence and never changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EvidenceShape {
    /// `replacements`, written before schema 28: every entry is `Modified`.
    Replacements,
    /// `entries` with kinds, written from schema 28.
    Entries,
}

/// Immutable proposal authorship; source operations separately retain accepted blocks and remaining work.
///
/// Stored in `proposals.evidence` as `{summary, root_identity, inventory}` with either
/// `replacements` (rows before schema 28, read as `Modified` entries) or `entries`; a record with
/// neither or both does not decode. Rows are never rewritten.
#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "StoredProposal")]
pub(super) struct Proposal {
    pub summary: ProposalSummary,
    pub root_identity: String,
    pub inventory: Vec<SourceEntry>,
    pub entries: Vec<Entry>,
    /// The files of a turn change that another agent may have changed at the same time, sorted
    /// (`agent::in_place`); Undo asks about them. Empty for any other proposal.
    pub uncertain: Vec<String>,
    pub shape: EvidenceShape,
}

/// The `proposals.evidence` JSON of a [`Proposal`].
#[derive(Serialize, Deserialize)]
struct StoredProposal {
    summary: ProposalSummary,
    root_identity: String,
    inventory: Vec<SourceEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replacements: Option<Vec<Replacement>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    entries: Option<Vec<Entry>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    uncertain: Vec<String>,
}

impl TryFrom<StoredProposal> for Proposal {
    type Error = String;

    fn try_from(stored: StoredProposal) -> Result<Self, String> {
        let (entries, shape) = read_evidence(stored.replacements, stored.entries)?;
        Ok(Self {
            summary: stored.summary,
            root_identity: stored.root_identity,
            inventory: stored.inventory,
            entries,
            uncertain: stored.uncertain,
            shape,
        })
    }
}

impl Serialize for Proposal {
    /// Writes the evidence in the proposal's own shape; a `replacements` proposal holding an
    /// entry that is not `Modified` cannot be written.
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let (replacements, entries) = match self.shape {
            EvidenceShape::Replacements => (
                Some(
                    self.entries
                        .iter()
                        .map(Replacement::try_from)
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(serde::ser::Error::custom)?,
                ),
                None,
            ),
            EvidenceShape::Entries => (None, Some(self.entries.clone())),
        };
        StoredProposal {
            summary: self.summary.clone(),
            root_identity: self.root_identity.clone(),
            inventory: self.inventory.clone(),
            replacements,
            entries,
            uncertain: self.uncertain.clone(),
        }
        .serialize(serializer)
    }
}

/// The affected files of evidence holding exactly one of `replacements` and `entries`.
fn read_evidence(
    replacements: Option<Vec<Replacement>>,
    entries: Option<Vec<Entry>>,
) -> Result<(Vec<Entry>, EvidenceShape), String> {
    match (replacements, entries) {
        (Some(replacements), None) => Ok((
            replacements.into_iter().map(Entry::from).collect(),
            EvidenceShape::Replacements,
        )),
        (None, Some(entries)) => {
            if let Some(entry) = entries.iter().find(|entry| !entry.is_well_formed()) {
                return Err(format!(
                    "the {} entry {} does not carry the digests of its kind",
                    entry.kind.name(),
                    entry.relative_path
                ));
            }
            Ok((entries, EvidenceShape::Entries))
        }
        _ => Err("evidence must hold exactly one of replacements and entries".into()),
    }
}

/// One changed file as evidence recorded before schema 28 stores it: always a modification.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Replacement {
    relative_path: String,
    before_digest: String,
    after_digest: String,
}

impl From<Replacement> for Entry {
    fn from(replacement: Replacement) -> Self {
        Self::modified(
            replacement.relative_path,
            replacement.before_digest,
            replacement.after_digest,
        )
    }
}

impl TryFrom<&Entry> for Replacement {
    type Error = String;

    fn try_from(entry: &Entry) -> Result<Self, String> {
        match (entry.kind, &entry.before_digest, &entry.after_digest) {
            (EntryKind::Modified, Some(before), Some(after)) => Ok(Self {
                relative_path: entry.relative_path.clone(),
                before_digest: before.clone(),
                after_digest: after.clone(),
            }),
            _ => Err(format!(
                "{} is not a modification and has no replacements form",
                entry.relative_path
            )),
        }
    }
}

/// An entry list item as source operations store it: an entry with its kind, or a replacement
/// written before schema 28. Only an item without a `kind` key is read as a replacement, so an
/// entry of an unknown kind is refused instead of being read as a modification.
enum StoredEntry {
    Entry(Entry),
    Replacement(Replacement),
}

impl<'de> Deserialize<'de> for StoredEntry {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let item = serde_json::Value::deserialize(deserializer)?;
        let read = if item.get("kind").is_some() {
            Entry::deserialize(item).map(Self::Entry)
        } else {
            Replacement::deserialize(item).map(Self::Replacement)
        };
        read.map_err(serde::de::Error::custom)
    }
}

/// Reads `SourceOperation.remaining` in either item form.
fn read_remaining<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<Entry>>, D::Error> {
    let Some(items) = Option::<Vec<StoredEntry>>::deserialize(deserializer)? else {
        return Ok(None);
    };
    items
        .into_iter()
        .map(|item| match item {
            StoredEntry::Entry(entry) if entry.is_well_formed() => Ok(entry),
            StoredEntry::Entry(entry) => Err(serde::de::Error::custom(format!(
                "the remaining entry {} does not carry the digests of its kind",
                entry.relative_path
            ))),
            StoredEntry::Replacement(replacement) => Ok(Entry::from(replacement)),
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

/// The planned change of one affected file (SPEC-016 A4): its kind, its parent's identity and the
/// private stage name inside `.peer-spec/<operation ID>/`. Observed identities live in the
/// operation's journal steps.
///
/// Operations recorded before schema 28 hold only modifications and always both names; their
/// journals read with `kind` `Modified`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Exchange {
    pub relative_path: String,
    #[serde(default = "EntryKind::recorded_before_kinds")]
    pub kind: EntryKind,
    /// Absent only for an `Added` file whose parent folder did not exist at admission; the
    /// folder's identity is then its `FolderCreated` row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_identity: Option<String>,
    /// Absent for a `Deleted` file, which stages nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage_name: Option<String>,
}

impl Exchange {
    /// The stage name of a `Modified` or `Added` file.
    pub(super) fn stage(&self) -> Result<&str, crate::WorkbenchError> {
        self.stage_name.as_deref().ok_or_else(|| {
            crate::WorkbenchError::RecoveryRequired(format!(
                "The stage of {} was not planned.",
                self.relative_path
            ))
        })
    }
}

impl EntryKind {
    /// The kind of every exchange journaled before entry kinds existed.
    fn recorded_before_kinds() -> Self {
        Self::Modified
    }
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
    /// Operations recorded before schema 28 list replacements, read as `Modified` entries.
    #[serde(default, deserialize_with = "read_remaining")]
    pub remaining: Option<Vec<Entry>>,
    /// Cumulative confirmed blocks, committed with this operation's source outcome.
    #[serde(default)]
    pub accepted_block_count: u64,
}

/// Exact application evidence is separate from immutable agent authorship and survives recovery.
///
/// Written as `{inventory, entries}`; an operation recorded before schema 28 holds
/// `replacements`, read as `Modified` entries (and written as `entries` when its journal is next
/// saved).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(try_from = "StoredApplication")]
pub(super) struct SourceApplication {
    pub inventory: Vec<SourceEntry>,
    pub entries: Vec<Entry>,
}

/// The journal JSON of a [`SourceApplication`] in either shape.
#[derive(Deserialize)]
struct StoredApplication {
    inventory: Vec<SourceEntry>,
    #[serde(default)]
    replacements: Option<Vec<Replacement>>,
    #[serde(default)]
    entries: Option<Vec<Entry>>,
}

impl TryFrom<StoredApplication> for SourceApplication {
    type Error = String;

    fn try_from(stored: StoredApplication) -> Result<Self, String> {
        let (entries, _) = read_evidence(stored.replacements, stored.entries)?;
        Ok(Self {
            inventory: stored.inventory,
            entries,
        })
    }
}

impl SourceOperation {
    /// Projects journalled application bytes without changing the original proposal record.
    pub(super) fn application_proposal(&self, proposal: &Proposal) -> Proposal {
        let mut result = proposal.clone();
        result.inventory = self.application.inventory.clone();
        result.entries = self.application.entries.clone();
        result
    }
}

/// Frozen refinement references retain immutable objects without copying/rendering them under
/// admission: one entry of the selected proposal with its kind (SPEC-016 REQ-101.1). An `Added`
/// file has no before revision and a `Deleted` file no after revision; references frozen before
/// schema 28 read as `Modified`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RefinementSource {
    pub relative_path: String,
    #[serde(default = "EntryKind::recorded_before_kinds")]
    pub kind: EntryKind,
    #[serde(default)]
    pub before_revision: Option<String>,
    #[serde(default)]
    pub after_revision: Option<String>,
}
/// Selected proposal attribution and exact object references are copied into immutable admission input.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RefinementEvidence {
    pub summary: ProposalSummary,
    pub files: Vec<RefinementSource>,
}
