//! One idempotent command posts a draft and acts on it: post only, ask or request edits
//! (REQ-054.1, 054.6, 054.7; R-07, REV-24; design §5.2). Steering a running turn is a follow-up
//! (`queue_follow_up` with `steer`, SPEC-016 DD-13a), never a posted message.
//!
//! Identity: the interface chooses a `submission_id` (a UUID) and a `content_digest` of what it
//! submits (opaque to the core, at most 128 printable ASCII characters). The submission identity
//! is also the identity of what the submission starts: the run of a new turn or the queued editing
//! job (`run_id == job_id == submission_id`, the queue's admission key).
//!
//! - The same identity and digest return the stored [`SubmitReceipt`]; nothing is posted twice.
//! - The same identity with another digest (or another draft) fails with
//!   [`WorkbenchError::InvalidInput`] (SCN-205).
//! - A new identity for a draft revision that is no longer the draft's head fails with
//!   [`WorkbenchError::Conflict`], so the interface posts the current text (R-07, SCN-164).
//! - An `Agent` submission follows the specification's effective editing mode: Parallel sessions
//!   start a turn; Sequential sessions and Single worker admit into the durable queue
//!   ([`SubmitAction::Queued`], or [`SubmitAction::ReplacedQueued`] when it replaces the chat's
//!   waiting job at the same position, SCN-245). While a mode change is pending, a submission that
//!   needs new editing admission fails with [`WorkbenchError::ModeChangePending`] and the draft is
//!   kept (SCN-249). A specification's personal Ask or edit also waits when provider capacity is full.
//!
//! The receipt, the posted message, the draft clearing and the run or job identity are
//! written in one transaction; every refusal rolls all of them back. After
//! [`WorkbenchError::OutcomeUnknown`] the interface calls [`Workbench::submission_receipt`] before
//! submitting again; `None` means nothing was posted.
use super::companion::Companion;
use super::{
    Admitted, AgentActionIntent, AgentChoice, CapturedRequest, PendingStart, TurnPreparation,
    capture, persistence,
    scheduling::{Enqueued, QueuedRequest},
};
use crate::conversations::{AddressedAction, ComposerRecipient};
use crate::{Workbench, WorkbenchError, WriterSection, wire::required_option};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

pub(crate) const SCHEMA: &str = "
CREATE TABLE submission_receipts (
    submission_id TEXT PRIMARY KEY,
    content_digest TEXT NOT NULL,
    message_id TEXT NOT NULL UNIQUE REFERENCES messages(id),
    receipt TEXT NOT NULL
);
-- Receipts are kept as long as their message: removing a discussion's messages removes them.
CREATE TRIGGER submission_receipt_message_deleted BEFORE DELETE ON messages BEGIN
    DELETE FROM submission_receipts WHERE message_id=OLD.id;
END;";

/// One submission of a saved draft revision; see the module documentation. The message goes to
/// `to` (the composer's To) and the core derives what it does: Chat posts only; your own agent
/// takes an Answer turn when `answer_only` or where the discussion offers no edits
/// (`agent_mode_unavailable`), else a Request edit turn under the specification's editing mode;
/// another person's agent gets a post marked as a request for it (SPEC-018 REQ-115.2), with
/// the same action, and nothing runs on this device.
///
/// On the interface wire every field is required and unknown fields are refused; `null` is how an
/// interface says none (see `crate::wire`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SubmitRequest {
    pub draft_id: String,
    pub draft_revision: i64,
    pub submission_id: String,
    pub content_digest: String,
    pub to: ComposerRecipient,
    /// `/ask`: the message asks for an answer, never a change (SPEC-020 D2).
    pub answer_only: bool,
    /// The provider choice of a started or queued turn; refused unless `to` is your own agent.
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<AgentChoice>))]
    pub choice: Option<AgentChoice>,
    /// The proposal an editing request refines; refused for any other submission.
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub refinement_id: Option<String>,
}

/// Why a follow-up sent now started a turn other than the one it asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum TurnStartReason {
    /// The turn it was to steer had ended, so it started the next one.
    SteeringTargetEnded,
}

/// What a committed submission (or a follow-up sent now) did besides posting. Run, job and
/// steering identities equal the submission identity, except `Steered::run_id`, which is the
/// steered run (the steering request is identified by the submission identity). Only a follow-up
/// steers, or starts the next turn for one that ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SubmitAction {
    None,
    TurnStarted {
        run_id: String,
    },
    Steered {
        run_id: String,
    },
    StartedNewTurn {
        run_id: String,
        reason: TurnStartReason,
    },
    /// Admitted into the durable queue; `position` is one-based among the specification's
    /// waiting jobs at admission.
    Queued {
        job_id: String,
        position: i64,
    },
    /// Replaced the chat's waiting job at the same queue position.
    ReplacedQueued {
        job_id: String,
        position: i64,
    },
}

/// The durable outcome of one submission, returned again for an identical retry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SubmitReceipt {
    pub submission_id: String,
    pub draft_id: String,
    pub draft_revision: i64,
    pub conversation_id: String,
    pub message_id: String,
    pub action: SubmitAction,
}

/// The durable outcome of sending a suggested reply (SPEC-026 D15), returned again for the same
/// reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SuggestedReplyReceipt {
    pub conversation_id: String,
    /// The person's message that carries the reply.
    pub message_id: String,
    pub action: SubmitAction,
}

impl SubmitRequest {
    pub(super) fn validate(&self) -> Result<(), WorkbenchError> {
        crate::conversations::valid_id(&self.draft_id)?;
        self.action().validate()
    }

    /// Whether your own agent acts on the message: only your agent runs on this device.
    pub(super) fn runs_agent(&self) -> bool {
        self.to == ComposerRecipient::OwnAgent
    }

    fn action(&self) -> SubmissionAction<'_> {
        SubmissionAction {
            submission_id: &self.submission_id,
            content_digest: &self.content_digest,
            to: &self.to,
            answer_only: self.answer_only,
            choice: self.choice.as_ref(),
            refinement_id: self.refinement_id.as_deref(),
        }
    }
}

/// The identity of a submission and what it asks of its recipient, without its draft: the part
/// of [`SubmitRequest`] that a submission building its draft inside the transaction
/// ([`Workbench::submit_built`]) shares with it.
#[derive(Clone, Copy)]
pub(crate) struct SubmissionAction<'a> {
    pub submission_id: &'a str,
    pub content_digest: &'a str,
    pub to: &'a ComposerRecipient,
    pub answer_only: bool,
    pub choice: Option<&'a AgentChoice>,
    pub refinement_id: Option<&'a str>,
}

impl SubmissionAction<'_> {
    /// The identity and action rules every submission follows (module documentation).
    pub(crate) fn validate(&self) -> Result<(), WorkbenchError> {
        crate::conversations::valid_id(self.submission_id)?;
        if self.content_digest.is_empty()
            || self.content_digest.len() > 128
            || !self
                .content_digest
                .bytes()
                .all(|byte| byte.is_ascii_graphic())
        {
            return Err(WorkbenchError::InvalidInput(
                "A submission needs a content digest of 1–128 printable ASCII characters.".into(),
            ));
        }
        let runs_agent = *self.to == ComposerRecipient::OwnAgent;
        if let Some(refinement) = self.refinement_id {
            crate::conversations::valid_id(refinement)?;
            if !runs_agent || self.answer_only {
                return Err(WorkbenchError::InvalidInput(
                    "Only an editing request can refine a proposal.".into(),
                ));
            }
        }
        if !runs_agent && self.choice.is_some() {
            return Err(WorkbenchError::InvalidInput(
                "A post without an agent action takes no provider choice.".into(),
            ));
        }
        Ok(())
    }
}

/// The draft of a submission that is made inside the submission's writer transaction rather than
/// saved beforehand (a design request takes or materialises its inline draft, design §8), and
/// what it records with the posted message before the recipient acts.
pub(crate) trait BuiltDraft {
    /// Makes the draft revision to post, inside the open transaction of the writer section
    /// `state`, after the identity was found unused; returns the draft and its revision.
    fn build(
        &mut self,
        state: &WriterSection<'_>,
        transaction: &Connection,
    ) -> Result<(String, i64), WorkbenchError>;

    /// Records what belongs to the posted message, inside the same transaction, before the
    /// recipient acts (an admitted turn freezes its context from these rows).
    fn posted(
        &mut self,
        transaction: &Connection,
        posted: &crate::conversations::Submission,
    ) -> Result<(), WorkbenchError>;
}

/// What must happen after the commit.
pub(super) enum Effect {
    None,
    Started(Box<PendingStart>),
    Queued(Box<Enqueued>),
    Steered(String),
}

/// An owner-controlled admission permit held through a submission transaction's commit.
///
/// The phone-access boundary supplies the concrete permit. The submission layer only needs its
/// ownership and drop semantics, so the permit can be released before publication and execution.
pub(crate) trait SubmissionAdmissionGuard {}

/// Acquires an owner-controlled permit immediately before a submission transaction commits.
pub(crate) trait SubmissionAdmission {
    fn acquire(&self) -> Result<Box<dyn SubmissionAdmissionGuard + '_>, WorkbenchError>;
}

fn require_phone_commands_off(
    state: &WriterSection<'_>,
    transaction: &Connection,
    draft_id: &str,
) -> Result<(), WorkbenchError> {
    let draft = match state.transient_drafts.get(draft_id) {
        Some(transient) => transient.draft.clone(),
        None => crate::conversations::required_draft(transaction, draft_id)?,
    };
    let commands_allowed = match draft.conversation_id.as_deref() {
        Some(conversation_id) => {
            crate::conversations::preferences::for_conversation(transaction, conversation_id)?
                .commands_allowed
        }
        None => draft.composer_preferences.commands_allowed,
    };
    if commands_allowed {
        return Err(WorkbenchError::Conflict(
            "Turn off command auto-approval on the computer before sending from a phone.".into(),
        ));
    }
    Ok(())
}

/// A turn admitted or queued inside the submission's transaction.
pub(super) enum Acted {
    Started(Box<PendingStart>),
    Queued(Box<Enqueued>),
}

impl Workbench {
    /// Posts a saved draft revision and acts on it in one idempotent command; see the module
    /// documentation for identities, refusals and receipts. Runs on the mutation lane: provider
    /// work starts on the run's own worker after the commit.
    pub fn submit_and_act(&self, request: SubmitRequest) -> Result<SubmitReceipt, WorkbenchError> {
        self.submit_posting(request, &mut |_, _| Ok(()))
    }

    /// Posts a specification discussion's first draft as a **Design a screen** request (SPEC-024
    /// REQ-187.1): [`Self::submit_and_act`] for your own agent with an editing request, which also
    /// records, with the message and before the turn is admitted, that the turn is to receive the
    /// design guide (`peerspec_design_guide`, REQ-187.2). The new `.html` arrives as an added
    /// file of an ordinary proposal. Idempotent like `submit_and_act`. With `canvas` (Add ▸ New
    /// screen… on a canvas, REQ-237.2) the request names the canvas and the node the screen goes
    /// beside, and the turn receives the canvas map and format, so the proposal adds the screen's
    /// node to the canvas too.
    ///
    /// Errors: `InvalidInput` unless the message goes to your own agent as an editing request,
    /// when the draft does not start a discussion of a specification, or for a canvas target that
    /// is not a `.canvas` path; those of [`Self::submit_and_act`].
    pub fn submit_design_screen(
        &self,
        request: SubmitRequest,
        canvas: Option<crate::design::requests::ScreenOnCanvas>,
    ) -> Result<SubmitReceipt, WorkbenchError> {
        if !request.runs_agent() || request.answer_only || request.refinement_id.is_some() {
            return Err(WorkbenchError::InvalidInput(
                "A screen is requested from your own agent with an editing request.".into(),
            ));
        }
        self.submit_posting(request, &mut |transaction, posted| {
            crate::design::requests::record_screen_request(transaction, posted, canvas.as_ref())
        })
    }

    /// The body of [`Self::submit_and_act`]; `posted_hook` records what belongs to the posted
    /// message inside the submission's transaction.
    pub(crate) fn submit_posting(
        &self,
        request: SubmitRequest,
        posted_hook: &mut dyn FnMut(
            &Connection,
            &crate::conversations::Submission,
        ) -> Result<(), WorkbenchError>,
    ) -> Result<SubmitReceipt, WorkbenchError> {
        request.validate()?;
        let replayed = {
            let reads = self.core.reads()?;
            stored_receipt(&reads, &request)?
        };
        if let Some(receipt) = replayed {
            return Ok(receipt);
        }
        let _in_flight = self.agents.begin_submission(&request.submission_id);
        // The agent the person addressed, whatever becomes of it while this is prepared.
        let addressee = match &request.to {
            ComposerRecipient::SecondAgent => {
                let draft =
                    crate::conversations::required_draft(&*self.core.reads()?, &request.draft_id)?;
                draft
                    .conversation_id
                    .map_or(Ok(None), |id| self.addressee(&id))?
            }
            _ => None,
        };
        self.before_automatic_runs(|| self.submit_once(&request, addressee.as_ref(), posted_hook))
    }

    fn submit_once(
        &self,
        request: &SubmitRequest,
        addressee: Option<&Companion>,
        posted_hook: &mut dyn FnMut(
            &Connection,
            &crate::conversations::Submission,
        ) -> Result<(), WorkbenchError>,
    ) -> Result<SubmitReceipt, WorkbenchError> {
        // Project turns run from the repository root; their admission selects creation authority.
        let (owner, conversation_id) = {
            let reads = self.core.reads()?;
            let draft = crate::conversations::required_draft(&reads, &request.draft_id)?;
            (draft.owner()?, draft.conversation_id)
        };
        if let Some(conversation_id) = &conversation_id
            && request.runs_agent()
        {
            self.await_ended_turns(conversation_id)?;
        }
        // Preparation (repository walk, templates, settings, cached discovery) runs without the
        // writer.
        let turn = match &request.to {
            ComposerRecipient::OwnAgent => Some(TurnPreparation::prepare(
                &self.core,
                capture::AdmissionContext::prepare_for_owner(&self.core, &owner),
                request.choice.clone(),
            )),
            _ => addressee.map(|companion| self.prepare_reply(&owner, companion)),
        };
        self.commit_submission(request, turn, posted_hook)
    }

    /// Sends suggested reply `index` of the agent answer `message_id` (SPEC-026 D15): in one
    /// transaction checks that the answer is still the discussion's latest message, written by
    /// the local person's own agent, and offers that reply, then posts its text as the person's
    /// message to their own agent and acts on it as [`Self::submit_and_act`] would (the same
    /// queueing rules, an answer only where the discussion offers no edits) with the choice the
    /// discussion's composer would send: its saved model and reasoning level, else the Settings
    /// defaults. Idempotent by `(message_id, index)`: sending the same reply again returns the
    /// stored receipt.
    ///
    /// Errors: `Conflict` when the reply is no longer offered (someone wrote since, or the index
    /// names none), so the interface re-reads; those of [`Self::submit_and_act`].
    pub fn send_suggested_reply(
        &self,
        conversation_id: &str,
        message_id: &str,
        index: u32,
    ) -> Result<SuggestedReplyReceipt, WorkbenchError> {
        crate::conversations::valid_id(conversation_id)?;
        crate::conversations::valid_id(message_id)?;
        self.send_offered_reply(
            conversation_id,
            message_id,
            &offer_identity("suggested-reply", message_id, Some(index)),
            SUGGESTED_REPLY_DIGEST,
            |connection| {
                let text = crate::conversations::offered_reply(
                    connection,
                    conversation_id,
                    message_id,
                    index as usize,
                )?
                .ok_or_else(|| {
                    WorkbenchError::Conflict(
                        "This suggested reply is no longer offered: the discussion changed.".into(),
                    )
                })?;
                Ok((text, None))
            },
        )
    }

    /// Sends the person's choice of the options `chosen` (0-based) of the options block in agent
    /// answer `message_id` (SPEC-034 D10) as their message to their own agent, worded by
    /// [`crate::options_block::OptionsBlock::choose`] ("Option 2 — Outline"), and acts on it as
    /// [`Self::send_suggested_reply`] does. The answer must still be the discussion's latest
    /// message, written by the local person's own agent, and its first options block must be a
    /// valid cards block. The choice is recorded with the receipt, so the transcript shows it on
    /// the cards. Idempotent by the answer: one choice per options block; choosing again returns
    /// the stored receipt of the first choice.
    ///
    /// Errors: `Conflict` when the answer is no longer the latest message (someone wrote since);
    /// `InvalidInput` when it offers no options or the choice does not fit them; those of
    /// [`Self::submit_and_act`].
    pub fn send_option_choice(
        &self,
        conversation_id: &str,
        message_id: &str,
        chosen: &[u32],
    ) -> Result<SuggestedReplyReceipt, WorkbenchError> {
        crate::conversations::valid_id(conversation_id)?;
        crate::conversations::valid_id(message_id)?;
        self.send_offered_reply(
            conversation_id,
            message_id,
            &offer_identity("option-choice", message_id, None),
            OPTION_CHOICE_DIGEST,
            |connection| {
                let body = crate::conversations::latest_own_answer(
                    connection,
                    conversation_id,
                    message_id,
                )?
                .ok_or_else(|| {
                    WorkbenchError::Conflict(
                        "These options can no longer be chosen: the discussion changed.".into(),
                    )
                })?;
                let block = match crate::options_block::first_in(&body) {
                    Some(Ok(block)) => block,
                    Some(Err(error)) => {
                        return Err(WorkbenchError::InvalidInput(format!(
                            "This answer's options are not shown: {error}."
                        )));
                    }
                    None => {
                        return Err(WorkbenchError::InvalidInput(
                            "This answer offers no options.".into(),
                        ));
                    }
                };
                let choice = block.choose(chosen)?;
                Ok((choice.text, Some(choice.chosen)))
            },
        )
    }

    /// Posts what agent answer `message_id` offers as the person's message to their own agent and
    /// acts on it (a suggested reply or a choice of options), idempotent by `submission_id`
    /// under `digest`. In one transaction, `offered` reads the text the answer still offers (and,
    /// for a choice, the options chosen) or refuses; the message is posted and acted on as
    /// [`Self::submit_and_act`] would (the same queueing rules, an answer only where the
    /// discussion offers no edits) with the choice the discussion's composer would send (its
    /// saved model and reasoning level, else the Settings defaults), and the receipt is stored.
    fn send_offered_reply(
        &self,
        conversation_id: &str,
        message_id: &str,
        submission_id: &str,
        digest: &str,
        offered: impl Fn(&Connection) -> Result<(String, Option<Vec<u32>>), WorkbenchError>,
    ) -> Result<SuggestedReplyReceipt, WorkbenchError> {
        if let Some(receipt) = stored_reply_receipt(&*self.core.reads()?, submission_id, digest)? {
            return Ok(receipt);
        }
        let _in_flight = self.agents.begin_submission(submission_id);
        self.before_automatic_runs(|| {
            self.send_offered_reply_once(
                conversation_id,
                message_id,
                submission_id,
                digest,
                &offered,
            )
        })
    }

    fn send_offered_reply_once(
        &self,
        conversation_id: &str,
        message_id: &str,
        submission_id: &str,
        digest: &str,
        offered: impl Fn(&Connection) -> Result<(String, Option<Vec<u32>>), WorkbenchError>,
    ) -> Result<SuggestedReplyReceipt, WorkbenchError> {
        let (owner, choice) = {
            let reads = self.core.reads()?;
            (
                crate::conversations::required_conversation(&reads, conversation_id)?.owner()?,
                super::requests::discussion_choice(&reads, conversation_id)?,
            )
        };
        let turn = TurnPreparation::prepare(
            &self.core,
            capture::AdmissionContext::prepare_for_owner(&self.core, &owner),
            choice,
        );
        let state = self.writer()?;
        persistence::recover_published(&state)?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if let Some(receipt) = stored_reply_receipt(&transaction, submission_id, digest)? {
            return Ok(receipt);
        }
        let (text, chosen) = offered(&transaction)?;
        let posted = uuid::Uuid::new_v4().to_string();
        crate::conversations::post_question_answer(&transaction, conversation_id, &posted, &text)?;
        let conversation =
            crate::conversations::required_conversation(&transaction, conversation_id)?;
        let intent = if crate::conversations::agent_mode_unavailable(
            &transaction,
            conversation.specification_id.as_deref(),
            conversation.visibility,
        )?
        .is_some()
        {
            AgentActionIntent::Answer
        } else {
            AgentActionIntent::RequestEdit
        };
        let (action, effect) = started_or_queued(
            self.act(
                &state,
                &transaction,
                submission_id,
                (conversation_id, &posted, conversation.message_version),
                intent,
                None,
                Some(turn),
            )?,
            None,
        );
        let receipt = SuggestedReplyReceipt {
            conversation_id: conversation_id.to_owned(),
            message_id: posted.clone(),
            action,
        };
        let stored = match chosen {
            Some(chosen) => serde_json::to_string(&StoredOptionChoice {
                receipt: receipt.clone(),
                options_message_id: message_id.to_owned(),
                chosen,
            })?,
            None => serde_json::to_string(&receipt)?,
        };
        transaction.execute(
            "INSERT INTO submission_receipts(submission_id,content_digest,message_id,receipt) VALUES(?1,?2,?3,?4)",
            params![submission_id, digest, posted, stored],
        )?;
        transaction.commit()?;
        crate::conversations::publish_changed(&state, conversation_id)?;
        self.apply_effect(state, effect)?;
        Ok(receipt)
    }

    /// The stored receipt of `submission_id`, read after any submission that holds the writer
    /// has finished. `None` means nothing was posted under this identity.
    pub fn submission_receipt(
        &self,
        submission_id: &str,
    ) -> Result<Option<SubmitReceipt>, WorkbenchError> {
        crate::conversations::valid_id(submission_id)?;
        let state = self.writer()?;
        state
            .store
            .connection
            .query_row(
                "SELECT receipt FROM submission_receipts WHERE submission_id=?1",
                [submission_id],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .map(|receipt| serde_json::from_str(&receipt).map_err(Into::into))
            .transpose()
    }

    /// Reads a stored submission receipt together with the content digest that committed it.
    /// Tests use this pair to inspect a phone request's durable identity and content.
    #[cfg(test)]
    pub(crate) fn submission_receipt_and_digest(
        &self,
        submission_id: &str,
    ) -> Result<Option<(String, SubmitReceipt)>, WorkbenchError> {
        crate::conversations::valid_id(submission_id)?;
        let state = self.writer()?;
        state
            .store
            .connection
            .query_row(
                "SELECT content_digest,receipt FROM submission_receipts WHERE submission_id=?1",
                [submission_id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?
            .map(|(digest, receipt)| {
                serde_json::from_str(&receipt)
                    .map(|receipt| (digest, receipt))
                    .map_err(Into::into)
            })
            .transpose()
    }

    /// The writer section: replays a stored receipt, or posts, acts, records the receipt and
    /// commits, then publishes and starts what the submission admitted.
    fn commit_submission(
        &self,
        request: &SubmitRequest,
        turn: Option<TurnPreparation>,
        posted_hook: &mut dyn FnMut(
            &Connection,
            &crate::conversations::Submission,
        ) -> Result<(), WorkbenchError>,
    ) -> Result<SubmitReceipt, WorkbenchError> {
        let state = self.writer()?;
        if request.runs_agent() {
            persistence::recover_published(&state)?;
        }
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if let Some(receipt) = stored_receipt(&transaction, request)? {
            return Ok(receipt);
        }
        require_unused_identity(&transaction, &request.submission_id)?;
        let head = match state.transient_drafts.get(&request.draft_id) {
            Some(transient) => transient.draft.revision,
            None => crate::conversations::required_draft(&transaction, &request.draft_id)?.revision,
        };
        if head != request.draft_revision {
            return Err(WorkbenchError::Conflict(
                "The draft changed after this text was prepared. Submit its current text.".into(),
            ));
        }
        let (receipt, effect) =
            self.post_draft_and_act(&state, &transaction, request, turn, posted_hook)?;
        transaction.commit()?;
        crate::conversations::publish_changed(&state, &receipt.conversation_id)?;
        self.apply_effect(state, effect)?;
        Ok(receipt)
    }

    /// Posts a draft that `draft` builds inside the submission's transaction and acts on it as
    /// [`Self::submit_and_act`] does: the same identity rules, receipts, acting and refusals,
    /// with `draft`'s own rows written in the same transaction (design §8). The identity's
    /// receipt is replayed by its digest alone, since the built draft is the core's choice.
    /// `owner` is where the discussion will belong; the built draft must belong there.
    pub(crate) fn submit_built(
        &self,
        action: SubmissionAction<'_>,
        owner: &crate::conversations::DiscussionOwner,
        draft: &mut dyn BuiltDraft,
    ) -> Result<SubmitReceipt, WorkbenchError> {
        self.submit_built_with_guard(action, owner, draft, false, None, None)
    }

    /// Builds and posts a phone draft in one transaction. A revoked phone cannot leave a saved
    /// draft because its admission permit is checked before that transaction commits.
    pub(crate) fn submit_built_from_phone(
        &self,
        action: SubmissionAction<'_>,
        owner: &crate::conversations::DiscussionOwner,
        draft: &mut dyn BuiltDraft,
        conversation_id: Option<&str>,
        admission: Option<&dyn SubmissionAdmission>,
    ) -> Result<SubmitReceipt, WorkbenchError> {
        self.submit_built_with_guard(action, owner, draft, true, conversation_id, admission)
    }

    fn submit_built_with_guard(
        &self,
        action: SubmissionAction<'_>,
        owner: &crate::conversations::DiscussionOwner,
        draft: &mut dyn BuiltDraft,
        phone_guard: bool,
        phone_conversation_id: Option<&str>,
        admission: Option<&dyn SubmissionAdmission>,
    ) -> Result<SubmitReceipt, WorkbenchError> {
        action.validate()?;
        let replayed = {
            let reads = self.core.reads()?;
            stored_receipt_by_digest(&reads, action.submission_id, action.content_digest)?
        };
        if let Some(receipt) = replayed {
            return Ok(receipt);
        }
        let _in_flight = self.agents.begin_submission(action.submission_id);
        self.before_automatic_runs(|| {
            self.submit_built_once(
                &action,
                owner,
                draft,
                phone_guard,
                phone_conversation_id,
                admission,
            )
        })
    }

    fn submit_built_once(
        &self,
        action: &SubmissionAction<'_>,
        owner: &crate::conversations::DiscussionOwner,
        draft: &mut dyn BuiltDraft,
        phone_guard: bool,
        phone_conversation_id: Option<&str>,
        admission: Option<&dyn SubmissionAdmission>,
    ) -> Result<SubmitReceipt, WorkbenchError> {
        if let Some(conversation_id) = phone_conversation_id {
            self.await_ended_turns(conversation_id)?;
        }
        let runs_agent = *action.to == ComposerRecipient::OwnAgent;
        let turn = runs_agent.then(|| {
            let turn = TurnPreparation::prepare(
                &self.core,
                capture::AdmissionContext::prepare_for_owner(&self.core, owner),
                action.choice.cloned(),
            );
            if phone_guard { turn.force_ask() } else { turn }
        });
        let mut state = self.writer()?;
        if runs_agent {
            persistence::recover_published(&state)?;
        }
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if let Some(receipt) =
            stored_receipt_by_digest(&transaction, action.submission_id, action.content_digest)?
        {
            return Ok(receipt);
        }
        require_unused_identity(&transaction, action.submission_id)?;
        let (draft_id, draft_revision) = draft.build(&state, &transaction)?;
        let request = SubmitRequest {
            draft_id,
            draft_revision,
            submission_id: action.submission_id.to_owned(),
            content_digest: action.content_digest.to_owned(),
            to: action.to.clone(),
            answer_only: action.answer_only,
            choice: action.choice.cloned(),
            refinement_id: action.refinement_id.map(str::to_owned),
        };
        if phone_guard && runs_agent {
            require_phone_commands_off(&state, &transaction, &request.draft_id)?;
        }
        let (receipt, effect) = self.post_draft_and_act(
            &state,
            &transaction,
            &request,
            turn,
            &mut |transaction, posted| draft.posted(transaction, posted),
        )?;
        let admission_guard = admission.map(SubmissionAdmission::acquire).transpose()?;
        transaction.commit()?;
        drop(admission_guard);
        // The built draft is durable and posted now; a live value of it is stale.
        state.transient_drafts.remove(&request.draft_id);
        crate::conversations::publish_changed(&state, &receipt.conversation_id)?;
        self.apply_effect(state, effect)?;
        Ok(receipt)
    }

    /// The stored receipt of a built submission's identity, before its draft is prepared: a
    /// retry returns it although what built the draft is gone. Refuses the identity with another
    /// `content_digest`.
    pub(crate) fn submission_replay(
        &self,
        submission_id: &str,
        content_digest: &str,
    ) -> Result<Option<SubmitReceipt>, WorkbenchError> {
        crate::conversations::valid_id(submission_id)?;
        let reads = self.core.reads()?;
        stored_receipt_by_digest(&reads, submission_id, content_digest)
    }

    /// Posts the checked draft revision of `request` and acts for its recipient inside the
    /// caller's open submission transaction, then records the receipt; `posted` records what
    /// belongs to the new message before the recipient acts. The caller commits, publishes and
    /// applies the returned effect.
    fn post_draft_and_act(
        &self,
        state: &WriterSection<'_>,
        transaction: &Connection,
        request: &SubmitRequest,
        turn: Option<TurnPreparation>,
        posted_hook: &mut dyn FnMut(
            &Connection,
            &crate::conversations::Submission,
        ) -> Result<(), WorkbenchError>,
    ) -> Result<(SubmitReceipt, Effect), WorkbenchError> {
        let posted = crate::conversations::post_submission(
            transaction,
            &request.draft_id,
            request.draft_revision,
            &request.submission_id,
        )?;
        posted_hook(transaction, &posted)?;
        let conversation =
            crate::conversations::required_conversation(transaction, &posted.conversation_id)?;
        let message_version = conversation.message_version;
        // Where the discussion offers no edits, a message to an agent asks for an answer; a
        // refinement stays an edit, which the admission then refuses with the reason.
        let answer_only = request.answer_only
            || request.refinement_id.is_none()
                && crate::conversations::agent_mode_unavailable(
                    transaction,
                    conversation.specification_id.as_deref(),
                    conversation.visibility,
                )?
                .is_some();
        let (action, effect) = match &request.to {
            ComposerRecipient::Chat => (SubmitAction::None, Effect::None),
            ComposerRecipient::PersonAgent { person_id } => {
                let action = if answer_only {
                    AddressedAction::Ask
                } else {
                    AddressedAction::Edit
                };
                super::requests::mark_posted_request(
                    transaction,
                    &posted.conversation_id,
                    &posted.message_id,
                    person_id,
                    action,
                )?;
                (SubmitAction::None, Effect::None)
            }
            ComposerRecipient::SecondAgent => {
                let pending = self.admit_reply(
                    state,
                    transaction,
                    (&posted.conversation_id, &posted.message_id),
                    &request.submission_id,
                    turn,
                )?;
                started_or_queued(Acted::Started(pending), None)
            }
            ComposerRecipient::OwnAgent => {
                let intent = if answer_only {
                    AgentActionIntent::Answer
                } else {
                    AgentActionIntent::RequestEdit
                };
                started_or_queued(
                    self.act(
                        state,
                        transaction,
                        &request.submission_id,
                        (&posted.conversation_id, &posted.message_id, message_version),
                        intent,
                        request.refinement_id.as_deref(),
                        turn,
                    )?,
                    None,
                )
            }
        };
        let receipt = SubmitReceipt {
            submission_id: request.submission_id.clone(),
            draft_id: request.draft_id.clone(),
            draft_revision: request.draft_revision,
            conversation_id: posted.conversation_id.clone(),
            message_id: posted.message_id.clone(),
            action,
        };
        transaction.execute(
            "INSERT INTO submission_receipts(submission_id,content_digest,message_id,receipt) VALUES(?1,?2,?3,?4)",
            params![
                request.submission_id,
                request.content_digest,
                posted.message_id,
                serde_json::to_string(&receipt)?
            ],
        )?;
        Ok((receipt, effect))
    }

    /// Publishes and starts what a committed submission admitted: launches a started turn, wakes
    /// the editing queue of a queued job, or wakes the worker of a steered run. Takes the writer
    /// section of the commit and releases it before anything starts.
    pub(super) fn apply_effect(
        &self,
        state: WriterSection<'_>,
        effect: Effect,
    ) -> Result<(), WorkbenchError> {
        match effect {
            Effect::None => {}
            Effect::Started(pending) => {
                persistence::publish_run(&state, &pending.run().run_id)?;
                self.launch(state, *pending)?;
            }
            Effect::Queued(enqueued) => {
                for old in &enqueued.replaced {
                    persistence::publish_run(&state, old)?;
                }
                persistence::publish_run(&state, &enqueued.run.run_id)?;
                drop(state);
                self.wake_editing_queue(enqueued.run.require_specification()?)?;
            }
            Effect::Steered(target) => {
                persistence::publish_run(&state, &target)?;
                drop(state);
                self.wake_steering(&target);
            }
        }
        Ok(())
    }

    /// Admits the turn of a posted message inside the submission's transaction: a queued editing
    /// job when the intent is Request edit and the effective mode is not Parallel sessions,
    /// otherwise a provider turn. The run (or job) identity is `run_id`. Marks the message as
    /// sent to the own agent with the intent's action (`conversations::MessageAddressed`). A
    /// queued job continues its queue when only ended requests or a restart paused it
    /// (`scheduling::continue_for_new_message`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn act(
        &self,
        state: &WriterSection<'_>,
        transaction: &Connection,
        run_id: &str,
        (conversation_id, message_id, message_version): (&str, &str, i64),
        intent: AgentActionIntent,
        refinement: Option<&str>,
        turn: Option<TurnPreparation>,
    ) -> Result<Acted, WorkbenchError> {
        // The posted message went to the own agent, whether its turn starts now or waits.
        crate::conversations::mark_sent_to_own_agent(transaction, message_id, intent)?;
        let acted = self.admit_turn(
            state,
            transaction,
            run_id,
            (conversation_id, message_id, message_version),
            intent,
            refinement,
            turn,
        )?;
        // A person's message, unlike an automatic turn, continues a queue its predecessor's
        // failure or a restart paused, so a message sent is a message answered.
        if matches!(acted, Acted::Queued(_)) {
            super::scheduling::continue_for_new_message(transaction, conversation_id)?;
        }
        Ok(acted)
    }

    /// Admits the turn of the posted message `message_id` inside the caller's transaction, as
    /// [`Self::act`] does, without marking whom the message addressed: also for another
    /// person's request to the own agent (`agent::requests`), which is marked already.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn admit_turn(
        &self,
        state: &WriterSection<'_>,
        transaction: &Connection,
        run_id: &str,
        (conversation_id, message_id, message_version): (&str, &str, i64),
        intent: AgentActionIntent,
        refinement: Option<&str>,
        turn: Option<TurnPreparation>,
    ) -> Result<Acted, WorkbenchError> {
        let turn = turn.ok_or_else(|| {
            WorkbenchError::RecoveryRequired("The agent turn was not prepared.".into())
        })?;
        // A project discussion's turn is never queued (SPEC-014 §2); its admission decides.
        let in_project = crate::conversations::required_conversation(transaction, conversation_id)?
            .project_id
            .is_some();
        if !in_project {
            let queued: bool = transaction.query_row(
                "SELECT e.effective_mode='SingleWorker' OR (?2='RequestEdit' AND e.effective_mode!='ParallelSessions') FROM editing_specs e JOIN conversations c ON c.specification_id=e.specification_id WHERE c.id=?1",
                params![conversation_id, if intent == AgentActionIntent::RequestEdit { "RequestEdit" } else { "Answer" }],
                |row| row.get(0),
            )?;
            let capacity_wait = !queued && !self.has_agent_capacity(transaction)?;
            if queued || capacity_wait {
                let enqueued = Self::enqueue_queued(
                    state,
                    transaction,
                    QueuedRequest {
                        intent,
                        conversation_id,
                        run_id,
                        message_version,
                        trigger_id: message_id,
                        refinement,
                        requires: None,
                        capacity_wait,
                    },
                    turn,
                )?;
                if enqueued.existing {
                    return Err(identity_in_use());
                }
                return Ok(Acted::Queued(Box::new(enqueued)));
            }
        }
        match self.admit_captured(
            state,
            transaction,
            CapturedRequest {
                conversation_id,
                run_id,
                expected_message_version: message_version,
                refinement_proposal_id: refinement,
                action: (intent, message_id),
                queued: None,
            },
            Some(turn),
        )? {
            Admitted::Pending(pending) => Ok(Acted::Started(pending)),
            Admitted::Existing(_) => Err(identity_in_use()),
        }
    }
}

/// A turn the app starts on its own (Try again on a design result, SPEC-024 D63), prepared without
/// the writer as a submission's turn is ([`Workbench::prepare_retry_turn`]).
pub(crate) struct AppTurn(TurnPreparation);

/// An app turn admitted inside a transaction; [`Workbench::launch_app_turn`] starts it (or wakes
/// the editing queue that holds it) after the commit.
pub(crate) struct AdmittedAppTurn {
    effect: Effect,
}

impl Workbench {
    /// Prepares the turn of Try again on a design result (SPEC-024 D63) in a discussion of
    /// `owner` with `choice` (the run it follows keeps its model), without the writer: the turn
    /// acts on its triggering request message again, its words as the request, although the
    /// discussion's context already received that message.
    pub(crate) fn prepare_retry_turn(
        &self,
        owner: &crate::conversations::DiscussionOwner,
        choice: AgentChoice,
    ) -> AppTurn {
        AppTurn(TurnPreparation::prepare(
            &self.core,
            capture::AdmissionContext::prepare_for_owner(&self.core, owner)
                .map(capture::AdmissionContext::repeating),
            Some(choice),
        ))
    }

    /// The writer section an app turn is admitted in, with published run state recovered first,
    /// as every admission does.
    pub(crate) fn app_turn_writer(&self) -> Result<WriterSection<'_>, WorkbenchError> {
        let state = self.writer()?;
        persistence::recover_published(&state)?;
        Ok(state)
    }

    /// Admits `turn` as the run `run_id` acting on the posted message `message_id` of
    /// `conversation_id` at `message_version`, inside the caller's transaction on `state`, through
    /// the same run start as [`Self::act`] (a provider turn of the discussion's context, or a job
    /// of its editing queue). The message is not marked as addressed: it is the app's, not a
    /// person's. Commits nothing. Errors: every refusal of an admission.
    pub(crate) fn admit_app_turn(
        &self,
        state: &WriterSection<'_>,
        transaction: &Connection,
        run_id: &str,
        (conversation_id, message_id, message_version): (&str, &str, i64),
        turn: AppTurn,
    ) -> Result<AdmittedAppTurn, WorkbenchError> {
        let acted = self.admit_turn(
            state,
            transaction,
            run_id,
            (conversation_id, message_id, message_version),
            AgentActionIntent::RequestEdit,
            None,
            Some(turn.0),
        )?;
        Ok(AdmittedAppTurn {
            effect: started_or_queued(acted, None).1,
        })
    }

    /// Starts an app turn admitted in the committed transaction of `state`; takes the writer
    /// section and releases it before anything starts.
    pub(crate) fn launch_app_turn(
        &self,
        state: WriterSection<'_>,
        admitted: AdmittedAppTurn,
    ) -> Result<(), WorkbenchError> {
        self.apply_effect(state, admitted.effect)
    }
}

/// Maps an admitted turn or job to its receipt action and post-commit effect.
pub(super) fn started_or_queued(
    acted: Acted,
    reason: Option<TurnStartReason>,
) -> (SubmitAction, Effect) {
    match acted {
        Acted::Started(pending) => {
            let run_id = pending.run().run_id.clone();
            let action = match reason {
                Some(reason) => SubmitAction::StartedNewTurn { run_id, reason },
                None => SubmitAction::TurnStarted { run_id },
            };
            (action, Effect::Started(pending))
        }
        Acted::Queued(enqueued) => {
            let job_id = enqueued.run.run_id.clone();
            let position = enqueued.position;
            let action = if enqueued.replaced.is_empty() {
                SubmitAction::Queued { job_id, position }
            } else {
                SubmitAction::ReplacedQueued { job_id, position }
            };
            (action, Effect::Queued(enqueued))
        }
    }
}

/// The content digest a suggested reply's receipt records; its identity names the reply.
const SUGGESTED_REPLY_DIGEST: &str = "suggested-reply";
/// The content digest an option choice's receipt records (SPEC-034 D10); its identity names the
/// answer whose options were chosen.
const OPTION_CHOICE_DIGEST: &str = "option-choice";

/// The receipt row of an option choice: the receipt the interface gets back, with the answer
/// whose options were chosen and which (0-based, ascending), so the transcript marks them. It
/// reads as the plain receipt too ([`stored_reply_receipt`]).
#[derive(Serialize, Deserialize)]
struct StoredOptionChoice {
    #[serde(flatten)]
    receipt: SuggestedReplyReceipt,
    options_message_id: String,
    chosen: Vec<u32>,
}

/// The submission identity of what agent answer `message_id` offers (`kind`, and the reply's
/// position among several): a UUID-shaped digest, so the same offer always names the same
/// receipt and run.
fn offer_identity(kind: &str, message_id: &str, index: Option<u32>) -> String {
    let source = match index {
        Some(index) => format!("{kind}\n{message_id}\n{index}"),
        None => format!("{kind}\n{message_id}"),
    };
    let digest = crate::files::digest(source.as_bytes());
    let hex: String = digest
        .chars()
        .filter(char::is_ascii_hexdigit)
        .rev()
        .take(32)
        .collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// The stored receipt of an offer's identity under `digest`.
fn stored_reply_receipt(
    connection: &Connection,
    submission_id: &str,
    digest: &str,
) -> Result<Option<SuggestedReplyReceipt>, WorkbenchError> {
    connection
        .query_row(
            "SELECT receipt FROM submission_receipts WHERE submission_id=?1 AND content_digest=?2",
            params![submission_id, digest],
            |row| row.get::<_, String>(0),
        )
        .optional()?
        .map(|receipt| serde_json::from_str(&receipt).map_err(Into::into))
        .transpose()
}

/// The options the person chose from agent answers of `conversation_id` (SPEC-034 D10), by
/// answer, 0-based and ascending. A stored choice that cannot be read fails the read.
pub(crate) fn option_choices(
    connection: &Connection,
    conversation_id: &str,
) -> Result<std::collections::HashMap<String, Vec<u32>>, WorkbenchError> {
    let mut statement = connection.prepare_cached(
        "SELECT r.receipt FROM submission_receipts r JOIN messages m ON m.id=r.message_id
         WHERE r.content_digest=?1 AND m.conversation_id=?2",
    )?;
    let rows = statement.query_map(params![OPTION_CHOICE_DIGEST, conversation_id], |row| {
        row.get::<_, String>(0)
    })?;
    let mut choices = std::collections::HashMap::new();
    for row in rows {
        let stored: StoredOptionChoice = serde_json::from_str(&row?)?;
        choices.insert(stored.options_message_id, stored.chosen);
    }
    Ok(choices)
}

fn identity_in_use() -> WorkbenchError {
    WorkbenchError::InvalidInput(
        "This submission identity already names an agent run. Use a new submission identity."
            .into(),
    )
}

/// The stored receipt of `request`'s identity, refusing a reuse with other content.
pub(super) fn stored_receipt(
    connection: &Connection,
    request: &SubmitRequest,
) -> Result<Option<SubmitReceipt>, WorkbenchError> {
    let stored =
        stored_receipt_by_digest(connection, &request.submission_id, &request.content_digest)?;
    if stored
        .as_ref()
        .is_some_and(|receipt| receipt.draft_id != request.draft_id)
    {
        return Err(reused_with_other_content());
    }
    Ok(stored)
}

/// The stored receipt of `submission_id`, refusing a reuse with another `content_digest`.
fn stored_receipt_by_digest(
    connection: &Connection,
    submission_id: &str,
    content_digest: &str,
) -> Result<Option<SubmitReceipt>, WorkbenchError> {
    let Some((digest, receipt)) = connection
        .query_row(
            "SELECT content_digest,receipt FROM submission_receipts WHERE submission_id=?1",
            [submission_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()?
    else {
        return Ok(None);
    };
    if digest != content_digest {
        return Err(reused_with_other_content());
    }
    Ok(Some(serde_json::from_str(&receipt)?))
}

fn reused_with_other_content() -> WorkbenchError {
    WorkbenchError::InvalidInput(
        "Submission reused with different content. Query its receipt; use a new submission identity for new text.".into(),
    )
}

/// Refuses an identity that another command (a submission or a follow-up) already used.
fn require_unused_identity(
    transaction: &Connection,
    submission_id: &str,
) -> Result<(), WorkbenchError> {
    let reused: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM submissions WHERE id=?1)
             OR EXISTS(SELECT 1 FROM discussion_follow_up_receipts WHERE submission_id=?1)",
        [submission_id],
        |row| row.get(0),
    )?;
    if reused {
        return Err(WorkbenchError::InvalidInput(
            "This submission identity was already used by another command.".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "submission_tests.rs"]
mod tests;
