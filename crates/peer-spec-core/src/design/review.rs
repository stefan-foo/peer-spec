//! Rendered review of a proposal that changes designs (SPEC-024 design §4, §5, REQ-186).
//!
//! [`Workbench::design_review_views`] lists the designs a proposal contains with the elements to
//! outline on each side. The interface shows the sides by registering design views with
//! [`DesignViewSource::ProposalBefore`] and [`DesignViewSource::ProposalAfter`]
//! ([`super::views`]), which serve the proposal's recorded bytes for the files it contains and the
//! files on disk for the rest.
//!
//! Dependency direction: reads `review` (a proposal's entries and retained objects) and
//! [`super::source_map`] (element places and [`changed_elements`]); writes nothing.
//!
//! [`DesignViewSource::ProposalBefore`]: super::views::DesignViewSource::ProposalBefore
//! [`DesignViewSource::ProposalAfter`]: super::views::DesignViewSource::ProposalAfter

use super::source_map::{ChangedElements, SourceMap, changed_elements};
use super::views::design_text;
use crate::review::{Entry, EntryKind, read_object};
use crate::{Cancellation, DocumentKind, Workbench, WorkbenchError, files};
use serde::Serialize;

/// The designs one proposal contains, for its change card's Rendered display (REQ-186).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignReviewViews {
    /// The proposal's specification, which the views are registered for.
    pub specification_id: String,
    /// The proposal's `.html`/`.htm` entries in the proposal's path order; empty when it changes
    /// no design.
    pub screens: Vec<DesignReviewScreen>,
}

/// One design a proposal contains.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignReviewScreen {
    /// Specification-relative, as the views are registered with.
    pub relative_path: String,
    /// Which sides exist: an `Added` design has no before view and a `Deleted` one no after
    /// view (registering the missing side is refused). A rename is a `Deleted` and an `Added`
    /// screen.
    pub kind: EntryKind,
    /// Offsets to outline: `before` in the before view (changed and removed elements), `after`
    /// in the after view (changed and added elements). An added design outlines its top-level
    /// elements after, a deleted one before.
    pub changed_elements: ChangedElements,
}

impl Workbench {
    /// The designs proposal `proposal_id` (any status) contains, each with the elements its
    /// change touched on both sides (design §5, REQ-186.2). Reads the proposal's record and the
    /// retained objects of its design entries; writes nothing. A proposal that is not retained
    /// is [`WorkbenchError::Unavailable`]; a recorded design that is not UTF-8 text without null
    /// bytes is [`WorkbenchError::InvalidEncoding`]; a retained object that fails verification
    /// is [`WorkbenchError::RecoveryRequired`]. Checks `cancellation` before each design.
    pub fn design_review_views(
        &self,
        proposal_id: &str,
        cancellation: &Cancellation,
    ) -> Result<DesignReviewViews, WorkbenchError> {
        let (specification_id, entries) = self.proposal_entries(proposal_id)?;
        let mut screens = Vec::new();
        for entry in entries
            .into_iter()
            .filter(|entry| matches!(files::kind(&entry.relative_path), DocumentKind::Design))
        {
            cancellation.check()?;
            let before = self.recorded_design(entry.before_digest.as_deref())?;
            let after = self.recorded_design(entry.after_digest.as_deref())?;
            let parse = |text| {
                SourceMap::parse(text)
                    .map_err(|error| WorkbenchError::InvalidInput(error.to_string()))
            };
            let changed_elements = changed_elements(&parse(&before)?, &parse(&after)?);
            let Entry {
                relative_path,
                kind,
                ..
            } = entry;
            screens.push(DesignReviewScreen {
                relative_path,
                kind,
                changed_elements,
            });
        }
        Ok(DesignReviewViews {
            specification_id,
            screens,
        })
    }

    /// A design's text on one side of a proposal: the retained object, or empty text where the
    /// design does not exist on that side.
    fn recorded_design(&self, digest: Option<&str>) -> Result<String, WorkbenchError> {
        let Some(digest) = digest else {
            return Ok(String::new());
        };
        let (text, _) = design_text(read_object(self.core.directory(), digest)?)?;
        Ok(text)
    }
}

#[cfg(test)]
#[path = "review_tests.rs"]
mod tests;
