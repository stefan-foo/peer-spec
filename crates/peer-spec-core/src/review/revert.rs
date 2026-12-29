//! Revert of an applied proposal (SPEC-016 DD-05, A5). The inverse is composed from the
//! proposal's `Applied` source operations, never from its base: per file, the bytes the first
//! operation displaced and the bytes and identity the last one wrote. Revert publishes the inverse
//! as a pending `Revert` proposal and accepts it through the normal acceptance path, so its
//! application, journal, recovery and decision marks are those of any acceptance.
//!
//! Host-only (Q4): a guest replica's files change only by its host's revisions, so a replica
//! reports [`Revertibility::NotAvailableHere`]. A proposal has at most one inverse waiting for a
//! decision: Revert again returns it instead of publishing another.
//!
//! A case-only rename (`A.md` → `a.md`) inverts to the opposite rename pair: on a
//! case-insensitive folder the deleted old name opens the renamed file, which is accepted as that
//! file, and acceptance handles the pair as it handles any case-only rename (REQ-104.3).
//!
//! Records come from the read pool and files are read with nothing held; only the publication of
//! the inverse is a writer section. Depends on `persistence` (proposal and operation records),
//! `journal` (the identities written), `files` (the current targets) and the parent module's
//! publication and acceptance.
use super::{persistence, types::*, *};
use crate::journal::{StepKind, Steps};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

/// Whether an applied proposal can be reverted now (SPEC-016 A5); interfaces show the reason a
/// disabled Revert gives ([`Self::reason`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum Revertibility {
    /// Every file is still as the proposal's operations left it, and its earlier text is retained.
    Revertible,
    /// These files changed after the proposal was applied; nothing is reverted in part.
    Changed { files: Vec<String> },
    /// A retained copy of the text, or the record of a written file, is missing.
    MissingEvidence,
    /// No file is left to change back: nothing was applied (or it was already satisfied), or the
    /// operations changed nothing in sum.
    NotApplied,
    /// An operation of the proposal is still being applied or awaits recovery; Revert is possible
    /// once it settles.
    Unsettled,
    /// This device holds a guest replica of the specification; only its host reverts.
    NotAvailableHere,
}

impl Revertibility {
    /// Why Revert is unavailable, as the interface says it (A12); `None` when it is available.
    pub fn reason(&self) -> Option<String> {
        match self {
            Self::Revertible => None,
            Self::Changed { files } => Some(format!(
                "Can't revert: {} changed after this was applied",
                files.join(", ")
            )),
            Self::MissingEvidence => {
                Some("Can't revert: the saved copy of the earlier text is missing".into())
            }
            Self::NotApplied => Some("Nothing to revert: no file was changed".into()),
            Self::Unsettled => Some(
                "Can't revert yet: this change is still being applied or needs recovery".into(),
            ),
            Self::NotAvailableHere => Some("Only the host can revert".into()),
        }
    }
}

impl Workbench {
    /// Whether `proposal_id` can be reverted now: every file its applied operations wrote is
    /// still at the written bytes and identity, every deleted file is still absent and every
    /// earlier text is retained. Reads records through the read pool, then the affected files
    /// with nothing held; changes nothing.
    pub fn proposal_revertibility(
        &self,
        proposal_id: &str,
    ) -> Result<Revertibility, WorkbenchError> {
        let (_, plan) = plan(&self.core, proposal_id, &Selection::default())?;
        Ok(plan.err().unwrap_or(Revertibility::Revertible))
    }

    /// Undoes a turn change (SPEC-035 D5): the files `paths` names (every file not undone yet
    /// when empty) go back to their text before the agent's turn, through an inverse `Revert`
    /// proposal accepted by the normal, journaled acceptance path, which records the Undo in local
    /// history. A file whose current text is no longer the agent's, or that another agent may have
    /// changed at the same time, is not overwritten: unless `choices` decides it (keeping leaves
    /// it out, restoring overwrites it), nothing is undone and [`TurnUndo::Changed`] names every such
    /// file, so the interface can ask. No in-place turn of the specification may run meanwhile.
    ///
    /// Errors: `InvalidInput` for a proposal that is no turn change or a path it does not change;
    /// `Conflict` while an in-place turn of the specification runs, while an earlier Undo of it
    /// still waits, or with the reason of [`Revertibility`] (nothing left to undo, a missing
    /// retained text, a guest's replica); acceptance's errors.
    pub fn undo_turn_change(
        &self,
        proposal_id: &str,
        paths: &[String],
        choices: &UndoChoices,
    ) -> Result<TurnUndo, WorkbenchError> {
        let specification_id = {
            let reads = self.core.reads()?;
            let proposal = persistence::load(&reads, proposal_id)?;
            if !proposal.summary.applied_in_place {
                return Err(WorkbenchError::InvalidInput(
                    "Only a change your agent made in place can be undone here.".into(),
                ));
            }
            if let Some(unknown) = paths.iter().find(|path| {
                !proposal
                    .entries
                    .iter()
                    .any(|entry| &entry.relative_path == *path)
            }) {
                return Err(WorkbenchError::InvalidInput(format!(
                    "{unknown} is not part of this change."
                )));
            }
            if waiting_inverse(&reads, proposal_id)?.is_some() {
                return Err(WorkbenchError::Conflict(
                    "An earlier Undo of this change is still waiting. Look at it in the discussion."
                        .into(),
                ));
            }
            proposal.summary.specification_id
        };
        // No in-place turn writes the files while they are checked and restored.
        let _hold = self.core.in_place_turns().hold_now(&specification_id)?;
        let selection = Selection {
            paths: paths.iter().cloned().collect(),
            keep_mine: choices.keep_mine.iter().cloned().collect(),
            restore: choices.restore.iter().cloned().collect(),
        };
        let (records, plan) = plan(&self.core, proposal_id, &selection)?;
        let inverse = match plan {
            Ok(inverse) => inverse,
            Err(Revertibility::Changed { files }) => {
                let new = |entry: &&Entry| {
                    entry.before_digest.is_none() && files.contains(&entry.relative_path)
                };
                let entries = records.proposal.entries.iter().filter(new);
                let added = entries.map(|entry| entry.relative_path.clone()).collect();
                return Ok(TurnUndo::Changed { files, added });
            }
            Err(Revertibility::NotApplied) if *choices != UndoChoices::default() => {
                return Ok(TurnUndo::Unchanged);
            }
            Err(refusal) => {
                return Err(WorkbenchError::Conflict(
                    refusal.reason().unwrap_or_default(),
                ));
            }
        };
        let summary = {
            let state = self.writer()?;
            let summary = publish_inverse(&state.store.connection, &records, inverse)?;
            publish_decision(&state, &summary.specification_id)?;
            summary
        };
        let undo = self.accept_review(
            &summary.proposal_id,
            &summary.group_digest,
            &summary.base_revision,
            None,
            None,
        )?;
        Ok(TurnUndo::Undone { undo })
    }

    /// Reverts an applied proposal (REQ-103): publishes its inverse as a pending proposal of the
    /// same discussion (origin `Revert`, naming the reverted proposal and the own person), then
    /// accepts it through the normal acceptance path. Returns the inverse's detail. An inverse
    /// still pending or conflicted from an earlier Revert is returned as it is (with its preview),
    /// and nothing is published again.
    ///
    /// Errors: `Conflict` with the reason of [`Revertibility`] when it cannot be reverted (no file
    /// changes), or when the proposal's operations changed meanwhile. A failure after the inverse
    /// was published leaves it pending and visible with its recovery state, like any acceptance.
    pub fn revert_proposal(&self, proposal_id: &str) -> Result<ProposalDetail, WorkbenchError> {
        // A turn change is undone as a whole, never overwriting a file changed since (D5).
        if persistence::load(&*self.core.reads()?, proposal_id)?
            .summary
            .applied_in_place
        {
            return match self.undo_turn_change(proposal_id, &[], &UndoChoices::default())? {
                TurnUndo::Undone { undo } => Ok(undo),
                // Only choices lead here, and none were given.
                TurnUndo::Unchanged => self.preview_proposal(proposal_id),
                TurnUndo::Changed { files, .. } => Err(WorkbenchError::Conflict(format!(
                    "Can't revert: {} may hold edits that are not from this turn. Undo asks what to keep.",
                    files.join(", ")
                ))),
            };
        }
        let waiting = waiting_inverse(&*self.core.reads()?, proposal_id)?;
        if let Some(inverse) = waiting {
            return self.preview_proposal(&inverse);
        }
        let (records, plan) = plan(&self.core, proposal_id, &Selection::default())?;
        let inverse =
            plan.map_err(|refusal| WorkbenchError::Conflict(refusal.reason().unwrap_or_default()))?;
        let summary = {
            let state = self.writer()?;
            let summary = publish_inverse(&state.store.connection, &records, inverse)?;
            publish_decision(&state, &summary.specification_id)?;
            summary
        };
        self.accept_review(
            &summary.proposal_id,
            &summary.group_digest,
            &summary.base_revision,
            None,
            None,
        )
    }
}

/// What the person chose for the files of a turn change they changed after the agent's turn
/// (SPEC-035 D5), when Undo asked about them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct UndoChoices {
    /// Files kept as they are now: left out of the Undo.
    pub keep_mine: Vec<String>,
    /// Files restored to their text before the turn although they changed since.
    pub restore: Vec<String>,
}

/// The outcome of Undo on a turn change ([`Workbench::undo_turn_change`]).
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind")]
pub enum TurnUndo {
    /// The files are back as they were before the turn: the Undo's detail, accepted.
    Undone { undo: ProposalDetail },
    /// Nothing was undone: these files changed after the agent's turn, or another agent may have
    /// changed them during it. Ask to keep or restore each, then Undo again with the
    /// choices. Restoring one of `added`, which did not exist before the turn, deletes it.
    Changed {
        files: Vec<String>,
        added: Vec<String>,
    },
    /// The choices left nothing to change: every file was kept, or already holds its text from
    /// before the turn.
    Unchanged,
}

/// Which files of a turn change an Undo covers and what was chosen for files changed since; the
/// default covers every file and decides none.
#[derive(Default)]
struct Selection {
    /// Empty for every file not undone yet.
    paths: HashSet<String>,
    keep_mine: HashSet<String>,
    restore: HashSet<String>,
}

/// The database inputs of a revert, read before any file is opened.
struct RevertRecords {
    proposal: Proposal,
    replica: bool,
    /// The specification root's current identity.
    root_identity: String,
    /// Every operation of the proposal in admission order, with its journal steps.
    operations: Vec<(SourceOperation, Steps)>,
}

impl RevertRecords {
    fn read(connection: &rusqlite::Connection, proposal_id: &str) -> Result<Self, WorkbenchError> {
        let proposal = persistence::load(connection, proposal_id)?;
        let specification_id = &proposal.summary.specification_id;
        let replica = crate::collaboration::replica::authority(connection, specification_id)?
            != crate::collaboration::replica::Authority::Local;
        let root_identity = crate::storage::spec_identity(connection, specification_id)?;
        let operations = persistence::operations(connection, proposal_id)?
            .into_iter()
            .map(|operation| {
                let steps = Steps::read(connection, &operation.id)?;
                Ok((operation, steps))
            })
            .collect::<Result<Vec<_>, WorkbenchError>>()?;
        Ok(Self {
            proposal,
            replica,
            root_identity,
            operations,
        })
    }

    /// The operations' identities and states, which the publication checks again.
    fn fingerprint(&self) -> Vec<(&str, SourceOperationStatus)> {
        self.operations
            .iter()
            .map(|(operation, _)| (operation.id.as_str(), operation.status))
            .collect()
    }
}

/// One file the applied operations changed, composed over them in order.
struct Composed {
    relative_path: String,
    /// The digest the first operation displaced; `None` when it added the file.
    before: Option<String>,
    /// What the last operation wrote; `None` when it deleted the file.
    after: Option<Written>,
    /// Another agent may have changed the file too ([`Proposal::uncertain`]).
    uncertain: bool,
}

/// The bytes and identity an operation left at a path. A turn change's agent wrote the bytes
/// itself, so only they are known (`identity` is `None`).
struct Written {
    digest: String,
    identity: Option<String>,
}

/// The inverse proposal's base inventory and entries, both sorted by path.
struct Inverse {
    inventory: Vec<SourceEntry>,
    entries: Vec<Entry>,
}

/// Reads the records, composes the applied operations (or a turn change's entries) per path and
/// checks every target.
fn plan(
    core: &CoreState,
    proposal_id: &str,
    selection: &Selection,
) -> Result<(RevertRecords, Result<Inverse, Revertibility>), WorkbenchError> {
    let records = RevertRecords::read(&*core.reads()?, proposal_id)?;
    let composed = if records.proposal.summary.applied_in_place {
        compose_turn_change(&records, selection)
    } else {
        compose(&records)?
    };
    let composed = match composed {
        Ok(composed) => composed,
        Err(refusal) => return Ok((records, Err(refusal))),
    };
    let row = crate::specification(&core.catalog(), &records.proposal.summary.specification_id)?;
    let root = files::open_root(Path::new(&row.path), Some(&records.root_identity))?;
    let inverse = check(&composed, &root, core.objects(), &selection.restore)?;
    Ok((records, inverse))
}

/// Composes a turn change's entries (SPEC-035 D5): its agent wrote them in place, so each entry
/// is one file's before and after. Files already undone, files the person keeps and, with a
/// selection of paths, files outside it are left out.
fn compose_turn_change(
    records: &RevertRecords,
    selection: &Selection,
) -> Result<Vec<Composed>, Revertibility> {
    if records.replica {
        return Err(Revertibility::NotAvailableHere);
    }
    let summary = &records.proposal.summary;
    let composed: Vec<Composed> = records
        .proposal
        .entries
        .iter()
        .filter(|entry| {
            !summary.undone_paths.contains(&entry.relative_path)
                && !selection.keep_mine.contains(&entry.relative_path)
                && (selection.paths.is_empty() || selection.paths.contains(&entry.relative_path))
        })
        .map(|entry| Composed {
            relative_path: entry.relative_path.clone(),
            before: entry.before_digest.clone(),
            after: entry.after_digest.clone().map(|digest| Written {
                digest,
                identity: None,
            }),
            uncertain: records.proposal.uncertain.contains(&entry.relative_path),
        })
        .collect();
    if composed.is_empty() {
        return Err(Revertibility::NotApplied);
    }
    Ok(composed)
}

/// Composes the `Applied` operations per path in operation order (A5): the first operation's
/// before, the last one's after with the identity its `Installed` or `Swapped` step recorded.
fn compose(
    records: &RevertRecords,
) -> Result<Result<Vec<Composed>, Revertibility>, WorkbenchError> {
    if records.replica {
        return Ok(Err(Revertibility::NotAvailableHere));
    }
    if records.operations.iter().any(|(operation, _)| {
        matches!(
            operation.status,
            SourceOperationStatus::Preparing | SourceOperationStatus::RecoveryRequired
        )
    }) {
        return Ok(Err(Revertibility::Unsettled));
    }
    let mut composed: Vec<Composed> = Vec::new();
    for (operation, steps) in records
        .operations
        .iter()
        .filter(|(operation, _)| operation.status == SourceOperationStatus::Applied)
    {
        for entry in &operation.application.entries {
            let after = match entry.kind {
                EntryKind::Deleted => None,
                EntryKind::Modified | EntryKind::Added => {
                    let Some(identity) = steps
                        .latest_of(
                            &[StepKind::Installed, StepKind::Swapped],
                            &entry.relative_path,
                        )
                        .and_then(|step| step.observed.identity.clone())
                    else {
                        return Ok(Err(Revertibility::MissingEvidence));
                    };
                    Some(Written {
                        digest: entry.after()?.to_owned(),
                        identity: Some(identity),
                    })
                }
            };
            match composed
                .iter_mut()
                .find(|file| file.relative_path == entry.relative_path)
            {
                Some(file) => file.after = after,
                None => composed.push(Composed {
                    relative_path: entry.relative_path.clone(),
                    before: entry.before_digest.clone(),
                    after,
                    uncertain: false,
                }),
            }
        }
    }
    if composed.is_empty() {
        return Ok(Err(Revertibility::NotApplied));
    }
    Ok(Ok(composed))
}

/// Checks each composed file against its target (files only) and builds the inverse: the
/// written bytes become its before, the displaced bytes its after; `Added` and `Deleted` swap.
/// A deleted target that opens the file its case-only rename partner wrote (a case-insensitive
/// folder) counts as absent. Changed targets are reported before missing objects, which only the
/// files the inverse changes need; a composition that changed nothing in sum is `NotApplied`.
///
/// A file in `restore` (a turn change's file the person chose to restore although it changed
/// since, SPEC-035 D5) is not compared: its inverse goes from whatever it holds now to its
/// earlier text.
fn check(
    composed: &[Composed],
    root: &std::fs::File,
    objects: &crate::storage::ObjectStore,
    restore: &HashSet<String>,
) -> Result<Result<Inverse, Revertibility>, WorkbenchError> {
    let mut changed = Vec::new();
    let mut missing = false;
    let mut inventory = Vec::new();
    let mut entries = Vec::new();
    for file in composed {
        let path = SpecPath::parse(&file.relative_path)?;
        if restore.contains(&file.relative_path) {
            let current = match files::read_verified_file_with_cancellation(
                root,
                &path,
                files::ASSET_LIMIT,
                &Cancellation::new(),
            ) {
                Ok(current) => Some(current),
                Err(WorkbenchError::NotFound(_)) => None,
                // Too large to read back, so too large to retain and to restore: it stays as it is.
                Err(WorkbenchError::Limit(_) | WorkbenchError::InvalidInput(_)) => {
                    changed.push(file.relative_path.clone());
                    continue;
                }
                Err(error) => return Err(error),
            };
            let now = current
                .as_ref()
                .map(|current| files::digest(&current.bytes));
            let kind = match (&file.before, &now) {
                (Some(before), Some(now)) if before != now => EntryKind::Modified,
                (None, Some(_)) => EntryKind::Deleted,
                (Some(_), None) => EntryKind::Added,
                // Already as it was before the turn.
                _ => continue,
            };
            if let Some(digest) = &file.before {
                missing |= !crate::storage::contains_object(objects.directory(), digest)?;
            }
            if let Some(current) = current {
                // The current text is the inverse's before side, so it must be retained too.
                objects.install(&files::digest(&current.bytes), &current.bytes)?;
                inventory.push(SourceEntry {
                    relative_path: file.relative_path.clone(),
                    digest: files::digest(&current.bytes),
                    identity: current.identity,
                    size: current.bytes.len(),
                });
            }
            entries.push(Entry {
                relative_path: file.relative_path.clone(),
                kind,
                before_digest: now,
                after_digest: file.before.clone(),
            });
            continue;
        }
        if file.uncertain {
            changed.push(file.relative_path.clone());
            continue;
        }
        let current = match &file.after {
            Some(written) => match files::read_verified_file_with_cancellation(
                root,
                &path,
                files::ASSET_LIMIT,
                &Cancellation::new(),
            ) {
                Ok(current)
                    if files::digest(&current.bytes) == written.digest
                        && written
                            .identity
                            .as_ref()
                            .is_none_or(|identity| &current.identity == identity) =>
                {
                    Some(current)
                }
                Ok(_)
                | Err(
                    WorkbenchError::NotFound(_)
                    | WorkbenchError::Limit(_)
                    | WorkbenchError::InvalidInput(_),
                ) => {
                    changed.push(file.relative_path.clone());
                    continue;
                }
                Err(error) => return Err(error),
            },
            None => match files::open_relative(root, &path, false) {
                Err(WorkbenchError::NotFound(_)) => None,
                Ok(opened)
                    if case_partner(composed, file, &path) == Some(files::identity(&opened)?) =>
                {
                    None
                }
                Ok(_) => {
                    changed.push(file.relative_path.clone());
                    continue;
                }
                Err(error) => return Err(error),
            },
        };
        let written = file.after.as_ref().map(|written| written.digest.clone());
        let kind = match (&file.before, &written) {
            (Some(before), Some(after)) if before != after => EntryKind::Modified,
            (None, Some(_)) => EntryKind::Deleted,
            (Some(_), None) => EntryKind::Added,
            // Changed back in sum, or added and deleted again: nothing to revert here.
            _ => continue,
        };
        for digest in file.before.iter().chain(&written) {
            missing |= !crate::storage::contains_object(objects.directory(), digest)?;
        }
        if let Some(current) = current {
            inventory.push(SourceEntry {
                relative_path: file.relative_path.clone(),
                digest: files::digest(&current.bytes),
                identity: current.identity,
                size: current.bytes.len(),
            });
        }
        entries.push(Entry {
            relative_path: file.relative_path.clone(),
            kind,
            before_digest: written,
            after_digest: file.before.clone(),
        });
    }
    if !changed.is_empty() {
        return Ok(Err(Revertibility::Changed { files: changed }));
    }
    if missing {
        return Ok(Err(Revertibility::MissingEvidence));
    }
    if entries.is_empty() {
        return Ok(Err(Revertibility::NotApplied));
    }
    inventory.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    entries.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    Ok(Ok(Inverse { inventory, entries }))
}

/// The identity a deleted `file` may still open on a case-insensitive folder: the file its
/// case-only rename partner (another composed path naming the same entry when letter case is
/// ignored) wrote.
fn case_partner(composed: &[Composed], file: &Composed, path: &SpecPath) -> Option<String> {
    composed.iter().find_map(|other| {
        let written = other.after.as_ref()?;
        (other.relative_path != file.relative_path
            && SpecPath::parse(&other.relative_path)
                .is_ok_and(|other| other.same_entry(path, crate::platform::NameCase::Insensitive)))
        .then(|| written.identity.clone())
        .flatten()
    })
}

/// The inverse of `proposal_id` still waiting for a decision (pending or conflicted), if any.
fn waiting_inverse(
    connection: &rusqlite::Connection,
    proposal_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT id FROM proposals WHERE reverted_proposal_id=?1 AND status IN (?2,?3)
             ORDER BY ordinal DESC LIMIT 1",
            params![
                proposal_id,
                serde_json::to_string(&ProposalStatus::Pending)?,
                serde_json::to_string(&ProposalStatus::Conflicted)?
            ],
            |row| row.get(0),
        )
        .optional()?)
}

/// Publishes the inverse as a pending `Revert` proposal in one immediate transaction, after
/// checking that the discussion is live, no source operation holds the specification, no other
/// inverse of the proposal waits for a decision and the reverted proposal's operations are those
/// the inverse was composed from. Returns its summary.
fn publish_inverse(
    connection: &rusqlite::Connection,
    records: &RevertRecords,
    inverse: Inverse,
) -> Result<ProposalSummary, WorkbenchError> {
    let reverted = &records.proposal.summary;
    let transaction =
        rusqlite::Transaction::new_unchecked(connection, rusqlite::TransactionBehavior::Immediate)?;
    crate::conversations::deletion::require_live(&transaction, &reverted.conversation_id)?;
    require_no_reservation(&transaction, &reverted.specification_id)?;
    if waiting_inverse(&transaction, &reverted.proposal_id)?.is_some() {
        return Err(WorkbenchError::Conflict(
            "A revert of this suggestion is already waiting for a decision.".into(),
        ));
    }
    let current = persistence::operations(&transaction, &reverted.proposal_id)?;
    let current: Vec<(&str, SourceOperationStatus)> = current
        .iter()
        .map(|operation| (operation.id.as_str(), operation.status))
        .collect();
    if current != records.fingerprint() {
        return Err(WorkbenchError::Conflict(
            "This suggestion's changes were decided again meanwhile. Try Revert again.".into(),
        ));
    }
    let proposal_id = uuid::Uuid::new_v4().to_string();
    insert_proposal(
        &transaction,
        Proposal {
            summary: ProposalSummary {
                ordinal: 0,
                proposal_id: proposal_id.clone(),
                predecessor_id: None,
                conversation_id: reverted.conversation_id.clone(),
                specification_id: reverted.specification_id.clone(),
                origin: ProposalOrigin::Revert {
                    reverted_proposal_id: reverted.proposal_id.clone(),
                    // The person of this device; only a host reverts.
                    actor_person_id: crate::people::SELF_PERSON_ID.into(),
                },
                rationale: rationale(&reverted.rationale),
                group_digest: String::new(),
                base_revision: base_revision(&inverse.inventory),
                affected_paths: Vec::new(),
                status: ProposalStatus::Pending,
                operation_status: None,
                diagnostic: None,
                after_message_id: last_message(&transaction, &reverted.conversation_id)?,
                reverted_by: None,
                applied_in_place: false,
                undone_paths: Vec::new(),
            },
            root_identity: records.root_identity.clone(),
            inventory: inverse.inventory,
            entries: inverse.entries,
            uncertain: Vec::new(),
            shape: EvidenceShape::Entries,
        },
    )?;
    let summary = persistence::load(&transaction, &proposal_id)?.summary;
    transaction.commit()?;
    Ok(summary)
}

/// The inverse's rationale: "Revert" and the reverted rationale's first line, shortened.
fn rationale(reverted: &str) -> String {
    const SHOWN: usize = 200;
    let line = reverted.lines().next().unwrap_or_default().trim();
    let mut shown: String = line.chars().take(SHOWN).collect();
    if line.chars().count() > SHOWN {
        shown.push('…');
    }
    if shown.is_empty() {
        "Revert".into()
    } else {
        format!("Revert: {shown}")
    }
}

#[cfg(test)]
#[path = "revert_tests.rs"]
mod tests;
