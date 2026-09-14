//! Anchored composer evidence is captured by Files and retained independently of
//! current attachment. Native callers supply observed revision/range, never trusted bytes.
use crate::anchors::{AnchorKind, AnchorResolution, SourceAnchor, Utf16Range};
use crate::conversations::{Draft, required_draft, valid_id};
use crate::{Cancellation, Workbench, WorkbenchError, files};
use rusqlite::{OptionalExtension, params};
use std::io::Read;

pub(crate) const SCHEMA: &str = "
CREATE TABLE discussion_anchors (
    draft_id TEXT PRIMARY KEY REFERENCES drafts(id),
    source_revision TEXT NOT NULL,
    original_evidence TEXT NOT NULL
);
";

/// Original immutable evidence with an independently verified current attachment.
#[derive(Clone, Debug)]
pub struct DiscussionAnchor {
    pub original: SourceAnchor,
    pub current: DiscussionAttachment,
}

/// A current mapping or explicit source unavailability; the original anchor is retained in either case.
#[derive(Clone, Debug)]
pub enum DiscussionAttachment {
    Located(AnchorResolution),
    SourceUnavailable(String),
}

impl Workbench {
    /// Creates one durable anchored draft from the exact displayed saved source.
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
        valid_id(draft_id)?;
        {
            let state = self.state()?;
            let existing = state
                .store
                .connection
                .query_row(
                    "SELECT d.specification_id,a.original_evidence,a.source_revision
                 FROM drafts d LEFT JOIN discussion_anchors a ON a.draft_id=d.id WHERE d.id=?1",
                    [draft_id],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, Option<String>>(1)?,
                            r.get::<_, Option<String>>(2)?,
                        ))
                    },
                )
                .optional()?;
            if let Some((spec_id, evidence, revision)) = existing {
                let (Some(evidence), Some(revision)) = (evidence, revision) else {
                    return Err(WorkbenchError::Conflict(
                        "This draft is already an unanchored chat.".into(),
                    ));
                };
                let bytes = retained_source(&state.store, &revision)?;
                let anchor = SourceAnchor::decode(&evidence, &bytes)?;
                let range = crate::anchors::utf16_range_to_utf8(&bytes, selection)
                    .map_err(crate::anchor_error)?;
                if spec_id != specification_id
                    || anchor.relative_path() != relative_path
                    || anchor.original_revision() != expected_revision
                    || anchor.range() != range
                {
                    return Err(WorkbenchError::Conflict(
                        "This discussion identity has different original evidence.".into(),
                    ));
                }
                return required_draft(&state.store.connection, draft_id);
            }
        }
        let snapshot = self.source_snapshot_with_cancellation(
            specification_id,
            relative_path,
            &Cancellation::new(),
        )?;
        snapshot
            .require_revision(expected_revision)
            .map_err(crate::anchor_error)?;
        let anchor = SourceAnchor::capture_utf16(&snapshot, selection, AnchorKind::Passage)
            .map_err(crate::anchor_error)?;
        let encoded = anchor.encode()?;
        let state = self.state()?;
        state
            .store
            .install_object(expected_revision, snapshot.source())?;
        let transaction = state.store.connection.unchecked_transaction()?;
        transaction.execute(
            "INSERT INTO drafts(id,specification_id,revision) VALUES(?1,?2,1)",
            params![draft_id, specification_id],
        )?;
        transaction.execute(
            "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,1,?2,'')",
            params![draft_id, "Source discussion"],
        )?;
        transaction.execute("INSERT INTO discussion_anchors(draft_id,source_revision,original_evidence) VALUES(?1,?2,?3)", params![draft_id,expected_revision,encoded])?;
        let draft = required_draft(&transaction, draft_id)?;
        transaction.commit()?;
        Ok(draft)
    }

    /// Retrieves a draft's original saved evidence. Missing/replaced source never
    /// discards it. A supplied current locator is inspected only inside its own spec.
    pub fn read_discussion_anchor(
        &self,
        draft_id: &str,
        current_path: Option<&str>,
    ) -> Result<Option<DiscussionAnchor>, WorkbenchError> {
        let (specification_id, anchor) = {
            let state = self.state()?;
            let draft = required_draft(&state.store.connection, draft_id)?;
            let evidence = state.store.connection.query_row(
                "SELECT source_revision,original_evidence FROM discussion_anchors WHERE draft_id=?1", [draft_id],
                |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)),
            ).optional()?;
            let Some((revision, evidence)) = evidence else {
                return Ok(None);
            };
            let bytes = retained_source(&state.store, &revision)?;
            (
                draft.specification_id,
                SourceAnchor::decode(&evidence, &bytes)?,
            )
        };
        let path = current_path.unwrap_or(anchor.relative_path());
        match self.resolve_source_anchor(&specification_id, path, &anchor) {
            Ok(current) => Ok(Some(DiscussionAnchor {
                original: anchor,
                current: DiscussionAttachment::Located(current),
            })),
            Err(
                WorkbenchError::Unavailable(message)
                | WorkbenchError::Io(message)
                | WorkbenchError::InvalidEncoding(message),
            ) => Ok(Some(DiscussionAnchor {
                original: anchor,
                current: DiscussionAttachment::SourceUnavailable(message),
            })),
            Err(error) => Err(error),
        }
    }
}

pub(crate) fn retained_source(
    store: &crate::storage::Store,
    revision: &str,
) -> Result<Vec<u8>, WorkbenchError> {
    if revision.len() != 64 || !revision.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(WorkbenchError::RecoveryRequired(
            "Invalid retained discussion source digest.".into(),
        ));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(store.directory.join("objects").join(revision))?
        .take(files::TEXT_LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > files::TEXT_LIMIT || files::digest(&bytes) != revision {
        return Err(WorkbenchError::RecoveryRequired(
            "Retained discussion source failed verification.".into(),
        ));
    }
    Ok(bytes)
}
