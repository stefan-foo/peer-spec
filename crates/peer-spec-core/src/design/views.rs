//! Design views and the files they serve (SPEC-024 design §4, ADR-005, REQ-173, REQ-189).
//!
//! A design is shown in a sandboxed frame loaded from the design protocol (`peerspec-design`,
//! served by the desktop host). Before a frame loads, the interface registers a **view**: the
//! core checks the design, decides what the frame may load and whether scripts run, and returns
//! an unguessable 128-bit id. Every request of the frame names that id as its first path segment;
//! [`crate::Workbench::design_resource`] answers it from the view alone, so a frame can reach
//! nothing but its own view's files.
//!
//! - **Reach (D18, D29).** The view's root is the project folder of the specification, or the
//!   specification folder for a standalone specification and on a guest's replica. Paths are
//!   normalised strictly (no `.`/`..`, absolute, drive or backslash spellings, no encoded `/`,
//!   at most 4096 bytes), names the inventory skips are refused in any segment, files are read
//!   without following links and checked against the identity read, and the design itself must
//!   still have the view's revision. The frame URL places the root below eight virtual folders
//!   ([`ROOT_PADDING_NAME`]), so a relative reference that climbs above the root still names this
//!   view and is listed as outside the project (or "not shared" on a guest) instead of being lost.
//! - **Sources.** A view shows the file on disk, a local history version, one side of a
//!   proposal (REQ-186.3): a proposal view serves the proposal's recorded bytes of that side for
//!   the files it contains and the files on disk for the rest, or the agent's private copy of a
//!   run's context while PeerSpec looks at its result (REQ-185.1): the copy's files inside the
//!   specification folder, the files on disk outside it. Every source follows the same reach,
//!   trust and navigation rules.
//! - **Trust (D24).** In a project not marked trusted the view runs no scripts: its policy has
//!   `script-src 'none'`, the probe is not inserted and the probe path is refused. A trusted
//!   project's designs run their scripts (the hostile-design proof, T1.4, D25). Trust is read
//!   again for every request, so a view of a project that stops being trusted serves no script
//!   from then on.
//! - **Navigation (REQ-173.4).** A request for an HTML file other than the design, or any request
//!   whose fetch destination is a document or frame, is answered with 204 No Content, which the
//!   engines do not commit as a navigation, and listed. The interface's iframe `load` backstop
//!   registers a replacing view ([`ReplacedView`]) that carries the list over and adds the
//!   navigation.
//! - **Accounting (REQ-173.5).** Each view lists up to 50 blocked requests (protocol refusals,
//!   navigations and the policy violations the probe reports) and counts all of them, and keeps
//!   up to 256 project-relative paths it served (design §8 sends both with a design request).
//!
//! The registry ([`DesignViews`]) lives in memory in [`crate::workbench_state::CoreState`]: views
//! end when their frame closes ([`crate::Workbench::end_design_view`]), when their window closes
//! ([`crate::Workbench::end_design_views_of_window`]) or when the app stops. Rendering a view
//! writes nothing to the project or the store (REQ-173.7).
//!
//! Dependency direction: uses `files`, `spec_path`, `projects` (trust), `collaboration::replica`
//! (guest scope), `review` (a proposal's entries and retained objects), `local_history`,
//! `agent::workspace` (the agent's copy of a run),
//! [`super::source_map`] (the served copy) and `design_protocol` (messages); the host calls it for
//! every byte the design protocol serves.

use super::requests::DesignPlaceComponent;
use super::source_map::{ProbeScript, SourceMap};
use super::variations::{self, NO_VARIATIONS_FOUND, VariationShape};
use crate::collaboration::replica::{self, Authority};
use crate::design_protocol::{
    self, DesignLink, DesignMessage, FrameMessage, MAXIMUM_BLOCKED_ENTRIES, MAXIMUM_URL_BYTES,
    PROBE_PATH, VIEW_ID_LENGTH,
};
use crate::skill_mentions::{encode_path, percent_decode};
use crate::spec_path::SpecPath;
use crate::{Cancellation, DocumentKind, Workbench, WorkbenchError, files, projects, storage};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Most views registered at once over all windows (a canvas shows at most 12 live screens).
const MAXIMUM_VIEWS: usize = 256;
/// Most served paths a view keeps (REQ-185.1).
const MAXIMUM_LOADED_PATHS: usize = 256;
/// Longest request path below a view's prefix, in bytes.
const MAXIMUM_REQUEST_PATH_BYTES: usize = 4_096;
/// The virtual folders above a view's root in its URL; see the module documentation. The name is
/// one the inventory skips, so no real entry of the root can be served under it.
const ROOT_PADDING_NAME: &str = ".peer-spec";
/// How many virtual folders the URL puts above the root.
const ROOT_PADDING: usize = 8;
/// Public CDNs a design may load scripts, styles and fonts from (D4).
const CDN_HOSTS: &str = "https://cdnjs.cloudflare.com https://cdn.jsdelivr.net https://unpkg.com";
/// Fetch destinations of a navigation: answered with 204 unless they name the design.
const NAVIGATION_DESTINATIONS: &[&str] = &[
    "document",
    "iframe",
    "frame",
    "embed",
    "object",
    "fencedframe",
];
/// The refusal of an agent copy that no pending look of the agent authorizes.
const NOT_LOOKING: &str =
    "The agent's working copy is shown only while the agent looks at a design.";

/// The policy a design protocol response carries (design §4, REQ-173.2), naming `design_origin`,
/// the engine's design protocol origin, because `'self'` differs between engines for opaque
/// frames. Without `scripts` (an untrusted project, D24, or a refusal) no script runs at all.
///
/// The `sandbox` directive gives a design the opaque origin of its sandboxed frame also where it is
/// loaded as a page of its own (an export or print window, SPEC-034 D9), so it renders and runs as
/// in the frame. It allows scripts in both cases: in a frame the stricter `sandbox` attribute still
/// applies, and without `scripts` the `script-src 'none'` above blocks every page script, while
/// the host can still read the page's state through DevTools.
pub fn design_content_security_policy(design_origin: &str, scripts: bool) -> String {
    let script = if scripts {
        format!("script-src {design_origin} 'unsafe-inline' 'unsafe-eval' {CDN_HOSTS}")
    } else {
        "script-src 'none'".to_owned()
    };
    format!(
        "default-src 'none'; {script}; \
         style-src {design_origin} 'unsafe-inline' https://fonts.googleapis.com {CDN_HOSTS}; \
         font-src {design_origin} data: https://fonts.gstatic.com {CDN_HOSTS}; \
         img-src {design_origin} data: blob:; media-src {design_origin} data: blob:; \
         connect-src 'none'; frame-src 'none'; worker-src 'none'; manifest-src 'none'; \
         form-action 'none'; base-uri 'none'; sandbox allow-scripts"
    )
}

/// Which bytes a view renders (design §4). A `variant` (1–3) shows one alternative of a variation
/// result (design §19).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DesignViewSource {
    /// The file on disk at `expected_revision`; a reload registers a new view.
    Live { expected_revision: String },
    /// The proposal's recorded bytes before it, for the files it contains; live files for the
    /// rest, the design itself included when the proposal does not change it (REQ-186.3).
    ProposalBefore { proposal_id: String },
    /// The proposal's recorded bytes after it, for the files it contains; live files for the
    /// rest. `variant` (1–3) serves a variation result with only that alternative.
    ProposalAfter {
        proposal_id: String,
        #[serde(deserialize_with = "crate::wire::required_option")]
        #[cfg_attr(feature = "specta", specta(type = Option<u8>))]
        variant: Option<u8>,
    },
    /// The agent's private copy of a run's context for the files inside the specification folder,
    /// live files for the rest; only while a look of the run's agent is pending. `variant` (1–3)
    /// shows one alternative of a variation result.
    AgentCopy {
        run_id: String,
        #[serde(deserialize_with = "crate::wire::required_option")]
        #[cfg_attr(feature = "specta", specta(type = Option<u8>))]
        variant: Option<u8>,
    },
    /// A version kept in local history.
    HistoryVersion { entry_id: i64, side: HistorySide },
}

/// Which side of a local history entry a [`DesignViewSource::HistoryVersion`] shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum HistorySide {
    Before,
    After,
}

/// The view a new registration replaces after the interface reloaded its frame: its blocked
/// list carries over, and `navigation_blocked` adds "Navigation blocked" when the reload undid a
/// navigation the interface noticed through the iframe's `load` event (REQ-173.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ReplacedView {
    pub view_id: String,
    pub navigation_blocked: bool,
}

/// What `register_design_view` shows: a design of a specification, by its specification-relative
/// path, from one source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignViewRequest {
    pub specification_id: String,
    pub relative_path: String,
    pub source: DesignViewSource,
    #[serde(deserialize_with = "crate::wire::required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<ReplacedView>))]
    pub replaces: Option<ReplacedView>,
}

/// A registered view: the frame loads `url`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignView {
    pub view_id: String,
    /// The design's URL on the design origin: `<origin>/<view id>/<virtual folders>/<path below
    /// the root>`; the interface may append a fragment (a canvas screen's state).
    pub url: String,
    /// The served design's revision (its content digest).
    pub revision: String,
    /// False in a project not marked trusted (D24): no script runs and the frame's sandbox must
    /// not include `allow-scripts`.
    pub scripts: bool,
    /// The width the design declares with `<meta name="viewport">` (design §5), which the
    /// interface shows it at unless the person chose another size (REQ-175.2).
    pub declared_viewport_width: Option<u32>,
}

/// A copy of a registered view for another window ([`Workbench::copy_design_view`]): that
/// window loads `url` as its page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesignViewCopy {
    pub view_id: String,
    pub url: String,
    /// The design's file name, for naming what is made of it.
    pub file_name: String,
}

/// What a blocked request was for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum BlockedKind {
    /// A navigation of the frame away from its design.
    Navigation,
    /// A file the design protocol refused.
    File,
    Script,
    Style,
    Font,
    Image,
    Media,
    /// `fetch`, XHR, WebSocket, EventSource or a beacon.
    Connection,
    Frame,
    Form,
    Worker,
    Other,
}

/// Why a request was blocked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum BlockedReason {
    /// Above the project folder (or the specification folder of a standalone specification).
    OutsideProject,
    /// Outside the shared specification folder, on a guest (D29).
    NotShared,
    /// A name the inventory skips (`.git`, `node_modules`, …).
    Skipped,
    /// No such file.
    Missing,
    /// Larger than the 20 MiB asset limit.
    TooLarge,
    /// Not an ordinary file, a link, or not readable.
    Unreadable,
    /// The design changed after the view was registered.
    Changed,
    /// Not a plain project-relative path.
    InvalidPath,
    /// The frame tried to leave its design.
    NavigationBlocked,
    /// The frame's policy refused it; the violated directive.
    Policy { directive: String },
}

/// One entry of a view's blocked list (REQ-173.5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BlockedRequest {
    pub kind: BlockedKind,
    /// The URL, or for a file the path relative to the view's root (`../x` above it).
    pub url: String,
    pub reason: BlockedReason,
}

/// What a view blocked and loaded so far.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignViewAccounting {
    /// At most 50 distinct entries, in the order they happened.
    pub blocked: Vec<BlockedRequest>,
    /// Every blocked request counted, listed or not.
    pub blocked_count: u32,
    /// Paths relative to the view's root that were served, at most 256.
    pub loaded_paths: Vec<String>,
}

/// A design protocol answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesignServed {
    /// Whether the view runs scripts: the response's policy follows it.
    pub scripts: bool,
    pub body: DesignBody,
}

/// The body of a design protocol answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DesignBody {
    /// The served copy of the design (ADR-001), as `text/html`.
    Document(String),
    /// Another file of the view's root with its media type.
    File {
        bytes: Vec<u8>,
        media_type: &'static str,
    },
    /// The probe script, which the host serves from its packaged copy.
    Probe,
    /// 204 No Content: a navigation that must not commit.
    NoContent,
}

/// A refused design protocol request; the host answers with the status and the reason as text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesignRefusal {
    pub status: DesignRefusalStatus,
    pub reason: String,
}

/// The HTTP class of a [`DesignRefusal`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesignRefusalStatus {
    BadRequest,
    Forbidden,
    NotFound,
    Conflict,
    TooLarge,
    Unavailable,
}

impl DesignRefusal {
    fn new(status: DesignRefusalStatus, reason: impl Into<String>) -> Self {
        Self {
            status,
            reason: reason.into(),
        }
    }
}

/// The folder a view's paths are relative to.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ViewRoot {
    /// The registered project's folder.
    Project { project_id: String },
    /// The specification's own folder (standalone or a guest's replica).
    Specification,
}

/// One registered view. Invariant: `design` is relative to `root` and lies inside
/// `specification_folder` when that is set.
#[derive(Debug)]
struct RegisteredView {
    /// The window label whose frames may load it.
    window: String,
    specification_id: String,
    root: ViewRoot,
    /// What a path above the root is: outside the project, or not shared on a guest.
    outside: BlockedReason,
    /// The specification folder relative to the root; `None` when the root is that folder.
    specification_folder: Option<SpecPath>,
    design: SpecPath,
    revision: String,
    /// The design's text when it comes from retained bytes (a local history version or one side
    /// of a proposal that contains the design), read once at registration so the version stays
    /// whole if local history drops it meanwhile; `None` when the design is read from disk.
    recorded_text: Option<Arc<str>>,
    /// The files a proposal view serves from the proposal's side instead of disk; empty for
    /// every other view.
    recorded_files: Arc<[RecordedFile]>,
    /// The agent's private copy of the specification folder an agent-copy view serves the
    /// specification's files from; `None` for every other view.
    agent_copy: Option<Arc<Path>>,
    /// The proposal whose after side a [`DesignViewSource::ProposalAfter`] view shows, so own
    /// changes can refuse a file whose result is on screen (D51); `None` for every other view.
    proposal_after: Option<String>,
    /// The index (0–2) of the alternative a variation view shows; `None` for every other view.
    /// Registration checked that the design's text holds variations.
    variant: Option<usize>,
    /// The start tags of `revision`, which frame messages name places by (REQ-189.2).
    places: ViewPlaces,
    scripts: bool,
    blocked: Vec<BlockedRequest>,
    blocked_count: u32,
    loaded_paths: Vec<String>,
}

/// One start tag of a view's revision: what a checked pick reports about its place.
#[derive(Clone, Debug)]
struct ViewPlace {
    offset: u32,
    /// Lowercase, as the source map records it.
    tag: Box<str>,
    text_only: bool,
}

/// The start tags of a view's revision in source order, kept from registration so a message is
/// checked without reading or parsing the design again.
#[derive(Clone, Debug)]
struct ViewPlaces(Vec<ViewPlace>);

impl ViewPlaces {
    fn of(source_map: &SourceMap<'_>) -> Self {
        Self(
            source_map
                .elements()
                .iter()
                .map(|element| ViewPlace {
                    // The source is at most the text limit, so every offset fits.
                    offset: u32::try_from(element.offset()).unwrap_or(u32::MAX),
                    tag: element.tag().into(),
                    text_only: source_map.holds_only_text(element),
                })
                .collect(),
        )
    }

    /// The start tag at exactly `offset`, or `None` for any other offset (REQ-189.2).
    fn at(&self, offset: u32) -> Option<&ViewPlace> {
        self.0
            .binary_search_by_key(&offset, |place| place.offset)
            .ok()
            .map(|index| &self.0[index])
    }
}

/// One file of a proposal view's side (REQ-186.3): its path relative to the view's root and the
/// retained object holding its bytes on that side, `None` where the file does not exist on that
/// side (an added file before the proposal, a deleted one after it).
#[derive(Debug)]
struct RecordedFile {
    path: SpecPath,
    digest: Option<String>,
}

/// Which side of a proposal a proposal view shows.
#[derive(Clone, Copy, Debug)]
enum ProposalSide {
    Before,
    After,
}

impl ProposalSide {
    /// The entry's object on this side; `None` where the file does not exist on it.
    fn digest(self, entry: crate::review::Entry) -> Option<String> {
        match self {
            Self::Before => entry.before_digest,
            Self::After => entry.after_digest,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Before => "before",
            Self::After => "after",
        }
    }
}

/// The refusal of a frame message naming `offset`, which is not a start tag of the view's
/// revision.
/// The offset of a reported component's place, which must be a start tag like any place the frame
/// names; one that does not fit `u32` (beyond every design) refuses the message `name`.
fn component_offset(
    name: &str,
    component: Option<&DesignPlaceComponent>,
) -> Result<Option<u32>, DesignMessage> {
    component
        .map(|component| {
            u32::try_from(component.offset).map_err(|_| DesignMessage::Rejected {
                name: Some(name.into()),
                reason: "the component's offset is beyond the design".into(),
            })
        })
        .transpose()
}

fn not_a_place(name: &str, offset: u32) -> DesignMessage {
    DesignMessage::Rejected {
        name: Some(name.into()),
        reason: format!("{offset} is not a start tag of the design on screen"),
    }
}

impl RegisteredView {
    fn record_blocked(&mut self, entry: BlockedRequest) {
        self.blocked_count = self.blocked_count.saturating_add(1);
        if self.blocked.len() < MAXIMUM_BLOCKED_ENTRIES as usize && !self.blocked.contains(&entry) {
            self.blocked.push(entry);
        }
    }

    fn record_loaded(&mut self, path: &SpecPath) {
        if self.loaded_paths.len() < MAXIMUM_LOADED_PATHS
            && !self
                .loaded_paths
                .iter()
                .any(|loaded| loaded == path.as_str())
        {
            self.loaded_paths.push(path.as_str().to_owned());
        }
    }

    fn accounting(&self) -> DesignViewAccounting {
        DesignViewAccounting {
            blocked: self.blocked.clone(),
            blocked_count: self.blocked_count,
            loaded_paths: self.loaded_paths.clone(),
        }
    }

    /// Where a `link` message points (REQ-173.6).
    fn resolve_link(&self, view_id: &str, url: &str, kind: &str) -> DesignMessage {
        let link = match kind {
            "fragment" => match url.strip_prefix('#') {
                Some(fragment) => DesignLink::Fragment {
                    fragment: fragment.to_owned(),
                },
                None => {
                    return DesignMessage::Rejected {
                        name: Some("link".into()),
                        reason: "a fragment link does not start with #".into(),
                    };
                }
            },
            "design" => self.design_link(view_id, url),
            _ => match design_protocol::web_link(url) {
                Some(url) => DesignLink::External {
                    url: url.to_owned(),
                },
                None => DesignLink::NotOpenable {
                    url: url.to_owned(),
                },
            },
        };
        DesignMessage::Link { link }
    }

    /// A link on the design origin opens another design of the same specification; anything
    /// else on the origin (another file, a path outside the view) only shows its target.
    fn design_link(&self, view_id: &str, url: &str) -> DesignLink {
        let not_openable = || DesignLink::NotOpenable {
            url: url.to_owned(),
        };
        let (location, fragment) = match url.split_once('#') {
            Some((location, fragment)) => (location, Some(fragment)),
            None => (url, None),
        };
        let location = location.split_once('?').map_or(location, |(path, _)| path);
        let Some(rest) = location
            .strip_prefix('/')
            .and_then(|path| path.strip_prefix(view_id))
            .and_then(|path| path.strip_prefix('/'))
        else {
            return not_openable();
        };
        let Ok(Target::File(path)) = resolve_target(rest, &self.outside) else {
            return not_openable();
        };
        let relative = match &self.specification_folder {
            Some(folder) => below(&path, folder),
            None => Some(path),
        };
        match relative {
            Some(relative) if matches!(files::kind(relative.as_str()), DocumentKind::Design) => {
                DesignLink::Design {
                    relative_path: relative.into_string(),
                    fragment: fragment
                        .filter(|fragment| !fragment.is_empty())
                        .map(str::to_owned),
                }
            }
            _ => not_openable(),
        }
    }
}

/// `path` relative to `folder`, when it lies inside it.
fn below(path: &SpecPath, folder: &SpecPath) -> Option<SpecPath> {
    path.as_str()
        .strip_prefix(folder.as_str())
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(|rest| SpecPath::parse(rest).ok())
}

/// The fields of a view one design protocol request needs, copied out of the registry so no lock
/// is held while files are read.
struct ViewTarget {
    specification_id: String,
    root: ViewRoot,
    outside: BlockedReason,
    design: SpecPath,
    revision: String,
    /// The design's text from retained bytes, which no file on disk may have.
    recorded_text: Option<Arc<str>>,
    recorded_files: Arc<[RecordedFile]>,
    specification_folder: Option<SpecPath>,
    agent_copy: Option<Arc<Path>>,
    variant: Option<usize>,
    scripts: bool,
}

/// The registry of live views, a leaf lock never held across file-system work.
///
/// A poisoned lock is recovered: every operation changes one view in one step, so the map is
/// never left half-changed.
#[derive(Default)]
pub(crate) struct DesignViews {
    views: Mutex<HashMap<String, RegisteredView>>,
}

impl DesignViews {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, RegisteredView>> {
        self.views.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds `view` as `view_id`; a view it replaces (of the same window and design) ends, and its
    /// blocked list carries over. A refusal for too many views leaves the replaced view in place.
    fn insert(
        &self,
        view_id: String,
        mut view: RegisteredView,
        replaces: Option<&ReplacedView>,
    ) -> Result<(), WorkbenchError> {
        let mut views = self.lock();
        let replaced = replaces
            .map(|replaced| &replaced.view_id)
            .filter(|replaced| {
                views.get(*replaced).is_some_and(|old| {
                    old.window == view.window
                        && old.specification_id == view.specification_id
                        && old.design == view.design
                })
            });
        let freed = usize::from(replaced.is_some());
        if views.len() - freed >= MAXIMUM_VIEWS {
            return Err(WorkbenchError::Limit(format!(
                "At most {MAXIMUM_VIEWS} designs can be shown at once. Close some first."
            )));
        }
        if let Some(old) = replaced.and_then(|replaced| views.remove(replaced)) {
            view.blocked = old.blocked;
            view.blocked_count = old.blocked_count;
        }
        if replaces.is_some_and(|replaced| replaced.navigation_blocked) {
            view.record_blocked(BlockedRequest {
                kind: BlockedKind::Navigation,
                url: String::new(),
                reason: BlockedReason::NavigationBlocked,
            });
        }
        views.insert(view_id, view);
        Ok(())
    }

    /// Adds as `copy_id` a view of `to_window` that serves exactly what the view `view_id` of
    /// `window` serves (the same design, revision, source and trust), with empty lists, and returns
    /// the design's URL path with its file name. Refused like [`Self::with_view`] for a view `window` does not have,
    /// and for too many views.
    fn copy(
        &self,
        window: &str,
        view_id: &str,
        to_window: &str,
        copy_id: String,
    ) -> Result<(String, String), WorkbenchError> {
        let mut views = self.lock();
        let view = match views.get(view_id) {
            Some(view) if view.window == window => view,
            _ => {
                return Err(WorkbenchError::NotFound(
                    "This design view has ended. Reload the design.".into(),
                ));
            }
        };
        if views.len() >= MAXIMUM_VIEWS {
            return Err(WorkbenchError::Limit(format!(
                "At most {MAXIMUM_VIEWS} designs can be shown at once. Close some first."
            )));
        }
        let path = view_path(&copy_id, &view.design);
        let file_name = view.design.file_name().to_owned();
        let copy = RegisteredView {
            window: to_window.to_owned(),
            specification_id: view.specification_id.clone(),
            root: view.root.clone(),
            outside: view.outside.clone(),
            specification_folder: view.specification_folder.clone(),
            design: view.design.clone(),
            revision: view.revision.clone(),
            recorded_text: view.recorded_text.clone(),
            recorded_files: Arc::clone(&view.recorded_files),
            agent_copy: view.agent_copy.clone(),
            proposal_after: view.proposal_after.clone(),
            variant: view.variant,
            places: view.places.clone(),
            scripts: view.scripts,
            blocked: Vec::new(),
            blocked_count: 0,
            loaded_paths: Vec::new(),
        };
        views.insert(copy_id, copy);
        Ok((path, file_name))
    }

    /// Runs `action` on the view `view_id` of `window`; an unknown or ended view, or one of
    /// another window, is refused (REQ-189.4).
    fn with_view<T>(
        &self,
        window: &str,
        view_id: &str,
        action: impl FnOnce(&mut RegisteredView) -> T,
    ) -> Result<T, WorkbenchError> {
        match self.lock().get_mut(view_id) {
            Some(view) if view.window == window => Ok(action(view)),
            _ => Err(WorkbenchError::NotFound(
                "This design view has ended. Reload the design.".into(),
            )),
        }
    }

    fn target(&self, window: &str, view_id: &str) -> Result<ViewTarget, DesignRefusal> {
        self.with_view(window, view_id, |view| ViewTarget {
            specification_id: view.specification_id.clone(),
            root: view.root.clone(),
            outside: view.outside.clone(),
            design: view.design.clone(),
            revision: view.revision.clone(),
            recorded_text: view.recorded_text.clone(),
            recorded_files: Arc::clone(&view.recorded_files),
            specification_folder: view.specification_folder.clone(),
            agent_copy: view.agent_copy.clone(),
            variant: view.variant,
            scripts: view.scripts,
        })
        .map_err(|_| {
            DesignRefusal::new(
                DesignRefusalStatus::NotFound,
                "There is no such design view.",
            )
        })
    }

    /// Records on the view, if it is still registered; a view that ended meanwhile has no list
    /// left to add to.
    fn update(&self, view_id: &str, action: impl FnOnce(&mut RegisteredView)) {
        if let Some(view) = self.lock().get_mut(view_id) {
            action(view);
        }
    }

    fn end(&self, window: &str, view_id: &str) {
        let mut views = self.lock();
        if views.get(view_id).is_some_and(|view| view.window == window) {
            views.remove(view_id);
        }
    }

    fn end_window(&self, window: &str) {
        self.lock().retain(|_, view| view.window != window);
    }

    /// The proposals whose after side a registered view of any window shows for the design
    /// `screen` (specification-relative) of `specification_id` (SPEC-024 D51).
    pub(crate) fn proposals_after(&self, specification_id: &str, screen: &SpecPath) -> Vec<String> {
        self.lock()
            .values()
            .filter(|view| {
                view.specification_id == specification_id
                    && match &view.specification_folder {
                        Some(folder) => below(&view.design, folder).as_ref() == Some(screen),
                        None => &view.design == screen,
                    }
            })
            .filter_map(|view| view.proposal_after.clone())
            .collect()
    }
}

/// What a request path below a view's prefix names.
#[derive(Debug, PartialEq, Eq)]
enum Target {
    Probe,
    /// A path relative to the view's root.
    File(SpecPath),
}

/// A refused request path: why, and how to list it.
#[derive(Debug, PartialEq, Eq)]
struct RefusedPath {
    reason: BlockedReason,
    display: String,
}

/// Classifies `rest`, the percent-encoded request path after `/<view id>/`. `outside` is what a
/// path above the root is for this view.
///
/// A name like `NODE_M~1` (`~` and a digit) is refused as an invalid path: on Windows it may be
/// the 8.3 short name of a skipped folder (`node_modules`), which the skipped-name check would
/// not recognise.
fn resolve_target(rest: &str, outside: &BlockedReason) -> Result<Target, RefusedPath> {
    if rest == PROBE_PATH {
        return Ok(Target::Probe);
    }
    let refused = |reason: BlockedReason, display: String| RefusedPath { reason, display };
    let raw_display = || truncated(rest, MAXIMUM_URL_BYTES as usize);
    if rest.len() > MAXIMUM_REQUEST_PATH_BYTES {
        return Err(refused(BlockedReason::InvalidPath, raw_display()));
    }
    let mut names = Vec::new();
    for segment in rest.split('/') {
        let Some(Ok(name)) = percent_decode(segment) else {
            return Err(refused(BlockedReason::InvalidPath, raw_display()));
        };
        let plain = !name.is_empty()
            && name != "."
            && name != ".."
            && !name
                .chars()
                .any(|c| matches!(c, '/' | '\\' | ':') || c.is_control())
            && !may_be_short_name(&name);
        if !plain {
            return Err(refused(BlockedReason::InvalidPath, raw_display()));
        }
        names.push(name);
    }
    let padding = names
        .iter()
        .take(ROOT_PADDING)
        .take_while(|name| *name == ROOT_PADDING_NAME)
        .count();
    let below_root = &names[padding..];
    if padding < ROOT_PADDING {
        let display = format!(
            "{}{}",
            "../".repeat(ROOT_PADDING - padding),
            below_root.join("/")
        );
        return Err(refused(
            outside.clone(),
            truncated(&display, MAXIMUM_URL_BYTES as usize),
        ));
    }
    let display = truncated(&below_root.join("/"), MAXIMUM_URL_BYTES as usize);
    if below_root.is_empty() {
        return Err(refused(BlockedReason::InvalidPath, raw_display()));
    }
    if below_root
        .iter()
        .any(|name| files::skipped_ignoring_case(name))
    {
        return Err(refused(BlockedReason::Skipped, display));
    }
    SpecPath::parse(&below_root.join("/"))
        .map(Target::File)
        .map_err(|_| refused(BlockedReason::InvalidPath, display))
}

/// Whether `name` has the shape of a Windows 8.3 short name's tail: `~` followed by a digit.
fn may_be_short_name(name: &str) -> bool {
    name.as_bytes()
        .windows(2)
        .any(|pair| pair[0] == b'~' && pair[1].is_ascii_digit())
}

/// At most `limit` bytes of `text`, cut at a character boundary.
fn truncated(text: &str, limit: usize) -> String {
    let mut end = text.len().min(limit);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// The URL path of `design` (relative to the root) in view `view_id`.
fn view_path(view_id: &str, design: &SpecPath) -> String {
    let mut path = format!("/{view_id}/");
    for _ in 0..ROOT_PADDING {
        path.push_str(ROOT_PADDING_NAME);
        path.push('/');
    }
    path.push_str(&encode_path(design.as_str()));
    path
}

/// The media type a served file is answered with; the host adds `nosniff`, so an unknown type is
/// never guessed into something executable.
fn media_type(path: &SpecPath) -> &'static str {
    let extension = path
        .file_name()
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    match extension.as_deref() {
        Some("css") => "text/css; charset=utf-8",
        Some("js" | "mjs" | "cjs") => "text/javascript; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("ico") => "image/x-icon",
        Some("bmp") => "image/bmp",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("ogg") => "audio/ogg",
        Some("txt" | "md") => "text/plain; charset=utf-8",
        Some("csv") => "text/csv; charset=utf-8",
        Some("xml") => "application/xml",
        _ => "application/octet-stream",
    }
}

/// The kind of a `blocked` entry the probe reported.
fn reported_kind(kind: &str) -> BlockedKind {
    match kind {
        "script" => BlockedKind::Script,
        "style" => BlockedKind::Style,
        "font" => BlockedKind::Font,
        "image" => BlockedKind::Image,
        "media" => BlockedKind::Media,
        "connection" => BlockedKind::Connection,
        "frame" => BlockedKind::Frame,
        "form" => BlockedKind::Form,
        "worker" => BlockedKind::Worker,
        _ => BlockedKind::Other,
    }
}

/// A fresh view id: 128 bits from the system's secure random source.
fn new_view_id() -> Result<String, WorkbenchError> {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut bytes = [0u8; VIEW_ID_LENGTH / 2];
    SystemRandom::new().fill(&mut bytes).map_err(|_| {
        WorkbenchError::Unavailable("The system's random source is not available.".into())
    })?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The bytes of `relative` below `root` as design text: verified, UTF-8 and without null bytes.
fn read_design_text(
    root: &std::fs::File,
    relative: &SpecPath,
    cancellation: &Cancellation,
) -> Result<(String, String), WorkbenchError> {
    let verified = files::read_verified_file_with_cancellation(
        root,
        relative,
        files::TEXT_LIMIT,
        cancellation,
    )?;
    design_text(verified.bytes)
}

/// A design's text and revision from its bytes, which must be UTF-8 text without null bytes.
pub(super) fn design_text(bytes: Vec<u8>) -> Result<(String, String), WorkbenchError> {
    if bytes.contains(&0) {
        return Err(WorkbenchError::InvalidEncoding(
            "Binary null bytes cannot be shown as a design.".into(),
        ));
    }
    let revision = files::digest(&bytes);
    let text = String::from_utf8(bytes)
        .map_err(|_| WorkbenchError::InvalidEncoding("The design is not UTF-8 text.".into()))?;
    Ok((text, revision))
}

/// The refusal for a failed read of `path`, listed on the view (cancellation is not).
fn refused_read(
    refuse: &impl Fn(BlockedKind, BlockedReason, String, DesignRefusalStatus, &str) -> DesignRefusal,
    path: SpecPath,
    error: WorkbenchError,
) -> DesignRefusal {
    let (reason, status, text) = match error {
        WorkbenchError::Cancelled(message) => {
            return DesignRefusal::new(DesignRefusalStatus::Unavailable, message);
        }
        WorkbenchError::NotFound(_) => (
            BlockedReason::Missing,
            DesignRefusalStatus::NotFound,
            "There is no such file.",
        ),
        WorkbenchError::Limit(_) => (
            BlockedReason::TooLarge,
            DesignRefusalStatus::TooLarge,
            "The file is larger than 20 MiB.",
        ),
        WorkbenchError::Conflict(_) => (
            BlockedReason::Changed,
            DesignRefusalStatus::Conflict,
            "The file changed while it was read.",
        ),
        _ => (
            BlockedReason::Unreadable,
            DesignRefusalStatus::Forbidden,
            "The file is not an ordinary readable file.",
        ),
    };
    refuse(BlockedKind::File, reason, path.into_string(), status, text)
}

/// Where a specification's views are rooted, and whether they run scripts.
struct Placement {
    root: ViewRoot,
    outside: BlockedReason,
    specification_folder: Option<SpecPath>,
    scripts: bool,
}

impl Workbench {
    /// Registers a view of a design for the frames of `window` (design §4). `design_origin` is the
    /// engine's design protocol origin, which the returned URL starts with.
    ///
    /// The design must be a `.html`/`.htm` path of the specification. A live view needs the file
    /// in the specification's inventory with the saved bytes still at `expected_revision`
    /// ([`WorkbenchError::Conflict`] otherwise). A history view shows one side of a kept entry of
    /// this design (the file must still be in the inventory) and is refused as
    /// `NoLongerInHistory` or `VersionMissing` when the entry or its bytes are gone; its other
    /// files are the live ones. A proposal view (REQ-186.3) shows one side of a retained proposal
    /// of this specification, in any status: files the proposal contains are served from its
    /// recorded bytes of that side, the rest from disk; a design the proposal does not contain is
    /// read from disk like a live view at its current revision, and a design that does not exist
    /// on the side shown (an added design before, a deleted one after) is refused as
    /// [`WorkbenchError::NotFound`]. An agent-copy view reads the design from the run's private
    /// copy (it may be one the agent added) and is refused as [`WorkbenchError::Unavailable`]
    /// unless a look of the run's agent is pending, so the copy is shown to that look
    /// only. A `variant` shows one alternative of the design's variation markup (design §19) and is
    /// refused as [`WorkbenchError::InvalidInput`] for a number other than 1–3 or a design without
    /// valid markup ("No variations found"). Scripts run unless the
    /// project is not trusted (D24), for every source alike. Reads the design once and writes
    /// nothing.
    pub fn register_design_view(
        &self,
        window: &str,
        design_origin: &str,
        request: DesignViewRequest,
        cancellation: &Cancellation,
    ) -> Result<DesignView, WorkbenchError> {
        let in_specification = SpecPath::parse(&request.relative_path)?;
        if !matches!(files::kind(in_specification.as_str()), DocumentKind::Design) {
            return Err(WorkbenchError::InvalidInput(
                "Only an HTML file can be shown as a design.".into(),
            ));
        }
        let variant = match &request.source {
            DesignViewSource::AgentCopy { variant, .. }
            | DesignViewSource::ProposalAfter { variant, .. } => {
                variant.map(variations::variant_index).transpose()?
            }
            _ => None,
        };
        let proposal = match &request.source {
            DesignViewSource::ProposalBefore { proposal_id } => {
                Some((proposal_id, ProposalSide::Before))
            }
            DesignViewSource::ProposalAfter { proposal_id, .. } => {
                Some((proposal_id, ProposalSide::After))
            }
            DesignViewSource::Live { .. }
            | DesignViewSource::HistoryVersion { .. }
            | DesignViewSource::AgentCopy { .. } => None,
        };
        let placement = self.design_placement(&request.specification_id)?;
        let specification_root = self.core.specification_root(&request.specification_id)?;
        let in_root = |path: &SpecPath| match &placement.specification_folder {
            Some(folder) => folder.join_path(path),
            None => path.clone(),
        };
        let in_inventory = || match files::inventory_entry(
            &specification_root,
            &in_specification,
            cancellation,
        )? {
            Some(_) => Ok(()),
            None => Err(WorkbenchError::Unavailable(
                "The design is outside this specification inventory.".into(),
            )),
        };
        let read_from_disk = || {
            in_inventory()?;
            read_design_text(&specification_root, &in_specification, cancellation)
        };
        let mut recorded_files = Vec::new();
        let mut agent_copy = None;
        let (text, revision, recorded_text) = match (&request.source, proposal) {
            (_, Some((proposal_id, side))) => {
                let (specification_id, entries) = self.proposal_entries(proposal_id)?;
                if specification_id != request.specification_id {
                    return Err(WorkbenchError::InvalidInput(
                        "The proposal belongs to another specification.".into(),
                    ));
                }
                let case = files::name_case(&specification_root)?;
                let mut design_digest = None;
                for entry in entries {
                    let path = SpecPath::parse(&entry.relative_path)?;
                    let digest = side.digest(entry);
                    if path.same_entry(&in_specification, case) {
                        design_digest = Some(digest.clone());
                    }
                    recorded_files.push(RecordedFile {
                        path: in_root(&path),
                        digest,
                    });
                }
                match design_digest {
                    Some(Some(digest)) => {
                        let bytes = crate::review::read_object(self.core.directory(), &digest)?;
                        let (text, revision) = design_text(bytes)?;
                        let recorded = Arc::<str>::from(text.as_str());
                        (text, revision, Some(recorded))
                    }
                    Some(None) => {
                        return Err(WorkbenchError::NotFound(format!(
                            "The design does not exist {} this proposal.",
                            side.name()
                        )));
                    }
                    None => {
                        let (text, revision) = read_from_disk()?;
                        (text, revision, None)
                    }
                }
            }
            (DesignViewSource::HistoryVersion { entry_id, side }, None) => {
                in_inventory()?;
                let (_, bytes) = self.history_version(
                    &request.specification_id,
                    in_specification.as_str(),
                    *entry_id,
                    *side,
                )?;
                let (text, revision) = design_text(bytes)?;
                let recorded = Arc::<str>::from(text.as_str());
                (text, revision, Some(recorded))
            }
            (DesignViewSource::AgentCopy { run_id, .. }, None) => {
                let folder = self.agent_copy_folder(run_id, &request.specification_id)?;
                let copy = files::open_root(&folder, None)?;
                let (text, revision) = read_design_text(&copy, &in_specification, cancellation)?;
                agent_copy = Some(Arc::<Path>::from(folder));
                let recorded = Arc::<str>::from(text.as_str());
                (text, revision, Some(recorded))
            }
            (DesignViewSource::Live { expected_revision }, None) => {
                let (text, revision) = read_from_disk()?;
                if &revision != expected_revision {
                    return Err(WorkbenchError::Conflict(
                        "The design changed after it was read. Reload it.".into(),
                    ));
                }
                (text, revision, None)
            }
            (
                DesignViewSource::ProposalBefore { .. } | DesignViewSource::ProposalAfter { .. },
                None,
            ) => {
                unreachable!("a proposal view names its proposal")
            }
        };
        let source_map = SourceMap::parse(&text)
            .map_err(|error| WorkbenchError::InvalidInput(error.to_string()))?;
        if variant.is_some()
            && !matches!(
                variations::check(&source_map),
                VariationShape::Variations(_)
            )
        {
            return Err(WorkbenchError::InvalidInput(format!(
                "{NO_VARIATIONS_FOUND}."
            )));
        }
        let declared_viewport_width = source_map.declared_viewport_width();
        let places = ViewPlaces::of(&source_map);
        let design = in_root(&in_specification);
        let proposal_after = match &request.source {
            DesignViewSource::ProposalAfter { proposal_id, .. } => Some(proposal_id.clone()),
            _ => None,
        };
        let view_id = new_view_id()?;
        let url = format!("{design_origin}{}", view_path(&view_id, &design));
        self.core.design_views().insert(
            view_id.clone(),
            RegisteredView {
                window: window.to_owned(),
                specification_id: request.specification_id,
                root: placement.root,
                outside: placement.outside,
                specification_folder: placement.specification_folder,
                design,
                revision: revision.clone(),
                recorded_text,
                recorded_files: recorded_files.into(),
                agent_copy,
                proposal_after,
                variant,
                places,
                scripts: placement.scripts,
                blocked: Vec::new(),
                blocked_count: 0,
                loaded_paths: Vec::new(),
            },
            request.replaces.as_ref(),
        )?;
        Ok(DesignView {
            view_id,
            url,
            revision,
            scripts: placement.scripts,
            declared_viewport_width,
        })
    }

    /// Registers for `to_window` a copy of the view `view_id` of `window`: the same design at the
    /// same revision from the same source, under its own id and URL on `design_origin`, so another
    /// window can load the shown design as a page of its own (an export or print, SPEC-034 D9).
    /// The copy ends with its window or [`Self::end_design_view`] like any view; the original is
    /// unchanged. Errors: [`WorkbenchError::NotFound`] when `window` has no such view,
    /// [`WorkbenchError::Limit`] when too many views are registered. Reads and writes nothing.
    pub fn copy_design_view(
        &self,
        window: &str,
        view_id: &str,
        to_window: &str,
        design_origin: &str,
    ) -> Result<DesignViewCopy, WorkbenchError> {
        let copy_id = new_view_id()?;
        let (path, file_name) =
            self.core
                .design_views()
                .copy(window, view_id, to_window, copy_id.clone())?;
        Ok(DesignViewCopy {
            url: format!("{design_origin}{path}"),
            view_id: copy_id,
            file_name,
        })
    }

    /// Ends the view `view_id` of `window` when its frame closes. Ending a view that already
    /// ended (or never existed for this window) changes nothing; another window's view is never
    /// touched.
    pub fn end_design_view(&self, window: &str, view_id: &str) {
        self.core.design_views().end(window, view_id);
    }

    /// Ends every view of `window`, when the window closes.
    pub fn end_design_views_of_window(&self, window: &str) {
        self.core.design_views().end_window(window);
    }

    /// Validates an envelope the frame of view `view_id` posted (REQ-189.1) and resolves it
    /// against the view: a `ready` must name this view, `blocked` entries are added to the view's
    /// list, a `link` is resolved to a design of the specification or an external page, every
    /// offset a `hover`, `pick` or `boxes` names must be a start tag of the view's revision
    /// (REQ-189.2; a pick also gets the place's tag and whether it holds only text, and its place
    /// reason must fit), and keys that write are dropped (D50). `tool_active` is the interface's
    /// own tool state. The interface calls this only for messages whose source is that frame's
    /// window and acts only on the view state returned. An unknown or ended view is refused with
    /// [`WorkbenchError::NotFound`].
    pub fn check_design_message(
        &self,
        window: &str,
        view_id: &str,
        envelope: &serde_json::Value,
        tool_active: bool,
    ) -> Result<DesignMessage, WorkbenchError> {
        let parsed = design_protocol::parse_frame_message(envelope, tool_active);
        self.core.design_views().with_view(window, view_id, |view| {
            if !view.scripts {
                return DesignMessage::Rejected {
                    name: None,
                    reason: "the view runs no scripts, so its frame posts no messages".into(),
                };
            }
            match parsed {
                FrameMessage::Ready {
                    view_id: sent,
                    width,
                    height,
                    fonts_ready,
                } => {
                    if sent == view_id {
                        DesignMessage::Ready {
                            width,
                            height,
                            fonts_ready,
                        }
                    } else {
                        DesignMessage::Rejected {
                            name: Some("ready".into()),
                            reason: "it names another view".into(),
                        }
                    }
                }
                FrameMessage::Blocked(entries) => {
                    for entry in entries {
                        view.record_blocked(BlockedRequest {
                            kind: reported_kind(&entry.kind),
                            url: entry.url,
                            reason: BlockedReason::Policy {
                                directive: entry.directive,
                            },
                        });
                    }
                    DesignMessage::Blocked {
                        listed: view.blocked.len() as u32,
                        count: view.blocked_count,
                    }
                }
                FrameMessage::Key(key) => DesignMessage::Key {
                    key: key.key,
                    code: key.code,
                    shift: key.shift,
                    alt: key.alt,
                    control: key.control,
                    meta: key.meta,
                },
                FrameMessage::Link { url, kind } => view.resolve_link(view_id, &url, &kind),
                FrameMessage::Hover {
                    offset,
                    bounds,
                    component,
                } => match (offset, component_offset("hover", component.as_ref())) {
                    (_, Err(rejected)) => rejected,
                    (Some(offset), _) if view.places.at(offset).is_none() => {
                        not_a_place("hover", offset)
                    }
                    (_, Ok(Some(offset))) if view.places.at(offset).is_none() => {
                        not_a_place("hover", offset)
                    }
                    _ => DesignMessage::Hover {
                        offset,
                        bounds,
                        component,
                    },
                },
                FrameMessage::Pick(pick) => match (
                    view.places.at(pick.offset),
                    component_offset("pick", pick.component.as_ref()),
                ) {
                    (_, Err(rejected)) => rejected,
                    (Some(_), Ok(Some(offset))) if view.places.at(offset).is_none() => {
                        not_a_place("pick", offset)
                    }
                    (Some(place), _) => match pick.checked(&place.tag, place.text_only) {
                        Ok(pick) => DesignMessage::Pick {
                            pick: Box::new(pick),
                        },
                        Err(reason) => DesignMessage::Rejected {
                            name: Some("pick".into()),
                            reason,
                        },
                    },
                    (None, _) => not_a_place("pick", pick.offset),
                },
                FrameMessage::Clear { shift } => DesignMessage::Clear { shift },
                FrameMessage::Boxes(places) => match places
                    .iter()
                    .find(|place| view.places.at(place.offset).is_none())
                {
                    Some(place) => not_a_place("boxes", place.offset),
                    None => DesignMessage::Boxes { places },
                },
                FrameMessage::Scroll { x, y } => DesignMessage::Scroll { x, y },
                FrameMessage::StepBoxes(steps) => DesignMessage::StepBoxes { steps },
                FrameMessage::StepClicked(step) => DesignMessage::StepClicked { step },
                FrameMessage::Drag {
                    area,
                    done,
                    cancelled,
                    shift,
                } => DesignMessage::Drag {
                    area,
                    done,
                    cancelled,
                    shift,
                },
                FrameMessage::Missed => DesignMessage::Missed {},
                FrameMessage::Dropped { name, reason } => DesignMessage::Dropped { name, reason },
                FrameMessage::Rejected { name, reason } => DesignMessage::Rejected { name, reason },
            }
        })
    }

    /// What view `view_id` of `window` blocked and loaded so far (design §8 sends both with a
    /// design request).
    pub fn design_view_accounting(
        &self,
        window: &str,
        view_id: &str,
    ) -> Result<DesignViewAccounting, WorkbenchError> {
        self.core
            .design_views()
            .with_view(window, view_id, |view| view.accounting())
    }

    /// The specification view `view_id` of `window` belongs to, the specification-relative path
    /// of its design and what it blocked and loaded, so a design request can tie each view to one
    /// of its places' screens.
    pub(crate) fn design_view_screen(
        &self,
        window: &str,
        view_id: &str,
    ) -> Result<(String, SpecPath, DesignViewAccounting), WorkbenchError> {
        let (specification_id, screen, accounting) =
            self.core
                .design_views()
                .with_view(window, view_id, |view| {
                    let screen = match &view.specification_folder {
                        Some(folder) => below(&view.design, folder),
                        None => Some(view.design.clone()),
                    };
                    (view.specification_id.clone(), screen, view.accounting())
                })?;
        // Registration puts every design inside its specification folder.
        let screen = screen.ok_or_else(|| {
            WorkbenchError::RecoveryRequired("A design view lies outside its specification.".into())
        })?;
        Ok((specification_id, screen, accounting))
    }

    /// Answers one design protocol request of a frame of `window`: `request_path` is the
    /// request's percent-encoded URL path (`/<view id>/…`) and `fetch_destination` its
    /// `Sec-Fetch-Dest` header. Serves the design's served copy, another file of the view's root,
    /// the probe (scripts only), or 204 for a navigation; every refusal of a path of a known view
    /// is listed on that view. Reads files only; writes nothing.
    pub fn design_resource(
        &self,
        window: &str,
        request_path: &str,
        fetch_destination: Option<&str>,
        cancellation: &Cancellation,
    ) -> Result<DesignServed, DesignRefusal> {
        let not_found = || {
            DesignRefusal::new(
                DesignRefusalStatus::NotFound,
                "There is no such design view.",
            )
        };
        let (view_id, rest) = request_path
            .strip_prefix('/')
            .and_then(|path| path.split_once('/'))
            .ok_or_else(not_found)?;
        if view_id.len() != VIEW_ID_LENGTH {
            return Err(not_found());
        }
        let views = self.core.design_views();
        let view = views.target(window, view_id)?;
        let unavailable = |error: WorkbenchError| {
            DesignRefusal::new(
                DesignRefusalStatus::Unavailable,
                crate::WorkbenchFailure::from(&error).message,
            )
        };
        // Trust is read again: a project that stopped being trusted gets no script, and its views
        // keep none, so their frames' messages are refused too.
        let scripts = view.scripts
            && self
                .specification_trusted(&view.specification_id)
                .map_err(unavailable)?;
        if view.scripts && !scripts {
            views.update(view_id, |registered| registered.scripts = false);
        }
        let refuse = |kind: BlockedKind,
                      reason: BlockedReason,
                      url: String,
                      status: DesignRefusalStatus,
                      text: &str| {
            views.update(view_id, |registered| {
                registered.record_blocked(BlockedRequest { kind, url, reason });
            });
            DesignRefusal::new(status, text)
        };
        let path = match resolve_target(rest, &view.outside) {
            Ok(Target::Probe) if scripts => {
                return Ok(DesignServed {
                    scripts: true,
                    body: DesignBody::Probe,
                });
            }
            Ok(Target::Probe) => {
                return Err(DesignRefusal::new(
                    DesignRefusalStatus::NotFound,
                    "This view runs no scripts.",
                ));
            }
            Ok(Target::File(path)) => path,
            Err(RefusedPath { reason, display }) => {
                let status = match reason {
                    BlockedReason::InvalidPath => DesignRefusalStatus::BadRequest,
                    _ => DesignRefusalStatus::Forbidden,
                };
                return Err(refuse(
                    BlockedKind::File,
                    reason,
                    display,
                    status,
                    "The design may not load this file.",
                ));
            }
        };
        let root = self
            .open_view_root(&view.root, &view.specification_id)
            .map_err(unavailable)?;
        let case = files::name_case(&root).map_err(unavailable)?;
        let served = |body| DesignServed { scripts, body };
        if path.same_entry(&view.design, case) {
            let read = match &view.recorded_text {
                Some(text) => Ok((text.to_string(), view.revision.clone())),
                None => read_design_text(&root, &path, cancellation),
            };
            return match read {
                Ok((text, revision)) if revision == view.revision => {
                    let source_map = SourceMap::parse(&text).map_err(|error| {
                        DesignRefusal::new(DesignRefusalStatus::TooLarge, error.to_string())
                    })?;
                    let probe = if scripts {
                        Some(
                            ProbeScript::new(&format!("/{view_id}/{PROBE_PATH}"))
                                .expect("a view id and the probe path form a plain path"),
                        )
                    } else {
                        None
                    };
                    let document = match (view.variant, variations::check(&source_map)) {
                        (Some(index), VariationShape::Variations(shown)) => {
                            shown.served_copy(&source_map, index, probe.as_ref())
                        }
                        (Some(_), VariationShape::NotVariations) => {
                            unreachable!("a variation view's revision was checked at registration")
                        }
                        (None, _) => source_map.served_copy(probe.as_ref()),
                    };
                    Ok(served(DesignBody::Document(document)))
                }
                Ok(_) => Err(refuse(
                    BlockedKind::File,
                    BlockedReason::Changed,
                    path.into_string(),
                    DesignRefusalStatus::Conflict,
                    "The design changed after it was shown. Reload it.",
                )),
                Err(error) => Err(refused_read(&refuse, path, error)),
            };
        }
        let navigation = matches!(files::kind(path.as_str()), DocumentKind::Design)
            || fetch_destination.is_some_and(|destination| {
                NAVIGATION_DESTINATIONS
                    .iter()
                    .any(|navigation| destination.eq_ignore_ascii_case(navigation))
            });
        if navigation {
            views.update(view_id, |registered| {
                registered.record_blocked(BlockedRequest {
                    kind: BlockedKind::Navigation,
                    url: path.into_string(),
                    reason: BlockedReason::NavigationBlocked,
                });
            });
            return Ok(served(DesignBody::NoContent));
        }
        // A file inside the specification folder of an agent-copy view comes from the agent's
        // copy; a file a proposal view's proposal contains from its recorded side (REQ-186.3).
        let in_copy = view.agent_copy.as_ref().and_then(|copy| {
            let relative = match &view.specification_folder {
                Some(folder) => below(&path, folder)?,
                None => path.clone(),
            };
            Some((copy, relative))
        });
        let recorded = view
            .recorded_files
            .iter()
            .find(|recorded| path.same_entry(&recorded.path, case));
        let read = match (in_copy, recorded) {
            (Some((copy, relative)), _) => files::open_root(copy, None).and_then(|copy| {
                files::read_verified_file_with_cancellation(
                    &copy,
                    &relative,
                    files::ASSET_LIMIT,
                    cancellation,
                )
                .map(|verified| verified.bytes)
            }),
            (
                None,
                Some(RecordedFile {
                    digest: Some(digest),
                    ..
                }),
            ) => crate::review::read_object(self.core.directory(), digest),
            (None, Some(RecordedFile { digest: None, .. })) => Err(WorkbenchError::NotFound(
                "The file does not exist on this side of the proposal.".into(),
            )),
            (None, None) => files::read_verified_file_with_cancellation(
                &root,
                &path,
                files::ASSET_LIMIT,
                cancellation,
            )
            .map(|verified| verified.bytes),
        };
        match read {
            Ok(bytes) => {
                views.update(view_id, |registered| registered.record_loaded(&path));
                Ok(served(DesignBody::File {
                    bytes,
                    media_type: media_type(&path),
                }))
            }
            Err(error) => Err(refused_read(&refuse, path, error)),
        }
    }

    /// The root a specification's views read from (D18, D29) and whether they run scripts (D24).
    fn design_placement(&self, specification_id: &str) -> Result<Placement, WorkbenchError> {
        let catalog = self.core.catalog();
        let row = crate::specification(&catalog, specification_id)?;
        let shared = matches!(
            replica::authority(&*self.core.reads()?, specification_id)?,
            Authority::Replica { .. }
        );
        let scripts = self.specification_trusted(specification_id)?;
        if shared {
            return Ok(Placement {
                root: ViewRoot::Specification,
                outside: BlockedReason::NotShared,
                specification_folder: None,
                scripts,
            });
        }
        match &row.project_id {
            Some(project_id) => {
                let project = crate::project(&catalog, project_id)?;
                let folder =
                    files::spec_path_below(Path::new(&project.path), Path::new(&row.path))?;
                Ok(Placement {
                    root: ViewRoot::Project {
                        project_id: project_id.clone(),
                    },
                    outside: BlockedReason::OutsideProject,
                    specification_folder: Some(folder),
                    scripts,
                })
            }
            None => Ok(Placement {
                root: ViewRoot::Specification,
                outside: BlockedReason::OutsideProject,
                specification_folder: None,
                scripts,
            }),
        }
    }

    /// The working folder of run `run_id` (its private copy of the specification folder, or the
    /// folder itself for an in-place turn), while a look of its agent is pending
    /// (`look::Looks::folder`). Errors: `Unavailable` when no look of the run is pending,
    /// `InvalidInput` when the run belongs to another specification.
    fn agent_copy_folder(
        &self,
        run_id: &str,
        specification_id: &str,
    ) -> Result<PathBuf, WorkbenchError> {
        self.core
            .design_looks()
            .folder(run_id, specification_id, NOT_LOOKING)
    }

    /// Whether the project of `specification_id` is marked trusted (D24), read now.
    fn specification_trusted(&self, specification_id: &str) -> Result<bool, WorkbenchError> {
        match projects::require_trusted_specification(&*self.core.reads()?, specification_id) {
            Ok(()) => Ok(true),
            Err(WorkbenchError::ProjectNotTrusted(_)) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Opens a view's root with its recorded identity, so a replaced folder is refused.
    fn open_view_root(
        &self,
        root: &ViewRoot,
        specification_id: &str,
    ) -> Result<std::fs::File, WorkbenchError> {
        match root {
            ViewRoot::Project { project_id } => {
                let project = crate::project(&self.core.catalog(), project_id)?;
                let identity = storage::project_identity(&*self.core.reads()?, project_id)?;
                files::open_root(Path::new(&project.path), Some(&identity))
            }
            ViewRoot::Specification => self.core.specification_root(specification_id),
        }
    }
}

#[cfg(test)]
#[path = "views_tests.rs"]
mod tests;
