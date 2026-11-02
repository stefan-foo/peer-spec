//! Explicit thread reattachment appends attributed evidence without rewriting its original anchor.
use super::{CurrentAnchorSource, DiscussionAnchor, attach_discussion, retained_source};
use crate::{
    Cancellation, DesignPlaceTarget, Workbench, WorkbenchError,
    anchors::{AnchorKind, ElementPlace, SourceAnchor, StandIn, Utf16Range},
    conversations::{
        DiscussionCursor, DiscussionFilter, DiscussionScope, DiscussionSort, DiscussionSummary,
        required_conversation, valid_id,
    },
    domain::WorkbenchFailure,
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

/// One posted inline discussion of a specification with its anchor, as
/// [`Workbench::discussion_anchors`] lists it.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SpecificationDiscussionAnchor {
    /// The discussion as a list row shows it (title, resolved, unread).
    pub summary: DiscussionSummary,
    pub anchor: InlineAnchorRead,
}

/// The anchor of one inline discussion, or why it could not be read; one unreadable anchor does
/// not hide the others of its specification.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum InlineAnchorRead {
    Read(DiscussionAnchor),
    Failed(WorkbenchFailure),
}

/// What the store keeps of an inline discussion's anchor: the original evidence, the latest
/// explicit attachment with its version, and the retained source that attachment was taken from.
struct StoredAttachment {
    specification_id: String,
    original: SourceAnchor,
    active: SourceAnchor,
    source: Vec<u8>,
    version: i64,
}

/// The stored anchor of `conversation_id`; `None` for a global discussion.
fn stored_attachment(
    store: &Store,
    conversation_id: &str,
) -> Result<Option<StoredAttachment>, WorkbenchError> {
    let conversation = required_conversation(&store.connection, conversation_id)?;
    if conversation.scope == DiscussionScope::Global {
        return Ok(None);
    }
    let original = original_anchor(&store.connection, &store.directory, conversation_id)?;
    let (active, version) = latest_reattachment(store, conversation_id)?
        .map(|event| (event.anchor, event.version))
        .unwrap_or((original.clone(), 1));
    let source = retained_source(&store.directory, active.original_revision())?;
    Ok(Some(StoredAttachment {
        specification_id: conversation.require_specification()?.to_owned(),
        original,
        active,
        source,
        version,
    }))
}

/// Immutable source evidence supplied when an inline discussion is reattached.
pub struct ReattachmentRequest<'a> {
    pub expected_anchor_version: i64,
    pub relative_path: &'a str,
    pub expected_revision: &'a str,
    pub selection: Utf16Range,
    pub kind: AnchorKind,
}

/// Immutable element evidence supplied when a design discussion is reattached by clicking an
/// element (REQ-182.3).
pub struct ElementReattachmentRequest<'a> {
    pub expected_anchor_version: i64,
    pub relative_path: &'a str,
    pub expected_revision: &'a str,
    /// The clicked element: its start-tag offset (`data-ps-at`), or its nearest source element's
    /// with the clicked element as a stand-in. Only an element target is accepted.
    pub target: DesignPlaceTarget,
}

/// What a reattachment selects: source in a Markdown document or an element of a design.
enum ReattachmentTarget {
    Source {
        selection: Utf16Range,
        kind: AnchorKind,
    },
    Element {
        offset: u64,
        stand_in: Option<StandIn>,
    },
}

/// One reattachment request, whatever it selects.
struct Reattachment<'a> {
    expected_anchor_version: i64,
    relative_path: &'a str,
    expected_revision: &'a str,
    target: ReattachmentTarget,
}

impl ReattachmentTarget {
    /// Whether a recorded reattachment `anchor` was captured from this selection in `source`, its
    /// retained revision.
    fn selected(&self, anchor: &SourceAnchor, source: &[u8]) -> Result<bool, WorkbenchError> {
        Ok(match self {
            Self::Source { selection, kind } => {
                let range = crate::anchors::utf16_range_to_utf8(source, *selection)
                    .map_err(crate::anchor_error)?;
                anchor.range() == range && anchor.kind() == *kind
            }
            Self::Element { offset, stand_in } => {
                anchor.range().start() == *offset
                    && anchor.element().is_some_and(|landmarks| {
                        landmarks.scope == crate::anchors::ElementScope::Element
                            && landmarks.stand_in == *stand_in
                    })
            }
        })
    }

    fn is_element(&self) -> bool {
        matches!(self, Self::Element { .. })
    }

    fn capture(
        &self,
        snapshot: &crate::anchors::SourceSnapshot,
    ) -> Result<SourceAnchor, WorkbenchError> {
        match self {
            Self::Source { selection, kind } => {
                SourceAnchor::capture_utf16(snapshot, *selection, *kind)
            }
            Self::Element { offset, stand_in } => SourceAnchor::capture_element(
                snapshot,
                ElementPlace::Element {
                    offset: *offset,
                    stand_in: stand_in.clone(),
                    point: None,
                },
            ),
        }
        .map_err(crate::anchor_error)
    }
}

impl Workbench {
    /// Loads immutable original evidence and resolves the latest explicit attachment.
    pub fn read_conversation_anchor(
        &self,
        conversation_id: &str,
        current_path: Option<&str>,
    ) -> Result<Option<DiscussionAnchor>, WorkbenchError> {
        let Some(stored) = stored_attachment(&self.writer()?.store, conversation_id)? else {
            return Ok(None);
        };
        self.locate_discussion(
            &stored.specification_id,
            stored.original,
            &stored.active,
            &stored.source,
            stored.version,
            current_path,
        )
        .map(Some)
    }

    /// Every posted inline discussion of `specification_id`, oldest first, with its original
    /// evidence and where its latest attachment is in current source (REQ-098.2): what a reader
    /// needs for its markers, in one read. Each current file is read once for all of its
    /// anchors. A discussion whose anchor cannot be read carries its failure and the others are
    /// still returned; an unknown specification is an error.
    pub fn discussion_anchors(
        &self,
        specification_id: &str,
    ) -> Result<Vec<SpecificationDiscussionAnchor>, WorkbenchError> {
        let mut summaries = Vec::new();
        let mut cursor: Option<DiscussionCursor> = None;
        loop {
            let page = self.discussion_summaries(
                specification_id,
                Some(DiscussionScope::Inline),
                DiscussionFilter::All,
                DiscussionSort::OldestCreated,
                cursor.as_ref(),
            )?;
            summaries.extend(page.items);
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        let mut sources: std::collections::HashMap<
            String,
            Result<CurrentAnchorSource, WorkbenchFailure>,
        > = std::collections::HashMap::new();
        let mut anchors = Vec::with_capacity(summaries.len());
        for summary in summaries {
            // The writer is taken per discussion so that a long list does not hold it throughout.
            let stored = stored_attachment(&self.writer()?.store, &summary.id).and_then(|stored| {
                stored.ok_or_else(|| {
                    WorkbenchError::RecoveryRequired("Inline anchor is missing.".into())
                })
            });
            let anchor = match stored.and_then(|stored| {
                crate::files::identity::RecordedIdentity::require_stable(
                    stored.active.original_file_identity(),
                )
                .map(|_| stored)
            }) {
                Err(error) => InlineAnchorRead::Failed(WorkbenchFailure::from(&error)),
                Ok(stored) => {
                    let current = sources
                        .entry(stored.active.relative_path().to_owned())
                        .or_insert_with(|| {
                            self.current_anchor_source(
                                specification_id,
                                stored.active.relative_path(),
                            )
                            .map_err(|error| WorkbenchFailure::from(&error))
                        });
                    match current {
                        Ok(current) => InlineAnchorRead::Read(attach_discussion(
                            stored.original,
                            &stored.active,
                            &stored.source,
                            stored.version,
                            current,
                        )),
                        Err(failure) => InlineAnchorRead::Failed(failure.clone()),
                    }
                }
            };
            anchors.push(SpecificationDiscussionAnchor { summary, anchor });
        }
        Ok(anchors)
    }

    /// Replays a request only for identical captured input; stale anchor versions conflict.
    pub fn reattach_discussion(
        &self,
        conversation_id: &str,
        request_id: &str,
        request: ReattachmentRequest<'_>,
    ) -> Result<DiscussionAnchor, WorkbenchError> {
        self.reattach(
            conversation_id,
            request_id,
            Reattachment {
                expected_anchor_version: request.expected_anchor_version,
                relative_path: request.relative_path,
                expected_revision: request.expected_revision,
                target: ReattachmentTarget::Source {
                    selection: request.selection,
                    kind: request.kind,
                },
            },
        )
    }

    /// Reattaches a design discussion to the clicked element (REQ-182.3), appending evidence as
    /// [`Self::reattach_discussion`] does; a discussion on Markdown source cannot take an
    /// element, nor a design discussion a source range.
    ///
    /// Errors: `InvalidInput` for a target that is not an element (a screen or an area), and
    /// those of [`Self::reattach_discussion`].
    pub fn reattach_discussion_to_element(
        &self,
        conversation_id: &str,
        request_id: &str,
        request: ElementReattachmentRequest<'_>,
    ) -> Result<DiscussionAnchor, WorkbenchError> {
        let DesignPlaceTarget::Element { offset, stand_in } = request.target else {
            return Err(WorkbenchError::InvalidInput(
                "A discussion is reattached to an element.".into(),
            ));
        };
        self.reattach(
            conversation_id,
            request_id,
            Reattachment {
                expected_anchor_version: request.expected_anchor_version,
                relative_path: request.relative_path,
                expected_revision: request.expected_revision,
                target: ReattachmentTarget::Element { offset, stand_in },
            },
        )
    }

    fn reattach(
        &self,
        conversation_id: &str,
        request_id: &str,
        request: Reattachment<'_>,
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
                if event.conversation_id != conversation_id
                    || event.version.checked_sub(1) != Some(request.expected_anchor_version)
                    || event.anchor.relative_path() != request.relative_path
                    || event.anchor.original_revision() != request.expected_revision
                    || !request.target.selected(&event.anchor, &bytes)?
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
            let original = original_anchor(
                &state.store.connection,
                &state.store.directory,
                conversation_id,
            )?;
            if (original.kind() == AnchorKind::Element) != request.target.is_element() {
                return Err(WorkbenchError::Conflict(
                    "A design discussion is reattached to an element, a document discussion to a passage."
                        .into(),
                ));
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
        let anchor = request.target.capture(&snapshot)?;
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

#[cfg(test)]
#[path = "reattachment_tests.rs"]
mod tests;
