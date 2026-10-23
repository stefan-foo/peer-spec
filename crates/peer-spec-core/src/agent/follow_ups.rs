//! A discussion's follow-ups: messages a person writes while the discussion's own agent turn runs,
//! kept in order until that turn ends (SPEC-008 D42). The list is durable and owned here, never by
//! an interface, so every interface (and later every peer of a shared discussion) sees the same
//! messages waiting.
//!
//! - **Queue** ([`Workbench::queue_follow_up`]) takes a saved reply-draft revision in one
//!   transaction, idempotently by its submission identity like `submit_and_act`: the text and
//!   attachments move into the list and the draft is cleared as a submission clears it. Text with
//!   the same mode and choice as the last waiting follow-up is appended to it after a blank line,
//!   its attachments after that follow-up's while they stay within a message's limits, so what is
//!   shown is exactly what will be posted. When the discussion has neither a turn nor waiting
//!   follow-ups, the call is a plain `submit_and_act` and its receipt says so. A composer steer
//!   (`steer`) is queued as its own row and handed to the running turn in the same transaction,
//!   as Steer now on that row would; with no turn running it is submitted now.
//! - **Delivery**: when a run of the discussion ends and its worker has finished, the worker
//!   settles the list ([`Workbench::settle_follow_ups`]), decided by the run's committed status,
//!   never by timing. A completed run posts the first waiting follow-up and acts on it as
//!   `submit_and_act` would; the rest wait for that turn. A stopped or failed run, a completed run
//!   that left an agent question unanswered, and a restart hold every waiting follow-up with the
//!   reason; a refused delivery holds them with the refusal. Held follow-ups are only ever sent by
//!   the person.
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
    AgentActionIntent, AgentChoice, AgentRunStatus, TurnPreparation, WorkerPhase, capture,
    persistence,
    steering::{self, PreparedSteering, SteeringAdmission},
    submission::{
        Effect, SubmitAction, SubmitReceipt, SubmitRequest, TurnStartReason, started_or_queued,
        stored_receipt,
    },
};
use crate::attachments::{Attachment, Holder};
use crate::conversations::{ComposerRecipient, Draft, valid_id};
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
/// The most text one follow-up holds: what a person's message may hold, since it is posted as one.
const MAX_FOLLOW_UP_BYTES: usize = 64 * 1024;
/// Delivery attempts after the first waiting follow-up changed while its turn was prepared.
const DELIVERY_ATTEMPTS: usize = 4;

/// Schema 12 → 13: the follow-up tables, inside the caller's upgrade transaction.
pub(crate) fn upgrade_to_13(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(SCHEMA)?;
    Ok(())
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
    /// The turn it waited for failed, or could not record its outcome.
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
    /// instead of keeping it until the turn ends. It is still a row of its own, never appended,
    /// so a confirmed cancel returns it to the list and the turn's end delivers it.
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
    /// The text waits as `follow_up_id`; `appended` when it joined the last waiting follow-up.
    Queued {
        submission_id: String,
        draft_id: String,
        draft_revision: i64,
        conversation_id: String,
        follow_up_id: String,
        appended: bool,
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
    /// the draft.
    pub fn queue_follow_up(
        &self,
        request: FollowUpRequest,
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
                        super::discussion_turn_id(&reads, &conversation_id)?
                    }
                    _ => None,
                }
            };
            let steering = target
                .map(|target| {
                    PreparedSteering::prepare(&self.core, &target)
                        .map(|prepared| (target, prepared))
                })
                .transpose()?;
            let committed = {
                let _in_flight = self.agents.begin_submission(&request.submission_id);
                self.commit_follow_up(&request, &submission, steering.as_ref())?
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
                receipt: self.submit_and_act(submission)?,
            }),
        }
    }

    /// The queue transaction. `steering` is the turn a steer was prepared for.
    fn commit_follow_up(
        &self,
        request: &FollowUpRequest,
        submission: &SubmitRequest,
        steering: Option<&(String, PreparedSteering)>,
    ) -> Result<Committed, WorkbenchError> {
        let state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if let Some(receipt) = replayed(&transaction, request, submission)? {
            return Ok(Committed::Queued(receipt));
        }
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
        let follow_ups = load_all(&transaction, &conversation_id)?;
        let turn = super::discussion_turn_id(&transaction, &conversation_id)?;
        if request.steer && turn.as_ref() != steering.map(|(target, _)| target) {
            return Ok(Committed::TurnChanged);
        }
        let waiting = follow_ups
            .iter()
            .any(|follow_up| follow_up.state == FollowUpState::Waiting);
        if (request.steer && turn.is_none())
            || (!waiting && !self.has_turn(&transaction, &conversation_id, None)?)
        {
            return Ok(Committed::SubmitNow);
        }
        let conversation =
            crate::conversations::required_conversation(&transaction, &conversation_id)?;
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
        let attachments = crate::attachments::list(
            &transaction,
            Holder::Draft {
                draft_id: &request.draft_id,
                revision: request.draft_revision,
            },
        )?;
        // Attachments that would take the last follow-up over a message's limits make a row of
        // their own instead.
        let (follow_up_id, appended) = match follow_ups.last() {
            Some(last)
                if !request.steer
                    && last.state == FollowUpState::Waiting
                    && last.mode == mode
                    && last.choice == request.choice
                    && crate::attachments::fits(&last.attachments, &attachments) =>
            {
                let joined = match (last.body.trim().is_empty(), body.trim().is_empty()) {
                    (_, true) => last.body.clone(),
                    (true, false) => body.clone(),
                    (false, false) => format!("{}\n\n{body}", last.body),
                };
                require_size(&joined)?;
                transaction.execute(
                    "UPDATE discussion_follow_ups SET body=?2,version=version+1 WHERE id=?1",
                    params![last.id, joined],
                )?;
                (last.id.clone(), true)
            }
            _ => {
                if follow_ups.len() >= MAX_FOLLOW_UPS {
                    return Err(WorkbenchError::Limit(format!(
                        "A discussion keeps at most {MAX_FOLLOW_UPS} follow-ups. Send or remove one first."
                    )));
                }
                require_size(&body)?;
                let id = uuid::Uuid::new_v4().to_string();
                let choice = request
                    .choice
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()?;
                transaction.execute(
                    "INSERT INTO discussion_follow_ups(id,conversation_id,body,mode,choice) VALUES(?1,?2,?3,?4,?5)",
                    params![id, conversation_id, body, mode.stored(), choice],
                )?;
                (id, false)
            }
        };
        crate::attachments::append(&transaction, Holder::FollowUp(&follow_up_id), &attachments)?;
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
            appended,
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
                let target = super::discussion_turn_id(&reads, &follow_up.conversation_id)?;
                (follow_up, owner, target)
            };
            let steering = target
                .as_deref()
                .map(|target| PreparedSteering::prepare(&self.core, target))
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
            if super::discussion_turn_id(&transaction, &current.conversation_id)? != target {
                continue;
            }
            let steer = target.as_deref().zip(steering.as_ref());
            let (delivery, effect) =
                self.post_and_act(&state, &transaction, &current, &submission_id, turn, steer)?;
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
    pub(super) fn settle_follow_ups(&self, run_id: &str, stopped: bool, phase: &WorkerPhase) {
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

    fn deliver_or_hold(
        &self,
        run_id: &str,
        stopped: bool,
        phase: &WorkerPhase,
    ) -> Result<(), WorkbenchError> {
        for _ in 0..DELIVERY_ATTEMPTS {
            // Decided under the writer, so a follow-up queued meanwhile is either seen here or
            // finds this worker settled and no turn.
            let (first, owner) = {
                let state = self.writer()?;
                // A closing workbench delivers and holds nothing; the next open holds what waits.
                if self.agents.is_closing() {
                    phase.settled();
                    return Ok(());
                }
                let connection = &state.store.connection;
                let Some(run) = persistence::load(connection, run_id)? else {
                    phase.settled();
                    return Ok(());
                };
                // The run's end returned or held the follow-ups it was sending.
                publish_follow_ups(&state, &run.conversation_id)?;
                if self.has_turn(connection, &run.conversation_id, Some(run_id))? {
                    phase.settled();
                    return Ok(());
                }
                let Some(first) = first_waiting(connection, &run.conversation_id)? else {
                    phase.settled();
                    return Ok(());
                };
                if let Some(reason) = hold_reason(connection, &run, stopped)? {
                    hold_waiting(&state, &run.conversation_id, reason, None)?;
                    phase.settled();
                    return Ok(());
                }
                (first, run.owner()?)
            };
            let turn = self.prepare_follow_up_turn(&owner, &first);
            let state = self.writer()?;
            if self.agents.is_closing() {
                phase.settled();
                return Ok(());
            }
            persistence::recover_published(&state)?;
            let conversation_id = first.conversation_id.as_str();
            if self.has_turn(&state.store.connection, conversation_id, Some(run_id))? {
                phase.settled();
                return Ok(());
            }
            match first_waiting(&state.store.connection, conversation_id)? {
                None => {
                    phase.settled();
                    return Ok(());
                }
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
                    transaction.commit()?;
                    crate::conversations::publish_changed(&state, conversation_id)?;
                    publish_follow_ups(&state, conversation_id)?;
                    // A started turn now holds the discussion; a queued job settles the rest
                    // when its own run ends.
                    phase.settled();
                    return self.apply_effect(state, effect);
                }
                Err(refusal) => {
                    drop(transaction);
                    hold_waiting(
                        &state,
                        conversation_id,
                        FollowUpHoldReason::DeliveryRefused,
                        Some(&refusal.to_string()),
                    )?;
                    phase.settled();
                    return Ok(());
                }
            }
        }
        Err(WorkbenchError::Conflict(
            "The first follow-up changed repeatedly while its delivery was prepared.".into(),
        ))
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
    /// run of the discussion's turn ([`super::DISCUSSION_TURN`]) in progress, or the worker of one
    /// that has not settled the follow-ups yet. Lock order: the caller holds the writer; the
    /// lifecycle map is taken last and released before reading which worker runs count.
    fn has_turn(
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
            .map(|(id, run)| (id.clone(), run.editing_worker))
            .collect();
        for (run_id, editing_worker) in unsettled {
            if !editing_worker || super::is_discussion_turn(connection, &run_id)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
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
/// transaction, for another person's message the owner's agent takes while its turn runs
/// (SPEC-018 REQ-115.7, `agent::requests`). Never appended to another row, so a steer can carry
/// it. Refused like a queued follow-up: too many follow-ups or too much text.
pub(super) fn keep_for_turn(
    connection: &Connection,
    conversation_id: &str,
    body: &str,
    mode: FollowUpMode,
) -> Result<String, WorkbenchError> {
    if load_all(connection, conversation_id)?.len() >= MAX_FOLLOW_UPS {
        return Err(WorkbenchError::Limit(format!(
            "A discussion keeps at most {MAX_FOLLOW_UPS} follow-ups. Send or remove one first."
        )));
    }
    require_size(body)?;
    let id = uuid::Uuid::new_v4().to_string();
    connection.execute(
        "INSERT INTO discussion_follow_ups(id,conversation_id,body,mode,choice) VALUES(?1,?2,?3,?4,NULL)",
        params![id, conversation_id, body, mode.stored()],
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
    let stored = connection
        .query_row(
            "SELECT content_digest,receipt FROM discussion_follow_up_receipts WHERE submission_id=?1",
            [&request.submission_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()?;
    if let Some((digest, receipt)) = stored {
        let receipt: FollowUpReceipt = serde_json::from_str(&receipt)?;
        let same_draft = matches!(&receipt, FollowUpReceipt::Queued { draft_id, .. } if *draft_id == request.draft_id);
        if digest != request.content_digest || !same_draft {
            return Err(WorkbenchError::InvalidInput(
                "Submission reused with different content. Use a new submission identity for new text.".into(),
            ));
        }
        return Ok(Some(receipt));
    }
    Ok(stored_receipt(connection, submission)?
        .map(|receipt| FollowUpReceipt::Submitted { receipt }))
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
    if follow_up.state == FollowUpState::Sending {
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
        // A run still recorded as in progress could not record its outcome.
        AgentRunStatus::Failed
        | AgentRunStatus::Interrupted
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
) -> Result<(), WorkbenchError> {
    state.store.connection.execute(
        "UPDATE discussion_follow_ups SET hold_reason=?2,hold_detail=?3,version=version+1
         WHERE conversation_id=?1 AND hold_reason IS NULL AND id NOT IN
             (SELECT message_id FROM agent_steering WHERE status IN ('Queued','Sending'))",
        params![conversation_id, stored_reason(reason), detail],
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

/// The stored columns of a follow-up `f`, and whether a steering request is sending it.
fn columns() -> String {
    format!(
        "f.id,f.conversation_id,f.body,f.mode,f.choice,f.hold_reason,f.hold_detail,f.created_at,f.version,{}",
        steering::SENDING_FOLLOW_UP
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
    ))
}

/// Decodes a stored row; a value outside the schema is an error, never a default.
fn decode(row: Row, position: i64) -> Result<FollowUp, WorkbenchError> {
    let (id, conversation_id, body, mode, choice, reason, detail, created_at, version, sending) =
        row;
    let mode = FollowUpMode::from_stored(&mode)?;
    let state = match reason {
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
    for follow_up in &mut follow_ups {
        follow_up.attachments = attachments.remove(&follow_up.id).unwrap_or_default();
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
            |row| Ok((read_row(row)?, row.get::<_, i64>(10)?)),
        )
        .optional()?
        .ok_or_else(|| {
            WorkbenchError::NotFound("This follow-up was already sent or removed.".into())
        })?;
    let mut follow_up = decode(row.0, row.1)?;
    follow_up.attachments = crate::attachments::list(connection, Holder::FollowUp(&follow_up.id))?;
    Ok(follow_up)
}

fn first_waiting(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<FollowUp>, WorkbenchError> {
    Ok(load_all(connection, conversation_id)?
        .into_iter()
        .find(|follow_up| follow_up.state == FollowUpState::Waiting))
}

#[cfg(test)]
#[path = "follow_ups_tests.rs"]
mod tests;
