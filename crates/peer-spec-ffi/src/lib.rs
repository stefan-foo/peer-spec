//! Generated native-language boundary. Rust definitions own this contract; generated Swift is never edited.
// UniFFI errors cross the boundary by value with a code and message per variant, so the error's
// size is set by the native contract rather than by Rust call paths.
#![allow(clippy::result_large_err)]
mod agent;
mod catalog_watch;
mod changes;
mod collaboration;
mod composer_state;
mod conversations;
mod deletion;
mod diagnostics;
mod domain_rules;
mod follow_ups;
mod inbox;
mod preferences;
mod prompts;
mod proposal_presentation;
mod provider_settings;
mod recovery;
mod references;
mod refinement;
mod repository;
mod review;
mod scheduling;
mod skills;
mod storage;
mod turns;
mod usage;
use peer_spec_core as core;
use peer_spec_core::Lane;
use std::sync::Arc;

/// Runs one core request on `lane` through the core executor, which owns admission, the
/// transparent `NotAdmitted` retry budget, panic containment and cancellation on drop. This crate
/// only names the lane (following the classification table in `core::execution`) and maps the
/// result.
async fn run<T, F>(lane: Lane, job: F) -> Result<T, WorkbenchError>
where
    T: Send + 'static,
    F: FnOnce(core::Cancellation) -> Result<T, core::WorkbenchError> + Send + 'static,
{
    Ok(core::execution::submit(lane, core::Cancellation::new(), job).await?)
}

/// A native-visible failure: the core error variant with its stable `code` (select presentation
/// by it, never by `message`) and its human-readable `message`.
#[derive(Debug, uniffi::Error)]
pub enum WorkbenchError {
    InvalidInput {
        code: String,
        message: String,
    },
    Unavailable {
        code: String,
        message: String,
    },
    Conflict {
        code: String,
        message: String,
    },
    Limit {
        code: String,
        message: String,
    },
    Storage {
        code: String,
        message: String,
    },
    Io {
        code: String,
        message: String,
    },
    InvalidEncoding {
        code: String,
        message: String,
    },
    RecoveryRequired {
        code: String,
        message: String,
    },
    NotFound {
        code: String,
        message: String,
    },
    /// The data directory was refused before the store opened; `refusal` carries the typed reason.
    StoreRefused {
        refusal: StoreRefusal,
        code: String,
        message: String,
    },
    /// The request did not run because its lane stayed busy; it can be sent again unchanged.
    NotAdmitted {
        code: String,
        message: String,
    },
    /// The operation stopped at a cancellation checkpoint and committed nothing further.
    Cancelled {
        code: String,
        message: String,
    },
    /// The side effect may or may not have happened; query before retrying.
    OutcomeUnknown {
        code: String,
        message: String,
    },
    /// A Git command failed; `kind` classifies it.
    GitFailed {
        kind: GitFailureKind,
        code: String,
        message: String,
    },
    /// Editing input waits for the selected editing mode to become effective.
    ModeChangePending {
        code: String,
        message: String,
    },
    /// Every concurrent provider turn is in use.
    AgentCapacity {
        code: String,
        message: String,
    },
    /// The workbench was closed; open a new one to continue.
    Closed {
        code: String,
        message: String,
    },
    /// The project is not trusted; agents and network Git were refused before anything started.
    ProjectNotTrusted {
        code: String,
        message: String,
    },
    /// The provider's own sandbox setup is missing; the message names it. Nothing started.
    ProviderSetupRequired {
        code: String,
        message: String,
    },
    /// An agent edit in an owner-only discussion of a joined specification; Ask still works.
    SharedDiscussionRequired {
        code: String,
        message: String,
    },
}
/// How a Git command failed; `Other` is the explicit unclassified case.
#[derive(Debug, uniffi::Enum)]
pub enum GitFailureKind {
    Network,
    Authentication,
    Conflict,
    Interrupted,
    Other,
}
impl From<core::GitFailureKind> for GitFailureKind {
    fn from(kind: core::GitFailureKind) -> Self {
        match kind {
            core::GitFailureKind::Network => Self::Network,
            core::GitFailureKind::Authentication => Self::Authentication,
            core::GitFailureKind::Conflict => Self::Conflict,
            core::GitFailureKind::Interrupted => Self::Interrupted,
            core::GitFailureKind::Other => Self::Other,
        }
    }
}
/// Whether the user trusts a project's files (D39); the core refuses agents and network Git for
/// an untrusted project.
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum ProjectTrust {
    Trusted,
    Untrusted,
}
impl From<core::ProjectTrust> for ProjectTrust {
    fn from(trust: core::ProjectTrust) -> Self {
        match trust {
            core::ProjectTrust::Trusted => Self::Trusted,
            core::ProjectTrust::Untrusted => Self::Untrusted,
        }
    }
}
impl From<ProjectTrust> for core::ProjectTrust {
    fn from(trust: ProjectTrust) -> Self {
        match trust {
            ProjectTrust::Trusted => Self::Trusted,
            ProjectTrust::Untrusted => Self::Untrusted,
        }
    }
}
/// The process recorded beside a data directory's lock; informational only.
#[derive(Debug, uniffi::Record)]
pub struct DataDirectoryHolder {
    pub interface: String,
    pub process_id: u32,
    /// UTC acquisition time, `yyyy-mm-ddThh:mm:ssZ`.
    pub started_at: String,
}
/// Why the core refused a data directory; every refusal leaves its contents unmodified.
#[derive(Debug, uniffi::Enum)]
pub enum StoreRefusal {
    /// `holder` is absent when the holder record could not be read.
    InUse {
        path: String,
        holder: Option<DataDirectoryHolder>,
    },
    NotWritable {
        path: String,
        reason: String,
    },
    NetworkFilesystem {
        path: String,
    },
    /// Offer Start fresh, which archives the directory beside itself.
    NeedsFreshStart {
        path: String,
    },
    /// Other files and no Peer Spec data; never offer Start fresh.
    NotADataDirectory {
        path: String,
    },
    CreatedByNewerVersion {
        path: String,
    },
    SqliteMismatch {
        difference: String,
    },
}
impl From<core::StoreRefusal> for StoreRefusal {
    fn from(refusal: core::StoreRefusal) -> Self {
        match refusal {
            core::StoreRefusal::InUse { path, holder } => Self::InUse {
                path,
                holder: holder.map(|holder| DataDirectoryHolder {
                    interface: holder.interface,
                    process_id: holder.process_id,
                    started_at: holder.started_at,
                }),
            },
            core::StoreRefusal::NotWritable { path, reason } => Self::NotWritable { path, reason },
            core::StoreRefusal::NetworkFilesystem { path } => Self::NetworkFilesystem { path },
            core::StoreRefusal::NeedsFreshStart { path } => Self::NeedsFreshStart { path },
            core::StoreRefusal::NotADataDirectory { path } => Self::NotADataDirectory { path },
            core::StoreRefusal::CreatedByNewerVersion { path } => {
                Self::CreatedByNewerVersion { path }
            }
            core::StoreRefusal::SqliteMismatch { difference } => {
                Self::SqliteMismatch { difference }
            }
        }
    }
}
impl std::fmt::Display for WorkbenchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::InvalidInput { message, .. }
            | Self::Unavailable { message, .. }
            | Self::Conflict { message, .. }
            | Self::Limit { message, .. }
            | Self::Storage { message, .. }
            | Self::Io { message, .. }
            | Self::InvalidEncoding { message, .. }
            | Self::RecoveryRequired { message, .. }
            | Self::NotFound { message, .. }
            | Self::StoreRefused { message, .. }
            | Self::NotAdmitted { message, .. }
            | Self::Cancelled { message, .. }
            | Self::OutcomeUnknown { message, .. }
            | Self::GitFailed { message, .. }
            | Self::ModeChangePending { message, .. }
            | Self::AgentCapacity { message, .. }
            | Self::Closed { message, .. }
            | Self::ProjectNotTrusted { message, .. }
            | Self::ProviderSetupRequired { message, .. }
            | Self::SharedDiscussionRequired { message, .. } => message,
        };
        f.write_str(message)
    }
}
impl std::error::Error for WorkbenchError {}
impl From<core::WorkbenchError> for WorkbenchError {
    fn from(error: core::WorkbenchError) -> Self {
        let code = error.code().to_owned();
        let message = error.to_string();
        match error {
            core::WorkbenchError::InvalidInput(_) => Self::InvalidInput { code, message },
            core::WorkbenchError::Unavailable(_) => Self::Unavailable { code, message },
            core::WorkbenchError::Conflict(_) => Self::Conflict { code, message },
            core::WorkbenchError::Limit(_) => Self::Limit { code, message },
            core::WorkbenchError::Storage(_) => Self::Storage { code, message },
            core::WorkbenchError::Io(_) => Self::Io { code, message },
            core::WorkbenchError::InvalidEncoding(_) => Self::InvalidEncoding { code, message },
            core::WorkbenchError::RecoveryRequired(_) => Self::RecoveryRequired { code, message },
            core::WorkbenchError::NotFound(_) => Self::NotFound { code, message },
            core::WorkbenchError::StoreRefused(refusal) => Self::StoreRefused {
                refusal: refusal.into(),
                code,
                message,
            },
            core::WorkbenchError::NotAdmitted(_) => Self::NotAdmitted { code, message },
            core::WorkbenchError::Cancelled(_) => Self::Cancelled { code, message },
            core::WorkbenchError::OutcomeUnknown(_) => Self::OutcomeUnknown { code, message },
            core::WorkbenchError::GitFailed { kind, .. } => Self::GitFailed {
                kind: kind.into(),
                code,
                message,
            },
            core::WorkbenchError::ModeChangePending(_) => Self::ModeChangePending { code, message },
            core::WorkbenchError::AgentCapacity(_) => Self::AgentCapacity { code, message },
            core::WorkbenchError::Closed(_) => Self::Closed { code, message },
            core::WorkbenchError::ProjectNotTrusted(_) => Self::ProjectNotTrusted { code, message },
            core::WorkbenchError::ProviderSetupRequired(_) => {
                Self::ProviderSetupRequired { code, message }
            }
            core::WorkbenchError::SharedDiscussionRequired(_) => {
                Self::SharedDiscussionRequired { code, message }
            }
        }
    }
}
/// Independent catalog values used by native navigation.
#[derive(uniffi::Record)]
pub struct CatalogSnapshot {
    pub projects: Vec<ProjectRow>,
    pub standalone_specs: Vec<SpecificationRow>,
}
/// A project row contains its current discovery configuration and explicit scan warnings.
#[derive(uniffi::Record)]
pub struct ProjectRow {
    pub id: String,
    pub label: String,
    pub path: String,
    pub roots: Vec<String>,
    pub specifications: Vec<SpecificationRow>,
    pub warnings: Vec<String>,
    /// Must accompany Rename/Remove commands so stale native presentation cannot change a reopened project.
    pub catalog_generation: u64,
    /// Whether agents and network Git may run for this project (D39).
    pub trust: ProjectTrust,
}
/// The core-selected identity to focus after idempotent project registration.
#[derive(uniffi::Record)]
pub struct AddProjectResult {
    pub project_id: String,
    pub catalog: CatalogSnapshot,
}
/// Specification identity and source availability are distinct from its current locator.
#[derive(uniffi::Record)]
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
/// Supported file presentation, with unsupported formats represented explicitly.
#[derive(uniffi::Enum)]
pub enum DocumentKind {
    Markdown,
    Image,
    Unsupported,
    SourceText,
}
/// A bounded regular-file inventory entry.
#[derive(uniffi::Record)]
pub struct DocumentEntry {
    pub relative_path: String,
    pub title: String,
    pub kind: DocumentKind,
    pub size: u64,
}
/// The bounded inventory and explicit warnings for entries the core could not include.
#[derive(uniffi::Record)]
pub struct DocumentInventory {
    pub entries: Vec<DocumentEntry>,
    pub warnings: Vec<String>,
}
/// Exact saved source and safe presentation tied to one retained byte revision.
#[derive(uniffi::Record)]
pub struct DocumentSnapshot {
    pub specification_id: String,
    pub relative_path: String,
    pub source: String,
    pub html: String,
    pub revision: String,
    pub outline: Vec<OutlineEntry>,
    pub source_spans: Vec<SourceSpan>,
}
/// Source-map intent distinguishes selected text from one complete Mermaid block.
#[derive(uniffi::Enum)]
pub enum SourceSpanKind {
    Text,
    Diagram,
}
/// App-generated source-map evidence for this exact document revision.
#[derive(uniffi::Record)]
pub struct SourceSpan {
    pub start_utf8: u64,
    pub end_utf8: u64,
    pub text: String,
    pub kind: SourceSpanKind,
}
/// Untrusted renderer endpoints are checked by Rust against freshly verified saved source.
#[derive(uniffi::Record)]
pub struct RenderedSelection {
    pub start_span: u32,
    pub start_offset: u64,
    pub end_span: u32,
    pub end_offset: u64,
}
/// A source range still requires revision verification when opening an inline discussion.
#[derive(uniffi::Record)]
pub struct DocumentSelection {
    pub start_utf16: u64,
    pub end_utf16: u64,
    pub kind: SourceSpanKind,
}
/// A generated heading anchor retains byte coordinates independently of rendered wrapping.
#[derive(uniffi::Record)]
pub struct OutlineEntry {
    pub title: String,
    pub level: u32,
    pub anchor: String,
    pub start_utf8: u64,
    pub end_utf8: u64,
}
/// A preview token binds Create to the displayed destination and parent states.
#[derive(uniffi::Record)]
pub struct CreationPlan {
    pub plan_id: String,
    pub destination: String,
    pub parents_to_create: Vec<String>,
}
/// Verified captured raster content; no renderer-provided native path is accepted.
#[derive(uniffi::Record)]
pub struct AssetData {
    pub bytes: Vec<u8>,
    pub mime_type: String,
    pub revision: String,
}
impl From<core::CatalogSnapshot> for CatalogSnapshot {
    fn from(v: core::CatalogSnapshot) -> Self {
        Self {
            projects: v.projects.into_iter().map(Into::into).collect(),
            standalone_specs: v.standalone_specs.into_iter().map(Into::into).collect(),
        }
    }
}
impl From<core::ProjectRow> for ProjectRow {
    fn from(v: core::ProjectRow) -> Self {
        Self {
            id: v.id,
            label: v.label,
            path: v.path,
            roots: v.roots,
            specifications: v.specifications.into_iter().map(Into::into).collect(),
            warnings: v.warnings,
            catalog_generation: v.catalog_generation,
            trust: v.trust.into(),
        }
    }
}
impl From<core::SpecificationRow> for SpecificationRow {
    fn from(v: core::SpecificationRow) -> Self {
        Self {
            id: v.id,
            project_id: v.project_id,
            title: v.title,
            path: v.path,
            relative_path: v.relative_path,
            available: v.available,
            modified_at: v.modified_at,
            last_activity_at: v.last_activity_at,
        }
    }
}
impl From<core::AddProjectResult> for AddProjectResult {
    fn from(v: core::AddProjectResult) -> Self {
        Self {
            project_id: v.project_id,
            catalog: v.catalog.into(),
        }
    }
}
impl From<core::DocumentKind> for DocumentKind {
    fn from(v: core::DocumentKind) -> Self {
        match v {
            core::DocumentKind::Markdown => Self::Markdown,
            core::DocumentKind::Image => Self::Image,
            core::DocumentKind::Unsupported => Self::Unsupported,
            core::DocumentKind::SourceText => Self::SourceText,
        }
    }
}
impl From<core::DocumentEntry> for DocumentEntry {
    fn from(v: core::DocumentEntry) -> Self {
        Self {
            relative_path: v.relative_path,
            title: v.title,
            kind: v.kind.into(),
            size: v.size,
        }
    }
}
impl From<core::OutlineEntry> for OutlineEntry {
    fn from(v: core::OutlineEntry) -> Self {
        Self {
            title: v.title,
            level: v.level,
            anchor: v.anchor,
            start_utf8: v.start_utf8,
            end_utf8: v.end_utf8,
        }
    }
}
impl From<core::DocumentSnapshot> for DocumentSnapshot {
    fn from(v: core::DocumentSnapshot) -> Self {
        Self {
            specification_id: v.specification_id,
            relative_path: v.relative_path,
            source: v.source,
            html: v.html,
            revision: v.revision,
            outline: v.outline.into_iter().map(Into::into).collect(),
            source_spans: v
                .source_spans
                .into_iter()
                .map(|span| SourceSpan {
                    start_utf8: span.start_utf8,
                    end_utf8: span.end_utf8,
                    text: span.text,
                    kind: span.kind.into(),
                })
                .collect(),
        }
    }
}
impl From<core::SourceSpanKind> for SourceSpanKind {
    fn from(value: core::SourceSpanKind) -> Self {
        match value {
            core::SourceSpanKind::Text => Self::Text,
            core::SourceSpanKind::Diagram => Self::Diagram,
        }
    }
}
impl From<core::CreationPlan> for CreationPlan {
    fn from(v: core::CreationPlan) -> Self {
        Self {
            plan_id: v.plan_id,
            destination: v.destination,
            parents_to_create: v.parents_to_create,
        }
    }
}
impl From<core::AssetData> for AssetData {
    fn from(v: core::AssetData) -> Self {
        Self {
            bytes: v.bytes,
            mime_type: v.mime_type,
            revision: v.revision,
        }
    }
}

/// An owned native handle to one Rust workbench. Dropping a view does not transfer state ownership.
///
/// Long commands take an `operation_id` chosen by the caller, unique per request (for example a
/// UUID), which [`Workbench::cancel_operation`] cancels.
#[derive(uniffi::Object)]
pub struct Workbench {
    inner: Arc<core::Workbench>,
    /// Set only for a workbench created by Start fresh.
    archived_directory: Option<String>,
}
impl Workbench {
    /// Runs a long command registered under `operation_id`; see `core::Workbench::run_operation`.
    async fn run_operation<T, F>(
        &self,
        lane: Lane,
        operation_id: String,
        job: F,
    ) -> Result<T, WorkbenchError>
    where
        T: Send + 'static,
        F: FnOnce(core::Cancellation) -> Result<T, core::WorkbenchError> + Send + 'static,
    {
        let operation = core::OperationId::new(operation_id)?;
        Ok(self.inner.run_operation(lane, operation, job).await?)
    }
}
#[uniffi::export]
impl Workbench {
    /// Opens `data_directory` (or `PEERSPEC_HOME`, else `~/.peerspec`) exclusively for the named
    /// interface. Refusals arrive as `WorkbenchError::StoreRefused`.
    #[uniffi::constructor]
    pub async fn new(
        data_directory: Option<String>,
        interface: String,
    ) -> Result<Arc<Self>, WorkbenchError> {
        run(Lane::External, move |_| {
            Ok(Arc::new(Self {
                inner: Arc::new(core::Workbench::open(
                    data_directory.as_deref(),
                    &interface,
                )?),
                archived_directory: None,
            }))
        })
        .await
    }
    /// After the user confirmed Start fresh for a `NeedsFreshStart` refusal: archives the old
    /// directory beside itself and opens a new baseline store; see `archived_directory`.
    #[uniffi::constructor]
    pub async fn start_fresh(
        data_directory: Option<String>,
        interface: String,
    ) -> Result<Arc<Self>, WorkbenchError> {
        run(Lane::External, move |_| {
            let fresh = core::Workbench::start_fresh(data_directory.as_deref(), &interface)?;
            Ok(Arc::new(Self {
                inner: Arc::new(fresh.workbench),
                archived_directory: Some(fresh.archived_directory.to_string_lossy().into_owned()),
            }))
        })
        .await
    }
    /// The data directory this workbench holds, as resolved.
    pub fn data_directory(&self) -> String {
        self.inner.data_directory().to_string_lossy().into_owned()
    }
    /// Where Start fresh archived the earlier directory; absent for a normal open.
    pub fn archived_directory(&self) -> Option<String> {
        self.archived_directory.clone()
    }
    /// Cancels the long operation named `operation_id`. Always admitted; succeeds without effect
    /// for an unknown or finished identifier, and cancels an operation that has not started yet as
    /// soon as it starts.
    pub async fn cancel_operation(&self, operation_id: String) -> Result<(), WorkbenchError> {
        let operation = core::OperationId::new(operation_id)?;
        Ok(self.inner.cancel_operation(operation).await?)
    }
    pub async fn list_catalog(&self) -> Result<CatalogSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| inner.list_catalog())
            .await?
            .into())
    }
    /// Searches the cached project/specification catalog and retains matching parent context.
    pub async fn filter_catalog(&self, query: String) -> Result<CatalogSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(
            run(Lane::Interactive, move |_| inner.filter_catalog(&query))
                .await?
                .into(),
        )
    }
    pub async fn add_project(
        &self,
        operation_id: String,
        path: String,
        label: String,
        trust: ProjectTrust,
    ) -> Result<AddProjectResult, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(self
            .run_operation(Lane::External, operation_id, move |cancellation| {
                inner.add_project_with_cancellation(&path, &label, trust.into(), &cancellation)
            })
            .await?
            .into())
    }
    /// Records whether the user trusts the project's files (D39); work already running continues.
    pub async fn set_project_trust(
        &self,
        project_id: String,
        trust: ProjectTrust,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.set_project_trust(&project_id, trust.into())
        })
        .await?
        .into())
    }
    pub async fn refresh_project(
        &self,
        operation_id: String,
        project_id: String,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(self
            .run_operation(Lane::External, operation_id, move |cancellation| {
                inner.refresh_project_with_cancellation(&project_id, &cancellation)
            })
            .await?
            .into())
    }
    /// Refreshes only previously opened standalone paths; missing source retains archived history.
    pub async fn refresh_standalone_specifications(
        &self,
        operation_id: String,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(self
            .run_operation(Lane::External, operation_id, move |cancellation| {
                inner.refresh_standalone_specifications(&cancellation)
            })
            .await?
            .into())
    }
    /// Persists an explicit specification name without changing its source folder.
    pub async fn rename_specification(
        &self,
        specification_id: String,
        title: String,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.rename_specification(&specification_id, &title)
        })
        .await?
        .into())
    }
    /// Persists only the displayed project label against the observed lifecycle generation.
    /// The core cancels the project's running scans first.
    pub async fn rename_project(
        &self,
        project_id: String,
        label: String,
        expected_generation: u64,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.rename_project(&project_id, &label, expected_generation)
        })
        .await?
        .into())
    }
    /// Cancels discovery and hides retained project rows after the core's pending-operation checks.
    pub async fn remove_project(
        &self,
        project_id: String,
        expected_generation: u64,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.remove_project(&project_id, expected_generation)
        })
        .await?
        .into())
    }
    /// Completes an explicitly typed project-relative folder without saving or discovering specs.
    pub async fn complete_project_location(
        &self,
        project_id: String,
        prefix: String,
    ) -> Result<Vec<String>, WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::External, move |cancellation| {
            inner.complete_project_location(&project_id, &prefix, &cancellation)
        })
        .await
    }

    pub async fn set_project_roots(
        &self,
        operation_id: String,
        project_id: String,
        roots: Vec<String>,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(self
            .run_operation(Lane::External, operation_id, move |cancellation| {
                inner.set_project_roots_with_cancellation(&project_id, roots, &cancellation)
            })
            .await?
            .into())
    }
    pub async fn open_specification(
        &self,
        path: String,
    ) -> Result<SpecificationRow, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(
            run(Lane::Mutation, move |_| inner.open_specification(&path))
                .await?
                .into(),
        )
    }
    pub async fn repair_specification(
        &self,
        specification_id: String,
        path: String,
    ) -> Result<SpecificationRow, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.repair_specification(&specification_id, &path)
        })
        .await?
        .into())
    }
    pub async fn preview_creation(
        &self,
        project_id: String,
        root: String,
        folder: String,
    ) -> Result<CreationPlan, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |cancellation| {
            cancellation.check()?;
            inner.preview_creation(&project_id, &root, &folder)
        })
        .await?
        .into())
    }
    pub async fn create_specification(
        &self,
        project_id: String,
        root: String,
        title: String,
        folder: String,
        plan_id: String,
    ) -> Result<SpecificationRow, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |cancellation| {
            // Creation is canonical once started, so cancellation is checked only before its mutation.
            cancellation.check()?;
            inner.create_specification(&project_id, &root, &title, &folder, &plan_id)
        })
        .await?
        .into())
    }
    pub async fn list_documents(
        &self,
        specification_id: String,
    ) -> Result<Vec<DocumentEntry>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |cancellation| {
            inner.list_documents_with_cancellation(&specification_id, &cancellation)
        })
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
    }
    /// Lists documents without discarding the core's skipped-entry diagnostics.
    pub async fn document_inventory(
        &self,
        specification_id: String,
    ) -> Result<DocumentInventory, WorkbenchError> {
        let inner = self.inner.clone();
        let inventory = run(Lane::Interactive, move |cancellation| {
            inner.document_inventory_with_cancellation(&specification_id, &cancellation)
        })
        .await?;
        Ok(DocumentInventory {
            entries: inventory.entries.into_iter().map(Into::into).collect(),
            warnings: inventory.warnings,
        })
    }
    pub async fn read_document(
        &self,
        operation_id: String,
        specification_id: String,
        relative_path: String,
    ) -> Result<DocumentSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(self
            .run_operation(Lane::Interactive, operation_id, move |cancellation| {
                inner.read_document_with_cancellation(
                    &specification_id,
                    &relative_path,
                    &cancellation,
                )
            })
            .await?
            .into())
    }
    /// Returns the revision `read_document` would report for the saved bytes, without rendering,
    /// reading images or storing anything.
    pub async fn document_revision(
        &self,
        specification_id: String,
        relative_path: String,
    ) -> Result<String, WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Interactive, move |cancellation| {
            inner.document_revision_with_cancellation(
                &specification_id,
                &relative_path,
                &cancellation,
            )
        })
        .await
    }
    /// Converts current renderer endpoints into exact source coordinates without creating a discussion.
    pub async fn resolve_rendered_selection(
        &self,
        specification_id: String,
        relative_path: String,
        expected_revision: String,
        selection: RenderedSelection,
    ) -> Result<DocumentSelection, WorkbenchError> {
        let inner = self.inner.clone();
        let value = run(Lane::Interactive, move |_| {
            inner.resolve_rendered_selection(
                &specification_id,
                &relative_path,
                &expected_revision,
                core::RenderedSelection {
                    start_span: selection.start_span,
                    start_offset: selection.start_offset,
                    end_span: selection.end_span,
                    end_offset: selection.end_offset,
                },
            )
        })
        .await?;
        Ok(DocumentSelection {
            start_utf16: value.start_utf16,
            end_utf16: value.end_utf16,
            kind: value.kind.into(),
        })
    }
    pub async fn read_asset(
        &self,
        specification_id: String,
        relative_path: String,
    ) -> Result<AssetData, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |cancellation| {
            inner.read_asset_with_cancellation(&specification_id, &relative_path, &cancellation)
        })
        .await?
        .into())
    }
}

uniffi::setup_scaffolding!();
