//! Talking to another person's agent (SPEC-018 REQ-115, D18, design §5): introduction, the
//! owner's outcome of a request and the owner's policy.
//!
//! - **Introduction** is derived, never stored: a person's agent is introduced in a discussion
//!   once that person posted a message there addressed to their own agent
//!   (`messages.addressed_agent_owner` equal to the message's person). Only then may others
//!   address it ([`is_introduced`]).
//! - **A request** is a human message addressed to another person's agent
//!   ([`mark_request`]); it never runs anything on its author's device. On the owner's device a
//!   request without an outcome is pending: it counts as "needs you" ([`PENDING_FOR_OWN_AGENT`])
//!   until the owner approves or declines it.
//! - **Outcomes** (`message_agent_outcomes`, schema 31) record, per message, an owner's
//!   approval, decline or steer ([`record_outcome`]); an approved request whose run failed or was
//!   stopped becomes unfinished ([`record_unfinished`], schema 33). They are shared through the
//!   host's non-durable `AgentNotes` (`collaboration::share`), so every device keeps the same
//!   outcome.
//! - **Policy**: "Let others talk to my agent" is one setting of this device
//!   (`agent_talk_settings`, never absent after the upgrade) and an optional override per remote
//!   person (`people.agent_talk`), which applies in every specification. There is no
//!   per-specification setting.
//! - **Failed automatic starts** (`agent_request_auto_start_failures`, schema 32) record, per
//!   request, that starting it without asking failed ([`record_auto_start_failure`]); it is not
//!   started automatically again but stays pending for the owner. They stay on this device.
//!
//! Starting the owner's turn for a request belongs to `agent::requests`; this module owns the
//! stored rules only. Dependency direction: uses `people` and the store.
use super::VISIBLE_TO_EVERYONE;
use super::addressed::AddressedAction;
use crate::people::{PersonId, PersonRef};
use crate::{Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// Schema 30 → 31 (SPEC-018 T9): the owners' outcomes of messages, the device's policy for
/// requests to its agent (one row, "Ask me each time" until changed) and the per-person override
/// (nullable; never on `self`). Only new tables and a nullable column; existing rows are kept. A
/// schema 30 build refuses the upgraded store as newer.
pub(crate) fn upgrade_to_31(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE message_agent_outcomes (
            message_id TEXT PRIMARY KEY REFERENCES messages(id),
            agent_owner TEXT NOT NULL REFERENCES people(id),
            outcome TEXT NOT NULL CHECK(outcome IN ('approved','declined','steered'))
         );
         -- An outcome is kept as long as its message.
         CREATE TRIGGER message_agent_outcome_message_deleted BEFORE DELETE ON messages BEGIN
             DELETE FROM message_agent_outcomes WHERE message_id=OLD.id;
         END;
         CREATE TABLE agent_talk_settings (
            id INTEGER PRIMARY KEY CHECK(id=1),
            policy TEXT NOT NULL CHECK(policy IN ('ask_each_time','without_asking'))
         );
         INSERT INTO agent_talk_settings(id,policy) VALUES(1,'ask_each_time');
         ALTER TABLE people ADD COLUMN agent_talk TEXT
             CHECK(agent_talk IS NULL OR (is_self=0 AND agent_talk IN ('ask_each_time','without_asking')));",
    )?;
    Ok(())
}

/// Schema 31 → 32: the requests this device's agent could not start without asking
/// (`agent_request_auto_start_failures`), so they are not started automatically again. A new
/// table only; existing rows are kept. A schema 31 build refuses the upgraded store as newer.
pub(crate) fn upgrade_to_32(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE agent_request_auto_start_failures (
            message_id TEXT PRIMARY KEY REFERENCES messages(id),
            failed_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
            error_code TEXT NOT NULL
         );
         -- A failure is kept as long as its message.
         CREATE TRIGGER agent_request_auto_start_failure_message_deleted BEFORE DELETE ON messages BEGIN
             DELETE FROM agent_request_auto_start_failures WHERE message_id=OLD.id;
         END;",
    )?;
    Ok(())
}

/// Schema 32 → 33 (SPEC-020 D6): an owner's outcome may also be `unfinished`. The outcome check
/// cannot be altered in place, so `message_agent_outcomes` is rebuilt with every row kept; its
/// trigger on `messages` is dropped and recreated around the rebuild. Part of the same schema
/// step as `review::upgrade_to_33`; a schema 32 build refuses the upgraded store as newer.
pub(crate) fn upgrade_to_33(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "DROP TRIGGER message_agent_outcome_message_deleted;
         CREATE TABLE message_agent_outcomes_rebuilt (
            message_id TEXT PRIMARY KEY REFERENCES messages(id),
            agent_owner TEXT NOT NULL REFERENCES people(id),
            outcome TEXT NOT NULL CHECK(outcome IN ('approved','declined','steered','unfinished'))
         );
         INSERT INTO message_agent_outcomes_rebuilt(message_id,agent_owner,outcome)
             SELECT message_id,agent_owner,outcome FROM message_agent_outcomes;
         DROP TABLE message_agent_outcomes;
         ALTER TABLE message_agent_outcomes_rebuilt RENAME TO message_agent_outcomes;
         CREATE TRIGGER message_agent_outcome_message_deleted BEFORE DELETE ON messages BEGIN
             DELETE FROM message_agent_outcomes WHERE message_id=OLD.id;
         END;",
    )?;
    Ok(())
}

/// "Let others talk to my agent": whether another person's request for your agent waits for
/// your approval or runs on receipt (REQ-115.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AgentTalkPolicy {
    /// Show Approve and Decline; nothing runs until you approve.
    AskEachTime,
    /// Your agent starts on receipt, as your own Ask or Edit would.
    WithoutAsking,
}

impl AgentTalkPolicy {
    fn as_str(self) -> &'static str {
        match self {
            Self::AskEachTime => "ask_each_time",
            Self::WithoutAsking => "without_asking",
        }
    }
}

impl rusqlite::types::FromSql for AgentTalkPolicy {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        match value.as_str()? {
            "ask_each_time" => Ok(Self::AskEachTime),
            "without_asking" => Ok(Self::WithoutAsking),
            _ => Err(rusqlite::types::FromSqlError::Other(
                "unknown agent talk policy".into(),
            )),
        }
    }
}

/// An owner's outcome of a message (`message_agent_outcomes.outcome`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AgentRequestOutcome {
    /// The owner's agent took the request (approved, or run without asking).
    Approved,
    Declined,
    /// The owner steered their running turn with this message (REQ-115.7).
    Steered,
    /// The owner approved the request, but the run it started failed or was stopped, so no
    /// answer will follow (SPEC-020 D6).
    Unfinished,
}

impl AgentRequestOutcome {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::Declined => "declined",
            Self::Steered => "steered",
            Self::Unfinished => "unfinished",
        }
    }
}

impl rusqlite::types::FromSql for AgentRequestOutcome {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        match value.as_str()? {
            "approved" => Ok(Self::Approved),
            "declined" => Ok(Self::Declined),
            "steered" => Ok(Self::Steered),
            "unfinished" => Ok(Self::Unfinished),
            _ => Err(rusqlite::types::FromSqlError::Other(
                "unknown agent request outcome".into(),
            )),
        }
    }
}

impl From<crate::collaboration::share::AgentOutcome> for AgentRequestOutcome {
    fn from(outcome: crate::collaboration::share::AgentOutcome) -> Self {
        use crate::collaboration::share::AgentOutcome;
        match outcome {
            AgentOutcome::Approved => Self::Approved,
            AgentOutcome::Declined => Self::Declined,
            AgentOutcome::Steered => Self::Steered,
            AgentOutcome::Unfinished => Self::Unfinished,
        }
    }
}

impl From<AgentRequestOutcome> for crate::collaboration::share::AgentOutcome {
    fn from(outcome: AgentRequestOutcome) -> Self {
        match outcome {
            AgentRequestOutcome::Approved => Self::Approved,
            AgentRequestOutcome::Declined => Self::Declined,
            AgentRequestOutcome::Steered => Self::Steered,
            AgentRequestOutcome::Unfinished => Self::Unfinished,
        }
    }
}

impl From<crate::collaboration::share::WireAgentAction> for AddressedAction {
    fn from(action: crate::collaboration::share::WireAgentAction) -> Self {
        use crate::collaboration::share::WireAgentAction;
        match action {
            WireAgentAction::Ask => Self::Ask,
            WireAgentAction::Edit => Self::Edit,
        }
    }
}

impl From<AddressedAction> for crate::collaboration::share::WireAgentAction {
    fn from(action: AddressedAction) -> Self {
        match action {
            AddressedAction::Ask => Self::Ask,
            AddressedAction::Edit => Self::Edit,
        }
    }
}

/// Where a message stands with another person's agent, for every reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AgentRequestState {
    /// A request without the owner's decision: the owner sees Approve and Decline, everyone else
    /// "Waiting for ‹Owner›".
    Waiting,
    Approved,
    Declined,
    /// The owner steered their running turn with this message.
    Steered,
    /// The owner approved it, but the run failed or was stopped without an answer.
    Unfinished,
}

/// The card a request shows under it for the reader on this device (SPEC-020 D6, REQ-130.1). The
/// owner of the agent decides; everyone else sees where the request stands. The answer itself
/// follows in the transcript.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AgentRequestCard {
    /// The reader owns the agent: Decline and Approve.
    Decide,
    /// It waits for the owner's approval.
    Waiting,
    /// The owner approved it and their agent cooks on it; no answer yet.
    Cooking,
    Declined,
    /// The owner approved it, but the run ended without an answer.
    Unfinished,
}

/// A message's request to, or steer of, another person's agent (REQ-115.3, .7).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct MessageAgentRequest {
    /// Whose agent: `is_self` when it is this device's agent.
    pub agent_owner: PersonRef,
    pub state: AgentRequestState,
    /// The card this reader sees under the request; `None` when it shows none: a steer, an
    /// answered request, the owner's own approved or unfinished request (their agent shows its
    /// own line) or a request the owner wrote to their own agent.
    pub card: Option<AgentRequestCard>,
}

impl MessageAgentRequest {
    /// The request of a human message by `person` in `state`; `answered` says whether an agent
    /// answer replies to it.
    fn new(
        agent_owner: PersonRef,
        state: AgentRequestState,
        person: &PersonRef,
        answered: bool,
    ) -> Self {
        let owns = agent_owner.is_self;
        let card = match state {
            AgentRequestState::Waiting if !owns => Some(AgentRequestCard::Waiting),
            AgentRequestState::Waiting => (!person.is_self).then_some(AgentRequestCard::Decide),
            AgentRequestState::Approved => {
                (!owns && !answered).then_some(AgentRequestCard::Cooking)
            }
            AgentRequestState::Declined => Some(AgentRequestCard::Declined),
            AgentRequestState::Unfinished => (!owns).then_some(AgentRequestCard::Unfinished),
            AgentRequestState::Steered => None,
        };
        Self {
            agent_owner,
            state,
            card,
        }
    }
}

/// Maps the request of a message row: `addressed_owner` and `person` are the message's addressed
/// owner and author (as read), followed by `o.outcome` and the outcome owner's `people` columns
/// `id, label, is_self, pin` at `first`. `written` says whether a person wrote the message (an
/// agent's message has no card) and `answered` whether an agent answer replies to it.
pub(super) fn request(
    row: &rusqlite::Row<'_>,
    first: usize,
    addressed_owner: Option<&PersonRef>,
    person: &PersonRef,
    written: bool,
    answered: bool,
) -> rusqlite::Result<Option<MessageAgentRequest>> {
    let request = |owner, state| {
        let mut request = MessageAgentRequest::new(owner, state, person, answered);
        if !written {
            request.card = None;
        }
        request
    };
    if let Some(outcome) = row.get::<_, Option<AgentRequestOutcome>>(first)? {
        return Ok(Some(request(
            crate::people::person_ref(row, first + 1)?,
            match outcome {
                AgentRequestOutcome::Approved => AgentRequestState::Approved,
                AgentRequestOutcome::Declined => AgentRequestState::Declined,
                AgentRequestOutcome::Steered => AgentRequestState::Steered,
                AgentRequestOutcome::Unfinished => AgentRequestState::Unfinished,
            },
        )));
    }
    Ok(addressed_owner
        .filter(|owner| owner.id != person.id)
        .map(|owner| request(owner.clone(), AgentRequestState::Waiting)))
}

/// SQL predicate on a discussion `c`: a request for this device's agent waits for its owner (a
/// human message by another person, addressed to `self`, without an outcome). It is part of the
/// one "needs you" rule (`summaries::NEEDS_YOU`), so it lights the attention count (REQ-115.3).
pub(crate) const PENDING_FOR_OWN_AGENT: &str = "EXISTS(SELECT 1 FROM messages rq
     WHERE rq.conversation_id=c.id AND rq.addressed_agent_owner='self' AND rq.person_id<>'self'
     AND rq.actor='local-human'
     AND NOT EXISTS(SELECT 1 FROM message_agent_outcomes o WHERE o.message_id=rq.id))";

/// The other people whose agents are introduced in `conversation_id`, in order of their first
/// introduction: each posted a message there addressed to their own agent.
pub(crate) fn introduced_agents(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Vec<PersonRef>, WorkbenchError> {
    // A discussion only you can read never has another person's agent (T7).
    let mut query = connection.prepare(&format!(
        "SELECT p.id,p.label,p.is_self,p.pin FROM messages m JOIN people p ON p.id=m.person_id
         JOIN conversations c ON c.id=m.conversation_id
         WHERE m.conversation_id=?1 AND m.actor='local-human' AND p.is_self=0
           AND m.addressed_agent_owner=m.person_id AND {VISIBLE_TO_EVERYONE}
         GROUP BY p.id ORDER BY MIN(m.ordinal)"
    ))?;
    let people = query
        .query_map([conversation_id], |row| crate::people::person_ref(row, 0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(people)
}

/// The other people with a message in `conversation_id` (theirs or their agent's), in the order
/// they first appear: the people whose agents its composer offers.
pub(crate) fn discussion_people(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Vec<PersonRef>, WorkbenchError> {
    let mut query = connection.prepare(
        "SELECT p.id,p.label,p.is_self,p.pin FROM messages m JOIN people p ON p.id=m.person_id
         WHERE m.conversation_id=?1 AND p.is_self=0
         GROUP BY p.id ORDER BY MIN(m.ordinal)",
    )?;
    let people = query
        .query_map([conversation_id], |row| crate::people::person_ref(row, 0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(people)
}

/// Whether `owner`'s agent is introduced in `conversation_id` (REQ-115.1).
pub(crate) fn is_introduced(
    connection: &Connection,
    conversation_id: &str,
    owner: &PersonId,
) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        &format!(
            "SELECT EXISTS(SELECT 1 FROM messages m JOIN conversations c ON c.id=m.conversation_id
                 WHERE m.conversation_id=?1 AND m.actor='local-human' AND m.person_id=?2
                 AND m.addressed_agent_owner=?2 AND {VISIBLE_TO_EVERYONE})"
        ),
        params![conversation_id, owner.as_str()],
        |row| row.get(0),
    )?)
}

/// Marks the human message `message_id` as sent to `owner`'s agent with `action`, inside the
/// caller's transaction: a request of its author for another person's agent, or, received from
/// a host, any person's tag. Applying the same mark again changes nothing; returns whether it
/// changed the message (and then advanced its discussion's version).
pub(crate) fn mark_request(
    connection: &Connection,
    message_id: &str,
    action: AddressedAction,
    owner: &PersonId,
) -> Result<bool, WorkbenchError> {
    let changed = connection.execute(
        "UPDATE messages SET addressed_action=?2, addressed_agent_owner=?3
         WHERE id=?1 AND actor='local-human'
           AND (addressed_action IS NOT ?2 OR addressed_agent_owner IS NOT ?3)",
        params![message_id, action.as_str(), owner.as_str()],
    )?;
    if changed == 1 {
        touch_conversation(connection, message_id)?;
    }
    Ok(changed == 1)
}

/// Records `owner`'s `outcome` of `message_id` inside the caller's transaction (a later outcome
/// replaces an earlier one) and advances the discussion's version when it changed. Returns
/// whether it changed.
pub(crate) fn record_outcome(
    connection: &Connection,
    message_id: &str,
    owner: &PersonId,
    outcome: AgentRequestOutcome,
) -> Result<bool, WorkbenchError> {
    let changed = connection.execute(
        "INSERT INTO message_agent_outcomes(message_id,agent_owner,outcome) VALUES(?1,?2,?3)
         ON CONFLICT(message_id) DO UPDATE SET agent_owner=excluded.agent_owner,outcome=excluded.outcome
         WHERE agent_owner IS NOT excluded.agent_owner OR outcome IS NOT excluded.outcome",
        params![message_id, owner.as_str(), outcome.as_str()],
    )?;
    if changed == 1 {
        touch_conversation(connection, message_id)?;
    }
    Ok(changed == 1)
}

/// Marks the request `message_id` whose approved run did not finish, inside the caller's
/// transaction: only an approved request of another person's message becomes unfinished, so any
/// other message or outcome is left alone, and so is a request an agent answer already replies to
/// (a run that failed while applying its change still answered). Returns whether it changed (and
/// then advanced the discussion's version).
pub(crate) fn record_unfinished(
    connection: &Connection,
    message_id: &str,
) -> Result<bool, WorkbenchError> {
    let changed = connection.execute(
        "UPDATE message_agent_outcomes SET outcome='unfinished'
         WHERE message_id=?1 AND agent_owner='self' AND outcome='approved'
           AND NOT EXISTS(SELECT 1 FROM messages answer WHERE answer.replies_to=?1)",
        [message_id],
    )?;
    if changed == 1 {
        touch_conversation(connection, message_id)?;
    }
    Ok(changed == 1)
}

/// Whether `owner` may record `outcome` of `message_id` (a host checking a member's report): the
/// message is a human message by someone else without another owner's outcome, and an approval,
/// decline or unfinished run answers a request for `owner`'s own agent. A steer may carry any such message.
pub(crate) fn may_record_outcome(
    connection: &Connection,
    message_id: &str,
    owner: &PersonId,
    outcome: AgentRequestOutcome,
) -> Result<bool, WorkbenchError> {
    let row = connection
        .query_row(
            "SELECT m.person_id,m.actor,m.addressed_agent_owner,o.agent_owner FROM messages m
             LEFT JOIN message_agent_outcomes o ON o.message_id=m.id WHERE m.id=?1",
            [message_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((person, actor, addressed, decided_by)) = row else {
        return Ok(false);
    };
    let owner = owner.as_str();
    let human = actor == super::Actor::LocalHuman.to_stored();
    let open = decided_by.is_none_or(|decided_by| decided_by == owner);
    Ok(human
        && person != owner
        && open
        && match outcome {
            AgentRequestOutcome::Approved
            | AgentRequestOutcome::Declined
            | AgentRequestOutcome::Unfinished => addressed.as_deref() == Some(owner),
            AgentRequestOutcome::Steered => true,
        })
}

fn touch_conversation(connection: &Connection, message_id: &str) -> Result<(), WorkbenchError> {
    connection.execute(
        "UPDATE conversations SET version=version+1
         WHERE id=(SELECT conversation_id FROM messages WHERE id=?1)",
        [message_id],
    )?;
    Ok(())
}

/// A request for this device's agent that waits for its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PendingRequest {
    pub message_id: String,
    pub conversation_id: String,
    pub action: AddressedAction,
    pub author: PersonRef,
    /// The current version of the message and its text; its author may correct it until an
    /// agent answers.
    pub version: i64,
    pub body: String,
}

/// The pending request `message_id`; refused with `NotFound` for an unknown message and with
/// `Conflict` for one that is not a request for this device's agent or already has an outcome.
pub(crate) fn pending_request(
    connection: &Connection,
    message_id: &str,
) -> Result<PendingRequest, WorkbenchError> {
    let row = connection
        .query_row(
            "SELECT m.conversation_id,m.addressed_action,m.addressed_agent_owner,m.person_id,m.actor,
                    EXISTS(SELECT 1 FROM message_agent_outcomes o WHERE o.message_id=m.id),
                    v.body,p.id,p.label,p.is_self,p.pin,m.version
             FROM messages m JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
             JOIN people p ON p.id=m.person_id WHERE m.id=?1",
            [message_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<AddressedAction>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, bool>(5)?,
                    row.get::<_, String>(6)?,
                    crate::people::person_ref(row, 7)?,
                    row.get::<_, i64>(11)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| WorkbenchError::NotFound("The message does not exist.".into()))?;
    let (conversation_id, action, owner, person, actor, decided, body, author, version) = row;
    let action = match (action, owner.as_deref()) {
        (Some(action), Some(crate::people::SELF_PERSON_ID))
            if person != crate::people::SELF_PERSON_ID
                && actor == super::Actor::LocalHuman.to_stored() =>
        {
            action
        }
        _ => {
            return Err(WorkbenchError::Conflict(
                "This message is not a request for your agent.".into(),
            ));
        }
    };
    if decided {
        return Err(WorkbenchError::Conflict(
            "This request was already answered.".into(),
        ));
    }
    Ok(PendingRequest {
        message_id: message_id.to_owned(),
        conversation_id,
        action,
        author,
        version,
        body,
    })
}

/// The pending requests for this device's agent in the discussions of `specification_id` and of
/// its project whose author may talk to it without asking (their override, else the device's
/// policy), oldest first. A request whose automatic start already failed
/// ([`record_auto_start_failure`]) is left out: it stays pending for the owner's own decision.
pub(crate) fn pending_without_asking(
    connection: &Connection,
    specification_id: &str,
) -> Result<Vec<String>, WorkbenchError> {
    let mut query = connection.prepare(&format!(
        "SELECT rq.id FROM messages rq JOIN conversations c ON c.id=rq.conversation_id
         JOIN people p ON p.id=rq.person_id
         WHERE (c.specification_id=?1 OR c.project_id=(SELECT project_id FROM specifications WHERE id=?1))
           AND rq.addressed_agent_owner='self' AND rq.person_id<>'self' AND rq.actor='local-human'
           AND NOT EXISTS(SELECT 1 FROM message_agent_outcomes o WHERE o.message_id=rq.id)
           AND NOT EXISTS(SELECT 1 FROM discussion_deletions d WHERE d.conversation_id=c.id)
           AND NOT EXISTS(SELECT 1 FROM agent_request_auto_start_failures f WHERE f.message_id=rq.id)
           AND COALESCE(p.agent_talk,(SELECT policy FROM agent_talk_settings WHERE id=1))='without_asking'
           AND {VISIBLE_TO_EVERYONE}
         ORDER BY rq.ordinal"
    ))?;
    let messages = query
        .query_map([specification_id], |row| row.get(0))?
        .collect::<Result<Vec<String>, _>>()?;
    Ok(messages)
}

/// Records that starting the request `message_id` without asking failed with `error_code`, so
/// [`pending_without_asking`] no longer offers it; the request itself stays pending. Nothing is
/// recorded for a request that has an outcome meanwhile (answered elsewhere, so not a failure)
/// or whose failure is already recorded. Returns whether it recorded the failure. The row is
/// kept after a later Approve or Decline, as history of the failed start.
pub(crate) fn record_auto_start_failure(
    connection: &Connection,
    message_id: &str,
    error_code: &str,
) -> Result<bool, WorkbenchError> {
    let recorded = connection.execute(
        "INSERT INTO agent_request_auto_start_failures(message_id,error_code) SELECT ?1,?2
         WHERE NOT EXISTS(SELECT 1 FROM message_agent_outcomes o WHERE o.message_id=?1)
         ON CONFLICT(message_id) DO NOTHING",
        params![message_id, error_code],
    )?;
    Ok(recorded == 1)
}

/// The device's policy and every remote person's override.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentTalkSettings {
    /// "Let others talk to my agent" (Settings › Agents).
    pub policy: AgentTalkPolicy,
    /// The people whose requests follow their own choice, by device key pin.
    pub overrides: Vec<AgentTalkOverride>,
}

/// One person's "Talk to my agent without asking" choice, which applies in every specification.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentTalkOverride {
    /// The person's device key pin, lowercase hex.
    pub pin: String,
    pub policy: AgentTalkPolicy,
}

fn talk_settings(connection: &Connection) -> Result<AgentTalkSettings, WorkbenchError> {
    let policy = connection
        .query_row(
            "SELECT policy FROM agent_talk_settings WHERE id=1",
            [],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| {
            WorkbenchError::Storage("The agent talk setting is missing from the store.".into())
        })?;
    let mut query = connection.prepare(
        "SELECT pin,agent_talk FROM people WHERE agent_talk IS NOT NULL AND pin IS NOT NULL ORDER BY pin",
    )?;
    let overrides = query
        .query_map([], |row| {
            Ok(AgentTalkOverride {
                pin: row.get(0)?,
                policy: row.get(1)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(AgentTalkSettings { policy, overrides })
}

impl Workbench {
    /// "Let others talk to my agent" and the per-person overrides, from the read pool.
    pub fn agent_talk_settings(&self) -> Result<AgentTalkSettings, WorkbenchError> {
        talk_settings(&*self.core.reads()?)
    }

    /// Saves "Let others talk to my agent". Requests already waiting stay waiting; with "Without
    /// asking" later requests run on receipt. Publishes `SettingsChanged { AgentTalk }`.
    pub fn set_agent_talk_policy(
        &self,
        policy: AgentTalkPolicy,
    ) -> Result<AgentTalkSettings, WorkbenchError> {
        let state = self.writer()?;
        state.store.connection.execute(
            "UPDATE agent_talk_settings SET policy=?1 WHERE id=1",
            [policy.as_str()],
        )?;
        let settings = talk_settings(&state.store.connection)?;
        state.publish_settings_changed(crate::SettingsArea::AgentTalk)?;
        Ok(settings)
    }

    /// Saves one person's "Talk to my agent without asking" (`None` follows the device's policy
    /// again), by device key pin. The person must be known to this device: someone who wrote in,
    /// or was admitted to, a shared specification here. Publishes `SettingsChanged { AgentTalk }`.
    pub fn set_agent_talk_override(
        &self,
        pin: &str,
        policy: Option<AgentTalkPolicy>,
    ) -> Result<AgentTalkSettings, WorkbenchError> {
        let pin = crate::collaboration::identity::KeyPin::parse(pin).map_err(|_| {
            WorkbenchError::InvalidInput("A person's key pin must be 64 hex digits.".into())
        })?;
        let state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let person = match crate::people::by_pin(&transaction, &pin)? {
            Some(person) => person,
            None => {
                let label = crate::collaboration::hosting::known_label(&transaction, &pin)?
                    .ok_or_else(|| WorkbenchError::NotFound("This person is not known.".into()))?;
                crate::people::upsert_remote(&transaction, &pin, &label)?
            }
        };
        transaction.execute(
            "UPDATE people SET agent_talk=?2 WHERE id=?1",
            params![person.as_str(), policy.map(AgentTalkPolicy::as_str)],
        )?;
        let settings = talk_settings(&transaction)?;
        transaction.commit()?;
        state.publish_settings_changed(crate::SettingsArea::AgentTalk)?;
        Ok(settings)
    }
}

#[cfg(test)]
#[path = "agent_requests_tests.rs"]
mod tests;
