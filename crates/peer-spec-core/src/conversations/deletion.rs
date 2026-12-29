//! Discussion deletion removes live composer/transcript data while preserving immutable source provenance.
//! Tombstones retain retired identities so delayed commands cannot create replacement discussions.
use super::*;
use crate::storage::Store;
use sha2::{Digest, Sha256};

/// Exact local discussion scope and retained evidence, protected by an opaque optimistic token.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DiscussionDeletionPreview {
    pub conversation_id: String,
    /// The discussion's owner columns: exactly one is set.
    pub specification_id: Option<String>,
    pub project_id: Option<String>,
    pub title: String,
    pub scope: DiscussionScope,
    pub message_count: i64,
    pub draft_count: i64,
    pub retained_run_count: i64,
    pub retained_proposal_count: i64,
    pub retained_source_operation_count: i64,
    /// The posted side chats of this discussion; deleting it keeps them (SPEC-033 REQ-258.2).
    pub side_chats_kept: u32,
    pub revision_token: String,
}

/// An unposted draft's exact saved version. Posted drafts require the full discussion preview.
#[derive(Clone, Debug, serde::Serialize)]
pub struct DraftDeletionPreview {
    pub draft_id: String,
    /// The draft's owner columns: exactly one is set.
    pub specification_id: Option<String>,
    pub project_id: Option<String>,
    pub title: String,
    pub scope: DiscussionScope,
    pub revision: i64,
    pub revision_token: String,
}

/// The SQL condition, over `conversations c`, that this person may delete the discussion
/// ([`Conversation::may_delete`]): a joined specification's discussions visible to everyone, and
/// those of its project, are the host's; deleting the local copy would only hide it here while
/// everyone else keeps it, so only the host deletes them and a replica never sends or applies a
/// deletion (D14). An owner-only one never left this device and stays deletable.
pub(crate) static MAY_DELETE: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    format!(
        "(NOT {VISIBLE_TO_EVERYONE} OR NOT EXISTS(SELECT 1 FROM replica_bindings b
             WHERE b.specification_id=c.specification_id OR b.project_id=c.project_id))"
    )
});

pub(crate) const SCHEMA: &str = "
CREATE TABLE discussion_deletions (
        conversation_id TEXT PRIMARY KEY REFERENCES conversations(id), revision_token TEXT NOT NULL);
CREATE TABLE deleted_drafts (
        id TEXT PRIMARY KEY, conversation_id TEXT REFERENCES discussion_deletions(conversation_id),
        revision_token TEXT NOT NULL);";

pub(crate) fn require_live(connection: &Connection, id: &str) -> Result<(), WorkbenchError> {
    let deleted: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=?1)",
        [id],
        |row| row.get(0),
    )?;
    if deleted {
        return Err(conflict(
            "This discussion was deleted. Delayed actions cannot restore it.",
        ));
    }
    Ok(())
}

pub(crate) fn require_draft_identity(
    connection: &Connection,
    id: &str,
) -> Result<(), WorkbenchError> {
    let deleted: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM deleted_drafts WHERE id=?1)",
        [id],
        |row| row.get(0),
    )?;
    if deleted {
        return Err(conflict(
            "This draft was deleted. Delayed saves cannot restore it.",
        ));
    }
    Ok(())
}

impl Workbench {
    /// Checks the durable retirement record without treating a missing or unsaved draft as deleted.
    /// Native editors use this after a failed operation to reconcile an already committed deletion.
    pub fn is_draft_deleted(&self, draft_id: &str) -> Result<bool, WorkbenchError> {
        valid_id(draft_id)?;
        let state = self.writer()?;
        Ok(state.store.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM deleted_drafts WHERE id=?1)",
            [draft_id],
            |row| row.get(0),
        )?)
    }

    /// Reads a consistent deletion scope. Source mutation/recovery and active runs require completion first.
    pub fn preview_discussion_deletion(
        &self,
        conversation_id: &str,
    ) -> Result<DiscussionDeletionPreview, WorkbenchError> {
        let state = self.writer()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let result = discussion_preview_with_live_drafts(
            discussion_preview(&state.store, conversation_id)?,
            &state,
        );
        transaction.commit()?;
        Ok(result)
    }

    /// Deletes only the exact previewed live discussion data; source and immutable run/proposal evidence remain.
    /// A committed token retries successfully. Changed drafts, messages or evidence require a new preview.
    pub fn delete_discussion(
        &self,
        conversation_id: &str,
        expected_revision_token: &str,
    ) -> Result<(), WorkbenchError> {
        let mut state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if let Some(token) = transaction
            .query_row(
                "SELECT revision_token FROM discussion_deletions WHERE conversation_id=?1",
                [conversation_id],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        {
            return require_token(&token, expected_revision_token);
        }
        let preview = discussion_preview_with_live_drafts(
            discussion_preview(&state.store, conversation_id)?,
            &state,
        );
        require_token(&preview.revision_token, expected_revision_token)?;
        transaction.execute("UPDATE conversations SET title='Deleted discussion',message_version=0,resolution_version=0,resolved=0,read_message_version=0 WHERE id=?1", [conversation_id])?;
        transaction.execute(
            "INSERT INTO discussion_deletions(conversation_id,revision_token) VALUES(?1,?2)",
            params![conversation_id, expected_revision_token],
        )?;
        transaction.execute("INSERT INTO deleted_drafts(id,conversation_id,revision_token) SELECT id,conversation_id,?2 FROM drafts WHERE conversation_id=?1", params![conversation_id,expected_revision_token])?;
        for draft in state
            .transient_drafts
            .values()
            .filter(|draft| draft.draft.conversation_id.as_deref() == Some(conversation_id))
        {
            transaction.execute(
                "INSERT OR IGNORE INTO deleted_drafts(id,conversation_id,revision_token) VALUES(?1,?2,?3)",
                params![draft.draft.id, conversation_id, expected_revision_token],
            )?;
        }
        // A deleted side chat keeps its tombstone row, so no trigger removes its link; the
        // parent's message links refresh (REQ-258.3). A parent keeps its side chats' links.
        let parent = super::side_chats::live_parent(&transaction, conversation_id)?;
        super::side_chats::forget(&transaction, conversation_id)?;
        super::forks::forget(&transaction, conversation_id)?;
        // A deleted parent's side chats show it as deleted (REQ-254.2, REQ-258.2).
        super::side_chats::touch_side_chats(&transaction, conversation_id)?;
        // The agent context ends with the discussion: its workspace record goes before the
        // context row, and its folder after the commit (SPEC-016 REQ-102.11).
        let closed =
            crate::agent::workspace::forget_conversation_context(&transaction, conversation_id)?;
        // Design request rows name the messages, so they go first; picture rows and attachment
        // links go with each message by trigger.
        crate::design::requests::forget_discussion(&transaction, conversation_id)?;
        crate::plugins::asks::forget_discussion(&transaction, conversation_id)?;
        for sql in [
            "DELETE FROM submissions WHERE draft_id IN (SELECT id FROM drafts WHERE conversation_id=?1)",
            "DELETE FROM message_versions WHERE message_id IN (SELECT id FROM messages WHERE conversation_id=?1)",
            "DELETE FROM messages WHERE conversation_id=?1",
            "DELETE FROM resolution_events WHERE conversation_id=?1",
            "DELETE FROM discussion_reattachments WHERE conversation_id=?1",
            "DELETE FROM conversation_anchors WHERE conversation_id=?1",
            "DELETE FROM discussion_anchors WHERE draft_id IN (SELECT id FROM drafts WHERE conversation_id=?1)",
            "DELETE FROM draft_versions WHERE draft_id IN (SELECT id FROM drafts WHERE conversation_id=?1)",
            "DELETE FROM drafts WHERE conversation_id=?1",
            "DELETE FROM agent_contexts WHERE conversation_id=?1",
        ] {
            transaction.execute(sql, [conversation_id])?;
        }
        if let Some(id) = &preview.specification_id {
            crate::agent::scheduling::settle_mode_transition(&state.store, id)?;
        }
        transaction.commit()?;
        state
            .transient_drafts
            .retain(|_, draft| draft.draft.conversation_id.as_deref() != Some(conversation_id));
        super::publish_changed(&state, conversation_id)?;
        if let Some(parent) = parent {
            super::publish_changed(&state, &parent)?;
        }
        // Its follow-ups were removed with it (a trigger of the follow-up schema).
        crate::agent::publish_follow_ups(&state, conversation_id)?;
        if let Some(id) = &preview.specification_id {
            crate::agent::scheduling::publish_editing(&state, id)?;
        }
        drop(state);
        if let Some(context_id) = closed {
            crate::agent::workspace::remove_closed_files(&self.core, &context_id);
        }
        Ok(())
    }

    pub fn preview_draft_deletion(
        &self,
        draft_id: &str,
    ) -> Result<DraftDeletionPreview, WorkbenchError> {
        let state = self.writer()?;
        require_draft_identity(&state.store.connection, draft_id)?;
        if load_draft(&state.store.connection, draft_id)?.is_some() {
            let transaction = state.store.connection.unchecked_transaction()?;
            let result = draft_preview(&transaction, draft_id)?;
            transaction.commit()?;
            return Ok(result);
        }
        if let Some(draft) = state.transient_drafts.get(draft_id) {
            return transient_draft_preview(&draft.draft);
        }
        let transaction = state.store.connection.unchecked_transaction()?;
        let result = draft_preview(&transaction, draft_id)?;
        transaction.commit()?;
        Ok(result)
    }

    /// Releases an abandoned empty passage or side chat. A window can close while a save is
    /// in flight, so it cannot authorize discarding a newer revision or any durable contents.
    pub fn release_empty_inline_draft(
        &self,
        draft_id: &str,
        expected_revision: i64,
    ) -> Result<(), WorkbenchError> {
        super::valid_id(draft_id)?;
        let token = {
            let state = self.writer()?;
            let Some(live) = state.transient_drafts.get(draft_id) else {
                return Ok(());
            };
            let draft = &live.draft;
            if live.durable_revision.is_some()
                || draft.revision != expected_revision
                || draft.conversation_id.is_some()
                || (draft.scope != super::DiscussionScope::Inline
                    && draft.side_chat_parent.is_none())
                || !draft.title.trim().is_empty()
                || !draft.body.trim().is_empty()
                || !draft.attachments.is_empty()
                || !draft.excerpt_replies.is_empty()
                || !draft.viewer_contexts.is_empty()
            {
                return Ok(());
            }
            transient_draft_preview(draft)?.revision_token
        };
        // Recheck the token under the deletion transaction and retire this exact UUID.
        self.delete_draft(draft_id, &token)
    }

    /// Discard a passage or side chat only after its owner confirms the displayed version.
    /// The deletion token also catches a save or post that races the confirmation.
    pub fn discard_inline_draft(
        &self,
        draft_id: &str,
        expected_revision: i64,
    ) -> Result<(), WorkbenchError> {
        super::valid_id(draft_id)?;
        let draft = self.read_draft(draft_id)?;
        if draft.conversation_id.is_some()
            || (draft.scope != super::DiscussionScope::Inline && draft.side_chat_parent.is_none())
        {
            return Err(conflict(
                "Only an unposted passage or side chat can be discarded here.",
            ));
        }
        let preview = self.preview_draft_deletion(draft_id)?;
        if draft.revision != expected_revision || preview.revision != expected_revision {
            return Err(super::stale_draft());
        }
        self.delete_draft(draft_id, &preview.revision_token)
    }

    /// Deletes one unposted draft and its local anchor association, retaining its retired UUID.
    pub fn delete_draft(
        &self,
        draft_id: &str,
        expected_revision_token: &str,
    ) -> Result<(), WorkbenchError> {
        let mut state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if let Some(token) = transaction
            .query_row(
                "SELECT revision_token FROM deleted_drafts WHERE id=?1",
                [draft_id],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        {
            return require_token(&token, expected_revision_token);
        }
        if let Some(draft) = state.transient_drafts.get(draft_id) {
            if load_draft(&transaction, draft_id)?.is_some() {
                return Err(conflict(
                    "This draft identity became durable in another workbench. Reload before deleting.",
                ));
            }
            let preview = transient_draft_preview(&draft.draft)?;
            require_token(&preview.revision_token, expected_revision_token)?;
            transaction.execute(
                "INSERT INTO deleted_drafts(id,revision_token) VALUES(?1,?2)",
                params![draft_id, expected_revision_token],
            )?;
            transaction.commit()?;
            return publish_draft_replacement(&mut state, vec![draft_id.to_owned()]);
        }
        let preview = draft_preview(&transaction, draft_id)?;
        require_token(&preview.revision_token, expected_revision_token)?;
        transaction.execute(
            "INSERT INTO deleted_drafts(id,revision_token) VALUES(?1,?2)",
            params![draft_id, expected_revision_token],
        )?;
        delete_unposted_rows(&transaction, draft_id)?;
        transaction.commit()?;
        publish_draft_replacement(&mut state, vec![draft_id.to_owned()])
    }

    /// Discards the unposted draft `draft_id` that a refused submission the core prepared itself
    /// left behind (a viewer's request, `plugins::asks`): its saved rows go as
    /// [`Self::delete_draft`] removes them, also for a reply in a posted discussion, and so does
    /// its live value. Its id is not retired, since no composer ever showed it: a retry with the
    /// same identity prepares it again. Nothing changes for a posted draft (one with a
    /// submission) or one never made.
    pub(crate) fn discard_unposted_draft(&self, draft_id: &str) -> Result<(), WorkbenchError> {
        let mut state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let posted: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM submissions WHERE draft_id=?1)",
            [draft_id],
            |row| row.get(0),
        )?;
        if posted {
            return Ok(());
        }
        delete_unposted_rows(&transaction, draft_id)?;
        transaction.commit()?;
        state.transient_drafts.remove(draft_id);
        Ok(())
    }
}

/// Retires older unposted inline and side-chat drafts. The specification's global composer
/// and viewer requests prepared for immediate submission have independent lifetimes.
/// Reply drafts belong to posted discussions. The caller removes replaced live drafts after commit.
pub(crate) fn replace_specification_drafts(
    connection: &Connection,
    live: &std::collections::HashMap<String, TransientDraft>,
    specification_id: &str,
) -> Result<Vec<String>, WorkbenchError> {
    let mut replaced = saved_specification_drafts(connection, specification_id)?;
    for id in &replaced {
        retire_replaced_draft(connection, id)?;
        delete_unposted_rows(connection, id)?;
    }
    for id in live_specification_drafts(live, specification_id) {
        if retire_replaced_draft(connection, id)? {
            replaced.push(id.clone());
        }
    }
    Ok(replaced)
}

/// Check the same composers replacement would retire. A live composer in another window
/// may contain unsaved input even though the core has not received its first keystroke.
pub(super) fn require_free_inline_composer(
    connection: &Connection,
    live: &std::collections::HashMap<String, TransientDraft>,
    specification_id: &str,
) -> Result<(), WorkbenchError> {
    if live_specification_drafts(live, specification_id)
        .next()
        .is_some()
        || !saved_specification_drafts(connection, specification_id)?.is_empty()
    {
        return Err(conflict(
            "Finish or discard the existing passage or side chat draft in this specification first.",
        ));
    }
    Ok(())
}

fn saved_specification_drafts(
    connection: &Connection,
    specification_id: &str,
) -> Result<Vec<String>, WorkbenchError> {
    let mut query = connection.prepare(
        "SELECT d.id FROM drafts d WHERE d.specification_id=?1 AND d.conversation_id IS NULL
           AND (d.scope='inline' OR EXISTS(SELECT 1 FROM draft_side_chats WHERE draft_id=d.id))",
    )?;
    Ok(query
        .query_map([specification_id], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?)
}

fn live_specification_drafts<'a>(
    live: &'a std::collections::HashMap<String, TransientDraft>,
    specification_id: &'a str,
) -> impl Iterator<Item = &'a String> {
    live.iter().filter_map(move |(id, entry)| {
        let draft = &entry.draft;
        (draft.conversation_id.is_none()
            && (draft.scope == super::DiscussionScope::Inline || draft.side_chat_parent.is_some())
            && draft.specification_id.as_deref() == Some(specification_id))
        .then_some(id)
    })
}

fn retire_replaced_draft(connection: &Connection, id: &str) -> Result<bool, WorkbenchError> {
    Ok(connection.execute(
        "INSERT INTO deleted_drafts(id,revision_token) VALUES(?1,'replaced') ON CONFLICT(id) DO NOTHING",
        [id],
    )? != 0)
}

/// Removes live drafts and informs every window after their retirement is committed.
pub(super) fn publish_draft_replacement(
    state: &mut crate::WriterSection<'_>,
    draft_ids: Vec<String>,
) -> Result<(), WorkbenchError> {
    if !draft_ids.is_empty() {
        for id in &draft_ids {
            state.transient_drafts.remove(id);
        }
        state.publish(crate::ChangeKind::DraftsReplaced { draft_ids })?;
    }
    Ok(())
}

fn delete_unposted_rows(connection: &Connection, id: &str) -> Result<(), WorkbenchError> {
    for sql in [
        "DELETE FROM discussion_anchors WHERE draft_id=?1",
        "DELETE FROM draft_versions WHERE draft_id=?1",
        "DELETE FROM drafts WHERE id=?1",
    ] {
        connection.execute(sql, [id])?;
    }
    Ok(())
}

fn discussion_preview_with_live_drafts(
    mut preview: DiscussionDeletionPreview,
    state: &crate::WriterSection<'_>,
) -> DiscussionDeletionPreview {
    let mut drafts = state
        .transient_drafts
        .values()
        .filter(|draft| {
            draft.draft.conversation_id.as_deref() == Some(preview.conversation_id.as_str())
        })
        .map(|draft| &draft.draft)
        .collect::<Vec<_>>();
    drafts.sort_by(|left, right| left.id.cmp(&right.id));
    if drafts.is_empty() {
        return preview;
    }
    let mut hash = Sha256::new();
    hash.update(preview.revision_token.as_bytes());
    for draft in drafts {
        hash.update(draft.id.as_bytes());
        hash.update([0]);
        hash.update(draft.revision.to_be_bytes());
        hash.update([0]);
        hash.update(draft.title.as_bytes());
        hash.update([0]);
        hash.update(draft.body.as_bytes());
        hash.update([0]);
        preview.draft_count += 1;
    }
    preview.revision_token = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    preview
}

fn transient_draft_preview(draft: &Draft) -> Result<DraftDeletionPreview, WorkbenchError> {
    if draft.conversation_id.is_some() {
        return Err(conflict(
            "This draft belongs to a posted discussion. Preview deleting the discussion instead.",
        ));
    }
    let mut hash = Sha256::new();
    hash.update(draft.id.as_bytes());
    hash.update([0]);
    match draft.owner()? {
        DiscussionOwner::Specification { specification_id } => {
            hash.update(specification_id.as_bytes())
        }
        DiscussionOwner::Project { project_id } => {
            hash.update(b"project\0");
            hash.update(project_id.as_bytes());
        }
    }
    hash.update([0]);
    hash.update(draft.scope.as_str().as_bytes());
    hash.update([0]);
    hash.update(draft.revision.to_be_bytes());
    Ok(DraftDeletionPreview {
        draft_id: draft.id.clone(),
        specification_id: draft.specification_id.clone(),
        project_id: draft.project_id.clone(),
        title: draft.title.clone(),
        scope: draft.scope,
        revision: draft.revision,
        revision_token: hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    })
}

fn require_token(actual: &str, expected: &str) -> Result<(), WorkbenchError> {
    if actual != expected {
        return Err(conflict(
            "The deletion scope changed. Review a fresh preview before deleting.",
        ));
    }
    Ok(())
}

fn discussion_preview(
    store: &Store,
    id: &str,
) -> Result<DiscussionDeletionPreview, WorkbenchError> {
    let conversation = required_conversation(&store.connection, id)?;
    if !conversation.may_delete {
        return Err(conflict(
            "Only the host can delete a discussion of a shared specification.",
        ));
    }
    crate::review::creation::require_no_preparing(&store.connection, id)?;
    let active: bool = store.connection.query_row("SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE conversation_id=?1) OR EXISTS(SELECT 1 FROM agent_runs WHERE conversation_id=?1 AND json_extract(snapshot,'$.status') IN ('Preparing','Running','WaitingForAnswers','Applying'))", [id], |r| r.get(0))?;
    if active {
        return Err(conflict(
            "Stop this discussion's active agent run before deleting it.",
        ));
    }
    // Source reservations belong to a specification; a project discussion has no source.
    if let Some(specification_id) = &conversation.specification_id {
        crate::review::require_no_reservation(&store.connection, specification_id)?;
    }
    let count = |sql: &str| -> Result<i64, WorkbenchError> {
        Ok(store.connection.query_row(sql, [id], |r| r.get(0))?)
    };
    let mut hash = Sha256::new();
    for sql in [
        "SELECT json_array(id,specification_id,project_id,title,scope,message_version,resolution_version,resolved) FROM conversations WHERE id=?1",
        "SELECT json_array(id,revision) FROM drafts WHERE conversation_id=?1 ORDER BY id",
        "SELECT json_array(id,snapshot) FROM agent_runs WHERE conversation_id=?1 ORDER BY ordinal",
        "SELECT json_array(a.run_id,a.digest) FROM agent_admissions a WHERE EXISTS (SELECT 1 FROM json_each(a.input, '$.review_comments.discussions') d WHERE json_extract(d.value, '$.conversation_id')=?1) ORDER BY a.run_id",
        "SELECT json_array(id,evidence,status) FROM proposals WHERE conversation_id=?1 ORDER BY ordinal",
        "SELECT json_array(id,evidence,status,specification_id,decided_at) FROM creation_proposals WHERE conversation_id=?1 ORDER BY ordinal",
        "SELECT json_array(o.id,o.state,o.manifest,o.specification_id) FROM creation_operations o JOIN creation_proposals p ON p.id=o.creation_proposal_id WHERE p.conversation_id=?1 ORDER BY o.id",
        "SELECT json_array(o.id,o.journal) FROM source_operations o JOIN proposals p ON p.id=o.proposal_id WHERE p.conversation_id=?1 ORDER BY o.id",
        "SELECT json_array(q.run_id,q.request_id,q.revision) FROM agent_question_drafts q JOIN agent_runs r ON r.id=q.run_id WHERE r.conversation_id=?1 ORDER BY q.run_id,q.request_id",
        "SELECT json_array(request_id,version) FROM discussion_reattachments WHERE conversation_id=?1 ORDER BY version",
        "SELECT json_array(conversation_id) FROM side_chats WHERE parent_conversation_id=?1 ORDER BY conversation_id",
    ] {
        hash_rows(&store.connection, &mut hash, sql, id)?;
    }
    Ok(DiscussionDeletionPreview {
        conversation_id: conversation.id,
        specification_id: conversation.specification_id,
        project_id: conversation.project_id,
        title: conversation.title,
        scope: conversation.scope,
        message_count: count("SELECT COUNT(*) FROM messages WHERE conversation_id=?1")?,
        draft_count: count("SELECT COUNT(*) FROM drafts WHERE conversation_id=?1")?,
        retained_run_count: count(
            "SELECT COUNT(*) FROM agent_runs r WHERE r.conversation_id=?1 OR EXISTS (SELECT 1 FROM agent_admissions a, json_each(a.input, '$.review_comments.discussions') d WHERE a.run_id=r.id AND json_extract(d.value, '$.conversation_id')=?1)",
        )?,
        retained_proposal_count: count(
            "SELECT (SELECT COUNT(*) FROM proposals WHERE conversation_id=?1)+(SELECT COUNT(*) FROM creation_proposals WHERE conversation_id=?1)",
        )?,
        retained_source_operation_count: count(
            "SELECT (SELECT COUNT(*) FROM source_operations o JOIN proposals p ON p.id=o.proposal_id WHERE p.conversation_id=?1)+(SELECT COUNT(*) FROM creation_operations o JOIN creation_proposals p ON p.id=o.creation_proposal_id WHERE p.conversation_id=?1)",
        )?,
        side_chats_kept: super::side_chats::kept(&store.connection, id)?,
        revision_token: hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    })
}

fn draft_preview(
    connection: &Connection,
    id: &str,
) -> Result<DraftDeletionPreview, WorkbenchError> {
    let draft = required_draft(connection, id)?;
    if draft.conversation_id.is_some() {
        return Err(conflict(
            "This draft belongs to a posted discussion. Preview deleting the discussion instead.",
        ));
    }
    let mut hash = Sha256::new();
    hash_rows(
        connection,
        &mut hash,
        "SELECT json_array(id,specification_id,project_id,scope,revision) FROM drafts WHERE id=?1",
        id,
    )?;
    Ok(DraftDeletionPreview {
        draft_id: draft.id,
        specification_id: draft.specification_id,
        project_id: draft.project_id,
        title: draft.title,
        scope: draft.scope,
        revision: draft.revision,
        revision_token: hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    })
}

/// Streams retained row identities into a domain-separated token without loading an entire run history.
fn hash_rows(
    connection: &Connection,
    hash: &mut Sha256,
    sql: &str,
    id: &str,
) -> Result<(), WorkbenchError> {
    hash.update(sql.as_bytes());
    let mut query = connection.prepare(sql)?;
    let mut rows = query.query([id])?;
    while let Some(row) = rows.next()? {
        let value: String = row.get(0)?;
        hash.update(value.as_bytes());
        hash.update([0]);
    }
    Ok(())
}

#[cfg(test)]
#[path = "deletion_tests.rs"]
mod tests;
