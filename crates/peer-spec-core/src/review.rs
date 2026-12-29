//! Immutable discussion proposals and exact-byte acceptance. Provider output supplies suggestions;
//! this module owns the review decision, retained evidence, and durable source reservation.
mod blocks;
pub(crate) mod creation;
mod file_replacement;
mod held;
mod persistence;
pub mod presentation;
mod preview;
mod relocation;
mod revert;
mod source_changes;
mod staging;
mod types;
use crate::agent::workspace::WorkspaceNote;
use crate::collaboration::share::{RemoteEdit, RemoteEditKind};
use crate::spec_path::SpecPath;
use crate::{
    Cancellation, CoreState, Workbench, WorkbenchError, agent::AgentRun, files, storage::Store,
};
pub use creation::{
    CreationProposalDetail, CreationProposalFile, CreationProposalStatus, CreationProposalSummary,
};
pub use held::HeldReason;
pub(crate) use held::upgrade_to_33;
pub use presentation::{
    DecisionAvailability, DecisionBlocker, InlinePassage, InlinePlacement, InlineUnplacedReason,
    MAXIMUM_INLINE_PASSAGES, OutsideFile, OverviewFile, ProposalDecisions,
    ProposalFilePresentation, ProposalOverview, ProposalOverviewKind, ProposalPresentation,
    ProposalTranscriptPlacement,
};
pub use revert::{Revertibility, TurnUndo, UndoChoices};
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use std::collections::HashSet;
use types::*;
pub(crate) use types::{Entry, RefinementEvidence, SourceEntry};
pub use types::{
    EntryKind, OutstandingProposals, PeerPublication, ProposalBlock, ProposalCurrentFile,
    ProposalDetail, ProposalFile, ProposalOrigin, ProposalStatus, ProposalSummary,
    SourceOperationStatus, SourceRecoveryAction, SourceRecoveryKind,
};
pub(crate) const SCHEMA: &str = persistence::SCHEMA;
pub(crate) use blocks::rename_pairs;
pub(crate) use file_replacement::{
    FileReplacement, Outcome as ReplacementOutcome, ReplacementState,
};
pub(crate) use persistence::{object as read_object, upgrade_to_23, upgrade_to_28};
pub(crate) use source_changes::publish_recovery;

/// The captured manifest's relevant fields are decoded without assigning authority to provider text.
#[derive(Deserialize)]
struct RunManifest {
    /// None in a project discussion's capture, which never publishes an edit proposal.
    #[serde(default)]
    specification_id: Option<String>,
    conversation_id: String,
    action: crate::agent::AgentAction,
}

impl Workbench {
    /// Returns up to fifty version rows in stable creation order, independent of current navigation.
    pub fn list_proposals(
        &self,
        conversation_id: &str,
        after_ordinal: i64,
    ) -> Result<Vec<ProposalSummary>, WorkbenchError> {
        if after_ordinal < 0 {
            return Err(WorkbenchError::InvalidInput(
                "Invalid proposal history cursor.".into(),
            ));
        }
        let state = self.writer()?;
        crate::conversations::required_conversation(&state.store.connection, conversation_id)?;
        let mut query = state.store.connection.prepare(
            "SELECT id FROM proposals WHERE conversation_id=?1 AND ordinal>?2 ORDER BY ordinal LIMIT 50",
        )?;
        let ids = query
            .query_map(params![conversation_id, after_ordinal], |r| {
                r.get::<_, String>(0)
            })?
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter()
            .map(|id| Ok(persistence::load(&state.store.connection, &id)?.summary))
            .collect()
    }

    /// Returns the newest version in this discussion, independently of the history page cursor.
    pub fn latest_proposal(
        &self,
        conversation_id: &str,
    ) -> Result<Option<ProposalSummary>, WorkbenchError> {
        let state = self.writer()?;
        crate::conversations::required_conversation(&state.store.connection, conversation_id)?;
        let id: Option<String> = state
            .store
            .connection
            .query_row(
                "SELECT id FROM proposals WHERE conversation_id=?1 ORDER BY ordinal DESC LIMIT 1",
                [conversation_id],
                |row| row.get(0),
            )
            .optional()?;
        id.map(|id| Ok(persistence::load(&state.store.connection, &id)?.summary))
            .transpose()
    }

    /// Returns only the proposal committed atomically with this run's final answer, if any.
    /// No result yet and a completed answer without suggestions both return None; inspect run status.
    pub fn agent_run_proposal(
        &self,
        run_id: &str,
    ) -> Result<Option<ProposalSummary>, WorkbenchError> {
        let state = self.writer()?;
        let exists: bool = state.store.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_runs WHERE id=?1)",
            [run_id],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(WorkbenchError::InvalidInput(
                "Agent run is unavailable.".into(),
            ));
        }
        let id: Option<String> = state
            .store
            .connection
            .query_row(
                "SELECT proposal_id FROM agent_result_receipts WHERE run_id=?1",
                [run_id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        id.map(|id| Ok(persistence::load(&state.store.connection, &id)?.summary))
            .transpose()
    }

    /// Loads exact retained bytes, even after rejection or an external source edit.
    pub fn read_proposal(&self, proposal_id: &str) -> Result<ProposalDetail, WorkbenchError> {
        self.proposal_detail(proposal_id)
    }

    /// Previews current affected files without modifying canonical source. Conflicts remain inspectable.
    /// Records come from the read pool; source and object files are read with nothing held.
    pub fn preview_proposal(&self, proposal_id: &str) -> Result<ProposalDetail, WorkbenchError> {
        self.proposal_preview(proposal_id)
    }

    /// Accepts captured bytes only. Changed target content requires a current reviewed preview.
    pub fn accept_proposal(
        &self,
        proposal_id: &str,
        group_digest: &str,
        expected_base_revision: &str,
    ) -> Result<ProposalDetail, WorkbenchError> {
        self.accept_review(
            proposal_id,
            group_digest,
            expected_base_revision,
            None,
            None,
        )
    }

    /// Applies the exact current preview. Subsequent target changes require refreshed review;
    /// unrelated files never invalidate acceptance. Prepared journals finish through recovery.
    pub fn accept_reviewed_proposal(
        &self,
        proposal_id: &str,
        group_digest: &str,
        expected_base_revision: &str,
        acceptance_digest: &str,
    ) -> Result<ProposalDetail, WorkbenchError> {
        self.accept_review(
            proposal_id,
            group_digest,
            expected_base_revision,
            Some(acceptance_digest),
            None,
        )
    }

    /// Applies one exact displayed block, leaving all other changes pending.
    pub fn accept_proposal_block(
        &self,
        proposal_id: &str,
        group_digest: &str,
        expected_base_revision: &str,
        acceptance_digest: &str,
        relative_path: &str,
        block_id: &str,
    ) -> Result<ProposalDetail, WorkbenchError> {
        self.accept_review(
            proposal_id,
            group_digest,
            expected_base_revision,
            Some(acceptance_digest),
            Some((relative_path, block_id)),
        )
    }

    fn accept_review(
        &self,
        proposal_id: &str,
        group_digest: &str,
        expected_base_revision: &str,
        acceptance_digest: Option<&str>,
        block: Option<(&str, &str)>,
    ) -> Result<ProposalDetail, WorkbenchError> {
        let accepted = accept_review(
            &self.core,
            proposal_id,
            group_digest,
            expected_base_revision,
            acceptance_digest,
            block,
        )?;
        {
            let state = self.writer()?;
            crate::agent::scheduling::settle_mode_transition(&state.store, &accepted)?;
            publish_decision(&state, &accepted)?;
        }
        self.proposal_preview(proposal_id)
    }

    /// Records rejection without changing files or the discussion's open/resolved state.
    pub fn reject_proposal(
        &self,
        proposal_id: &str,
        group_digest: &str,
        expected_base_revision: &str,
    ) -> Result<ProposalDetail, WorkbenchError> {
        {
            let state = self.writer()?;
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            if let Some(specification_id) = record_rejection(
                &state,
                &transaction,
                proposal_id,
                group_digest,
                expected_base_revision,
            )? {
                transaction.commit()?;
                crate::agent::scheduling::settle_mode_transition(&state.store, &specification_id)?;
                publish_decision(&state, &specification_id)?;
            }
        }
        self.proposal_detail(proposal_id)
    }

    /// Builds a retained proposal's detail: records through the read pool, then object files with
    /// no connection held.
    fn proposal_detail(&self, proposal_id: &str) -> Result<ProposalDetail, WorkbenchError> {
        let (proposal, records) = {
            let reads = self.core.reads()?;
            (
                persistence::load(&reads, proposal_id)?,
                persistence::DetailRecords::read(&reads, proposal_id)?,
            )
        };
        persistence::detail(self.core.directory(), proposal, records)
    }

    /// Builds a current preview: records through the read pool, then source and object files with
    /// no connection held.
    fn proposal_preview(&self, proposal_id: &str) -> Result<ProposalDetail, WorkbenchError> {
        let (proposal, records, previous) = {
            let reads = self.core.reads()?;
            (
                persistence::load(&reads, proposal_id)?,
                persistence::DetailRecords::read(&reads, proposal_id)?,
                persistence::operation(&reads, proposal_id)?,
            )
        };
        let row = crate::specification(&self.core.catalog(), &proposal.summary.specification_id)?;
        preview::detail(&self.core, previous, records, proposal, &row.path)
    }

    /// The specification and affected entries of a retained proposal in any status, read
    /// through the read pool; the entries' objects are read with [`read_object`]. A proposal
    /// that is not retained is [`WorkbenchError::Unavailable`].
    pub(crate) fn proposal_entries(
        &self,
        proposal_id: &str,
    ) -> Result<(String, Vec<Entry>), WorkbenchError> {
        let proposal = persistence::load(&*self.core.reads()?, proposal_id)?;
        Ok((proposal.summary.specification_id, proposal.entries))
    }
}

/// The summary (with `reverted_by`) and affected entries of retained proposal `proposal_id`, read
/// on `connection`; their objects are read with [`read_object`]. A proposal that is not retained
/// is [`WorkbenchError::Unavailable`].
pub(crate) fn proposal_record(
    connection: &rusqlite::Connection,
    proposal_id: &str,
) -> Result<(ProposalSummary, Vec<Entry>), WorkbenchError> {
    let proposal = persistence::load(connection, proposal_id)?;
    Ok((proposal.summary, proposal.entries))
}

/// Only a Request edit capture of the run's own discussion and specification publishes source
/// changes; Ask and handoff runs never do (SPEC-016 D16).
fn require_edit_origin(manifest: &RunManifest, run: &AgentRun) -> Result<(), WorkbenchError> {
    if manifest.action.intent != crate::agent::AgentActionIntent::RequestEdit {
        return Err(WorkbenchError::Conflict(
            "Only a Request edit action can publish proposed source changes.".into(),
        ));
    }
    if manifest.specification_id != run.specification_id
        || manifest.conversation_id != run.conversation_id
    {
        return Err(WorkbenchError::RecoveryRequired(
            "Proposal origin differs from its retained capture.".into(),
        ));
    }
    Ok(())
}

/// The longest proposal rationale, in bytes.
pub(crate) const RATIONALE_LIMIT: usize = 64 * 1024;

/// A proposal an agent turn derived from its workspace (SPEC-016 DD-03), ready for
/// [`publish_derived`]. Its after objects were installed by the derivation and its before
/// objects when the workspace was synchronized.
pub(crate) struct DerivedPublication {
    pub run_id: String,
    /// The output identity frozen in the run's capture.
    pub proposal_id: String,
    /// Decided by the core (D17), never by the agent's result.
    pub predecessor_id: Option<String>,
    pub rationale: String,
    /// The specification root's identity the workspace base was read under.
    pub root_identity: String,
    /// The base entries of the `Modified` and `Deleted` targets, sorted by path.
    pub inventory: Vec<SourceEntry>,
    /// Sorted by path.
    pub entries: Vec<Entry>,
}

/// Publishes a derived proposal inside the caller's output commit transaction, after the run's
/// completed snapshot was saved there. The run must be a completed (or applying) Request edit run
/// of a live discussion whose capture verifies; a predecessor must be an earlier version in the
/// same discussion. Returns the proposal identity; an identical existing proposal is reconciled,
/// a different one is refused (`Conflict`).
pub(crate) fn publish_derived(
    connection: &rusqlite::Connection,
    publication: DerivedPublication,
) -> Result<String, WorkbenchError> {
    let DerivedPublication {
        run_id,
        proposal_id,
        predecessor_id,
        rationale,
        root_identity,
        inventory,
        entries,
    } = publication;
    uuid::Uuid::parse_str(&proposal_id)
        .map_err(|_| WorkbenchError::InvalidInput("A proposal needs a UUID identity.".into()))?;
    if rationale.trim().is_empty()
        || rationale.len() > RATIONALE_LIMIT
        || entries.is_empty()
        || entries.len() > files::INVENTORY_LIMIT
    {
        return Err(WorkbenchError::Limit(
            "A proposal needs a rationale and 1–2,000 changed files.".into(),
        ));
    }
    let run: AgentRun = serde_json::from_str(&connection.query_row(
        "SELECT snapshot FROM agent_runs WHERE id=?1",
        [&run_id],
        |r| r.get::<_, String>(0),
    )?)?;
    crate::conversations::deletion::require_live(connection, &run.conversation_id)?;
    require_publishable(&run)?;
    let (manifest, digest) = connection.query_row(
        "SELECT manifest,digest FROM agent_captures WHERE run_id=?1",
        [&run_id],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    )?;
    if files::digest(manifest.as_bytes()) != digest || digest != run.capture.digest()? {
        return Err(WorkbenchError::RecoveryRequired(
            "The originating run capture failed verification.".into(),
        ));
    }
    require_edit_origin(&serde_json::from_str(&manifest)?, &run)?;
    if let Some(id) = &predecessor_id {
        let earlier = persistence::load(connection, id)?;
        if earlier.summary.conversation_id != run.conversation_id || id == &proposal_id {
            return Err(WorkbenchError::InvalidInput(
                "A revised proposal must follow an earlier version in this discussion.".into(),
            ));
        }
    }
    let proposal = Proposal {
        summary: ProposalSummary {
            ordinal: 0,
            proposal_id: proposal_id.clone(),
            predecessor_id,
            conversation_id: run.conversation_id.clone(),
            specification_id: run.require_specification()?.to_owned(),
            origin: ProposalOrigin::LocalRun { run_id },
            rationale,
            group_digest: String::new(),
            base_revision: base_revision(&inventory),
            affected_paths: Vec::new(),
            status: ProposalStatus::Pending,
            operation_status: None,
            diagnostic: None,
            after_message_id: last_message(connection, &run.conversation_id)?,
            reverted_by: None,
            applied_in_place: false,
            undone_paths: Vec::new(),
        },
        root_identity,
        inventory,
        entries,
        uncertain: Vec::new(),
        shape: EvidenceShape::Entries,
    };
    insert_proposal(connection, proposal)?;
    Ok(proposal_id)
}

/// A turn change (SPEC-035 D5) ready for [`publish_turn_change`]: what an in-place turn's agent
/// changed in the specification's files, compared with the snapshot taken before the turn. Its
/// before objects were installed by the snapshot and its after objects by the comparison.
pub(crate) struct TurnChangePublication {
    pub run_id: String,
    /// The output identity frozen in the run's capture.
    pub proposal_id: String,
    pub rationale: String,
    /// The specification root's identity the snapshot was read under.
    pub root_identity: String,
    /// The snapshot entries of the `Modified` and `Deleted` targets, sorted by path.
    pub inventory: Vec<SourceEntry>,
    /// Sorted by path; 1–2,000 entries, or none when `outside_changed`.
    pub entries: Vec<Entry>,
    /// The entries another agent may have changed at the same time, sorted.
    pub uncertain: Vec<String>,
    /// Whether the turn changed files outside the specification, which its run lists: such a
    /// turn is recorded with no entries when it changed nothing in the specification, so its card
    /// and review list those files.
    pub outside_changed: bool,
}

/// Records a turn change inside the caller's transaction, after the run's terminal save: the
/// proposal, `Accepted` at once because its files are already written; an integration receipt
/// (the run's change was integrated without review, which the design view's Applied bar reads);
/// the run's result receipt naming it, when the run committed a result; and one local history
/// entry per changed text file. Returns its summary. An identical retained change is reconciled;
/// a different one under the same identity is refused (`Conflict`).
///
/// Errors: `Limit` without a rationale or with no or too many entries; the discussion was deleted
/// (`Conflict`); the run is not a specification discussion's run (`InvalidInput`).
pub(crate) fn publish_turn_change(
    connection: &rusqlite::Connection,
    directory: &std::path::Path,
    publication: TurnChangePublication,
) -> Result<ProposalSummary, WorkbenchError> {
    let TurnChangePublication {
        run_id,
        proposal_id,
        rationale,
        root_identity,
        inventory,
        entries,
        uncertain,
        outside_changed,
    } = publication;
    uuid::Uuid::parse_str(&proposal_id)
        .map_err(|_| WorkbenchError::InvalidInput("A proposal needs a UUID identity.".into()))?;
    if rationale.trim().is_empty()
        || rationale.len() > RATIONALE_LIMIT
        || (entries.is_empty() && !outside_changed)
        || entries.len() > files::INVENTORY_LIMIT
    {
        return Err(WorkbenchError::Limit(
            "A turn change needs a rationale and 1–2,000 changed files.".into(),
        ));
    }
    let run: AgentRun = serde_json::from_str(&connection.query_row(
        "SELECT snapshot FROM agent_runs WHERE id=?1",
        [&run_id],
        |r| r.get::<_, String>(0),
    )?)?;
    crate::conversations::deletion::require_live(connection, &run.conversation_id)?;
    let proposal = Proposal {
        summary: ProposalSummary {
            ordinal: 0,
            proposal_id: proposal_id.clone(),
            predecessor_id: None,
            conversation_id: run.conversation_id.clone(),
            specification_id: run.require_specification()?.to_owned(),
            origin: ProposalOrigin::LocalRun {
                run_id: run_id.clone(),
            },
            rationale,
            group_digest: String::new(),
            base_revision: base_revision(&inventory),
            affected_paths: Vec::new(),
            status: ProposalStatus::Pending,
            operation_status: None,
            diagnostic: None,
            after_message_id: last_message(connection, &run.conversation_id)?,
            reverted_by: None,
            applied_in_place: true,
            undone_paths: Vec::new(),
        },
        root_identity,
        inventory,
        entries,
        uncertain,
        shape: EvidenceShape::Entries,
    };
    let entries = proposal.entries.clone();
    let retained: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM proposals WHERE id=?1)",
        [&proposal_id],
        |r| r.get(0),
    )?;
    insert_proposal(connection, proposal)?;
    if !retained {
        persistence::set_status_on(connection, &proposal_id, ProposalStatus::Accepted)?;
        connection.execute(
            "INSERT OR IGNORE INTO agent_integration_receipts(run_id,proposal_id,satisfied)
             VALUES(?1,?2,0)",
            params![run_id, proposal_id],
        )?;
        connection.execute(
            "UPDATE agent_result_receipts SET proposal_id=?2 WHERE run_id=?1 AND proposal_id IS NULL",
            params![run_id, proposal_id],
        )?;
        let summary = persistence::load(connection, &proposal_id)?.summary;
        crate::local_history::record_agent_changes(connection, directory, &summary, &entries)?;
    }
    Ok(persistence::load(connection, &proposal_id)?.summary)
}

/// The files the turn change of run `run_id` holds, each with the digest it left there (`None`:
/// deleted); empty when the run has none.
pub(crate) fn turn_change_results(
    connection: &rusqlite::Connection,
    run_id: &str,
) -> Result<std::collections::BTreeMap<String, Option<String>>, WorkbenchError> {
    let mut query = connection.prepare(
        "SELECT json_extract(entry.value,'$.relative_path'),
                json_extract(entry.value,'$.after_digest')
         FROM proposals p, json_each(p.evidence,'$.entries') entry
         WHERE p.run_id=?1 AND json_extract(p.evidence,'$.summary.applied_in_place')",
    )?;
    Ok(query
        .query_map([run_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?)
}

/// The copy file Keep this writes (SPEC-024 D36): `path` of the agent's copy, which must still
/// hold the bytes of digest `expected`, rewritten to `bytes`.
pub(crate) struct KeptCopyFile<'b> {
    pub path: SpecPath,
    pub expected: String,
    pub bytes: &'b [u8],
}

/// Publishes the version of pending local-run proposal `revised` that Keep this re-derived from
/// the agent's copy (SPEC-024 D36): rewrites `kept`'s file of context `context_id`'s copy
/// ([`crate::agent::workspace::replace_copy_file`]) and publishes `entries` in place of the
/// proposal's own under a new identity that names it as predecessor, with its run, rationale,
/// root identity and inventory, recording in the same transaction that the copy carries it
/// ([`crate::agent::workspace::record_revision`]). Publishes the editing and discussion notices.
/// Returns the new version's summary.
///
/// The copy is rewritten under the writer, after the proposal and the workspace record are
/// checked and before anything is recorded: no turn can be admitted to the copy meanwhile, and a
/// refused check leaves the copy untouched.
///
/// Errors: `Conflict` when `revised` is no longer the pending current version or the context's
/// copy no longer carries it (also while a turn holds it); the refusals of [`publish_derived`]
/// and of the rewrite.
pub(crate) fn publish_kept_variation(
    core: &CoreState,
    revised: &str,
    context_id: &str,
    kept: KeptCopyFile<'_>,
    entries: Vec<Entry>,
) -> Result<ProposalSummary, WorkbenchError> {
    let state = core.writer()?;
    let transaction = rusqlite::Transaction::new_unchecked(
        &state.store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    let earlier = persistence::load(&transaction, revised)?;
    if !carried_proposal(&transaction, revised)?.pending {
        return Err(WorkbenchError::Conflict(
            "This result changed. Look at it again.".into(),
        ));
    }
    let ProposalOrigin::LocalRun { run_id } = earlier.summary.origin else {
        return Err(WorkbenchError::Conflict(
            "Only your agent’s variations can be kept here.".into(),
        ));
    };
    crate::agent::workspace::require_carries(&transaction, context_id, revised)?;
    let written = crate::agent::workspace::replace_copy_file(
        core.directory(),
        context_id,
        &kept.path,
        &kept.expected,
        kept.bytes,
    )?;
    let revision = publish_derived(
        &transaction,
        DerivedPublication {
            run_id,
            proposal_id: uuid::Uuid::new_v4().to_string(),
            predecessor_id: Some(revised.to_owned()),
            rationale: earlier.summary.rationale,
            root_identity: earlier.root_identity,
            inventory: earlier.inventory,
            entries,
        },
    )?;
    crate::agent::workspace::record_revision(
        &transaction,
        context_id,
        revised,
        &revision,
        written,
    )?;
    let summary = persistence::load(&transaction, &revision)?.summary;
    transaction.commit()?;
    crate::agent::scheduling::publish_editing(&state, &summary.specification_id)?;
    crate::conversations::publish_changed(&state, &summary.conversation_id)?;
    Ok(summary)
}

/// What a turn's derivation needs to know about the proposal its workspace carried (SPEC-016
/// DD-03 step 5).
pub(crate) struct CarriedProposal {
    pub conversation_id: String,
    /// Pending, and no later version of its discussion revises it.
    pub pending: bool,
    pub rejected: bool,
    pub entries: Vec<Entry>,
}

/// Reads the decision state and entries of a workspace's carried proposal.
pub(crate) fn carried_proposal(
    connection: &rusqlite::Connection,
    proposal_id: &str,
) -> Result<CarriedProposal, WorkbenchError> {
    let proposal = persistence::load(connection, proposal_id)?;
    let revised = has_revision(connection, &proposal.summary)?;
    Ok(CarriedProposal {
        pending: proposal.summary.status == ProposalStatus::Pending && !revised,
        rejected: proposal.summary.status == ProposalStatus::Rejected,
        conversation_id: proposal.summary.conversation_id,
        entries: proposal.entries,
    })
}

fn has_revision(
    connection: &rusqlite::Connection,
    summary: &ProposalSummary,
) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM proposals WHERE conversation_id=?1 AND predecessor_id=?2)",
        params![summary.conversation_id, summary.proposal_id],
        |row| row.get(0),
    )?)
}

fn require_publishable(run: &AgentRun) -> Result<(), WorkbenchError> {
    // A stopped turn keeps the edits it made as a suggestion (`agent::output::commit_stopped`).
    if !matches!(
        run.status,
        crate::agent::AgentRunStatus::Completed
            | crate::agent::AgentRunStatus::Applying
            | crate::agent::AgentRunStatus::Stopped
    ) {
        return Err(WorkbenchError::Conflict(
            "Only a confirmed completed or stopped run can publish a proposal.".into(),
        ));
    }
    Ok(())
}

/// The bounds of a peer's agent edit ([`prepare_peer_publication`]): a rationale and 1–2,000
/// files within the 4 MiB result limit.
fn require_peer_edit_bounds(rationale: &str, edits: &[RemoteEdit]) -> Result<(), WorkbenchError> {
    if rationale.trim().is_empty()
        || rationale.len() > RATIONALE_LIMIT
        || edits.is_empty()
        || edits.len() > files::INVENTORY_LIMIT
        || serde_json::to_vec(edits)?.len() + rationale.len() > 4 * 1024 * 1024
    {
        return Err(WorkbenchError::Limit(
            "A proposal needs a rationale and 1–2,000 edits within the 4 MiB result limit.".into(),
        ));
    }
    Ok(())
}

/// The path of one file of a peer's agent edit ([`prepare_peer_publication`]): a specification
/// path of a replaceable text kind, edited once per proposal. Spellings of one path (`./a.md`,
/// `a.md`) are one file: `edited` holds the canonical paths, which the proposal records. A peer
/// never changes agent instruction files: the host's own agents would load them as trusted
/// instructions in their next turn.
fn peer_edit_path(
    relative_path: &str,
    edited: &mut HashSet<SpecPath>,
) -> Result<SpecPath, WorkbenchError> {
    let path = SpecPath::parse(relative_path)?;
    if crate::agent::repository::is_agent_instruction_path(&path) {
        return Err(WorkbenchError::InvalidInput(
            "Agent instruction files cannot be changed by other people.".into(),
        ));
    }
    if !edited.insert(path.clone()) {
        return Err(WorkbenchError::InvalidInput(
            "Overlapping replacements must be one coherent edit per file.".into(),
        ));
    }
    if !files::is_editable_text(relative_path) {
        return Err(WorkbenchError::InvalidInput(
            "Proposal replacements support Markdown, configuration text, design files, stylesheets, scripts and SVG images.".into(),
        ));
    }
    Ok(path)
}

/// Checks a peer's replacement of `before` (whose digest is `before_digest`) by `after_source`
/// and installs the after object: both UTF-8 without null bytes, within the text limit, and
/// changed. Returns the `Modified` entry ([`prepare_peer_publication`]).
fn peer_replacement(
    objects: &crate::storage::ObjectStore,
    relative_path: String,
    before_digest: &str,
    before: &[u8],
    after_source: &str,
) -> Result<Entry, WorkbenchError> {
    require_text(before)?;
    let after_digest = install_text(objects, after_source)?;
    if after_digest == before_digest {
        return Err(WorkbenchError::InvalidInput(
            "A proposal replacement must change the captured bytes.".into(),
        ));
    }
    Ok(Entry::modified(
        relative_path,
        before_digest.to_owned(),
        after_digest,
    ))
}

/// Refuses bytes that are not proposal text: UTF-8 without null bytes, within the text limit.
fn require_text(bytes: &[u8]) -> Result<(), WorkbenchError> {
    if bytes.len() as u64 > files::TEXT_LIMIT
        || std::str::from_utf8(bytes).is_err()
        || bytes.contains(&0)
    {
        return Err(WorkbenchError::InvalidEncoding(
            "Proposal text must be UTF-8 without null bytes and within 2 MiB per file.".into(),
        ));
    }
    Ok(())
}

/// Checks `source` as proposal text and installs it as an object; returns its digest.
fn install_text(
    objects: &crate::storage::ObjectStore,
    source: &str,
) -> Result<String, WorkbenchError> {
    require_text(source.as_bytes())?;
    let digest = files::digest(source.as_bytes());
    objects.install(&digest, source.as_bytes())?;
    Ok(digest)
}

/// A peer's agent edit checked against the host's current files and with its objects installed,
/// ready for [`publish_peer_prepared`] (SPEC-009 D12).
pub(crate) struct PreparedPeerProposal {
    specification_id: String,
    rationale: String,
    root_identity: String,
    inventory: Vec<SourceEntry>,
    entries: Vec<Entry>,
}

/// The outcome of checking a peer's agent edit against the host's current files.
pub(crate) enum PeerPreparation {
    Ready(PreparedPeerProposal),
    /// A file the edit touched differs from the base the edit was made from (or is absent): the
    /// edit is out of date and nothing was recorded.
    Stale,
}

/// Prepares a peer's agent edit of the host's own specification without the writer: the same
/// bounds, path and text rules as a local run's proposal, checked per entry kind (SPEC-016
/// REQ-106.3). A `Modified` or `Deleted` file's base digest (the file on the submitter's side)
/// must equal the current file's digest, and an `Added` file must not exist (except as the other
/// letter case of a file the same edit deletes); any failed check makes the whole edit `Stale`.
/// The current bytes of the `Modified` and `Deleted` files become the proposal's base inventory.
///
/// Errors: an edit whose fields do not match its kind (`InvalidInput`), bounds (`Limit`), text
/// rules (`InvalidEncoding`).
pub(crate) fn prepare_peer_publication(
    core: &CoreState,
    specification_id: &str,
    rationale: &str,
    edits: &[RemoteEdit],
) -> Result<PeerPreparation, WorkbenchError> {
    require_peer_edit_bounds(rationale, edits)?;
    let row = crate::specification(&core.catalog(), specification_id)?;
    let root_identity = crate::storage::spec_identity(&*core.reads()?, specification_id)?;
    let root = files::open_root(std::path::Path::new(&row.path), Some(&root_identity))?;
    let objects = core.objects();
    let mut edited = HashSet::new();
    let mut inventory = Vec::with_capacity(edits.len());
    let mut entries = Vec::with_capacity(edits.len());
    for edit in edits {
        let path = peer_edit_path(&edit.relative_path, &mut edited)?;
        let relative_path = path.as_str().to_owned();
        let base = match (edit.kind, &edit.base_digest, &edit.after_source) {
            (RemoteEditKind::Added, None, Some(after_source)) => {
                let exists = match files::open_relative(&root, &path, false) {
                    Err(WorkbenchError::NotFound(_)) => false,
                    Err(error) => return Err(error),
                    Ok(_) => true,
                };
                let renamed = edits.iter().any(|deleted| {
                    deleted.kind == RemoteEditKind::Deleted
                        && SpecPath::parse(&deleted.relative_path).is_ok_and(|deleted| {
                            deleted.same_entry(&path, crate::platform::NameCase::Insensitive)
                        })
                });
                if exists && !renamed {
                    return Ok(PeerPreparation::Stale);
                }
                entries.push(Entry {
                    relative_path,
                    kind: EntryKind::Added,
                    before_digest: None,
                    after_digest: Some(install_text(objects, after_source)?),
                });
                continue;
            }
            (RemoteEditKind::Modified, Some(base), Some(_))
            | (RemoteEditKind::Deleted, Some(base), None) => base,
            _ => {
                return Err(WorkbenchError::InvalidInput(format!(
                    "The edit of {} does not carry the fields of its kind.",
                    edit.relative_path
                )));
            }
        };
        let cancellation = Cancellation::new();
        if files::inventory_entry(&root, &path, &cancellation)?.is_none() {
            return Ok(PeerPreparation::Stale);
        }
        let current = files::read_verified_file_with_cancellation(
            &root,
            &path,
            files::TEXT_LIMIT,
            &cancellation,
        )?;
        let digest = files::digest(&current.bytes);
        if &digest != base {
            return Ok(PeerPreparation::Stale);
        }
        objects.install(&digest, &current.bytes)?;
        entries.push(match &edit.after_source {
            Some(after_source) => peer_replacement(
                objects,
                relative_path.clone(),
                &digest,
                &current.bytes,
                after_source,
            )?,
            None => {
                require_text(&current.bytes)?;
                Entry {
                    relative_path: relative_path.clone(),
                    kind: EntryKind::Deleted,
                    before_digest: Some(digest.clone()),
                    after_digest: None,
                }
            }
        });
        inventory.push(SourceEntry {
            relative_path,
            digest,
            identity: current.identity,
            size: current.bytes.len(),
        });
    }
    inventory.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    entries.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    Ok(PeerPreparation::Ready(PreparedPeerProposal {
        specification_id: specification_id.to_owned(),
        rationale: rationale.to_owned(),
        root_identity,
        inventory,
        entries,
    }))
}

/// Records a prepared peer edit as a pending `PeerPublication` proposal in the discussion
/// `conversation_id`, inside the caller's open writer transaction (the host's command
/// transaction). Reusing a proposal identity reconciles only the identical publication.
pub(crate) fn publish_peer_prepared(
    connection: &rusqlite::Connection,
    prepared: PreparedPeerProposal,
    proposal_id: &str,
    conversation_id: &str,
    publication: PeerPublication,
) -> Result<(), WorkbenchError> {
    uuid::Uuid::parse_str(proposal_id)
        .map_err(|_| WorkbenchError::InvalidInput("A proposal needs a UUID identity.".into()))?;
    crate::conversations::deletion::require_live(connection, conversation_id)?;
    let owner: Option<String> = connection.query_row(
        "SELECT specification_id FROM conversations WHERE id=?1",
        [conversation_id],
        |row| row.get(0),
    )?;
    if owner.as_deref() != Some(prepared.specification_id.as_str()) {
        return Err(WorkbenchError::InvalidInput(
            "An agent edit belongs to a discussion of its specification.".into(),
        ));
    }
    insert_proposal(
        connection,
        Proposal {
            summary: ProposalSummary {
                ordinal: 0,
                proposal_id: proposal_id.to_owned(),
                predecessor_id: None,
                conversation_id: conversation_id.to_owned(),
                specification_id: prepared.specification_id,
                origin: ProposalOrigin::PeerPublication { publication },
                rationale: prepared.rationale,
                group_digest: String::new(),
                base_revision: base_revision(&prepared.inventory),
                affected_paths: Vec::new(),
                status: ProposalStatus::Pending,
                operation_status: None,
                diagnostic: None,
                after_message_id: last_message(connection, conversation_id)?,
                reverted_by: None,
                applied_in_place: false,
                undone_paths: Vec::new(),
            },
            root_identity: prepared.root_identity,
            inventory: prepared.inventory,
            entries: prepared.entries,
            uncertain: Vec::new(),
            shape: EvidenceShape::Entries,
        },
    )
}

/// A retained proposal's summary, or `None` when the identity is unknown.
pub(crate) fn find_proposal(
    connection: &rusqlite::Connection,
    proposal_id: &str,
) -> Result<Option<ProposalSummary>, WorkbenchError> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM proposals WHERE id=?1)",
        [proposal_id],
        |row| row.get(0),
    )?;
    if !exists {
        return Ok(None);
    }
    Ok(Some(persistence::load(connection, proposal_id)?.summary))
}

/// The host refuses a peer's pending agent edit that could not be applied automatically (D12:
/// out of date, it returns to its submitter): the proposal becomes `Rejected` inside the caller's
/// transaction. Returns whether it is rejected now; an accepted proposal or one with a source
/// operation in flight or awaiting recovery is never changed and returns false.
pub(crate) fn refuse_peer_publication(
    connection: &rusqlite::Connection,
    proposal_id: &str,
) -> Result<bool, WorkbenchError> {
    let proposal = persistence::load(connection, proposal_id)?;
    if proposal.summary.origin.publication().is_none() {
        return Err(WorkbenchError::InvalidInput(
            "Only a peer's agent edit can be refused by its host.".into(),
        ));
    }
    if proposal.summary.status == ProposalStatus::Rejected {
        return Ok(true);
    }
    let in_flight = persistence::operation(connection, proposal_id)?.is_some_and(|op| {
        matches!(
            op.status,
            SourceOperationStatus::Preparing | SourceOperationStatus::RecoveryRequired
        )
    });
    if in_flight
        || !matches!(
            proposal.summary.status,
            ProposalStatus::Pending | ProposalStatus::Conflicted
        )
    {
        return Ok(false);
    }
    persistence::set_status_on(connection, proposal_id, ProposalStatus::Rejected)?;
    Ok(true)
}

/// Peer publications of one shared session (`proposals.share_session`) in creation order, for the
/// host's share domain to publish their decisions.
pub(crate) fn session_publications(
    connection: &rusqlite::Connection,
    session: &str,
) -> Result<Vec<ProposalSummary>, WorkbenchError> {
    let ids = connection
        .prepare("SELECT id FROM proposals WHERE share_session=?1 ORDER BY ordinal")?
        .query_map([session], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    ids.iter()
        .map(|id| Ok(persistence::load(connection, id)?.summary))
        .collect()
}

/// How many peer publications of one shared session are decided (accepted or rejected). A
/// decision never reverts, so the count only grows; one indexed read without loading evidence.
pub(crate) fn decided_publications(
    connection: &rusqlite::Connection,
    session: &str,
) -> Result<usize, WorkbenchError> {
    let count: i64 = connection.query_row(
        "SELECT COUNT(*) FROM proposals WHERE share_session=?1
            AND json_extract(status,'$') IN ('Accepted','Rejected')",
        [session],
        |row| row.get(0),
    )?;
    usize::try_from(count).map_err(|_| {
        WorkbenchError::RecoveryRequired("Invalid proposal count in the local store.".into())
    })
}

/// After the host decided a peer publication without a reviewed preview (applied it
/// automatically or refused it): settles the specification's agent scheduling and publishes the
/// decision, as an accepted or rejected local review does.
pub(crate) fn publish_peer_decision(
    core: &CoreState,
    specification_id: &str,
) -> Result<(), WorkbenchError> {
    let state = core.writer()?;
    crate::agent::scheduling::settle_mode_transition(&state.store, specification_id)?;
    publish_decision(&state, specification_id)
}

/// The newest message of a discussion: where a new proposal is placed in its transcript.
fn last_message(
    connection: &rusqlite::Connection,
    conversation_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT id FROM messages WHERE conversation_id=?1 ORDER BY ordinal DESC LIMIT 1",
            [conversation_id],
            |row| row.get(0),
        )
        .optional()?)
}

/// Seals a new proposal (affected paths and group digest) and inserts it, pending, inside the
/// caller's open transaction. An existing identity is reconciled only when it retains the
/// identical group; a different one is refused with `Conflict`.
fn insert_proposal(
    connection: &rusqlite::Connection,
    mut proposal: Proposal,
) -> Result<(), WorkbenchError> {
    proposal.summary.affected_paths = proposal
        .entries
        .iter()
        .map(|entry| entry.relative_path.clone())
        .collect();
    proposal.summary.group_digest = group_digest(&proposal)?;
    let id = proposal.summary.proposal_id.clone();
    let existing: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM proposals WHERE id=?1)",
        [&id],
        |r| r.get(0),
    )?;
    if existing {
        let retained = persistence::load(connection, &id)?;
        if retained.summary.group_digest != proposal.summary.group_digest {
            return Err(WorkbenchError::Conflict(
                "A proposal identity already retains a different immutable result.".into(),
            ));
        }
        return Ok(());
    }
    persistence::insert(connection, &proposal)?;
    // The new row must load and verify before the transaction commits.
    persistence::load(connection, &id)?;
    Ok(())
}

/// `digest-v2` of an immutable proposal group: identity, origin, rationale, root identity, the
/// captured inventory and the affected files, in that order. The domain follows the evidence
/// shape and the origin (SPEC-016 A2), so retained digests never change and no two origins share
/// one:
///
/// - `replacements` evidence (rows before schema 28): a local run keeps the original
///   `proposal-group` encoding and a peer publication `peer-proposal-group`, both ending with the
///   replacements;
/// - `entries` evidence: a local run or a revert uses `proposal-entries-group` (with the origin's
///   name and its fields), a peer publication `peer-proposal-entries-group`, both ending with the
///   entries and their kinds.
///
/// A revert exists only with `entries` evidence; `replacements` evidence holding an entry that is
/// not `Modified` is refused as well.
fn group_digest(proposal: &Proposal) -> Result<String, WorkbenchError> {
    let summary = &proposal.summary;
    let mut encoder = match (proposal.shape, &summary.origin) {
        (EvidenceShape::Replacements, ProposalOrigin::LocalRun { run_id }) => {
            let mut encoder = crate::digest::DigestEncoder::new("proposal-group");
            encoder
                .text(&summary.proposal_id)
                .optional_text(summary.predecessor_id.as_deref())
                .text(run_id);
            encoder
        }
        (EvidenceShape::Replacements, ProposalOrigin::PeerPublication { publication }) => {
            peer_group_encoder("peer-proposal-group", summary, publication)
        }
        (EvidenceShape::Replacements, ProposalOrigin::Revert { .. }) => {
            return Err(WorkbenchError::RecoveryRequired(
                "A reverting proposal must record entries evidence.".into(),
            ));
        }
        (EvidenceShape::Entries, ProposalOrigin::LocalRun { run_id }) => {
            let mut encoder = crate::digest::DigestEncoder::new("proposal-entries-group");
            encoder
                .text(&summary.proposal_id)
                .optional_text(summary.predecessor_id.as_deref())
                .text(persistence::stored_origin(&summary.origin))
                .text(run_id);
            // A turn change seals that its agent made it in place (SPEC-035 D5); every other
            // proposal keeps its retained encoding.
            if summary.applied_in_place {
                encoder.text("applied-in-place");
            }
            encoder
        }
        (
            EvidenceShape::Entries,
            ProposalOrigin::Revert {
                reverted_proposal_id,
                actor_person_id,
            },
        ) => {
            let mut encoder = crate::digest::DigestEncoder::new("proposal-entries-group");
            encoder
                .text(&summary.proposal_id)
                .optional_text(summary.predecessor_id.as_deref())
                .text(persistence::stored_origin(&summary.origin))
                .text(reverted_proposal_id)
                .text(actor_person_id);
            encoder
        }
        (EvidenceShape::Entries, ProposalOrigin::PeerPublication { publication }) => {
            peer_group_encoder("peer-proposal-entries-group", summary, publication)
        }
    };
    encoder
        .text(&summary.conversation_id)
        .text(&summary.specification_id)
        .text(&summary.rationale)
        .text(&proposal.root_identity);
    encode_inventory(&mut encoder, &proposal.inventory);
    match proposal.shape {
        EvidenceShape::Replacements => encode_replacements(&mut encoder, &proposal.entries)?,
        EvidenceShape::Entries => encode_entries(&mut encoder, &proposal.entries),
    }
    Ok(encoder.finish())
}

/// The start of a peer publication's group encoding under `domain`: identity, predecessor, then
/// the submitter, the claimed agent and the shared session operation.
fn peer_group_encoder(
    domain: &str,
    summary: &ProposalSummary,
    publication: &PeerPublication,
) -> crate::digest::DigestEncoder {
    let mut encoder = crate::digest::DigestEncoder::new(domain);
    encoder
        .text(&summary.proposal_id)
        .optional_text(summary.predecessor_id.as_deref())
        .text(&publication.person_id)
        .text(&publication.person_label)
        .text(&publication.agent_provider)
        .text(&publication.agent_model)
        .text(&publication.session)
        .text(&publication.operation);
    encoder
}

/// `digest-v2` of a captured source inventory: the proposal's base revision.
pub(crate) fn base_revision(inventory: &[SourceEntry]) -> String {
    let mut encoder = crate::digest::DigestEncoder::new("base-revision");
    encode_inventory(&mut encoder, inventory);
    encoder.finish()
}

/// Appends inventory entries as (relative path, digest, identity, size).
fn encode_inventory(encoder: &mut crate::digest::DigestEncoder, inventory: &[SourceEntry]) {
    encoder.list(inventory, |encoder, entry| {
        encoder
            .text(&entry.relative_path)
            .text(&entry.digest)
            .text(&entry.identity)
            .number(entry.size as u64);
    });
}

/// Appends `Modified` entries as replacements, (relative path, before digest, after digest): the
/// encoding of evidence recorded before schema 28. Any other kind is refused.
fn encode_replacements(
    encoder: &mut crate::digest::DigestEncoder,
    entries: &[Entry],
) -> Result<(), WorkbenchError> {
    let replacements = entries
        .iter()
        .map(|entry| Ok((entry.relative_path.as_str(), entry.modified_digests()?)))
        .collect::<Result<Vec<_>, WorkbenchError>>()?;
    encoder.list(&replacements, |encoder, (path, (before, after))| {
        encoder.text(path).text(before).text(after);
    });
    Ok(())
}

/// Appends entries as (relative path, kind name, optional before digest, optional after digest).
fn encode_entries(encoder: &mut crate::digest::DigestEncoder, entries: &[Entry]) {
    encoder.list(entries, |encoder, entry| {
        encoder
            .text(&entry.relative_path)
            .text(entry.kind.name())
            .optional_text(entry.before_digest.as_deref())
            .optional_text(entry.after_digest.as_deref());
    });
}
fn checked_proposal(
    connection: &rusqlite::Connection,
    id: &str,
    digest: &str,
    base: &str,
) -> Result<Proposal, WorkbenchError> {
    let proposal = persistence::load(connection, id)?;
    if proposal.summary.group_digest != digest || proposal.summary.base_revision != base {
        return Err(WorkbenchError::Conflict(
            "The displayed proposal group or source base is stale.".into(),
        ));
    }
    Ok(proposal)
}

/// The outcome of automatically applying an agent's proposal.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AutomaticApplication {
    /// The proposal was applied through a source operation.
    Applied,
    /// The complete proposal was already satisfied; no source operation ran.
    AlreadySatisfied,
    /// An affected file was edited by the user, so the proposal waits for review instead. The
    /// string explains why; the proposal is `Conflicted` and no file was changed.
    LeftForReview(String),
    /// Application stopped on a failure that is not an edit conflict (for example a full disk or
    /// a permission error). As with [`Self::LeftForReview`] no file was changed and the proposal
    /// waits for review, but the string is a fault the run reports.
    StoppedOnError(String),
}

/// What auto-accept did with an agent run's proposal.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AutoAcceptOutcome {
    /// The change is too consequential to apply unasked (SPEC-020 D9): the proposal stays
    /// `Pending` for a person to accept, with the reason the card shows.
    Held(HeldReason),
    /// The change was not held; this is what applying it did.
    Decided(AutomaticApplication),
}

/// The auto-accept of a run's proposal: leaves a change that the held rule names for review,
/// recording why, and otherwise applies it as [`apply_agent_proposal`] does. The caller has
/// established that the run applies its edits automatically; a peer publication was accepted by
/// its member before it reaches the host and does not come through here.
pub(crate) fn auto_accept_agent_proposal(
    core: &CoreState,
    proposal_id: &str,
    run_id: &str,
) -> Result<AutoAcceptOutcome, WorkbenchError> {
    let proposal = persistence::load(&*core.reads()?, proposal_id)?;
    if matches!(
        proposal.summary.status,
        ProposalStatus::Pending | ProposalStatus::Conflicted
    ) && let Some(reason) = held::for_proposal(core.objects(), &proposal)?
    {
        held::record(&core.writer()?.store.connection, proposal_id, reason)?;
        return Ok(AutoAcceptOutcome::Held(reason));
    }
    apply_agent_proposal(core, proposal_id, Some(run_id)).map(AutoAcceptOutcome::Decided)
}

/// Applies only the current verified candidate. An overlapping change always goes to review
/// (SPEC-035 D6): an edit of an affected file (a changed target, or an application that stopped
/// before any file changed) leaves the proposal for review instead of failing. Runs without the
/// writer; each database step is a short section.
pub(crate) fn apply_agent_proposal(
    core: &CoreState,
    proposal_id: &str,
    run_id: Option<&str>,
) -> Result<AutomaticApplication, WorkbenchError> {
    let (proposal, previous) = {
        let reads = core.reads()?;
        if let Some(run_id) = run_id {
            crate::agent::scheduling::require_source_authority(&reads, run_id)?;
        }
        (
            persistence::load(&reads, proposal_id)?,
            persistence::operation(&reads, proposal_id)?,
        )
    };
    if proposal.summary.status == ProposalStatus::Accepted {
        return Ok(AutomaticApplication::Applied);
    }
    if !matches!(
        proposal.summary.status,
        ProposalStatus::Pending | ProposalStatus::Conflicted
    ) || proposal.summary.operation_status.is_some()
    {
        return Err(WorkbenchError::Conflict(
            "This suggestion is no longer available for automatic application.".into(),
        ));
    }
    let row = crate::specification(&core.catalog(), &proposal.summary.specification_id)?;
    require_no_reservation(&*core.reads()?, &row.id)?;
    let prepared = preview::prepare_checked(core, previous, &proposal, &row.path);
    let prepared = match prepared {
        // A validator's refusal (SPEC-031 §4) is no conflict: the proposal waits for review,
        // unchanged.
        Err(failure) if failure.cause == preview::FailureCause::Validator => {
            return Ok(AutomaticApplication::LeftForReview(
                failure.error.to_string(),
            ));
        }
        prepared => prepared.map_err(|failure| failure.error),
    };
    let mut prepared = match prepared {
        // An edit of an affected file is expected: the proposal waits for review (REQ-049,
        // design §4.2) and the preview's own error stays primary (F-10).
        Err(error) => {
            let error = conflict_with_evidence(core, &proposal, &row.path, error);
            return Ok(AutomaticApplication::LeftForReview(error.to_string()));
        }
        Ok(preview) if !preview.changed_paths.is_empty() => {
            let error = conflict_with_evidence(
                core,
                &proposal,
                &row.path,
                WorkbenchError::Conflict(format!(
                    "An affected file changed: {}. Review the relocated suggestion.",
                    preview.changed_paths.join(", ")
                )),
            );
            return Ok(AutomaticApplication::LeftForReview(error.to_string()));
        }
        Ok(preview) => preview,
    };
    prepared.automatic_run_id = run_id.map(str::to_owned);
    if prepared
        .proposal
        .entries
        .iter()
        .all(|entry| entry.before_digest == entry.after_digest)
    {
        // Read the affected files before the receipt transaction; it only compares identities.
        let root = crate::files::open_root(
            std::path::Path::new(&row.path),
            Some(&proposal.root_identity),
        )?;
        let observed = preview::target_inventory(&root, &prepared.proposal)?;
        let state = core.writer()?;
        let tx = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        crate::conversations::deletion::require_live(&tx, &proposal.summary.conversation_id)?;
        require_no_reservation(&state.store.connection, &row.id)?;
        if let Some(id) = run_id {
            crate::agent::scheduling::require_source_authority(&state.store.connection, id)?;
            let cancelled: bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE run_id=?1 AND cancel_requested=1)",[id],|r|r.get(0))?;
            if cancelled {
                return Err(WorkbenchError::Conflict(
                    "Stopped before automatic source admission.".into(),
                ));
            }
        }
        if observed != prepared.proposal.inventory {
            return Err(WorkbenchError::Conflict(
                "An affected file changed before satisfied receipt.".into(),
            ));
        }
        let current = persistence::load(&state.store.connection, proposal_id)?;
        if !matches!(
            current.summary.status,
            ProposalStatus::Pending | ProposalStatus::Conflicted
        ) || current.summary.operation_status.is_some()
        {
            return Err(WorkbenchError::Conflict(
                "Suggestion eligibility changed.".into(),
            ));
        }
        persistence::set_status(&state.store, proposal_id, ProposalStatus::Accepted)?;
        crate::agent::workspace::note_decision(
            &tx,
            proposal_id,
            &WorkspaceNote::AlreadySatisfied {
                proposal_id: proposal_id.into(),
            },
        )?;
        tx.commit()?;
        return Ok(AutomaticApplication::AlreadySatisfied);
    }
    prepared.select(core.objects(), None)?;
    match write_source(core, &prepared, &row.path) {
        Ok(SourceWrite::Applied(source_changes::Application::Applied)) => {
            Ok(AutomaticApplication::Applied)
        }
        // A shared specification's host applies it; the proposal waits for its decision.
        Ok(SourceWrite::SentToHost) => Ok(AutomaticApplication::LeftForReview(
            "Sent to the host of this shared specification.".into(),
        )),
        // Settled `Failed`: nothing changed and the reservation is released. A conflict is an
        // expected edit of an affected file; any other error is a fault the run must report.
        Ok(SourceWrite::Applied(source_changes::Application::Failed(
            error @ WorkbenchError::Conflict(_),
        ))) => Ok(AutomaticApplication::LeftForReview(error.to_string())),
        Ok(SourceWrite::Applied(source_changes::Application::Failed(error))) => {
            Ok(AutomaticApplication::StoppedOnError(error.to_string()))
        }
        Err(error) => Err(error),
    }
}

/// Checks and applies a reviewed decision without the writer: records come from the read pool,
/// source files are read and written with nothing held, and each database step is a short
/// writer section. Returns the proposal's specification for settlement.
fn accept_review(
    core: &CoreState,
    proposal_id: &str,
    group_digest: &str,
    expected_base_revision: &str,
    acceptance_digest: Option<&str>,
    block: Option<(&str, &str)>,
) -> Result<String, WorkbenchError> {
    let (proposal, previous) = {
        let reads = core.reads()?;
        let proposal = checked_proposal(&reads, proposal_id, group_digest, expected_base_revision)?;
        crate::conversations::deletion::require_live(&reads, &proposal.summary.conversation_id)?;
        let previous = persistence::operation(&reads, proposal_id)?;
        (proposal, previous)
    };
    let specification_id = proposal.summary.specification_id.clone();
    if proposal.summary.status == ProposalStatus::Accepted {
        return Ok(specification_id);
    }
    if !matches!(
        proposal.summary.status,
        ProposalStatus::Pending | ProposalStatus::Conflicted
    ) || proposal.summary.operation_status.is_some()
    {
        return Err(WorkbenchError::Conflict(
            "This suggestion is no longer available for acceptance.".into(),
        ));
    }
    crate::design::variations::require_one_alternative(core, proposal_id, &proposal.entries)?;
    let row = crate::specification(&core.catalog(), &specification_id)?;
    require_no_reservation(&*core.reads()?, &specification_id)?;
    let prepared = preview::prepare_checked(core, previous, &proposal, &row.path);
    // Without a reviewed preview, the preview's own error is the primary error (F-10) and a
    // changed target is reported as such. Retention failures are appended, never substituted.
    // A validator's refusal (SPEC-031 §4) is no conflict and leaves the proposal as it is.
    let prepared = match prepared {
        Err(failure) if failure.cause == preview::FailureCause::Validator => {
            return Err(failure.error);
        }
        prepared => prepared.map_err(|failure| failure.error),
    };
    let mut prepared = match (prepared, acceptance_digest) {
        (Err(error), None) => {
            return Err(conflict_with_evidence(core, &proposal, &row.path, error));
        }
        (Err(error), Some(_)) => return Err(error),
        (Ok(preview), None) if !preview.changed_paths.is_empty() => {
            return Err(conflict_with_evidence(
                core,
                &proposal,
                &row.path,
                WorkbenchError::Conflict("An affected file changed. Refresh and review the relocated suggestion before accepting.".into()),
            ));
        }
        (Ok(preview), _) => preview,
    };
    if acceptance_digest.is_some_and(|digest| digest != prepared.digest) {
        return Err(WorkbenchError::Conflict("An affected file changed after this preview. Refresh and review the updated suggestion.".into()));
    }
    prepared.select(core.objects(), block)?;
    match write_source(core, &prepared, &row.path)? {
        SourceWrite::Applied(source_changes::Application::Applied) | SourceWrite::SentToHost => {
            Ok(specification_id)
        }
        SourceWrite::Applied(source_changes::Application::Failed(error)) => Err(error),
    }
}

/// How the source-write boundary handled a reviewed or automatic application.
enum SourceWrite {
    /// This device owns the files: the local source operation ran.
    Applied(source_changes::Application),
    /// The specification is a shared replica (SPEC-009 WP-C): the edit went to its host as a
    /// `PublishProposal`; no file was written and the proposal stays pending until the host's
    /// published revision or refusal settles it.
    SentToHost,
}

/// The one source-write boundary of agent edits and accepted proposals: both
/// [`apply_agent_candidate`] and [`accept_review`] reach the files only through here, after every
/// review check, so a replica's files are never written by a local decision. Only applying the
/// host's published manifests writes a replica's folder. A local copy of a joined specification
/// in the guest's checkout on the host's code is refused here too (`Conflict`).
fn write_source(
    core: &CoreState,
    prepared: &preview::PreparedPreview,
    root_path: &str,
) -> Result<SourceWrite, WorkbenchError> {
    let summary = &prepared.proposal.summary;
    let authority =
        crate::collaboration::replica::authority(&*core.reads()?, &summary.specification_id)?;
    match authority {
        crate::collaboration::replica::Authority::Local => {
            // A copy of a joined specification in the checkout on its host's code is the
            // host's, so it is read only here (D16).
            crate::collaboration::replica::checkout::require_not_shared_copy(
                &*core.reads()?,
                &summary.specification_id,
            )?;
            source_changes::apply(core, prepared, root_path).map(SourceWrite::Applied)
        }
        crate::collaboration::replica::Authority::Replica { .. } => {
            let directory = core.objects().directory();
            let edits = prepared
                .proposal
                .entries
                .iter()
                .map(|entry| {
                    let after_source = entry
                        .after_digest
                        .as_deref()
                        .map(|digest| {
                            String::from_utf8(persistence::object(directory, digest)?).map_err(
                                |_| {
                                    WorkbenchError::RecoveryRequired(
                                        "Invalid proposal UTF-8.".into(),
                                    )
                                },
                            )
                        })
                        .transpose()?;
                    Ok(RemoteEdit {
                        relative_path: entry.relative_path.clone(),
                        kind: match entry.kind {
                            EntryKind::Modified => RemoteEditKind::Modified,
                            EntryKind::Added => RemoteEditKind::Added,
                            EntryKind::Deleted => RemoteEditKind::Deleted,
                        },
                        // The bytes the agent read; the host refuses a stale base.
                        base_digest: entry.before_digest.clone(),
                        after_source,
                    })
                })
                .collect::<Result<Vec<_>, WorkbenchError>>()?;
            crate::collaboration::replica::submit_edit(
                core,
                &crate::collaboration::replica::ReplicaEdit {
                    specification_id: summary.specification_id.clone(),
                    proposal_id: summary.proposal_id.clone(),
                    conversation_id: summary.conversation_id.clone(),
                    // A replica's own proposals come from its person's local runs.
                    run_id: summary
                        .origin
                        .run_id()
                        .ok_or_else(|| {
                            WorkbenchError::RecoveryRequired(
                                "A replica's agent edit names no local run.".into(),
                            )
                        })?
                        .to_owned(),
                    rationale: summary.rationale.clone(),
                    edits,
                },
            )?;
            Ok(SourceWrite::SentToHost)
        }
    }
}

/// Records the host's decision on a proposal this replica sent it (SPEC-009 WP-C): applied
/// (`accepted`) or refused. Only a pending or conflicted proposal changes; returns its
/// specification when it did. Runs inside the caller's transaction; the caller publishes with
/// [`publish_host_decision`] after its commit.
pub(crate) fn settle_host_decision(
    connection: &rusqlite::Connection,
    proposal_id: &str,
    accepted: bool,
) -> Result<Option<String>, WorkbenchError> {
    let proposal = persistence::load(connection, proposal_id)?;
    if !matches!(
        proposal.summary.status,
        ProposalStatus::Pending | ProposalStatus::Conflicted
    ) {
        return Ok(None);
    }
    let status = if accepted {
        ProposalStatus::Accepted
    } else {
        ProposalStatus::Rejected
    };
    connection.execute(
        "UPDATE proposals SET status=?2 WHERE id=?1",
        params![proposal_id, serde_json::to_string(&status)?],
    )?;
    crate::agent::workspace::note_decision(
        connection,
        proposal_id,
        &WorkspaceNote::HostDecided {
            proposal_id: proposal_id.into(),
            accepted,
        },
    )?;
    Ok(Some(proposal.summary.specification_id))
}

/// Publishes a host decision recorded by [`settle_host_decision`], after its commit.
pub(crate) fn publish_host_decision(
    state: &crate::WriterSection<'_>,
    specification_id: &str,
) -> Result<(), WorkbenchError> {
    publish_decision(state, specification_id)
}

/// Records the proposal as conflicted with the affected files' current bytes and returns
/// `primary`, with any failure to record appended to it (REQ-049.6).
fn conflict_with_evidence(
    core: &CoreState,
    proposal: &Proposal,
    root_path: &str,
    primary: WorkbenchError,
) -> WorkbenchError {
    match source_changes::record_conflict(core, proposal, root_path) {
        Ok(()) => primary,
        Err(error) => {
            primary.with_diagnostic(&format!("Conflict evidence was not retained: {error}."))
        }
    }
}

/// After the commit of a proposal decision or source recovery: publishes the specification's
/// editing revision and wakes its queue dispatcher, because the decision can release the hold of
/// a job that waits for review. Call inside the committing writer section.
/// Marks `proposal_id` rejected inside the caller's open `transaction` on `state`, with the checks
/// of [`Workbench::reject_proposal`]. Returns the proposal's specification when its status
/// changed, which the caller publishes after committing (and whose mode transition it settles);
/// `None` when it was already rejected. Commits nothing, so a caller that is refused later in the
/// same transaction leaves the proposal as it was.
///
/// Errors: `Conflict` for a stale group or base revision, an accepted proposal or one with an
/// unresolved source operation; the discussion's deletion refusal.
pub(crate) fn record_rejection(
    state: &crate::WriterSection<'_>,
    transaction: &rusqlite::Connection,
    proposal_id: &str,
    group_digest: &str,
    expected_base_revision: &str,
) -> Result<Option<String>, WorkbenchError> {
    let proposal = checked_proposal(
        &state.store.connection,
        proposal_id,
        group_digest,
        expected_base_revision,
    )?;
    crate::conversations::deletion::require_live(transaction, &proposal.summary.conversation_id)?;
    if proposal.summary.status == ProposalStatus::Rejected {
        return Ok(None);
    }
    if !matches!(
        proposal.summary.status,
        ProposalStatus::Pending | ProposalStatus::Conflicted
    ) || persistence::operation(&state.store.connection, proposal_id)?.is_some_and(|op| {
        matches!(
            op.status,
            SourceOperationStatus::Preparing | SourceOperationStatus::RecoveryRequired
        )
    }) {
        return Err(WorkbenchError::Conflict(
            "An accepted or unresolved source operation cannot be rejected.".into(),
        ));
    }
    persistence::set_status(&state.store, proposal_id, ProposalStatus::Rejected)?;
    crate::agent::workspace::note_decision(
        transaction,
        proposal_id,
        &WorkspaceNote::Rejected {
            proposal_id: proposal_id.into(),
        },
    )?;
    Ok(Some(proposal.summary.specification_id))
}

/// Publishes a committed decision on a proposal of `specification_id`: the editing state, the
/// queue's wakeup, a hosted share and the discussion groups.
pub(crate) fn publish_decision(
    state: &crate::WriterSection<'_>,
    specification_id: &str,
) -> Result<(), WorkbenchError> {
    crate::agent::scheduling::publish_editing(state, specification_id)?;
    state.queue_wakeups().raise(specification_id);
    // A rejection changes no file and its notices above are deduplicated, so a hosted share
    // learns of the decision here rather than by reading the store on every tick.
    state.shares().proposal_decided(specification_id);
    // A decided or recovered proposal no longer waits for review.
    crate::conversations::publish_groups(
        state,
        &crate::conversations::DiscussionOwner::specification(specification_id),
        None,
    )?;
    Ok(())
}

pub(crate) fn require_no_reservation(
    connection: &rusqlite::Connection,
    specification_id: &str,
) -> Result<(), WorkbenchError> {
    let reserved: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM source_reservations WHERE specification_id=?1)",
        [specification_id],
        |r| r.get(0),
    )?;
    if reserved {
        return Err(WorkbenchError::RecoveryRequired("A source operation owns this specification. Review its recovery before submitting another source change.".into()));
    }
    Ok(())
}

/// Startup recovery of every source operation, each independently (design §4.3). Returns the
/// reservations for which even a blocker could not be recorded.
pub(crate) fn recover(store: &Store) -> Result<Vec<UnrecordedOperation>, WorkbenchError> {
    source_changes::recover_at_startup(store)
}

pub(crate) use source_changes::UnrecordedOperation;

impl Workbench {
    /// Resolves a source operation that needs recovery with a user-confirmed action (REQ-049.2):
    /// Complete installs the remaining files, Revert swaps installed files back, Abandon releases
    /// the specification and keeps every file as found. An interrupted own change (SPEC-024 §22)
    /// is resolved the same way; only its Complete appends its local history entry. Each action journals its steps before
    /// acting. Publishes `RecoveryChanged` and `DocumentChanged` notices after its commits.
    ///
    /// Errors: `Conflict` when the operation no longer needs a decision or a file changed in a way
    /// that refuses the action (the blocker stays, with the reason); `InvalidInput` when the
    /// action is not offered for this operation.
    pub fn resolve_source_operation(
        &self,
        operation_id: &str,
        action: SourceRecoveryAction,
    ) -> Result<(), WorkbenchError> {
        uuid::Uuid::parse_str(operation_id).map_err(|_| {
            WorkbenchError::InvalidInput("Invalid source operation identity.".into())
        })?;
        let interrupted = self.core.recovery().unrecorded_operation(operation_id);
        if crate::own_changes::is_operation(&*self.core.reads()?, operation_id)? {
            crate::own_changes::resolve(&self.core, operation_id, action, interrupted)?;
            self.core.recovery().operation_resolved(operation_id);
            // An in-place turn that waited for this decision records its change now.
            crate::agent::record_unsettled_in_place(&self.core);
            return Ok(());
        }
        let specification_id =
            source_changes::resolve(&self.core, operation_id, action, interrupted)?;
        self.core.recovery().operation_resolved(operation_id);
        // An in-place turn that waited for this decision records its change now.
        crate::agent::record_unsettled_in_place(&self.core);
        let state = self.writer()?;
        crate::agent::scheduling::settle_mode_transition(&state.store, &specification_id)?;
        publish_decision(&state, &specification_id)
    }
}

/// One source reservation that needs a decision, for the recovery blocker list.
pub(crate) struct SourceBlocker {
    pub specification_id: String,
    pub operation_id: String,
    pub proposal_id: Option<String>,
    pub kind: SourceRecoveryKind,
    pub diagnostic: String,
}

/// Every reserved proposal application that needs a decision: blocked operations, unreadable
/// records and operations listed in `unrecorded` (startup could not record their blocker).
/// Operations in flight are not listed; own changes are listed by `own_changes::blockers`.
pub(crate) fn source_blockers(
    connection: &rusqlite::Connection,
    unrecorded: &[(String, String, String)],
) -> Result<Vec<SourceBlocker>, WorkbenchError> {
    let mut query = connection.prepare(
        "SELECT r.specification_id,r.operation_id,o.proposal_id,o.journal FROM source_reservations r
         LEFT JOIN source_operations o ON o.id=r.operation_id
         WHERE r.operation_id IS NOT NULL ORDER BY r.rowid",
    )?;
    let rows = query
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut blockers = Vec::new();
    for (specification_id, operation_id, proposal_id, journal) in rows {
        let unrecorded = unrecorded
            .iter()
            .find(|(_, id, _)| id == &operation_id)
            .map(|(_, _, diagnostic)| diagnostic.clone());
        let parsed = journal
            .as_deref()
            .map(serde_json::from_str::<SourceOperation>);
        let (kind, diagnostic) = match (parsed, unrecorded) {
            (_, Some(diagnostic)) => (SourceRecoveryKind::Unobservable, diagnostic),
            (Some(Ok(operation)), None) => match (operation.status, operation.recovery) {
                (SourceOperationStatus::RecoveryRequired, Some(kind)) => (
                    kind,
                    operation
                        .diagnostic
                        .unwrap_or_else(|| "This source operation needs a decision.".into()),
                ),
                _ => continue,
            },
            (Some(Err(error)), None) => (
                SourceRecoveryKind::Unobservable,
                format!("The source operation record is unreadable: {error}."),
            ),
            (None, None) => (
                SourceRecoveryKind::Unobservable,
                "The source operation record is missing.".into(),
            ),
        };
        blockers.push(SourceBlocker {
            specification_id,
            operation_id,
            proposal_id,
            kind,
            diagnostic,
        });
    }
    Ok(blockers)
}

#[cfg(test)]
mod concurrent_tests;
#[cfg(test)]
mod derive_tests;
#[cfg(test)]
mod recovery_tests;
#[cfg(test)]
mod staging_tests;
#[cfg(test)]
mod tests;

/// Captures recent proposal identities and rationale for a new discussion turn, without file access.
pub(crate) fn capture_proposal_summaries(
    store: &Store,
    conversation_id: &str,
) -> Result<(Vec<ProposalSummary>, i64), WorkbenchError> {
    let count: i64 = store.connection.query_row(
        "SELECT count(*) FROM proposals WHERE conversation_id=?1",
        [conversation_id],
        |r| r.get(0),
    )?;
    let mut query = store.connection.prepare(
        "SELECT id FROM proposals WHERE conversation_id=?1 ORDER BY ordinal DESC LIMIT 20",
    )?;
    let ids = query
        .query_map([conversation_id], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut summaries = Vec::new();
    let mut bytes = 0;
    for id in ids {
        let summary = persistence::load(&store.connection, &id)?.summary;
        bytes += serde_json::to_vec(&summary)?.len();
        if bytes > 4 * 1024 * 1024 {
            break;
        }
        summaries.push(summary);
    }
    let omitted = count - summaries.len() as i64;
    Ok((summaries, omitted))
}

#[cfg(test)]
pub(crate) mod test_support;

/// Selected refinement evidence is checked against the requesting discussion before capture.
pub(crate) fn capture_refinement(
    store: &Store,
    conversation_id: &str,
    proposal_id: &str,
) -> Result<RefinementEvidence, WorkbenchError> {
    let proposal = persistence::load(&store.connection, proposal_id)?;
    if proposal.summary.conversation_id != conversation_id {
        return Err(WorkbenchError::Conflict(
            "The selected refinement belongs to another discussion.".into(),
        ));
    }
    let files = proposal
        .entries
        .iter()
        .map(|entry| RefinementSource {
            relative_path: entry.relative_path.clone(),
            kind: entry.kind,
            before_revision: entry.before_digest.clone(),
            after_revision: entry.after_digest.clone(),
        })
        .collect();
    Ok(RefinementEvidence {
        summary: proposal.summary,
        files,
    })
}

/// Verifies immutable review objects during off-lock capture; source authority stays in review storage.
pub(crate) fn captured_object(
    directory: &std::path::Path,
    digest: &str,
) -> Result<Vec<u8>, WorkbenchError> {
    persistence::object(directory, digest)
}

/// Queue settlement reads retained decisions without preparing a preview or mutating source.
pub(crate) fn scheduling_summary(
    store: &Store,
    id: &str,
) -> Result<ProposalSummary, WorkbenchError> {
    Ok(persistence::load(&store.connection, id)?.summary)
}

/// The findings of an in-place turn change (SPEC-035) that is still in effect, when every
/// validator that refuses one of its files reported errors; `None` otherwise.
fn turn_change_findings(
    core: &CoreState,
    proposal: &Proposal,
) -> Result<Option<Vec<crate::plugins::Findings>>, WorkbenchError> {
    if !fix_may_follow(&proposal.summary) {
        return Ok(None);
    }
    let (refusals, _) = preview::validate_turn_change(core, proposal)?;
    if refusals.is_empty() {
        return Ok(None);
    }
    Ok(refusals
        .into_iter()
        .map(|refusal| refusal.findings)
        .collect())
}

/// Whether an automatic fix may still follow the change `summary` describes (SPEC-031 D44): a
/// pending suggestion, or an in-place turn change (SPEC-035) the person has not undone. A
/// person's decision or Undo ends the chain.
pub(crate) fn fix_may_follow(summary: &ProposalSummary) -> bool {
    if summary.applied_in_place {
        summary.status == ProposalStatus::Accepted
            && summary.reverted_by.is_none()
            && summary.undone_paths.is_empty()
    } else {
        summary.status == ProposalStatus::Pending
    }
}

/// Checks the target of an automatic correction in the admission transaction. For a direct edit,
/// another applied change touching any of its files supersedes the original correction prompt.
pub(crate) fn correction_target_is_open(
    connection: &rusqlite::Connection,
    id: &str,
) -> Result<bool, WorkbenchError> {
    let summary = persistence::load(connection, id)?.summary;
    if !fix_may_follow(&summary) {
        return Ok(false);
    }
    if !summary.applied_in_place {
        return Ok(summary.operation_status.is_none() && !has_revision(connection, &summary)?);
    }
    let later_change: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM proposals p WHERE p.specification_id=?1 AND p.ordinal>?2 AND p.status=?3
         AND EXISTS(SELECT 1 FROM json_each(p.evidence,'$.summary.affected_paths') later
                    JOIN json_each(?4) original ON original.value=later.value))",
        params![summary.specification_id, summary.ordinal, serde_json::to_string(&ProposalStatus::Accepted)?, serde_json::to_string(&summary.affected_paths)?],
        |row| row.get(0),
    )?;
    Ok(!later_change)
}

/// The validators' findings for proposal `id` when an automatic fix may be asked for (SPEC-031
/// §4a). For an in-place turn change (SPEC-035): it is in effect and its files' validators
/// report errors. Otherwise: the proposal is `Pending`, no source operation is recorded for it, no later version of
/// its discussion revises it, and its preview is refused by validators only, each of which
/// reported errors. `None` otherwise: the proposal is decided, revised or applicable, another
/// check refuses it first, or a validator could not check a file (not the agent's fault, D44).
///
/// Records come from the read pool; the preview reads files and runs validators with nothing
/// held, so the writer must not be held by the caller.
pub(crate) fn validator_findings(
    core: &CoreState,
    id: &str,
) -> Result<Option<Vec<crate::plugins::Findings>>, WorkbenchError> {
    let (proposal, previous) = {
        let reads = core.reads()?;
        let proposal = persistence::load(&reads, id)?;
        if proposal.summary.applied_in_place {
            drop(reads);
            return turn_change_findings(core, &proposal);
        }
        if proposal.summary.status != ProposalStatus::Pending
            || proposal.summary.operation_status.is_some()
            || !carried_proposal(&reads, id)?.pending
        {
            return Ok(None);
        }
        // Without a validator for any of its files, no file needs reading.
        let claims = core.plugin_claims()?;
        if !proposal
            .entries
            .iter()
            .any(|entry| claims.validator(&entry.relative_path).is_some())
        {
            return Ok(None);
        }
        let previous = persistence::operation(&reads, id)?;
        (proposal, previous)
    };
    let spec = crate::specification(&core.catalog(), &proposal.summary.specification_id)?;
    Ok(
        match preview::prepare_checked(core, previous, &proposal, &spec.path) {
            Err(failure) if failure.cause == preview::FailureCause::Validator => failure
                .refusals
                .into_iter()
                .map(|refusal| refusal.findings)
                .collect(),
            _ => None,
        },
    )
}
