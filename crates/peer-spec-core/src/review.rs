//! Immutable discussion proposals and exact-byte acceptance. Provider output supplies suggestions;
//! this module owns the review decision, retained evidence, and durable source reservation.
mod blocks;
mod persistence;
mod preview;
mod relocation;
mod source_changes;
mod staging;
mod types;
use crate::{
    Cancellation, DocumentKind, State, Workbench, WorkbenchError, agent::AgentRun, files,
    storage::Store,
};
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use std::collections::HashSet;
pub(crate) use types::RefinementEvidence;
use types::*;
pub use types::{
    ProposalBlock, ProposalCurrentFile, ProposalDetail, ProposalFile, ProposalStatus,
    ProposalSummary, ProposedEdit, SourceOperationStatus,
};
pub(crate) const SCHEMA: &str = persistence::SCHEMA;

/// The captured manifest's relevant fields are decoded without assigning authority to provider text.
#[derive(Deserialize)]
struct RunManifest {
    specification_id: String,
    conversation_id: String,
    sources: Vec<SourceEntry>,
    action: crate::agent::AgentAction,
}

impl Workbench {
    /// Publishes one immutable coherent group from a completed agent run. This never writes source.
    /// Every replacement must name an existing captured UTF-8 file and its exact captured digest.
    /// Reusing an ID reconciles only the identical result; revisions must use a new ID/predecessor.
    pub fn publish_run_proposal(
        &self,
        run_id: &str,
        proposal_id: &str,
        predecessor_id: Option<String>,
        rationale: &str,
        edits: Vec<ProposedEdit>,
    ) -> Result<ProposalDetail, WorkbenchError> {
        let state = self.state()?;
        publish(
            &state,
            run_id,
            proposal_id,
            predecessor_id,
            rationale,
            edits,
        )
    }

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
        let state = self.state()?;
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
            .map(|id| Ok(persistence::load(&state.store, &id)?.summary))
            .collect()
    }

    /// Returns the newest version in this discussion, independently of the history page cursor.
    pub fn latest_proposal(
        &self,
        conversation_id: &str,
    ) -> Result<Option<ProposalSummary>, WorkbenchError> {
        let state = self.state()?;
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
        id.map(|id| Ok(persistence::load(&state.store, &id)?.summary))
            .transpose()
    }

    /// Returns only the proposal committed atomically with this run's final answer, if any.
    /// No result yet and a completed answer without suggestions both return None; inspect run status.
    pub fn agent_run_proposal(
        &self,
        run_id: &str,
    ) -> Result<Option<ProposalSummary>, WorkbenchError> {
        let state = self.state()?;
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
        id.map(|id| Ok(persistence::load(&state.store, &id)?.summary))
            .transpose()
    }

    /// Loads exact retained bytes, even after rejection or an external source edit.
    pub fn read_proposal(&self, proposal_id: &str) -> Result<ProposalDetail, WorkbenchError> {
        let state = self.state()?;
        persistence::detail(&state.store, persistence::load(&state.store, proposal_id)?)
    }

    /// Previews current affected files without modifying canonical source. Conflicts remain inspectable.
    pub fn preview_proposal(&self, proposal_id: &str) -> Result<ProposalDetail, WorkbenchError> {
        let state = self.state()?;
        let proposal = persistence::load(&state.store, proposal_id)?;
        let row = crate::specification(&state, &proposal.summary.specification_id)?;
        preview::detail(&state.store, proposal, &row.path)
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
        let state = self.state()?;
        let result = accept_review(
            &state,
            proposal_id,
            group_digest,
            expected_base_revision,
            acceptance_digest,
            block,
        )?;
        crate::agent::scheduling::settle_mode_transition(
            &state.store,
            &result.summary.specification_id,
        )?;
        Ok(result)
    }

    /// Records rejection without changing files or the discussion's open/resolved state.
    pub fn reject_proposal(
        &self,
        proposal_id: &str,
        group_digest: &str,
        expected_base_revision: &str,
    ) -> Result<ProposalDetail, WorkbenchError> {
        let state = self.state()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let proposal = checked_proposal(
            &state.store,
            proposal_id,
            group_digest,
            expected_base_revision,
        )?;
        crate::conversations::deletion::require_live(
            &transaction,
            &proposal.summary.conversation_id,
        )?;
        if proposal.summary.status == ProposalStatus::Rejected {
            return persistence::detail(&state.store, proposal);
        }
        if !matches!(
            proposal.summary.status,
            ProposalStatus::Pending | ProposalStatus::Conflicted
        ) || persistence::operation(&state.store, proposal_id)?.is_some_and(|op| {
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
        let result =
            persistence::detail(&state.store, persistence::load(&state.store, proposal_id)?)?;
        transaction.commit()?;
        crate::agent::scheduling::settle_mode_transition(
            &state.store,
            &result.summary.specification_id,
        )?;
        Ok(result)
    }

    /// Reconciles source by observation. All-after finalizes exactly once; mixed or external states
    /// remain reserved. Completed operations retry removal of verified redundant private stages.
    pub fn recover_source_review(
        &self,
        specification_id: &str,
    ) -> Result<Vec<ProposalSummary>, WorkbenchError> {
        let state = self.state()?;
        source_changes::recover(&state.store, Some(specification_id))?;
        crate::agent::scheduling::settle_mode_transition(&state.store, specification_id)?;
        let mut query = state.store.connection.prepare(
            "SELECT proposal_id FROM source_operations WHERE specification_id=?1 GROUP BY proposal_id ORDER BY MIN(rowid)",
        )?;
        let ids = query
            .query_map([specification_id], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter()
            .map(|id| Ok(persistence::load(&state.store, &id)?.summary))
            .collect()
    }
}

pub(crate) fn publish(
    state: &State,
    run_id: &str,
    proposal_id: &str,
    predecessor_id: Option<String>,
    rationale: &str,
    edits: Vec<ProposedEdit>,
) -> Result<ProposalDetail, WorkbenchError> {
    let transaction = if state.store.connection.is_autocommit() {
        Some(rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?)
    } else {
        None
    };
    uuid::Uuid::parse_str(proposal_id)
        .map_err(|_| WorkbenchError::InvalidInput("A proposal needs a UUID identity.".into()))?;
    uuid::Uuid::parse_str(run_id)
        .map_err(|_| WorkbenchError::InvalidInput("Invalid proposal run identity.".into()))?;
    if rationale.trim().is_empty()
        || rationale.len() > 64 * 1024
        || edits.is_empty()
        || edits.len() > files::INVENTORY_LIMIT
        || serde_json::to_vec(&edits)?.len() + rationale.len() > 4 * 1024 * 1024
    {
        return Err(WorkbenchError::Limit(
            "A proposal needs a rationale and 1–2,000 edits within the 4 MiB result limit.".into(),
        ));
    }
    let run: AgentRun = serde_json::from_str(&state.store.connection.query_row(
        "SELECT snapshot FROM agent_runs WHERE id=?1",
        [run_id],
        |r| r.get::<_, String>(0),
    )?)?;
    crate::conversations::deletion::require_live(&state.store.connection, &run.conversation_id)?;
    if !matches!(
        run.status,
        crate::agent::AgentRunStatus::Completed | crate::agent::AgentRunStatus::Applying
    ) {
        return Err(WorkbenchError::Conflict(
            "Only a confirmed completed run can publish a proposal.".into(),
        ));
    }
    let (manifest, digest) = state.store.connection.query_row(
        "SELECT manifest,digest FROM agent_captures WHERE run_id=?1",
        [run_id],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    )?;
    if files::digest(manifest.as_bytes()) != digest || digest != run.capture.digest()? {
        return Err(WorkbenchError::RecoveryRequired(
            "The originating run capture failed verification.".into(),
        ));
    }
    let mut manifest: RunManifest = serde_json::from_str(&manifest)?;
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
    if let Some(id) = &predecessor_id {
        let earlier = persistence::load(&state.store, id)?;
        if earlier.summary.conversation_id != run.conversation_id || id == proposal_id {
            return Err(WorkbenchError::InvalidInput(
                "A revised proposal must follow an earlier version in this discussion.".into(),
            ));
        }
    }
    manifest
        .sources
        .sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    let capture = files::open_root(
        &state
            .store
            .directory
            .join("agent-runs")
            .join(run_id)
            .join("capture/specification"),
        None,
    )?;
    let mut paths = HashSet::new();
    let mut total = 0usize;
    for entry in &manifest.sources {
        let relative = files::relative_path(&entry.relative_path)?;
        if !paths.insert(entry.relative_path.clone()) {
            return Err(WorkbenchError::RecoveryRequired(
                "Duplicate captured source path.".into(),
            ));
        }
        let bytes = files::read_verified_with_cancellation(
            &capture,
            &relative,
            files::ASSET_LIMIT,
            &Cancellation::new(),
        )?;
        if files::digest(&bytes) != entry.digest || bytes.len() != entry.size {
            return Err(WorkbenchError::RecoveryRequired(
                "Captured proposal source failed verification.".into(),
            ));
        }
        total = total
            .checked_add(bytes.len())
            .ok_or_else(|| WorkbenchError::Limit("Source capture overflow.".into()))?;
        if total as u64 > files::INVENTORY_BYTES || paths.len() > files::INVENTORY_LIMIT {
            return Err(WorkbenchError::Limit(
                "Proposal base exceeds the bounded specification inventory.".into(),
            ));
        }
        state.store.install_object(&entry.digest, &bytes)?;
    }
    let mut replacements = Vec::new();
    let mut edited = HashSet::new();
    for edit in edits {
        files::relative_path(&edit.relative_path)?;
        if !edited.insert(edit.relative_path.clone()) {
            return Err(WorkbenchError::InvalidInput(
                "Overlapping replacements must be one coherent edit per file.".into(),
            ));
        }
        if !matches!(
            files::kind(&edit.relative_path),
            DocumentKind::Markdown | DocumentKind::SourceText
        ) {
            return Err(WorkbenchError::InvalidInput(
                "Proposal replacements support Markdown and configuration text files.".into(),
            ));
        }
        let captured_entry = manifest
            .sources
            .iter()
            .find(|entry| entry.relative_path == edit.relative_path)
            .ok_or_else(|| WorkbenchError::InvalidInput("New, renamed or deleted files require a scope-preview workflow that is not yet available.".into()))?;
        if captured_entry.digest != edit.expected_revision {
            return Err(WorkbenchError::Conflict(
                "The suggestion does not name its captured source revision.".into(),
            ));
        }
        let bytes = persistence::object(&state.store, &captured_entry.digest)?;
        if bytes.len() as u64 > files::TEXT_LIMIT
            || edit.after_source.len() as u64 > files::TEXT_LIMIT
            || std::str::from_utf8(&bytes).is_err()
            || bytes.contains(&0)
            || edit.after_source.contains('\0')
        {
            return Err(WorkbenchError::InvalidEncoding(
                "Proposal text must be UTF-8 without null bytes and within 2 MiB per file.".into(),
            ));
        }
        let after_digest = files::digest(edit.after_source.as_bytes());
        if after_digest == captured_entry.digest {
            return Err(WorkbenchError::InvalidInput(
                "A proposal replacement must change the captured bytes.".into(),
            ));
        }
        state
            .store
            .install_object(&after_digest, edit.after_source.as_bytes())?;
        replacements.push(Replacement {
            relative_path: edit.relative_path,
            before_digest: captured_entry.digest.clone(),
            after_digest,
        });
    }
    replacements.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    let mut proposal = Proposal {
        summary: ProposalSummary {
            ordinal: 0,
            proposal_id: proposal_id.into(),
            predecessor_id,
            conversation_id: run.conversation_id.clone(),
            specification_id: run.specification_id.clone(),
            run_id: run_id.into(),
            rationale: rationale.into(),
            group_digest: String::new(),
            base_revision: files::digest(&serde_json::to_vec(&manifest.sources)?),
            affected_paths: replacements
                .iter()
                .map(|edit| edit.relative_path.clone())
                .collect(),
            status: ProposalStatus::Pending,
            operation_status: None,
            diagnostic: None,
            after_message_id: state.store.connection.query_row(
                "SELECT id FROM messages WHERE conversation_id=?1 ORDER BY ordinal DESC LIMIT 1",
                [&run.conversation_id], |row| row.get(0),
            ).optional()?,
        },
        root_identity: state.store.spec_identity(&run.specification_id)?,
        inventory: manifest.sources,
        replacements,
    };
    proposal.summary.group_digest = group_digest(&proposal)?;
    let existing: bool = state.store.connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM proposals WHERE id=?1)",
        [proposal_id],
        |r| r.get(0),
    )?;
    if existing {
        let retained = persistence::load(&state.store, proposal_id)?;
        if retained.summary.group_digest != proposal.summary.group_digest {
            return Err(WorkbenchError::Conflict(
                "A proposal identity already retains a different immutable result.".into(),
            ));
        }
        return persistence::detail(&state.store, retained);
    }
    state.store.connection.execute("INSERT INTO proposals(id,conversation_id,specification_id,run_id,predecessor_id,evidence,status) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![proposal_id,proposal.summary.conversation_id,proposal.summary.specification_id,run_id,proposal.summary.predecessor_id,serde_json::to_string(&proposal)?,serde_json::to_string(&ProposalStatus::Pending)?])?;
    let result = persistence::detail(&state.store, persistence::load(&state.store, proposal_id)?)?;
    if let Some(transaction) = transaction {
        transaction.commit()?;
    }
    Ok(result)
}

fn group_digest(proposal: &Proposal) -> Result<String, WorkbenchError> {
    Ok(files::digest(&serde_json::to_vec(&(
        &proposal.summary.proposal_id,
        &proposal.summary.predecessor_id,
        &proposal.summary.run_id,
        &proposal.summary.conversation_id,
        &proposal.summary.specification_id,
        &proposal.summary.rationale,
        &proposal.root_identity,
        &proposal.inventory,
        &proposal.replacements,
    ))?))
}
fn checked_proposal(
    store: &Store,
    id: &str,
    digest: &str,
    base: &str,
) -> Result<Proposal, WorkbenchError> {
    let proposal = persistence::load(store, id)?;
    if proposal.summary.group_digest != digest || proposal.summary.base_revision != base {
        return Err(WorkbenchError::Conflict(
            "The displayed proposal group or source base is stale.".into(),
        ));
    }
    Ok(proposal)
}

/// Applies only the current verified candidate under the original request's captured conflict authority.
/// Returns whether the complete proposal was already satisfied without a source operation.
pub(crate) fn apply_agent_proposal_with_policy(
    state: &State,
    proposal_id: &str,
    run_id: Option<&str>,
    policy: crate::agent::scheduling::ConflictPolicy,
) -> Result<bool, WorkbenchError> {
    apply_agent_candidate(state, proposal_id, run_id, policy, true)
}

/// A single recapture may handle a target race before source admission; journalled operations never retry.
fn apply_agent_candidate(
    state: &State,
    proposal_id: &str,
    run_id: Option<&str>,
    policy: crate::agent::scheduling::ConflictPolicy,
    may_retry: bool,
) -> Result<bool, WorkbenchError> {
    if let Some(run_id) = run_id {
        crate::agent::scheduling::require_source_authority(&state.store, run_id)?;
    }
    let proposal = persistence::load(&state.store, proposal_id)?;
    if proposal.summary.status == ProposalStatus::Accepted {
        return Ok(false);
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
    let row = crate::specification(state, &proposal.summary.specification_id)?;
    require_no_reservation(&state.store, &row.id)?;
    let prepared = preview::prepare(&state.store, &proposal, &row.path);
    if policy == crate::agent::scheduling::ConflictPolicy::CurrentBehavior
        && (prepared.is_err() || prepared.as_ref().is_ok_and(|p| !p.changed_paths.is_empty()))
    {
        source_changes::record_conflict(&state.store, &proposal, &row.path)?;
        return Err(WorkbenchError::Conflict("An affected file changed. Refresh and review the relocated suggestion before accepting.".into()));
    }
    let mut prepared = prepared?;
    prepared.automatic_run_id = run_id.map(str::to_owned);
    if prepared
        .proposal
        .replacements
        .iter()
        .all(|r| r.before_digest == r.after_digest)
    {
        let tx = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        crate::conversations::deletion::require_live(&tx, &proposal.summary.conversation_id)?;
        require_no_reservation(&state.store, &row.id)?;
        if let Some(id) = run_id {
            crate::agent::scheduling::require_source_authority(&state.store, id)?;
            let cancelled: bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE run_id=?1 AND cancel_requested=1)",[id],|r|r.get(0))?;
            if cancelled {
                return Err(WorkbenchError::Conflict(
                    "Stopped before automatic source admission.".into(),
                ));
            }
        }
        let root = crate::files::open_root(
            std::path::Path::new(&row.path),
            Some(&proposal.root_identity),
        )?;
        if preview::target_inventory(&root, &prepared.proposal)? != prepared.proposal.inventory {
            return Err(WorkbenchError::Conflict(
                "An affected file changed before satisfied receipt.".into(),
            ));
        }
        let current = persistence::load(&state.store, proposal_id)?;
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
        tx.commit()?;
        return Ok(true);
    }
    prepared.select(&state.store, None)?;
    match source_changes::apply(&state.store, &prepared, &row.path) {
        Ok(()) => Ok(false),
        Err(error) => {
            if may_retry
                && policy != crate::agent::scheduling::ConflictPolicy::CurrentBehavior
                && require_no_reservation(&state.store, &row.id).is_ok()
                && persistence::operation(&state.store, proposal_id)?.is_none()
            {
                let root = files::open_root(
                    std::path::Path::new(&row.path),
                    Some(&proposal.root_identity),
                )?;
                if preview::target_inventory(&root, &prepared.proposal)?
                    != prepared.proposal.inventory
                {
                    return apply_agent_candidate(state, proposal_id, run_id, policy, false);
                }
            }
            Err(error)
        }
    }
}

fn accept_review(
    state: &State,
    proposal_id: &str,
    group_digest: &str,
    expected_base_revision: &str,
    acceptance_digest: Option<&str>,
    block: Option<(&str, &str)>,
) -> Result<ProposalDetail, WorkbenchError> {
    let proposal = checked_proposal(
        &state.store,
        proposal_id,
        group_digest,
        expected_base_revision,
    )?;
    crate::conversations::deletion::require_live(
        &state.store.connection,
        &proposal.summary.conversation_id,
    )?;
    if proposal.summary.status == ProposalStatus::Accepted {
        return persistence::detail(&state.store, proposal);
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
    let row = crate::specification(&state, &proposal.summary.specification_id)?;
    require_no_reservation(&state.store, &proposal.summary.specification_id)?;
    let prepared = preview::prepare(&state.store, &proposal, &row.path);
    if acceptance_digest.is_none()
        && (prepared.is_err() || prepared.as_ref().is_ok_and(|p| !p.changed_paths.is_empty()))
    {
        source_changes::record_conflict(&state.store, &proposal, &row.path)?;
        return Err(WorkbenchError::Conflict("An affected file changed. Refresh and review the relocated suggestion before accepting.".into()));
    }
    let mut prepared = prepared?;
    if acceptance_digest.is_some_and(|digest| digest != prepared.digest) {
        return Err(WorkbenchError::Conflict("An affected file changed after this preview. Refresh and review the updated suggestion.".into()));
    }
    prepared.select(&state.store, block)?;
    source_changes::apply(&state.store, &prepared, &row.path)?;
    preview::detail(
        &state.store,
        persistence::load(&state.store, proposal_id)?,
        &row.path,
    )
}

pub(crate) fn require_no_reservation(
    store: &Store,
    specification_id: &str,
) -> Result<(), WorkbenchError> {
    let reserved: bool = store.connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM source_reservations WHERE specification_id=?1)",
        [specification_id],
        |r| r.get(0),
    )?;
    if reserved {
        return Err(WorkbenchError::RecoveryRequired("A source operation owns this specification. Review its recovery before submitting another source change.".into()));
    }
    Ok(())
}

pub(crate) fn recover(store: &Store) -> Result<(), WorkbenchError> {
    source_changes::recover(store, None)
}

#[cfg(test)]
mod concurrent_tests;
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
        let summary = persistence::load(store, &id)?.summary;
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
    let proposal = persistence::load(store, proposal_id)?;
    if proposal.summary.conversation_id != conversation_id {
        return Err(WorkbenchError::Conflict(
            "The selected refinement belongs to another discussion.".into(),
        ));
    }
    Ok(RefinementEvidence {
        summary: proposal.summary,
        files: proposal
            .replacements
            .into_iter()
            .map(|file| RefinementSource {
                relative_path: file.relative_path,
                before_revision: file.before_digest,
                after_revision: file.after_digest,
            })
            .collect(),
    })
}

/// Verifies immutable review objects during off-lock capture; source authority stays in review storage.
pub(crate) fn captured_object(
    directory: &std::path::Path,
    digest: &str,
) -> Result<Vec<u8>, WorkbenchError> {
    persistence::object_at(directory, digest)
}

/// Queue settlement reads retained decisions without preparing a preview or mutating source.
pub(crate) fn scheduling_summary(
    store: &Store,
    id: &str,
) -> Result<ProposalSummary, WorkbenchError> {
    Ok(persistence::load(store, id)?.summary)
}

/// Retains recent source outcomes without copying other discussions' instructions or answers.
pub(crate) fn reconciliation_source_receipts(
    store: &Store,
    specification_id: &str,
) -> Result<Vec<serde_json::Value>, WorkbenchError> {
    let journals=store.connection.prepare("SELECT journal FROM source_operations WHERE specification_id=?1 ORDER BY rowid DESC LIMIT 20")?.query_map([specification_id],|r|r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
    journals.into_iter().map(|journal| {
        let operation: SourceOperation=serde_json::from_str(&journal)?;
        Ok(serde_json::json!({"operation_id":operation.id,"proposal_id":operation.proposal_id,"status":operation.status,"application":operation.application,"accepted_block_count":operation.accepted_block_count}))
    }).collect()
}

/// Only bounded line correspondence failures permit an opted-in reconciliation turn.
pub(crate) fn permits_agent_reconciliation(
    state: &State,
    id: &str,
) -> Result<bool, WorkbenchError> {
    let proposal = persistence::load(&state.store, id)?;
    if !matches!(
        proposal.summary.status,
        ProposalStatus::Pending | ProposalStatus::Conflicted
    ) || proposal.summary.operation_status.is_some()
    {
        return Ok(false);
    }
    require_no_reservation(&state.store, &proposal.summary.specification_id)?;
    let spec = crate::specification(state, &proposal.summary.specification_id)?;
    Ok(
        preview::prepare_checked(&state.store, &proposal, &spec.path)
            .is_err_and(|error| error.reconciliation_eligible),
    )
}
