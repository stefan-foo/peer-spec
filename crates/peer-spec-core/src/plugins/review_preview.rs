//! Extension previews on the review page (SPEC-035 T14): the viewer of an extension draws one
//! side, before or after, of a changed file, and its program answers the viewer's requests from
//! that side.
//!
//! The text of a side is the proposal's retained object, read here by digest; the interface never
//! sends it back. A review preview is read-only by construction: it has no document to save, the
//! program gets the text and an empty folder as for any request (`super::program`), and only the
//! methods the viewer's `preview_methods` name are answered. Anything else is refused with
//! [`WorkbenchError::InvalidInput`], which the viewer receives as the error of its request.
//!
//! Dependency direction: reads `review` (a proposal's entries and retained objects) and the
//! extension claims; runs programs through `super::program`; writes nothing.
use super::program;
use crate::review::{Entry, EntryKind, read_object};
use crate::{Cancellation, PluginViewer, Workbench, WorkbenchError};
use serde::{Deserialize, Serialize};

/// Which version of a changed file a preview shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum ReviewSide {
    /// The file as it was before the change; absent for an added file.
    Before,
    /// The file as the change leaves it; absent for a deleted file.
    After,
}

impl ReviewSide {
    fn digest(self, entry: &Entry) -> Option<&str> {
        match self {
            Self::Before => entry.before_digest.as_deref(),
            Self::After => entry.after_digest.as_deref(),
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Before => "before",
            Self::After => "after",
        }
    }
}

/// The files of one proposal that an extension's viewer can draw on the review page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ReviewViewers {
    /// The proposal's specification.
    pub specification_id: String,
    /// The proposal's files whose names an active extension's viewer claims and that the review
    /// page can draw with it, in the proposal's order; empty when there are none.
    pub files: Vec<ReviewViewerFile>,
}

/// One changed file and the viewer that draws its sides.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ReviewViewerFile {
    /// Specification-relative.
    pub relative_path: String,
    /// Which sides exist: an `Added` file has no before side and a `Deleted` one no after side.
    pub kind: EntryKind,
    pub viewer: PluginViewer,
}

impl Workbench {
    /// The files proposal `proposal_id` (any status) changes that an active extension's viewer
    /// can draw: a viewer that makes no requests, or one that names `preview_methods`. Reads the
    /// proposal's record and the extension claims; no object. A proposal that is not retained is
    /// [`WorkbenchError::Unavailable`].
    pub fn review_viewers(&self, proposal_id: &str) -> Result<ReviewViewers, WorkbenchError> {
        let (specification_id, entries) = self.proposal_entries(proposal_id)?;
        let claims = self.core.plugin_claims()?;
        let files = entries
            .into_iter()
            .filter_map(|entry| {
                let (viewer, _) = claims.previewer(&entry.relative_path)?;
                Some(ReviewViewerFile {
                    viewer: viewer.clone(),
                    relative_path: entry.relative_path,
                    kind: entry.kind,
                })
            })
            .collect();
        Ok(ReviewViewers {
            specification_id,
            files,
        })
    }

    /// Asks the program of extension `plugin_id`, for its viewer of the `side` of `path` in
    /// proposal `proposal_id`, to answer `method` with `params`. The core reads the side's
    /// retained object and sends its text with the request; runs the program once, bounded by its
    /// limits and `cancellation`. Call it on the external lane.
    ///
    /// Errors: [`WorkbenchError::InvalidInput`] for a method outside
    /// `^[a-z][a-z0-9_.-]{0,63}$`, a viewer that makes no requests, a method the viewer's
    /// `preview_methods` do not name, and the error the program answered;
    /// [`WorkbenchError::Limit`] for `params` over 1 MiB of JSON;
    /// [`WorkbenchError::NotFound`] when the proposal does not change `path` or has no such side
    /// of it; [`WorkbenchError::Conflict`] when extension `plugin_id` no longer draws `path`;
    /// [`WorkbenchError::InvalidEncoding`] when the side is not UTF-8 text;
    /// [`WorkbenchError::Unavailable`] when the proposal is not retained or the program did not
    /// answer; [`WorkbenchError::RecoveryRequired`] when the retained object fails verification.
    #[allow(clippy::too_many_arguments)]
    pub fn plugin_review_request(
        &self,
        proposal_id: &str,
        plugin_id: &str,
        path: &str,
        side: ReviewSide,
        method: &str,
        params: &serde_json::Value,
        cancellation: &Cancellation,
    ) -> Result<serde_json::Value, WorkbenchError> {
        super::require_request(method, params)?;
        let (_, entries) = self.proposal_entries(proposal_id)?;
        let digest = entries
            .iter()
            .find(|entry| entry.relative_path == path)
            .and_then(|entry| side.digest(entry))
            .ok_or_else(|| {
                WorkbenchError::NotFound(format!(
                    "{path} has no {} version in this change.",
                    side.word()
                ))
            })?;
        let claims = self.core.plugin_claims()?;
        let (viewer, preview_methods) = claims
            .previewer(path)
            .filter(|(viewer, _)| viewer.plugin_id == plugin_id)
            .ok_or_else(|| {
                WorkbenchError::Conflict(format!(
                    "{path} is no longer shown by the extension {plugin_id}."
                ))
            })?;
        if !viewer.requests {
            return Err(WorkbenchError::InvalidInput(format!(
                "The viewer of {} does not make requests.",
                viewer.plugin_name
            )));
        }
        if !preview_methods.iter().any(|known| known == method) {
            return Err(WorkbenchError::InvalidInput(format!(
                "The preview of {} cannot ask `{method}`.",
                viewer.plugin_name
            )));
        }
        let program = claims.program(plugin_id).ok_or_else(|| {
            WorkbenchError::Conflict(format!(
                "{path} is no longer shown by the extension {plugin_id}."
            ))
        })?;
        let source = String::from_utf8(read_object(self.core.directory(), digest)?).map_err(
            |_| WorkbenchError::InvalidEncoding(format!("{path} is not UTF-8 text.")),
        )?;
        match program::request(
            self.core.directory(),
            program,
            method,
            params,
            Some(program::RequestDocument {
                path,
                source: &source,
            }),
            cancellation,
        )? {
            program::Answer::Result(result) => Ok(result),
            program::Answer::Error(message) => Err(WorkbenchError::InvalidInput(message)),
        }
    }
}

#[cfg(test)]
#[path = "review_preview_tests.rs"]
mod tests;
