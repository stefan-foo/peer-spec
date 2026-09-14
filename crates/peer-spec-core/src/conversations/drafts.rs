//! Live and durable draft transitions, including the empty-composer boundary.
use super::{
    DiscussionScope, Draft, conflict, deletion, load_draft, required_conversation, required_draft,
};
use crate::{WorkbenchError, anchors::SourceAnchor, storage::Store};
use rusqlite::{Connection, OptionalExtension, params};

/// A live composer that deliberately has no durable draft content yet.
///
/// State owns this value under the workbench lock. Inline drafts retain their
/// captured source only until their first nonblank save; that save installs the
/// object first, then publishes the durable draft and anchor in one transaction.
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

pub(crate) fn save_transient_draft(
    state: &mut crate::State,
    transient: TransientDraft,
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
        if let Some(inline) = &transient.inline {
            state
                .store
                .install_object(inline.anchor.original_revision(), &inline.source)?;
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
            "INSERT INTO drafts(id,specification_id,revision,scope) VALUES(?1,?2,?3,?4)",
            params![
                transient.draft.id,
                transient.draft.specification_id,
                revision,
                transient.draft.scope.as_str()
            ],
        )?;
        transaction.execute(
            "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,?2,?3,?4)",
            params![transient.draft.id, revision, title, body],
        )?;
        if let Some(inline) = &transient.inline {
            transaction.execute(
                "INSERT INTO discussion_anchors(draft_id,source_revision,original_evidence) VALUES(?1,?2,?3)",
                params![
                    transient.draft.id,
                    inline.anchor.original_revision(),
                    inline.anchor.encode()?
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
            "INSERT INTO drafts(id,specification_id,conversation_id,revision,scope) VALUES(?1,?2,?3,?4,?5)",
            params![
                transient.draft.id,
                transient.draft.specification_id,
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

fn retain_empty_transient(
    state: &mut crate::State,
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
            "SELECT source_revision,original_evidence FROM discussion_anchors WHERE draft_id=?1",
            [draft.id.as_str()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()?;
    let Some((revision, evidence)) = stored else {
        if draft.scope == DiscussionScope::Inline {
            return Err(WorkbenchError::RecoveryRequired(
                "Inline draft has no original evidence.".into(),
            ));
        }
        return Ok(None);
    };
    let source = crate::discussions::retained_source(store, &revision)?;
    let anchor = SourceAnchor::decode(&evidence, &source)?;
    Ok(Some(TransientInlineAnchor { anchor, source }))
}

/// Removes obsolete v12 and earlier empty unposted drafts. Their bodies never
/// contained user content, so they become absent after the first v13 open.
pub(crate) fn upgrade_empty_drafts(store: &Store) -> Result<(), WorkbenchError> {
    let transaction = store.connection.unchecked_transaction()?;
    let ids = {
        let mut query = transaction.prepare(
            "SELECT d.id FROM drafts d
             WHERE d.conversation_id IS NULL
               AND NOT EXISTS(SELECT 1 FROM submissions s WHERE s.draft_id=d.id)
             ORDER BY d.id",
        )?;
        query
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?
    };
    for id in ids {
        let is_empty = {
            let mut query = transaction
                .prepare("SELECT body FROM draft_versions WHERE draft_id=?1 ORDER BY revision")?;
            let mut rows = query.query([id.as_str()])?;
            let mut is_empty = true;
            while let Some(row) = rows.next()? {
                let body: String = row.get(0)?;
                if !body.trim().is_empty() {
                    is_empty = false;
                    break;
                }
            }
            is_empty
        };
        if is_empty {
            transaction.execute(
                "DELETE FROM discussion_anchors WHERE draft_id=?1",
                [id.as_str()],
            )?;
            transaction.execute(
                "DELETE FROM draft_versions WHERE draft_id=?1",
                [id.as_str()],
            )?;
            transaction.execute("DELETE FROM drafts WHERE id=?1", [id.as_str()])?;
        }
    }
    transaction.pragma_update(None, "user_version", 13)?;
    transaction.commit()?;
    Ok(())
}
