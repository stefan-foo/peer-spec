//! The owner's side of requests to their agent and of steering with another person's message
//! (SPEC-018 REQ-115.3, .7, .8; design §5).
//!
//! - **Approve** ([`Workbench::approve_agent_request`]) starts the owner's agent on the other
//!   person's message itself, through the same admission as the owner's own Ask or Edit
//!   (`submit_and_act`), with the owner's model choice for that discussion. While the
//!   discussion's own turn runs, the message is kept as a follow-up instead ("From ‹Name›: …"),
//!   so it never steers by itself. "Without asking" takes the same path on receipt
//!   ([`Workbench::answer_agent_requests_without_asking`]), called by the share runtime and the
//!   replica follower after a request arrived; it is the only case where receiving a message
//!   runs a provider (REQ-115.8).
//! - **Decline** records the outcome; nothing runs.
//! - **Steer my agent** ([`Workbench::steer_agent_with_message`]) hands another person's message,
//!   prefixed with its author, to the running turn through Steer now (SPEC-016 REQ-110); when the
//!   turn takes no messages, or runs with Full access (frozen for the run, so another person's
//!   message never reaches it), it is kept as a follow-up and the result says why.
//!
//! A follow-up kept for another person's message names that person, and so does the message
//! that posts it, so the turn it starts is capped as their request
//! (`Access::for_another_persons_request`) and never takes the discussion's allowed commands.
//!
//! Each outcome is recorded with the message (`conversations::agent_requests`) and relayed to
//! the other people (`collaboration`, `agent-requests`). Stored rules belong to
//! `conversations::agent_requests`; this module only starts the owner's work.
use super::{
    AgentActionIntent, AgentChoice, TurnPreparation, capture,
    follow_ups::{self, FollowUpMode},
    persistence,
    steering::{self, PreparedSteering, SteeringAdmission},
    submission::{Effect, SubmitAction, started_or_queued},
};
use crate::conversations::agent_requests::{self, AgentRequestOutcome, PendingRequest};
use crate::conversations::{AddressedAction, valid_id};
use crate::people::{PersonId, PersonRef};
use crate::{Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;

/// What approving a request did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AgentRequestReceipt {
    /// The agent took the message: a turn started, or an edit was queued.
    Acted { action: SubmitAction },
    /// The agent was cooking in the discussion, so the message waits as a follow-up.
    AddedToFollowUps { follow_up_id: String },
}

/// What "Steer my agent" did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SteerWithMessage {
    /// The message went into the running turn `run_id`.
    Steered { run_id: String },
    /// The turn takes no messages now (`reason`); the message waits as a follow-up instead.
    AddedToFollowUps {
        follow_up_id: String,
        reason: String,
    },
}

/// The message that started the run `?1`, from its capture or, before that, its admission; NULL
/// when the run recorded none. Reading it parses the run's frozen input, so a query evaluates it
/// only where it needs it.
const TRIGGER_OF_RUN: &str = "COALESCE(
     (SELECT json_extract(c.manifest,'$.action.trigger_message_id') FROM agent_captures c WHERE c.run_id=?1),
     (SELECT json_extract(a.input,'$.manifest.action.trigger_message_id') FROM agent_admissions a WHERE a.run_id=?1))";

/// The message that started `run_id` ([`TRIGGER_OF_RUN`]); `None` when the run recorded none.
fn trigger_message_id(
    connection: &Connection,
    run_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(
        connection.query_row(&format!("SELECT {TRIGGER_OF_RUN}"), [run_id], |row| {
            row.get(0)
        })?,
    )
}

/// While the discussion's own turn runs, the ordinal of the message that started it: later
/// messages of other people may steer it. `None` while no turn runs or its trigger is unknown.
pub(crate) fn steerable_after_ordinal(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<i64>, WorkbenchError> {
    let Some(run_id) = super::discussion_turn_id(connection, conversation_id)? else {
        return Ok(None);
    };
    let Some(trigger) = trigger_message_id(connection, &run_id)? else {
        return Ok(None);
    };
    Ok(connection
        .query_row(
            "SELECT ordinal FROM messages WHERE conversation_id=?2 AND id=?1",
            [trigger.as_str(), conversation_id],
            |row| row.get(0),
        )
        .optional()?)
}

/// A run that ended without an answer (failed, stopped, interrupted) turns the request it
/// answered into "unfinished" when the owner had approved it, inside the transaction that saved
/// the run, so the requester sees that nothing follows. Any other trigger is left alone.
pub(super) fn record_unfinished(
    connection: &Connection,
    run_id: &str,
) -> Result<(), WorkbenchError> {
    if let Some(message_id) = trigger_message_id(connection, run_id)? {
        agent_requests::record_unfinished(connection, &message_id)?;
    }
    Ok(())
}

/// The request that `run_id` left unfinished, once recorded: the one the owner's devices relay to
/// the other people after the run's commit. The run's trigger is resolved only when its
/// discussion has an unfinished request, so publishing a run rarely reads its frozen input.
pub(super) fn unfinished_request(
    connection: &Connection,
    run_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(connection
        .query_row(
            &format!(
                "SELECT o.message_id FROM message_agent_outcomes o JOIN messages m ON m.id=o.message_id
                 WHERE o.outcome='unfinished'
                   AND m.conversation_id=(SELECT conversation_id FROM agent_runs WHERE id=?1)
                   AND o.message_id={TRIGGER_OF_RUN}"
            ),
            [run_id],
            |row| row.get(0),
        )
        .optional()?)
}

/// Why another person's agent cannot take a message now (SPEC-020 REQ-128.5): the composer's
/// To is refused or moved with it, and the To menu lists the agent disabled with it. Interfaces
/// word each reason; the person is named where the reason is about them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum RecipientUnavailable {
    /// The person is not one of this discussion's people, or only you read it.
    NotInDiscussion,
    /// The discussion has no second agent now (`agent::companion`).
    NoSecondAgent,
    /// The owner is not present now.
    Offline { person: PersonRef },
    /// The owner has not brought their agent into this discussion (SPEC-018 REQ-115.1).
    NotIntroduced { person: PersonRef },
}

/// Another person's agent the composer can offer, with why it cannot take a message now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PersonAgent {
    /// The agent's owner.
    pub person: PersonRef,
    pub unavailable: Option<RecipientUnavailable>,
}

/// Why `person`'s agent cannot take a message in a discussion now; `None` when it can. `shared`
/// says other people read the discussion. `conversation_id` is `None` for an unposted
/// discussion, where no agent is introduced yet. `present` is whether the owner is present: the
/// composer reads it from presence, while a submission does not judge it (presence is advisory
/// and lags; the request waits for its owner).
pub(crate) fn agent_unavailable(
    connection: &Connection,
    conversation_id: Option<&str>,
    shared: bool,
    person: &PersonRef,
    present: bool,
) -> Result<Option<RecipientUnavailable>, WorkbenchError> {
    if person.is_self || !shared {
        return Ok(Some(RecipientUnavailable::NotInDiscussion));
    }
    if !present {
        return Ok(Some(RecipientUnavailable::Offline {
            person: person.clone(),
        }));
    }
    let introduced = match conversation_id {
        Some(conversation_id) => {
            agent_requests::is_introduced(connection, conversation_id, &person.person_id())?
        }
        None => false,
    };
    Ok((!introduced).then(|| RecipientUnavailable::NotIntroduced {
        person: person.clone(),
    }))
}

/// Marks the just posted own message `message_id` as a request for `person_id`'s agent,
/// inside the submission's transaction. Refused while that agent cannot take a message
/// ([`agent_unavailable`]: your own person, a discussion only you read, an agent its owner
/// has not introduced here).
pub(super) fn mark_posted_request(
    transaction: &Connection,
    conversation_id: &str,
    message_id: &str,
    person_id: &str,
    action: AddressedAction,
) -> Result<(), WorkbenchError> {
    let person = crate::people::person_by_id(transaction, person_id)?;
    // A discussion visible to everyone is shared even while its sharing session is paused.
    let shared = crate::conversations::required_conversation(transaction, conversation_id)?
        .visibility
        .leaves_device();
    match agent_unavailable(transaction, Some(conversation_id), shared, &person, true)? {
        None => {}
        Some(RecipientUnavailable::NotIntroduced { person }) => {
            return Err(WorkbenchError::InvalidInput(format!(
                "{}'s agent is not in this discussion yet. {} has to bring it in first.",
                person.label, person.label
            )));
        }
        Some(_) => {
            return Err(WorkbenchError::InvalidInput(
                "That person's agent cannot be asked in this discussion.".into(),
            ));
        }
    }
    agent_requests::mark_request(transaction, message_id, action, &person.person_id())?;
    Ok(())
}

/// The text a follow-up or steer carries for another person's message.
fn from_author(label: &str, body: &str) -> String {
    format!("From {label}: {body}")
}

fn follow_up_mode(action: AddressedAction) -> FollowUpMode {
    match action {
        AddressedAction::Ask => FollowUpMode::Ask,
        AddressedAction::Edit => FollowUpMode::Agent,
    }
}

fn intent(action: AddressedAction) -> AgentActionIntent {
    match action {
        AddressedAction::Ask => AgentActionIntent::Answer,
        AddressedAction::Edit => AgentActionIntent::RequestEdit,
    }
}

/// The owner's model choice for `conversation_id` (its composer's), or `None` for Settings.
pub(super) fn discussion_choice(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<AgentChoice>, WorkbenchError> {
    Ok(
        crate::conversations::preferences::for_conversation(connection, conversation_id)?
            .model
            .map(|model| AgentChoice {
                model: model.model,
                reasoning_effort: model.reasoning_effort,
                integrations: None,
            }),
    )
}

impl Workbench {
    /// Approves another person's request for this device's agent (REQ-115.3): the agent starts
    /// on their message (or, while it cooks in the discussion, the message waits as a
    /// follow-up), the outcome is recorded and relayed. `seen_version` is the message version the
    /// owner read: its author may correct it until an agent answers, and the agent never starts
    /// on text the owner did not approve. Refused with `Conflict` for a message that is not a
    /// pending request for your agent (an answered one included) or is no longer `seen_version`.
    pub fn approve_agent_request(
        &self,
        message_id: &str,
        seen_version: i64,
    ) -> Result<AgentRequestReceipt, WorkbenchError> {
        self.approve_pending_request(message_id, Some(seen_version))
    }

    /// Approves the request `message_id` at `seen_version`, or at its current version when
    /// `None`: a start without asking, which the owner allowed for whatever its author sends.
    fn approve_pending_request(
        &self,
        message_id: &str,
        seen_version: Option<i64>,
    ) -> Result<AgentRequestReceipt, WorkbenchError> {
        valid_id(message_id)?;
        let (request, owner, choice) = {
            let reads = self.core.reads()?;
            let request = agent_requests::pending_request(&reads, message_id)?;
            let owner =
                crate::conversations::required_conversation(&reads, &request.conversation_id)?
                    .owner()?;
            let choice = discussion_choice(&reads, &request.conversation_id)?;
            (request, owner, choice)
        };
        let submission_id = uuid::Uuid::new_v4().to_string();
        let _in_flight = self.agents.begin_submission(&submission_id);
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
        let request: PendingRequest =
            agent_requests::pending_request(&transaction, &request.message_id)?;
        if seen_version.is_some_and(|seen| seen != request.version) {
            return Err(WorkbenchError::Conflict(
                "The request changed after you read it. Read it again before approving.".into(),
            ));
        }
        let conversation_id = request.conversation_id.as_str();
        crate::conversations::deletion::require_live(&transaction, conversation_id)?;
        let (receipt, effect) =
            if super::discussion_turn_id(&transaction, conversation_id)?.is_some() {
                let follow_up_id = follow_ups::keep_for_turn(
                    &transaction,
                    conversation_id,
                    &from_author(&request.author.label, &request.body),
                    follow_up_mode(request.action),
                    &request.author.id,
                )?;
                (
                    AgentRequestReceipt::AddedToFollowUps { follow_up_id },
                    Effect::None,
                )
            } else {
                let message_version =
                    crate::conversations::required_conversation(&transaction, conversation_id)?
                        .message_version;
                let acted = self.admit_turn(
                    &state,
                    &transaction,
                    &submission_id,
                    (conversation_id, &request.message_id, message_version),
                    intent(request.action),
                    None,
                    Some(turn),
                )?;
                let (action, effect) = started_or_queued(acted, None);
                (AgentRequestReceipt::Acted { action }, effect)
            };
        agent_requests::record_outcome(
            &transaction,
            &request.message_id,
            &PersonId::own(),
            AgentRequestOutcome::Approved,
        )?;
        transaction.commit()?;
        crate::conversations::publish_changed(&state, conversation_id)?;
        if matches!(receipt, AgentRequestReceipt::AddedToFollowUps { .. }) {
            super::publish_follow_ups(&state, conversation_id)?;
        }
        self.apply_effect(state, effect)?;
        self.relay_agent_outcome(&request.message_id);
        Ok(receipt)
    }

    /// Declines another person's request for this device's agent: nothing runs, and the others
    /// see "Declined". Refused like [`Self::approve_agent_request`].
    pub fn decline_agent_request(&self, message_id: &str) -> Result<(), WorkbenchError> {
        valid_id(message_id)?;
        {
            let state = self.writer()?;
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let request = agent_requests::pending_request(&transaction, message_id)?;
            agent_requests::record_outcome(
                &transaction,
                message_id,
                &PersonId::own(),
                AgentRequestOutcome::Declined,
            )?;
            transaction.commit()?;
            crate::conversations::publish_changed(&state, &request.conversation_id)?;
        }
        self.relay_agent_outcome(message_id);
        Ok(())
    }

    /// "Steer my agent" (REQ-115.7): hands another person's message in a discussion where this
    /// device's agent cooks to the running turn, as "From ‹Name›: …" through Steer now. When the
    /// turn takes no messages now, the message is kept as a follow-up and the result says why.
    /// Only a steer that reached the turn is recorded and relayed, so its author sees it.
    /// Refused with `Conflict` while the agent does not cook there, for your own message or an
    /// agent's, and for a message that already has an outcome.
    pub fn steer_agent_with_message(
        &self,
        message_id: &str,
    ) -> Result<SteerWithMessage, WorkbenchError> {
        valid_id(message_id)?;
        let (conversation_id, text, target, prepared) = {
            let reads = self.core.reads()?;
            let (conversation_id, _, text) = steerable_message(&reads, message_id)?;
            let target = super::discussion_turn_id(&reads, &conversation_id)?.ok_or_else(|| {
                WorkbenchError::Conflict("Your agent is not working in this discussion.".into())
            })?;
            let prepared = match steering::unavailable_reason(&reads, &target)? {
                Some(reason) => Err(reason),
                None => Ok(PreparedSteering::prepare(&self.core)?),
            };
            (conversation_id, text, target, prepared)
        };
        let request_id = uuid::Uuid::new_v4().to_string();
        let state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let (_, person_id, _) = steerable_message(&transaction, message_id)?;
        if super::discussion_turn_id(&transaction, &conversation_id)?.as_deref() != Some(&target) {
            return Err(WorkbenchError::Conflict(
                "Your agent's turn changed meanwhile. Choose Steer my agent again.".into(),
            ));
        }
        // Only a message written after the turn's own trigger may steer it, as the interface offers.
        let ordinal: i64 = transaction.query_row(
            "SELECT ordinal FROM messages WHERE id=?1",
            [message_id],
            |row| row.get(0),
        )?;
        if steerable_after_ordinal(&transaction, &conversation_id)?
            .is_none_or(|after| ordinal <= after)
        {
            return Err(WorkbenchError::Conflict(
                "This message came before your agent's turn started, so it cannot steer it.".into(),
            ));
        }
        let follow_up_id = follow_ups::keep_for_turn(
            &transaction,
            &conversation_id,
            &text,
            FollowUpMode::Ask,
            &person_id,
        )?;
        let result = match &prepared {
            Ok(prepared) => {
                match steering::admit(&transaction, prepared, &target, &request_id, &follow_up_id) {
                    Ok(SteeringAdmission::Admitted) => SteerWithMessage::Steered {
                        run_id: target.clone(),
                    },
                    Ok(SteeringAdmission::Ended) => {
                        return Err(WorkbenchError::Conflict(
                            "Your agent's turn just ended. Ask it again instead.".into(),
                        ));
                    }
                    // The turn takes no messages now (its reason): kept as a follow-up.
                    Err(WorkbenchError::Conflict(reason)) => SteerWithMessage::AddedToFollowUps {
                        follow_up_id: follow_up_id.clone(),
                        reason,
                    },
                    Err(error) => return Err(error),
                }
            }
            Err(reason) => SteerWithMessage::AddedToFollowUps {
                follow_up_id: follow_up_id.clone(),
                reason: reason.clone(),
            },
        };
        let steered = matches!(result, SteerWithMessage::Steered { .. });
        if steered {
            agent_requests::record_outcome(
                &transaction,
                message_id,
                &PersonId::own(),
                AgentRequestOutcome::Steered,
            )?;
        }
        transaction.commit()?;
        super::publish_follow_ups(&state, &conversation_id)?;
        if steered {
            crate::conversations::publish_changed(&state, &conversation_id)?;
            self.apply_effect(state, Effect::Steered(target))?;
            self.relay_agent_outcome(message_id);
        }
        Ok(result)
    }

    /// Runs this device's agent on every pending request in `specification_id` (and its
    /// project's discussions) whose author may talk to it without asking (REQ-115.3). Called after
    /// a request arrived, never from an interface. A request that cannot start stays pending for
    /// the owner's Approve or Decline; its failure is recorded so it is not started
    /// automatically again (also after a restart) and logged by error code only. A request
    /// answered meanwhile is not a failure.
    pub(crate) fn answer_agent_requests_without_asking(&self, specification_id: &str) {
        let pending = self
            .core
            .reads()
            .and_then(|reads| agent_requests::pending_without_asking(&reads, specification_id));
        let pending = match pending {
            Ok(pending) => pending,
            Err(error) => {
                crate::diagnostics_log::warning(
                    "agent.requests",
                    format_args!(
                        "Requests for your agent could not be read: {}",
                        error.code()
                    ),
                );
                return;
            }
        };
        for message_id in pending {
            let Err(error) = self.approve_pending_request(&message_id, None) else {
                continue;
            };
            match self.record_auto_start_failure(&message_id, &error) {
                Ok(true) => crate::diagnostics_log::warning(
                    "agent.requests",
                    format_args!("A request for your agent did not start: {}", error.code()),
                ),
                // Answered meanwhile: the request did not fail.
                Ok(false) => {}
                Err(record_error) => crate::diagnostics_log::warning(
                    "agent.requests",
                    format_args!(
                        "A request for your agent did not start: {}; recording it failed: {}",
                        error.code(),
                        record_error.code()
                    ),
                ),
            }
        }
    }

    /// Records through the writer that the request `message_id` did not start without asking
    /// (`error`); returns whether it recorded it (see
    /// [`agent_requests::record_auto_start_failure`]).
    fn record_auto_start_failure(
        &self,
        message_id: &str,
        error: &WorkbenchError,
    ) -> Result<bool, WorkbenchError> {
        let state = self.writer()?;
        agent_requests::record_auto_start_failure(&state.store.connection, message_id, error.code())
    }
}

/// Another person's human message that may steer this device's agent, as its discussion, its
/// person and the steering text; refused with `Conflict` for any other message and for one that already
/// has an outcome.
fn steerable_message(
    connection: &Connection,
    message_id: &str,
) -> Result<(String, String, String), WorkbenchError> {
    let (conversation_id, person, actor, body, label, decided): (
        String,
        String,
        String,
        String,
        String,
        bool,
    ) = connection
        .query_row(
            "SELECT m.conversation_id,m.person_id,m.actor,v.body,p.label,
                    EXISTS(SELECT 1 FROM message_agent_outcomes o WHERE o.message_id=m.id)
                    OR COALESCE(m.addressed_agent_owner,'self')<>'self'
             FROM messages m JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
             JOIN people p ON p.id=m.person_id WHERE m.id=?1",
            [message_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| WorkbenchError::NotFound("The message does not exist.".into()))?;
    if person == crate::people::SELF_PERSON_ID
        || actor != crate::conversations::Actor::LocalHuman.to_stored()
    {
        return Err(WorkbenchError::Conflict(
            "Only another person's message can steer your agent.".into(),
        ));
    }
    if decided {
        return Err(WorkbenchError::Conflict(
            "This message already went to an agent.".into(),
        ));
    }
    Ok((conversation_id, person, from_author(&label, &body)))
}

#[cfg(test)]
#[path = "requests_tests.rs"]
mod tests;
