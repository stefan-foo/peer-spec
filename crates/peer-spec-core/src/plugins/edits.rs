//! Viewer edits: an extension viewer changes the document it shows as the person's own change,
//! computed by its extension's program, with no agent turn (`peer-spec/edit` and
//! `peer-spec/undo-edit`, `sdk/plugins/README.md`).
//!
//! - **Edit.** [`Workbench::edit_from_viewer`] runs the program's request `method` with the
//!   viewer's params and the document, exactly as a viewer request does (same limits and
//!   sandbox), when the read document says its viewer may edit it (`PluginViewer::edits`: the
//!   manifest opts in and the own-change rules admit the document), and reads its result as an
//!   [`EditAnswer`]. A changed answer's `source` is written
//!   through `own_changes::write_own_change` at the revision the viewer showed, so it is in local
//!   history at once and can be undone; nothing is written for an unchanged one. Own changes are
//!   not validated (the extension's review gate applies to agent proposals only).
//! - **Undo.** [`Workbench::undo_edit_from_viewer`] undoes a local history entry of the same
//!   document through [`Workbench::undo_own_change`]. The entry names its document, so no record
//!   of which viewer made it is kept: a viewer can undo the person's own changes of the document
//!   it shows and nothing else.
//!
//! Dependency direction: uses the parent's viewer program request and `own_changes` (admission
//! rules, writing and undo).
use crate::local_history;
use crate::own_changes::{self, OwnChangeKind, OwnChangeReceipt, OwnChangeRecord};
use crate::{Cancellation, OwnChangeRefusal, Workbench, WorkbenchError};
use serde::{Deserialize, Serialize};

/// What a program answers an edit: the document's whole new text, whether it differs from the
/// text it was sent, and an optional summary for local history. Nothing else is accepted.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EditAnswer {
    source: String,
    changed: bool,
    #[serde(default)]
    summary: Option<String>,
}

/// What a viewer's edit did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ViewerEditReceipt {
    /// The program changed the document and the change was written.
    pub changed: bool,
    /// The local history entry of the written change, for `undo_edit_from_viewer`; `None` when
    /// nothing changed.
    pub change: Option<i64>,
    /// The entry's summary when the document changed; otherwise the program's summary, if any.
    pub summary: Option<String>,
}

impl Workbench {
    /// Changes document `path` of `specification_id` as the person's own change computed by the
    /// program of extension `plugin_id` (see the module documentation): sends `method` with
    /// `params` and the document's saved text at `revision`, and writes the answer's `source`
    /// when it says `changed`. The summary is the program's (cut to 200 characters) or
    /// "Changed in ‹extension›". Publishes `DocumentChanged` like every own change. Call it on
    /// the external lane.
    ///
    /// Errors: those of [`Self::plugin_request`] before the program runs, except that a revision
    /// other than `revision` is [`WorkbenchError::OwnChangeRefused`] `DocumentChanged`;
    /// [`WorkbenchError::Conflict`] before the program runs when the read document's viewer may
    /// not edit it (its manifest does not opt in, or the own-change rules refuse the document);
    /// [`WorkbenchError::InvalidInput`] for an answer that is not `{source, changed, summary?}`;
    /// those of `own_changes::write_own_change` (among them the own-change refusals when the
    /// rules changed while the program ran, `DocumentChanged` when the file did, and
    /// `InvalidInput` for a `source` equal to the current text).
    pub fn edit_from_viewer(
        &self,
        specification_id: &str,
        plugin_id: &str,
        path: &str,
        revision: &str,
        method: &str,
        params: &serde_json::Value,
        cancellation: &Cancellation,
    ) -> Result<ViewerEditReceipt, WorkbenchError> {
        super::require_request(method, params)?;
        let (document, program) =
            self.viewer_program(specification_id, plugin_id, path, cancellation)?;
        if document.viewer.as_ref().is_none_or(|viewer| !viewer.edits) {
            return Err(WorkbenchError::Conflict(format!(
                "The viewer of {} can’t change {path} now.",
                program.name
            )));
        }
        if document.revision != revision {
            return Err(own_changes::refused(
                OwnChangeRefusal::DocumentChanged,
                path,
            ));
        }
        let result = super::ask_viewer_program(
            &self.core,
            &program,
            method,
            params,
            path,
            &document.source,
            cancellation,
        )?;
        let answer: EditAnswer = serde_json::from_value(result).map_err(|_| {
            WorkbenchError::InvalidInput(format!(
                "{} answered the edit wrongly: it answers `source` (text), `changed` (true or false) and optionally `summary` (text).",
                program.name
            ))
        })?;
        if !answer.changed {
            return Ok(ViewerEditReceipt {
                changed: false,
                change: None,
                summary: answer.summary,
            });
        }
        let summary = local_history::bounded_summary(
            answer
                .summary
                .as_deref()
                .map(str::trim)
                .filter(|summary| !summary.is_empty())
                .unwrap_or(&format!("Changed in {}", program.name)),
        );
        let receipt = own_changes::write_own_change(
            &self.core,
            specification_id,
            path,
            revision,
            answer.source.as_bytes(),
            OwnChangeRecord {
                kind: OwnChangeKind::OwnChange,
                summary: summary.clone(),
                undoes: None,
            },
        )?;
        Ok(ViewerEditReceipt {
            changed: true,
            change: Some(receipt.entry_id),
            summary: Some(summary),
        })
    }

    /// Undoes the person's own change `change` of document `path` of `specification_id`, made by
    /// the viewer that shows it (see the module documentation), with
    /// [`Self::undo_own_change`].
    ///
    /// Errors: [`WorkbenchError::OwnChangeRefused`] `NoLongerInHistory` when the entry is gone;
    /// [`WorkbenchError::InvalidInput`] when it is a change of another document; those of
    /// [`Self::undo_own_change`]. A change can only be undone from a viewer currently
    /// allowed to edit that document.
    pub fn undo_edit_from_viewer(
        &self,
        specification_id: &str,
        path: &str,
        change: i64,
    ) -> Result<OwnChangeReceipt, WorkbenchError> {
        let entry = local_history::entry(&*self.core.reads()?, change)?
            .ok_or_else(|| own_changes::refused(OwnChangeRefusal::NoLongerInHistory, path))?;
        if entry.specification_id != specification_id || entry.relative_path != path {
            return Err(WorkbenchError::InvalidInput(format!(
                "This change was not made in {path}."
            )));
        }
        let document = self.read_document(specification_id, path)?;
        if document.viewer.as_ref().is_none_or(|viewer| !viewer.edits) {
            return Err(WorkbenchError::Conflict(format!(
                "This viewer can’t change {path} now."
            )));
        }
        self.undo_own_change(change)
    }
}

#[cfg(test)]
#[path = "edits_tests.rs"]
mod tests;
