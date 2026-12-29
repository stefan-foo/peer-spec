//! Live and durable draft transitions, including the empty-composer boundary.
use super::excerpt_replies::{self, ExcerptReply};
use super::{
    DiscussionScope, Draft, conflict, deletion, load_draft, required_conversation, required_draft,
    stale_draft,
};
use crate::attachments::{Attachment, Holder};
use crate::{Workbench, WorkbenchError, anchors::SourceAnchor, storage::Store};
use rusqlite::{Connection, OptionalExtension, params};
use std::sync::Arc;

/// A live composer that deliberately has no durable draft content yet.
///
/// The writer state owns this value. Inline drafts retain their captured source only until
/// their first nonblank save; the caller installs the object first, without the writer, then
/// the durable draft and anchor publish in one transaction. A side chat's draft keeps its link
/// on the draft value ([`Draft::side_chat_parent`]) until the same save writes it.
#[derive(Clone)]
pub(crate) struct TransientDraft {
    pub(crate) draft: Draft,
    pub(crate) inline: Option<TransientInlineAnchor>,
    /// The retained submitted-draft row, if any, that this live value overlays.
    pub(crate) durable_revision: Option<i64>,
}

/// Inline evidence kept with an otherwise empty live composer.
///
/// `source` is the captured document revision, shared by every live composer on that revision.
#[derive(Clone)]
pub(crate) struct TransientInlineAnchor {
    pub(crate) anchor: SourceAnchor,
    pub(crate) source: Arc<[u8]>,
}

/// Finds the live global composer or the newest saved global composer in the list's creation
/// order. Side chats and private viewer requests have their own draft identities.
pub(super) fn latest_global_composer(
    state: &crate::WriterSection<'_>,
    specification_id: &str,
) -> Result<Option<Draft>, WorkbenchError> {
    if let Some(live) = state.transient_drafts.values().find(|entry| {
        let draft = &entry.draft;
        draft.specification_id.as_deref() == Some(specification_id)
            && draft.scope == DiscussionScope::Global
            && draft.conversation_id.is_none()
            && draft.side_chat_parent.is_none()
    }) {
        return Ok(Some(live.draft.clone()));
    }
    let connection = &state.store.connection;
    let latest: Option<String> = connection
        .query_row(
            "SELECT d.id FROM drafts d
         WHERE d.specification_id=?1 AND d.scope='global' AND d.conversation_id IS NULL
           AND NOT EXISTS(SELECT 1 FROM draft_side_chats WHERE draft_id=d.id)
           AND NOT EXISTS(SELECT 1 FROM draft_viewer_contexts WHERE draft_id=d.id)
         ORDER BY d.rowid DESC LIMIT 1",
            [specification_id],
            |row| row.get(0),
        )
        .optional()?;
    latest.map(|id| required_draft(connection, &id)).transpose()
}

/// Installs a new composer after atomically retiring any previous inline or side-chat drafts.
/// Immediate submissions use a temporary draft and leave the open composer alone.
pub(crate) fn start_transient_discussion(
    state: &mut crate::WriterSection<'_>,
    transient: TransientDraft,
    replace_existing: bool,
) -> Result<Draft, WorkbenchError> {
    if replace_existing && let Some(id) = &transient.draft.specification_id {
        let tx = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let replaced = deletion::replace_specification_drafts(&tx, &state.transient_drafts, id)?;
        tx.commit()?;
        deletion::publish_draft_replacement(state, replaced)?;
    }
    let draft = transient.draft.clone();
    state.transient_drafts.insert(draft.id.clone(), transient);
    Ok(draft)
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
        return Err(stale_draft());
    }
    let revision = super::next_version(expected_revision)?;
    let transaction = rusqlite::Transaction::new_unchecked(
        &state.store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    if body.trim().is_empty() {
        match transient.draft.conversation_id.as_deref() {
            None => require_unpublished(&transaction, &transient.draft.id)?,
            Some(_) => {
                if let Some(durable) = require_overlay(&transaction, &transient)? {
                    clear_posted_draft(&transaction, &durable, revision)?;
                }
            }
        }
        transaction.commit()?;
        return retain_empty_transient(state, transient, revision, title, body);
    }
    publish_transient(&transaction, &transient, installed, revision, title, body)?;
    let saved = required_draft(&transaction, &transient.draft.id)?;
    transaction.commit()?;
    state.transient_drafts.remove(&transient.draft.id);
    Ok(saved)
}

/// Saves the live draft `transient` as durable revision `revision` with `title` and `body`,
/// inside the caller's transaction: an unposted draft gets its row (and an inline draft its
/// anchor, whose source object `installed` must name), a reply draft its row if it had none.
/// The caller commits, then removes the live value (`transient_drafts.remove`).
pub(super) fn publish_transient(
    transaction: &Connection,
    transient: &TransientDraft,
    installed: Option<&str>,
    revision: i64,
    title: &str,
    body: &str,
) -> Result<(), WorkbenchError> {
    let draft = &transient.draft;
    let Some(conversation_id) = draft.conversation_id.as_deref() else {
        require_unpublished(transaction, &draft.id)?;
        if let Some(inline) = &transient.inline
            && installed != Some(inline.anchor.original_revision())
        {
            return Err(conflict(
                "The draft changed while it was saved. Save it again.",
            ));
        }
        transaction.execute(
            "INSERT INTO drafts(id,specification_id,project_id,revision,scope,composer_preferences,visibility) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                draft.id,
                draft.specification_id,
                draft.project_id,
                revision,
                draft.scope.as_str(),
                serde_json::to_string(&draft.composer_preferences)?,
                draft.visibility.as_str()
            ],
        )?;
        transaction.execute(
            "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,?2,?3,?4)",
            params![draft.id, revision, title, body],
        )?;
        if let Some(inline) = &transient.inline {
            transaction.execute(
                "INSERT INTO discussion_anchors(draft_id,source_revision,original_evidence,evidence_digest,digest_version) VALUES(?1,?2,?3,?4,2)",
                params![
                    draft.id,
                    inline.anchor.original_revision(),
                    inline.anchor.encode()?,
                    inline.anchor.evidence_digest()
                ],
            )?;
        }
        if let Some(link) = &draft.side_chat_parent {
            super::side_chats::save_draft_link(transaction, &draft.id, link)?;
        }
        return Ok(());
    };
    if require_overlay(transaction, transient)?.is_none() {
        transaction.execute(
            "INSERT INTO drafts(id,specification_id,project_id,conversation_id,revision,scope,composer_preferences) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                draft.id,
                draft.specification_id,
                draft.project_id,
                conversation_id,
                revision,
                draft.scope.as_str(),
                draft.composer_preferences.encoded()?
            ],
        )?;
    }
    transaction.execute(
        "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,?2,?3,?4)",
        params![draft.id, revision, title, body],
    )?;
    transaction.execute(
        "UPDATE drafts SET revision=?2 WHERE id=?1",
        params![draft.id, revision],
    )?;
    Ok(())
}

/// Save the approved text, source and any private context in one writer transaction.
/// A reviewed draft must find the inline composer free. Manual refinement still replaces
/// earlier inline work. Global viewer submissions leave the person's composers alone.
pub(crate) fn publish_viewer_draft(
    state: &mut crate::WriterSection<'_>,
    transient: &TransientDraft,
    installed: Option<&str>,
    context: Option<&crate::plugins::ask_context::ViewerRequestContext>,
    reviewed_body: Option<&str>,
) -> Result<Draft, WorkbenchError> {
    let draft = &transient.draft;
    let specification_id = draft.specification_id.as_deref().ok_or_else(|| {
        WorkbenchError::InvalidInput("A viewer composer needs a specification.".into())
    })?;
    let transaction = rusqlite::Transaction::new_unchecked(
        &state.store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    let replaced = if reviewed_body.is_some() {
        deletion::require_free_inline_composer(
            &transaction,
            &state.transient_drafts,
            specification_id,
        )?;
        Vec::new()
    } else if transient.inline.is_some() {
        deletion::replace_specification_drafts(
            &transaction,
            &state.transient_drafts,
            specification_id,
        )?
    } else {
        Vec::new()
    };
    publish_transient(
        &transaction,
        transient,
        installed,
        draft.revision,
        &draft.title,
        reviewed_body.unwrap_or(&draft.body),
    )?;
    if let Some(context) = context {
        crate::plugins::ask_context::append(
            &transaction,
            Holder::Draft {
                draft_id: &draft.id,
                revision: draft.revision,
            },
            std::slice::from_ref(context),
        )?;
    }
    let saved = required_draft(&transaction, &draft.id)?;
    transaction.commit()?;
    deletion::publish_draft_replacement(state, replaced)?;
    Ok(saved)
}

/// Refuses an unposted live draft whose identity was deleted or became durable elsewhere.
fn require_unpublished(transaction: &Connection, draft_id: &str) -> Result<(), WorkbenchError> {
    deletion::require_draft_identity(transaction, draft_id)?;
    if load_draft(transaction, draft_id)?.is_some() {
        return Err(conflict(
            "This draft identity became durable in another workbench.",
        ));
    }
    Ok(())
}

/// The durable reply draft a live reply draft overlays, if any. Refuses a deleted discussion or
/// draft, and a durable draft that changed since the live value was taken.
fn require_overlay(
    transaction: &Connection,
    transient: &TransientDraft,
) -> Result<Option<Draft>, WorkbenchError> {
    let conversation_id = transient.draft.conversation_id.as_deref().ok_or_else(|| {
        WorkbenchError::RecoveryRequired("A reply draft has no conversation identity.".into())
    })?;
    required_conversation(transaction, conversation_id)?;
    deletion::require_draft_identity(transaction, &transient.draft.id)?;
    let durable = load_draft(transaction, &transient.draft.id)?;
    if durable.as_ref().map(|draft| draft.revision) != transient.durable_revision {
        return Err(stale_draft());
    }
    Ok(durable)
}

/// Saves a durable draft whose next revision `revision` would hold nothing (blank text, no
/// attachments, no excerpt replies), inside the caller's transaction: an unposted draft returns to memory only (an
/// inline one keeps its captured source with the live value), a posted reply draft keeps its
/// submitted revisions and gets an empty one. Returns the live value the writer keeps once the
/// caller has committed.
pub(super) fn clear_durable(
    store: &Store,
    transaction: &Connection,
    draft: Draft,
    revision: i64,
    title: &str,
    body: &str,
) -> Result<TransientDraft, WorkbenchError> {
    let (inline, durable_revision) = if draft.conversation_id.is_none() {
        let inline = transient_inline_anchor(store, transaction, &draft)?;
        transaction.execute(
            "DELETE FROM discussion_anchors WHERE draft_id=?1",
            [draft.id.as_str()],
        )?;
        transaction.execute(
            "DELETE FROM draft_versions WHERE draft_id=?1",
            [draft.id.as_str()],
        )?;
        transaction.execute("DELETE FROM drafts WHERE id=?1", [draft.id.as_str()])?;
        (inline, None)
    } else {
        clear_posted_draft(transaction, &draft, revision)?;
        (
            None,
            load_draft(transaction, &draft.id)?.map(|draft| draft.revision),
        )
    };
    Ok(TransientDraft {
        draft: Draft {
            revision,
            title: title.to_owned(),
            body: body.to_owned(),
            attachments: Vec::new(),
            excerpt_replies: Vec::new(),
            viewer_contexts: Vec::new(),
            ..draft
        },
        inline,
        durable_revision,
    })
}

/// Adds `text` to a discussion's reply draft inside the caller's open transaction, after the
/// draft's current text and a blank line (or as its text when it has none), as a new saved
/// revision, with `attachments` and `replies` after the draft's own. The excerpt replies move as
/// they were taken (a withdrawn source stays named, [`ExcerptReply::source_withdrawn`]); posting
/// checks their sources again. `transient` is the draft's live value, if the writer holds one; it
/// must still overlay the durable draft. Refuses a draft of another discussion, a revision that is
/// not the head and more attachments or excerpt replies than a message holds (`Limit`). The caller
/// commits, then removes the live value (`transient_drafts.remove`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn append_to_reply(
    transaction: &Connection,
    transient: Option<&TransientDraft>,
    draft_id: &str,
    conversation_id: &str,
    expected_revision: i64,
    text: &str,
    attachments: &[Attachment],
    replies: &[ExcerptReply],
    viewer_contexts: &[crate::plugins::ask_context::ViewerRequestContext],
) -> Result<Draft, WorkbenchError> {
    deletion::require_draft_identity(transaction, draft_id)?;
    let durable = load_draft(transaction, draft_id)?;
    let current = match transient {
        Some(transient) => {
            if durable.as_ref().map(|draft| draft.revision) != transient.durable_revision {
                return Err(stale_draft());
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
        return Err(stale_draft());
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
            "INSERT INTO drafts(id,specification_id,project_id,conversation_id,revision,scope,composer_preferences) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                draft_id,
                current.specification_id,
                current.project_id,
                conversation_id,
                revision,
                current.scope.as_str(),
                current.composer_preferences.encoded()?
            ],
        )?;
    }
    transaction.execute(
        "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,?2,?3,?4)",
        params![draft_id, revision, current.title, body],
    )?;
    let holder = Holder::Draft { draft_id, revision };
    crate::attachments::append(transaction, holder, &current.attachments)?;
    crate::attachments::append(transaction, holder, attachments)?;
    excerpt_replies::append(transaction, holder, &current.excerpt_replies)?;
    excerpt_replies::append(transaction, holder, replies)?;
    crate::plugins::ask_context::copy(
        transaction,
        Holder::Draft {
            draft_id,
            revision: current.revision,
        },
        holder,
    )?;
    crate::plugins::ask_context::append(transaction, holder, viewer_contexts)?;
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
    // A fork's first message box also holds the discussion's passage.
    let referenced: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM submissions WHERE draft_id=?1)
             OR EXISTS(SELECT 1 FROM conversation_anchors WHERE draft_id=?1)",
        [draft.id.as_str()],
        |row| row.get(0),
    )?;
    if !referenced {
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
    Ok(Some(TransientInlineAnchor {
        anchor,
        source: source.into(),
    }))
}

/// Saves the next revision of the durable `draft` with the same text, attachments and excerpt
/// replies, but for the attachment `without`, inside the caller's transaction, and returns its
/// number.
pub(super) fn next_revision(
    transaction: &Connection,
    draft: &Draft,
    without: Option<&str>,
) -> Result<i64, WorkbenchError> {
    let revision = super::next_version(draft.revision)?;
    transaction.execute(
        "INSERT INTO draft_versions(draft_id,revision,title,body)
         SELECT draft_id,?2,title,body FROM draft_versions WHERE draft_id=?1 AND revision=?3",
        params![draft.id, revision, draft.revision],
    )?;
    crate::attachments::copy(
        transaction,
        Holder::Draft {
            draft_id: &draft.id,
            revision: draft.revision,
        },
        Holder::Draft {
            draft_id: &draft.id,
            revision,
        },
        without,
    )?;
    excerpt_replies::copy(
        transaction,
        Holder::Draft {
            draft_id: &draft.id,
            revision: draft.revision,
        },
        Holder::Draft {
            draft_id: &draft.id,
            revision,
        },
    )?;
    crate::plugins::ask_context::copy(
        transaction,
        Holder::Draft {
            draft_id: &draft.id,
            revision: draft.revision,
        },
        Holder::Draft {
            draft_id: &draft.id,
            revision,
        },
    )?;
    transaction.execute(
        "UPDATE drafts SET revision=?2 WHERE id=?1",
        params![draft.id, revision],
    )?;
    Ok(revision)
}

impl Workbench {
    /// Installs the captured source object of the live inline draft `draft_id`, before the writer
    /// is taken, so its first saved revision can publish the anchor. Returns the installed
    /// revision's name; `None` for a draft that is not a live inline one.
    pub(super) fn install_pending_inline_source(
        &self,
        draft_id: &str,
    ) -> Result<Option<String>, WorkbenchError> {
        let pending = self
            .writer()?
            .transient_drafts
            .get(draft_id)
            .filter(|transient| transient.draft.conversation_id.is_none())
            .and_then(|transient| transient.inline.clone());
        let Some(inline) = pending else {
            return Ok(None);
        };
        let revision = inline.anchor.original_revision();
        self.core.objects().install(revision, &inline.source)?;
        Ok(Some(revision.to_owned()))
    }

    /// Attaches a file to a draft as its next revision, after the draft's other attachments, and
    /// returns the saved draft with its new revision and attachment list. `name` is the file's
    /// name (the interface names a pasted image) and `bytes` its contents; the core decides the
    /// media type from the bytes, sanitizes the name and installs the object before taking the
    /// writer. An empty live composer becomes a saved draft that keeps its blank text.
    ///
    /// Errors: `Unavailable` for a draft of a discussion visible to everyone in a joined
    /// specification (guests do not send attachments yet; see
    /// [`crate::attachments::AttachmentsUnavailableReason`]); `Conflict` when `expected_revision`
    /// is not the draft's head; `Limit` for a file
    /// over its size limit or a draft over [`crate::attachments::MAX_ATTACHMENTS`] attachments or
    /// [`crate::attachments::MAX_TOTAL_BYTES`]; `InvalidInput` for an empty file, a damaged
    /// image or a name with nothing left; a deleted draft or discussion as [`Self::save_draft`].
    pub fn add_draft_attachment(
        &self,
        draft_id: &str,
        expected_revision: i64,
        name: &str,
        bytes: &[u8],
    ) -> Result<Draft, WorkbenchError> {
        super::valid_id(draft_id)?;
        {
            let state = self.writer()?;
            let draft = match state.transient_drafts.get(draft_id) {
                Some(transient) => transient.draft.clone(),
                None => required_draft(&state.store.connection, draft_id)?,
            };
            if let Some(reason) = crate::attachments::unavailable(
                &state.store.connection,
                draft.specification_id.as_deref(),
                draft.visibility,
            )? {
                return Err(crate::attachments::attachments_refusal(reason));
            }
        }
        let candidate = crate::attachments::inspect(name, bytes)?;
        // A first saved revision of an inline draft retains its captured source, as a save does.
        let installed = self.install_pending_inline_source(draft_id)?;
        self.core.objects().install(&candidate.digest, bytes)?;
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
                let revision = super::next_version(expected_revision)?;
                publish_transient(
                    &transaction,
                    transient,
                    installed.as_deref(),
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
                next_revision(&transaction, &draft, None)?
            }
        };
        let attachment = crate::attachments::record(&transaction, &candidate)?;
        crate::attachments::append(
            &transaction,
            Holder::Draft { draft_id, revision },
            &[attachment],
        )?;
        let saved = required_draft(&transaction, draft_id)?;
        transaction.commit()?;
        state.transient_drafts.remove(draft_id);
        Ok(saved)
    }

    /// Removes attachment `attachment_id` from a draft as its next revision and returns the saved
    /// draft. A draft left with blank text and no attachments or excerpt replies is cleared as a
    /// blank [`Self::save_draft`] clears it. Errors: `Conflict` when `expected_revision` is not
    /// the draft's head; `NotFound` when the head revision does not list the attachment.
    pub fn remove_draft_attachment(
        &self,
        draft_id: &str,
        expected_revision: i64,
        attachment_id: &str,
    ) -> Result<Draft, WorkbenchError> {
        super::valid_id(draft_id)?;
        super::valid_id(attachment_id)?;
        let mut state = self.writer()?;
        let not_listed =
            || WorkbenchError::NotFound("The draft does not have this attachment.".into());
        if let Some(transient) = state.transient_drafts.get(draft_id) {
            // A live composer has no saved revision, so no attachments.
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
        if !draft
            .attachments
            .iter()
            .any(|item| item.id == attachment_id)
        {
            return Err(not_listed());
        }
        let last_attachment = draft.attachments.len() == 1;
        if draft.body.trim().is_empty()
            && last_attachment
            && draft.excerpt_replies.is_empty()
            && draft.viewer_contexts.is_empty()
        {
            let revision = super::next_version(draft.revision)?;
            let (title, body) = (draft.title.clone(), draft.body.clone());
            let live = clear_durable(&state.store, &transaction, draft, revision, &title, &body)?;
            transaction.commit()?;
            let cleared = live.draft.clone();
            state.transient_drafts.insert(draft_id.to_owned(), live);
            return Ok(cleared);
        }
        next_revision(&transaction, &draft, Some(attachment_id))?;
        let saved = required_draft(&transaction, draft_id)?;
        transaction.commit()?;
        Ok(saved)
    }
}
