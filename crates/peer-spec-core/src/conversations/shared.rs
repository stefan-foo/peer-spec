//! Shared-specification discussion changes (SPEC-009 revision 2026-10-10, "Replication").
//!
//! The host's share domain executes a guest's command with these functions, and the guest's
//! replica applies the host's events with the same ones, so both stores record a change the same
//! way and posting has its side effects in exactly one place ([`super::record_posted_message`]).
//! Identities are the submitter's (a guest-chosen conversation or message UUID is kept by the
//! host), times are the host's commit time, and authors are [`PersonId`]s the caller mapped from
//! the member (`crate::people::upsert_remote`, or `self`).
//!
//! Every function runs inside the caller's open transaction, commits nothing and is idempotent:
//! applying the same change again returns [`Replication::Unchanged`]; a different change under
//! an identity already used is refused with `Conflict`. After its commit the caller publishes an
//! applied change with [`Replication::publish`], inside the same writer section, exactly as local
//! changes are published.
use super::*;
use crate::anchors::SourceAnchor;
use crate::collaboration::share::SharedAnchor;

/// Whether a shared change was applied by this call. `Applied` names the discussion whose
/// `ConversationChanged` and group notices the caller publishes after its commit.
#[must_use]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Replication {
    Applied {
        conversation_id: String,
    },
    /// The same change was already recorded; nothing changed and nothing is published.
    Unchanged,
}

impl Replication {
    /// Publishes the notices of an applied change. Call inside the writer section whose
    /// transaction applied it, after the commit.
    pub(crate) fn publish(&self, state: &WriterSection<'_>) -> Result<(), WorkbenchError> {
        match self {
            Self::Applied { conversation_id } => publish_changed(state, conversation_id),
            Self::Unchanged => Ok(()),
        }
    }

    fn applied(conversation_id: &str) -> Self {
        Self::Applied {
            conversation_id: conversation_id.to_owned(),
        }
    }
}

/// A discussion created in a shared specification (`CreateDiscussion`, `DiscussionCreated`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SharedConversation {
    pub id: String,
    pub owner: DiscussionOwner,
    pub scope: DiscussionScope,
    /// A chosen name, or `None` for a provisional name taken from the first posted message (the
    /// discussion has an empty title until then, normally within the same transaction).
    pub title: Option<String>,
    /// The original anchor of an inline discussion; required exactly for inline scope.
    pub anchor: Option<SharedAnchor>,
    pub resolved: bool,
    /// Host commit time in milliseconds since the Unix epoch, recorded on a resolved creation.
    pub recorded_at_ms: u64,
}

/// A message posted in a shared specification (`PostMessage`, `MessagePosted`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PostedMessage {
    pub conversation_id: String,
    pub message_id: String,
    pub body: String,
    /// [`Actor::LocalHuman`] for a person's message, or the provider's model of an agent's.
    pub author: Actor,
    /// The author, or the owner of the agent that wrote it.
    pub person: PersonId,
    /// Host commit time in milliseconds since the Unix epoch.
    pub recorded_at_ms: u64,
    pub sync: MessageSync,
    /// The message an agent's answer replies to (SPEC-020 D11); `None` for a person's message.
    pub replies_to: Option<String>,
}

/// Records a shared discussion with its anchor, idempotently by `id`. A discussion already
/// recorded under `id` (even a deleted one) with the same owner and scope is `Unchanged`; one
/// with another owner or scope is a `Conflict`. The owner must be available, and an inline
/// anchor's evidence must name its `source_revision`; the evidence is verified against the
/// retained source when it is read, as for local anchors.
///
/// Like a locally posted discussion, it gets a posted composer (a draft bound to it with an empty
/// latest version), which also holds the inline anchor.
pub(crate) fn insert_shared_conversation(
    connection: &Connection,
    shared: &SharedConversation,
) -> Result<Replication, WorkbenchError> {
    valid_id(&shared.id)?;
    let recorded = connection
        .query_row(
            "SELECT specification_id,project_id,scope FROM conversations WHERE id=?1",
            [&shared.id],
            |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, DiscussionScope>(2)?,
                ))
            },
        )
        .optional()?;
    if let Some((specification_id, project_id, scope)) = recorded {
        let owner =
            DiscussionOwner::from_columns(specification_id.as_deref(), project_id.as_deref())?;
        if owner != shared.owner || scope != shared.scope {
            return Err(conflict(
                "This discussion identity belongs to another discussion.",
            ));
        }
        return Ok(Replication::Unchanged);
    }
    shared.owner.require_available(connection)?;
    let anchor = match (shared.scope, &shared.anchor) {
        (DiscussionScope::Inline, Some(anchor)) => Some(anchor),
        (DiscussionScope::Global, None) => None,
        _ => {
            return Err(WorkbenchError::InvalidInput(
                "An inline discussion needs its anchor, and only an inline discussion has one."
                    .into(),
            ));
        }
    };
    let (title, title_origin) = match &shared.title {
        Some(title) => {
            valid_title(title)?;
            (title.as_str(), "user")
        }
        None => ("", "fallback"),
    };
    let (specification_id, project_id) = shared.owner.columns();
    // Another person's discussion reaches you shared, so its composer starts on Chat (SPEC-020 D3).
    let preferences = super::ComposerPreferences::default().encoded()?;
    connection.execute(
        "INSERT INTO conversations(id,specification_id,project_id,title,title_origin,scope,composer_preferences) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![shared.id, specification_id, project_id, title, title_origin, shared.scope.as_str(), preferences],
    )?;
    let draft_id = uuid::Uuid::new_v4().to_string();
    connection.execute(
        "INSERT INTO drafts(id,specification_id,project_id,conversation_id,revision,scope,composer_preferences) VALUES(?1,?2,?3,?4,1,?5,?6)",
        params![draft_id, specification_id, project_id, shared.id, shared.scope.as_str(), preferences],
    )?;
    connection.execute(
        "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,1,?2,'')",
        params![draft_id, title],
    )?;
    if let Some(anchor) = anchor {
        let evidence: SourceAnchor = serde_json::from_str(&anchor.evidence).map_err(|_| {
            WorkbenchError::InvalidInput("The discussion anchor is not valid evidence.".into())
        })?;
        if evidence.original_revision() != anchor.source_revision {
            return Err(WorkbenchError::InvalidInput(
                "The discussion anchor names another source revision.".into(),
            ));
        }
        connection.execute(
            "INSERT INTO discussion_anchors(draft_id,source_revision,original_evidence,evidence_digest,digest_version) VALUES(?1,?2,?3,?4,2)",
            params![
                draft_id,
                anchor.source_revision,
                evidence.encode()?,
                evidence.evidence_digest()
            ],
        )?;
        connection.execute(
            "INSERT INTO conversation_anchors(conversation_id,draft_id) VALUES(?1,?2)",
            params![shared.id, draft_id],
        )?;
    }
    if shared.resolved {
        let conversation = required_conversation(connection, &shared.id)?;
        record_resolution(
            connection,
            &conversation,
            true,
            RecordedAt::UnixMillis(shared.recorded_at_ms),
        )?;
    }
    Ok(Replication::applied(&shared.id))
}

/// Posts a person's or an agent's message, idempotently by message identity, with every side
/// effect of local posting ([`super::record_posted_message`]): a person's post reopens a
/// resolved discussion, and only the own person's post
/// keeps the discussion read. A message already recorded with the same discussion, text, author
/// and person is `Unchanged` (its sync state and time are not touched; see
/// [`set_message_sync`]); different content under the identity is a `Conflict`.
pub(crate) fn post_shared_message(
    connection: &Connection,
    posted: &PostedMessage,
) -> Result<Replication, WorkbenchError> {
    valid_id(&posted.message_id)?;
    if posted.author.is_local_human() {
        valid_text("", &posted.body, true)?;
        if posted.replies_to.is_some() {
            return Err(WorkbenchError::InvalidInput(
                "Only an agent answer replies to a message.".into(),
            ));
        }
    } else {
        // Stored authors must decode again: a provider this build does not register is refused.
        if Actor::from_stored(&posted.author.to_stored()).as_ref() != Ok(&posted.author) {
            return Err(WorkbenchError::InvalidInput(
                "Agent attribution requires a registered provider's model identity.".into(),
            ));
        }
        valid_agent_body(&posted.body)?;
    }
    crate::people::person(connection, &posted.person)?;
    let recorded = connection
        .query_row(
            "SELECT m.conversation_id,v.body,v.actor,v.person_id,m.replies_to FROM messages m
             JOIN message_versions v ON v.message_id=m.id AND v.version=1 WHERE m.id=?1",
            [&posted.message_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Actor>(2)?,
                    r.get::<_, PersonId>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            },
        )
        .optional()?;
    if let Some((conversation_id, body, author, person, replies_to)) = recorded {
        if conversation_id != posted.conversation_id
            || body != posted.body
            || author != posted.author
            || person != posted.person
            || replies_to != posted.replies_to
        {
            return Err(conflict(
                "This message identity already has different content.",
            ));
        }
        return Ok(Replication::Unchanged);
    }
    let conversation = required_conversation(connection, &posted.conversation_id)?;
    if let Some(replies_to) = &posted.replies_to {
        require_reply_target(connection, &conversation.id, replies_to)?;
    }
    record_posted_message(
        connection,
        &conversation,
        &NewMessage {
            id: &posted.message_id,
            body: &posted.body,
            author: &posted.author,
            person: &posted.person,
            recorded_at: RecordedAt::UnixMillis(posted.recorded_at_ms),
            sync: posted.sync,
            replies_to: posted.replies_to.as_deref(),
        },
    )?;
    Ok(Replication::applied(&conversation.id))
}

/// Records `version` of a person's message as `body`, by its author `person`, idempotently by
/// version: an already recorded version with the same text is `Unchanged`. Only the message's
/// own author may correct it, only a person's message is corrected, the version must follow the
/// current one, and no agent message may follow it in the discussion (the local rule's replicated
/// part; whether the author's own agent captured it is the author's device's check).
pub(crate) fn correct_shared_message(
    connection: &Connection,
    message_id: &str,
    version: i64,
    body: &str,
    person: &PersonId,
    recorded_at_ms: u64,
) -> Result<Replication, WorkbenchError> {
    valid_text("Correction", body, true)?;
    let target = message_authorship(connection, message_id)?
        .ok_or_else(|| WorkbenchError::Unavailable("The message does not exist.".into()))?;
    if !target.author.is_local_human() || target.person != *person {
        return Err(conflict("Only a message's author can correct it."));
    }
    if version <= target.version {
        let recorded: Option<String> = connection
            .query_row(
                "SELECT body FROM message_versions WHERE message_id=?1 AND version=?2",
                params![message_id, version],
                |row| row.get(0),
            )
            .optional()?;
        return match recorded {
            Some(recorded) if recorded == body => Ok(Replication::Unchanged),
            _ => Err(conflict(
                "This message version already has different content.",
            )),
        };
    }
    if version != next_version(target.version)? {
        return Err(conflict("A correction of this message is missing."));
    }
    required_conversation(connection, &target.conversation_id)?;
    let answered: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM messages WHERE conversation_id=?1 AND actor!=?3
            AND ordinal>(SELECT ordinal FROM messages WHERE id=?2))",
        params![target.conversation_id, message_id, actor::LOCAL_HUMAN],
        |row| row.get(0),
    )?;
    if answered {
        return Err(conflict(
            "An agent already answered this message. Post a new message to correct it.",
        ));
    }
    record_correction(
        connection,
        message_id,
        &target,
        body,
        RecordedAt::UnixMillis(recorded_at_ms),
    )?;
    Ok(Replication::applied(&target.conversation_id))
}

/// Gives a shared discussion a chosen name, which then takes precedence over a provider's.
/// Renaming to the current name is `Unchanged`.
pub(crate) fn rename_shared_conversation(
    connection: &Connection,
    conversation_id: &str,
    title: &str,
) -> Result<Replication, WorkbenchError> {
    valid_title(title)?;
    let conversation = required_conversation(connection, conversation_id)?;
    if conversation.title == title {
        return Ok(Replication::Unchanged);
    }
    connection.execute(
        "UPDATE conversations SET title=?2,title_origin='user' WHERE id=?1",
        params![conversation_id, title],
    )?;
    Ok(Replication::applied(conversation_id))
}

/// Resolves or reopens a shared discussion at the host's time. A discussion already in that
/// state is `Unchanged`.
pub(crate) fn set_shared_resolution(
    connection: &Connection,
    conversation_id: &str,
    resolved: bool,
    recorded_at_ms: u64,
) -> Result<Replication, WorkbenchError> {
    let conversation = required_conversation(connection, conversation_id)?;
    if conversation.resolved == resolved {
        return Ok(Replication::Unchanged);
    }
    record_resolution(
        connection,
        &conversation,
        resolved,
        RecordedAt::UnixMillis(recorded_at_ms),
    )?;
    Ok(Replication::applied(conversation_id))
}

/// Moves a message to `sync` along the transitions [`MessageSync`] names: committed → pending (a
/// local post queued for the host, in its posting transaction), pending → committed or rejected
/// (the host's receipt or event), rejected → pending (Retry). The current state is `Unchanged`;
/// any other transition is a `Conflict`. A change advances the discussion's change version, so
/// its notice carries a new version.
pub(crate) fn set_message_sync(
    connection: &Connection,
    message_id: &str,
    sync: MessageSync,
) -> Result<Replication, WorkbenchError> {
    let (conversation_id, current): (String, MessageSync) = connection
        .query_row(
            "SELECT conversation_id,sync FROM messages WHERE id=?1",
            [message_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| WorkbenchError::Unavailable("The message does not exist.".into()))?;
    use MessageSync::*;
    match (current, sync) {
        (current, sync) if current == sync => return Ok(Replication::Unchanged),
        (Committed, Pending) | (Pending, Committed) | (Pending, Rejected) | (Rejected, Pending) => {
        }
        _ => {
            return Err(conflict(
                "The message's confirmation state cannot change this way.",
            ));
        }
    }
    connection.execute(
        "UPDATE messages SET sync=?2 WHERE id=?1",
        params![message_id, sync.as_str()],
    )?;
    connection.execute(
        "UPDATE conversations SET version=version+1 WHERE id=?1",
        [&conversation_id],
    )?;
    Ok(Replication::applied(&conversation_id))
}

#[cfg(test)]
#[path = "shared_tests.rs"]
mod tests;
