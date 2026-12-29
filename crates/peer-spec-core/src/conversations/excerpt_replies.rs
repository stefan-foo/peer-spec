//! Excerpt replies (SPEC-033 REQ-251, REQ-252): an excerpt of a posted message of the same
//! discussion with the person's note, held in order by a draft revision, a waiting follow-up or a
//! posted message.
//!
//! Holders reference their excerpt replies through link tables, one per holder kind, like
//! attachments ([`crate::attachments::Holder`]): each draft revision has its own list (adding,
//! editing or removing one is a new draft revision, and every new revision keeps the list of the
//! one it follows), a waiting follow-up and a posted message keep the list they were given. A
//! posted message's list is immutable; correcting the message keeps it (D16). The schema's
//! triggers remove a holder's rows with it.
//!
//! A source is the id of a posted message of the same discussion, checked when a draft takes an
//! excerpt reply and again when the excerpt replies are posted or queued ([`require_sources`]).
//! Moving excerpt replies back into a draft (withdrawal, Edit on a follow-up) keeps them as they
//! were. A source that was withdrawn later is reported as such ([`ExcerptReply::source_withdrawn`]);
//! being a source never keeps a message from being withdrawn (D20).
//!
//! Depends on `attachments` (the holder identities) and the conversation tables; `conversations`,
//! `agent::follow_ups`, `agent::steering` and `agent::capture` call it inside their own
//! transactions.
use super::{Draft, drafts, required_draft, stale_draft, valid_id};
use crate::attachments::{Holder, HolderKind};
use crate::{Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter, types::Value};
use std::collections::HashMap;

/// Schema 44 → 45 (SPEC-033): the excerpt replies of draft revisions, waiting follow-ups and
/// posted messages, and the triggers that remove them with their holder. New tables and triggers
/// only; no existing row changes. Part of the same schema step as the side-chat tables
/// ([`super::side_chats::SCHEMA`]).
pub(crate) const SCHEMA: &str = "
CREATE TABLE draft_excerpt_replies (
    draft_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    source_message_id TEXT NOT NULL,
    excerpt TEXT NOT NULL CHECK(length(excerpt) BETWEEN 1 AND 4000),
    note TEXT NOT NULL,
    PRIMARY KEY(draft_id,revision,ordinal),
    FOREIGN KEY(draft_id,revision) REFERENCES draft_versions(draft_id,revision)
);
CREATE TABLE follow_up_excerpt_replies (
    follow_up_id TEXT NOT NULL REFERENCES discussion_follow_ups(id),
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    source_message_id TEXT NOT NULL,
    excerpt TEXT NOT NULL CHECK(length(excerpt) BETWEEN 1 AND 4000),
    note TEXT NOT NULL,
    PRIMARY KEY(follow_up_id,ordinal)
);
CREATE TABLE message_excerpt_replies (
    message_id TEXT NOT NULL REFERENCES messages(id),
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    source_message_id TEXT NOT NULL,
    excerpt TEXT NOT NULL CHECK(length(excerpt) BETWEEN 1 AND 4000),
    note TEXT NOT NULL,
    PRIMARY KEY(message_id,ordinal)
);
-- Excerpt replies go with their holder, whichever path removes it (clearing or deleting a draft,
-- deleting a discussion's messages, withdrawing a message, sending or removing a follow-up).
-- A source is plain text: a withdrawn source leaves the excerpt replies that quote it.
CREATE TRIGGER draft_version_excerpt_replies_deleted BEFORE DELETE ON draft_versions BEGIN
    DELETE FROM draft_excerpt_replies WHERE draft_id=OLD.draft_id AND revision=OLD.revision;
END;
CREATE TRIGGER message_excerpt_replies_deleted BEFORE DELETE ON messages BEGIN
    DELETE FROM message_excerpt_replies WHERE message_id=OLD.id;
END;
CREATE TRIGGER follow_up_excerpt_replies_deleted BEFORE DELETE ON discussion_follow_ups BEGIN
    DELETE FROM follow_up_excerpt_replies WHERE follow_up_id=OLD.id;
END;";

/// The longest excerpt, in characters (REQ-249.3).
pub const MAX_EXCERPT_CHARACTERS: usize = 4_000;
/// The most excerpt replies one draft, follow-up or message holds (REQ-251.2).
pub const MAX_EXCERPT_REPLIES: usize = 20;
/// The longest note, in bytes: the limit of a person's message text.
const MAX_NOTE_BYTES: usize = 64 * 1024;

/// One excerpt of a message in the same discussion that a message, draft or follow-up replies to,
/// with the author's note. The excerpt is the rendered text the person selected, not Markdown
/// source.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ExcerptReply {
    pub source_message_id: String,
    pub excerpt: String,
    /// What the person wrote about the excerpt; may be empty.
    pub note: String,
    /// The source message was withdrawn after the excerpt was taken (D20); read, never stored.
    pub source_withdrawn: bool,
}

impl ExcerptReply {
    /// A new excerpt reply of `source_message_id`, checked: a UUID source, an excerpt that is not
    /// blank and at most [`MAX_EXCERPT_CHARACTERS`] long, a note within the message limit.
    /// Errors: `InvalidInput` for a malformed source or a blank excerpt, `Limit` for the lengths.
    pub(crate) fn checked(
        source_message_id: &str,
        excerpt: &str,
        note: &str,
    ) -> Result<Self, WorkbenchError> {
        valid_id(source_message_id)?;
        valid_excerpt(excerpt)?;
        valid_note(note)?;
        Ok(Self {
            source_message_id: source_message_id.to_owned(),
            excerpt: excerpt.to_owned(),
            note: note.to_owned(),
            source_withdrawn: false,
        })
    }
}

/// Refuses an excerpt that is blank (`InvalidInput`) or longer than [`MAX_EXCERPT_CHARACTERS`]
/// (`Limit`): the rule of excerpt replies and of a side chat's excerpt.
pub(super) fn valid_excerpt(excerpt: &str) -> Result<(), WorkbenchError> {
    if excerpt.trim().is_empty() {
        return Err(WorkbenchError::InvalidInput(
            "Select some text of the message to reply to.".into(),
        ));
    }
    if excerpt.chars().count() > MAX_EXCERPT_CHARACTERS {
        return Err(WorkbenchError::Limit(format!(
            "An excerpt can be at most {MAX_EXCERPT_CHARACTERS} characters. Select less text."
        )));
    }
    Ok(())
}

fn valid_note(note: &str) -> Result<(), WorkbenchError> {
    if note.len() > MAX_NOTE_BYTES {
        return Err(WorkbenchError::Limit(
            "A note allows 64 KiB, like a message.".into(),
        ));
    }
    Ok(())
}

/// The link table, its key columns and the key values of `holder`.
fn link(holder: Holder<'_>) -> (&'static str, &'static [&'static str], Vec<Value>) {
    match holder {
        Holder::Draft { draft_id, revision } => (
            "draft_excerpt_replies",
            &["draft_id", "revision"],
            vec![Value::Text(draft_id.to_owned()), Value::Integer(revision)],
        ),
        Holder::Message(id) => (
            "message_excerpt_replies",
            &["message_id"],
            vec![Value::Text(id.to_owned())],
        ),
        Holder::FollowUp(id) => (
            "follow_up_excerpt_replies",
            &["follow_up_id"],
            vec![Value::Text(id.to_owned())],
        ),
    }
}

/// The SQL condition that `keys` (each prefixed with `prefix`) equal the parameters numbered from
/// `first`, as `link` lists their values.
fn matching(prefix: &str, keys: &[&str], first: usize) -> String {
    keys.iter()
        .enumerate()
        .map(|(index, key)| format!("{prefix}{key}=?{}", first + index))
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// The columns [`from_row`] maps, over a link table `l`: the stored values and whether the source
/// is still a message.
const COLUMNS: &str = "l.source_message_id,l.excerpt,l.note,
    NOT EXISTS(SELECT 1 FROM messages s WHERE s.id=l.source_message_id)";

fn from_row(row: &Row<'_>, first: usize) -> rusqlite::Result<ExcerptReply> {
    Ok(ExcerptReply {
        source_message_id: row.get(first)?,
        excerpt: row.get(first + 1)?,
        note: row.get(first + 2)?,
        source_withdrawn: row.get(first + 3)?,
    })
}

/// The excerpt replies `holder` lists, in order; empty when it has none (or does not exist).
pub(crate) fn list(
    connection: &Connection,
    holder: Holder<'_>,
) -> Result<Vec<ExcerptReply>, WorkbenchError> {
    let (table, keys, values) = link(holder);
    let mut query = connection.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM {table} l WHERE {} ORDER BY l.ordinal",
        matching("l.", keys, 1)
    ))?;
    let rows = query
        .query_map(params_from_iter(values), |row| from_row(row, 0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// The excerpt replies of the holders `ids` of one `kind`, in order, keyed by holder; a holder
/// without any has no entry.
pub(crate) fn list_many(
    connection: &Connection,
    kind: HolderKind,
    ids: &[String],
) -> Result<HashMap<String, Vec<ExcerptReply>>, WorkbenchError> {
    let (table, key) = match kind {
        HolderKind::Message => ("message_excerpt_replies", "message_id"),
        HolderKind::FollowUp => ("follow_up_excerpt_replies", "follow_up_id"),
    };
    let mut found: HashMap<String, Vec<ExcerptReply>> = HashMap::new();
    // As `attachments::list_many`: one statement per 500 identities.
    for chunk in ids.chunks(500) {
        let placeholders = vec!["?"; chunk.len()].join(",");
        let mut query = connection.prepare(&format!(
            "SELECT l.{key},{COLUMNS} FROM {table} l
             WHERE l.{key} IN ({placeholders}) ORDER BY l.{key},l.ordinal"
        ))?;
        let rows = query.query_map(params_from_iter(chunk), |row| {
            Ok((row.get::<_, String>(0)?, from_row(row, 1)?))
        })?;
        for row in rows {
            let (holder, reply) = row?;
            found.entry(holder).or_default().push(reply);
        }
    }
    Ok(found)
}

/// Decodes the JSON array of excerpt reply objects that message reads build in SQL (fields as in
/// [`ExcerptReply`], `source_withdrawn` computed), so a page of messages reads its excerpt replies
/// in the same query.
pub(crate) fn from_json(text: &str) -> Result<Vec<ExcerptReply>, serde_json::Error> {
    serde_json::from_str(text)
}

/// Adds `adding` after what `holder` lists, inside the caller's transaction. Refuses with
/// `Limit` when the list would exceed [`MAX_EXCERPT_REPLIES`]. Sources are not checked here
/// ([`require_sources`]).
pub(crate) fn append(
    connection: &Connection,
    holder: Holder<'_>,
    adding: &[ExcerptReply],
) -> Result<(), WorkbenchError> {
    if adding.is_empty() {
        return Ok(());
    }
    let existing = list(connection, holder)?.len();
    if existing + adding.len() > MAX_EXCERPT_REPLIES {
        return Err(WorkbenchError::Limit(format!(
            "A message can reply to at most {MAX_EXCERPT_REPLIES} excerpts."
        )));
    }
    let (table, keys, values) = link(holder);
    let placeholders = (1..=keys.len() + 4)
        .map(|index| format!("?{index}"))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "INSERT INTO {table}({},ordinal,source_message_id,excerpt,note) VALUES({placeholders})",
        keys.join(",")
    );
    for (ordinal, reply) in (existing..).zip(adding) {
        let mut row = values.clone();
        row.push(Value::Integer(ordinal as i64));
        row.push(Value::Text(reply.source_message_id.clone()));
        row.push(Value::Text(reply.excerpt.clone()));
        row.push(Value::Text(reply.note.clone()));
        connection.execute(&sql, params_from_iter(row))?;
    }
    Ok(())
}

/// Makes what `holder` lists exactly `replies`, inside the caller's transaction.
fn replace(
    connection: &Connection,
    holder: Holder<'_>,
    replies: &[ExcerptReply],
) -> Result<(), WorkbenchError> {
    let (table, keys, values) = link(holder);
    connection.execute(
        &format!("DELETE FROM {table} WHERE {}", matching("", keys, 1)),
        params_from_iter(values),
    )?;
    append(connection, holder, replies)
}

/// Copies what `from` lists to `to`, which lists nothing yet, inside the caller's transaction.
/// `from` already satisfies the limit, and sources are not checked: the caller checked them or
/// moves excerpt replies that were already taken.
pub(crate) fn copy(
    connection: &Connection,
    from: Holder<'_>,
    to: Holder<'_>,
) -> Result<(), WorkbenchError> {
    let (from_table, from_keys, from_values) = link(from);
    let (to_table, to_keys, to_values) = link(to);
    let target_values = (1..=to_keys.len())
        .map(|index| format!("?{index}"))
        .collect::<Vec<_>>();
    let source_condition = matching("", from_keys, to_keys.len() + 1);
    let sql = format!(
        "INSERT INTO {to_table}({},ordinal,source_message_id,excerpt,note)
         SELECT {},ordinal,source_message_id,excerpt,note FROM {from_table} WHERE {source_condition}",
        to_keys.join(","),
        target_values.join(",")
    );
    connection.execute(
        &sql,
        params_from_iter(to_values.into_iter().chain(from_values)),
    )?;
    Ok(())
}

/// Makes the excerpt replies of the message `message_id` quote what `copy_of` names for each quoted
/// message; one without a copy stays as it is. For a fork's copies ([`super::forks`]).
pub(super) fn quote_copies(
    connection: &Connection,
    message_id: &str,
    copy_of: impl Fn(&str) -> Option<String>,
) -> Result<(), WorkbenchError> {
    let quoted: Vec<String> = connection
        .prepare(
            "SELECT DISTINCT source_message_id FROM message_excerpt_replies WHERE message_id=?1",
        )?
        .query_map([message_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for source in quoted {
        if let Some(copy) = copy_of(&source) {
            connection.execute(
                "UPDATE message_excerpt_replies SET source_message_id=?3
                 WHERE message_id=?1 AND source_message_id=?2",
                params![message_id, source, copy],
            )?;
        }
    }
    Ok(())
}

/// Refuses excerpt replies whose source is not a posted message of the discussion
/// `conversation_id` (REQ-252.2): a message of another discussion, one that was withdrawn or never
/// posted, or any source for a draft whose discussion is not posted yet (`None`). Every message the
/// local store holds of a discussion is one its person may read. Errors: `InvalidInput`.
pub(crate) fn require_sources(
    connection: &Connection,
    conversation_id: Option<&str>,
    replies: &[ExcerptReply],
) -> Result<(), WorkbenchError> {
    if replies.is_empty() {
        return Ok(());
    }
    let Some(conversation_id) = conversation_id else {
        return Err(WorkbenchError::InvalidInput(
            "Only a message of a posted discussion can be replied to.".into(),
        ));
    };
    let mut query =
        connection.prepare_cached("SELECT conversation_id FROM messages WHERE id=?1")?;
    for reply in replies {
        let source: Option<String> = query
            .query_row([&reply.source_message_id], |row| row.get(0))
            .optional()?;
        match source {
            Some(source) if source == conversation_id => {}
            Some(_) => {
                return Err(WorkbenchError::InvalidInput(
                    "An excerpt reply quotes a message of another discussion.".into(),
                ));
            }
            None => {
                return Err(WorkbenchError::InvalidInput(
                    "An excerpt reply quotes a message that is no longer in the discussion. Remove it to send."
                        .into(),
                ));
            }
        }
    }
    Ok(())
}

/// The excerpt replies as Markdown, each as a quote of its excerpt followed by its note
/// ([`quote`]), so the message text can follow (REQ-252.4); empty without any.
pub(crate) fn markdown(replies: &[ExcerptReply]) -> String {
    replies
        .iter()
        .map(|reply| quote(&reply.excerpt, &reply.note))
        .collect()
}

/// One excerpt as a Markdown quote, then its note when it has one, each ending with a blank line.
pub(crate) fn quote(excerpt: &str, note: &str) -> String {
    let mut text = String::new();
    for line in excerpt.lines() {
        text.push_str("> ");
        text.push_str(line);
        text.push('\n');
    }
    text.push('\n');
    let note = note.trim_end();
    if !note.is_empty() {
        text.push_str(note);
        text.push_str("\n\n");
    }
    text
}

/// The refusal of a draft command naming an excerpt reply the draft's head revision does not list.
fn not_listed() -> WorkbenchError {
    WorkbenchError::NotFound("The draft does not have this excerpt reply.".into())
}

impl Workbench {
    /// Adds an excerpt reply to a reply draft as its next revision, after the draft's other
    /// excerpt replies, and returns the saved draft. An empty live composer becomes a saved draft
    /// that keeps its blank text (chips make a draft non-blank, REQ-251.3).
    ///
    /// Errors: `InvalidInput` for a source that is not a posted message of the draft's discussion
    /// (or a draft whose discussion is not posted), a blank excerpt or a malformed id; `Limit` for
    /// an excerpt over [`MAX_EXCERPT_CHARACTERS`], a note over 64 KiB or a draft that already has
    /// [`MAX_EXCERPT_REPLIES`]; `Conflict` when `expected_revision` is not the draft's head; a
    /// deleted draft or discussion as [`Self::save_draft`].
    pub fn add_draft_excerpt_reply(
        &self,
        draft_id: &str,
        expected_revision: i64,
        source_message_id: &str,
        excerpt: &str,
        note: &str,
    ) -> Result<Draft, WorkbenchError> {
        valid_id(draft_id)?;
        let reply = ExcerptReply::checked(source_message_id, excerpt, note)?;
        let mut state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let revision = match state.transient_drafts.get(draft_id) {
            Some(transient) => {
                if transient.draft.revision != expected_revision {
                    return Err(stale_draft());
                }
                require_sources(
                    &transaction,
                    transient.draft.conversation_id.as_deref(),
                    std::slice::from_ref(&reply),
                )?;
                let revision = super::next_version(expected_revision)?;
                // A reply draft has no captured source to install (only unposted inline drafts do).
                drafts::publish_transient(
                    &transaction,
                    transient,
                    None,
                    revision,
                    &transient.draft.title,
                    &transient.draft.body,
                )?;
                revision
            }
            None => {
                let draft = required_draft(&transaction, draft_id)?;
                if draft.revision != expected_revision {
                    return Err(stale_draft());
                }
                require_sources(
                    &transaction,
                    draft.conversation_id.as_deref(),
                    std::slice::from_ref(&reply),
                )?;
                drafts::next_revision(&transaction, &draft, None)?
            }
        };
        append(&transaction, Holder::Draft { draft_id, revision }, &[reply])?;
        let saved = required_draft(&transaction, draft_id)?;
        transaction.commit()?;
        state.transient_drafts.remove(draft_id);
        Ok(saved)
    }

    /// Replaces the note of the draft's excerpt reply at `index` (zero-based, in the head
    /// revision's order) as the draft's next revision and returns the saved draft. The source is
    /// checked again. Errors: `NotFound` when the head revision has no excerpt reply at `index`;
    /// `Conflict` for a stale `expected_revision`; `Limit` for a note over 64 KiB; `InvalidInput`
    /// for a source that is no longer a message of the discussion.
    pub fn update_draft_excerpt_reply_note(
        &self,
        draft_id: &str,
        expected_revision: i64,
        index: u32,
        note: &str,
    ) -> Result<Draft, WorkbenchError> {
        valid_id(draft_id)?;
        valid_note(note)?;
        let state = self.writer()?;
        if let Some(transient) = state.transient_drafts.get(draft_id) {
            // A live composer has no saved revision, so no excerpt replies.
            if transient.draft.revision != expected_revision {
                return Err(stale_draft());
            }
            return Err(not_listed());
        }
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let draft = required_draft(&transaction, draft_id)?;
        if draft.revision != expected_revision {
            return Err(stale_draft());
        }
        let mut replies = draft.excerpt_replies.clone();
        let edited = replies.get_mut(index as usize).ok_or_else(not_listed)?;
        edited.note = note.to_owned();
        require_sources(
            &transaction,
            draft.conversation_id.as_deref(),
            std::slice::from_ref(&*edited),
        )?;
        let revision = drafts::next_revision(&transaction, &draft, None)?;
        replace(&transaction, Holder::Draft { draft_id, revision }, &replies)?;
        let saved = required_draft(&transaction, draft_id)?;
        transaction.commit()?;
        Ok(saved)
    }

    /// Removes the draft's excerpt reply at `index` (zero-based, in the head revision's order) as
    /// the draft's next revision and returns the saved draft. A draft left with blank text and no
    /// attachments or excerpt replies is cleared as a blank [`Self::save_draft`] clears it.
    /// Errors: `NotFound` when the head revision has no excerpt reply at `index`; `Conflict` for a
    /// stale `expected_revision`.
    pub fn remove_draft_excerpt_reply(
        &self,
        draft_id: &str,
        expected_revision: i64,
        index: u32,
    ) -> Result<Draft, WorkbenchError> {
        valid_id(draft_id)?;
        let mut state = self.writer()?;
        if let Some(transient) = state.transient_drafts.get(draft_id) {
            if transient.draft.revision != expected_revision {
                return Err(stale_draft());
            }
            return Err(not_listed());
        }
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let draft = required_draft(&transaction, draft_id)?;
        if draft.revision != expected_revision {
            return Err(stale_draft());
        }
        let index = index as usize;
        if index >= draft.excerpt_replies.len() {
            return Err(not_listed());
        }
        if draft.body.trim().is_empty()
            && draft.attachments.is_empty()
            && draft.excerpt_replies.len() == 1
        {
            let revision = super::next_version(draft.revision)?;
            let (title, body) = (draft.title.clone(), draft.body.clone());
            let live =
                drafts::clear_durable(&state.store, &transaction, draft, revision, &title, &body)?;
            transaction.commit()?;
            let cleared = live.draft.clone();
            state.transient_drafts.insert(draft_id.to_owned(), live);
            return Ok(cleared);
        }
        let mut replies = draft.excerpt_replies.clone();
        replies.remove(index);
        let revision = drafts::next_revision(&transaction, &draft, None)?;
        replace(&transaction, Holder::Draft { draft_id, revision }, &replies)?;
        let saved = required_draft(&transaction, draft_id)?;
        transaction.commit()?;
        Ok(saved)
    }
}

#[cfg(test)]
#[path = "excerpt_replies_tests.rs"]
mod tests;
