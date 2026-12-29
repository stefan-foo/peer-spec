//! Side chats (SPEC-033 REQ-253, REQ-256, REQ-258): a discussion started from an excerpt of a
//! message of another discussion, its parent.
//!
//! - **Starting.** [`Workbench::start_side_chat_draft`] opens a live composer, like a new
//!   discussion's, that carries its link ([`Draft::side_chat_parent`]). While it holds nothing it
//!   stays in memory only (D21); its first non-blank save writes the draft and its link
//!   (`draft_side_chats`, [`save_draft_link`]). One level only: a side chat has no side chats
//!   (D9).
//! - **Posting** creates the discussion's link (`side_chats`, [`record_posted`]); the draft's link
//!   stays as evidence, like the submitted draft it belongs to.
//! - **Reading.** A posted side chat names its parent on its drafts and in the discussion list
//!   ([`SideChatParent`]), and the parent message lists the posted side chats its reader may see
//!   ([`SideChatLink`], [`LINKS`]).
//! - **Independence (D11).** Resolving, reopening, renaming or deleting the parent never changes
//!   its side chats. A side chat's link names its parent by plain ids, not foreign keys: deleting
//!   a parent keeps its tombstone and leaves its side chats' links. Deleting a side chat removes
//!   its own link in the same transaction ([`forget`]), since a deleted discussion keeps its
//!   `conversations` row and no trigger fires.
//! - **Change notices (REQ-256.4).** A change of what a side chat's link shows (posted, renamed,
//!   resolved, reopened, deleted, needs you) advances the parent's change version
//!   ([`touch_parent`]) in the same transaction, and [`super::publish_changed`] then announces
//!   the parent too. The other way round, renaming or deleting a parent advances its posted side
//!   chats' versions ([`touch_side_chats`]), and [`super::publish_changed`] announces them
//!   ([`posted_of_parent`]), so their snapshots read the parent's new title (REQ-254.2, .5).
//!
//! Dependency direction: called by `conversations` (drafts, posting, summaries, deletion,
//! visibility); reads the conversation, message and people tables.
use super::{
    Actor, ComposerPreferences, ComposerRecipient, DiscussionScope, DiscussionVisibility, Draft,
    TransientDraft, excerpt_replies, preferences, required_conversation, valid_id,
};
use crate::{Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension, params};

/// Schema 44 → 45 (SPEC-033): the link of a posted side chat and of a saved, unposted one, and
/// the trigger that removes a draft's link with the draft. New tables, an index and a trigger
/// only; no existing row changes.
pub(crate) const SCHEMA: &str = "
CREATE TABLE side_chats (
    conversation_id TEXT PRIMARY KEY REFERENCES conversations(id),
    parent_conversation_id TEXT NOT NULL,
    parent_message_id TEXT NOT NULL,
    excerpt TEXT NOT NULL CHECK(length(excerpt) BETWEEN 1 AND 4000),
    -- NULL until the side chat's first agent turn established its context.
    context_start TEXT CHECK(context_start IN ('forked','transcript')),
    -- Why a transcript start: not_supported, not_eligible or rejected.
    context_start_reason TEXT
);
CREATE INDEX side_chats_parent ON side_chats(parent_conversation_id,parent_message_id);
-- Kept after posting, like the submitted draft it belongs to.
CREATE TABLE draft_side_chats (
    draft_id TEXT PRIMARY KEY REFERENCES drafts(id),
    parent_conversation_id TEXT NOT NULL,
    parent_message_id TEXT NOT NULL,
    excerpt TEXT NOT NULL CHECK(length(excerpt) BETWEEN 1 AND 4000)
);
CREATE TRIGGER draft_side_chats_deleted BEFORE DELETE ON drafts BEGIN
    DELETE FROM draft_side_chats WHERE draft_id=OLD.id;
END;";

/// Where a side chat came from: its parent discussion, the parent message and the excerpt the
/// person selected there. The link is never changed after the side chat started; the parent's
/// title and the message's author are read as they are now.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SideChatParent {
    pub conversation_id: String,
    pub message_id: String,
    pub excerpt: String,
    /// The parent's current title; `None` when the parent was deleted (REQ-257.2, REQ-258.2).
    pub parent_title: Option<String>,
    /// Who wrote the parent message's current version (REQ-254.5), which interfaces name as the
    /// transcript does; `None` when the parent or the message is gone.
    pub parent_author: Option<SideChatParentAuthor>,
}

/// The author of a side chat's parent message: what wrote it and who wrote it, or whose agent
/// did, like [`super::DiscussionPreview`]'s.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SideChatParentAuthor {
    pub author: Actor,
    pub person: crate::people::PersonRef,
    /// The parent's second agent wrote it, or was sent it.
    pub second_agent: bool,
}

/// A posted side chat of a message, as the message's reader may see it (REQ-256): an owner-only
/// side chat only on its owner's screen, never an unposted or deleted one.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SideChatLink {
    pub conversation_id: String,
    pub title: String,
    /// The side chat needs the person: it is in the list's "Needs you" group
    /// ([`super::DiscussionGroup::NeedsInput`]).
    pub needs_you: bool,
}

/// The parent of a link with its current title and message author, read on `connection`.
/// Errors with `RecoveryRequired` when the parent discussion has no row at all (a deleted one
/// keeps its tombstone).
fn parent(
    connection: &Connection,
    conversation_id: String,
    message_id: String,
    excerpt: String,
) -> Result<SideChatParent, WorkbenchError> {
    let parent_title: Option<String> = connection
        .query_row(
            "SELECT CASE WHEN EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=c.id)
                 THEN NULL ELSE c.title END
             FROM conversations c WHERE c.id=?1",
            [&conversation_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| {
            WorkbenchError::RecoveryRequired("A side chat's parent discussion is missing.".into())
        })?;
    let parent_author = connection
        .query_row(
            "SELECT v.actor,p.id,p.label,p.is_self,p.pin,m.companion_id IS NOT NULL
             FROM messages m JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
             JOIN people p ON p.id=v.person_id
             WHERE m.id=?1 AND m.conversation_id=?2",
            params![message_id, conversation_id],
            |row| {
                Ok(SideChatParentAuthor {
                    author: row.get(0)?,
                    person: crate::people::person_ref(row, 1)?,
                    second_agent: row.get(5)?,
                })
            },
        )
        .optional()?;
    Ok(SideChatParent {
        conversation_id,
        message_id,
        excerpt,
        parent_title,
        parent_author,
    })
}

/// The side-chat link of the draft `draft_id`: its own saved link, or for a reply draft of a
/// posted side chat (`conversation_id`) the discussion's. `None` for any other draft.
pub(super) fn of_draft(
    connection: &Connection,
    draft_id: &str,
    conversation_id: Option<&str>,
) -> Result<Option<SideChatParent>, WorkbenchError> {
    let stored: Option<(String, String, String)> = connection
        .query_row(
            "SELECT parent_conversation_id,parent_message_id,excerpt FROM draft_side_chats WHERE draft_id=?1
             UNION ALL
             SELECT parent_conversation_id,parent_message_id,excerpt FROM side_chats WHERE conversation_id=?2
             LIMIT 1",
            params![draft_id, conversation_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    stored
        .map(|(conversation_id, message_id, excerpt)| {
            parent(connection, conversation_id, message_id, excerpt)
        })
        .transpose()
}

/// The link of the posted side chat `conversation_id`; `None` for any other discussion.
pub(super) fn of_conversation(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<SideChatParent>, WorkbenchError> {
    of_draft(connection, "", Some(conversation_id))
}

/// The link of the posted side chat `conversation_id` as its agent turns read it (SPEC-033
/// REQ-255), with whether its first agent context was already established
/// (`side_chats.context_start` is set); `None` for a discussion that is not a side chat.
pub(crate) fn for_agent(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<(SideChatParent, bool)>, WorkbenchError> {
    let started: Option<bool> = connection
        .query_row(
            "SELECT context_start IS NOT NULL FROM side_chats WHERE conversation_id=?1",
            [conversation_id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(started) = started else {
        return Ok(None);
    };
    let link = of_conversation(connection, conversation_id)?.ok_or_else(|| {
        WorkbenchError::RecoveryRequired("A side chat lost its link while it was read.".into())
    })?;
    Ok(Some((link, started)))
}

/// Records how the first agent context of the side chat `conversation_id` started (REQ-255.7):
/// `forked`, or `transcript` with its `reason`; the same for a fork's first context. Written once;
/// a later context start (Start new session) leaves the first record. Does nothing for any other
/// discussion.
pub(crate) fn record_context_start(
    connection: &Connection,
    conversation_id: &str,
    start: &str,
    reason: Option<&str>,
) -> Result<(), WorkbenchError> {
    for table in ["side_chats", "discussion_forks"] {
        connection.execute(
            &format!(
                "UPDATE {table} SET context_start=?2,context_start_reason=?3
                 WHERE conversation_id=?1 AND context_start IS NULL"
            ),
            params![conversation_id, start, reason],
        )?;
    }
    Ok(())
}

/// `link` with its parent's title and message author read again, for a live value that kept
/// older ones.
pub(super) fn refreshed(
    connection: &Connection,
    link: SideChatParent,
) -> Result<SideChatParent, WorkbenchError> {
    parent(
        connection,
        link.conversation_id,
        link.message_id,
        link.excerpt,
    )
}

/// Writes the link of an unposted side chat's first saved revision, inside the caller's
/// transaction that inserts the draft row.
pub(super) fn save_draft_link(
    connection: &Connection,
    draft_id: &str,
    link: &SideChatParent,
) -> Result<(), WorkbenchError> {
    connection.execute(
        "INSERT INTO draft_side_chats(draft_id,parent_conversation_id,parent_message_id,excerpt)
         VALUES(?1,?2,?3,?4)",
        params![
            draft_id,
            link.conversation_id,
            link.message_id,
            link.excerpt
        ],
    )?;
    Ok(())
}

/// Links the discussion `conversation_id` that the first submission of `draft_id` just created
/// to its parent, when the draft is a side chat's, and advances the parent's change version.
/// Inside the caller's posting transaction; does nothing for any other draft.
pub(super) fn record_posted(
    connection: &Connection,
    draft_id: &str,
    conversation_id: &str,
) -> Result<(), WorkbenchError> {
    let linked = connection.execute(
        "INSERT INTO side_chats(conversation_id,parent_conversation_id,parent_message_id,excerpt)
         SELECT ?2,parent_conversation_id,parent_message_id,excerpt FROM draft_side_chats WHERE draft_id=?1",
        params![draft_id, conversation_id],
    )?;
    if linked == 1 {
        touch_parent(connection, conversation_id)?;
    }
    Ok(())
}

/// Advances the change version of the live parent of the side chat `conversation_id`, so its
/// next `ConversationChanged` notice is newer and readers refresh its message links. Call inside
/// the transaction that changed what the link shows (or right after it, under the writer); does
/// nothing for a discussion that is not a side chat or whose parent was deleted.
pub(super) fn touch_parent(
    connection: &Connection,
    conversation_id: &str,
) -> Result<(), WorkbenchError> {
    connection.execute(
        "UPDATE conversations SET version=version+1
         WHERE id=(SELECT parent_conversation_id FROM side_chats WHERE conversation_id=?1)
           AND NOT EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=conversations.id)",
        [conversation_id],
    )?;
    Ok(())
}

/// Advances the change versions of the posted, undeleted side chats and forks of
/// `parent_conversation_id`, so their next `ConversationChanged` notices are newer and their
/// readers read its new title. Call inside the transaction that renames or deletes the parent.
pub(super) fn touch_side_chats(
    connection: &Connection,
    parent_conversation_id: &str,
) -> Result<(), WorkbenchError> {
    connection.execute(
        "UPDATE conversations SET version=version+1
         WHERE id IN (SELECT conversation_id FROM side_chats WHERE parent_conversation_id=?1
                      UNION ALL SELECT conversation_id FROM discussion_forks WHERE source_conversation_id=?1)
           AND NOT EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=conversations.id)",
        [parent_conversation_id],
    )?;
    Ok(())
}

/// The posted, undeleted side chats and forks of `parent_conversation_id` with their change
/// versions, for announcing them after it changed ([`super::publish_changed`]).
pub(super) fn posted_of_parent(
    connection: &Connection,
    parent_conversation_id: &str,
) -> Result<Vec<(String, i64)>, WorkbenchError> {
    let mut query = connection.prepare_cached(
        "SELECT c.id,c.version FROM (
             SELECT conversation_id FROM side_chats WHERE parent_conversation_id=?1
             UNION ALL SELECT conversation_id FROM discussion_forks WHERE source_conversation_id=?1
         ) s JOIN conversations c ON c.id=s.conversation_id
         WHERE NOT EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=c.id)",
    )?;
    Ok(query
        .query_map([parent_conversation_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?)
}

/// The live parent of the side chat `conversation_id`; `None` for a discussion that is not a side
/// chat or whose parent was deleted.
pub(super) fn live_parent(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT s.parent_conversation_id FROM side_chats s WHERE s.conversation_id=?1
               AND NOT EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=s.parent_conversation_id)",
            [conversation_id],
            |row| row.get(0),
        )
        .optional()?)
}

/// Removes the link of the side chat `conversation_id` that is being deleted, inside the deletion
/// transaction, after advancing its parent's change version (REQ-258.3).
pub(super) fn forget(connection: &Connection, conversation_id: &str) -> Result<(), WorkbenchError> {
    touch_parent(connection, conversation_id)?;
    connection.execute(
        "DELETE FROM side_chats WHERE conversation_id=?1",
        [conversation_id],
    )?;
    Ok(())
}

/// The number of posted side chats of `conversation_id` that its deletion keeps (REQ-258.2).
pub(super) fn kept(connection: &Connection, conversation_id: &str) -> Result<u32, WorkbenchError> {
    let count: i64 = connection.query_row(
        "SELECT COUNT(*) FROM side_chats WHERE parent_conversation_id=?1",
        [conversation_id],
        |row| row.get(0),
    )?;
    u32::try_from(count)
        .map_err(|_| WorkbenchError::RecoveryRequired("Too many side chats to count.".into()))
}

/// Refuses `visibility` for a side chat of `link`'s parent: a side chat of an owner-only
/// discussion is owner-only too (D10). Errors: `InvalidInput`.
pub(super) fn require_visibility(
    connection: &Connection,
    link: &SideChatParent,
    visibility: DiscussionVisibility,
) -> Result<(), WorkbenchError> {
    if visibility == DiscussionVisibility::OnlyMe {
        return Ok(());
    }
    let parent: DiscussionVisibility = connection.query_row(
        "SELECT visibility FROM conversations WHERE id=?1",
        [&link.conversation_id],
        |row| row.get(0),
    )?;
    if parent == DiscussionVisibility::OnlyMe {
        return Err(WorkbenchError::InvalidInput(
            "A side chat of a discussion only you can see is visible to you only.".into(),
        ));
    }
    Ok(())
}

/// The SQL expression, over a message `m`, of the JSON array of its side chats' links
/// ([`SideChatLink`], decoded by [`links_from_json`]); NULL for a message without any. A link
/// is a posted, undeleted side chat of the message that is visible to everyone or was started
/// by this device's person (an owner-only discussion never leaves its owner's device, so every
/// one the store holds is this person's; the rule stays explicit). Ordered by last activity,
/// newest first (REQ-257.3).
pub(super) static LINKS: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    format!(
        "(SELECT json_group_array(json_object('conversation_id',k.id,'title',k.title,
                 'needs_you',json(CASE WHEN k.needs_you THEN 'true' ELSE 'false' END)))
          FROM (SELECT c.id,c.title,(c.resolved=0 AND {needs_you}) AS needs_you
                FROM side_chats sc JOIN conversations c ON c.id=sc.conversation_id
                WHERE sc.parent_conversation_id=m.conversation_id AND sc.parent_message_id=m.id
                  AND NOT EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=c.id)
                  AND ({everyone} OR (SELECT sp.is_self FROM messages sm
                         JOIN message_versions sv ON sv.message_id=sm.id AND sv.version=1
                         JOIN people sp ON sp.id=sv.person_id
                         WHERE sm.conversation_id=c.id ORDER BY sm.ordinal LIMIT 1)=1)
                ORDER BY (SELECT MAX(ordinal) FROM messages WHERE conversation_id=c.id) DESC,
                         c.ordinal DESC) k
          HAVING count(*)>0)",
        needs_you = *super::summaries::NEEDS_YOU,
        everyone = super::VISIBLE_TO_EVERYONE,
    )
});

/// Decodes the JSON array [`LINKS`] builds.
pub(super) fn links_from_json(text: &str) -> Result<Vec<SideChatLink>, serde_json::Error> {
    serde_json::from_str(text)
}

impl Workbench {
    /// Opens an empty composer of a side chat of the posted message `parent_message_id` of the
    /// discussion `parent_conversation_id`, about `excerpt` (REQ-253), without creating durable
    /// data: it stays in memory until its first non-blank save, which saves its link with it
    /// (D21). The side chat belongs to the parent's specification or project, has no document
    /// anchor, goes to your agent with the last saved discussion model (the parent's when no
    /// model seed has been saved) and the parent's access choices, and is
    /// visible to you only when the specification offers the choice or the parent is visible to
    /// you only (D10); otherwise it is visible to everyone. The core names the new draft.
    ///
    /// Errors: `InvalidInput` for a malformed id, a blank excerpt, a message that is not a posted
    /// message of the parent, or a parent that is itself a side chat (D9); `Limit` for an excerpt
    /// over [`super::MAX_EXCERPT_CHARACTERS`]; `Conflict` for a deleted parent; the refusals of
    /// [`super::DiscussionOwner::require_available`] where no discussion can be started.
    pub fn start_side_chat_draft(
        &self,
        parent_conversation_id: &str,
        parent_message_id: &str,
        excerpt: &str,
    ) -> Result<Draft, WorkbenchError> {
        valid_id(parent_conversation_id)?;
        valid_id(parent_message_id)?;
        excerpt_replies::valid_excerpt(excerpt)?;
        let mut state = self.writer()?;
        let connection = &state.store.connection;
        let parent = required_conversation(connection, parent_conversation_id)?;
        let posted: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE id=?1 AND conversation_id=?2)",
            params![parent_message_id, parent_conversation_id],
            |row| row.get(0),
        )?;
        if !posted {
            return Err(WorkbenchError::InvalidInput(
                "Only a posted message of the discussion can start a side chat.".into(),
            ));
        }
        if of_conversation(connection, parent_conversation_id)?.is_some() {
            return Err(WorkbenchError::InvalidInput(
                "A side chat has no side chats of its own. Reply in it instead.".into(),
            ));
        }
        parent.owner()?.require_available(connection)?;
        let link = self::parent(
            connection,
            parent_conversation_id.to_owned(),
            parent_message_id.to_owned(),
            excerpt.to_owned(),
        )?;
        let parent_preferences = preferences::for_conversation(connection, parent_conversation_id)?;
        let mut draft = Draft {
            composer_preferences: ComposerPreferences {
                to: ComposerRecipient::OwnAgent,
                model: crate::preferences::inline_chat_defaults_at(self.core.directory())?
                    .or(parent_preferences.model),
                // The mode and specification changes carry over; "Allow for this discussion"
                // belongs to the parent.
                mode: parent_preferences.mode,
                commands_allowed: false,
                app_screenshots_allowed: false,
            },
            scope: DiscussionScope::Global,
            visibility: DiscussionVisibility::Everyone,
            id: uuid::Uuid::new_v4().to_string(),
            specification_id: parent.specification_id,
            project_id: parent.project_id,
            conversation_id: None,
            revision: 1,
            title: String::new(),
            body: String::new(),
            attachments: Vec::new(),
            excerpt_replies: Vec::new(),
            viewer_contexts: Vec::new(),
            side_chat_parent: Some(link),
        };
        if parent.visibility == DiscussionVisibility::OnlyMe
            || self.offers_visibility_choice(connection, &draft)?
        {
            draft.visibility = DiscussionVisibility::OnlyMe;
        }
        super::start_transient_discussion(
            &mut state,
            TransientDraft {
                draft,
                inline: None,
                durable_revision: None,
            },
            true,
        )
    }
}

#[cfg(test)]
#[path = "side_chats_tests.rs"]
mod tests;
