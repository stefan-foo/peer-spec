//! Live and durable draft transitions, including the empty-composer boundary.
use super::{
    DiscussionScope, Draft, conflict, deletion, load_draft, required_conversation, required_draft,
};
use crate::{WorkbenchError, anchors::SourceAnchor, storage::Store};
use rusqlite::{Connection, OptionalExtension, params};

/// A live composer that deliberately has no durable draft content yet.
///
/// The writer state owns this value. Inline drafts retain their captured source only until
/// their first nonblank save; the caller installs the object first, without the writer, then
/// the durable draft and anchor publish in one transaction.
#[derive(Clone)]
pub(crate) struct TransientDraft {
    pub(crate) draft: Draft,
    pub(crate) inline: Option<TransientInlineAnchor>,
    /// The retained submitted-draft row, if any, that this live value overlays.
    pub(crate) durable_revision: Option<i64>,
}

/// Inline evidence kept with an otherwise empty live composer.
#[derive(Clone)]
pub(crate) struct TransientInlineAnchor {
    pub(crate) anchor: SourceAnchor,
    pub(crate) source: Vec<u8>,
}

/// `installed` names the source object the caller installed for an inline draft's first
/// nonblank save; the save refuses to publish an anchor whose object was not installed.
pub(crate) fn save_transient_draft(
    state: &mut crate::WriterSection<'_>,
    transient: TransientDraft,
    installed: Option<&str>,
    expected_revision: i64,
    title: &str,
    body: &str,
) -> Result<Draft, WorkbenchError> {
    if transient.draft.revision != expected_revision {
        return Err(conflict(
            "The draft has newer saved input. Reload before saving.",
        ));
    }
    let revision = super::next_version(expected_revision)?;
    if transient.draft.conversation_id.is_none() {
        if body.trim().is_empty() {
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            deletion::require_draft_identity(&transaction, &transient.draft.id)?;
            if load_draft(&transaction, &transient.draft.id)?.is_some() {
                return Err(conflict(
                    "This draft identity became durable in another workbench.",
                ));
            }
            transaction.commit()?;
            return retain_empty_transient(state, transient, revision, title, body);
        }
        if let Some(inline) = &transient.inline
            && installed != Some(inline.anchor.original_revision())
        {
            return Err(conflict(
                "The draft changed while it was saved. Save it again.",
            ));
        }
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        deletion::require_draft_identity(&transaction, &transient.draft.id)?;
        if load_draft(&transaction, &transient.draft.id)?.is_some() {
            return Err(conflict(
                "This draft identity became durable in another workbench.",
            ));
        }
        transaction.execute(
            "INSERT INTO drafts(id,specification_id,project_id,revision,scope,composer_preferences,visibility) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                transient.draft.id,
                transient.draft.specification_id,
                transient.draft.project_id,
                revision,
                transient.draft.scope.as_str(),
                serde_json::to_string(&transient.draft.composer_preferences)?,
                transient.draft.visibility.as_str()
            ],
        )?;
        transaction.execute(
            "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,?2,?3,?4)",
            params![transient.draft.id, revision, title, body],
        )?;
        if let Some(inline) = &transient.inline {
            transaction.execute(
                "INSERT INTO discussion_anchors(draft_id,source_revision,original_evidence,evidence_digest,digest_version) VALUES(?1,?2,?3,?4,2)",
                params![
                    transient.draft.id,
                    inline.anchor.original_revision(),
                    inline.anchor.encode()?,
                    inline.anchor.evidence_digest()
                ],
            )?;
        }
        let saved = required_draft(&transaction, &transient.draft.id)?;
        transaction.commit()?;
        state.transient_drafts.remove(&transient.draft.id);
        return Ok(saved);
    }

    let transaction = rusqlite::Transaction::new_unchecked(
        &state.store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    let conversation_id = transient.draft.conversation_id.as_deref().ok_or_else(|| {
        WorkbenchError::RecoveryRequired("A reply draft has no conversation identity.".into())
    })?;
    required_conversation(&transaction, conversation_id)?;
    deletion::require_draft_identity(&transaction, &transient.draft.id)?;
    let durable = load_draft(&transaction, &transient.draft.id)?;
    if durable.as_ref().map(|draft| draft.revision) != transient.durable_revision {
        return Err(conflict(
            "The draft has newer saved input. Reload before saving.",
        ));
    }
    if body.trim().is_empty() {
        if let Some(durable) = durable {
            clear_posted_draft(&transaction, &durable, revision)?;
        }
        transaction.commit()?;
        return retain_empty_transient(state, transient, revision, title, body);
    }
    if durable.is_none() {
        deletion::require_draft_identity(&transaction, &transient.draft.id)?;
        transaction.execute(
            "INSERT INTO drafts(id,specification_id,project_id,conversation_id,revision,scope) VALUES(?1,?2,?3,?4,?5,?6)",
            params![
                transient.draft.id,
                transient.draft.specification_id,
                transient.draft.project_id,
                transient.draft.conversation_id,
                revision,
                transient.draft.scope.as_str()
            ],
        )?;
    }
    transaction.execute(
        "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,?2,?3,?4)",
        params![transient.draft.id, revision, title, body],
    )?;
    transaction.execute(
        "UPDATE drafts SET revision=?2 WHERE id=?1",
        params![transient.draft.id, revision],
    )?;
    let saved = required_draft(&transaction, &transient.draft.id)?;
    transaction.commit()?;
    state.transient_drafts.remove(&transient.draft.id);
    Ok(saved)
}

/// Adds `text` to a discussion's reply draft inside the caller's open transaction, after the
/// draft's current text and a blank line (or as its text when it has none), as a new saved
/// revision. `transient` is the draft's live value, if the writer holds one; it must still
/// overlay the durable draft. Refuses a draft of another discussion and a revision that is not
/// the head. The caller commits, then removes the live value (`transient_drafts.remove`).
pub(crate) fn append_to_reply(
    transaction: &Connection,
    transient: Option<&TransientDraft>,
    draft_id: &str,
    conversation_id: &str,
    expected_revision: i64,
    text: &str,
) -> Result<Draft, WorkbenchError> {
    deletion::require_draft_identity(transaction, draft_id)?;
    let durable = load_draft(transaction, draft_id)?;
    let current = match transient {
        Some(transient) => {
            if durable.as_ref().map(|draft| draft.revision) != transient.durable_revision {
                return Err(conflict(
                    "The draft has newer saved input. Reload before saving.",
                ));
            }
            transient.draft.clone()
        }
        None => durable
            .clone()
            .ok_or_else(|| WorkbenchError::NotFound("The reply draft does not exist.".into()))?,
    };
    if current.conversation_id.as_deref() != Some(conversation_id) {
        return Err(WorkbenchError::InvalidInput(
            "This draft is not the reply of the follow-up's discussion.".into(),
        ));
    }
    if current.revision != expected_revision {
        return Err(conflict(
            "The draft has newer saved input. Reload before saving.",
        ));
    }
    let body = if current.body.trim().is_empty() {
        text.to_owned()
    } else {
        format!("{}\n\n{text}", current.body)
    };
    super::valid_text(&current.title, &body, false)?;
    let revision = super::next_version(expected_revision)?;
    if durable.is_none() {
        transaction.execute(
            "INSERT INTO drafts(id,specification_id,project_id,conversation_id,revision,scope) VALUES(?1,?2,?3,?4,?5,?6)",
            params![
                draft_id,
                current.specification_id,
                current.project_id,
                conversation_id,
                revision,
                current.scope.as_str()
            ],
        )?;
    }
    transaction.execute(
        "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,?2,?3,?4)",
        params![draft_id, revision, current.title, body],
    )?;
    transaction.execute(
        "UPDATE drafts SET revision=?2 WHERE id=?1",
        params![draft_id, revision],
    )?;
    required_draft(transaction, draft_id)
}

fn retain_empty_transient(
    state: &mut crate::WriterSection<'_>,
    transient: TransientDraft,
    revision: i64,
    title: &str,
    body: &str,
) -> Result<Draft, WorkbenchError> {
    let cleared = Draft {
        revision,
        title: title.to_owned(),
        body: body.to_owned(),
        ..transient.draft
    };
    state.transient_drafts.insert(
        cleared.id.clone(),
        TransientDraft {
            draft: cleared.clone(),
            inline: transient.inline,
            durable_revision: transient.durable_revision.map(|_| revision),
        },
    );
    Ok(cleared)
}

pub(crate) fn clear_posted_draft(
    connection: &Connection,
    draft: &Draft,
    revision: i64,
) -> Result<(), WorkbenchError> {
    let conversation_id = draft.conversation_id.as_deref().ok_or_else(|| {
        WorkbenchError::RecoveryRequired("A posted draft has no conversation identity.".into())
    })?;
    let submitted: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM submissions WHERE draft_id=?1)",
        [draft.id.as_str()],
        |row| row.get(0),
    )?;
    if !submitted {
        connection.execute(
            "DELETE FROM draft_versions WHERE draft_id=?1",
            [draft.id.as_str()],
        )?;
        connection.execute("DELETE FROM drafts WHERE id=?1", [draft.id.as_str()])?;
        return Ok(());
    }
    let title: String = connection.query_row(
        "SELECT title FROM conversations WHERE id=?1",
        [conversation_id],
        |row| row.get(0),
    )?;
    connection.execute(
        "DELETE FROM draft_versions
         WHERE draft_id=?1
           AND NOT EXISTS(
             SELECT 1 FROM submissions
             WHERE submissions.draft_id=draft_versions.draft_id
               AND submissions.draft_revision=draft_versions.revision
           )",
        [draft.id.as_str()],
    )?;
    connection.execute(
        "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,?2,?3,'')",
        params![draft.id, revision, title],
    )?;
    connection.execute(
        "UPDATE drafts SET revision=?2 WHERE id=?1",
        params![draft.id, revision],
    )?;
    Ok(())
}

pub(crate) fn transient_inline_anchor(
    store: &Store,
    connection: &Connection,
    draft: &Draft,
) -> Result<Option<TransientInlineAnchor>, WorkbenchError> {
    let stored = connection
        .query_row(
            "SELECT source_revision,original_evidence,evidence_digest FROM discussion_anchors WHERE draft_id=?1",
            [draft.id.as_str()],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((revision, evidence, digest)) = stored else {
        if draft.scope == DiscussionScope::Inline {
            return Err(WorkbenchError::RecoveryRequired(
                "Inline draft has no original evidence.".into(),
            ));
        }
        return Ok(None);
    };
    let source = crate::discussions::retained_source(&store.directory, &revision)?;
    let anchor = SourceAnchor::decode(&evidence, &digest, &source)?;
    Ok(Some(TransientInlineAnchor { anchor, source }))
}
