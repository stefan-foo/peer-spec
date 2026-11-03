//! Proposal review: a discussion's suggestions, the core's presentation of one, and the decisions
//! that accept or reject it. The core owns every rule: which decisions the displayed evidence
//! permits (`proposal_presentation`), where a suggestion sits in its discussion, and the
//! revalidation of status, source operation, group digest, base revision and reviewed acceptance
//! digest under the writer when a decision is sent. A decision that the platform cannot carry out
//! (a volume without persistent identity) is refused by the core as `unavailable` with its reason.
//! These commands only forward on the matching execution lane: reads on the interactive
//! lane, decisions on the mutation lane. Decisions publish `DocumentChanged` and `RecoveryChanged`
//! notices from the core; nothing here polls.

use peer_spec_core::review::presentation::{is_outstanding, placement_message_id};
use peer_spec_core::review::{
    ProposalDetail, ProposalPresentation, ProposalSummary, Revertibility, TurnUndo, UndoChoices,
};
use peer_spec_core::{Lane, WorkbenchFailure};
use serde::Serialize;
use tauri::State;

use super::{submit, workbench};
use crate::state::LaunchedWorkbench;

/// Retained creation versions for one discussion, including decided history.
#[tauri::command(rename_all = "snake_case")]
pub async fn list_creation_proposals(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
) -> Result<Vec<peer_spec_core::review::CreationProposalSummary>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.list_creation_proposals(&conversation_id)
    })
    .await
}

/// Exact proposed source and current destination plan.
#[tauri::command(rename_all = "snake_case")]
pub async fn read_creation_proposal(
    launched: State<'_, LaunchedWorkbench>,
    proposal_id: String,
) -> Result<peer_spec_core::review::CreationProposalDetail, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.read_creation_proposal(&proposal_id)
    })
    .await
}

/// Rechecks the optional reviewed folder override and returns its core plan identity.
#[tauri::command(rename_all = "snake_case")]
pub async fn preview_creation_proposal(
    launched: State<'_, LaunchedWorkbench>,
    proposal_id: String,
    folder: Option<String>,
) -> Result<peer_spec_core::CreationPlan, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.preview_creation_proposal(&proposal_id, folder)
    })
    .await
}

/// Records rejection while preserving immutable evidence.
#[tauri::command(rename_all = "snake_case")]
pub async fn reject_creation_proposal(
    launched: State<'_, LaunchedWorkbench>,
    proposal_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.reject_creation_proposal(&proposal_id)
    })
    .await
}

/// All current outstanding versions and remaining affected files, as derived by the core.
#[tauri::command(rename_all = "snake_case")]
pub async fn outstanding_proposals(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<peer_spec_core::review::OutstandingProposals, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.outstanding_proposals(&specification_id)
    })
    .await
}

/// One suggestion of a discussion's history with the two values the core derives from its stored
/// row, so the interface shows and groups it without a presentation read: the message it follows
/// and whether it can still be decided. Both come from the core's presentation rules, never from the interface.
#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct ProposalRow {
    #[serde(flatten)]
    pub summary: ProposalSummary,
    /// The core's `placement_message_id`: the answer the run committed, else the last message at
    /// publication, else the run identity.
    pub placement_message_id: String,
    /// The core's `is_outstanding`: pending or conflicted, so decisions may be possible.
    pub is_outstanding: bool,
}

impl From<ProposalSummary> for ProposalRow {
    fn from(summary: ProposalSummary) -> Self {
        Self {
            placement_message_id: placement_message_id(&summary).to_owned(),
            is_outstanding: is_outstanding(summary.status),
            summary,
        }
    }
}

/// Up to fifty suggestions of the discussion after `after_ordinal` (0 for the first page), in
/// creation order.
#[tauri::command(rename_all = "snake_case")]
pub async fn list_proposals(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
    after_ordinal: i64,
) -> Result<Vec<ProposalRow>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.list_proposals(&conversation_id, after_ordinal)
    })
    .await
    .map(|rows| rows.into_iter().map(ProposalRow::from).collect())
}

/// The discussion's newest suggestion, however much history the interface loaded, or `null`.
#[tauri::command(rename_all = "snake_case")]
pub async fn latest_proposal(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
) -> Result<Option<ProposalRow>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.latest_proposal(&conversation_id)
    })
    .await
    .map(|row| row.map(ProposalRow::from))
}

/// One suggestion as the interface shows it: its current preview (the retained evidence once
/// decided), the decisions it offers, its place in the discussion and each file's inline
/// placement. Reading decides nothing and changes no source.
#[tauri::command(rename_all = "snake_case")]
pub async fn proposal_presentation(
    launched: State<'_, LaunchedWorkbench>,
    proposal_id: String,
) -> Result<ProposalPresentation, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.proposal_presentation(&proposal_id)
    })
    .await
}

/// Accepts every remaining change of the reviewed preview whose `acceptance_digest` the interface
/// displayed; a changed target is refused and needs another preview.
#[tauri::command(rename_all = "snake_case")]
pub async fn accept_reviewed_proposal(
    launched: State<'_, LaunchedWorkbench>,
    proposal_id: String,
    group_digest: String,
    expected_base_revision: String,
    acceptance_digest: String,
) -> Result<ProposalDetail, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.accept_reviewed_proposal(
            &proposal_id,
            &group_digest,
            &expected_base_revision,
            &acceptance_digest,
        )
    })
    .await
}

/// Accepts exactly one displayed block of the reviewed preview, leaving the other changes pending.
#[tauri::command(rename_all = "snake_case")]
pub async fn accept_proposal_block(
    launched: State<'_, LaunchedWorkbench>,
    proposal_id: String,
    group_digest: String,
    expected_base_revision: String,
    acceptance_digest: String,
    relative_path: String,
    block_id: String,
) -> Result<ProposalDetail, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.accept_proposal_block(
            &proposal_id,
            &group_digest,
            &expected_base_revision,
            &acceptance_digest,
            &relative_path,
            &block_id,
        )
    })
    .await
}

/// Rejects the suggestion without changing source files or the discussion's resolution; blocks
/// already accepted stay.
#[tauri::command(rename_all = "snake_case")]
pub async fn reject_proposal(
    launched: State<'_, LaunchedWorkbench>,
    proposal_id: String,
    group_digest: String,
    expected_base_revision: String,
) -> Result<ProposalDetail, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.reject_proposal(&proposal_id, &group_digest, &expected_base_revision)
    })
    .await
}

/// Whether an applied suggestion can be reverted now, or why not (`Changed` names the files).
/// Host-only: a guest replica reports `NotAvailableHere`. Reads only.
#[tauri::command(rename_all = "snake_case")]
pub async fn proposal_revertibility(
    launched: State<'_, LaunchedWorkbench>,
    proposal_id: String,
) -> Result<Revertibility, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.proposal_revertibility(&proposal_id)
    })
    .await
}

/// Undoes an in-place turn change (SPEC-035 D5): every file not undone yet when `paths` is
/// empty, else those files. Files changed after the turn are not overwritten: the core answers
/// `Changed` with them, and Undo is sent again with the person's Keep mine / Restore `choices`.
#[tauri::command(rename_all = "snake_case")]
pub async fn undo_turn_change(
    launched: State<'_, LaunchedWorkbench>,
    proposal_id: String,
    paths: Vec<String>,
    choices: UndoChoices,
) -> Result<TurnUndo, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.undo_turn_change(&proposal_id, &paths, &choices)
    })
    .await
}

/// Reverts an applied suggestion: the core publishes its inverse in the same discussion and
/// accepts it through the normal acceptance path. Returns the inverse; refused as a conflict with
/// the reason when it cannot be reverted.
#[tauri::command(rename_all = "snake_case")]
pub async fn revert_proposal(
    launched: State<'_, LaunchedWorkbench>,
    proposal_id: String,
) -> Result<ProposalDetail, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.revert_proposal(&proposal_id)
    })
    .await
}
