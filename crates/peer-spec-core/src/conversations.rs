//! Durable human conversations. SQLite commits own acknowledgements and ordering;
//! neither message text nor opening a draft can start a provider or change source.
use crate::{Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension, params};

pub(crate) const SCHEMA: &str = "
CREATE TABLE conversations (
    ordinal INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    specification_id TEXT NOT NULL REFERENCES specifications(id),
    title TEXT NOT NULL,
    message_version INTEGER NOT NULL DEFAULT 0,
    resolution_version INTEGER NOT NULL DEFAULT 0,
    resolved INTEGER NOT NULL DEFAULT 0 CHECK(resolved IN (0,1))
);
CREATE INDEX conversations_specification ON conversations(specification_id,ordinal);
CREATE TABLE drafts (
    id TEXT PRIMARY KEY,
    specification_id TEXT NOT NULL REFERENCES specifications(id),
    conversation_id TEXT REFERENCES conversations(id),
    revision INTEGER NOT NULL CHECK(revision>0)
);
CREATE TABLE draft_versions (
    draft_id TEXT NOT NULL REFERENCES drafts(id),
    revision INTEGER NOT NULL CHECK(revision>0),
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    PRIMARY KEY(draft_id,revision)
);
CREATE TABLE messages (
    ordinal INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    conversation_id TEXT NOT NULL REFERENCES conversations(id),
    version INTEGER NOT NULL CHECK(version>0),
    actor TEXT NOT NULL
);
CREATE INDEX messages_conversation ON messages(conversation_id,ordinal);
CREATE TABLE message_versions (
    message_id TEXT NOT NULL REFERENCES messages(id),
    version INTEGER NOT NULL CHECK(version>0),
    body TEXT NOT NULL,
    actor TEXT NOT NULL,
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY(message_id,version)
);
CREATE TABLE submissions (
    id TEXT PRIMARY KEY,
    draft_id TEXT NOT NULL REFERENCES drafts(id),
    draft_revision INTEGER NOT NULL,
    message_id TEXT NOT NULL UNIQUE REFERENCES messages(id),
    UNIQUE(draft_id,draft_revision),
    FOREIGN KEY(draft_id,draft_revision) REFERENCES draft_versions(draft_id,revision)
);
CREATE TABLE resolution_events (
    conversation_id TEXT NOT NULL REFERENCES conversations(id),
    version INTEGER NOT NULL,
    message_version INTEGER NOT NULL,
    resolved INTEGER NOT NULL CHECK(resolved IN (0,1)),
    actor TEXT NOT NULL,
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY(conversation_id,version)
);
";

/// A shared persisted composer identity. The revision is a compare-and-set token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub id: String,
    pub specification_id: String,
    pub conversation_id: Option<String>,
    pub revision: i64,
    pub title: String,
    pub body: String,
}

/// Stable conversation identity and independent message/resolution concurrency tokens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversation {
    pub id: String,
    pub specification_id: String,
    pub title: String,
    pub ordinal: i64,
    pub message_version: i64,
    pub resolution_version: i64,
    pub resolved: bool,
}

/// One attributed message version. Corrections retain earlier versions unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub id: String,
    pub conversation_id: String,
    pub ordinal: i64,
    pub version: i64,
    pub body: String,
    pub html: String,
    pub actor: String,
    pub recorded_at: String,
}

/// A committed submission receipt; retries return this same identity after restart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Submission {
    pub id: String,
    pub draft_id: String,
    pub draft_revision: i64,
    pub message_id: String,
    pub conversation_id: String,
}

impl Workbench {
    /// Creates an empty durable draft, not a conversation. Caller-generated UUIDs
    /// let an uncertain creation retry retrieve the same draft without clearing it.
    pub fn start_chat_draft(
        &self,
        specification_id: &str,
        draft_id: &str,
    ) -> Result<Draft, WorkbenchError> {
        valid_id(draft_id)?;
        let state = self.state()?;
        state.store.spec_identity(specification_id)?;
        let connection = &state.store.connection;
        if let Some(existing) = load_draft(connection, draft_id)? {
            if existing.specification_id != specification_id {
                return Err(conflict(
                    "This draft identity belongs to another specification.",
                ));
            }
            return Ok(existing);
        }
        let transaction = connection.unchecked_transaction()?;
        transaction.execute(
            "INSERT INTO drafts(id,specification_id,revision) VALUES(?1,?2,1)",
            params![draft_id, specification_id],
        )?;
        transaction.execute(
            "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,1,'','')",
            [draft_id],
        )?;
        let draft = required_draft(&transaction, draft_id)?;
        transaction.commit()?;
        Ok(draft)
    }

    /// Starts a reply composer bound to its conversation; reopening its identity
    /// returns persisted input. Human replies never grant provider execution.
    pub fn start_reply_draft(
        &self,
        conversation_id: &str,
        draft_id: &str,
    ) -> Result<Draft, WorkbenchError> {
        valid_id(draft_id)?;
        let state = self.state()?;
        let connection = &state.store.connection;
        let conversation = required_conversation(connection, conversation_id)?;
        if let Some(existing) = load_draft(connection, draft_id)? {
            if existing.conversation_id.as_deref() != Some(conversation_id) {
                return Err(conflict(
                    "This draft identity belongs to another conversation.",
                ));
            }
            return Ok(existing);
        }
        let transaction = connection.unchecked_transaction()?;
        transaction.execute(
            "INSERT INTO drafts(id,specification_id,conversation_id,revision) VALUES(?1,?2,?3,1)",
            params![draft_id, conversation.specification_id, conversation_id],
        )?;
        transaction.execute(
            "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,1,?2,'')",
            params![draft_id, conversation.title],
        )?;
        let draft = required_draft(&transaction, draft_id)?;
        transaction.commit()?;
        Ok(draft)
    }

    /// Reads the latest persisted input without changing it or creating a thread.
    pub fn read_draft(&self, draft_id: &str) -> Result<Draft, WorkbenchError> {
        required_draft(&self.state()?.store.connection, draft_id)
    }

    /// Discovers saved composer identities after restart. Pages contain at most
    /// 50 rows ordered by stable UUID; navigation never creates replacement drafts.
    pub fn list_drafts(
        &self,
        specification_id: &str,
        after_id: &str,
    ) -> Result<Vec<Draft>, WorkbenchError> {
        let state = self.state()?;
        state.store.spec_identity(specification_id)?;
        let mut query = state.store.connection.prepare(
            "SELECT id FROM drafts WHERE specification_id=?1 AND id>?2 ORDER BY id LIMIT 50",
        )?;
        let ids = query
            .query_map(params![specification_id, after_id], |r| {
                r.get::<_, String>(0)
            })?
            .collect::<Result<Vec<_>, _>>()?;
        ids.iter()
            .map(|id| required_draft(&state.store.connection, id))
            .collect()
    }

    /// Retains each saved version. An obsolete save conflicts instead of replacing
    /// newer input from another view; storage failure yields no saved acknowledgement.
    pub fn save_draft(
        &self,
        draft_id: &str,
        expected_revision: i64,
        title: &str,
        body: &str,
    ) -> Result<Draft, WorkbenchError> {
        valid_text(title, body, false)?;
        let state = self.state()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let draft = required_draft(&transaction, draft_id)?;
        if draft.revision != expected_revision {
            return Err(conflict(
                "The draft has newer saved input. Reload before saving.",
            ));
        }
        let revision = next_version(expected_revision)?;
        transaction.execute(
            "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,?2,?3,?4)",
            params![draft_id, revision, title, body],
        )?;
        transaction.execute(
            "UPDATE drafts SET revision=?2 WHERE id=?1",
            params![draft_id, revision],
        )?;
        let saved = required_draft(&transaction, draft_id)?;
        transaction.commit()?;
        Ok(saved)
    }

    /// Atomically submits the named saved draft version and creates its first chat.
    /// A stable submission UUID reconciles retries. Clearing applies only when the
    /// submitted version is still current, so a late result preserves newer text.
    pub fn submit_message(
        &self,
        draft_id: &str,
        draft_revision: i64,
        submission_id: &str,
    ) -> Result<Submission, WorkbenchError> {
        valid_id(submission_id)?;
        let state = self.state()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let existing = transaction
            .query_row(
                "SELECT s.id,s.draft_id,s.draft_revision,s.message_id,m.conversation_id
             FROM submissions s JOIN messages m ON m.id=s.message_id WHERE s.id=?1",
                [submission_id],
                submission_row,
            )
            .optional()?;
        if let Some(existing) = existing {
            if existing.draft_id != draft_id || existing.draft_revision != draft_revision {
                return Err(conflict(
                    "This submission identity has different captured input.",
                ));
            }
            return Ok(existing);
        }
        let draft = required_draft(&transaction, draft_id)?;
        let already_submitted: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM submissions WHERE draft_id=?1 AND draft_revision=?2)",
            params![draft_id, draft_revision],
            |r| r.get(0),
        )?;
        if already_submitted {
            return Err(conflict(
                "This draft version was already submitted. Reconcile its original submission.",
            ));
        }
        let (title, body): (String, String) = transaction
            .query_row(
                "SELECT title,body FROM draft_versions WHERE draft_id=?1 AND revision=?2",
                params![draft_id, draft_revision],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| conflict("The submitted draft version does not exist."))?;
        valid_text(&title, &body, true)?;
        let conversation_id = match draft.conversation_id {
            Some(id) => id,
            None => {
                let id = uuid::Uuid::new_v4().to_string();
                transaction.execute(
                    "INSERT INTO conversations(id,specification_id,title) VALUES(?1,?2,?3)",
                    params![id, draft.specification_id, title],
                )?;
                transaction.execute(
                    "UPDATE drafts SET conversation_id=?2 WHERE id=?1",
                    params![draft_id, id],
                )?;
                id
            }
        };
        let message_id = uuid::Uuid::new_v4().to_string();
        transaction.execute(
            "INSERT INTO messages(id,conversation_id,version,actor) VALUES(?1,?2,1,'local-human')",
            params![message_id, conversation_id],
        )?;
        transaction.execute(
            "INSERT INTO message_versions(message_id,version,body,actor) VALUES(?1,1,?2,'local-human')",
            params![message_id, body],
        )?;
        transaction.execute(
            "UPDATE conversations SET message_version=message_version+1 WHERE id=?1",
            [&conversation_id],
        )?;
        let conversation = required_conversation(&transaction, &conversation_id)?;
        if conversation.resolved {
            record_resolution(&transaction, &conversation, false)?;
        }
        transaction.execute(
            "INSERT INTO submissions(id,draft_id,draft_revision,message_id) VALUES(?1,?2,?3,?4)",
            params![submission_id, draft_id, draft_revision, message_id],
        )?;
        if draft.revision == draft_revision {
            let revision = next_version(draft_revision)?;
            transaction.execute(
                "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,?2,?3,'')",
                params![draft_id, revision, title],
            )?;
            transaction.execute(
                "UPDATE drafts SET revision=?2 WHERE id=?1",
                params![draft_id, revision],
            )?;
        }
        transaction.commit()?;
        Ok(Submission {
            id: submission_id.to_owned(),
            draft_id: draft_id.to_owned(),
            draft_revision,
            message_id,
            conversation_id,
        })
    }

    /// Fetches at most 50 conversations after a stable creation ordinal.
    pub fn list_conversations(
        &self,
        specification_id: &str,
        after: i64,
    ) -> Result<Vec<Conversation>, WorkbenchError> {
        let state = self.state()?;
        state.store.spec_identity(specification_id)?;
        let mut query = state.store.connection.prepare(
            "SELECT id,specification_id,title,ordinal,message_version,resolution_version,resolved
             FROM conversations WHERE specification_id=?1 AND ordinal>?2 ORDER BY ordinal LIMIT 50",
        )?;
        Ok(query
            .query_map(params![specification_id, after], conversation_row)?
            .collect::<Result<Vec<_>, _>>()?)
    }

    pub fn read_conversation(&self, conversation_id: &str) -> Result<Conversation, WorkbenchError> {
        required_conversation(&self.state()?.store.connection, conversation_id)
    }

    /// Pages current message versions by original submission order, never wall-clock time.
    pub fn list_messages(
        &self,
        conversation_id: &str,
        after: i64,
    ) -> Result<Vec<Message>, WorkbenchError> {
        let state = self.state()?;
        required_conversation(&state.store.connection, conversation_id)?;
        let mut query = state.store.connection.prepare(
            "SELECT m.id,m.conversation_id,m.ordinal,v.version,v.body,v.actor,v.recorded_at
             FROM messages m JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
             WHERE m.conversation_id=?1 AND m.ordinal>?2 ORDER BY m.ordinal LIMIT 50",
        )?;
        Ok(query
            .query_map(params![conversation_id, after], message_row)?
            .collect::<Result<Vec<_>, _>>()?)
    }

    /// Corrects only a local human's current version. Old text remains in history;
    /// any outstanding resolve token becomes stale even when the message is not last.
    pub fn correct_message(
        &self,
        message_id: &str,
        expected_version: i64,
        body: &str,
    ) -> Result<Message, WorkbenchError> {
        valid_text("Correction", body, true)?;
        let state = self.state()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let (conversation_id, version, actor): (String, i64, String) = transaction
            .query_row(
                "SELECT conversation_id,version,actor FROM messages WHERE id=?1",
                [message_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .ok_or_else(|| WorkbenchError::Unavailable("The message does not exist.".into()))?;
        if actor != "local-human" || version != expected_version {
            return Err(conflict(
                "Only the observed version of your own message can be corrected.",
            ));
        }
        let version = next_version(version)?;
        transaction.execute(
            "INSERT INTO message_versions(message_id,version,body,actor) VALUES(?1,?2,?3,'local-human')",
            params![message_id,version,body],
        )?;
        transaction.execute(
            "UPDATE messages SET version=?2 WHERE id=?1",
            params![message_id, version],
        )?;
        transaction.execute(
            "UPDATE conversations SET message_version=message_version+1 WHERE id=?1",
            [&conversation_id],
        )?;
        let result = transaction.query_row(
            "SELECT m.id,m.conversation_id,m.ordinal,v.version,v.body,v.actor,v.recorded_at
             FROM messages m JOIN message_versions v ON v.message_id=m.id AND v.version=m.version WHERE m.id=?1",
            [message_id], message_row,
        )?;
        transaction.commit()?;
        Ok(result)
    }

    /// Pages immutable versions of a message, including its original attributed text.
    pub fn message_history(
        &self,
        message_id: &str,
        after_version: i64,
    ) -> Result<Vec<Message>, WorkbenchError> {
        let state = self.state()?;
        let exists: bool = state.store.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE id=?1)",
            [message_id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(WorkbenchError::Unavailable(
                "The message does not exist.".into(),
            ));
        }
        let mut query = state.store.connection.prepare(
            "SELECT m.id,m.conversation_id,m.ordinal,v.version,v.body,v.actor,v.recorded_at
             FROM messages m JOIN message_versions v ON v.message_id=m.id
             WHERE m.id=?1 AND v.version>?2 ORDER BY v.version LIMIT 50",
        )?;
        Ok(query
            .query_map(params![message_id, after_version], message_row)?
            .collect::<Result<Vec<_>, _>>()?)
    }

    /// Resolve/reopen checks independent observed message and resolution versions.
    /// It never edits source, starts an agent or hides a newer reply.
    pub fn set_conversation_resolved(
        &self,
        conversation_id: &str,
        message_version: i64,
        resolution_version: i64,
        resolved: bool,
    ) -> Result<Conversation, WorkbenchError> {
        let state = self.state()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let conversation = required_conversation(&transaction, conversation_id)?;
        if conversation.message_version != message_version
            || conversation.resolution_version != resolution_version
        {
            return Err(conflict(
                "This conversation changed. Review its latest messages and resolution before retrying.",
            ));
        }
        record_resolution(&transaction, &conversation, resolved)?;
        let result = required_conversation(&transaction, conversation_id)?;
        transaction.commit()?;
        Ok(result)
    }
}

fn record_resolution(
    connection: &Connection,
    conversation: &Conversation,
    resolved: bool,
) -> Result<(), WorkbenchError> {
    let version = next_version(conversation.resolution_version)?;
    connection.execute(
        "INSERT INTO resolution_events(conversation_id,version,message_version,resolved,actor) VALUES(?1,?2,?3,?4,'local-human')",
        params![conversation.id,version,conversation.message_version,resolved],
    )?;
    connection.execute(
        "UPDATE conversations SET resolution_version=?2,resolved=?3 WHERE id=?1",
        params![conversation.id, version, resolved],
    )?;
    Ok(())
}

fn load_draft(connection: &Connection, id: &str) -> Result<Option<Draft>, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT d.id,d.specification_id,d.conversation_id,d.revision,v.title,v.body
         FROM drafts d JOIN draft_versions v ON v.draft_id=d.id AND v.revision=d.revision WHERE d.id=?1", [id],
        |r| Ok(Draft { id:r.get(0)?,specification_id:r.get(1)?,conversation_id:r.get(2)?,revision:r.get(3)?,title:r.get(4)?,body:r.get(5)? }),
    ).optional()?)
}
pub(crate) fn required_draft(connection: &Connection, id: &str) -> Result<Draft, WorkbenchError> {
    load_draft(connection, id)?
        .ok_or_else(|| WorkbenchError::Unavailable("The saved draft does not exist.".into()))
}
fn required_conversation(
    connection: &Connection,
    id: &str,
) -> Result<Conversation, WorkbenchError> {
    connection.query_row(
        "SELECT id,specification_id,title,ordinal,message_version,resolution_version,resolved FROM conversations WHERE id=?1", [id], conversation_row,
    ).optional()?.ok_or_else(|| WorkbenchError::Unavailable("The conversation does not exist.".into()))
}
fn conversation_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Conversation> {
    Ok(Conversation {
        id: r.get(0)?,
        specification_id: r.get(1)?,
        title: r.get(2)?,
        ordinal: r.get(3)?,
        message_version: r.get(4)?,
        resolution_version: r.get(5)?,
        resolved: r.get(6)?,
    })
}
fn message_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Message> {
    let body: String = r.get(4)?;
    Ok(Message {
        id: r.get(0)?,
        conversation_id: r.get(1)?,
        ordinal: r.get(2)?,
        version: r.get(3)?,
        html: crate::reader::render_message(&body),
        body,
        actor: r.get(5)?,
        recorded_at: r.get(6)?,
    })
}
fn submission_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Submission> {
    Ok(Submission {
        id: r.get(0)?,
        draft_id: r.get(1)?,
        draft_revision: r.get(2)?,
        message_id: r.get(3)?,
        conversation_id: r.get(4)?,
    })
}
pub(crate) fn valid_id(id: &str) -> Result<(), WorkbenchError> {
    if uuid::Uuid::parse_str(id).is_err() {
        return Err(WorkbenchError::InvalidInput(
            "A stable UUID is required.".into(),
        ));
    }
    Ok(())
}
fn valid_text(title: &str, body: &str, submitting: bool) -> Result<(), WorkbenchError> {
    if title.len() > 512 || body.len() > 64 * 1024 {
        return Err(WorkbenchError::Limit(
            "Titles allow 512 bytes and human messages allow 64 KiB.".into(),
        ));
    }
    if submitting && (title.trim().is_empty() || body.trim().is_empty()) {
        return Err(WorkbenchError::InvalidInput(
            "A title and message are required before submitting.".into(),
        ));
    }
    Ok(())
}
fn next_version(version: i64) -> Result<i64, WorkbenchError> {
    version
        .checked_add(1)
        .filter(|v| *v > 0)
        .ok_or_else(|| WorkbenchError::Limit("The local version counter is exhausted.".into()))
}
fn conflict(message: &str) -> WorkbenchError {
    WorkbenchError::Conflict(message.into())
}
