//! Forks: a new discussion that starts with a copy of another one's messages up to a chosen point,
//! so the person can continue in another direction while the source stays as it is.
//!
//! - **The point.** A fork starts at an agent's answer, any of them, and copies everything up to
//!   and including it ([`Workbench::fork_discussion`]).
//! - **Copies, not links.** The fork owns its messages, so deleting the source never empties it.
//!   What belongs to the source's agent runs stays there: work steps, suggestions, questions and
//!   requests to agents. `forked_messages` names what each copy was made from, also through a fork
//!   of a fork.
//! - **Agent.** The fork's first turn continues a copy of the provider session that wrote the
//!   answer, cut after it (`agent::fork_start`); where the provider cannot, its new session
//!   receives the copied messages, as every first turn does.
//! - **Privacy.** A copy is never posted again to other people: a fork is visible to you only where
//!   its specification or project is or was shared, or another person wrote a copied message.
//! - **Change notices.** Renaming or deleting the source advances its forks' change versions, like
//!   its side chats' ([`super::side_chats::touch_side_chats`]).
use super::{
    Actor, ComposerPreferences, ComposerRecipient, DiscussionScope, DiscussionVisibility, Draft,
    deletion, excerpt_replies, message_authorship, preferences, publish_changed,
    required_conversation, required_draft, valid_id,
};
use crate::attachments::Holder;
use crate::{Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashMap;

/// Schema 54 → 55: where a fork came from, what each of its copies was made from, and the trigger
/// that removes a copy's row with it. New tables, an index and a trigger only; no existing row
/// changes.
pub(crate) const SCHEMA: &str = "
CREATE TABLE discussion_forks (
    conversation_id TEXT PRIMARY KEY REFERENCES conversations(id),
    -- A plain id, like a side chat's parent: a deleted source leaves its forks.
    source_conversation_id TEXT NOT NULL,
    -- NULL until the fork's first agent turn established its context.
    context_start TEXT CHECK(context_start IN ('forked','transcript')),
    context_start_reason TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX discussion_forks_source ON discussion_forks(source_conversation_id);
CREATE TABLE forked_messages (
    message_id TEXT PRIMARY KEY REFERENCES messages(id),
    -- [[id, version], ...]: the message as first posted, then each copy down to the one copied
    -- here. Plain ids: any of them may be deleted.
    sources TEXT NOT NULL CHECK(json_valid(sources))
);
CREATE TRIGGER forked_messages_deleted BEFORE DELETE ON messages BEGIN
    DELETE FROM forked_messages WHERE message_id=OLD.id;
END;";

/// A discussion [`Workbench::fork_discussion`] just created, with its message box.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DiscussionFork {
    pub conversation_id: String,
    pub draft: Draft,
}

/// Where a fork came from, as its transcript shows it after the copied messages.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ForkOrigin {
    pub conversation_id: String,
    /// The source's current title; `None` when it was deleted.
    pub title: Option<String>,
    /// The fork's own copy of the last message it took from the source.
    pub last_message_id: String,
}

/// Where the fork `conversation_id` came from; `None` for any other discussion.
pub(super) fn origin(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<ForkOrigin>, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT f.source_conversation_id,
                CASE WHEN EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=c.id)
                    THEN NULL ELSE c.title END,
                (SELECT m.id FROM messages m JOIN forked_messages k ON k.message_id=m.id
                 WHERE m.conversation_id=f.conversation_id ORDER BY m.ordinal DESC LIMIT 1)
             FROM discussion_forks f LEFT JOIN conversations c ON c.id=f.source_conversation_id
             WHERE f.conversation_id=?1",
            [conversation_id],
            |row| {
                Ok(ForkOrigin {
                    conversation_id: row.get(0)?,
                    title: row.get(1)?,
                    last_message_id: row.get(2)?,
                })
            },
        )
        .optional()?)
}

/// A fork as its agent turns read it.
pub(crate) struct ForkPoint {
    /// The run of the main agent's last copied answer.
    pub run_id: String,
    /// The fork's first agent context was already established.
    pub started: bool,
}

/// The point the fork `conversation_id` starts from; `None` for any other discussion.
pub(crate) fn point(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<ForkPoint>, WorkbenchError> {
    Ok(connection
        .query_row(
            // An agent's answer has the identity of its run. The second agent's messages after it
            // are not of that session.
            "SELECT json_extract(k.sources,'$[0][0]'),f.context_start IS NOT NULL
             FROM discussion_forks f JOIN messages m ON m.conversation_id=f.conversation_id
             JOIN forked_messages k ON k.message_id=m.id
             WHERE f.conversation_id=?1 AND m.companion_id IS NULL
               AND m.actor NOT IN ('local-human','peer-spec') ORDER BY m.ordinal DESC LIMIT 1",
            [conversation_id],
            |row| {
                Ok(ForkPoint {
                    run_id: row.get(0)?,
                    started: row.get(1)?,
                })
            },
        )
        .optional()?)
}

/// Removes the link of the deleted fork `conversation_id`, whose `conversations` row stays as a
/// tombstone. Inside the caller's deletion transaction.
pub(super) fn forget(connection: &Connection, conversation_id: &str) -> Result<(), WorkbenchError> {
    connection.execute(
        "DELETE FROM discussion_forks WHERE conversation_id=?1",
        [conversation_id],
    )?;
    Ok(())
}

/// SQL condition, for a `conversations` row aliased `c`, that its specification or project is or
/// was shared, or joined.
const REACHES_OTHERS: &str =
    "(EXISTS(SELECT 1 FROM shares s JOIN specifications p ON p.id=s.specification_id
                WHERE p.id=c.specification_id OR p.project_id=c.project_id)
             OR EXISTS(SELECT 1 FROM replica_bindings b
                WHERE b.specification_id=c.specification_id OR b.project_id=c.project_id))";

/// Whether the specification or project of `conversation_id` is or was shared, or joined.
pub(crate) fn reaches_others(
    connection: &Connection,
    conversation_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        &format!("SELECT {REACHES_OTHERS} FROM conversations c WHERE c.id=?1"),
        [conversation_id],
        |row| row.get(0),
    )?)
}

/// Whether copying the discussion `conversation_id` up to `last_message_id` could show other people
/// something again, or for the first time: a share in any state, or a joined specification or
/// project, takes new discussions along (a project's also with any of its specifications).
fn may_reach_others(
    connection: &Connection,
    conversation_id: &str,
    last_message_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        &format!(
            "SELECT {REACHES_OTHERS}
             OR EXISTS(SELECT 1 FROM messages m WHERE m.conversation_id=c.id
                AND m.ordinal<=(SELECT ordinal FROM messages WHERE id=?2)
                AND (m.person_id<>?3 OR m.requested_by IS NOT NULL))
         FROM conversations c WHERE c.id=?1"
        ),
        params![
            conversation_id,
            last_message_id,
            crate::people::SELF_PERSON_ID
        ],
        |row| row.get(0),
    )?)
}

/// One message of the source that a fork copies.
struct Copied {
    id: String,
    version: i64,
    replies_to: Option<String>,
}

/// The current versions of the messages of `conversation_id` up to `last_message_id`, oldest first.
fn messages_until(
    connection: &Connection,
    conversation_id: &str,
    last_message_id: &str,
) -> Result<Vec<Copied>, WorkbenchError> {
    let mut query = connection.prepare(
        "SELECT id,version,replies_to FROM messages
         WHERE conversation_id=?1 AND ordinal<=(SELECT ordinal FROM messages WHERE id=?2)
         ORDER BY ordinal",
    )?;
    Ok(query
        .query_map(params![conversation_id, last_message_id], |row| {
            Ok(Copied {
                id: row.get(0)?,
                version: row.get(1)?,
                replies_to: row.get(2)?,
            })
        })?
        .collect::<Result<_, _>>()?)
}

/// Copies `messages` to the discussion `fork` in order, each as a first version with its author
/// and time, its files, excerpt replies and viewer selections, and leaves the fork read. Requests
/// to agents are not copied: nobody is asked again.
fn copy_messages(
    connection: &Connection,
    fork: &str,
    messages: &[Copied],
) -> Result<(), WorkbenchError> {
    let mut copies: HashMap<&str, String> = HashMap::new();
    for message in messages {
        let copy = uuid::Uuid::new_v4().to_string();
        let replies_to = message
            .replies_to
            .as_deref()
            .and_then(|source| copies.get(source));
        connection.execute(
            "INSERT INTO messages(id,conversation_id,version,actor,person_id,sync,replies_to,suggested_replies,requested_by,companion_id)
             SELECT ?1,?2,1,v.actor,v.person_id,'committed',?5,m.suggested_replies,m.requested_by,m.companion_id
             FROM messages m JOIN message_versions v ON v.message_id=m.id AND v.version=?4 WHERE m.id=?3",
            params![copy, fork, message.id, message.version, replies_to],
        )?;
        connection.execute(
            "INSERT INTO message_versions(message_id,version,body,actor,person_id,recorded_at)
             SELECT ?1,1,body,actor,person_id,recorded_at FROM message_versions
             WHERE message_id=?2 AND version=?3",
            params![copy, message.id, message.version],
        )?;
        connection.execute(
            "INSERT INTO forked_messages(message_id,sources) VALUES(?1,json_insert(COALESCE(
                 (SELECT sources FROM forked_messages WHERE message_id=?2),'[]'),'$[#]',json_array(?2,?3)))",
            params![copy, message.id, message.version],
        )?;
        let (from, to) = (Holder::Message(&message.id), Holder::Message(&copy));
        crate::attachments::copy(connection, from, to, None)?;
        crate::plugins::ask_context::copy(connection, from, to)?;
        excerpt_replies::copy(connection, from, to)?;
        excerpt_replies::quote_copies(connection, &copy, |quoted| copies.get(quoted).cloned())?;
        copies.insert(&message.id, copy);
    }
    let version = i64::try_from(messages.len())
        .map_err(|_| WorkbenchError::Limit("The discussion has too many messages.".into()))?;
    connection.execute(
        "UPDATE conversations SET message_version=?2,read_message_version=?2 WHERE id=?1",
        params![fork, version],
    )?;
    Ok(())
}

impl Workbench {
    /// Starts a new discussion with a copy of `conversation_id` up to `message_id`, and leaves the
    /// source unchanged. `message_id` is an agent's answer, the last one copied. The fork's message
    /// box is empty and no agent starts.
    ///
    /// The fork belongs to the same specification or project and is about the same passage. It
    /// keeps the title, which the agent may replace as the fork takes its own course, and the
    /// model and mode; permissions given to the source's agent stay there.
    ///
    /// # Errors
    ///
    /// `InvalidInput` for a side chat, for a person's message and for a malformed id;
    /// `Unavailable` for a message that is not in the discussion; `Conflict` for a deleted
    /// discussion; the refusals of [`super::DiscussionOwner::require_available`].
    pub fn fork_discussion(
        &self,
        conversation_id: &str,
        message_id: &str,
    ) -> Result<DiscussionFork, WorkbenchError> {
        valid_id(conversation_id)?;
        valid_id(message_id)?;
        let state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        deletion::require_live(&transaction, conversation_id)?;
        let source = required_conversation(&transaction, conversation_id)?;
        source.owner()?.require_available(&transaction)?;
        if super::side_chats::of_conversation(&transaction, conversation_id)?.is_some() {
            return Err(WorkbenchError::InvalidInput(
                "A side chat cannot be forked. Fork its parent discussion instead.".into(),
            ));
        }
        let point = message_authorship(&transaction, message_id)?
            .filter(|message| message.conversation_id == conversation_id)
            .ok_or_else(|| {
                WorkbenchError::Unavailable("The message is no longer in this discussion.".into())
            })?;
        if !matches!(point.author, Actor::Provider { .. }) {
            return Err(WorkbenchError::InvalidInput(
                "A discussion is forked from an agent's answer.".into(),
            ));
        }
        let messages = messages_until(&transaction, conversation_id, message_id)?;
        let fork = uuid::Uuid::new_v4().to_string();
        let visibility = if may_reach_others(&transaction, conversation_id, message_id)? {
            DiscussionVisibility::OnlyMe
        } else {
            source.visibility
        };
        let composer = ComposerPreferences {
            to: ComposerRecipient::OwnAgent,
            commands_allowed: false,
            app_screenshots_allowed: false,
            ..preferences::for_conversation(&transaction, conversation_id)?
        }
        .encoded()?;
        transaction.execute(
            "INSERT INTO conversations(id,specification_id,project_id,title,title_origin,scope,composer_preferences,visibility)
             VALUES(?1,?2,?3,?4,'fallback',?5,?6,?7)",
            params![
                fork,
                source.specification_id,
                source.project_id,
                source.title,
                source.scope.as_str(),
                composer,
                visibility.as_str()
            ],
        )?;
        transaction.execute(
            "INSERT INTO discussion_forks(conversation_id,source_conversation_id) VALUES(?1,?2)",
            params![fork, conversation_id],
        )?;
        copy_messages(&transaction, &fork, &messages)?;
        let draft_id = uuid::Uuid::new_v4().to_string();
        transaction.execute(
            "INSERT INTO drafts(id,specification_id,project_id,conversation_id,revision,scope,composer_preferences,visibility)
             VALUES(?1,?2,?3,?4,1,?5,?6,?7)",
            params![
                draft_id,
                source.specification_id,
                source.project_id,
                fork,
                source.scope.as_str(),
                composer,
                visibility.as_str()
            ],
        )?;
        transaction.execute(
            "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,1,?2,'')",
            params![draft_id, source.title],
        )?;
        if source.scope == DiscussionScope::Inline {
            // The passage the source is attached to now becomes the fork's own.
            transaction.execute(
                "INSERT INTO discussion_anchors(draft_id,source_revision,original_evidence,evidence_digest,digest_version)
                 SELECT ?1,source_revision,evidence,evidence_digest,digest_version FROM (
                     SELECT version,source_revision,evidence,evidence_digest,digest_version
                         FROM discussion_reattachments WHERE conversation_id=?2
                     UNION ALL
                     SELECT 1,a.source_revision,a.original_evidence,a.evidence_digest,a.digest_version
                         FROM conversation_anchors c JOIN discussion_anchors a ON a.draft_id=c.draft_id
                         WHERE c.conversation_id=?2)
                 ORDER BY version DESC LIMIT 1",
                params![draft_id, conversation_id],
            )?;
            transaction.execute(
                "INSERT INTO conversation_anchors(conversation_id,draft_id) VALUES(?1,?2)",
                params![fork, draft_id],
            )?;
        }
        let draft = required_draft(&transaction, &draft_id)?;
        transaction.commit()?;
        publish_changed(&state, &fork)?;
        Ok(DiscussionFork {
            conversation_id: fork,
            draft,
        })
    }
}
