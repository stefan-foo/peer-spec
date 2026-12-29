//! Viewer asks: an extension viewer sends the person's request about a selected source passage to
//! their own agent in the background, without a composer (`peer-spec/selection` with action
//! `ask`, `sdk/plugins/README.md`).
//!
//! - **Discussions.** [`Workbench::ask_from_viewer`] either continues the viewer's ongoing
//!   discussion of the document or starts a new one anchored on the passage. A started
//!   discussion goes to your own agent with **Apply directly** and the discussion defaults
//!   (model, mode); a continued one keeps the discussion's own choices. Original source evidence
//!   and private viewer instructions are separate context attachments, never authored message
//!   text. While its turn runs, the request waits as an editable, removable follow-up.
//! - **An empty document** has no passage to anchor on: a request about it (the empty range at
//!   its start) is about the document as a whole. A new discussion is then a specification
//!   discussion whose context names the document, which also makes it the agent's document (its
//!   extension's tools and notes). An empty range in a document with text is refused.
//! - **Ownership.** Which discussions a viewer started is durable (`viewer_discussions`, written
//!   in the submission's transaction), so "continue" finds the same discussion after a restart:
//!   the newest one the viewer of that extension started on the document that is not resolved.
//!   Rows name discussions by plain id and go with the discussion's deletion
//!   ([`forget_discussion`]). The submission's transaction checks again that the discussion
//!   chosen is still the viewer's ongoing one, so two requests sent at once never start two.
//! - **Refusals.** A refused request leaves nothing behind: the draft it prepared is discarded.
//! - **State.** [`Workbench::viewer_asks`] derives what the viewer shows for each such
//!   discussion from its latest discussion turn and that turn's committed result, with the
//!   decisions the viewer may ask for on that change; nothing of it is stored. Answer-only asks
//!   beside a turn do not replace its result.
//!
//! Dependency direction: uses `conversations` (drafts and preferences), `agent::submission`
//! (posting and acting), `ask_context` (original selected source), `review` (proposal records)
//! and the design results' cooking rule.
use super::ask_context::{self, ViewerAskContext, ViewerRequestContext};
use crate::agent::{FollowUpReceipt, FollowUpRequest, SubmitRequest};
use crate::anchors::{AnchorKind, Utf16Range};
use crate::conversations::{ComposerRecipient, DiscussionOwner, Submission};
use crate::digest::DigestEncoder;
use crate::domain::DocumentSelection;
use crate::review::ProposalStatus;
use crate::{Cancellation, Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// The longest request a viewer may send, in Unicode scalar values.
pub const MAXIMUM_ASK_CHARACTERS: usize = 4000;
/// Most discussions [`Workbench::viewer_asks`] lists, newest first.
const LISTED_ASKS: usize = 8;

/// Schema 50 → 51: the discussions extension viewers started. A new table and index only; no
/// existing row changes.
pub(crate) const SCHEMA: &str = "
CREATE TABLE viewer_discussions (
    ordinal INTEGER PRIMARY KEY AUTOINCREMENT,
    conversation_id TEXT NOT NULL UNIQUE,
    specification_id TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    plugin_id TEXT NOT NULL
);
CREATE INDEX viewer_discussions_document
    ON viewer_discussions(specification_id, relative_path, plugin_id, ordinal);";

/// Schema 50 → 51 ([`SCHEMA`]).
pub(crate) fn upgrade_to_51(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(SCHEMA)?;
    Ok(())
}

/// Which discussion a viewer's request goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ViewerConversation {
    /// The viewer's ongoing discussion of the document, or a new one when there is none.
    Continue,
    /// Always a new discussion.
    New,
}

/// A viewer's request for your own agent about a passage of the document it shows.
///
/// On the interface wire every field is required and unknown fields are refused.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ViewerAskRequest {
    /// A UUID the interface chooses; repeating it with the same request returns the same receipt.
    pub submission_id: String,
    pub specification_id: String,
    /// The extension whose viewer shows the document.
    pub plugin_id: String,
    pub relative_path: String,
    /// The revision the viewer shows; another one is refused.
    pub expected_revision: String,
    /// A nonempty passage of that revision, or the empty range at the start of an empty document
    /// for the document as a whole.
    pub selection: DocumentSelection,
    /// The person's request: not blank, at most [`MAXIMUM_ASK_CHARACTERS`].
    pub text: String,
    pub conversation: ViewerConversation,
    /// Optional private agent context; omitted by viewers built before context attachments.
    #[serde(default)]
    pub context: Option<ViewerAskContext>,
}

/// An unsent viewer draft. A reviewed message and any private context commit with its selection.
/// Replaying `draft_id` preserves the person's current words; another original selection or
/// context under that identity is refused. Creating the draft never starts a provider.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ViewerDraftRequest {
    pub draft_id: String,
    pub specification_id: String,
    pub plugin_id: String,
    pub relative_path: String,
    pub expected_revision: String,
    pub selection: DocumentSelection,
    /// A group draft explicitly passes null. Agent drafts always require context.
    #[serde(deserialize_with = "crate::wire::required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<ViewerAskContext>))]
    pub context: Option<ViewerAskContext>,
    /// The confirmed message before the agent's answer-only prefix. Omit for manual refinement.
    #[serde(default)]
    pub reviewed_body: Option<String>,
    /// Keep this discussion visible only to its owner, even if the project is shared later.
    #[serde(default)]
    pub owner_only: bool,
}

impl ViewerDraftRequest {
    /// A reviewed group message uses the ordinary passage anchor with no private context.
    pub(crate) fn context_for_anchor(
        &self,
        anchor: &crate::anchors::SourceAnchor,
    ) -> Result<Option<ViewerRequestContext>, WorkbenchError> {
        self.context
            .as_ref()
            .map(|context| ViewerRequestContext::for_anchor(&self.plugin_id, anchor, context))
            .transpose()
    }

    /// A new draft needs the currently selected viewer and source; an existing draft replays
    /// its original evidence first, independently of later file changes.
    pub(crate) fn require_current_viewer(&self, app: &Workbench) -> Result<(), WorkbenchError> {
        let document = app.read_document(&self.specification_id, &self.relative_path)?;
        require_viewer(
            &document,
            &self.relative_path,
            &self.plugin_id,
            &self.expected_revision,
        )
    }
}

/// What a viewer's request did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ViewerAskReceipt {
    pub conversation_id: String,
    /// The request was the next message of an existing discussion, not a new discussion's first.
    pub continued: bool,
    /// Posted now, or kept in the discussion's follow-up queue until its running turn ends.
    pub submission: FollowUpReceipt,
}

/// The agent's turns of a viewer's discussion, as the viewer shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ViewerAskTurn {
    /// A turn runs or waits in the queue.
    Cooking,
    /// The latest turn completed, or none ran.
    Done,
    /// The latest turn failed or was interrupted.
    Failed,
    /// The person stopped the latest turn.
    Stopped,
}

/// What became of the newest change of a viewer's discussion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ViewerResultState {
    /// It waits for Keep or Discard (Review first).
    Ready,
    /// The agent applied it in place (Apply directly); Undo takes it back.
    Applied,
    /// It was accepted after review.
    Kept,
    Discarded,
    /// It was undone or reverted.
    Undone,
}

/// The change committed by the latest turn of a viewer's discussion.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ViewerAskResult {
    pub proposal_id: String,
    pub state: ViewerResultState,
    /// It changes files other than the viewer's document, so Keep opens its review first.
    pub other_files: bool,
}

/// How the newest change of a viewer's discussion is taken back from the files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ViewerUndo {
    /// Undo of the agent's turn: the change was applied in place ([`ViewerResultState::Applied`]).
    UndoTurn,
    /// A revert of the change kept after review ([`ViewerResultState::Kept`]).
    Revert,
}

/// The decisions a viewer may ask for on the newest change of one of its discussions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ViewerAskDecisions {
    /// Keep: the change waits for review and changes only the viewer's document (a change of
    /// other files is reviewed in the discussion).
    pub keep: bool,
    /// Discard: the change waits for review.
    pub discard: bool,
    /// Undo, and how: the change is in the files; `None` when there is nothing to undo.
    pub undo: Option<ViewerUndo>,
}

impl ViewerAskDecisions {
    fn of(result: Option<&ViewerAskResult>) -> Self {
        let Some(result) = result else {
            return Self::default();
        };
        let ready = result.state == ViewerResultState::Ready;
        Self {
            keep: ready && !result.other_files,
            discard: ready,
            undo: match result.state {
                ViewerResultState::Applied => Some(ViewerUndo::UndoTurn),
                ViewerResultState::Kept => Some(ViewerUndo::Revert),
                ViewerResultState::Ready
                | ViewerResultState::Discarded
                | ViewerResultState::Undone => None,
            },
        }
    }
}

/// One open discussion a viewer started on a document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ViewerAsk {
    pub conversation_id: String,
    pub turn: ViewerAskTurn,
    /// `None` while a request runs or waits, or when its latest discussion turn made no change.
    pub result: Option<ViewerAskResult>,
    /// What the viewer may decide on `result` now.
    pub decisions: ViewerAskDecisions,
}

impl ViewerAskRequest {
    fn validate(&self) -> Result<(), WorkbenchError> {
        crate::conversations::valid_id(&self.submission_id)?;
        if self.text.trim().is_empty() {
            return Err(WorkbenchError::InvalidInput(
                "Write what your agent should do.".into(),
            ));
        }
        if self.text.chars().count() > MAXIMUM_ASK_CHARACTERS {
            return Err(WorkbenchError::Limit(format!(
                "A request has at most {MAXIMUM_ASK_CHARACTERS} characters."
            )));
        }
        if let Some(context) = &self.context {
            context.validate()?;
        }
        Ok(())
    }

    /// What the request is about in `source`, the revision it was checked against. Errors:
    /// `InvalidInput` for a reversed range, or an empty one in a document with text.
    fn asked_place(&self, source: &str) -> Result<AskedPlace, WorkbenchError> {
        let (start, end) = (self.selection.start_utf16, self.selection.end_utf16);
        if start < end {
            Ok(AskedPlace::Passage(Utf16Range::new(start, end)))
        } else if source.is_empty() && start == 0 && end == 0 {
            Ok(AskedPlace::Document)
        } else {
            Err(WorkbenchError::InvalidInput(
                "Select a nonempty passage of the displayed document.".into(),
            ))
        }
    }

    /// The submission's content digest: every field that decides what is posted.
    fn digest(&self) -> String {
        let mut digest = DigestEncoder::new("peer-spec.viewer-ask");
        digest
            .text(&self.specification_id)
            .text(&self.plugin_id)
            .text(&self.relative_path)
            .text(&self.expected_revision)
            .number(self.selection.start_utf16)
            .number(self.selection.end_utf16)
            .text(&self.text)
            .text(match self.conversation {
                ViewerConversation::Continue => "continue",
                ViewerConversation::New => "new",
            });
        // Preserve historical request identities when no optional context was sent.
        match &self.context {
            Some(context) => digest
                .text(&context.label)
                .text(&context.instructions)
                .finish(),
            None => digest.finish(),
        }
    }
}

/// What a viewer's request is about.
#[derive(Clone, Copy, Debug)]
enum AskedPlace {
    /// A nonempty passage: a new discussion is anchored on it.
    Passage(Utf16Range),
    /// The whole document, which is empty: a new discussion is a specification discussion that
    /// retains the document as private agent context.
    Document,
}

impl Workbench {
    /// Starts an unsent draft without invoking a provider. Manual refinement retains the
    /// original viewer context. A reviewed message cannot replace existing inline work.
    /// Replaying the same request returns the current draft without overwriting typed words.
    pub fn start_viewer_draft(
        &self,
        mut request: ViewerDraftRequest,
    ) -> Result<crate::conversations::Draft, WorkbenchError> {
        crate::conversations::valid_id(&request.draft_id)?;
        if let Some(body) = &mut request.reviewed_body {
            if body.trim().is_empty() || body.contains('\0') {
                return Err(WorkbenchError::InvalidInput(
                    "Review a nonempty message.".into(),
                ));
            }
            if body.len() > 16 * 1024 {
                return Err(WorkbenchError::Limit(
                    "A reviewed draft allows 16 KiB of text.".into(),
                ));
            }
            if request.owner_only != request.context.is_some() {
                return Err(WorkbenchError::InvalidInput(
                    "Private questions require agent context. Group messages cannot include it."
                        .into(),
                ));
            }
            if request.owner_only {
                body.insert_str(0, "/ask ");
            }
        } else if request.owner_only {
            return Err(WorkbenchError::InvalidInput(
                "A private question needs a reviewed message.".into(),
            ));
        } else if request.context.is_none() {
            return Err(WorkbenchError::InvalidInput(
                "A viewer refinement needs agent context.".into(),
            ));
        }
        if let Some(context) = &request.context {
            context.validate()?;
        }
        self.start_viewer_inline_draft(&request)
    }

    /// Sends a viewer's request to your own agent (see the module documentation): checks that the
    /// extension `plugin_id` still draws the document at `expected_revision`, then posts the text
    /// as the next message of the viewer's ongoing discussion (`Continue`, when one is open) or as
    /// the first message of a new discussion anchored on the passage (on an empty document, a
    /// specification discussion whose private context names the document), and acts on it like
    /// [`Self::submit_and_act`]. Idempotent by `submission_id`: the same request returns the
    /// stored receipt, even after the document changed. The draft it posts has the submission's
    /// id; a refused request discards that draft, so a retry with the same id starts afresh.
    ///
    /// Errors: `InvalidInput`/`Limit` for blank or overlong text, an empty passage of a document
    /// with text, a non-UUID id or a viewer with private state (which requires composer review);
    /// `Conflict` when another extension (or none) draws the document now or its
    /// revision changed, or when another request changed the viewer's ongoing discussion while
    /// this one was prepared; those of [`Self::start_inline_discussion_draft`],
    /// [`Self::start_reply_draft`], source capture and [`Self::submit_and_act`]
    /// (for example no agent configured). A running turn keeps a continued request as a follow-up.
    pub fn ask_from_viewer(
        &self,
        request: ViewerAskRequest,
        cancellation: &Cancellation,
    ) -> Result<ViewerAskReceipt, WorkbenchError> {
        self.ask_from_viewer_with_snapshot(request, None, cancellation)
    }

    /// Sends the same request with a host-captured, private image of its viewer. The first
    /// successful submission owns its snapshot; replay never replaces it with later pixels.
    /// Capture failure is retained explicitly and does not discard the person's request.
    pub fn ask_from_viewer_with_snapshot(
        &self,
        request: ViewerAskRequest,
        snapshot: Option<crate::CaptureResult>,
        cancellation: &Cancellation,
    ) -> Result<ViewerAskReceipt, WorkbenchError> {
        request.validate()?;
        let digest = request.digest();
        if let Some(submission) = self.submission_replay(&request.submission_id, &digest)? {
            return self.viewer_receipt(FollowUpReceipt::Submitted {
                receipt: submission,
            });
        }
        if let Some(receipt) = self.queued_follow_up_replay(&request.submission_id, &digest)? {
            return self.viewer_receipt(receipt);
        }
        let document = self.read_document_with_cancellation(
            &request.specification_id,
            &request.relative_path,
            cancellation,
        )?;
        require_viewer(
            &document,
            &request.relative_path,
            &request.plugin_id,
            &request.expected_revision,
        )?;
        if document
            .viewer
            .as_ref()
            .is_some_and(|viewer| viewer.private_state)
        {
            return Err(WorkbenchError::InvalidInput(
                "Open a draft to review the request before sending it from this viewer.".into(),
            ));
        }
        let place = request.asked_place(&document.source)?;
        if snapshot.is_some()
            && !document
                .viewer
                .as_ref()
                .is_some_and(|viewer| viewer.request_snapshots)
        {
            return Err(WorkbenchError::InvalidInput(
                "This viewer has not opted in to request snapshots.".into(),
            ));
        }
        let snapshot = snapshot
            .map(|result| super::snapshots::retain(&self.core, result))
            .transpose()?;
        let posted = self.post_viewer_ask(&request, place, &digest, snapshot, cancellation);
        if posted.is_err()
            && self
                .submission_replay(&request.submission_id, &digest)?
                .is_none()
            && self
                .queued_follow_up_replay(&request.submission_id, &digest)?
                .is_none()
        {
            self.discard_unposted_draft(&request.submission_id)?;
        }
        let posted = posted?;
        if matches!(posted, FollowUpReceipt::Queued { .. }) {
            // Only the queue owns these words now; no composer ever used this temporary draft.
            self.discard_unposted_draft(&request.submission_id)?;
        }
        self.viewer_receipt(posted)
    }

    /// The body of [`Self::ask_from_viewer`] after its checks: prepares the draft (a reply in the
    /// ongoing discussion, or a new discussion anchored on `place` or referencing the document),
    /// then posts and acts on it. A refusal may leave the prepared draft for the caller to discard.
    fn post_viewer_ask(
        &self,
        request: &ViewerAskRequest,
        place: AskedPlace,
        digest: &str,
        snapshot: Option<super::snapshots::ViewerSnapshot>,
        cancellation: &Cancellation,
    ) -> Result<FollowUpReceipt, WorkbenchError> {
        let ongoing = match request.conversation {
            ViewerConversation::Continue => {
                let reads = self.core.reads()?;
                ongoing_discussion(
                    &reads,
                    &request.specification_id,
                    &request.relative_path,
                    &request.plugin_id,
                )?
            }
            ViewerConversation::New => None,
        };
        let draft_id = &request.submission_id;
        let selection = match place {
            AskedPlace::Passage(selection) => {
                let snapshot = self.source_snapshot_with_cancellation(
                    &request.specification_id,
                    &request.relative_path,
                    cancellation,
                )?;
                snapshot
                    .require_revision(&request.expected_revision)
                    .map_err(crate::anchor_error)?;
                let anchor = crate::anchors::SourceAnchor::capture_utf16(
                    &snapshot,
                    selection,
                    AnchorKind::from(request.selection.kind),
                )
                .map_err(crate::anchor_error)?;
                ask_context::ViewerSourceSelection::Passage {
                    quote: anchor.selected_source().to_owned(),
                    before: anchor.context().before().to_owned(),
                    after: anchor.context().after().to_owned(),
                }
            }
            AskedPlace::Document => ask_context::ViewerSourceSelection::Document,
        };
        let mut context = ViewerRequestContext::new(
            &request.plugin_id,
            &request.relative_path,
            &request.expected_revision,
            selection,
            request.context.as_ref(),
        )?;
        context.snapshot = snapshot;
        let draft = match &ongoing {
            Some(conversation_id) => {
                let draft = self.start_reply_draft(conversation_id, draft_id)?;
                self.save_draft(draft_id, draft.revision, &draft.title, request.text.trim())?
            }
            None => {
                let (draft, body) = match place {
                    AskedPlace::Passage(selection) => (
                        self.prepare_inline_draft(
                            &request.specification_id,
                            draft_id,
                            &request.relative_path,
                            &request.expected_revision,
                            selection,
                            AnchorKind::from(request.selection.kind),
                        )?,
                        request.text.trim().to_owned(),
                    ),
                    AskedPlace::Document => (
                        self.prepare_viewer_chat_draft(
                            &DiscussionOwner::specification(&request.specification_id),
                            draft_id,
                            &context,
                        )?,
                        request.text.trim().to_owned(),
                    ),
                };
                let mut preferences = draft.composer_preferences.clone();
                preferences.to = ComposerRecipient::OwnAgent;
                self.save_composer_preferences(draft_id, preferences)?;
                self.save_draft(draft_id, draft.revision, &draft.title, &body)?
            }
        };
        {
            let state = self.writer()?;
            let transaction = state.store.connection.unchecked_transaction()?;
            let current = crate::conversations::required_draft(&transaction, &draft.id)?;
            if current.revision != draft.revision {
                return Err(WorkbenchError::Conflict(
                    "The viewer request changed before its context was attached. Ask again.".into(),
                ));
            }
            ask_context::replace(
                &transaction,
                crate::attachments::Holder::Draft {
                    draft_id: &draft.id,
                    revision: draft.revision,
                },
                &[context],
            )?;
            transaction.commit()?;
        }
        let submission = SubmitRequest {
            draft_id: draft.id,
            draft_revision: draft.revision,
            submission_id: request.submission_id.clone(),
            content_digest: digest.to_owned(),
            to: ComposerRecipient::OwnAgent,
            answer_only: false,
            choice: None,
            refinement_id: None,
        };
        let continues = request.conversation == ViewerConversation::Continue;
        let check_ongoing = |transaction: &Connection, conversation_id: &str| {
            // Another request may have started or closed the viewer's discussion since it was read.
            if continues
                && ongoing_discussion(
                    transaction,
                    &request.specification_id,
                    &request.relative_path,
                    &request.plugin_id,
                )?
                .is_some_and(|current| current != conversation_id)
            {
                return Err(WorkbenchError::Conflict(
                    "Another request changed this viewer's discussion. Ask again.".into(),
                ));
            }
            Ok(())
        };
        if let Some(conversation_id) = &ongoing {
            return self.queue_follow_up_checked(
                FollowUpRequest {
                    draft_id: submission.draft_id,
                    draft_revision: submission.draft_revision,
                    submission_id: submission.submission_id,
                    content_digest: submission.content_digest,
                    answer_only: submission.answer_only,
                    choice: submission.choice,
                    steer: false,
                },
                &mut |transaction| check_ongoing(transaction, conversation_id),
            );
        }
        self.submit_posting(submission, &mut |transaction, posted: &Submission| {
            check_ongoing(transaction, &posted.conversation_id)?;
            transaction.execute(
                    "INSERT INTO viewer_discussions(conversation_id,specification_id,relative_path,plugin_id)
                     VALUES(?1,?2,?3,?4)",
                    params![
                        posted.conversation_id,
                        request.specification_id,
                        request.relative_path,
                        request.plugin_id
                    ],
            )?;
            Ok(())
        })
        .map(|receipt| FollowUpReceipt::Submitted { receipt })
    }

    /// The open discussions the viewer of extension `plugin_id` started on `relative_path`,
    /// newest first (at most eight), each with its latest discussion turn and that turn's
    /// committed change, if any. A running or queued request exposes no earlier change.
    /// Answer-only asks beside a turn do not replace its result. Reads only.
    pub fn viewer_asks(
        &self,
        specification_id: &str,
        relative_path: &str,
        plugin_id: &str,
    ) -> Result<Vec<ViewerAsk>, WorkbenchError> {
        let reads = self.core.reads()?;
        let mut query = reads.prepare(&format!(
            "SELECT v.conversation_id, ({cooking} OR EXISTS(
                    SELECT 1 FROM discussion_follow_ups f WHERE f.conversation_id=c.id
                    AND f.hold_reason IS NULL)),
                    json_extract(latest_run.snapshot,'$.status'), p.id
             FROM viewer_discussions v JOIN conversations c ON c.id=v.conversation_id
             LEFT JOIN agent_runs latest_run ON latest_run.id=(
                 SELECT r.id FROM agent_runs r WHERE r.conversation_id=c.id AND {discussion_turn}
                 ORDER BY r.ordinal DESC LIMIT 1)
             LEFT JOIN agent_result_receipts result ON result.run_id=latest_run.id
             LEFT JOIN proposals p ON p.id=result.proposal_id AND p.origin<>'revert'
             WHERE {OPEN_VIEWER_DISCUSSION}
             ORDER BY v.ordinal DESC LIMIT {LISTED_ASKS}",
            cooking = *crate::design::results::COOKING,
            discussion_turn = crate::agent::DISCUSSION_TURN,
        ))?;
        let rows = query
            .query_map(params![specification_id, relative_path, plugin_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, bool>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(|(conversation_id, cooking, status, proposal)| {
                let turn = if cooking {
                    ViewerAskTurn::Cooking
                } else {
                    match status.as_deref() {
                        Some("Stopped") => ViewerAskTurn::Stopped,
                        Some("Failed" | "Interrupted") => ViewerAskTurn::Failed,
                        _ => ViewerAskTurn::Done,
                    }
                };
                let result = proposal
                    .filter(|_| !cooking)
                    .map(|proposal_id| {
                        let (summary, entries) =
                            crate::review::proposal_record(&reads, &proposal_id)?;
                        let state = match (summary.status, summary.reverted_by.is_some()) {
                            (ProposalStatus::Pending | ProposalStatus::Conflicted, _) => {
                                ViewerResultState::Ready
                            }
                            (ProposalStatus::Rejected, _) => ViewerResultState::Discarded,
                            (ProposalStatus::Accepted, true) => ViewerResultState::Undone,
                            (ProposalStatus::Accepted, false) if summary.applied_in_place => {
                                ViewerResultState::Applied
                            }
                            (ProposalStatus::Accepted, false) => ViewerResultState::Kept,
                        };
                        Ok::<_, WorkbenchError>(ViewerAskResult {
                            proposal_id,
                            state,
                            other_files: entries
                                .iter()
                                .any(|entry| entry.relative_path != relative_path),
                        })
                    })
                    .transpose()?;
                Ok(ViewerAsk {
                    conversation_id,
                    turn,
                    decisions: ViewerAskDecisions::of(result.as_ref()),
                    result,
                })
            })
            .collect()
    }

    /// The receipt of a viewer's request from its submission's receipt.
    fn viewer_receipt(
        &self,
        submission: FollowUpReceipt,
    ) -> Result<ViewerAskReceipt, WorkbenchError> {
        let receipt = match &submission {
            FollowUpReceipt::Queued {
                conversation_id, ..
            } => {
                return Ok(ViewerAskReceipt {
                    conversation_id: conversation_id.clone(),
                    continued: true,
                    submission,
                });
            }
            FollowUpReceipt::Submitted { receipt } => receipt,
        };
        let reads = self.core.reads()?;
        let continued: bool = reads.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages earlier WHERE earlier.conversation_id=?1
                AND earlier.ordinal<(SELECT m.ordinal FROM messages m WHERE m.id=?2))",
            params![receipt.conversation_id, receipt.message_id],
            |row| row.get(0),
        )?;
        Ok(ViewerAskReceipt {
            conversation_id: receipt.conversation_id.clone(),
            continued,
            submission,
        })
    }
}

/// Viewer ownership and revision validation shared by background requests and unsent drafts.
fn require_viewer(
    document: &crate::domain::DocumentSnapshot,
    path: &str,
    plugin_id: &str,
    revision: &str,
) -> Result<(), WorkbenchError> {
    if document
        .viewer
        .as_ref()
        .is_none_or(|viewer| viewer.plugin_id != plugin_id)
    {
        return Err(WorkbenchError::Conflict(format!(
            "{path} is no longer shown by the extension {plugin_id}."
        )));
    }
    if document.revision != revision {
        return Err(WorkbenchError::Conflict(
            "The document changed. Select the element again in the current model.".into(),
        ));
    }
    Ok(())
}

/// The SQL condition on `v` (a `viewer_discussions` row) and `c` (its discussion) for an open
/// discussion of document `?2` of specification `?1` that extension `?3`'s viewer started.
const OPEN_VIEWER_DISCUSSION: &str =
    "v.specification_id=?1 AND v.relative_path=?2 AND v.plugin_id=?3 AND c.resolved=0";

/// Forgets that a viewer started discussion `conversation_id`, inside the discussion's deletion
/// transaction (`conversations::deletion`).
pub(crate) fn forget_discussion(
    transaction: &Connection,
    conversation_id: &str,
) -> Result<(), WorkbenchError> {
    transaction.execute(
        "DELETE FROM viewer_discussions WHERE conversation_id=?1",
        [conversation_id],
    )?;
    Ok(())
}

/// The viewer's ongoing discussion of the document: the newest open one it started.
fn ongoing_discussion(
    connection: &Connection,
    specification_id: &str,
    relative_path: &str,
    plugin_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(connection
        .query_row(
            &format!(
                "SELECT v.conversation_id FROM viewer_discussions v
                 JOIN conversations c ON c.id=v.conversation_id
                 WHERE {OPEN_VIEWER_DISCUSSION} ORDER BY v.ordinal DESC LIMIT 1"
            ),
            params![specification_id, relative_path, plugin_id],
            |row| row.get(0),
        )
        .optional()?)
}

#[cfg(test)]
#[path = "asks_tests.rs"]
mod tests;
