//! One idempotent command posts a draft and acts on it: post only, ask, request edits or steer
//! (REQ-054.1, 054.6, 054.7; R-07, REV-24; design §5.2).
//!
//! Identity: the interface chooses a `submission_id` (a UUID) and a `content_digest` of what it
//! submits (opaque to the core, at most 128 printable ASCII characters). The submission identity
//! is also the identity of what the submission starts: the run of a new turn, the queued editing
//! job (`run_id == job_id == submission_id`, the queue's admission key) and the steering request.
//!
//! - The same identity and digest return the stored [`SubmitReceipt`]; nothing is posted twice.
//! - The same identity with another digest (or another draft) fails with
//!   [`WorkbenchError::InvalidInput`] (SCN-205).
//! - A new identity for a draft revision that is no longer the draft's head fails with
//!   [`WorkbenchError::Conflict`], so the interface posts the current text (R-07, SCN-164).
//! - A steering target that has ended starts a new turn only when the request allows it
//!   ([`SubmitAction::StartedNewTurn`]); otherwise [`WorkbenchError::SteeringTargetEnded`]
//!   refuses and the draft is kept (SCN-206).
//! - An `Agent` submission follows the specification's effective editing mode: Parallel sessions
//!   start a turn; Sequential sessions and Single worker admit into the durable queue
//!   ([`SubmitAction::Queued`], or [`SubmitAction::ReplacedQueued`] when it replaces the chat's
//!   waiting job at the same position, SCN-245). While a mode change is pending, a submission that
//!   needs new editing admission fails with [`WorkbenchError::ModeChangePending`] and the draft is
//!   kept (SCN-249). `Ask` is never queued. Run now stays `run_queued_edit_now`.
//!
//! The receipt, the posted message, the draft clearing and the run, job or steering identity are
//! written in one transaction; every refusal rolls all of them back. After
//! [`WorkbenchError::OutcomeUnknown`] the interface calls [`Workbench::submission_receipt`] before
//! submitting again; `None` means nothing was posted.
use super::{
    Admitted, AgentActionIntent, AgentChoice, CapturedRequest, PendingStart, TurnPreparation,
    capture, persistence,
    scheduling::{Enqueued, QueuedRequest},
    steering::{self, PreparedSteering, SteeringAdmission},
};
use crate::conversations::DiscussionOwner;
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

/// What a submission does after posting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SubmitMode {
    /// Post the message only.
    Post,
    /// Ask the agent (answer only); never queued.
    Ask,
    /// Request edits under the specification's effective editing mode.
    Agent,
    /// Steer `target_run` with the posted message. When the target has ended, start a new turn
    /// with the target's action only if `allow_new_turn`.
    Steer { allow_new_turn: bool },
}

/// One submission of a saved draft revision; see the module documentation.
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
    pub mode: SubmitMode,
    /// The run to steer; required for `Steer`, refused otherwise.
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub target_run: Option<String>,
    /// The provider choice of a started or queued turn; refused for `Post`.
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<AgentChoice>))]
    pub choice: Option<AgentChoice>,
    /// The proposal an `Agent` submission refines; refused for other modes.
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub refinement_id: Option<String>,
}

/// Why a submission started a turn other than the one it asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum TurnStartReason {
    /// The steering target had ended and the request allowed a new turn.
    SteeringTargetEnded,
}

/// What a committed submission did besides posting. Run, job and steering identities equal the
/// submission identity, except `Steered::run_id`, which is the steered run (the steering request
/// is identified by the submission identity).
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

impl SubmitRequest {
    pub(super) fn validate(&self) -> Result<(), WorkbenchError> {
        crate::conversations::valid_id(&self.draft_id)?;
        crate::conversations::valid_id(&self.submission_id)?;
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
        match (&self.mode, &self.target_run) {
            (SubmitMode::Steer { .. }, Some(target)) => crate::conversations::valid_id(target)?,
            (SubmitMode::Steer { .. }, None) => {
                return Err(WorkbenchError::InvalidInput(
                    "Steering needs the run to steer.".into(),
                ));
            }
            (_, Some(_)) => {
                return Err(WorkbenchError::InvalidInput(
                    "Only steering names a target run.".into(),
                ));
            }
            (_, None) => {}
        }
        if let Some(refinement) = &self.refinement_id {
            crate::conversations::valid_id(refinement)?;
            if self.mode != SubmitMode::Agent {
                return Err(WorkbenchError::InvalidInput(
                    "Only an editing request can refine a proposal.".into(),
                ));
            }
        }
        if self.mode == SubmitMode::Post && self.choice.is_some() {
            return Err(WorkbenchError::InvalidInput(
                "A post without an agent action takes no provider choice.".into(),
            ));
        }
        Ok(())
    }
}

/// The result of one writer attempt of [`Workbench::submit_and_act`].
enum Committed {
    Done(SubmitReceipt),
    /// The steering target ended after the preparation; prepare a turn and try again.
    NeedsTurn,
}

/// What must happen after the commit.
pub(super) enum Effect {
    None,
    Started(Box<PendingStart>),
    Queued(Box<Enqueued>),
    Steered(String),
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
        request.validate()?;
        let replayed = {
            let reads = self.core.reads()?;
            stored_receipt(&reads, &request)?
        };
        if let Some(receipt) = replayed {
            return Ok(receipt);
        }
        let _in_flight = self.agents.begin_submission(&request.submission_id);
        // A project discussion takes posts; its Ask and Agent turns and steering are refused
        // until runs from the repository root exist (SPEC-014 T4b), before anything is posted.
        let specification_id = {
            let reads = self.core.reads()?;
            let owner = crate::conversations::required_draft(&reads, &request.draft_id)?.owner()?;
            match (owner, &request.mode) {
                (DiscussionOwner::Specification { specification_id }, _) => Some(specification_id),
                (DiscussionOwner::Project { .. }, SubmitMode::Post) => None,
                (DiscussionOwner::Project { .. }, _) => {
                    return Err(super::project_turns_unavailable());
                }
            }
        };
        let mut needs_turn = match request.mode {
            SubmitMode::Post => false,
            SubmitMode::Ask | SubmitMode::Agent => true,
            SubmitMode::Steer { allow_new_turn } => {
                allow_new_turn && self.steering_target_ended(&request)?
            }
        };
        // Preparation (repository walk, templates, settings, cached discovery) runs without the
        // writer. A steering target that ends between preparation and commit needs one retry.
        for _ in 0..2 {
            let turn = needs_turn.then(|| {
                TurnPreparation::prepare(
                    &self.core,
                    specification_id
                        .as_deref()
                        .ok_or_else(super::project_turns_unavailable)
                        .and_then(|specification_id| {
                            capture::AdmissionContext::prepare_for_specification(
                                &self.core,
                                specification_id,
                            )
                        }),
                    request.choice.clone(),
                )
            });
            let steering = match (&request.mode, &request.target_run) {
                (SubmitMode::Steer { .. }, Some(target)) => {
                    Some(PreparedSteering::prepare(&self.core, target)?)
                }
                _ => None,
            };
            match self.commit_submission(&request, turn, steering.as_ref())? {
                Committed::Done(receipt) => return Ok(receipt),
                Committed::NeedsTurn => needs_turn = true,
            }
        }
        Err(WorkbenchError::RecoveryRequired(
            "The steering target changed twice while the submission was prepared. Submit again."
                .into(),
        ))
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

    /// Whether the steering target of `request` has reached a terminal status (read pool).
    fn steering_target_ended(&self, request: &SubmitRequest) -> Result<bool, WorkbenchError> {
        let Some(target) = &request.target_run else {
            return Ok(false);
        };
        let reads = self.core.reads()?;
        Ok(persistence::load(&reads, target)?.is_some_and(|run| {
            !run.status.is_active() && run.status != super::AgentRunStatus::Queued
        }))
    }

    /// One writer attempt: replays a stored receipt, or posts, acts, records the receipt and
    /// commits, then publishes and starts what the submission admitted.
    fn commit_submission(
        &self,
        request: &SubmitRequest,
        turn: Option<TurnPreparation>,
        steering: Option<&PreparedSteering>,
    ) -> Result<Committed, WorkbenchError> {
        let state = self.writer()?;
        if request.mode != SubmitMode::Post {
            persistence::recover_published(&state)?;
        }
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if let Some(receipt) = stored_receipt(&transaction, request)? {
            return Ok(Committed::Done(receipt));
        }
        let reused: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM submissions WHERE id=?1)
                 OR EXISTS(SELECT 1 FROM discussion_follow_up_receipts WHERE submission_id=?1)",
            [&request.submission_id],
            |row| row.get(0),
        )?;
        if reused {
            return Err(WorkbenchError::InvalidInput(
                "This submission identity was already used by another command.".into(),
            ));
        }
        let head = match state.transient_drafts.get(&request.draft_id) {
            Some(transient) => transient.draft.revision,
            None => crate::conversations::required_draft(&transaction, &request.draft_id)?.revision,
        };
        if head != request.draft_revision {
            return Err(WorkbenchError::Conflict(
                "The draft changed after this text was prepared. Submit its current text.".into(),
            ));
        }
        let posted = crate::conversations::post_submission(
            &transaction,
            &request.draft_id,
            request.draft_revision,
            &request.submission_id,
        )?;
        let message_version =
            crate::conversations::required_conversation(&transaction, &posted.conversation_id)?
                .message_version;
        let turn_prepared = turn.is_some();
        let mut turn = turn;
        let mut act = |intent: AgentActionIntent, refinement: Option<&str>| {
            self.act(
                &state,
                &transaction,
                &request.submission_id,
                (&posted.conversation_id, &posted.message_id, message_version),
                intent,
                refinement,
                turn.take(),
            )
        };
        let (action, effect) = match request.mode {
            SubmitMode::Post => (SubmitAction::None, Effect::None),
            SubmitMode::Ask => started_or_queued(act(AgentActionIntent::Answer, None)?, None),
            SubmitMode::Agent => started_or_queued(
                act(
                    AgentActionIntent::RequestEdit,
                    request.refinement_id.as_deref(),
                )?,
                None,
            ),
            SubmitMode::Steer { allow_new_turn } => {
                let target = request.target_run.as_deref().ok_or_else(|| {
                    WorkbenchError::InvalidInput("Steering needs the run to steer.".into())
                })?;
                let steering = steering.ok_or_else(|| {
                    WorkbenchError::RecoveryRequired("Steering was not prepared.".into())
                })?;
                match steering::admit(
                    &transaction,
                    steering,
                    target,
                    &request.submission_id,
                    &posted.message_id,
                    1,
                )? {
                    SteeringAdmission::Admitted(_) => (
                        SubmitAction::Steered {
                            run_id: target.to_owned(),
                        },
                        Effect::Steered(target.to_owned()),
                    ),
                    SteeringAdmission::Ended if !allow_new_turn => {
                        return Err(WorkbenchError::SteeringTargetEnded(
                            "The agent turn ended before this comment could steer it. Nothing was posted; your draft is kept.".into(),
                        ));
                    }
                    SteeringAdmission::Ended => {
                        if !turn_prepared {
                            return Ok(Committed::NeedsTurn);
                        }
                        let ended = persistence::load(&transaction, target)?.ok_or_else(|| {
                            WorkbenchError::Unavailable("Agent run is unavailable.".into())
                        })?;
                        let intent = capture::identity(&state, &ended)?.action.intent;
                        started_or_queued(
                            act(intent, None)?,
                            Some(TurnStartReason::SteeringTargetEnded),
                        )
                    }
                }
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
        transaction.commit()?;
        crate::conversations::publish_changed(&state, &posted.conversation_id)?;
        self.apply_effect(state, effect)?;
        Ok(Committed::Done(receipt))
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
                self.wake_editing_queue(&enqueued.run.specification_id)?;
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
    /// otherwise a provider turn. The run (or job) identity is `run_id`.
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
        let turn = turn.ok_or_else(|| {
            WorkbenchError::RecoveryRequired("The agent turn was not prepared.".into())
        })?;
        if intent == AgentActionIntent::RequestEdit {
            let parallel: bool = transaction.query_row(
                "SELECT e.effective_mode='ParallelSessions' FROM editing_specs e JOIN conversations c ON c.specification_id=e.specification_id WHERE c.id=?1",
                [conversation_id],
                |row| row.get(0),
            )?;
            if !parallel {
                let enqueued = Self::enqueue_queued(
                    state,
                    transaction,
                    QueuedRequest {
                        conversation_id,
                        run_id,
                        message_version,
                        trigger_id: message_id,
                        refinement,
                        requires: None,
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
                run_now_version: None,
            },
            Some(turn),
        )? {
            Admitted::Pending(pending) => Ok(Acted::Started(pending)),
            Admitted::Existing(_) => Err(identity_in_use()),
        }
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
    let Some((digest, receipt)) = connection
        .query_row(
            "SELECT content_digest,receipt FROM submission_receipts WHERE submission_id=?1",
            [&request.submission_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let receipt: SubmitReceipt = serde_json::from_str(&receipt)?;
    if digest != request.content_digest || receipt.draft_id != request.draft_id {
        return Err(WorkbenchError::InvalidInput(
            "Submission reused with different content. Query its receipt; use a new submission identity for new text.".into(),
        ));
    }
    Ok(Some(receipt))
}

#[cfg(test)]
#[path = "submission_tests.rs"]
mod tests;
