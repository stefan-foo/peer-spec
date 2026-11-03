//! Which agent a message was sent to and how (SPEC-018 design §4.4, D8, REQ-114.7).
//!
//! A message posted with the agent tag is stored with its action (`messages.addressed_action`:
//! `ask` or `edit`) and the person whose agent it addressed (`messages.addressed_agent_owner`).
//! Plain messages, agent output and messages of older builds carry neither. This is the one
//! source of the reader-relative "to your agent" / "to ‹Name›'s agent" labels (SPEC-020 D5):
//! own messages are marked where a posted message is acted on (`agent::submission`, follow-ups
//! and steering), and peers' marks
//! arrive with the host's notes (T9, `agent-requests`; `agent_requests::mark_request`). The owner
//! is a local person (`self` for your own agent, or another person's for a request to their
//! agent, D18), which interfaces read as a [`PersonRef`] with its key pin; the message text's
//! token carries the pin itself (`peer_tokens`).
use crate::WorkbenchError;
use crate::agent::AgentActionIntent;
use crate::people::{PersonId, PersonRef};
use rusqlite::{Connection, params};

/// What a message asked its agent to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AddressedAction {
    /// Answer (submitted as `Ask`).
    Ask,
    /// Propose changes for review (submitted as `Agent`).
    Edit,
}

impl AddressedAction {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Edit => "edit",
        }
    }

    /// The action of a turn a posted message starts. A worker handoff is not something a person
    /// tags an agent with, so it is refused.
    pub(crate) fn of(intent: AgentActionIntent) -> Result<Self, WorkbenchError> {
        match intent {
            AgentActionIntent::Answer => Ok(Self::Ask),
            AgentActionIntent::RequestEdit => Ok(Self::Edit),
            AgentActionIntent::PrepareWorkerRequest => Err(WorkbenchError::InvalidInput(
                "A worker request is not sent to an agent by a message.".into(),
            )),
        }
    }
}

impl rusqlite::types::FromSql for AddressedAction {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        match value.as_str()? {
            "ask" => Ok(Self::Ask),
            "edit" => Ok(Self::Edit),
            _ => Err(rusqlite::types::FromSqlError::Other(
                "unknown addressed action".into(),
            )),
        }
    }
}

/// The agent a message was sent to: its owner and what it was asked to do.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct MessageAddressed {
    pub action: AddressedAction,
    /// The person whose agent the message addressed (`is_self` for your own agent).
    pub agent_owner: PersonRef,
}

/// Schema 28 → 29 (SPEC-018 T6): the nullable addressed columns of `messages`, both set or both
/// empty, and their backfill from the immutable run evidence: an own message that triggered a
/// captured or admitted answer or edit turn was sent to the own agent. Messages that only queued
/// an edit that was never admitted, and every other message, stay unmarked. A schema 28 build
/// refuses the upgraded store as newer.
pub(crate) fn upgrade_to_29(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "ALTER TABLE messages ADD COLUMN addressed_action TEXT
             CHECK(addressed_action IN ('ask','edit'));
         ALTER TABLE messages ADD COLUMN addressed_agent_owner TEXT REFERENCES people(id)
             CHECK((addressed_agent_owner IS NULL) = (addressed_action IS NULL));
         WITH evidence(message_id, intent, run_order) AS (
             SELECT json_extract(c.manifest,'$.action.trigger_message_id'),
                    json_extract(c.manifest,'$.action.intent'), r.rowid
             FROM agent_captures c JOIN agent_runs r ON r.id=c.run_id
             UNION ALL
             SELECT json_extract(a.input,'$.manifest.action.trigger_message_id'),
                    json_extract(a.input,'$.manifest.action.intent'), r.rowid
             FROM agent_admissions a JOIN agent_runs r ON r.id=a.run_id
         ),
         triggered(message_id, action, run_order) AS (
             SELECT message_id,
                    CASE intent WHEN 'Answer' THEN 'ask' WHEN 'RequestEdit' THEN 'edit' END,
                    run_order
             FROM evidence WHERE intent IN ('Answer','RequestEdit')
         )
         UPDATE messages SET
             -- The message's first turn says what it was sent for.
             addressed_action=(SELECT action FROM triggered t WHERE t.message_id=messages.id
                               ORDER BY run_order LIMIT 1),
             addressed_agent_owner='self'
         WHERE person_id='self' AND actor='local-human'
           AND id IN (SELECT message_id FROM triggered);",
    )?;
    Ok(())
}

/// Marks the posted own message `message_id` as sent to the own agent with the action of
/// `intent`, inside the caller's transaction (the one that posts and acts on it).
pub(crate) fn mark_sent_to_own_agent(
    connection: &Connection,
    message_id: &str,
    intent: AgentActionIntent,
) -> Result<(), WorkbenchError> {
    let action = AddressedAction::of(intent)?;
    let changed = connection.execute(
        "UPDATE messages SET addressed_action=?2, addressed_agent_owner=?3
         WHERE id=?1 AND actor='local-human' AND person_id=?3",
        params![message_id, action.as_str(), PersonId::own().as_str()],
    )?;
    if changed != 1 {
        return Err(WorkbenchError::RecoveryRequired(
            "The message sent to your agent is not your own posted message.".into(),
        ));
    }
    Ok(())
}

/// Marks the posted own message `message_id` as posting the request of `person_id`, another
/// person whose message the owner's agent takes (a kept request or steer posted from its
/// follow-up), inside the caller's transaction, before the turn it starts is admitted. A turn
/// triggered by such a message runs as that person's request
/// (`Access::for_another_persons_request`).
pub(crate) fn mark_requested_by(
    connection: &Connection,
    message_id: &str,
    person_id: &str,
) -> Result<(), WorkbenchError> {
    let changed = connection.execute(
        "UPDATE messages SET requested_by=?2
         WHERE id=?1 AND actor='local-human' AND person_id=?3 AND ?2<>?3",
        params![message_id, person_id, PersonId::own().as_str()],
    )?;
    if changed != 1 {
        return Err(WorkbenchError::RecoveryRequired(
            "The message posted for another person's request is not your own posted message."
                .into(),
        ));
    }
    Ok(())
}

/// Maps `addressed_action` and the owner's `people` columns `id, label, is_self, pin` starting
/// at `first`.
pub(super) fn addressed(
    row: &rusqlite::Row<'_>,
    first: usize,
) -> rusqlite::Result<Option<MessageAddressed>> {
    let Some(action) = row.get::<_, Option<AddressedAction>>(first)? else {
        return Ok(None);
    };
    Ok(Some(MessageAddressed {
        action,
        agent_owner: crate::people::person_ref(row, first + 1)?,
    }))
}
