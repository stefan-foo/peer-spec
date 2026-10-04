//! Values crossing the workbench boundary. Canonical identity remains independent of display paths.
use serde::{Deserialize, Serialize};

/// A stable catalog view; unavailable specifications retain their local identities.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CatalogSnapshot {
    pub projects: Vec<ProjectRow>,
    pub standalone_specs: Vec<SpecificationRow>,
}

/// A registered project and its configured discovery scope.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectRow {
    pub id: String,
    pub label: String,
    pub path: String,
    pub roots: Vec<String>,
    pub specifications: Vec<SpecificationRow>,
    pub warnings: Vec<String>,
    /// Monotonic lifecycle revision; mutations must name the displayed generation.
    pub catalog_generation: u64,
}

/// A catalog identity that survives temporary source unavailability.
#[derive(Clone, Debug, Serialize, Deserialize)]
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
#[derive(Clone, Copy, Debug)]
pub enum DocumentKind {
    Markdown,
    Image,
    Unsupported,
    SourceText,
}

/// A regular file in the bounded specification inventory.
#[derive(Clone, Debug)]
pub struct DocumentEntry {
    pub relative_path: String,
    pub title: String,
    pub kind: DocumentKind,
    pub size: u64,
}

/// Exact saved UTF-8 document source and its escaped presentation, bound to a byte digest.
#[derive(Clone, Debug)]
pub struct DocumentSnapshot {
    pub specification_id: String,
    pub relative_path: String,
    pub source: String,
    pub html: String,
    pub revision: String,
    pub outline: Vec<OutlineEntry>,
    pub source_spans: Vec<SourceSpan>,
}

/// A renderer location is either text with UTF-16 endpoints or a complete diagram source block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceSpanKind {
    Text,
    Diagram,
}

/// App-generated source map; its index is valid only for this exact document revision.
#[derive(Clone, Debug)]
pub struct SourceSpan {
    pub start_utf8: u64,
    pub end_utf8: u64,
    pub text: String,
    pub kind: SourceSpanKind,
}

/// Untrusted renderer endpoints; the core resolves them against a freshly verified source map.
#[derive(Clone, Debug)]
pub struct RenderedSelection {
    pub start_span: u32,
    pub start_offset: u64,
    pub end_span: u32,
    pub end_offset: u64,
}

/// Verified source coordinates ready for a separately revision-checked discussion creation.
#[derive(Clone, Debug)]
pub struct DocumentSelection {
    pub start_utf16: u64,
    pub end_utf16: u64,
    pub kind: SourceSpanKind,
}

/// A heading points to UTF-8 source coordinates and a generated presentation anchor.
#[derive(Clone, Debug)]
pub struct OutlineEntry {
    pub title: String,
    pub level: u32,
    pub anchor: String,
    pub start_utf8: u64,
    pub end_utf8: u64,
}

/// A creation preview names every new directory before the explicit create command.
#[derive(Clone, Debug)]
pub struct CreationPlan {
    pub plan_id: String,
    pub destination: String,
    pub parents_to_create: Vec<String>,
}

/// Bounded raster bytes from a verified source or retained immutable renderer object.
#[derive(Clone, Debug)]
pub struct AssetData {
    pub bytes: Vec<u8>,
    pub mime_type: String,
    pub revision: String,
}

/// The process recorded beside a data directory's lock. It is informational only: the lock, not
/// this record, decides ownership, so a record may be stale or absent while another process holds it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataDirectoryHolder {
    /// The interface that opened the directory, for example "Peer Spec" for the native app.
    pub interface: String,
    pub process_id: u32,
    /// UTC time the lock was acquired, formatted `yyyy-mm-ddThh:mm:ssZ`.
    pub started_at: String,
}

/// Why the core refused to open a data directory. Every refusal happens before recovery, scans,
/// watchers or providers start, and leaves the directory's existing contents unmodified.
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// The directory is inside a known cloud-provider synchronization root.
    CloudProviderRoot { path: String },
    /// The directory holds a store from before the baseline; Start fresh archives it beside itself.
    NeedsFreshStart { path: String },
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
                "The data directory {path} is in use by another Peer Spec process that could not be identified. Quit it, or choose another data directory."
            ),
            Self::NotWritable { path, reason } => write!(
                f,
                "The data directory {path} cannot be created or written ({reason}). Choose a writable directory; no other directory was used."
            ),
            Self::NetworkFilesystem { path } => write!(
                f,
                "The data directory {path} is on a network filesystem. Peer Spec keeps local data only on a local disk; choose a local directory."
            ),
            Self::CloudProviderRoot { path } => write!(
                f,
                "The data directory {path} is inside a cloud-synchronized folder, which can corrupt local data. Choose a directory outside iCloud Drive and ~/Library/CloudStorage."
            ),
            Self::NeedsFreshStart { path } => write!(
                f,
                "The data directory {path} was created by an earlier development version of Peer Spec and cannot be opened. Start fresh renames it to a dated archive beside it and creates a new data directory; nothing is deleted."
            ),
            Self::CreatedByNewerVersion { path } => write!(
                f,
                "The data directory {path} was created by a newer version of Peer Spec. Open it with that version, or choose another data directory."
            ),
            Self::SqliteMismatch { difference } => write!(
                f,
                "This build uses an SQLite library that differs from the reviewed one ({difference}). Local data was not opened."
            ),
        }
    }
}

/// Failures preserve the distinction between unavailable source, conflict and unsaved state.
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
}
impl std::fmt::Display for WorkbenchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (kind, detail) = match self {
            Self::InvalidInput(s) => ("Invalid input", s),
            Self::Unavailable(s) => ("Unavailable", s),
            Self::Conflict(s) => ("Source changed", s),
            Self::Limit(s) => ("Limit reached", s),
            Self::Storage(s) => ("Could not save local data", s),
            Self::Io(s) => ("File operation failed", s),
            Self::InvalidEncoding(s) => ("Unsupported text encoding", s),
            Self::RecoveryRequired(s) => ("Recovery required", s),
            Self::NotFound(s) => ("Path no longer exists", s),
            Self::StoreRefused(refusal) => {
                return write!(f, "Local data unavailable: {refusal}");
            }
        };
        write!(f, "{kind}: {detail}")
    }
}
impl std::error::Error for WorkbenchError {}
impl From<std::io::Error> for WorkbenchError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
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

/// Registration returns the canonical focus identity, including when an alias reopens an existing project.
#[derive(Clone, Debug)]
pub struct AddProjectResult {
    pub project_id: String,
    pub catalog: CatalogSnapshot,
}
