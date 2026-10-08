//! Explicit thread reattachment appends attributed evidence without rewriting its original anchor.
use super::{DiscussionAnchor, retained_source};
use crate::{
    Cancellation, Workbench, WorkbenchError,
    anchors::{AnchorKind, SourceAnchor, Utf16Range},
    conversations::{DiscussionScope, required_conversation, valid_id},
    storage::Store,
};
use rusqlite::{OptionalExtension, params};

/// Immutable user-selected replacement evidence, ordered by a thread-local optimistic version.
#[derive(Clone, Debug, serde::Serialize)]
pub struct DiscussionReattachment {
    pub request_id: String,
    pub conversation_id: String,
    pub version: i64,
    pub anchor: SourceAnchor,
    pub actor: String,
    pub recorded_at: String,
}

/// Immutable source evidence supplied when an inline discussion is reattached.
pub struct ReattachmentRequest<'a> {
    pub expected_anchor_version: i64,
    pub relative_path: &'a str,
    pub expected_revision: &'a str,
    pub selection: Utf16Range,
    pub kind: AnchorKind,
}

impl Workbench {
    /// Loads immutable original evidence and resolves the latest explicit attachment.
    pub fn read_conversation_anchor(
        &self,
        conversation_id: &str,
        current_path: Option<&str>,
    ) -> Result<Option<DiscussionAnchor>, WorkbenchError> {
        let (specification_id, original, active, source, version) = {
            let state = self.writer()?;
            let conversation = required_conversation(&state.store.connection, conversation_id)?;
            if conversation.scope == DiscussionScope::Global {
                return Ok(None);
            }
            let original = original_anchor(
                &state.store.connection,
                &state.store.directory,
                conversation_id,
            )?;
            let latest = latest_reattachment(&state.store, conversation_id)?;
            let (active, version) = latest
                .map(|event| (event.anchor, event.version))
                .unwrap_or((original.clone(), 1));
            let source = retained_source(&state.store.directory, active.original_revision())?;
            (
                conversation.require_specification()?.to_owned(),
                original,
                active,
                source,
                version,
            )
        };
        self.locate_discussion(
            &specification_id,
            original,
            &active,
            &source,
            version,
            current_path,
        )
        .map(Some)
    }

    /// Replays a request only for identical captured input; stale anchor versions conflict.
    pub fn reattach_discussion(
        &self,
        conversation_id: &str,
        request_id: &str,
        request: ReattachmentRequest<'_>,
    ) -> Result<DiscussionAnchor, WorkbenchError> {
        valid_id(request_id)?;
        let specification_id = {
            let state = self.writer()?;
            let conversation = required_conversation(&state.store.connection, conversation_id)?;
            if conversation.scope != DiscussionScope::Inline {
                return Err(WorkbenchError::Conflict(
                    "Global discussions have no source anchor.".into(),
                ));
            }
            if let Some(event) = read_event(&state.store, "WHERE request_id=?1", request_id)? {
                let bytes =
                    retained_source(&state.store.directory, event.anchor.original_revision())?;
                let range = crate::anchors::utf16_range_to_utf8(&bytes, request.selection)
                    .map_err(crate::anchor_error)?;
                if event.conversation_id != conversation_id
                    || event.version.checked_sub(1) != Some(request.expected_anchor_version)
                    || event.anchor.relative_path() != request.relative_path
                    || event.anchor.original_revision() != request.expected_revision
                    || event.anchor.range() != range
                    || event.anchor.kind() != request.kind
                {
                    return Err(WorkbenchError::Conflict(
                        "This reattachment request has different captured input.".into(),
                    ));
                }
                drop(state);
                return self
                    .read_conversation_anchor(conversation_id, None)?
                    .ok_or_else(|| {
                        WorkbenchError::RecoveryRequired("Inline anchor is missing.".into())
                    });
            }
            conversation.require_specification()?.to_owned()
        };
        let snapshot = self.source_snapshot_with_cancellation(
            &specification_id,
            request.relative_path,
            &Cancellation::new(),
        )?;
        snapshot
            .require_revision(request.expected_revision)
            .map_err(crate::anchor_error)?;
        let anchor = SourceAnchor::capture_utf16(&snapshot, request.selection, request.kind)
            .map_err(crate::anchor_error)?;
        // Retain the evidence object before the writer; an unused object expires in maintenance.
        self.core
            .objects()
            .install(request.expected_revision, snapshot.source())?;
        {
            let state = self.writer()?;
            // Source capture releases the state lock; reconcile a concurrent identical request.
            if let Some(event) = read_event(&state.store, "WHERE request_id=?1", request_id)? {
                if event.conversation_id != conversation_id
                    || event.version.checked_sub(1) != Some(request.expected_anchor_version)
                    || event.anchor != anchor
                {
                    return Err(WorkbenchError::Conflict(
                        "This reattachment request has different captured input.".into(),
                    ));
                }
                drop(state);
                return self
                    .read_conversation_anchor(conversation_id, None)?
                    .ok_or_else(|| {
                        WorkbenchError::RecoveryRequired("Inline anchor is missing.".into())
                    });
            }
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            required_conversation(&transaction, conversation_id)?;
            let current: i64 = transaction.query_row("SELECT COALESCE(MAX(version),1) FROM discussion_reattachments WHERE conversation_id=?1",[conversation_id],|r|r.get(0))?;
            if current != request.expected_anchor_version {
                return Err(WorkbenchError::Conflict(
                    "The discussion was reattached elsewhere. Review its latest attachment.".into(),
                ));
            }
            let version = current.checked_add(1).ok_or_else(|| {
                WorkbenchError::Limit("The attachment version is exhausted.".into())
            })?;
            transaction.execute("INSERT INTO discussion_reattachments(request_id,conversation_id,version,source_revision,evidence,evidence_digest,digest_version,actor) VALUES(?1,?2,?3,?4,?5,?6,2,'local-human')",params![request_id,conversation_id,version,request.expected_revision,anchor.encode()?,anchor.evidence_digest()])?;
            // The attachment lives beside the discussion row; advance the discussion's change
            // version so that its notice is not taken for an already published one.
            transaction.execute(
                "UPDATE conversations SET version=version+1 WHERE id=?1",
                [conversation_id],
            )?;
            transaction.commit()?;
            crate::conversations::publish_changed(&state, conversation_id)?;
        }
        self.read_conversation_anchor(conversation_id, None)?
            .ok_or_else(|| WorkbenchError::RecoveryRequired("Inline anchor is missing.".into()))
    }

    /// Pages at most fifty append-only reattachments, excluding the original version one.
    pub fn list_reattachments(
        &self,
        conversation_id: &str,
        after_version: i64,
    ) -> Result<Vec<DiscussionReattachment>, WorkbenchError> {
        let state = self.writer()?;
        required_conversation(&state.store.connection, conversation_id)?;
        let mut query = state.store.connection.prepare("SELECT request_id FROM discussion_reattachments WHERE conversation_id=?1 AND version>?2 ORDER BY version LIMIT 50")?;
        let ids = query
            .query_map(params![conversation_id, after_version], |r| {
                r.get::<_, String>(0)
            })?
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter()
            .map(|id| {
                read_event(&state.store, "WHERE request_id=?1", &id)?.ok_or_else(|| {
                    WorkbenchError::RecoveryRequired("Reattachment event is missing.".into())
                })
            })
            .collect()
    }
}

pub(crate) fn original_anchor(
    connection: &rusqlite::Connection,
    directory: &std::path::Path,
    conversation_id: &str,
) -> Result<SourceAnchor, WorkbenchError> {
    let (revision,evidence,digest): (String,String,String) = connection.query_row("SELECT a.source_revision,a.original_evidence,a.evidence_digest FROM conversation_anchors c JOIN discussion_anchors a ON a.draft_id=c.draft_id WHERE c.conversation_id=?1",[conversation_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(||WorkbenchError::RecoveryRequired("Inline conversation has no original evidence.".into()))?;
    SourceAnchor::decode(&evidence, &digest, &retained_source(directory, &revision)?)
}
fn latest_reattachment(
    store: &Store,
    conversation_id: &str,
) -> Result<Option<DiscussionReattachment>, WorkbenchError> {
    read_event(
        store,
        "WHERE conversation_id=?1 ORDER BY version DESC LIMIT 1",
        conversation_id,
    )
}
fn read_event(
    store: &Store,
    predicate: &str,
    id: &str,
) -> Result<Option<DiscussionReattachment>, WorkbenchError> {
    let row = store.connection.query_row(&format!("SELECT request_id,conversation_id,version,source_revision,evidence,actor,recorded_at,evidence_digest FROM discussion_reattachments {predicate}"),[id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,String>(5)?,r.get::<_,String>(6)?,r.get::<_,String>(7)?))).optional()?;
    row.map(
        |(request_id, conversation_id, version, revision, evidence, actor, recorded_at, digest)| {
            Ok(DiscussionReattachment {
                request_id,
                conversation_id,
                version,
                anchor: SourceAnchor::decode(
                    &evidence,
                    &digest,
                    &retained_source(&store.directory, &revision)?,
                )?,
                actor,
                recorded_at,
            })
        },
    )
    .transpose()
}
