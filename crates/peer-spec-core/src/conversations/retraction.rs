//! Taking back a posted message that nothing has used yet: the person's own request whose agent
//! turn still waits in the editing queue (Edit on a pending request). The caller moves the text,
//! attachments and excerpt replies into the discussion's reply draft and withdraws the waiting job in the same
//! transaction; this module decides whether the message may go and removes it with every row
//! that depends on it.
//!
//! A message others may already hold is never taken back: there is no retraction protocol, so
//! a discussion visible to everyone of a specification that is or was shared from this device,
//! or that is joined, keeps its messages. Being the source of another message's excerpt reply
//! never keeps a message (SPEC-033 D20): that excerpt reply then reads its source as withdrawn.
//!
//! Dependency direction: used by `agent::scheduling`; reads agent, design and collaboration
//! tables only to find other uses of the message.
use super::*;
use crate::attachments::{Attachment, Holder};

/// The SQL condition, over `conversations c`, that people other than this person may hold the
/// discussion's messages: it is visible to everyone, and its specification has a share record
/// (in any state, since an ended share may have disclosed it) or it belongs to a joined
/// specification or project.
pub(crate) const MAY_REACH_OTHERS: &str = "(c.visibility='everyone' AND (
    EXISTS(SELECT 1 FROM shares s WHERE s.specification_id=c.specification_id)
    OR EXISTS(SELECT 1 FROM replica_bindings b
        WHERE b.specification_id=c.specification_id OR b.project_id=c.project_id)))";

/// A posted message that may be taken back, with what the reply draft takes over: its current
/// text, its attachments and its excerpt replies. Only [`retractable`] makes one, and [`retract`] consumes it in the
/// same transaction.
pub(crate) struct Retractable {
    message_id: String,
    pub conversation_id: String,
    pub body: String,
    pub attachments: Vec<Attachment>,
    pub excerpt_replies: Vec<super::ExcerptReply>,
    pub viewer_contexts: Vec<crate::plugins::ask_context::ViewerRequestContext>,
    /// The discussion's title was made from this message (fallback title of its first message).
    titled_by_message: bool,
}

/// Why a message cannot be taken back, from its own row and discussion alone; `None` when those
/// allow it. Cheap enough for presentation: indexed lookups of one message.
fn own_refusal(
    connection: &Connection,
    message_id: &str,
) -> Result<Option<&'static str>, WorkbenchError> {
    let row: Option<(String, String, String, bool, bool, bool)> = connection
        .query_row(
            &format!(
                "SELECT m.actor,m.person_id,m.sync,{MAY_REACH_OTHERS},
                    EXISTS(SELECT 1 FROM messages r WHERE r.conversation_id=m.conversation_id AND r.replies_to=m.id),
                    EXISTS(SELECT 1 FROM design_requests d WHERE d.message_id=m.id)
                 FROM messages m JOIN conversations c ON c.id=m.conversation_id WHERE m.id=?1"
            ),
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
        .optional()?;
    let Some((actor, person, sync, shared, answered, design)) = row else {
        return Ok(Some("Its message is no longer in the discussion."));
    };
    Ok(
        if actor != actor::LOCAL_HUMAN || person != crate::people::SELF_PERSON_ID {
            Some("Only your own message can be taken back to edit.")
        } else if shared || sync != "committed" {
            Some(
                "Others may already have this message, so it stays in the discussion. Remove the request instead.",
            )
        } else if answered {
            Some("The agent already answered this message.")
        } else if design {
            Some("A design request stays in the discussion. Remove the request instead.")
        } else {
            None
        },
    )
}

/// Whether [`retractable`] could take `message_id` back, judged from the message and its
/// discussion only (the presentation's Edit). The command also refuses a message another run,
/// steer, answer or design check uses.
pub(crate) fn may_retract(
    connection: &Connection,
    message_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(own_refusal(connection, message_id)?.is_none())
}

/// Reads `message_id` for taking back, inside the caller's transaction, when nothing but the run
/// `own_run_id` (the waiting job it started) uses it: the local person's committed message in a
/// discussion nobody else may hold, unanswered, and named by no other admission, capture, queued
/// input, steer, answer, design check or provider thread.
///
/// # Errors
///
/// [`WorkbenchError::Conflict`] with the reason when it may not be taken back.
pub(crate) fn retractable(
    connection: &Connection,
    message_id: &str,
    own_run_id: &str,
) -> Result<Retractable, WorkbenchError> {
    if let Some(reason) = own_refusal(connection, message_id)? {
        return Err(conflict(reason));
    }
    // Run evidence names messages inside its frozen JSON; any mention outside the own run is a use.
    let used: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_admissions WHERE run_id<>?2 AND instr(input,?1)>0)
            OR EXISTS(SELECT 1 FROM agent_captures WHERE run_id<>?2 AND instr(manifest,?1)>0)
            OR EXISTS(SELECT 1 FROM editing_jobs WHERE id<>?2 AND instr(input,?1)>0)
            OR EXISTS(SELECT 1 FROM agent_steering WHERE message_id=?1)
            OR EXISTS(SELECT 1 FROM agent_answers WHERE message_id=?1)
            OR EXISTS(SELECT 1 FROM agent_continuity WHERE instr(sent_messages,?1)>0)
            OR EXISTS(SELECT 1 FROM message_agent_outcomes WHERE message_id=?1)",
        params![message_id, own_run_id],
        |row| row.get(0),
    )?;
    if used {
        return Err(conflict(
            "The agent already used this message, so it stays in the discussion. Remove the request instead.",
        ));
    }
    let (conversation_id, body, title, title_origin, first): (String, String, String, String, bool) =
        connection.query_row(
            "SELECT m.conversation_id,v.body,c.title,c.title_origin,
                NOT EXISTS(SELECT 1 FROM messages e WHERE e.conversation_id=m.conversation_id AND e.ordinal<m.ordinal)
             FROM messages m JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
             JOIN conversations c ON c.id=m.conversation_id WHERE m.id=?1",
            [message_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )?;
    let first_body: String = connection.query_row(
        "SELECT body FROM message_versions WHERE message_id=?1 AND version=1",
        [message_id],
        |row| row.get(0),
    )?;
    Ok(Retractable {
        attachments: crate::attachments::list(connection, Holder::Message(message_id))?,
        excerpt_replies: super::excerpt_replies::list(connection, Holder::Message(message_id))?,
        viewer_contexts: crate::plugins::ask_context::list(
            connection,
            Holder::Message(message_id),
        )?,
        titled_by_message: first
            && title_origin == "fallback"
            && title == initial_title(&first_body),
        message_id: message_id.to_owned(),
        conversation_id,
        body,
    })
}

/// Removes the message `retractable` names inside the caller's transaction, after the caller
/// moved its text, attachments and excerpt replies into a draft: its submission, its versions and
/// the message (its attachment links and excerpt replies, submission receipt, agent request outcome and design pictures go with
/// it by trigger; an attachment record without another link waits for the storage sweep). The
/// discussion's message version advances, staying read when it was fully read, and a fallback
/// title made from the message is made again from the next first message, or cleared so the
/// next post titles the discussion. The caller publishes [`publish_changed`] after commit.
pub(crate) fn retract(
    connection: &Connection,
    retractable: Retractable,
) -> Result<(), WorkbenchError> {
    let id = retractable.message_id.as_str();
    for sql in [
        "DELETE FROM submissions WHERE message_id=?1",
        "DELETE FROM message_versions WHERE message_id=?1",
        "DELETE FROM messages WHERE id=?1",
    ] {
        connection.execute(sql, [id])?;
    }
    if retractable.titled_by_message {
        let next: Option<String> = connection
            .query_row(
                "SELECT v.body FROM messages m JOIN message_versions v ON v.message_id=m.id AND v.version=1
                 WHERE m.conversation_id=?1 ORDER BY m.ordinal LIMIT 1",
                [&retractable.conversation_id],
                |row| row.get(0),
            )
            .optional()?;
        connection.execute(
            "UPDATE conversations SET title=?2 WHERE id=?1 AND title_origin='fallback'",
            params![
                retractable.conversation_id,
                next.as_deref().map(initial_title).unwrap_or_default()
            ],
        )?;
        super::side_chats::touch_parent(connection, &retractable.conversation_id)?;
        super::side_chats::touch_side_chats(connection, &retractable.conversation_id)?;
    }
    record_message_version(connection, &retractable.conversation_id, true)
}
