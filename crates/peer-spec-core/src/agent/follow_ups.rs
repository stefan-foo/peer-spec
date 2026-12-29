//! A discussion's follow-ups: messages a person writes while the discussion's own agent turn runs,
//! kept in order until that turn ends (SPEC-008 D42). The list is durable and owned here, never by
//! an interface, so every interface (and later every peer of a shared discussion) sees the same
//! messages waiting.
//!
//! - **Queue** ([`Workbench::queue_follow_up`]) takes a saved reply-draft revision in one
//!   transaction, idempotently by its submission identity like `submit_and_act`: the text,
//!   attachments and excerpt replies move into the list and the draft is cleared as a submission clears it. Every
//!   message is a row of its own, posted as its own message and turn, so what is shown is exactly
//!   what will be posted. When the discussion has neither a turn nor waiting
//!   follow-ups, the call is a plain `submit_and_act` and its receipt says so. A composer steer
//!   (`steer`) is queued as its own row and handed to the running turn in the same transaction,
//!   as Steer now on that row would; with no turn running it is submitted now.
//! - **Delivery**: when a run of the discussion ends and its worker has finished, the worker
//!   settles the list ([`Workbench::settle_follow_ups`]), decided by the run's committed status,
//!   never by timing. A completed run posts the first waiting follow-up and acts on it as
//!   `submit_and_act` would; the rest wait for that turn. A run that failed for a passing reason
//!   or without answering does too (its message stays unanswered in the context the follow-up's
//!   turn receives), once per chain of failures: the delivered run records the failed run
//!   ([`FAILURE_FOLLOW_UP_KEY`]), and a failure of that run or of an automatic retry (`retries`)
//!   holds the rest, so a provider that stays down never turns every waiting message into a
//!   failing turn. An automatic retry of the failed run goes first only when no follow-up waits.
//!   A stopped run, any other failure (its provider is not set up, its context cannot continue,
//!   or the reason is unknown), a completed run that left an agent question unanswered, and a
//!   restart hold every waiting follow-up with the reason; a refused delivery holds them with the
//!   refusal. Held follow-ups are only ever sent by the person.
//! - **Edit**, **remove** and **send now** act on one follow-up at its displayed version. Send now
//!   (Steer now) hands the follow-up to the discussion's running turn as a steering request
//!   (SPEC-016 DD-13a): it shows as sending, cannot be changed, and is posted with its id only on
//!   delivery evidence; a confirmed cancel returns it to the list and an unconfirmed delivery holds
//!   it. With no turn running it is posted and acted on at once.
//!
//! The discussion's turn is its own run in progress, including the Single worker's run of a job
//! the discussion queued (SPEC-016 D22, [`super::DISCUSSION_TURN`]).
//!
//! Every committed change advances the discussion's follow-up version and publishes
//! [`crate::ChangeKind::FollowUpsChanged`]. Follow-up text never enters diagnostics.
use super::{
    AgentActionIntent, AgentChoice, AgentRunStatus, RunLane, TurnPreparation, WorkerPhase, capture,
    persistence,
    steering::{self, PreparedSteering, SteeringAdmission},
    submission::{
        Effect, SubmitAction, SubmitReceipt, SubmitRequest, TurnStartReason, started_or_queued,
        stored_receipt,
    },
};
use crate::attachments::{Attachment, Holder};
use crate::conversations::{ComposerRecipient, Draft, ExcerptReply, excerpt_replies, valid_id};
use crate::{ChangeKind, Workbench, WorkbenchError, WriterSection, wire::required_option};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// Schema 12 → 13. Follow-ups are ordered by `ordinal`; a `hold_reason` of `NULL` is waiting.
/// `discussion_follow_up_versions` counts each discussion's committed changes for its notices. A
/// deleted discussion's follow-ups and receipts are removed with its other live data.
const SCHEMA: &str = "
CREATE TABLE discussion_follow_ups (
    ordinal INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    conversation_id TEXT NOT NULL REFERENCES conversations(id),
    body TEXT NOT NULL,
    mode TEXT NOT NULL CHECK(mode IN ('Ask','Agent')),
    choice TEXT,
    hold_reason TEXT CHECK(hold_reason IN ('TurnStopped','TurnFailed','QuestionPending','Restarted','DeliveryRefused')),
    hold_detail TEXT CHECK(hold_detail IS NULL OR hold_reason IS NOT NULL),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    version INTEGER NOT NULL DEFAULT 1 CHECK(version>0)
);
CREATE INDEX discussion_follow_ups_conversation ON discussion_follow_ups(conversation_id,ordinal);
CREATE TABLE discussion_follow_up_versions (
    conversation_id TEXT PRIMARY KEY REFERENCES conversations(id),
    version INTEGER NOT NULL CHECK(version>=0)
);
CREATE TRIGGER discussion_follow_up_added AFTER INSERT ON discussion_follow_ups BEGIN
    INSERT OR IGNORE INTO discussion_follow_up_versions(conversation_id,version) VALUES(NEW.conversation_id,0);
    UPDATE discussion_follow_up_versions SET version=version+1 WHERE conversation_id=NEW.conversation_id;
END;
CREATE TRIGGER discussion_follow_up_changed AFTER UPDATE ON discussion_follow_ups BEGIN
    UPDATE discussion_follow_up_versions SET version=version+1 WHERE conversation_id=NEW.conversation_id;
END;
CREATE TRIGGER discussion_follow_up_removed AFTER DELETE ON discussion_follow_ups BEGIN
    UPDATE discussion_follow_up_versions SET version=version+1 WHERE conversation_id=OLD.conversation_id;
END;
CREATE TABLE discussion_follow_up_receipts (
    submission_id TEXT PRIMARY KEY,
    content_digest TEXT NOT NULL,
    conversation_id TEXT NOT NULL REFERENCES conversations(id),
    receipt TEXT NOT NULL
);
CREATE TRIGGER discussion_follow_ups_deleted AFTER INSERT ON discussion_deletions BEGIN
    DELETE FROM discussion_follow_ups WHERE conversation_id=NEW.conversation_id;
    DELETE FROM discussion_follow_up_receipts WHERE conversation_id=NEW.conversation_id;
END;";

/// The most follow-ups one discussion keeps.
const MAX_FOLLOW_UPS: usize = 20;
/// SQL condition for a follow-up `f` eligible for automatic delivery. Held messages are not queued.
pub(crate) const WAITING_FOLLOW_UP: &str = "f.hold_reason IS NULL";
/// The snapshot key naming the failed run after which a run's follow-up was delivered on its own;
/// kept by every snapshot save (`persistence::RECORDED_KEYS`).
pub(super) const FAILURE_FOLLOW_UP_KEY: &str = "$.follow_up_after_failure";
/// The most text one follow-up holds: what a person's message may hold, since it is posted as one.
const MAX_FOLLOW_UP_BYTES: usize = 64 * 1024;
/// Delivery attempts after the first waiting follow-up changed while its turn was prepared.
const DELIVERY_ATTEMPTS: usize = 4;

/// Schema 12 → 13: the follow-up tables, inside the caller's upgrade transaction.
pub(crate) fn upgrade_to_13(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(SCHEMA)?;
    Ok(())
}

/// Schema 48 → 49: another person's request kept as a follow-up names that person
/// (`discussion_follow_ups.requested_by`), and so does the own message that posts it
/// (`messages.requested_by`), so the turn it starts is capped as that person's request
/// (`Access::for_another_persons_request`). Nullable columns only; every existing row is kept and
/// reads as the owner's own: the stored text names no person, and a waiting follow-up is held at
/// the restart an upgrade needs, so only the owner sends it. In-place runs that had ended are
/// marked settled (`in_place::SETTLED_KEY`), so their turn change is never recorded again. A
/// schema 48 build refuses the upgraded store as newer.
pub(crate) fn upgrade_to_49(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "ALTER TABLE discussion_follow_ups ADD COLUMN requested_by TEXT REFERENCES people(id);
         ALTER TABLE messages ADD COLUMN requested_by TEXT REFERENCES people(id);",
    )?;
    super::in_place::settle_ended_runs(connection)
}

/// The person whose request the follow-up `follow_up_id` keeps; `None` for the owner's own.
pub(super) fn requested_by(
    connection: &Connection,
    follow_up_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT requested_by FROM discussion_follow_ups WHERE id=?1",
            [follow_up_id],
            |row| row.get(0),
        )
        .optional()?
        .flatten())
}

/// What a follow-up asks the agent when it is posted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum FollowUpMode {
    /// Ask the agent (answer only).
    Ask,
    /// Request edits under the specification's effective editing mode.
    Agent,
}

impl FollowUpMode {
    pub(super) fn intent(self) -> AgentActionIntent {
        match self {
            Self::Ask => AgentActionIntent::Answer,
            Self::Agent => AgentActionIntent::RequestEdit,
        }
    }

    fn stored(self) -> &'static str {
        match self {
            Self::Ask => "Ask",
            Self::Agent => "Agent",
        }
    }

    /// The stored mode; a value outside the schema is an error, never a default.
    pub(super) fn from_stored(value: &str) -> Result<Self, WorkbenchError> {
        match value {
            "Ask" => Ok(Self::Ask),
            "Agent" => Ok(Self::Agent),
            other => Err(WorkbenchError::Storage(format!(
                "A follow-up records an unknown mode {other:?}."
            ))),
        }
    }
}

/// Why a follow-up is no longer sent automatically. Only the person sends a held follow-up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum FollowUpHoldReason {
    /// The turn it waited for was stopped (also by closing the app).
    TurnStopped,
    /// The turn it waited for failed in a way the next turn would likely repeat (its provider is
    /// not set up, its context cannot continue, the reason is unknown, or it already followed a
    /// failure), or could not record its outcome.
    TurnFailed,
    /// The turn completed but left an agent question unanswered.
    QuestionPending,
    /// The app restarted while it was waiting.
    Restarted,
    /// Delivery was refused (capacity, an untrusted project, a pending mode change, …); the
    /// state's `detail` says why.
    DeliveryRefused,
}

/// Whether a follow-up is sent automatically when the discussion's turn ends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum FollowUpState {
    Waiting,
    /// Steer now handed it to the running turn; it cannot be changed until it is delivered
    /// (posted and removed from the list), returned (waiting) or held.
    Sending,
    /// As [`Self::Sending`], and the message was written to the provider: it waits for the agent
    /// to confirm it, which some providers do only when the turn's loop ends.
    Sent,
    Held {
        reason: FollowUpHoldReason,
        /// The refusal, for [`FollowUpHoldReason::DeliveryRefused`].
        detail: Option<String>,
    },
}

/// One message waiting for the discussion's turn to end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FollowUp {
    pub id: String,
    pub conversation_id: String,
    /// One-based place among the discussion's follow-ups; the first is delivered first.
    pub position: i64,
    pub body: String,
    pub mode: FollowUpMode,
    /// The provider choice of its turn; `None` uses the discussion's model, else Settings.
    pub choice: Option<AgentChoice>,
    pub created_at: String,
    /// Advances with every change of this follow-up; commands refuse an older one.
    pub version: i64,
    pub state: FollowUpState,
    /// The files it posts with its text, in order.
    pub attachments: Vec<Attachment>,
    /// The excerpts it replies to, in order; posted with its text.
    pub excerpt_replies: Vec<ExcerptReply>,
    /// Readable original selections; private viewer instructions stay outside the body.
    pub viewer_contexts: Vec<crate::plugins::ViewerContextLabel>,
}

/// A discussion's follow-ups in delivery order, at the version a `FollowUpsChanged` notice names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FollowUpList {
    pub conversation_id: String,
    pub version: i64,
    pub follow_ups: Vec<FollowUp>,
    /// Why the discussion's running turn takes no messages (Steer now is disabled); `None` when
    /// it does, or nothing runs.
    pub steer_unavailable: Option<String>,
}

/// Keeps a saved reply-draft revision as a follow-up; identities and digests as in
/// [`SubmitRequest`]. On the interface wire every field is required and unknown fields are refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FollowUpRequest {
    pub draft_id: String,
    pub draft_revision: i64,
    pub submission_id: String,
    pub content_digest: String,
    /// `/ask`: the message asks for an answer, never a change. Where the discussion offers no
    /// edits it asks for an answer too (the core decides the follow-up's [`FollowUpMode`]).
    pub answer_only: bool,
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<AgentChoice>))]
    pub choice: Option<AgentChoice>,
    /// Steer now: hand the text to the discussion's running turn at once (SPEC-016 DD-13a)
    /// instead of keeping it until the turn ends. It is still a row of its own, so a confirmed
    /// cancel returns it to the list and the turn's end delivers it.
    pub steer: bool,
}

impl FollowUpRequest {
    /// The same text as a submission, for validation, replay and the no-turn case.
    fn submission(&self) -> SubmitRequest {
        SubmitRequest {
            draft_id: self.draft_id.clone(),
            draft_revision: self.draft_revision,
            submission_id: self.submission_id.clone(),
            content_digest: self.content_digest.clone(),
            to: ComposerRecipient::OwnAgent,
            answer_only: self.answer_only,
            choice: self.choice.clone(),
            refinement_id: None,
        }
    }
}

/// The durable outcome of [`Workbench::queue_follow_up`], returned again for an identical retry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum FollowUpReceipt {
    /// The text waits as a follow-up row of its own, `follow_up_id`.
    Queued {
        submission_id: String,
        draft_id: String,
        draft_revision: i64,
        conversation_id: String,
        follow_up_id: String,
    },
    /// Nothing was running or waiting: the text was posted and acted on now (`submit_and_act`).
    Submitted { receipt: SubmitReceipt },
}

/// What sending a follow-up did: the posted message and the run, job or steering request, all
/// identified by `submission_id` except a steered run (as in [`SubmitReceipt`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FollowUpDelivery {
    pub follow_up_id: String,
    pub conversation_id: String,
    pub message_id: String,
    pub submission_id: String,
    pub action: SubmitAction,
}

/// How often a command that prepared a steer for the discussion's turn judges it again when that
/// turn ended or another started meanwhile, before it refuses.
const TURN_CHANGE_ATTEMPTS: usize = 3;

/// What [`Workbench::commit_follow_up`] did.
enum Committed {
    /// The text waits as a follow-up (or an identical retry found its receipt).
    Queued(FollowUpReceipt),
    /// Nothing runs or waits: the draft is submitted now instead.
    SubmitNow,
    /// The turn the steer was prepared for is no longer the discussion's turn; nothing was
    /// written, and the caller prepares it again.
    TurnChanged,
}

impl Workbench {
    /// Keeps a saved reply-draft revision as a follow-up of its discussion's running turn, or
    /// submits it now when nothing is running or waiting; see the module documentation. With
    /// `steer`, the new row is also admitted as a steering request of the running turn under the
    /// submission identity. Refuses as `submit_and_act` does: a reused identity with other
    /// content, a stale revision (`Conflict`), an empty or oversized text; more than
    /// [`MAX_FOLLOW_UPS`] follow-ups is a `Limit`. A steer the running turn cannot take (a session
    /// without message delivery, a turn not started yet, …) is refused with its reason and keeps
    /// the draft. An answer-only steer of a turn that does not answer only is no steer: it runs
    /// as an ask beside that turn (`agent::asks`).
    pub fn queue_follow_up(
        &self,
        request: FollowUpRequest,
    ) -> Result<FollowUpReceipt, WorkbenchError> {
        self.queue_follow_up_checked(request, &mut |_| Ok(()))
    }

    /// Keeps a follow-up with a caller's ownership check in the queue transaction, or in the
    /// posting transaction when the turn ended. The check must only read the supplied connection.
    pub(crate) fn queue_follow_up_checked(
        &self,
        mut request: FollowUpRequest,
        check: &mut dyn FnMut(&Connection) -> Result<(), WorkbenchError>,
    ) -> Result<FollowUpReceipt, WorkbenchError> {
        let submission = request.submission();
        submission.validate()?;

        // A steer is prepared for the turn running now; when that turn ends or another starts
        // while it is prepared, it is judged again against the discussion as it is then.
        let mut attempts = 0;
        let queued = loop {
            attempts += 1;
            let target = {
                let reads = self.core.reads()?;
                if let Some(receipt) = replayed(&reads, &request, &submission)? {
                    return Ok(receipt);
                }
                match crate::conversations::required_draft(&reads, &request.draft_id)?
                    .conversation_id
                {
                    Some(conversation_id) if request.steer => {
                        let turn = super::discussion_turn_id(&reads, &conversation_id)?;
                        // An ask steers only a turn that answers only; beside a work turn it
                        // runs as its own ask (`asks`), as the same message sent with Enter does.
                        match turn {
                            Some(turn)
                                if request.answer_only
                                    && !super::asks::turn_answers_only(&reads, &turn)? =>
                            {
                                request.steer = false;
                                None
                            }
                            turn => turn,
                        }
                    }
                    _ => None,
                }
            };
            let steering = target
                .map(|target| {
                    PreparedSteering::prepare(&self.core).map(|prepared| (target, prepared))
                })
                .transpose()?;
            #[cfg(test)]
            super::companion::tests::meanwhile();
            let committed = {
                let _in_flight = self.agents.begin_submission(&request.submission_id);
                self.before_automatic_runs(|| {
                    self.commit_follow_up(&request, &submission, steering.as_ref(), check)
                })?
            };
            match committed {
                Committed::TurnChanged if attempts < TURN_CHANGE_ATTEMPTS => continue,
                Committed::TurnChanged => {
                    return Err(WorkbenchError::Conflict(
                        "The discussion's turn kept changing while this message was prepared. Send it again."
                            .into(),
                    ));
                }
                Committed::Queued(receipt) => break Some(receipt),
                Committed::SubmitNow => break None,
            }
        };
        match queued {
            Some(receipt) => Ok(receipt),
            None => Ok(FollowUpReceipt::Submitted {
                receipt: self.submit_posting(submission, &mut |connection, _| check(connection))?,
            }),
        }
    }

    /// Replays a queued follow-up before its caller reads current source or rebuilds a draft.
    /// The receipt remains after delivery or removal; a reused identity with other content fails.
    pub(crate) fn queued_follow_up_replay(
        &self,
        submission_id: &str,
        content_digest: &str,
    ) -> Result<Option<FollowUpReceipt>, WorkbenchError> {
        valid_id(submission_id)?;
        stored_follow_up_receipt(&*self.core.reads()?, submission_id, content_digest)
    }

    /// The queue transaction. `steering` is the turn a steer was prepared for.
    fn commit_follow_up(
        &self,
        request: &FollowUpRequest,
        submission: &SubmitRequest,
        steering: Option<&(String, PreparedSteering)>,
        check: &mut dyn FnMut(&Connection) -> Result<(), WorkbenchError>,
    ) -> Result<Committed, WorkbenchError> {
        let state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if let Some(receipt) = replayed(&transaction, request, submission)? {
            return Ok(Committed::Queued(receipt));
        }
        check(&transaction)?;
        let reused: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM submissions WHERE id=?1)",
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
        let draft = crate::conversations::required_draft(&transaction, &request.draft_id)?;
        let Some(conversation_id) = draft.conversation_id else {
            // A first message has no discussion, so no turn to wait for.
            return Ok(Committed::SubmitNow);
        };
        crate::conversations::deletion::require_live(&transaction, &conversation_id)?;
        // The person's message never waits for an automatic answer and never steers one.
        self.require_no_automatic_run(&transaction, |run| run.is_turn_of(&conversation_id))?;
        let follow_ups = load_all(&transaction, &conversation_id)?;
        let turn = super::discussion_turn_id(&transaction, &conversation_id)?;
        if request.steer && turn.as_ref() != steering.map(|(target, _)| target) {
            return Ok(Committed::TurnChanged);
        }
        let conversation =
            crate::conversations::required_conversation(&transaction, &conversation_id)?;
        if request.steer && turn.is_none() {
            return Ok(Committed::SubmitNow);
        }
        if !request.steer {
            // An ask runs now unless another ask is in progress, beside a turn in progress
            // (`asks`). Another message waits while the discussion's turn is in progress or a
            // message before it waits for that turn.
            let ask_busy = self.has_ask(&transaction, &conversation_id, None)?;
            let now = if request.answer_only {
                !ask_busy
            } else {
                !follow_ups.iter().any(|follow_up| {
                    follow_up.state == FollowUpState::Waiting
                        && waits_for_turn(follow_up.mode, ask_busy)
                }) && !self.has_turn(&transaction, &conversation_id, None)?
            };
            if now {
                return Ok(Committed::SubmitNow);
            }
        }
        let mode = if request.answer_only
            || crate::conversations::agent_mode_unavailable(
                &transaction,
                conversation.specification_id.as_deref(),
                conversation.visibility,
            )?
            .is_some()
        {
            FollowUpMode::Ask
        } else {
            FollowUpMode::Agent
        };
        let (_, title, body) = crate::conversations::reply_text(
            &transaction,
            &request.draft_id,
            request.draft_revision,
        )?;
        let draft_holder = Holder::Draft {
            draft_id: &request.draft_id,
            revision: request.draft_revision,
        };
        let attachments = crate::attachments::list(&transaction, draft_holder)?;
        let replies = excerpt_replies::list(&transaction, draft_holder)?;
        excerpt_replies::require_sources(&transaction, Some(conversation_id.as_str()), &replies)?;
        if follow_ups.len() >= MAX_FOLLOW_UPS {
            return Err(WorkbenchError::Limit(format!(
                "A discussion keeps at most {MAX_FOLLOW_UPS} follow-ups. Send or remove one first."
            )));
        }
        require_size(&body)?;
        let follow_up_id = uuid::Uuid::new_v4().to_string();
        let choice = request
            .choice
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        transaction.execute(
            "INSERT INTO discussion_follow_ups(id,conversation_id,body,mode,choice) VALUES(?1,?2,?3,?4,?5)",
            params![follow_up_id, conversation_id, body, mode.stored(), choice],
        )?;
        crate::attachments::append(&transaction, Holder::FollowUp(&follow_up_id), &attachments)?;
        excerpt_replies::append(&transaction, Holder::FollowUp(&follow_up_id), &replies)?;
        crate::plugins::ask_context::copy(
            &transaction,
            draft_holder,
            Holder::FollowUp(&follow_up_id),
        )?;
        // A turn that ended meanwhile leaves the row waiting: its end delivers it.
        let steered = match steering {
            Some((target, prepared)) => matches!(
                steering::admit(
                    &transaction,
                    prepared,
                    target,
                    &request.submission_id,
                    &follow_up_id,
                )?,
                SteeringAdmission::Admitted
            )
            .then(|| target.clone()),
            None => None,
        };
        crate::conversations::clear_taken_draft(
            &transaction,
            &request.draft_id,
            request.draft_revision,
            &title,
        )?;
        let receipt = FollowUpReceipt::Queued {
            submission_id: request.submission_id.clone(),
            draft_id: request.draft_id.clone(),
            draft_revision: request.draft_revision,
            conversation_id: conversation_id.clone(),
            follow_up_id,
        };
        transaction.execute(
            "INSERT INTO discussion_follow_up_receipts(submission_id,content_digest,conversation_id,receipt) VALUES(?1,?2,?3,?4)",
            params![
                request.submission_id,
                request.content_digest,
                conversation_id,
                serde_json::to_string(&receipt)?
            ],
        )?;
        transaction.commit()?;
        publish_follow_ups(&state, &conversation_id)?;
        if let Some(target) = steered {
            self.apply_effect(state, Effect::Steered(target))?;
        }
        Ok(Committed::Queued(receipt))
    }

    /// The discussion's follow-ups in delivery order, from the read pool.
    pub fn list_follow_ups(&self, conversation_id: &str) -> Result<FollowUpList, WorkbenchError> {
        valid_id(conversation_id)?;
        let reads = self.core.reads()?;
        crate::conversations::required_conversation(&reads, conversation_id)?;
        let steer_unavailable = match super::discussion_turn_id(&reads, conversation_id)? {
            Some(run_id) => steering::unavailable_reason(&reads, &run_id)?,
            None => None,
        };
        Ok(FollowUpList {
            conversation_id: conversation_id.to_owned(),
            version: version(&reads, conversation_id)?,
            follow_ups: load_all(&reads, conversation_id)?,
            steer_unavailable,
        })
    }

    /// Takes a follow-up back into its discussion's reply draft `draft_id` (after the draft's text
    /// and a blank line, or as its text) in one transaction, and returns the saved draft. Refuses
    /// a changed follow-up or draft revision (`Conflict`), one being sent (`Conflict`), a draft of
    /// another discussion (`InvalidInput`) and a follow-up that was sent or removed (`NotFound`).
    pub fn edit_follow_up(
        &self,
        follow_up_id: &str,
        expected_version: i64,
        draft_id: &str,
        expected_draft_revision: i64,
    ) -> Result<Draft, WorkbenchError> {
        valid_id(follow_up_id)?;
        valid_id(draft_id)?;
        let mut state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let follow_up = load_one(&transaction, follow_up_id)?;
        require_current(&follow_up, expected_version)?;
        let draft = crate::conversations::append_to_reply(
            &transaction,
            state.transient_drafts.get(draft_id),
            draft_id,
            &follow_up.conversation_id,
            expected_draft_revision,
            &follow_up.body,
            &follow_up.attachments,
            &follow_up.excerpt_replies,
            &crate::plugins::ask_context::list(&transaction, Holder::FollowUp(follow_up_id))?,
        )?;
        transaction.execute(
            "DELETE FROM discussion_follow_ups WHERE id=?1",
            [follow_up_id],
        )?;
        transaction.commit()?;
        state.transient_drafts.remove(draft_id);
        publish_follow_ups(&state, &follow_up.conversation_id)?;
        Ok(draft)
    }

    /// Removes a follow-up at its displayed version; nothing is posted. One being sent is refused.
    pub fn remove_follow_up(
        &self,
        follow_up_id: &str,
        expected_version: i64,
    ) -> Result<(), WorkbenchError> {
        valid_id(follow_up_id)?;
        let state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let follow_up = load_one(&transaction, follow_up_id)?;
        require_current(&follow_up, expected_version)?;
        transaction.execute(
            "DELETE FROM discussion_follow_ups WHERE id=?1",
            [follow_up_id],
        )?;
        transaction.commit()?;
        publish_follow_ups(&state, &follow_up.conversation_id)
    }

    /// Sends a waiting or held follow-up at its displayed version now: it is handed to the
    /// discussion's running turn as a steering request (a turn that ended meanwhile starts a new
    /// one with the follow-up's mode), or, with no turn running, is posted and acted on as its
    /// mode says. Everything is one transaction; a refusal (a session that takes no messages, a
    /// turn not started yet, capacity, …) keeps the follow-up as it was.
    pub fn send_follow_up_now(
        &self,
        follow_up_id: &str,
        expected_version: i64,
    ) -> Result<FollowUpDelivery, WorkbenchError> {
        valid_id(follow_up_id)?;
        let submission_id = uuid::Uuid::new_v4().to_string();
        let _in_flight = self.agents.begin_submission(&submission_id);
        self.before_automatic_runs(|| {
            self.send_follow_up_once(follow_up_id, expected_version, &submission_id)
        })
    }

    fn send_follow_up_once(
        &self,
        follow_up_id: &str,
        expected_version: i64,
        submission_id: &str,
    ) -> Result<FollowUpDelivery, WorkbenchError> {
        // The steer and the turn are prepared for the discussion's turn as read now; when that
        // turn ends or another starts meanwhile, the follow-up is judged again against the
        // discussion as it is then (a turn that ended takes it as a new turn).
        for _ in 0..TURN_CHANGE_ATTEMPTS {
            let (follow_up, owner, target) = {
                let reads = self.core.reads()?;
                let follow_up = load_one(&reads, follow_up_id)?;
                require_current(&follow_up, expected_version)?;
                let owner = crate::conversations::required_conversation(
                    &reads,
                    &follow_up.conversation_id,
                )?
                .owner()?;
                let target = steering_target(&reads, &follow_up)?;
                (follow_up, owner, target)
            };
            let steering = target
                .as_deref()
                .map(|_| PreparedSteering::prepare(&self.core))
                .transpose()?;
            let turn = self.prepare_follow_up_turn(&owner, &follow_up);
            let state = self.writer()?;
            persistence::recover_published(&state)?;
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let current = load_one(&transaction, follow_up_id)?;
            require_current(&current, expected_version)?;
            self.require_no_automatic_run(&transaction, |run| {
                run.is_turn_of(&current.conversation_id)
            })?;
            if steering_target(&transaction, &current)? != target {
                continue;
            }
            let steer = target.as_deref().zip(steering.as_ref());
            let (delivery, effect) =
                self.post_and_act(&state, &transaction, &current, submission_id, turn, steer)?;
            transaction.commit()?;
            crate::conversations::publish_changed(&state, &current.conversation_id)?;
            publish_follow_ups(&state, &current.conversation_id)?;
            self.apply_effect(state, effect)?;
            return Ok(delivery);
        }
        Err(WorkbenchError::Conflict(
            "The discussion's turn kept changing while this follow-up was prepared. Send it again."
                .into(),
        ))
    }

    /// Settles the discussion's follow-ups after the worker of `run_id` finished (its outcome is
    /// committed); called by that worker, which is still counted as the discussion's turn until
    /// `phase` is settled. Nothing happens while another turn of the discussion is in progress
    /// (its own end settles them). Otherwise a completed run delivers the first waiting
    /// follow-up, and any other outcome holds every waiting one; `stopped` says the worker was
    /// told to stop, so a run that completed anyway counts as stopped. A failure is logged with
    /// its code only; the follow-ups then stay as stored and are held at the next start.
    pub(crate) fn settle_follow_ups(&self, run_id: &str, stopped: bool, phase: &WorkerPhase) {
        if !stopped && let Err(error) = self.resume_conversation_question_answers(run_id) {
            crate::diagnostics_log::warning(
                "agent.questions",
                format_args!("retained answers await continuation ({})", error.code()),
            );
        }
        if let Err(error) = self.deliver_or_hold(run_id, stopped, phase) {
            crate::diagnostics_log::warning(
                "agent.follow_ups",
                format_args!(
                    "follow-ups after run {run_id} were not settled ({})",
                    error.code()
                ),
            );
        }
        phase.settled();
    }

    /// Settles what the end of `run_id` releases: the discussion's turn (unless the run is an ask
    /// beside it), then its ask lane. A turn lane that held its follow-ups leaves the ask lane
    /// alone: the follow-ups it held include the asks that waited for it.
    fn deliver_or_hold(
        &self,
        run_id: &str,
        stopped: bool,
        phase: &WorkerPhase,
    ) -> Result<(), WorkbenchError> {
        let side_ask = super::asks::is_ask(&*self.core.reads()?, run_id)?;
        // An automatic fix of a validator's problems comes first (SPEC-031 D44; never after an
        // ask, which is no Request edit); a waiting follow-up preempts it, and a fix that starts
        // holds the turn, so the follow-ups wait for it below. A fix that cannot start leaves the
        // proposal for review.
        if let Err(error) = self.start_validator_correction(run_id, stopped) {
            crate::diagnostics_log::warning(
                "agent.corrections",
                format_args!("no automatic fix followed run {run_id} ({})", error.code()),
            );
        }
        // A turn that failed for a passing reason before any output runs again on its own
        // (`retries`) unless a follow-up already waited; a retry that starts holds the turn, so the
        // follow-ups wait for it below.
        if let Err(error) = self.start_automatic_retry(run_id, stopped) {
            crate::diagnostics_log::warning(
                "agent.retries",
                format_args!(
                    "no automatic retry followed run {run_id} ({})",
                    error.code()
                ),
            );
        }
        if !side_ask && self.settle_lane(run_id, stopped, phase, Lane::Turn)? == Settled::Held {
            return Ok(());
        }
        self.settle_lane(run_id, stopped, phase, Lane::Ask)?;
        Ok(())
    }

    /// Settles one lane of the discussion's follow-ups after `run_id` ended. Nothing happens
    /// while the lane is busy: another turn of the discussion is in progress (the turn lane), or
    /// another ask (the ask lane); its own end settles them. Otherwise a run of the lane that did
    /// not complete holds the lane's waiting follow-ups with the reason, and else the first one is
    /// delivered. The turn lane's follow-ups are every waiting one except, while an ask is in
    /// progress, the asks that wait for it; the ask lane's are the waiting asks, which an ended
    /// run that was no ask never holds.
    fn settle_lane(
        &self,
        run_id: &str,
        stopped: bool,
        phase: &WorkerPhase,
        lane: Lane,
    ) -> Result<Settled, WorkbenchError> {
        for _ in 0..DELIVERY_ATTEMPTS {
            // Decided under the writer, so a follow-up queued meanwhile is either seen here or
            // finds this worker settled and no turn: every outcome settles `phase` before the
            // writer is released. Settled later, a follow-up queued in between would still count
            // this ended worker as the discussion's turn (or ask) and wait for nobody.
            let settled = |outcome: Settled| -> Result<Settled, WorkbenchError> {
                phase.settled();
                Ok(outcome)
            };
            let (first, owner, only, after_failure) = {
                let state = self.writer()?;
                // A closing workbench delivers and holds nothing; the next open holds what waits.
                if self.agents.is_closing() {
                    return settled(Settled::Waiting);
                }
                let connection = &state.store.connection;
                let Some(run) = persistence::load(connection, run_id)? else {
                    return settled(Settled::Waiting);
                };
                // The run's end returned or held the follow-ups it was sending.
                publish_follow_ups(&state, &run.conversation_id)?;
                let Some(only) =
                    self.lane_follow_ups(connection, &run.conversation_id, run_id, lane)?
                else {
                    return settled(Settled::Waiting);
                };
                let Some(first) = first_waiting(connection, &run.conversation_id, only)? else {
                    return settled(Settled::Waiting);
                };
                let held_by_run = match lane {
                    Lane::Turn => true,
                    Lane::Ask => super::asks::was_ask(connection, run_id)?,
                };
                if held_by_run && let Some(reason) = hold_reason(connection, &run, stopped)? {
                    hold_waiting(&state, &run.conversation_id, reason, None, only)?;
                    return settled(Settled::Held);
                }
                let after_failure = held_by_run && run.status == AgentRunStatus::Failed;
                (first, run.owner()?, only, after_failure)
            };
            let turn = self.prepare_follow_up_turn(&owner, &first);
            let state = self.writer()?;
            if self.agents.is_closing() {
                return settled(Settled::Waiting);
            }
            persistence::recover_published(&state)?;
            let conversation_id = first.conversation_id.as_str();
            if self.lane_follow_ups(&state.store.connection, conversation_id, run_id, lane)?
                != Some(only)
            {
                continue;
            }
            match first_waiting(&state.store.connection, conversation_id, only)? {
                None => return settled(Settled::Waiting),
                // Changed while its turn was prepared: prepare the current one.
                Some(current) if current.version != first.version || current.id != first.id => {
                    continue;
                }
                Some(_) => {}
            }
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let submission_id = uuid::Uuid::new_v4().to_string();
            match self.post_and_act(&state, &transaction, &first, &submission_id, turn, None) {
                Ok((_, effect)) => {
                    if after_failure {
                        transaction.execute(
                            &format!(
                                "UPDATE agent_runs SET snapshot=json_set(snapshot,'{FAILURE_FOLLOW_UP_KEY}',?2) WHERE id=?1"
                            ),
                            params![submission_id, run_id],
                        )?;
                    }
                    transaction.commit()?;
                    crate::conversations::publish_changed(&state, conversation_id)?;
                    publish_follow_ups(&state, conversation_id)?;
                    // A started turn now holds the discussion; a queued job settles the rest
                    // when its own run ends.
                    phase.settled();
                    self.apply_effect(state, effect)?;
                    return Ok(Settled::Delivered);
                }
                Err(refusal) => {
                    drop(transaction);
                    hold_waiting(
                        &state,
                        conversation_id,
                        FollowUpHoldReason::DeliveryRefused,
                        Some(&refusal.to_string()),
                        only,
                    )?;
                    return settled(Settled::Held);
                }
            }
        }
        Err(WorkbenchError::Conflict(
            "The first follow-up changed repeatedly while its delivery was prepared.".into(),
        ))
    }

    /// Which waiting follow-ups `lane` settles now that `run_id` ended: `None` while the lane is
    /// busy, else `Some(None)` for every mode or `Some(Some(mode))` for one.
    fn lane_follow_ups(
        &self,
        connection: &Connection,
        conversation_id: &str,
        run_id: &str,
        lane: Lane,
    ) -> Result<Option<Option<FollowUpMode>>, WorkbenchError> {
        Ok(match lane {
            Lane::Turn if self.has_turn(connection, conversation_id, Some(run_id))? => None,
            Lane::Turn if self.has_ask(connection, conversation_id, Some(run_id))? => {
                Some(Some(FollowUpMode::Agent))
            }
            Lane::Turn => Some(None),
            Lane::Ask if self.has_ask(connection, conversation_id, Some(run_id))? => None,
            Lane::Ask => Some(Some(FollowUpMode::Ask)),
        })
    }
    /// The turn of a follow-up, prepared without the writer as `submit_and_act` prepares one.
    fn prepare_follow_up_turn(
        &self,
        owner: &crate::conversations::DiscussionOwner,
        follow_up: &FollowUp,
    ) -> TurnPreparation {
        TurnPreparation::prepare(
            &self.core,
            capture::AdmissionContext::prepare_for_owner(&self.core, owner),
            follow_up.choice.clone(),
        )
    }

    /// Acts on `follow_up` inside the caller's open transaction. With `steer`, it is admitted as a
    /// steering request of that run under the follow-up's id and stays in the list as sending
    /// (delivery evidence posts it). Otherwise, or when that run ended, it is posted as the
    /// person's message, a turn is started or queued as its mode says, and it is removed. The run,
    /// job or steering identity is `submission_id`. Commits nothing; the caller commits, publishes
    /// and applies the effect.
    fn post_and_act(
        &self,
        state: &WriterSection<'_>,
        transaction: &Connection,
        follow_up: &FollowUp,
        submission_id: &str,
        turn: TurnPreparation,
        steer: Option<(&str, &PreparedSteering)>,
    ) -> Result<(FollowUpDelivery, Effect), WorkbenchError> {
        let conversation_id = follow_up.conversation_id.as_str();
        let delivery = |message_id: String, action| FollowUpDelivery {
            follow_up_id: follow_up.id.clone(),
            conversation_id: conversation_id.to_owned(),
            message_id,
            submission_id: submission_id.to_owned(),
            action,
        };
        // A source withdrawn while the follow-up waited refuses its delivery (REQ-252.2).
        excerpt_replies::require_sources(
            transaction,
            Some(conversation_id),
            &follow_up.excerpt_replies,
        )?;
        let mut reason = None;
        if let Some((target, prepared)) = steer {
            match steering::admit(transaction, prepared, target, submission_id, &follow_up.id)? {
                SteeringAdmission::Admitted => {
                    let action = SubmitAction::Steered {
                        run_id: target.to_owned(),
                    };
                    return Ok((
                        delivery(follow_up.id.clone(), action),
                        Effect::Steered(target.to_owned()),
                    ));
                }
                SteeringAdmission::Ended => reason = Some(TurnStartReason::SteeringTargetEnded),
            }
        }
        let message_id = uuid::Uuid::new_v4().to_string();
        crate::conversations::post_attached_message(
            transaction,
            conversation_id,
            &message_id,
            &follow_up.body,
            Holder::FollowUp(&follow_up.id),
            &follow_up.attachments,
        )?;
        // Before the turn is admitted: its capture reads whose request the message posts.
        if let Some(person_id) = requested_by(transaction, &follow_up.id)? {
            crate::conversations::mark_requested_by(transaction, &message_id, &person_id)?;
        }
        let message_version =
            crate::conversations::required_conversation(transaction, conversation_id)?
                .message_version;
        let acted = self.act(
            state,
            transaction,
            submission_id,
            (conversation_id, &message_id, message_version),
            follow_up.mode.intent(),
            None,
            Some(turn),
        )?;
        let (action, effect) = started_or_queued(acted, reason);
        transaction.execute(
            "DELETE FROM discussion_follow_ups WHERE id=?1",
            [&follow_up.id],
        )?;
        Ok((delivery(message_id, action), effect))
    }

    /// Whether the discussion has its own turn that follow-ups wait for, other than `except`: a
    /// run of the discussion's turn ([`super::DISCUSSION_TURN`]) in
    /// progress, or the worker of one that has not settled the follow-ups yet. Lock order: the caller holds the writer; the
    /// lifecycle map is taken last and released before reading which worker runs count.
    pub(super) fn has_turn(
        &self,
        connection: &Connection,
        conversation_id: &str,
        except: Option<&str>,
    ) -> Result<bool, WorkbenchError> {
        let running: bool = connection.query_row(
            &format!(
                "SELECT EXISTS(SELECT 1 FROM agent_runs r WHERE r.conversation_id=?1 AND r.id IS NOT ?2
                 AND {} AND {})",
                super::ACTIVE_RUN,
                super::DISCUSSION_TURN
            ),
            params![conversation_id, except],
            |row| row.get(0),
        )?;
        if running {
            return Ok(true);
        }
        let unsettled: Vec<(String, bool)> = crate::execution::recover_lock(&self.agents.active)
            .iter()
            .filter(|(id, run)| {
                run.conversation_id == conversation_id
                    && Some(id.as_str()) != except
                    && !run.worker.is_finished()
                    && run.phase.awaits_settlement()
            })
            .filter(|(_, run)| matches!(run.lane, RunLane::Turn | RunLane::Worker))
            .map(|(id, run)| (id.clone(), run.lane == RunLane::Worker))
            .collect();
        for (run_id, editing_worker) in unsettled {
            if !editing_worker || super::is_discussion_turn(connection, &run_id)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether an ask of the discussion other than `except` is in progress, which a new ask waits
    /// for (`agent::asks`): an ask beside the turn or a discussion turn that answers only, or the
    /// worker of one that has not settled the follow-ups yet. Lock order as [`Self::has_turn`].
    fn has_ask(
        &self,
        connection: &Connection,
        conversation_id: &str,
        except: Option<&str>,
    ) -> Result<bool, WorkbenchError> {
        if super::asks::in_progress(connection, conversation_id, except)? {
            return Ok(true);
        }
        let unsettled: Vec<(String, bool)> = crate::execution::recover_lock(&self.agents.active)
            .iter()
            .filter(|(id, run)| {
                run.conversation_id == conversation_id
                    && Some(id.as_str()) != except
                    && !run.worker.is_finished()
                    && run.phase.awaits_settlement()
                    && run.answer
                    && run.lane != RunLane::Companion
            })
            .map(|(id, run)| (id.clone(), run.lane != RunLane::Worker))
            .collect();
        for (run_id, own) in unsettled {
            if own || super::is_discussion_turn(connection, &run_id)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Asks the agent with a waiting or held follow-up at its displayed version, now: the
    /// follow-up becomes an ask (mode Ask), leaves the queue and runs at once, beside the
    /// discussion's turn when one is in progress (`agent::asks`). While another ask of the
    /// discussion is in progress it waits for that ask instead, as a waiting ask that the ask's
    /// end delivers. One transaction; a refusal (capacity, an untrusted project, …) keeps the
    /// follow-up as it was.
    ///
    /// Errors: `Conflict` for a changed follow-up or one being sent, `NotFound` for one sent or
    /// removed, and the refusals of an ask's admission.
    pub fn ask_follow_up_now(
        &self,
        follow_up_id: &str,
        expected_version: i64,
    ) -> Result<FollowUpAsked, WorkbenchError> {
        valid_id(follow_up_id)?;
        let submission_id = uuid::Uuid::new_v4().to_string();
        let _in_flight = self.agents.begin_submission(&submission_id);
        self.before_automatic_runs(|| {
            self.ask_follow_up_once(follow_up_id, expected_version, &submission_id)
        })
    }

    fn ask_follow_up_once(
        &self,
        follow_up_id: &str,
        expected_version: i64,
        submission_id: &str,
    ) -> Result<FollowUpAsked, WorkbenchError> {
        let (follow_up, owner) = {
            let reads = self.core.reads()?;
            let follow_up = load_one(&reads, follow_up_id)?;
            require_current(&follow_up, expected_version)?;
            let owner =
                crate::conversations::required_conversation(&reads, &follow_up.conversation_id)?
                    .owner()?;
            (follow_up, owner)
        };
        let turn = self.prepare_follow_up_turn(&owner, &follow_up);
        let state = self.writer()?;
        persistence::recover_published(&state)?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let mut current = load_one(&transaction, follow_up_id)?;
        require_current(&current, expected_version)?;
        let conversation_id = current.conversation_id.clone();
        self.require_no_automatic_run(&transaction, |run| run.is_turn_of(&conversation_id))?;
        if self.has_ask(&transaction, &conversation_id, None)? {
            transaction.execute(
                "UPDATE discussion_follow_ups SET mode='Ask',hold_reason=NULL,hold_detail=NULL,
                     version=version+1 WHERE id=?1",
                [follow_up_id],
            )?;
            transaction.commit()?;
            publish_follow_ups(&state, &conversation_id)?;
            return Ok(FollowUpAsked::Waiting {
                follow_up_id: follow_up_id.to_owned(),
            });
        }
        current.mode = FollowUpMode::Ask;
        let (delivery, effect) =
            self.post_and_act(&state, &transaction, &current, submission_id, turn, None)?;
        transaction.commit()?;
        crate::conversations::publish_changed(&state, &conversation_id)?;
        publish_follow_ups(&state, &conversation_id)?;
        self.apply_effect(state, effect)?;
        Ok(FollowUpAsked::Sent(delivery))
    }
}

/// What [`Workbench::ask_follow_up_now`] did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum FollowUpAsked {
    /// Posted as the person's message and asked now.
    Sent(FollowUpDelivery),
    /// Kept as a waiting ask: another ask of the discussion is in progress, and its end
    /// delivers this one.
    Waiting { follow_up_id: String },
}

/// The lanes of a discussion's follow-ups: what waits for its turn, and the asks that wait for
/// an ask in progress (`agent::asks`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lane {
    Turn,
    Ask,
}

/// What settling one lane did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Settled {
    /// Nothing to deliver now, or the lane is busy.
    Waiting,
    /// The lane's waiting follow-ups were held (the run did not complete, or delivery was refused).
    Held,
    /// The lane's first waiting follow-up was posted and acted on.
    Delivered,
}

/// Whether a waiting follow-up of `mode` waits for the discussion's turn: every message except an
/// ask while another ask is in progress, which waits for that ask.
fn waits_for_turn(mode: FollowUpMode, ask_busy: bool) -> bool {
    mode == FollowUpMode::Agent || !ask_busy
}

/// The running turn Send now hands `follow_up` to as a steer: the discussion's turn in progress;
/// for an ask only a turn that answers only itself, since an ask runs beside a work turn instead
/// of steering it (`agent::asks`).
fn steering_target(
    connection: &Connection,
    follow_up: &FollowUp,
) -> Result<Option<String>, WorkbenchError> {
    let Some(turn) = super::discussion_turn_id(connection, &follow_up.conversation_id)? else {
        return Ok(None);
    };
    if follow_up.mode == FollowUpMode::Ask && !super::asks::turn_answers_only(connection, &turn)? {
        return Ok(None);
    }
    Ok(Some(turn))
}

/// Holds every waiting follow-up after a restart, before any interface or worker runs: nothing
/// is sent automatically after the app was closed (the caller publishes nothing; no one listens
/// yet).
pub(crate) fn hold_after_restart(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute(
        "UPDATE discussion_follow_ups SET hold_reason='Restarted',version=version+1 WHERE hold_reason IS NULL",
        [],
    )?;
    Ok(())
}

/// Publishes `FollowUpsChanged` for the discussion's committed follow-up version, if it ever had
/// follow-ups.
pub(crate) fn publish_follow_ups(
    state: &WriterSection<'_>,
    conversation_id: &str,
) -> Result<(), WorkbenchError> {
    let version = state
        .store
        .connection
        .query_row(
            "SELECT version FROM discussion_follow_up_versions WHERE conversation_id=?1",
            [conversation_id],
            |row| row.get::<_, i64>(0),
        )
        .optional();
    if let Ok(None) = version {
        return Ok(());
    }
    state.publish(ChangeKind::committed(
        version.map(Option::unwrap_or_default),
        |version| ChangeKind::FollowUpsChanged {
            conversation_id: conversation_id.to_owned(),
            version,
        },
    ))?;
    let (specification_id, project_id): (Option<String>, Option<String>) =
        state.store.connection.query_row(
            "SELECT specification_id,project_id FROM conversations WHERE id=?1",
            [conversation_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
    let owner = crate::conversations::DiscussionOwner::from_columns(
        specification_id.as_deref(),
        project_id.as_deref(),
    )?;
    crate::conversations::publish_groups(state, &owner, Some(conversation_id))
}

/// Keeps `body` as a follow-up row of its own in `conversation_id` inside the caller's
/// transaction, for the message of `requested_by` (another person) the owner's agent takes while
/// its turn runs (SPEC-018 REQ-115.7, `agent::requests`). A row of its own like every follow-up,
/// so a steer can carry it; the turn it starts when posted is capped as that person's request.
/// Refused like a queued follow-up: too many follow-ups or too much text.
pub(super) fn keep_for_turn(
    connection: &Connection,
    conversation_id: &str,
    body: &str,
    mode: FollowUpMode,
    requested_by: &str,
) -> Result<String, WorkbenchError> {
    if load_all(connection, conversation_id)?.len() >= MAX_FOLLOW_UPS {
        return Err(WorkbenchError::Limit(format!(
            "A discussion keeps at most {MAX_FOLLOW_UPS} follow-ups. Send or remove one first."
        )));
    }
    require_size(body)?;
    let id = uuid::Uuid::new_v4().to_string();
    connection.execute(
        "INSERT INTO discussion_follow_ups(id,conversation_id,body,mode,choice,requested_by)
         VALUES(?1,?2,?3,?4,NULL,?5)",
        params![id, conversation_id, body, mode.stored(), requested_by],
    )?;
    Ok(id)
}

/// The stored outcome of `request`'s identity: a follow-up receipt, or the submission receipt of
/// a call that submitted now. A reuse with other content is refused.
fn replayed(
    connection: &Connection,
    request: &FollowUpRequest,
    submission: &SubmitRequest,
) -> Result<Option<FollowUpReceipt>, WorkbenchError> {
    if let Some(receipt) =
        stored_follow_up_receipt(connection, &request.submission_id, &request.content_digest)?
    {
        let same_draft = matches!(&receipt, FollowUpReceipt::Queued { draft_id, .. } if *draft_id == request.draft_id);
        if !same_draft {
            return Err(WorkbenchError::InvalidInput(
                "Submission reused with different content. Use a new submission identity for new text.".into(),
            ));
        }
        return Ok(Some(receipt));
    }
    Ok(stored_receipt(connection, submission)?
        .map(|receipt| FollowUpReceipt::Submitted { receipt }))
}

/// The immutable acknowledgement of a queued message, independent of its current draft head.
fn stored_follow_up_receipt(
    connection: &Connection,
    submission_id: &str,
    content_digest: &str,
) -> Result<Option<FollowUpReceipt>, WorkbenchError> {
    let stored = connection
        .query_row(
            "SELECT content_digest,receipt FROM discussion_follow_up_receipts WHERE submission_id=?1",
            [submission_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()?;
    if let Some((digest, receipt)) = stored {
        let receipt: FollowUpReceipt = serde_json::from_str(&receipt)?;
        if digest != content_digest {
            return Err(WorkbenchError::InvalidInput(
                "Submission reused with different content. Use a new submission identity for new text.".into(),
            ));
        }
        return Ok(Some(receipt));
    }
    Ok(None)
}

fn require_size(body: &str) -> Result<(), WorkbenchError> {
    if body.len() > MAX_FOLLOW_UP_BYTES {
        return Err(WorkbenchError::Limit(
            "A follow-up holds at most 64 KiB, as a message does. Send the waiting one first."
                .into(),
        ));
    }
    Ok(())
}

/// Refuses a follow-up changed since `expected`, or being sent.
fn require_current(follow_up: &FollowUp, expected: i64) -> Result<(), WorkbenchError> {
    if follow_up.version != expected {
        return Err(WorkbenchError::Conflict(
            "This follow-up changed. Review it again.".into(),
        ));
    }
    if matches!(
        follow_up.state,
        FollowUpState::Sending | FollowUpState::Sent
    ) {
        return Err(steering::sending_refusal());
    }
    Ok(())
}

/// Why the end of `run` holds the waiting follow-ups, or `None` to deliver the first one.
fn hold_reason(
    connection: &Connection,
    run: &super::AgentRun,
    stopped: bool,
) -> Result<Option<FollowUpHoldReason>, WorkbenchError> {
    Ok(match run.status {
        AgentRunStatus::Completed if stopped => Some(FollowUpHoldReason::TurnStopped),
        AgentRunStatus::Completed => {
            let unanswered: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM agent_question_drafts d WHERE d.run_id=?1
                     AND json_extract(d.request,'$.is_async_message')
                     AND NOT EXISTS(SELECT 1 FROM agent_answers a WHERE a.run_id=d.run_id AND a.request_id=d.request_id))",
                [&run.run_id],
                |row| row.get(0),
            )?;
            unanswered.then_some(FollowUpHoldReason::QuestionPending)
        }
        AgentRunStatus::Stopped => Some(FollowUpHoldReason::TurnStopped),
        // A failed turn is followed by the first follow-up, whose turn also carries the message
        // the failed turn did not answer, when the failure may pass and the turn did not already
        // follow a failure (an automatic retry, or a follow-up delivered after one).
        AgentRunStatus::Failed => {
            let passing = run
                .failure_kind
                .is_some_and(super::RunFailureKind::delivers_follow_up);
            let chained: bool = connection.query_row(
                &format!(
                    "SELECT json_type(snapshot,'{}') IS NOT NULL OR json_type(snapshot,'{FAILURE_FOLLOW_UP_KEY}') IS NOT NULL
                     FROM agent_runs WHERE id=?1",
                    super::retries::AUTOMATIC_RETRY_KEY
                ),
                [&run.run_id],
                |row| row.get(0),
            )?;
            (!passing || chained).then_some(FollowUpHoldReason::TurnFailed)
        }
        // A run still recorded as in progress could not record its outcome.
        AgentRunStatus::Interrupted
        | AgentRunStatus::Preparing
        | AgentRunStatus::Running
        | AgentRunStatus::WaitingForAnswers
        | AgentRunStatus::Applying
        | AgentRunStatus::Queued => Some(FollowUpHoldReason::TurnFailed),
    })
}

/// Holds every waiting follow-up of the discussion with `reason` in its own transaction on the
/// section's writer, then publishes.
fn hold_waiting(
    state: &WriterSection<'_>,
    conversation_id: &str,
    reason: FollowUpHoldReason,
    detail: Option<&str>,
    only: Option<FollowUpMode>,
) -> Result<(), WorkbenchError> {
    state.store.connection.execute(
        "UPDATE discussion_follow_ups SET hold_reason=?2,hold_detail=?3,version=version+1
         WHERE conversation_id=?1 AND hold_reason IS NULL AND (?4 IS NULL OR mode=?4) AND id NOT IN
             (SELECT message_id FROM agent_steering WHERE status IN ('Queued','Sending'))",
        params![
            conversation_id,
            stored_reason(reason),
            detail,
            only.map(FollowUpMode::stored)
        ],
    )?;
    publish_follow_ups(state, conversation_id)
}

fn stored_reason(reason: FollowUpHoldReason) -> &'static str {
    match reason {
        FollowUpHoldReason::TurnStopped => "TurnStopped",
        FollowUpHoldReason::TurnFailed => "TurnFailed",
        FollowUpHoldReason::QuestionPending => "QuestionPending",
        FollowUpHoldReason::Restarted => "Restarted",
        FollowUpHoldReason::DeliveryRefused => "DeliveryRefused",
    }
}

/// The discussion's committed follow-up version; 0 before its first follow-up.
fn version(connection: &Connection, conversation_id: &str) -> Result<i64, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT version FROM discussion_follow_up_versions WHERE conversation_id=?1",
            [conversation_id],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

/// The index of the column after [`columns`]: [`load_one`]'s position.
const POSITION_COLUMN: usize = 11;

/// The stored columns of a follow-up `f`, whether a steering request is sending it and whether it
/// was written to the provider.
fn columns() -> String {
    format!(
        "f.id,f.conversation_id,f.body,f.mode,f.choice,f.hold_reason,f.hold_detail,f.created_at,f.version,{},{}",
        steering::SENDING_FOLLOW_UP,
        steering::SENT_FOLLOW_UP
    )
}

/// A follow-up row before its position is known.
type Row = (
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    i64,
    bool,
    bool,
);

fn read_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
        row.get(8)?,
        row.get(9)?,
        row.get(10)?,
    ))
}

/// Decodes a stored row; a value outside the schema is an error, never a default.
fn decode(row: Row, position: i64) -> Result<FollowUp, WorkbenchError> {
    let (
        id,
        conversation_id,
        body,
        mode,
        choice,
        reason,
        detail,
        created_at,
        version,
        sending,
        sent,
    ) = row;
    let mode = FollowUpMode::from_stored(&mode)?;
    let state = match reason {
        _ if sent => FollowUpState::Sent,
        _ if sending => FollowUpState::Sending,
        None => FollowUpState::Waiting,
        Some(reason) => FollowUpState::Held {
            reason: serde_json::from_value(serde_json::Value::String(reason))?,
            detail,
        },
    };
    Ok(FollowUp {
        id,
        conversation_id,
        position,
        body,
        mode,
        choice: choice
            .map(|choice| serde_json::from_str(&choice))
            .transpose()?,
        created_at,
        version,
        state,
        attachments: Vec::new(),
        excerpt_replies: Vec::new(),
        viewer_contexts: Vec::new(),
    })
}

fn load_all(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Vec<FollowUp>, WorkbenchError> {
    let mut query = connection.prepare(&format!(
        "SELECT {} FROM discussion_follow_ups f WHERE f.conversation_id=?1 ORDER BY f.ordinal",
        columns()
    ))?;
    let rows = query
        .query_map([conversation_id], read_row)?
        .collect::<Result<Vec<_>, _>>()?;
    let mut follow_ups = rows
        .into_iter()
        .zip(1..)
        .map(|(row, position)| decode(row, position))
        .collect::<Result<Vec<_>, _>>()?;
    let ids: Vec<String> = follow_ups.iter().map(|item| item.id.clone()).collect();
    let mut attachments =
        crate::attachments::list_many(connection, crate::attachments::HolderKind::FollowUp, &ids)?;
    let mut replies =
        excerpt_replies::list_many(connection, crate::attachments::HolderKind::FollowUp, &ids)?;
    for follow_up in &mut follow_ups {
        follow_up.attachments = attachments.remove(&follow_up.id).unwrap_or_default();
        follow_up.excerpt_replies = replies.remove(&follow_up.id).unwrap_or_default();
        follow_up.viewer_contexts =
            crate::plugins::ask_context::labels(connection, Holder::FollowUp(&follow_up.id))?;
    }
    Ok(follow_ups)
}

fn load_one(connection: &Connection, follow_up_id: &str) -> Result<FollowUp, WorkbenchError> {
    let row = connection
        .query_row(
            &format!(
                "SELECT {},(SELECT COUNT(*) FROM discussion_follow_ups e
                     WHERE e.conversation_id=f.conversation_id AND e.ordinal<=f.ordinal)
                 FROM discussion_follow_ups f WHERE f.id=?1",
                columns()
            ),
            [follow_up_id],
            // The position follows the stored columns (`columns`, read by `read_row`).
            |row| Ok((read_row(row)?, row.get::<_, i64>(POSITION_COLUMN)?)),
        )
        .optional()?
        .ok_or_else(|| {
            WorkbenchError::NotFound("This follow-up was already sent or removed.".into())
        })?;
    let mut follow_up = decode(row.0, row.1)?;
    follow_up.attachments = crate::attachments::list(connection, Holder::FollowUp(&follow_up.id))?;
    follow_up.excerpt_replies = excerpt_replies::list(connection, Holder::FollowUp(&follow_up.id))?;
    follow_up.viewer_contexts =
        crate::plugins::ask_context::labels(connection, Holder::FollowUp(&follow_up.id))?;
    Ok(follow_up)
}

/// Whether a follow-up waits for the discussion's turn.
pub(super) fn any_waiting(
    connection: &Connection,
    conversation_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(first_waiting(connection, conversation_id, None)?.is_some())
}

/// The first waiting follow-up, of mode `only` when given.
fn first_waiting(
    connection: &Connection,
    conversation_id: &str,
    only: Option<FollowUpMode>,
) -> Result<Option<FollowUp>, WorkbenchError> {
    Ok(load_all(connection, conversation_id)?
        .into_iter()
        .find(|follow_up| {
            follow_up.state == FollowUpState::Waiting
                && only.is_none_or(|mode| follow_up.mode == mode)
        }))
}

#[cfg(test)]
#[path = "follow_ups_tests.rs"]
mod tests;
