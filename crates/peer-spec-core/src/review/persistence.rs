//! Proposal/version and prepared-operation persistence shares the serialized workbench writer.
//! Reads take any connection and object files are read by directory, so read-only callers can use
//! the read pool and release it before touching files.
use super::{types::*, *};
use crate::{WorkbenchError, files, storage::Store};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

pub(crate) const SCHEMA: &str = "
CREATE TABLE proposals (
            ordinal INTEGER PRIMARY KEY AUTOINCREMENT,
            id TEXT NOT NULL UNIQUE,
            conversation_id TEXT NOT NULL REFERENCES conversations(id),
            specification_id TEXT NOT NULL REFERENCES specifications(id),
            run_id TEXT NOT NULL REFERENCES agent_runs(id),
            predecessor_id TEXT REFERENCES proposals(id),
            evidence TEXT NOT NULL, status TEXT NOT NULL,
            -- Encoding of group_digest and base_revision (crate::digest); the baseline has only 2.
            digest_version INTEGER NOT NULL CHECK(digest_version=2)
        );
        CREATE INDEX proposals_conversation ON proposals(conversation_id,ordinal);
        CREATE TABLE agent_result_receipts (
            run_id TEXT PRIMARY KEY REFERENCES agent_runs(id),
            digest TEXT NOT NULL, proposal_id TEXT REFERENCES proposals(id)
        );
        CREATE TABLE proposal_conflicts (
            proposal_id TEXT PRIMARY KEY REFERENCES proposals(id), inventory TEXT NOT NULL
        );
        CREATE TABLE source_operations (
            id TEXT PRIMARY KEY, proposal_id TEXT NOT NULL REFERENCES proposals(id),
            specification_id TEXT NOT NULL REFERENCES specifications(id), journal TEXT NOT NULL
        );
        CREATE INDEX source_operations_proposal ON source_operations(proposal_id);
        CREATE INDEX source_operations_specification ON source_operations(specification_id);
        CREATE TABLE source_reservations (
            specification_id TEXT PRIMARY KEY REFERENCES specifications(id),
            operation_id TEXT NOT NULL UNIQUE REFERENCES source_operations(id)
        );";

/// Schema 22 → 23 (SPEC-009 design, "Persistence and compatibility"): a proposal's origin is
/// tagged `local_run` (a required `agent_runs` reference, as before) or `peer_publication` (no
/// run; the authenticated submitter person, the claimed agent and the shared session operation
/// that carried it). The table is rebuilt because `run_id` loses its `NOT NULL`; every existing
/// row is copied unchanged (identity, ordinal, evidence, status, digest version) as `local_run`,
/// and the references from source operations, conflicts, receipts and predecessors keep naming
/// the same identities. Older builds refuse a schema 23 store.
pub(crate) fn upgrade_to_23(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE proposals_v23 (
            ordinal INTEGER PRIMARY KEY AUTOINCREMENT,
            id TEXT NOT NULL UNIQUE,
            conversation_id TEXT NOT NULL REFERENCES conversations(id),
            specification_id TEXT NOT NULL REFERENCES specifications(id),
            origin TEXT NOT NULL CHECK(origin IN ('local_run','peer_publication')),
            run_id TEXT REFERENCES agent_runs(id),
            person_id TEXT REFERENCES people(id),
            agent_provider TEXT,
            agent_model TEXT,
            share_session TEXT,
            share_operation TEXT,
            predecessor_id TEXT REFERENCES proposals(id),
            evidence TEXT NOT NULL, status TEXT NOT NULL,
            -- Encoding of group_digest and base_revision (crate::digest); the baseline has only 2.
            digest_version INTEGER NOT NULL CHECK(digest_version=2),
            CHECK(CASE origin
                WHEN 'local_run' THEN run_id IS NOT NULL AND person_id IS NULL
                    AND agent_provider IS NULL AND agent_model IS NULL
                    AND share_session IS NULL AND share_operation IS NULL
                ELSE run_id IS NULL AND person_id IS NOT NULL AND person_id<>'self'
                    AND length(agent_provider)>0 AND agent_model IS NOT NULL
                    AND length(share_session)=36 AND length(share_operation)=36
            END)
        );
        INSERT INTO proposals_v23(ordinal,id,conversation_id,specification_id,origin,run_id,
            predecessor_id,evidence,status,digest_version)
        SELECT ordinal,id,conversation_id,specification_id,'local_run',run_id,predecessor_id,
            evidence,status,digest_version
        FROM proposals;",
    )?;
    crate::storage::rebuild_table(connection, "proposals", "proposals_v23")?;
    connection.execute_batch(
        "CREATE INDEX proposals_conversation ON proposals(conversation_id,ordinal);
         CREATE INDEX proposals_share_session ON proposals(share_session,ordinal)
             WHERE share_session IS NOT NULL;",
    )?;
    Ok(())
}

/// Schema 27 → 28 (SPEC-016 DD-09, A3): a proposal's origin may also be `revert`, the inverse
/// of an accepted proposal (`reverted_proposal_id`), composed by a person (`person_id`, `self`
/// for the own person) with no run. The table is rebuilt for the new origin check; every row is
/// copied unchanged (identity, ordinal, origin columns, evidence, status, digest version) with no
/// reverted proposal, and the references from source operations, conflicts, receipts,
/// predecessors and workspaces keep naming the same identities. Evidence is not rewritten: rows
/// recorded before schema 28 keep `replacements` and are read as `Modified` entries.
pub(crate) fn upgrade_to_28(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE proposals_v28 (
            ordinal INTEGER PRIMARY KEY AUTOINCREMENT,
            id TEXT NOT NULL UNIQUE,
            conversation_id TEXT NOT NULL REFERENCES conversations(id),
            specification_id TEXT NOT NULL REFERENCES specifications(id),
            origin TEXT NOT NULL CHECK(origin IN ('local_run','peer_publication','revert')),
            run_id TEXT REFERENCES agent_runs(id),
            person_id TEXT REFERENCES people(id),
            agent_provider TEXT,
            agent_model TEXT,
            share_session TEXT,
            share_operation TEXT,
            predecessor_id TEXT REFERENCES proposals(id),
            reverted_proposal_id TEXT REFERENCES proposals(id),
            evidence TEXT NOT NULL, status TEXT NOT NULL,
            -- Encoding of group_digest and base_revision (crate::digest); the baseline has only 2.
            digest_version INTEGER NOT NULL CHECK(digest_version=2),
            CHECK(CASE origin
                WHEN 'local_run' THEN run_id IS NOT NULL AND person_id IS NULL
                    AND agent_provider IS NULL AND agent_model IS NULL
                    AND share_session IS NULL AND share_operation IS NULL
                    AND reverted_proposal_id IS NULL
                WHEN 'revert' THEN run_id IS NULL AND person_id IS NOT NULL
                    AND agent_provider IS NULL AND agent_model IS NULL
                    AND share_session IS NULL AND share_operation IS NULL
                    AND reverted_proposal_id IS NOT NULL
                ELSE run_id IS NULL AND person_id IS NOT NULL AND person_id<>'self'
                    AND length(agent_provider)>0 AND agent_model IS NOT NULL
                    AND length(share_session)=36 AND length(share_operation)=36
                    AND reverted_proposal_id IS NULL
            END)
        );
        INSERT INTO proposals_v28(ordinal,id,conversation_id,specification_id,origin,run_id,
            person_id,agent_provider,agent_model,share_session,share_operation,predecessor_id,
            reverted_proposal_id,evidence,status,digest_version)
        SELECT ordinal,id,conversation_id,specification_id,origin,run_id,person_id,
            agent_provider,agent_model,share_session,share_operation,predecessor_id,NULL,
            evidence,status,digest_version
        FROM proposals;",
    )?;
    crate::storage::rebuild_table(connection, "proposals", "proposals_v28")?;
    connection.execute_batch(
        "CREATE INDEX proposals_conversation ON proposals(conversation_id,ordinal);
         CREATE INDEX proposals_share_session ON proposals(share_session,ordinal)
             WHERE share_session IS NOT NULL;
         CREATE INDEX proposals_reverted ON proposals(reverted_proposal_id)
             WHERE reverted_proposal_id IS NOT NULL;",
    )?;
    Ok(())
}

/// Inserts a sealed pending proposal with its origin columns, inside the caller's transaction.
pub(super) fn insert(connection: &Connection, proposal: &Proposal) -> Result<(), WorkbenchError> {
    let summary = &proposal.summary;
    let publication = summary.origin.publication();
    connection.execute(
        "INSERT INTO proposals(id,conversation_id,specification_id,origin,run_id,person_id,
            agent_provider,agent_model,share_session,share_operation,predecessor_id,
            reverted_proposal_id,evidence,status,digest_version)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
        params![
            summary.proposal_id,
            summary.conversation_id,
            summary.specification_id,
            stored_origin(&summary.origin),
            summary.origin.run_id(),
            summary.origin.person_id(),
            publication.map(|p| &p.agent_provider),
            publication.map(|p| &p.agent_model),
            publication.map(|p| &p.session),
            publication.map(|p| &p.operation),
            summary.predecessor_id,
            summary.origin.reverted_proposal_id(),
            serde_json::to_string(proposal)?,
            serde_json::to_string(&ProposalStatus::Pending)?,
            crate::digest::DIGEST_VERSION
        ],
    )?;
    Ok(())
}

/// The `origin` column value of a proposal's tag, shared by change and creation proposals. A
/// creation proposal is never a `revert`; its table refuses that value.
pub(super) fn stored_origin(origin: &ProposalOrigin) -> &'static str {
    match origin {
        ProposalOrigin::LocalRun { .. } => "local_run",
        ProposalOrigin::PeerPublication { .. } => "peer_publication",
        ProposalOrigin::Revert { .. } => "revert",
    }
}

/// The origin columns of a stored change or creation proposal row. `creation_proposals` has no
/// `reverted_proposal_id` column, so a creation row never states a revert.
pub(super) struct StoredOrigin {
    origin: String,
    run_id: Option<String>,
    person_id: Option<String>,
    agent_provider: Option<String>,
    agent_model: Option<String>,
    share_session: Option<String>,
    share_operation: Option<String>,
    reverted_proposal_id: Option<String>,
}

impl StoredOrigin {
    /// The origin columns in the order [`Self::read`] expects.
    pub(super) const COLUMNS: &'static str =
        "origin,run_id,person_id,agent_provider,agent_model,share_session,share_operation";
    /// The origin columns of a `proposals` row, in the order [`Self::read_proposal`] expects.
    const PROPOSAL_COLUMNS: &'static str = "origin,run_id,person_id,agent_provider,agent_model,\
        share_session,share_operation,reverted_proposal_id";

    /// Reads [`Self::COLUMNS`] starting at column `first`.
    pub(super) fn read(row: &rusqlite::Row<'_>, first: usize) -> rusqlite::Result<Self> {
        Ok(Self {
            origin: row.get(first)?,
            run_id: row.get(first + 1)?,
            person_id: row.get(first + 2)?,
            agent_provider: row.get(first + 3)?,
            agent_model: row.get(first + 4)?,
            share_session: row.get(first + 5)?,
            share_operation: row.get(first + 6)?,
            reverted_proposal_id: None,
        })
    }

    /// Reads [`Self::PROPOSAL_COLUMNS`] starting at column `first`.
    fn read_proposal(row: &rusqlite::Row<'_>, first: usize) -> rusqlite::Result<Self> {
        Ok(Self {
            reverted_proposal_id: row.get(first + 7)?,
            ..Self::read(row, first)?
        })
    }

    /// Whether the row's queryable origin columns state the evidence's origin.
    pub(super) fn states(&self, origin: &ProposalOrigin) -> bool {
        let publication = origin.publication();
        self.origin == stored_origin(origin)
            && self.run_id.as_deref() == origin.run_id()
            && self.person_id.as_deref() == origin.person_id()
            && self.agent_provider.as_deref() == publication.map(|p| p.agent_provider.as_str())
            && self.agent_model.as_deref() == publication.map(|p| p.agent_model.as_str())
            && self.share_session.as_deref() == publication.map(|p| p.session.as_str())
            && self.share_operation.as_deref() == publication.map(|p| p.operation.as_str())
            && self.reverted_proposal_id.as_deref() == origin.reverted_proposal_id()
    }
}

/// Loads and verifies one retained proposal: its evidence in either shape, its group digest in
/// the shape's domain, its base revision and its origin columns. Any mismatch, or evidence that
/// does not decode, is `RecoveryRequired`.
pub(super) fn load(connection: &Connection, id: &str) -> Result<Proposal, WorkbenchError> {
    let record = connection
        .query_row(
            &format!(
                "SELECT ordinal,evidence,status,digest_version,{} FROM proposals WHERE id=?1",
                StoredOrigin::PROPOSAL_COLUMNS
            ),
            [id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    StoredOrigin::read_proposal(row, 4)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| WorkbenchError::Unavailable("The proposal is not retained.".into()))?;
    let failed = || {
        WorkbenchError::RecoveryRequired(
            "Proposal evidence failed its immutable digest check.".into(),
        )
    };
    let mut proposal: Proposal = serde_json::from_str(&record.1).map_err(|_| failed())?;
    let group = group_digest(&proposal).map_err(|_| failed())?;
    if record.3 != crate::digest::DIGEST_VERSION
        || proposal.summary.proposal_id != id
        || group != proposal.summary.group_digest
        || base_revision(&proposal.inventory) != proposal.summary.base_revision
        || !record.4.states(&proposal.summary.origin)
        // Only a local run's turn change is made in place (SPEC-035 D5).
        || (proposal.summary.applied_in_place && proposal.summary.origin.run_id().is_none())
    {
        return Err(failed());
    }
    proposal.summary.ordinal = record.0;
    proposal.summary.status = serde_json::from_str(&record.2)?;
    // A local run's committed answer is the message with the run's identity.
    if let Some(run_id) = proposal.summary.origin.run_id() {
        let answer: Option<String> = connection
            .query_row(
                "SELECT id FROM messages WHERE id=?1 AND conversation_id=?2",
                params![run_id, proposal.summary.conversation_id],
                |row| row.get(0),
            )
            .optional()?;
        if answer.is_some() {
            proposal.summary.after_message_id = answer;
        }
    }
    proposal.summary.reverted_by = reverted_by(connection, id)?;
    if proposal.summary.applied_in_place {
        let undone = undone_paths(connection, id)?;
        // A turn change is undone as a whole only once every file is (SPEC-035 D5).
        if !proposal
            .entries
            .iter()
            .all(|entry| undone.contains(&entry.relative_path))
        {
            proposal.summary.reverted_by = None;
        }
        proposal.summary.undone_paths = undone;
    }
    if let Some(operation) = operation(connection, id)? {
        // Applied partial decisions leave the remaining proposal available.
        proposal.summary.operation_status = if operation.status == SourceOperationStatus::Applied
            && operation.remaining.as_ref().is_some_and(|r| !r.is_empty())
        {
            None
        } else {
            Some(operation.status)
        };
        proposal.summary.diagnostic = match (operation.diagnostic, operation.cleanup_diagnostic) {
            (Some(source), Some(cleanup)) => Some(format!("{source} {cleanup}")),
            (source, cleanup) => source.or(cleanup),
        };
    }
    Ok(proposal)
}

/// The latest accepted `Revert` of a proposal that has not itself been reverted (reverting a
/// revert makes the original proposal's changes current again).
fn reverted_by(connection: &Connection, id: &str) -> Result<Option<String>, WorkbenchError> {
    let accepted = serde_json::to_string(&ProposalStatus::Accepted)?;
    Ok(connection
        .query_row(
            "SELECT inverse.id FROM proposals inverse
             WHERE inverse.reverted_proposal_id=?1 AND inverse.status=?2
               AND NOT EXISTS(SELECT 1 FROM proposals again
                              WHERE again.reverted_proposal_id=inverse.id AND again.status=?2)
             ORDER BY inverse.ordinal DESC LIMIT 1",
            params![id, accepted],
            |row| row.get(0),
        )
        .optional()?)
}

/// The files of turn change `id` that accepted Undos (`Revert` proposals of it that were not
/// themselves reverted) changed back, sorted.
pub(super) fn undone_paths(
    connection: &Connection,
    id: &str,
) -> Result<Vec<String>, WorkbenchError> {
    let accepted = serde_json::to_string(&ProposalStatus::Accepted)?;
    let paths = connection
        .prepare(
            "SELECT DISTINCT json_extract(entry.value,'$.relative_path') FROM proposals inverse,
                 json_each(inverse.evidence,'$.entries') entry
             WHERE inverse.reverted_proposal_id=?1 AND inverse.status=?2
               AND NOT EXISTS(SELECT 1 FROM proposals again
                              WHERE again.reverted_proposal_id=inverse.id AND again.status=?2)
             ORDER BY 1",
        )?
        .query_map(params![id, accepted], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(paths)
}

pub(super) fn operation(
    connection: &Connection,
    proposal_id: &str,
) -> Result<Option<SourceOperation>, WorkbenchError> {
    connection
        .query_row(
            "SELECT journal FROM source_operations WHERE proposal_id=?1 ORDER BY rowid DESC LIMIT 1",
            [proposal_id],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .map(|text| serde_json::from_str(&text).map_err(Into::into))
        .transpose()
}

/// Every operation record of a proposal, in admission order.
pub(super) fn operations(
    connection: &Connection,
    proposal_id: &str,
) -> Result<Vec<SourceOperation>, WorkbenchError> {
    let journals = connection
        .prepare("SELECT journal FROM source_operations WHERE proposal_id=?1 ORDER BY rowid")?
        .query_map([proposal_id], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    journals
        .iter()
        .map(|journal| serde_json::from_str(journal).map_err(Into::into))
        .collect()
}

/// One operation record by its identity.
pub(super) fn operation_by_id(
    connection: &Connection,
    operation_id: &str,
) -> Result<SourceOperation, WorkbenchError> {
    let journal: String = connection
        .query_row(
            "SELECT journal FROM source_operations WHERE id=?1",
            [operation_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| {
            WorkbenchError::RecoveryRequired(
                "A source reservation lost its operation record.".into(),
            )
        })?;
    serde_json::from_str(&journal).map_err(|error| {
        WorkbenchError::RecoveryRequired(format!(
            "The source operation record is unreadable: {error}"
        ))
    })
}

pub(super) fn save_operation(
    store: &Store,
    operation: &SourceOperation,
) -> Result<(), WorkbenchError> {
    store.connection.execute(
        "UPDATE source_operations SET journal=?2 WHERE id=?1",
        params![operation.id, serde_json::to_string(operation)?],
    )?;
    Ok(())
}

pub(super) fn set_status(
    store: &Store,
    id: &str,
    status: ProposalStatus,
) -> Result<(), WorkbenchError> {
    set_status_on(&store.connection, id, status)
}

/// [`set_status`] on any writer connection, for callers inside their own transaction.
pub(super) fn set_status_on(
    connection: &Connection,
    id: &str,
    status: ProposalStatus,
) -> Result<(), WorkbenchError> {
    connection.execute(
        "UPDATE proposals SET status=?2 WHERE id=?1",
        params![id, serde_json::to_string(&status)?],
    )?;
    Ok(())
}

/// Reads and verifies one retained object of the data directory `directory`.
pub(crate) fn object(directory: &Path, digest: &str) -> Result<Vec<u8>, WorkbenchError> {
    crate::storage::read_object(directory, digest)
}

/// The database inputs of a proposal detail, read before any object file is opened.
pub(super) struct DetailRecords {
    accepted_block_count: u64,
    conflict: Option<Vec<SourceEntry>>,
}

impl DetailRecords {
    pub(super) fn read(connection: &Connection, proposal_id: &str) -> Result<Self, WorkbenchError> {
        let accepted_block_count: i64 = connection.query_row(
            "SELECT COALESCE(MAX(CAST(json_extract(journal,'$.accepted_block_count') AS INTEGER)),0)
             FROM source_operations WHERE proposal_id=?1 AND json_extract(journal,'$.status')='Applied'",
            [proposal_id], |row| row.get(0))?;
        let accepted_block_count = u64::try_from(accepted_block_count).map_err(|_| {
            WorkbenchError::RecoveryRequired(
                "Invalid accepted block count in source history.".into(),
            )
        })?;
        let conflict: Option<String> = connection
            .query_row(
                "SELECT inventory FROM proposal_conflicts WHERE proposal_id=?1 ORDER BY rowid DESC LIMIT 1",
                [proposal_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(Self {
            accepted_block_count,
            conflict: conflict
                .map(|inventory| serde_json::from_str(&inventory))
                .transpose()?,
        })
    }
}

/// Builds a proposal detail from retained objects; reads files only.
pub(super) fn detail(
    directory: &Path,
    proposal: Proposal,
    records: DetailRecords,
) -> Result<ProposalDetail, WorkbenchError> {
    let DetailRecords {
        accepted_block_count,
        conflict,
    } = records;
    let pairs = super::blocks::rename_pairs(&proposal.entries);
    let mut text_budget = 4 * 1024 * 1024_usize;
    let files = proposal
        .entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let before = entry
                .before_digest
                .as_deref()
                .map(|digest| object(directory, digest))
                .transpose()?;
            let after = entry
                .after_digest
                .as_deref()
                .map(|digest| object(directory, digest))
                .transpose()?;
            let text_bytes = before.iter().chain(&after).map(Vec::len).sum::<usize>();
            let text_diff_available = text_bytes <= text_budget
                && before
                    .iter()
                    .chain(&after)
                    .all(|bytes| files::review_text(bytes).is_some());
            if text_diff_available {
                text_budget -= text_bytes;
            }
            let before_source = if !text_diff_available {
                None
            } else {
                before
                    .as_deref()
                    .and_then(files::review_text)
                    .map(str::to_owned)
            };
            let after_source = if !text_diff_available {
                None
            } else {
                after
                    .as_deref()
                    .and_then(files::review_text)
                    .map(str::to_owned)
            };
            let after_html = after_source.as_deref().and_then(|after| {
                matches!(
                    files::kind(&entry.relative_path),
                    crate::DocumentKind::Markdown
                )
                .then(|| crate::reader::render_message(after))
            });
            let blocks = match (entry.kind, &before_source, &after_source) {
                (EntryKind::Modified, Some(before), Some(after)) => {
                    super::blocks::compute(before, after)?
                }
                _ => {
                    let group = super::blocks::whole_file_group(&pairs, index)
                        .into_iter()
                        .map(|member| &proposal.entries[member])
                        .collect::<Vec<_>>();
                    vec![super::blocks::whole_file_block(
                        super::blocks::whole_file_block_id(&group),
                        before_source.as_deref(),
                        after_source.as_deref(),
                    )]
                }
            };
            let renamed_from = pairs
                .iter()
                .find(|(_, added)| *added == index)
                .map(|(deleted, _)| proposal.entries[*deleted].relative_path.clone());
            Ok(ProposalFile {
                text_diff_available,
                relative_path: entry.relative_path.clone(),
                kind: entry.kind,
                before_source,
                after_source,
                after_html,
                before_revision: entry.before_digest.clone(),
                after_revision: entry.after_digest.clone(),
                renamed_from,
                blocks,
            })
        })
        .collect::<Result<Vec<_>, WorkbenchError>>()?;
    let mut current_files = Vec::new();
    if let Some(inventory) = conflict {
        for affected in &proposal.entries {
            let current = inventory
                .iter()
                .find(|entry| entry.relative_path == affected.relative_path);
            current_files.push(ProposalCurrentFile {
                relative_path: affected.relative_path.clone(),
                bytes: current
                    .map(|entry| object(directory, &entry.digest))
                    .transpose()?,
                revision: current.map(|entry| entry.digest.clone()),
            });
        }
    }
    Ok(ProposalDetail {
        summary: proposal.summary,
        files,
        current_files,
        acceptance_digest: None,
        changed_paths: Vec::new(),
        acceptance_diagnostic: None,
        accepted_block_count,
        exhausted_fix_attempts: None,
        model_changes: Vec::new(),
    })
}

#[cfg(test)]
#[path = "persistence_tests.rs"]
mod tests;
