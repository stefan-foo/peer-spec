//! Conversation snapshot, editable-message eligibility and message paging (REQ-047.1, 047.3; design §6).
//!
//! The native app used to decide these itself: `ConversationSession.editableMessage` picked the
//! message a person may still correct, and `loadMessages(after:)` with a client-side page size of
//! 50 reset the transcript to its first page after every post (F-11). The core now owns both:
//!
//! - **Editable message.** The newest message of the conversation, only when the own person wrote it, no
//!   provider turn is active for it (agent turns of a Single worker queue do not count, as in the
//!   queue's own presentation) and no run, queued or settled, captured its version or a later one.
//!   Interface-local states (a post or a start still in flight, an open correction sheet) stay in
//!   the interface; the core still refuses a correction of a captured message (`correct_message`).
//! - **Paging.** Pages follow submission order and are addressed by the ordinal of the message
//!   before them, so a page never depends on wall-clock time. The core owns the page size.
//!   [`Workbench::latest_message_page`] and [`Workbench::message_page_containing`] return the page
//!   of the forward walk that holds the newest or a given message, so posting shows the new
//!   message instead of resetting to the first page.
//!
//! Every query reads one consistent transaction on the read pool; the writer is never taken.
use super::*;

/// Messages per transcript page; interfaces never hard-code it.
pub const MESSAGE_PAGE_SIZE: usize = 50;

/// One conversation with the derived state its interface needs, read in one consistent snapshot.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ConversationSnapshot {
    pub conversation: Conversation,
    /// The own message the person may still correct, when there is one.
    pub editable_message_id: Option<String>,
    /// The conversation's newest personal run whose provider turn is in progress. A run the
    /// specification's Single worker executes for a queued request is not the discussion's own.
    pub active_run_id: Option<String>,
    /// The conversation's newest personal run of any status, with the same filtering.
    pub latest_run_id: Option<String>,
    /// The person dismissed the failure of the run `latest_run_id` names
    /// (`Workbench::dismiss_run_failure`); false without one or while it was not dismissed.
    pub latest_run_failure_dismissed: bool,
    /// Present when the discussion's agent context runs under an older containment policy than
    /// a new context would (D20, SCN-258); starting a new agent context applies the newer one.
    pub newer_containment_policy: Option<crate::agent::ContainmentPolicyNotice>,
    /// Other people whose agents are introduced here, so others may tag them (SPEC-018
    /// REQ-115.1): each posted a message here addressed to their own agent. Empty in a
    /// discussion nobody else takes part in.
    pub introduced_agents: Vec<crate::people::PersonRef>,
    /// While this device's agent cooks here (the discussion's own turn), the ordinal of the
    /// message that started the turn: another person's later human message may steer it
    /// (REQ-115.7, "Steer my agent"). `None` while nothing runs.
    pub steerable_after_ordinal: Option<i64>,
}

/// One transcript page. `after` is the cursor that produced it: the ordinal of the message
/// before the page, or 0 for the first page. The next page starts after the last message.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct MessagePage {
    pub after: i64,
    pub messages: Vec<Message>,
    /// Whether messages follow this page.
    pub has_more: bool,
}

impl Workbench {
    /// Reads a conversation with its editable message in one consistent snapshot.
    pub fn conversation_snapshot(
        &self,
        conversation_id: &str,
    ) -> Result<ConversationSnapshot, WorkbenchError> {
        let reads = self.core.reads()?;
        let transaction = reads.unchecked_transaction()?;
        let conversation = required_conversation(&transaction, conversation_id)?;
        let editable_message_id = editable_message_id(&transaction, &conversation)?;
        let (active_run_id, latest_run_id) =
            crate::agent::personal_run_ids(&transaction, conversation_id)?;
        let latest_run_failure_dismissed = match &latest_run_id {
            Some(run_id) => crate::agent::failure_dismissed(&transaction, run_id)?,
            None => false,
        };
        let newer_containment_policy =
            crate::agent::containment_notice(&transaction, conversation_id)?;
        let introduced_agents =
            super::agent_requests::introduced_agents(&transaction, conversation_id)?;
        let steerable_after_ordinal =
            crate::agent::steerable_after_ordinal(&transaction, conversation_id)?;
        Ok(ConversationSnapshot {
            conversation,
            editable_message_id,
            active_run_id,
            latest_run_id,
            latest_run_failure_dismissed,
            newer_containment_policy,
            introduced_agents,
            steerable_after_ordinal,
        })
    }

    /// One page of current message versions after the message with ordinal `after` (0 for the first page).
    pub fn message_page(
        &self,
        conversation_id: &str,
        after: i64,
    ) -> Result<MessagePage, WorkbenchError> {
        let reads = self.core.reads()?;
        let transaction = reads.unchecked_transaction()?;
        let conversation = required_conversation(&transaction, conversation_id)?;
        page_after(
            &transaction,
            &self.message_readers(&transaction, &conversation)?,
            conversation_id,
            after,
        )
    }

    /// The page of the forward walk from the first page that holds the newest message; the first
    /// page, empty, when nothing was posted. Call it after posting instead of returning to page 1.
    pub fn latest_message_page(
        &self,
        conversation_id: &str,
    ) -> Result<MessagePage, WorkbenchError> {
        let reads = self.core.reads()?;
        let transaction = reads.unchecked_transaction()?;
        let conversation = required_conversation(&transaction, conversation_id)?;
        let count: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM messages WHERE conversation_id=?1",
            [conversation_id],
            |row| row.get(0),
        )?;
        let after = page_start(&transaction, conversation_id, count.saturating_sub(1))?;
        page_after(
            &transaction,
            &self.message_readers(&transaction, &conversation)?,
            conversation_id,
            after,
        )
    }

    /// The page of the forward walk that holds `message_id`, for revealing a search result or an
    /// answer. A message of another conversation is unavailable.
    pub fn message_page_containing(
        &self,
        conversation_id: &str,
        message_id: &str,
    ) -> Result<MessagePage, WorkbenchError> {
        let reads = self.core.reads()?;
        let transaction = reads.unchecked_transaction()?;
        let conversation = required_conversation(&transaction, conversation_id)?;
        let exists: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE id=?1 AND conversation_id=?2)",
            params![message_id, conversation_id],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(WorkbenchError::Unavailable(
                "The message does not exist in this conversation.".into(),
            ));
        }
        let position: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM messages WHERE conversation_id=?1
             AND ordinal<(SELECT ordinal FROM messages WHERE id=?2)",
            params![conversation_id, message_id],
            |row| row.get(0),
        )?;
        let after = page_start(&transaction, conversation_id, position)?;
        page_after(
            &transaction,
            &self.message_readers(&transaction, &conversation)?,
            conversation_id,
            after,
        )
    }
}

/// The ordinal before the page that holds the message at 0-based `position`, or 0 for the first page.
fn page_start(
    connection: &Connection,
    conversation_id: &str,
    position: i64,
) -> Result<i64, WorkbenchError> {
    let size = MESSAGE_PAGE_SIZE as i64;
    let start = position - position % size;
    if start == 0 {
        return Ok(0);
    }
    Ok(connection.query_row(
        "SELECT ordinal FROM messages WHERE conversation_id=?1 ORDER BY ordinal LIMIT 1 OFFSET ?2",
        params![conversation_id, start - 1],
        |row| row.get(0),
    )?)
}

fn page_after(
    connection: &Connection,
    readers: &MessageReaders,
    conversation_id: &str,
    after: i64,
) -> Result<MessagePage, WorkbenchError> {
    let mut query = connection.prepare(&format!(
        "SELECT {MESSAGE_COLUMNS}
         FROM messages m JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
         {PERSON_JOIN} WHERE m.conversation_id=?1 AND m.ordinal>?2 ORDER BY m.ordinal LIMIT ?3"
    ))?;
    let mut messages = query
        .query_map(
            params![conversation_id, after, MESSAGE_PAGE_SIZE as i64 + 1],
            message_row(readers),
        )?
        .collect::<Result<Vec<_>, _>>()?;
    let has_more = messages.len() > MESSAGE_PAGE_SIZE;
    messages.truncate(MESSAGE_PAGE_SIZE);
    Ok(MessagePage {
        after,
        messages,
        has_more,
    })
}

/// Applies the editable-message rule to committed rows: only the own person's message
/// ([`super::is_own_human_message`]) can be corrected.
fn editable_message_id(
    connection: &Connection,
    conversation: &Conversation,
) -> Result<Option<String>, WorkbenchError> {
    let sql = format!(
        "SELECT m.id FROM messages m
         WHERE m.conversation_id=?1 AND m.actor=?3 AND m.person_id=?4
           AND m.ordinal=(SELECT MAX(ordinal) FROM messages WHERE conversation_id=?1)
           AND NOT EXISTS (
               SELECT 1 FROM agent_runs r WHERE r.conversation_id=?1
                 AND {active} AND NOT {worker})
           AND NOT EXISTS (
               SELECT 1 FROM agent_runs r WHERE r.conversation_id=?1
                 AND json_extract(r.snapshot,'$.captured_message_version')>=?2)",
        active = crate::agent::ACTIVE_RUN,
        worker = crate::agent::WORKER_RUN,
    );
    Ok(connection
        .query_row(
            &sql,
            params![
                conversation.id,
                conversation.message_version,
                actor::LOCAL_HUMAN,
                crate::people::SELF_PERSON_ID
            ],
            |row| row.get(0),
        )
        .optional()?)
}

/// The newest message another person wrote in `conversation_id` after your last message to your
/// own agent (SPEC-020 SCN-393); `None` when none follows it or you never wrote to your agent.
pub(crate) fn person_message_after_own_agent_message(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT later.id FROM messages later
             WHERE later.conversation_id=?1 AND later.actor=?2 AND later.person_id!=?3
               AND later.ordinal>(SELECT MAX(ordinal) FROM messages WHERE conversation_id=?1
                   AND actor=?2 AND person_id=?3 AND addressed_agent_owner=?3)
             ORDER BY later.ordinal DESC LIMIT 1",
            params![
                conversation_id,
                actor::LOCAL_HUMAN,
                crate::people::SELF_PERSON_ID
            ],
            |row| row.get(0),
        )
        .optional()?)
}

/// Whether a message a person wrote follows the message `message_id` in the conversation. A
/// message that is not in the conversation has no followers: the answer is `false`, not an error,
/// because a suggestion may name the run that produced it before any answer was committed.
pub(crate) fn has_following_person_message(
    connection: &Connection,
    conversation_id: &str,
    message_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM messages later
         WHERE later.conversation_id=?1 AND later.actor=?3
           AND later.ordinal>(SELECT ordinal FROM messages WHERE id=?2 AND conversation_id=?1))",
        params![conversation_id, message_id, actor::LOCAL_HUMAN],
        |row| row.get(0),
    )?)
}
