//! Anchored composer evidence is captured by Files and retained independently of
//! current attachment. Native callers supply observed revision/range, never trusted bytes.
use crate::anchors::{AnchorKind, AnchorResolution, SourceAnchor, Utf16Range};
use crate::conversations::{
    DiscussionVisibility, Draft, TransientDraft, TransientInlineAnchor, required_draft,
    start_transient_discussion, valid_id,
};
use crate::{Cancellation, Workbench, WorkbenchError, files};
use rusqlite::OptionalExtension;
use std::sync::Arc;
mod reattachment;
pub(crate) use reattachment::original_anchor;
pub use reattachment::{
    DiscussionReattachment, ElementReattachmentRequest, InlineAnchorRead, ReattachmentRequest,
    SpecificationDiscussionAnchor,
};

pub(crate) const SCHEMA: &str = "
CREATE TABLE discussion_anchors (
    draft_id TEXT PRIMARY KEY REFERENCES drafts(id),
    source_revision TEXT NOT NULL,
    original_evidence TEXT NOT NULL,
    -- SourceAnchor::evidence_digest in the encoding of crate::digest; the baseline has only 2.
    evidence_digest TEXT NOT NULL,
    digest_version INTEGER NOT NULL CHECK(digest_version=2)
);
CREATE TABLE conversation_anchors (
    conversation_id TEXT PRIMARY KEY REFERENCES conversations(id),
    draft_id TEXT NOT NULL REFERENCES discussion_anchors(draft_id)
);
CREATE TABLE discussion_reattachments (
    request_id TEXT NOT NULL UNIQUE,
    conversation_id TEXT NOT NULL REFERENCES conversation_anchors(conversation_id),
    version INTEGER NOT NULL CHECK(version>1),
    source_revision TEXT NOT NULL,
    evidence TEXT NOT NULL,
    evidence_digest TEXT NOT NULL,
    digest_version INTEGER NOT NULL CHECK(digest_version=2),
    actor TEXT NOT NULL,
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY(conversation_id,version)
);
";

/// Original immutable evidence with an independently verified current attachment.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DiscussionAnchor {
    pub original: SourceAnchor,
    pub attachment_version: i64,
    pub current: DiscussionAttachment,
}

/// A current mapping or explicit source unavailability; the original anchor is retained in either case.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DiscussionAttachment {
    Located(AnchorResolution),
    SourceUnavailable(String),
}

impl Workbench {
    /// Opens one anchored composer from the exact displayed saved source.
    /// Replaying its UUID retrieves the existing input and evidence even if source
    /// has since changed. An unanchored chat cannot acquire an anchor implicitly.
    pub fn start_discussion_draft(
        &self,
        specification_id: &str,
        draft_id: &str,
        relative_path: &str,
        expected_revision: &str,
        selection: Utf16Range,
    ) -> Result<Draft, WorkbenchError> {
        self.start_inline_discussion_draft(
            specification_id,
            draft_id,
            relative_path,
            expected_revision,
            selection,
            AnchorKind::Passage,
            None,
        )
    }

    /// Prepares an anchored draft for an immediate viewer submission without replacing a composer.
    pub(crate) fn prepare_inline_draft(
        &self,
        specification_id: &str,
        draft_id: &str,
        relative_path: &str,
        expected_revision: &str,
        selection: Utf16Range,
        kind: AnchorKind,
    ) -> Result<Draft, WorkbenchError> {
        self.start_selected_draft(
            specification_id,
            draft_id,
            relative_path,
            expected_revision,
            &Selected::Source {
                selection,
                kind,
                diagram_place: None,
            },
            DraftPurpose::Submission,
        )
    }

    /// Captures a passage or an exact complete fenced Mermaid source span; on a diagram,
    /// `diagram_place` narrows the anchor to the point or box the person pointed at (SPEC-034
    /// D8). Errors: a place on a passage, or one outside the diagram (`InvalidInput`).
    pub fn start_inline_discussion_draft(
        &self,
        specification_id: &str,
        draft_id: &str,
        relative_path: &str,
        expected_revision: &str,
        selection: Utf16Range,
        kind: AnchorKind,
        diagram_place: Option<crate::anchors::DiagramPlace>,
    ) -> Result<Draft, WorkbenchError> {
        self.start_selected_draft(
            specification_id,
            draft_id,
            relative_path,
            expected_revision,
            &Selected::Source {
                selection,
                kind,
                diagram_place,
            },
            DraftPurpose::Composer,
        )
    }

    /// Opens the selection dialog's composer on a design (SPEC-024 design §24): an inline
    /// discussion draft anchored on the element, screen or area `target` of `relative_path` at
    /// the displayed `expected_revision`, captured by the core like a passage. Its anchor
    /// becomes place 1's when the design request is sent. Replaying `draft_id` with the same
    /// input returns the same composer.
    pub fn start_design_discussion_draft(
        &self,
        specification_id: &str,
        draft_id: &str,
        relative_path: &str,
        expected_revision: &str,
        target: &crate::design::requests::DesignPlaceTarget,
    ) -> Result<Draft, WorkbenchError> {
        if !matches!(files::kind(relative_path), crate::DocumentKind::Design) {
            return Err(WorkbenchError::InvalidInput(
                "Only an HTML design has elements to discuss.".into(),
            ));
        }
        self.start_selected_draft(
            specification_id,
            draft_id,
            relative_path,
            expected_revision,
            &Selected::Design(target),
            DraftPurpose::Composer,
        )
    }

    /// The viewer-specific entry preserves selection authority here and context ownership in
    /// `plugins::ask_context`; normal inline draft creation keeps its existing behavior.
    pub(crate) fn start_viewer_inline_draft(
        &self,
        request: &crate::plugins::ViewerDraftRequest,
    ) -> Result<Draft, WorkbenchError> {
        self.start_selected_draft(
            &request.specification_id,
            &request.draft_id,
            &request.relative_path,
            &request.expected_revision,
            &Selected::Source {
                selection: Utf16Range::new(
                    request.selection.start_utf16,
                    request.selection.end_utf16,
                ),
                kind: AnchorKind::from(request.selection.kind),
                diagram_place: None,
            },
            DraftPurpose::ViewerComposer(request),
        )
    }

    fn start_selected_draft(
        &self,
        specification_id: &str,
        draft_id: &str,
        relative_path: &str,
        expected_revision: &str,
        selected: &Selected<'_>,
        purpose: DraftPurpose<'_>,
    ) -> Result<Draft, WorkbenchError> {
        let viewer = match purpose {
            DraftPurpose::ViewerComposer(request) => Some(request),
            DraftPurpose::Composer | DraftPurpose::Submission => None,
        };
        let owner_only = viewer.is_some_and(|request| request.owner_only);
        let reviewed_body = viewer.and_then(|request| request.reviewed_body.as_deref());
        valid_id(draft_id)?;
        {
            let state = self.writer()?;
            crate::conversations::deletion::require_draft_identity(
                &state.store.connection,
                draft_id,
            )?;
            let existing = state
                .store
                .connection
                .query_row(
                    "SELECT d.specification_id,a.original_evidence,a.source_revision,a.evidence_digest
                 FROM drafts d LEFT JOIN discussion_anchors a ON a.draft_id=d.id WHERE d.id=?1",
                    [draft_id],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, Option<String>>(1)?,
                            r.get::<_, Option<String>>(2)?,
                            r.get::<_, Option<String>>(3)?,
                        ))
                    },
                )
                .optional()?;
            if let Some((spec_id, evidence, revision, digest)) = existing {
                let (Some(evidence), Some(revision), Some(digest)) = (evidence, revision, digest)
                else {
                    return Err(WorkbenchError::Conflict(
                        "This draft is already an unanchored chat.".into(),
                    ));
                };
                let bytes = retained_source(&state.store.directory, &revision)?;
                let anchor = SourceAnchor::decode(&evidence, &digest, &bytes)?;
                if spec_id != specification_id
                    || anchor.relative_path() != relative_path
                    || anchor.original_revision() != expected_revision
                    || !selected.matches(&anchor, &bytes)?
                {
                    return Err(WorkbenchError::Conflict(
                        "This discussion identity has different original evidence.".into(),
                    ));
                }
                if let Some(viewer) = viewer {
                    let expected = viewer.context_for_anchor(&anchor)?;
                    if crate::plugins::ask_context::original_draft_context(
                        &state.store.connection,
                        draft_id,
                    )? != expected
                    {
                        return Err(WorkbenchError::Conflict(
                            "This draft identity has different original viewer context.".into(),
                        ));
                    }
                }
                let draft = required_draft(&state.store.connection, draft_id)?;
                if owner_only && draft.visibility != DiscussionVisibility::OnlyMe {
                    return Err(WorkbenchError::Conflict(
                        "This draft is visible to everyone. Start a new private draft.".into(),
                    ));
                }
                if let Some(body) = reviewed_body {
                    // A retry returns later human edits but must name the initial approved text.
                    let matches_original: bool = state.store.connection.query_row(
                        "SELECT EXISTS(SELECT 1 FROM draft_versions
                         WHERE draft_id=?1 AND revision=1 AND body=?2)",
                        rusqlite::params![draft_id, body],
                        |row| row.get(0),
                    )?;
                    if !matches_original
                        || (!owner_only && draft.visibility != DiscussionVisibility::Everyone)
                    {
                        return Err(WorkbenchError::Conflict(
                            "The original reviewed message or its audience changed.".into(),
                        ));
                    }
                }
                return Ok(draft);
            }
            if let Some(existing) = state.transient_drafts.get(draft_id) {
                let Some(inline) = &existing.inline else {
                    return Err(WorkbenchError::Conflict(
                        "This draft is already an unanchored chat.".into(),
                    ));
                };
                if existing.draft.specification_id.as_deref() != Some(specification_id)
                    || inline.anchor.relative_path() != relative_path
                    || inline.anchor.original_revision() != expected_revision
                    || !selected.matches(&inline.anchor, &inline.source)?
                {
                    return Err(WorkbenchError::Conflict(
                        "This discussion identity has different original evidence.".into(),
                    ));
                }
                if viewer.is_some() {
                    return Err(WorkbenchError::Conflict(
                        "This draft identity was created without viewer context.".into(),
                    ));
                }
                return Ok(existing.draft.clone());
            }
        }
        if let Some(viewer) = viewer {
            viewer.require_current_viewer(self)?;
        }
        let snapshot = match selected {
            // A place may be on a shown result's after side (SPEC-024 REQ-229.3).
            Selected::Design(_) => self.design_snapshot_at(
                specification_id,
                relative_path,
                expected_revision,
                &Cancellation::new(),
            )?,
            Selected::Source { .. } => self.source_snapshot_with_cancellation(
                specification_id,
                relative_path,
                &Cancellation::new(),
            )?,
        };
        snapshot
            .require_revision(expected_revision)
            .map_err(crate::anchor_error)?;
        let anchor = selected.capture(&snapshot).map_err(crate::anchor_error)?;
        let viewer_context = match viewer {
            Some(request) => request.context_for_anchor(&anchor)?,
            None => None,
        };
        if viewer.is_some() {
            // The object is installed before the writer; draft, anchor and context publish together.
            self.core
                .objects()
                .install(expected_revision, snapshot.source())?;
        }
        let mut state = self.writer()?;
        crate::conversations::deletion::require_draft_identity(&state.store.connection, draft_id)?;
        let durable: bool = state.store.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM drafts WHERE id=?1)",
            [draft_id],
            |row| row.get(0),
        )?;
        if state.transient_drafts.contains_key(draft_id) || durable {
            if viewer.is_some() {
                drop(state);
                return self.start_selected_draft(
                    specification_id,
                    draft_id,
                    relative_path,
                    expected_revision,
                    selected,
                    purpose,
                );
            }
            return Err(WorkbenchError::Conflict(
                "This draft identity was created while source selection was captured.".into(),
            ));
        }
        let mut draft = Draft {
            composer_preferences: crate::conversations::ComposerPreferences::default(),
            scope: crate::conversations::DiscussionScope::Inline,
            visibility: if owner_only {
                DiscussionVisibility::OnlyMe
            } else {
                DiscussionVisibility::Everyone
            },
            id: draft_id.to_owned(),
            specification_id: Some(specification_id.to_owned()),
            project_id: None,
            conversation_id: None,
            revision: 1,
            title: String::new(),
            body: String::new(),
            attachments: Vec::new(),
            excerpt_replies: Vec::new(),
            viewer_contexts: Vec::new(),
            side_chat_parent: None,
        };
        draft.composer_preferences = self.new_draft_preferences(&state.store.connection, &draft)?;
        if viewer.is_some() {
            draft.composer_preferences.to = if viewer_context.is_some() {
                crate::conversations::ComposerRecipient::OwnAgent
            } else {
                if !self.can_start_group_draft(&state.store.connection, specification_id)? {
                    return Err(WorkbenchError::Conflict(
                        "You cannot post to this group now. Review the audience again.".into(),
                    ));
                }
                crate::conversations::ComposerRecipient::Chat
            };
        }
        // A composer left without text stays live; those on one revision share its bytes.
        let source = state
            .transient_drafts
            .values()
            .filter_map(|transient| transient.inline.as_ref())
            .find(|inline| inline.anchor.original_revision() == expected_revision)
            .map_or_else(
                || Arc::from(snapshot.source()),
                |inline| Arc::clone(&inline.source),
            );
        let transient = TransientDraft {
            draft,
            durable_revision: None,
            inline: Some(TransientInlineAnchor { anchor, source }),
        };
        if viewer.is_some() {
            return crate::conversations::publish_viewer_draft(
                &mut state,
                &transient,
                Some(expected_revision),
                viewer_context.as_ref(),
                reviewed_body,
            );
        }
        start_transient_discussion(
            &mut state,
            transient,
            matches!(purpose, DraftPurpose::Composer),
        )
    }

    /// Retrieves a draft's original saved evidence. Missing/replaced source never
    /// discards it. A supplied current locator is inspected only inside its own spec.
    pub fn read_discussion_anchor(
        &self,
        draft_id: &str,
        current_path: Option<&str>,
    ) -> Result<Option<DiscussionAnchor>, WorkbenchError> {
        let conversation_id = self.read_draft(draft_id)?.conversation_id;
        if let Some(conversation_id) = conversation_id {
            return self.read_conversation_anchor(&conversation_id, current_path);
        }
        let (specification_id, anchor, source) = {
            let state = self.writer()?;
            if let Some(transient) = state.transient_drafts.get(draft_id) {
                let Some(inline) = &transient.inline else {
                    return Ok(None);
                };
                (
                    transient.draft.require_specification()?.to_owned(),
                    inline.anchor.clone(),
                    inline.source.clone(),
                )
            } else {
                let draft = required_draft(&state.store.connection, draft_id)?;
                let evidence = state.store.connection.query_row(
                "SELECT source_revision,original_evidence,evidence_digest FROM discussion_anchors WHERE draft_id=?1", [draft_id],
                |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)),
            ).optional()?;
                let Some((revision, evidence, digest)) = evidence else {
                    if draft.scope == crate::conversations::DiscussionScope::Inline {
                        return Err(WorkbenchError::RecoveryRequired(
                            "Inline draft has no original evidence.".into(),
                        ));
                    }
                    return Ok(None);
                };
                let source = retained_source(&state.store.directory, &revision)?;
                (
                    draft.require_specification()?.to_owned(),
                    SourceAnchor::decode(&evidence, &digest, &source)?,
                    source.into(),
                )
            }
        };
        self.locate_discussion(
            &specification_id,
            anchor.clone(),
            &anchor,
            &source,
            1,
            current_path,
        )
        .map(Some)
    }

    pub(crate) fn locate_discussion(
        &self,
        specification_id: &str,
        original: SourceAnchor,
        active: &SourceAnchor,
        source: &[u8],
        attachment_version: i64,
        current_path: Option<&str>,
    ) -> Result<DiscussionAnchor, WorkbenchError> {
        let path = current_path.unwrap_or(active.relative_path());
        files::identity::RecordedIdentity::require_stable(active.original_file_identity())?;
        let current = self.current_anchor_source(specification_id, path)?;
        Ok(attach_discussion(
            original,
            active,
            source,
            attachment_version,
            &current,
        ))
    }

    /// Reads the current saved source of `path` that anchors are located in. A file that is
    /// missing, outside the inventory, unreadable or not valid text is
    /// [`CurrentAnchorSource::Unavailable`]; other failures are errors.
    pub(crate) fn current_anchor_source(
        &self,
        specification_id: &str,
        path: &str,
    ) -> Result<CurrentAnchorSource, WorkbenchError> {
        match self.source_snapshot_with_cancellation(specification_id, path, &Cancellation::new()) {
            Ok(snapshot) => Ok(CurrentAnchorSource::Readable(snapshot)),
            Err(
                WorkbenchError::Unavailable(message)
                | WorkbenchError::Io(message)
                | WorkbenchError::NotFound(message)
                | WorkbenchError::InvalidEncoding(message),
            ) => Ok(CurrentAnchorSource::Unavailable(message)),
            Err(error) => Err(error),
        }
    }
}

/// A visible new composer replaces an older one. A viewer submission only stages its message.
#[derive(Clone, Copy)]
enum DraftPurpose<'a> {
    Composer,
    ViewerComposer(&'a crate::plugins::ViewerDraftRequest),
    Submission,
}

/// What an inline draft is opened on: a source selection or a place on a design.
enum Selected<'a> {
    Source {
        selection: Utf16Range,
        kind: AnchorKind,
        diagram_place: Option<crate::anchors::DiagramPlace>,
    },
    Design(&'a crate::design::requests::DesignPlaceTarget),
}

impl Selected<'_> {
    /// Whether `anchor`, captured from its retained `source`, is this selection.
    fn matches(&self, anchor: &SourceAnchor, source: &[u8]) -> Result<bool, WorkbenchError> {
        Ok(match self {
            Self::Source {
                selection,
                kind,
                diagram_place,
            } => {
                let range = crate::anchors::utf16_range_to_utf8(source, *selection)
                    .map_err(crate::anchor_error)?;
                anchor.range() == range
                    && anchor.kind() == *kind
                    && anchor.diagram_place() == *diagram_place
            }
            Self::Design(target) => target.selects(anchor),
        })
    }

    fn capture(
        &self,
        snapshot: &crate::anchors::SourceSnapshot,
    ) -> Result<SourceAnchor, crate::anchors::AnchorError> {
        match self {
            Self::Source {
                selection,
                kind,
                diagram_place,
            } => SourceAnchor::capture_utf16(snapshot, *selection, *kind)
                .and_then(|anchor| anchor.on_diagram_place(*diagram_place)),
            Self::Design(target) => target.capture(snapshot),
        }
    }
}

/// The current saved source anchors are located in, or why it cannot be read now. One read
/// serves every anchor of the same file.
pub(crate) enum CurrentAnchorSource {
    Readable(crate::anchors::SourceSnapshot),
    Unavailable(String),
}

/// Locates `active`, taken from the retained `source`, in `current`. The caller has checked that
/// the anchor's recorded file identity is stable.
pub(crate) fn attach_discussion(
    original: SourceAnchor,
    active: &SourceAnchor,
    source: &[u8],
    attachment_version: i64,
    current: &CurrentAnchorSource,
) -> DiscussionAnchor {
    let current = match current {
        CurrentAnchorSource::Readable(snapshot) => {
            DiscussionAttachment::Located(active.resolve_current(snapshot, Some(source)))
        }
        CurrentAnchorSource::Unavailable(message) => {
            DiscussionAttachment::SourceUnavailable(message.clone())
        }
    };
    DiscussionAnchor {
        original,
        attachment_version,
        current,
    }
}

/// Reads a retained source object of the data directory `directory`; needs no lock.
pub(crate) fn retained_source(
    directory: &std::path::Path,
    revision: &str,
) -> Result<Vec<u8>, WorkbenchError> {
    if revision.len() != 64 || !revision.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(WorkbenchError::RecoveryRequired(
            "Invalid retained discussion source digest.".into(),
        ));
    }
    let bytes = crate::storage::read_object(directory, revision)?;
    if bytes.len() as u64 > files::TEXT_LIMIT || files::digest(&bytes) != revision {
        return Err(WorkbenchError::RecoveryRequired(
            "Retained discussion source failed verification.".into(),
        ));
    }
    Ok(bytes)
}

#[cfg(test)]
#[path = "discussions_tests.rs"]
mod tests;
