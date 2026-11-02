//! Results in place (SPEC-024 design §18, REQ-229, ADR-006): an agent's pending proposal of a
//! design request, shown on the screens it changes.
//!
//! A result is not stored: it is the current outstanding proposal of a design-request discussion
//! whose entries change the screen, while no look-again check of that discussion is pending and
//! no look-again turn runs (the pass comes first, REQ-229.1). [`Workbench::design_results`] lists
//! them per screen with the elements to outline and where the result bar goes; the interface
//! shows the newest one through a `ProposalAfter` view and decides it with the existing accept
//! and reject commands. [`Workbench::retry_design_request`] rejects the result and starts one
//! more turn of the same agent context on the same request (D63). A request's state in the
//! Discussions panel ([`DesignRequestState`]) is derived here as SQL for the discussion list.
//!
//! While a result shows (D51), own changes of its file are refused ([`shows_result`], called by
//! `own_changes`), and a place may be kept on the result's after side ([`Workbench::design_snapshot_at`]).
//!
//! Depends on `review` (proposals, retained objects, rejection), `agent` (the app turn that
//! [`super::look_again`] uses too), [`super::requests`] (stored requests and places),
//! [`super::views`] (which proposals are on screen) and [`super::source_map`]; nothing in
//! `review` or `agent` depends on it.
use super::canvas::CanvasContent;
use super::requests::{DesignAction, DesignPlaceTarget, FirstPlace, first_place};
use super::source_map::{SourceMap, changed_elements};
use super::variations::{ResultVariation, result_variation};
use super::views::design_text;
use crate::agent::AgentChoice;
use crate::anchors::{AnchorResolution, Region, SourceSnapshot};
use crate::review::{Entry, ProposalOrigin, ProposalStatus, ProposalSummary, proposal_record, read_object};
use crate::spec_path::SpecPath;
use crate::{Cancellation, CoreState, DocumentKind, Workbench, WorkbenchError, files};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::LazyLock;

/// The refusal of Try again while a turn of the discussion's context runs.
const STILL_COOKING: &str = "Your agent is still cooking. Try again when it’s done.";

/// Most accepted proposals looked at for the screen's "Applied by your agent" bar.
const APPLIED_CANDIDATES: usize = 8;

/// What a design request's row in the Discussions panel says (REQ-229.4), derived from its runs,
/// look-again checks and the newest proposal of its discussion; never stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DesignRequestState {
    /// A turn of the discussion's context runs or waits in its queue, or its look-again pass is
    /// pending.
    Cooking,
    /// Its newest proposal waits for a decision: the result shows on the design.
    Ready,
    /// Its newest proposal was accepted.
    Kept,
    /// Its newest proposal was rejected.
    Discarded,
}

impl DesignRequestState {
    pub(crate) fn from_stored(value: &str) -> Option<Self> {
        match value {
            "Cooking" => Some(Self::Cooking),
            "Ready" => Some(Self::Ready),
            "Kept" => Some(Self::Kept),
            "Discarded" => Some(Self::Discarded),
            _ => None,
        }
    }
}

/// SQL predicate: discussion `c` is cooking (see [`DesignRequestState::Cooking`]).
static COOKING: LazyLock<String> = LazyLock::new(|| {
    use crate::agent::{ACTIVE_RUN, scheduling::WORKING_JOB};
    format!(
        "(EXISTS(SELECT 1 FROM agent_runs r WHERE r.conversation_id=c.id AND {ACTIVE_RUN})
          OR EXISTS(SELECT 1 FROM editing_jobs j WHERE j.conversation_id=c.id AND {WORKING_JOB})
          OR EXISTS(SELECT 1 FROM design_checks dc JOIN messages dm ON dm.id=dc.message_id
                    WHERE dm.conversation_id=c.id AND dc.kind='Check' AND dc.state='Pending'))"
    )
});

/// The SQL of a discussion list row's `design_state` column over discussion `c` and its first
/// message `fm`: NULL without a design request, or with one that has neither a turn running nor
/// a proposal yet.
pub(crate) static LISTING_STATE: LazyLock<String> = LazyLock::new(|| {
    format!(
        "CASE WHEN NOT EXISTS(SELECT 1 FROM design_requests sr WHERE sr.message_id=fm.id) THEN NULL
              WHEN {cooking} THEN 'Cooking'
              ELSE (SELECT CASE json_extract(sp.status,'$') WHEN 'Accepted' THEN 'Kept'
                                WHEN 'Rejected' THEN 'Discarded' ELSE 'Ready' END
                    FROM proposals sp WHERE sp.conversation_id=c.id AND sp.origin<>'revert'
                    ORDER BY sp.ordinal DESC LIMIT 1) END AS design_state",
        cooking = *COOKING
    )
});

/// SQL predicate: the look-again pass of discussion `p.conversation_id` comes first (a pending
/// check, or a look-again turn that runs).
static LOOKING: LazyLock<String> = LazyLock::new(|| {
    use crate::agent::ACTIVE_RUN;
    format!(
        "EXISTS(SELECT 1 FROM design_checks dc JOIN messages dm ON dm.id=dc.message_id
                WHERE dm.conversation_id=p.conversation_id
                AND ((dc.kind='Check' AND dc.state='Pending')
                     OR (dc.kind='Turn' AND EXISTS(SELECT 1 FROM agent_runs r
                                                    WHERE r.id=dc.run_id AND {ACTIVE_RUN}))))"
    )
});

/// The SQL of the first design request of discussion `p.conversation_id`.
pub(super) const FIRST_REQUEST: &str = "(SELECT fr.message_id FROM design_requests fr JOIN messages fm
     ON fm.id=fr.message_id WHERE fm.conversation_id=p.conversation_id ORDER BY fm.ordinal LIMIT 1)";

/// Where a result's bar or a cooking marker goes on a screen: the request's first place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ResultPlace {
    /// The element whose start tag begins at `offset` in the revision shown.
    Element { offset: u32 },
    /// An area, at its region when the screen is shown at the size it was drawn at.
    Area { region: Region },
    /// The screen as a whole: a whole-screen place, a place on another screen, or an element
    /// that is not found in the revision shown. The interface puts it at the top of the screen.
    Screen,
}

/// One pending result on a screen (design §18).
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignResult {
    /// The proposal: its identity, discussion, digests the decision is bound to and status.
    pub summary: ProposalSummary,
    /// The design request message the result answers.
    pub request_message_id: String,
    /// Place 1 in the proposal's after side of this screen.
    pub place: ResultPlace,
    /// Start-tag offsets to outline in the after view (changed and added elements).
    pub changed_elements: Vec<u32>,
    /// How the result shows its request's variations (REQ-230): one alternative at a time, an
    /// ordinary result, or one that says "No variations found".
    pub variation: ResultVariation,
    /// A file of the proposal changed after it was made, so Keep opens the change card's
    /// refreshed preview (D54).
    pub changed_since: bool,
    /// The proposal's other files (specification-relative), which Keep reviews first (D35). On a
    /// canvas, the files that are neither the canvas nor a screen of it on either side.
    pub other_files: Vec<String>,
    /// What the result changes on a canvas (REQ-238); `None` for a result on a design.
    pub canvas: Option<CanvasResult>,
}

/// A result shown on a canvas (REQ-238, D63): the canvas on the proposal's after side and the
/// screens it changes or adds, which the canvas outlines ("Changed", dashed "New") and shows from
/// the proposal's after side while After is chosen.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CanvasResult {
    /// The canvas as the proposal leaves it, its screens resolved to the proposal's after side;
    /// `None` when the proposal does not change the canvas file.
    pub after: Option<CanvasContent>,
    /// The files of the canvas's screens (on either side) that the proposal changes.
    pub screens: Vec<CanvasResultScreen>,
}

/// One screen file a canvas result changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CanvasResultScreen {
    /// Specification-relative, as the proposal records it.
    pub file: String,
    /// The proposal adds the file ("New"); otherwise it changes it ("Changed").
    pub added: bool,
    /// The file's revision on the after side, which its screens show while After is chosen;
    /// `None` when the proposal deletes it.
    pub revision: Option<String>,
}

/// The agent's edits of a request applied automatically to this screen (REQ-229.6): the newest
/// such proposal while the file is still as it left it and it was not reverted.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AppliedResult {
    pub summary: ProposalSummary,
    /// Start-tag offsets to outline in the saved design (its revision is the proposal's after side).
    pub changed_elements: Vec<u32>,
}

/// A design request on this screen whose agent is cooking (D66).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CookingRequest {
    pub conversation_id: String,
    /// Place 1 in the saved design.
    pub place: ResultPlace,
}

/// What a screen shows of its agent results (design §18).
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignResults {
    /// The pending results, newest first: the first shows, the others are in the bar's menu.
    pub results: Vec<DesignResult>,
    pub applied: Option<AppliedResult>,
    pub cooking: Vec<CookingRequest>,
}

/// A current result before its screen is looked at.
struct Candidate {
    proposal_id: String,
    request_message_id: String,
    action: DesignAction,
    /// The request was sent from a canvas, whose Variations are new screens, not markup.
    from_canvas: bool,
}

/// The current results of `specification_id`, newest first.
fn candidates(connection: &Connection, specification_id: &str) -> Result<Vec<Candidate>, WorkbenchError> {
    use crate::review::presentation::CURRENT_OUTSTANDING_PROPOSAL;
    let mut query = connection.prepare(&format!(
        "SELECT p.id,dr.message_id,dr.action,dr.canvas_path IS NOT NULL FROM proposals p
         JOIN design_requests dr ON dr.message_id={FIRST_REQUEST}
         WHERE p.specification_id=?1 AND {CURRENT_OUTSTANDING_PROPOSAL}
         AND NOT EXISTS(SELECT 1 FROM discussion_deletions d WHERE d.conversation_id=p.conversation_id)
         AND NOT {looking}
         ORDER BY p.ordinal DESC",
        looking = *LOOKING
    ))?;
    let rows = query
        .query_map([specification_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, bool>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|(proposal_id, request_message_id, action, from_canvas)| {
            Ok(Candidate {
                proposal_id,
                request_message_id,
                action: DesignAction::from_stored(&action)?,
                from_canvas,
            })
        })
        .collect()
}

/// The entry of `entries` for `screen`, when the proposal changes it.
fn entry_for<'e>(entries: &'e [Entry], screen: &SpecPath) -> Option<&'e Entry> {
    entries
        .iter()
        .find(|entry| SpecPath::parse(&entry.relative_path).is_ok_and(|path| &path == screen))
}

/// Whether a registered view shows a current result of `screen` of `specification_id` (D51), so
/// an own change of that file is refused (`OwnChangeRefusal::ResultShown`). Reads the view
/// registry first, the store only when a proposal's after side is on screen.
pub(crate) fn shows_result(
    core: &CoreState,
    specification_id: &str,
    screen: &SpecPath,
) -> Result<bool, WorkbenchError> {
    let shown = core.design_views().proposals_after(specification_id, screen);
    if shown.is_empty() {
        return Ok(false);
    }
    let reads = core.reads()?;
    for candidate in candidates(&reads, specification_id)? {
        if !shown.contains(&candidate.proposal_id) {
            continue;
        }
        let (_, entries) = proposal_record(&reads, &candidate.proposal_id)?;
        if entry_for(&entries, screen).is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The text of a retained design object, or empty text where the design does not exist.
fn recorded_text(core: &CoreState, digest: Option<&str>) -> Result<String, WorkbenchError> {
    match digest {
        Some(digest) => Ok(design_text(read_object(core.directory(), digest)?)?.0),
        None => Ok(String::new()),
    }
}

/// The after-side offsets an entry's change touched.
fn changed_after(core: &CoreState, entry: &Entry) -> Result<Vec<u32>, WorkbenchError> {
    let before = recorded_text(core, entry.before_digest.as_deref())?;
    let after = recorded_text(core, entry.after_digest.as_deref())?;
    let parse =
        |text| SourceMap::parse(text).map_err(|error| WorkbenchError::InvalidInput(error.to_string()));
    Ok(changed_elements(&parse(&before)?, &parse(&after)?).after)
}

/// The revision of saved screen `screen` of the specification rooted at `root` and the files of
/// the specification it loads; `None` for a screen outside the inventory or one that cannot be
/// read, which the canvas shows as a stand-in that loads nothing.
///
/// Errors: `Cancelled`.
fn saved_loads(
    root: &std::fs::File,
    links: &super::custom_properties::LinkScope,
    screen: &SpecPath,
    cancellation: &Cancellation,
) -> Result<Option<(String, Vec<SpecPath>)>, WorkbenchError> {
    if !matches!(files::kind(screen.as_str()), DocumentKind::Design)
        || files::inventory_entry(root, screen, cancellation)?.is_none()
    {
        return Ok(None);
    }
    match files::read_verified_with_cancellation(root, screen, files::TEXT_LIMIT, cancellation) {
        Ok(bytes) => {
            let text = String::from_utf8_lossy(&bytes);
            let loaded = super::canvas::linked_specification_files(links, screen, &text);
            Ok(Some((files::digest(&bytes), loaded)))
        }
        Err(error @ WorkbenchError::Cancelled(_)) => Err(error),
        // An unreadable screen shows why on the canvas and loads nothing.
        Err(_) => Ok(None),
    }
}

impl Workbench {
    /// The agent results of design `relative_path` of `specification_id` (design §18): the
    /// pending results newest first, the edits applied automatically and still on disk, and the
    /// requests on this screen whose agent is cooking. For a canvas, the results across its
    /// screens and the canvas file (REQ-238, [`Self::canvas_results`]). Reads the store, retained
    /// objects and the proposals' files; writes nothing. Checks `cancellation` before each result.
    ///
    /// Errors: `InvalidInput` for a path that is neither a design nor a canvas;
    /// `NotFound`/`Unavailable` for an unknown specification or a canvas outside its inventory;
    /// `RecoveryRequired` for retained evidence that fails verification.
    pub fn design_results(
        &self,
        specification_id: &str,
        relative_path: &str,
        cancellation: &Cancellation,
    ) -> Result<DesignResults, WorkbenchError> {
        let screen = SpecPath::parse(relative_path)?;
        match files::kind(screen.as_str()) {
            DocumentKind::Design => {}
            DocumentKind::Canvas => {
                return self.canvas_results(specification_id, relative_path, cancellation);
            }
            _ => {
                return Err(WorkbenchError::InvalidInput(
                    "Only an HTML file or a canvas shows agent results.".into(),
                ));
            }
        }
        let root = self.core.specification_root(specification_id)?;
        let (pending, applied, cooking) = {
            let reads = self.core.reads()?;
            let mut pending = Vec::new();
            for candidate in candidates(&reads, specification_id)? {
                let (summary, entries) = proposal_record(&reads, &candidate.proposal_id)?;
                if let Some(entry) = entry_for(&entries, &screen) {
                    let place = first_place(&reads, &candidate.request_message_id)?;
                    // Variations sent from a canvas arrive as new screens without markup: on
                    // each of those screens (and the original) the result is an ordinary one.
                    let variation = result_variation(
                        &self.core,
                        &reads,
                        candidate.action == DesignAction::Variations && !candidate.from_canvas,
                        summary.predecessor_id.as_deref(),
                        entry,
                    )?;
                    pending.push((candidate, summary, entries, place, variation));
                }
            }
            let applied = applied_candidates(&reads, specification_id)?
                .into_iter()
                .map(|id| proposal_record(&reads, &id))
                .collect::<Result<Vec<_>, _>>()?;
            let cooking = cooking_requests(&reads, specification_id)?
                .into_iter()
                .map(|(conversation_id, message_id, _)| {
                    Ok((conversation_id, first_place(&reads, &message_id)?))
                })
                .collect::<Result<Vec<_>, WorkbenchError>>()?;
            (pending, applied, cooking)
        };
        let saved = current_digest(&root, &screen, cancellation)?;
        let mut results = Vec::with_capacity(pending.len());
        for (candidate, summary, entries, place, variation) in pending {
            cancellation.check()?;
            let entry = entry_for(&entries, &screen).ok_or_else(|| {
                WorkbenchError::RecoveryRequired("A result lost its screen.".into())
            })?;
            let after = entry.after_digest.clone();
            let place = match (&after, place) {
                (Some(after), Some(place)) => self.place_in(&place, &screen, after)?,
                _ => ResultPlace::Screen,
            };
            let changed_since = changed_since(&root, &summary, &entries, cancellation)?;
            results.push(DesignResult {
                changed_elements: changed_after(&self.core, entry)?,
                other_files: entries
                    .iter()
                    .filter(|other| other.relative_path != entry.relative_path)
                    .map(|other| other.relative_path.clone())
                    .collect(),
                summary,
                request_message_id: candidate.request_message_id,
                place,
                variation,
                changed_since,
                canvas: None,
            });
        }
        let applied = applied
            .into_iter()
            .find_map(|(summary, entries)| {
                let entry = entry_for(&entries, &screen)?;
                (summary.reverted_by.is_none()
                    && saved.is_some()
                    && entry.after_digest == saved)
                    .then(|| (summary, entry.clone()))
            })
            .map(|(summary, entry)| {
                Ok::<_, WorkbenchError>(AppliedResult {
                    summary,
                    changed_elements: changed_after(&self.core, &entry)?,
                })
            })
            .transpose()?;
        let mut cooking_here = Vec::new();
        if let Some(saved) = &saved {
            for (conversation_id, place) in cooking {
                let Some(place) = place.filter(|place| {
                    SpecPath::parse(&place.screen_path).is_ok_and(|path| path == screen)
                }) else {
                    continue;
                };
                cooking_here.push(CookingRequest {
                    conversation_id,
                    place: self.place_in(&place, &screen, saved)?,
                });
            }
        }
        Ok(DesignResults {
            results,
            applied,
            cooking: cooking_here,
        })
    }

    /// [`Self::design_results`] of the canvas `relative_path` (REQ-238, D63): the pending results
    /// whose proposal changes the canvas file or a file a screen of it names (on the saved canvas
    /// or on the proposal's after side), newest first, each with the canvas on its after side and
    /// the screens it changes or adds; their other files are those that are neither. A saved
    /// screen that loads one of those other files (a shared stylesheet, script or SVG image such as
    /// `tokens.css`; the files [`super::canvas::dependencies_revision`] counts) is listed as changed
    /// at its saved revision, so a result that changes only such files shows too. A canvas file
    /// the proposal deletes or leaves unable to parse is among the other files, so Keep reviews it
    /// first. Results on a canvas have no place or element outlines and show no variations. The
    /// cooking requests are those sent from this canvas, at the screen as a whole; nothing applied
    /// automatically is shown on a canvas.
    fn canvas_results(
        &self,
        specification_id: &str,
        relative_path: &str,
        cancellation: &Cancellation,
    ) -> Result<DesignResults, WorkbenchError> {
        let (root, saved) =
            super::canvas::read_canvas(&self.core, specification_id, relative_path, cancellation)?;
        let canvas = saved.path;
        let saved_screens = super::canvas::screen_files(&saved.text);
        let (pending, cooking) = {
            let reads = self.core.reads()?;
            let pending = candidates(&reads, specification_id)?
                .into_iter()
                .map(|candidate| {
                    let (summary, entries) = proposal_record(&reads, &candidate.proposal_id)?;
                    Ok((candidate, summary, entries))
                })
                .collect::<Result<Vec<_>, WorkbenchError>>()?;
            (pending, cooking_requests(&reads, specification_id)?)
        };
        let links = super::custom_properties::LinkScope::open(&self.core, specification_id, None)?;
        // The saved screens' revisions and the files they load, read once for the results that
        // change files other than the canvas and its screens.
        let mut loads = HashMap::new();
        let mut results = Vec::new();
        for (candidate, summary, entries) in pending {
            cancellation.check()?;
            let canvas_entry = entry_for(&entries, &canvas);
            let after_text = canvas_entry
                .and_then(|entry| entry.after_digest.as_deref())
                .map(|digest| {
                    read_object(self.core.directory(), digest)
                        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                })
                .transpose()?;
            let after_screens = after_text
                .as_deref()
                .map(super::canvas::screen_files)
                .unwrap_or_default();
            let mut screens = Vec::new();
            let mut recorded = Vec::new();
            let mut other_files = Vec::new();
            let mut other_paths = Vec::new();
            for entry in &entries {
                let path = SpecPath::parse(&entry.relative_path)?;
                if path == canvas {
                    continue;
                }
                if saved_screens.contains(&path) || after_screens.contains(&path) {
                    screens.push(CanvasResultScreen {
                        file: entry.relative_path.clone(),
                        added: entry.before_digest.is_none(),
                        revision: entry.after_digest.clone(),
                    });
                    recorded.push((path, entry.after_digest.clone()));
                } else {
                    other_files.push(entry.relative_path.clone());
                    other_paths.push(path);
                }
            }
            // A screen the result leaves as it is still looks changed when the result changes a
            // file the screen loads (a shared stylesheet, script or SVG image).
            if !other_paths.is_empty() {
                let mut unchanged: Vec<&SpecPath> = saved_screens
                    .union(&after_screens)
                    .filter(|screen| !recorded.iter().any(|(path, _)| path == *screen))
                    .collect();
                unchanged.sort_by(|a, b| a.as_str().cmp(b.as_str()));
                for screen in unchanged {
                    if !loads.contains_key(screen) {
                        let read = saved_loads(&root, &links, screen, cancellation)?;
                        loads.insert(screen.clone(), read);
                    }
                    let Some((revision, loaded)) = &loads[screen] else {
                        continue;
                    };
                    if loaded.iter().any(|path| other_paths.contains(path)) {
                        screens.push(CanvasResultScreen {
                            file: screen.as_str().to_owned(),
                            added: false,
                            revision: Some(revision.clone()),
                        });
                    }
                }
            }
            if canvas_entry.is_none() && screens.is_empty() {
                continue;
            }
            // A proposal that deletes the canvas cannot be shown on it: Keep reviews it first.
            if canvas_entry.is_some_and(|entry| entry.after_digest.is_none()) {
                other_files.push(canvas.as_str().to_owned());
            }
            let after = after_text
                .map(|text| {
                    super::canvas::side_content(
                        &self.core,
                        specification_id,
                        &root,
                        &text,
                        &recorded,
                        cancellation,
                    )
                })
                .transpose()?;
            // Nor can a canvas that does not parse (the canvas shows why on After): Keep reviews
            // it first rather than writing a file the canvas cannot open.
            if matches!(after, Some(CanvasContent::Invalid(_))) {
                other_files.push(canvas.as_str().to_owned());
            }
            results.push(DesignResult {
                changed_since: changed_since(&root, &summary, &entries, cancellation)?,
                summary,
                request_message_id: candidate.request_message_id,
                place: ResultPlace::Screen,
                changed_elements: Vec::new(),
                variation: ResultVariation::Ordinary,
                other_files,
                canvas: Some(CanvasResult { after, screens }),
            });
        }
        let cooking = cooking
            .into_iter()
            .filter(|(_, _, sent_from)| {
                sent_from
                    .as_deref()
                    .is_some_and(|path| SpecPath::parse(path).is_ok_and(|path| path == canvas))
            })
            .map(|(conversation_id, _, _)| CookingRequest {
                conversation_id,
                place: ResultPlace::Screen,
            })
            .collect();
        Ok(DesignResults {
            results,
            applied: None,
            cooking,
        })
    }

    /// Place 1 of a request in revision `revision` of `screen` (the saved file or a retained
    /// side): an element relocated by its anchor (REQ-182.2), an area at its region, anything
    /// else (or an element not found) as the whole screen.
    fn place_in(
        &self,
        place: &FirstPlace,
        screen: &SpecPath,
        revision: &str,
    ) -> Result<ResultPlace, WorkbenchError> {
        if !SpecPath::parse(&place.screen_path).is_ok_and(|path| &path == screen) {
            return Ok(ResultPlace::Screen);
        }
        match &place.target {
            DesignPlaceTarget::Area { region } => Ok(ResultPlace::Area {
                region: *region,
            }),
            DesignPlaceTarget::Screen => Ok(ResultPlace::Screen),
            DesignPlaceTarget::Element { .. } | DesignPlaceTarget::Point { .. } => {
                let bytes = read_object(self.core.directory(), revision)?;
                let original = crate::discussions::retained_source(
                    self.core.directory(),
                    place.anchor.original_revision(),
                )?;
                let snapshot = SourceSnapshot::verified(
                    screen.as_str(),
                    revision,
                    &bytes,
                    place.anchor.original_file_identity().to_owned(),
                )
                .map_err(crate::anchor_error)?;
                Ok(match place.anchor.resolve_current(&snapshot, Some(&original)) {
                    AnchorResolution::Attached(attachment) => {
                        match u32::try_from(attachment.range().start()) {
                            Ok(offset) => ResultPlace::Element { offset },
                            Err(_) => ResultPlace::Screen,
                        }
                    }
                    AnchorResolution::Unattached(_) => ResultPlace::Screen,
                })
            }
        }
    }

    /// Try again on a shown result (REQ-229.7, D63): rejects the current proposal of the design
    /// request `message_id` as Discard does (the existing rejection, with its checks) and starts
    /// one turn of the same agent context acting on that request message again, through the run
    /// start `act` uses, with the model of the turn that made the result. The rejection and the
    /// turn's admission share one writer transaction: a refused admission rolls the rejection
    /// back, so the result stays shown. Posts no message; the request's look-again switch applies
    /// to the new turn's result as to the first.
    ///
    /// Errors: `NotFound` when `message_id` is not a design request or its discussion has no
    /// current result; `Conflict` while a turn of the discussion's context runs or waits
    /// ("still cooking"), while its look-again check is pending, for a result that is not this
    /// device's agent's; every refusal of the rejection and of the turn's admission.
    pub fn retry_design_request(&self, message_id: &str) -> Result<(), WorkbenchError> {
        crate::conversations::valid_id(message_id)?;
        let (conversation_id, summary) = {
            let reads = self.core.reads()?;
            let conversation_id: String = reads
                .query_row(
                    "SELECT m.conversation_id FROM design_requests dr JOIN messages m
                     ON m.id=dr.message_id WHERE dr.message_id=?1",
                    [message_id],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or_else(|| {
                    WorkbenchError::NotFound("This design request no longer exists.".into())
                })?;
            require_settled(&reads, &conversation_id)?;
            let current: Option<String> = reads
                .query_row(
                    &format!(
                        "SELECT p.id FROM proposals p WHERE p.conversation_id=?1
                         AND {FIRST_REQUEST}=?2
                         AND {current} ORDER BY p.ordinal DESC LIMIT 1",
                        current = crate::review::presentation::CURRENT_OUTSTANDING_PROPOSAL
                    ),
                    params![conversation_id, message_id],
                    |row| row.get(0),
                )
                .optional()?;
            let current = current.ok_or_else(|| {
                WorkbenchError::NotFound("This request has no result to try again.".into())
            })?;
            (conversation_id, proposal_record(&reads, &current)?.0)
        };
        let ProposalOrigin::LocalRun { run_id } = &summary.origin else {
            return Err(WorkbenchError::Conflict(
                "Only your agent’s result can be tried again.".into(),
            ));
        };
        let run = self.agent_run(run_id)?;
        let choice = AgentChoice {
            model: run.requested_model.clone(),
            reasoning_effort: run.requested_reasoning_effort.clone(),
            integrations: None,
        };
        let owner = crate::conversations::DiscussionOwner::specification(&summary.specification_id);
        let turn = self.prepare_retry_turn(&owner, choice);
        let state = self.app_turn_writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let rejected = crate::review::record_rejection(
            &state,
            &transaction,
            &summary.proposal_id,
            &summary.group_digest,
            &summary.base_revision,
        )?;
        // The rejection may settle a pending mode change, which the admission then sees.
        if let Some(specification_id) = &rejected {
            crate::agent::scheduling::settle_mode_transition(&state.store, specification_id)?;
        }
        let message_version =
            crate::conversations::required_conversation(&transaction, &conversation_id)?
                .message_version;
        let turn_id = uuid::Uuid::new_v4().to_string();
        let admitted = self.admit_app_turn(
            &state,
            &transaction,
            &turn_id,
            (&conversation_id, message_id, message_version),
            turn,
        )?;
        transaction.commit()?;
        if let Some(specification_id) = &rejected {
            crate::review::publish_decision(&state, specification_id)?;
        }
        crate::conversations::publish_changed(&state, &conversation_id)?;
        self.launch_app_turn(state, admitted)
    }

    /// Design `relative_path` of `specification_id` as a verified snapshot at `revision`, for a
    /// place kept on it: the saved file, or, when `revision` is the after side of a current
    /// result of that file (selections work on a shown result, REQ-229.3), that side's retained
    /// bytes under the saved file's identity. Otherwise the saved snapshot, whose revision the
    /// caller checks as before.
    pub(crate) fn design_snapshot_at(
        &self,
        specification_id: &str,
        relative_path: &str,
        revision: &str,
        cancellation: &Cancellation,
    ) -> Result<SourceSnapshot, WorkbenchError> {
        let saved =
            self.source_snapshot_with_cancellation(specification_id, relative_path, cancellation)?;
        if saved.require_revision(revision).is_ok()
            || !matches!(files::kind(relative_path), DocumentKind::Design)
        {
            return Ok(saved);
        }
        let screen = SpecPath::parse(relative_path)?;
        let shown = {
            let reads = self.core.reads()?;
            let mut shown = false;
            for candidate in candidates(&reads, specification_id)? {
                let (_, entries) = proposal_record(&reads, &candidate.proposal_id)?;
                if entry_for(&entries, &screen)
                    .is_some_and(|entry| entry.after_digest.as_deref() == Some(revision))
                {
                    shown = true;
                    break;
                }
            }
            shown
        };
        let identity = saved.file_identity().map(str::to_owned);
        match (shown, identity) {
            (true, Some(identity)) => {
                let bytes = read_object(self.core.directory(), revision)?;
                SourceSnapshot::verified(screen.as_str(), revision, &bytes, identity)
                    .map_err(crate::anchor_error)
            }
            _ => Ok(saved),
        }
    }
}

/// The newest automatically applied proposals of design requests of `specification_id`.
fn applied_candidates(
    connection: &Connection,
    specification_id: &str,
) -> Result<Vec<String>, WorkbenchError> {
    let mut query = connection.prepare(&format!(
        "SELECT p.id FROM proposals p
         WHERE p.specification_id=?1 AND json_extract(p.status,'$')='Accepted'
         AND EXISTS(SELECT 1 FROM agent_integration_receipts i WHERE i.proposal_id=p.id AND i.satisfied=0)
         AND {FIRST_REQUEST} IS NOT NULL
         AND NOT EXISTS(SELECT 1 FROM discussion_deletions d WHERE d.conversation_id=p.conversation_id)
         ORDER BY p.ordinal DESC LIMIT {APPLIED_CANDIDATES}"
    ))?;
    Ok(query
        .query_map([specification_id], |row| row.get(0))?
        .collect::<Result<Vec<_>, _>>()?)
}

/// The discussions of `specification_id` with a design request whose agent is cooking, with
/// that request's message and the canvas it was sent from.
fn cooking_requests(
    connection: &Connection,
    specification_id: &str,
) -> Result<Vec<(String, String, Option<String>)>, WorkbenchError> {
    let mut query = connection.prepare(&format!(
        "SELECT c.id,(SELECT fr.message_id FROM design_requests fr JOIN messages fm
                       ON fm.id=fr.message_id WHERE fm.conversation_id=c.id
                       ORDER BY fm.ordinal LIMIT 1) AS request,
                (SELECT cr.canvas_path FROM design_requests cr JOIN messages cm
                  ON cm.id=cr.message_id WHERE cm.conversation_id=c.id
                  ORDER BY cm.ordinal LIMIT 1)
         FROM conversations c
         WHERE c.specification_id=?1
         AND NOT EXISTS(SELECT 1 FROM discussion_deletions d WHERE d.conversation_id=c.id)
         AND request IS NOT NULL AND {cooking}
         ORDER BY c.ordinal",
        cooking = *COOKING
    ))?;
    Ok(query
        .query_map([specification_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<Result<Vec<_>, _>>()?)
}

/// Whether a file of the proposal changed after it was made (D54): it is conflicted, or a file's
/// saved digest is no longer the proposal's before side.
fn changed_since(
    root: &std::fs::File,
    summary: &ProposalSummary,
    entries: &[Entry],
    cancellation: &Cancellation,
) -> Result<bool, WorkbenchError> {
    if summary.status == ProposalStatus::Conflicted {
        return Ok(true);
    }
    for entry in entries {
        let path = SpecPath::parse(&entry.relative_path)?;
        if current_digest(root, &path, cancellation)? != entry.before_digest {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Refuses a decision on a result of discussion `conversation_id` that its agent is still cooking,
/// as Try again and Keep this do: a deleted discussion (its refusal), a pending look-again check
/// ("looking") and a turn that runs or waits ("still cooking", `Conflict`).
pub(super) fn require_settled(
    connection: &Connection,
    conversation_id: &str,
) -> Result<(), WorkbenchError> {
    crate::conversations::deletion::require_live(connection, conversation_id)?;
    if super::look_again::pending_in_conversation(connection, conversation_id)? {
        return Err(super::look_again::looking());
    }
    let cooking: bool = connection.query_row(
        &format!("SELECT {cooking} FROM conversations c WHERE c.id=?1", cooking = *COOKING),
        [conversation_id],
        |row| row.get(0),
    )?;
    if cooking {
        return Err(WorkbenchError::Conflict(STILL_COOKING.into()));
    }
    Ok(())
}

/// The content digest of the file at `path` now; `None` when there is none.
pub(super) fn current_digest(
    root: &std::fs::File,
    path: &SpecPath,
    cancellation: &Cancellation,
) -> Result<Option<String>, WorkbenchError> {
    if files::inventory_entry(root, path, cancellation)?.is_none() {
        return Ok(None);
    }
    match files::read_verified_file_with_cancellation(root, path, files::TEXT_LIMIT, cancellation) {
        Ok(file) => Ok(Some(files::digest(&file.bytes))),
        Err(WorkbenchError::NotFound(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
#[path = "results_tests.rs"]
mod tests;
