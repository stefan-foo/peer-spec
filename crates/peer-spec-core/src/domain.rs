//! Values crossing the workbench boundary. Canonical identity remains independent of display paths.
use serde::{Deserialize, Serialize};

/// A stable catalog view; unavailable specifications retain their local identities.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CatalogSnapshot {
    pub projects: Vec<ProjectRow>,
    pub standalone_specs: Vec<SpecificationRow>,
}

/// A registered project and its configured discovery scope.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProjectRow {
    pub id: String,
    pub label: String,
    pub path: String,
    pub roots: Vec<String>,
    pub specifications: Vec<SpecificationRow>,
    pub warnings: Vec<String>,
    /// Monotonic lifecycle revision; mutations must name the displayed generation.
    pub catalog_generation: u64,
    /// Whether agents and network Git may run for this project's specifications (D39).
    pub trust: ProjectTrust,
    /// The specification of this project the person chose as its design system (SPEC-024 D56),
    /// whose `tokens.css`, `components.js` and `gallery.html` other specifications' screens link.
    pub design_system: Option<String>,
}

/// The user's answer to "Do you trust the files in this folder?" for one project (D39).
///
/// The core owns it and enforces it where agent runs, refinement, editing jobs and user-started
/// network Git operations start; interfaces only ask and display. An untrusted project stays
/// readable: reading, rendering and passive Git inspection are unaffected. Stored as the variant
/// name in `projects.trust`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ProjectTrust {
    Trusted,
    Untrusted,
}

/// A catalog identity that survives temporary source unavailability.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SpecificationRow {
    pub id: String,
    pub project_id: Option<String>,
    pub title: String,
    pub path: String,
    pub relative_path: String,
    pub available: bool,
    /// Latest observed subtree modification time in Unix seconds; absent until scanned.
    pub modified_at: Option<i64>,
    /// Latest committed comment, correction, agent reply or resolution event, in UTC.
    pub last_activity_at: Option<String>,
}

/// Supported presentation kinds; unsupported files remain explicit inventory entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DocumentKind {
    Markdown,
    Image,
    Unsupported,
    SourceText,
    /// An HTML design (`.html`, `.htm`): UTF-8 text edited by agents and shown as a design.
    Design,
    /// A canvas (`.canvas`, JSON Canvas 1.0) arranging a specification's designs as screens.
    Canvas,
}

impl DocumentKind {
    /// Whether the file is UTF-8 text that is read, anchored, derived into proposals and edited
    /// as bytes: Markdown, source text, designs and canvases. Images and unsupported files are
    /// not.
    pub fn is_text(self) -> bool {
        matches!(
            self,
            Self::Markdown | Self::SourceText | Self::Design | Self::Canvas
        )
    }
}

/// A regular file in the bounded specification inventory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DocumentEntry {
    pub relative_path: String,
    pub title: String,
    pub kind: DocumentKind,
    pub size: u64,
    /// The extension viewer that draws this file when an enabled extension claims its suffix
    /// (`kind` is then source text); `None` for every other file.
    pub viewer: Option<crate::plugins::PluginViewer>,
}

/// The documents of a specification and a warning naming each entry that was skipped.
/// The desktop interface reads it (`document_inventory`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DocumentInventory {
    pub entries: Vec<DocumentEntry>,
    pub warnings: Vec<String>,
}

/// Exact saved UTF-8 document source and its escaped presentation, bound to a byte digest.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DocumentSnapshot {
    pub specification_id: String,
    pub relative_path: String,
    pub source: String,
    pub html: String,
    pub revision: String,
    pub outline: Vec<OutlineEntry>,
    pub source_spans: Vec<SourceSpan>,
    /// The extension viewer that draws this file when an enabled extension claims its suffix
    /// (the file is then read as source text); `None` for every other file.
    pub viewer: Option<crate::plugins::PluginViewer>,
}

/// A renderer location is either text with UTF-16 endpoints or a complete diagram source block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SourceSpanKind {
    Text,
    Diagram,
}

/// App-generated source map; its index is valid only for this exact document revision.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SourceSpan {
    pub start_utf8: u64,
    pub end_utf8: u64,
    pub text: String,
    pub kind: SourceSpanKind,
}

/// Untrusted renderer endpoints; the core resolves them against a freshly verified source map.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RenderedSelection {
    pub start_span: u32,
    pub start_offset: u64,
    pub end_span: u32,
    pub end_offset: u64,
}

/// Verified source coordinates ready for a separately revision-checked discussion creation.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DocumentSelection {
    pub start_utf16: u64,
    pub end_utf16: u64,
    pub kind: SourceSpanKind,
}

/// A heading points to UTF-8 source coordinates and a generated presentation anchor.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct OutlineEntry {
    pub title: String,
    pub level: u32,
    pub anchor: String,
    pub start_utf8: u64,
    pub end_utf8: u64,
}

/// A creation preview names every new directory before the explicit create command.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CreationPlan {
    pub plan_id: String,
    pub destination: String,
    pub parents_to_create: Vec<String>,
}

/// Bounded raster bytes from a verified source or retained immutable renderer object.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AssetData {
    pub bytes: Vec<u8>,
    pub mime_type: String,
    pub revision: String,
}

/// The process recorded beside a data directory's lock. It is informational only: the lock, not
/// this record, decides ownership, so a record may be stale or absent while another process holds it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DataDirectoryHolder {
    /// The interface that opened the directory, for example "PeerSpec Desktop".
    pub interface: String,
    pub process_id: u32,
    /// UTC time the lock was acquired, formatted `yyyy-mm-ddThh:mm:ssZ`.
    pub started_at: String,
}

/// Why the core refused to open a data directory. Every refusal happens before recovery, scans,
/// watchers or providers start, and leaves the directory's existing contents unmodified.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum StoreRefusal {
    /// Another process holds the directory's lock. `holder` is `None` when its record is unreadable.
    InUse {
        path: String,
        holder: Option<DataDirectoryHolder>,
    },
    /// The directory cannot be created, locked or written. No other directory is tried.
    NotWritable { path: String, reason: String },
    /// The directory is on a filesystem that is not local to this computer.
    NetworkFilesystem { path: String },
    /// The directory holds a store from before the baseline; Start fresh archives it beside itself.
    NeedsFreshStart { path: String },
    /// The directory holds other files and no PeerSpec data; its files are never archived or changed.
    NotADataDirectory { path: String },
    /// The directory holds a store or object layout written by a newer core version.
    CreatedByNewerVersion { path: String },
    /// The linked SQLite library differs from the reviewed source or required options.
    SqliteMismatch { difference: String },
}
impl std::fmt::Display for StoreRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InUse {
                path,
                holder: Some(holder),
            } => write!(
                f,
                "The data directory {path} is in use by {} (process {}, opened {}). Quit it, or choose another data directory.",
                holder.interface, holder.process_id, holder.started_at
            ),
            Self::InUse { path, holder: None } => write!(
                f,
                "The data directory {path} is in use by another PeerSpec process that could not be identified. Quit it, or choose another data directory."
            ),
            Self::NotWritable { path, reason } => write!(
                f,
                "The data directory {path} cannot be created or written ({reason}). Choose a writable directory; no other directory was used."
            ),
            Self::NetworkFilesystem { path } => write!(
                f,
                "The data directory {path} is on a network filesystem. PeerSpec keeps local data only on a local disk; choose a local directory."
            ),
            Self::NeedsFreshStart { path } => write!(
                f,
                "The data directory {path} was created by an earlier development version of PeerSpec and cannot be opened. Start fresh renames it to a dated archive beside it and creates a new data directory; nothing is deleted."
            ),
            Self::NotADataDirectory { path } => write!(
                f,
                "The folder {path} contains other files and is not a PeerSpec data directory. Choose an empty folder or an existing PeerSpec data directory; its files were not archived or changed."
            ),
            Self::CreatedByNewerVersion { path } => write!(
                f,
                "The data directory {path} was created by a newer version of PeerSpec. Open it with that version, or choose another data directory."
            ),
            Self::SqliteMismatch { difference } => write!(
                f,
                "This build uses an SQLite library that differs from the reviewed one ({difference}). Local data was not opened."
            ),
        }
    }
}

/// Failures crossing the interface boundary, as a stable typed taxonomy (REQ-047.4).
///
/// Interfaces select presentation by [`WorkbenchError::code`], never by message text. The
/// message (`Display`) is for people and may change.
#[derive(Debug)]
pub enum WorkbenchError {
    InvalidInput(String),
    Unavailable(String),
    Conflict(String),
    Limit(String),
    Storage(String),
    Io(String),
    InvalidEncoding(String),
    RecoveryRequired(String),
    /// A filesystem entry disappeared; callers may reconcile catalog presence without masking other I/O failures.
    NotFound(String),
    /// The data directory was refused before the store was opened; interfaces present the typed reason.
    StoreRefused(StoreRefusal),
    /// The execution lane stayed full for its admission bound after the retry budget; the request
    /// did not run and can be sent again unchanged.
    NotAdmitted(String),
    /// The operation observed its cancellation and committed nothing after its last completed step.
    Cancelled(String),
    /// A side effect may or may not have happened. Query its receipt before retrying.
    OutcomeUnknown(String),
    /// A Git command failed. `kind` comes from Git's exit status and diagnostics; `detail` keeps
    /// Git's own words for people.
    GitFailed {
        kind: GitFailureKind,
        detail: String,
    },
    /// Editing input was refused because the specification's selected editing mode is not yet
    /// effective. It becomes effective once existing editing work settles.
    ModeChangePending(String),
    /// Every provider turn that may run at once is in use; retry after one finishes.
    AgentCapacity(String),
    /// Only these automatic runs of a discussion's two agents (`agent::companion`) are in the way of
    /// what the person asked for. The core ends them and tries again, so an interface sees this only
    /// when one took too long to end: nothing happened, and the request can be sent again unchanged.
    AutomaticRuns(Vec<String>),
    /// The workbench was closed by `Workbench::close`; it accepts no further commands.
    Closed(String),
    /// The specification's project is not trusted, so agents and network Git are refused for it
    /// (D39). Nothing started; trusting the project allows the request.
    ProjectNotTrusted(String),
    /// The installed provider's own sandbox is not set up the way the containment policy needs
    /// (Codex on Windows: its elevated sandbox, D14). Nothing started; the message names the
    /// setup, which whoever installs the provider performs, never PeerSpec.
    ProviderSetupRequired(String),
    /// An agent edit was refused in an owner-only discussion of a joined specification: edits
    /// reach the host with their discussion, so they need one visible to everyone (SPEC-018
    /// REQ-116.5). Nothing was posted or started; Ask is still possible.
    SharedDiscussionRequired(String),
    /// The discussion's agent context cannot continue: the provider session could not be resumed,
    /// the repository or permission settings it was opened under changed, or it records a
    /// containment policy version this build does not run. The turn did not start; only starting
    /// a new agent context ([`crate::Workbench::reset_agent_context`]) lets the discussion go on.
    ContextRefused(String),
    /// A design request holds places of more than one specification (SPEC-024 D52): send them
    /// separately. Nothing was written.
    MixedSpecifications(String),
    /// A person's own change (SPEC-024 ADR-008: a direct edit, tweak, arrangement, undo, redo or
    /// restore) was refused for the typed reason; the file and local history are unchanged.
    /// `detail` is for people.
    OwnChangeRefused {
        refusal: OwnChangeRefusal,
        detail: String,
    },
    /// An agent's provider turn ended without its result for the typed reason, which decides
    /// what follows (an automatic retry, delivering queued follow-ups, offering Settings).
    /// `detail` is for people.
    TurnFailed {
        kind: TurnFailureKind,
        detail: String,
    },
}

/// Why a provider turn ended without its result ([`WorkbenchError::TurnFailed`]). Other turn
/// failures keep their own variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum TurnFailureKind {
    /// The provider is not ready for a turn (turned off, not installed, too old, not signed in),
    /// or its backend refused the turn's sign-in or model; every next turn would fail the same way
    /// until the person fixes it in Settings.
    ProviderSetup,
    /// The provider or its connection failed for a reason that may pass: its process or event
    /// stream ended, it went silent, or it reported an error for the turn (overload, rate limit).
    Transient,
    /// The provider ended the turn without doing anything: no text, no work steps and no usage.
    /// The person's message is not counted as received.
    NoOutput,
}

impl TurnFailureKind {
    /// The stable code of a turn failure of this kind; see [`WorkbenchError::code`].
    pub fn code(self) -> &'static str {
        match self {
            Self::ProviderSetup => "turn_provider_setup",
            Self::Transient => "turn_transient",
            Self::NoOutput => "turn_no_output",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::ProviderSetup => "Provider not ready",
            Self::Transient => "Agent turn interrupted",
            Self::NoOutput => "No answer",
        }
    }
}

/// Why an own change was refused (SPEC-024 design §22, §26). Each reason has its own code
/// ([`OwnChangeRefusal::code`]) so the interface can disable a control with the reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum OwnChangeRefusal {
    /// The file is not at the revision the change was made from.
    DocumentChanged,
    /// An agent's result for the file is shown on this device (D51): keep or discard it first.
    ResultShown,
    /// The path is not a text file inside the specification's folder.
    OutsideSpecification,
    /// Undo or redo: the file is no longer at the revision the change left it at.
    ChangedSince,
    /// Undo, redo or restore: the entry was dropped from local history or cleared.
    NoLongerInHistory,
    /// Restore: the version's bytes are no longer stored.
    VersionMissing,
    /// The specification is shared to this device as a guest, who makes no own changes (D60).
    NotForGuests,
    /// A direct edit named an element without a place of its own in the file (REQ-179.4): its
    /// nearest source element stands in for it, so the edit goes to the agent instead.
    StandIn,
    /// A Text edit named an element that holds markup, or a `script`, `style`, `title` or
    /// `textarea` element (REQ-180.1).
    HoldsMoreThanText,
    /// A token is declared in a file outside the specification and the design system (REQ-180.7).
    TokenOutside,
    /// An arrangement edit: the canvas file is not at the revision it was arranged from
    /// (REQ-234.3); the interface reloads the canvas.
    CanvasChanged,
    /// An arrangement edit while an agent proposal that changes the canvas file waits for review
    /// (REQ-234.3): writing the canvas back rewrites the whole file.
    ProposalPending,
}

impl OwnChangeRefusal {
    /// The stable code of a refusal of this kind; see [`WorkbenchError::code`].
    pub fn code(self) -> &'static str {
        match self {
            Self::DocumentChanged => "document_changed",
            Self::ResultShown => "result_shown",
            Self::OutsideSpecification => "outside_specification",
            Self::ChangedSince => "changed_since",
            Self::NoLongerInHistory => "no_longer_in_history",
            Self::VersionMissing => "version_missing",
            Self::NotForGuests => "not_for_guests",
            Self::StandIn => "stand_in",
            Self::HoldsMoreThanText => "holds_more_than_text",
            Self::TokenOutside => "token_outside",
            Self::CanvasChanged => "canvas_changed",
            Self::ProposalPending => "proposal_pending",
        }
    }

    /// What a person reads; the interface shows it as the reason a control is disabled.
    fn title(self) -> &'static str {
        match self {
            Self::DocumentChanged => "The file changed since it was shown",
            Self::ResultShown => "Keep or discard the result first",
            Self::OutsideSpecification => "Not a file of this specification",
            Self::ChangedSince => "Changed since; use Version history",
            Self::NoLongerInHistory => "No longer in history",
            Self::VersionMissing => "This version is no longer stored",
            Self::NotForGuests => "Not available for guests",
            Self::StandIn => "Made by the design's script; ask the agent",
            Self::HoldsMoreThanText => "Holds more than text; ask the agent",
            Self::TokenOutside => "Defined outside this specification",
            Self::CanvasChanged => "The canvas changed; try again",
            Self::ProposalPending => "Keep or discard the agent's change first",
        }
    }
}

/// How a Git command failed. `Other` is the explicit unclassified case, used when Git's
/// diagnostics match none of the known patterns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GitFailureKind {
    /// A remote could not be reached: name resolution, refused or timed-out connections.
    Network,
    /// A remote refused the credentials, or credentials were needed but prompts are disabled.
    Authentication,
    /// Git refused because of local or remote state: local changes, an existing branch or
    /// worktree, a rejected update or another running Git process.
    Conflict,
    /// The command was stopped by cancellation, a time limit or a signal before it finished.
    Interrupted,
    Other,
}

impl GitFailureKind {
    /// The stable code of a Git failure of this kind; see [`WorkbenchError::code`].
    pub fn code(self) -> &'static str {
        match self {
            Self::Network => "git_network",
            Self::Authentication => "git_authentication",
            Self::Conflict => "git_conflict",
            Self::Interrupted => "git_interrupted",
            Self::Other => "git_failed",
        }
    }
}

impl WorkbenchError {
    /// A stable identifier of the error variant (and Git failure kind). Codes are never derived
    /// from message text and are never renamed; a new variant gets a new code.
    ///
    /// | Code | Variant |
    /// |---|---|
    /// | `invalid_input` | [`Self::InvalidInput`] |
    /// | `unavailable` | [`Self::Unavailable`], [`Self::AutomaticRuns`] |
    /// | `conflict` | [`Self::Conflict`] |
    /// | `limit` | [`Self::Limit`] |
    /// | `storage` | [`Self::Storage`] |
    /// | `io` | [`Self::Io`] |
    /// | `invalid_encoding` | [`Self::InvalidEncoding`] |
    /// | `recovery_required` | [`Self::RecoveryRequired`] |
    /// | `not_found` | [`Self::NotFound`] |
    /// | `store_refused` | [`Self::StoreRefused`] |
    /// | `not_admitted` | [`Self::NotAdmitted`] |
    /// | `cancelled` | [`Self::Cancelled`] |
    /// | `outcome_unknown` | [`Self::OutcomeUnknown`] |
    /// | `git_network`, `git_authentication`, `git_conflict`, `git_interrupted`, `git_failed` | [`Self::GitFailed`] by [`GitFailureKind`] |
    /// | `mode_change_pending` | [`Self::ModeChangePending`] |
    /// | `agent_capacity` | [`Self::AgentCapacity`] |
    /// | `closed` | [`Self::Closed`] |
    /// | `project_not_trusted` | [`Self::ProjectNotTrusted`] |
    /// | `provider_setup_required` | [`Self::ProviderSetupRequired`] |
    /// | `shared_discussion_required` | [`Self::SharedDiscussionRequired`] |
    /// | `context_refused` | [`Self::ContextRefused`] |
    /// | `mixed_specifications` | [`Self::MixedSpecifications`] |
    /// | `document_changed`, `result_shown`, `outside_specification`, `changed_since`, `no_longer_in_history`, `version_missing`, `not_for_guests` | [`Self::OwnChangeRefused`] by [`OwnChangeRefusal`] |
    /// | `turn_provider_setup`, `turn_transient`, `turn_no_output` | [`Self::TurnFailed`] by [`TurnFailureKind`] |
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidInput(_) => "invalid_input",
            Self::Unavailable(_) | Self::AutomaticRuns(_) => "unavailable",
            Self::Conflict(_) => "conflict",
            Self::Limit(_) => "limit",
            Self::Storage(_) => "storage",
            Self::Io(_) => "io",
            Self::InvalidEncoding(_) => "invalid_encoding",
            Self::RecoveryRequired(_) => "recovery_required",
            Self::NotFound(_) => "not_found",
            Self::StoreRefused(_) => "store_refused",
            Self::NotAdmitted(_) => "not_admitted",
            Self::Cancelled(_) => "cancelled",
            Self::OutcomeUnknown(_) => "outcome_unknown",
            Self::GitFailed { kind, .. } => kind.code(),
            Self::ModeChangePending(_) => "mode_change_pending",
            Self::AgentCapacity(_) => "agent_capacity",
            Self::Closed(_) => "closed",
            Self::ProjectNotTrusted(_) => "project_not_trusted",
            Self::ProviderSetupRequired(_) => "provider_setup_required",
            Self::SharedDiscussionRequired(_) => "shared_discussion_required",
            Self::ContextRefused(_) => "context_refused",
            Self::MixedSpecifications(_) => "mixed_specifications",
            Self::OwnChangeRefused { refusal, .. } => refusal.code(),
            Self::TurnFailed { kind, .. } => kind.code(),
        }
    }
}

impl WorkbenchError {
    /// Appends `diagnostic` to this error's message, keeping its variant and code. Used when a
    /// secondary failure (retaining evidence, computing a preview) must be reported without
    /// replacing the primary error (REQ-049.6). A store refusal carries no free text and is
    /// returned unchanged.
    pub(crate) fn with_diagnostic(self, diagnostic: &str) -> Self {
        let append = |message: String| format!("{message} {diagnostic}");
        match self {
            Self::InvalidInput(s) => Self::InvalidInput(append(s)),
            Self::Unavailable(s) => Self::Unavailable(append(s)),
            Self::Conflict(s) => Self::Conflict(append(s)),
            Self::Limit(s) => Self::Limit(append(s)),
            Self::Storage(s) => Self::Storage(append(s)),
            Self::Io(s) => Self::Io(append(s)),
            Self::InvalidEncoding(s) => Self::InvalidEncoding(append(s)),
            Self::RecoveryRequired(s) => Self::RecoveryRequired(append(s)),
            Self::NotFound(s) => Self::NotFound(append(s)),
            Self::StoreRefused(refusal) => Self::StoreRefused(refusal),
            Self::NotAdmitted(s) => Self::NotAdmitted(append(s)),
            Self::Cancelled(s) => Self::Cancelled(append(s)),
            Self::OutcomeUnknown(s) => Self::OutcomeUnknown(append(s)),
            Self::GitFailed { kind, detail } => Self::GitFailed {
                kind,
                detail: append(detail),
            },
            Self::ModeChangePending(s) => Self::ModeChangePending(append(s)),
            Self::AgentCapacity(s) => Self::AgentCapacity(append(s)),
            Self::AutomaticRuns(run_ids) => Self::AutomaticRuns(run_ids),
            Self::Closed(s) => Self::Closed(append(s)),
            Self::ProjectNotTrusted(s) => Self::ProjectNotTrusted(append(s)),
            Self::ProviderSetupRequired(s) => Self::ProviderSetupRequired(append(s)),
            Self::SharedDiscussionRequired(s) => Self::SharedDiscussionRequired(append(s)),
            Self::ContextRefused(s) => Self::ContextRefused(append(s)),
            Self::MixedSpecifications(s) => Self::MixedSpecifications(append(s)),
            Self::OwnChangeRefused { refusal, detail } => Self::OwnChangeRefused {
                refusal,
                detail: append(detail),
            },
            Self::TurnFailed { kind, detail } => Self::TurnFailed {
                kind,
                detail: append(detail),
            },
        }
    }
}

impl std::fmt::Display for WorkbenchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (kind, detail) = match self {
            Self::InvalidInput(s) => ("Invalid input", s),
            Self::Unavailable(s) => ("Unavailable", s),
            Self::Conflict(s) => ("Not possible now", s),
            Self::Limit(s) => ("Limit reached", s),
            Self::Storage(s) => ("Could not save local data", s),
            Self::Io(s) => ("File operation failed", s),
            Self::InvalidEncoding(s) => ("Unsupported text encoding", s),
            Self::RecoveryRequired(s) => ("Recovery required", s),
            Self::NotFound(s) => ("Path no longer exists", s),
            Self::StoreRefused(refusal) => {
                return write!(f, "Local data unavailable: {refusal}");
            }
            Self::NotAdmitted(s) => ("Busy", s),
            Self::AutomaticRuns(_) => {
                return write!(
                    f,
                    "Busy: The two agents' exchange is still stopping. Nothing was done; try again in a moment."
                );
            }
            Self::Cancelled(s) => ("Cancelled", s),
            Self::OutcomeUnknown(s) => ("Outcome unknown", s),
            Self::GitFailed { kind, detail } => {
                let kind = match kind {
                    GitFailureKind::Network => "Network unavailable",
                    GitFailureKind::Authentication => "Git authentication failed",
                    GitFailureKind::Conflict => "Git refused the operation",
                    GitFailureKind::Interrupted => "Git was interrupted",
                    GitFailureKind::Other => "Git failed",
                };
                (kind, detail)
            }
            Self::ModeChangePending(s) => ("Editing mode change pending", s),
            Self::AgentCapacity(s) => ("Limit reached", s),
            Self::Closed(s) => ("Workbench closed", s),
            Self::ProjectNotTrusted(s) => ("Project not trusted", s),
            Self::ProviderSetupRequired(s) => ("Provider setup required", s),
            Self::SharedDiscussionRequired(s) => ("Shared discussion required", s),
            Self::ContextRefused(s) => ("Agent context cannot continue", s),
            Self::MixedSpecifications(s) => ("Send these separately", s),
            Self::OwnChangeRefused { refusal, detail } => (refusal.title(), detail),
            Self::TurnFailed { kind, detail } => (kind.title(), detail),
        };
        write!(f, "{kind}: {detail}")
    }
}
impl std::error::Error for WorkbenchError {}

impl From<std::io::Error> for WorkbenchError {
    /// A primitive the platform cannot provide on this OS is `Unavailable` with its reason; a
    /// name the platform refuses (`ErrorKind::InvalidInput`: a NUL byte, a separator, a reserved
    /// Windows name) is `InvalidInput`; every other I/O failure stays `Io`.
    fn from(e: std::io::Error) -> Self {
        match crate::platform::unavailable_reason(&e) {
            Some(reason) => Self::Unavailable(reason.into()),
            None if e.kind() == std::io::ErrorKind::InvalidInput => {
                Self::InvalidInput(e.to_string())
            }
            None => Self::Io(e.to_string()),
        }
    }
}
impl From<rusqlite::Error> for WorkbenchError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Storage(e.to_string())
    }
}
impl From<serde_json::Error> for WorkbenchError {
    fn from(e: serde_json::Error) -> Self {
        Self::Storage(e.to_string())
    }
}

/// A [`WorkbenchError`] as the desktop interface receives it: its code, message and typed store
/// refusal. Interfaces select presentation by
/// `code`; `message` is for people.
///
/// The whole value may hold local paths, the lock holder's process, and raw Git or SQLite output
/// (Git output can include a remote URL with embedded credentials). Show it only in the
/// application's own windows, never in rendered content, and never log it: the core has no
/// redactor for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct WorkbenchFailure {
    /// [`WorkbenchError::code`].
    pub code: String,
    pub message: String,
    /// Present exactly when `code` is `store_refused`.
    pub store_refusal: Option<StoreRefusal>,
}

impl From<&WorkbenchError> for WorkbenchFailure {
    fn from(error: &WorkbenchError) -> Self {
        Self {
            code: error.code().to_owned(),
            message: error.to_string(),
            store_refusal: match error {
                WorkbenchError::StoreRefused(refusal) => Some(refusal.clone()),
                _ => None,
            },
        }
    }
}

/// Registration returns the canonical focus identity, including when an alias reopens an existing project.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AddProjectResult {
    pub project_id: String,
    pub catalog: CatalogSnapshot,
}
