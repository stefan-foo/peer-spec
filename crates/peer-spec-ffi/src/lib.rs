//! Generated native-language boundary. Rust definitions own this contract; generated Swift is never edited.
mod agent;
mod conversations;
mod deletion;
mod preferences;
mod prompts;
mod references;
mod refinement;
mod repository;
mod review;
mod scheduling;
mod skills;
mod storage;
use peer_spec_core as core;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::task::{Context, Poll, Waker};

const WORKER_COUNT: usize = 2;
const QUEUE_CAPACITY: usize = 16;
type Job = Box<dyn FnOnce() + Send + 'static>;

/// A process-wide, bounded executor keeps native callers off the UI actor without admitting an unbounded backlog.
struct Dispatcher {
    queue: mpsc::SyncSender<Job>,
}
impl Dispatcher {
    fn global() -> Result<&'static Self, WorkbenchError> {
        static DISPATCHER: OnceLock<Result<Dispatcher, String>> = OnceLock::new();
        match DISPATCHER.get_or_init(Self::start) {
            Ok(dispatcher) => Ok(dispatcher),
            Err(message) => Err(WorkbenchError::RecoveryRequired {
                message: format!("The native worker could not start: {message}"),
            }),
        }
    }

    fn start() -> Result<Self, String> {
        let (sender, receiver) = mpsc::sync_channel::<Job>(QUEUE_CAPACITY);
        let receiver = Arc::new(Mutex::new(receiver));
        for index in 0..WORKER_COUNT {
            let receiver = receiver.clone();
            std::thread::Builder::new()
                .name(format!("peer-spec-worker-{index}"))
                .spawn(move || {
                    loop {
                        let job = match receiver.lock() {
                            Ok(receiver) => receiver.recv(),
                            Err(_) => return,
                        };
                        match job {
                            Ok(job) => job(),
                            Err(_) => return,
                        }
                    }
                })
                .map_err(|error| error.to_string())?;
        }
        Ok(Self { queue: sender })
    }
}

/// A dispatched native request wakes UniFFI when its bounded worker completes; dropping it requests cancellation.
struct NativeTask<T> {
    receiver: mpsc::Receiver<Result<T, WorkbenchError>>,
    waker: Arc<Mutex<Option<Waker>>>,
    cancellation: core::Cancellation,
}
impl<T> Future for NativeTask<T> {
    type Output = Result<T, WorkbenchError>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        match self.receiver.try_recv() {
            Ok(result) => return Poll::Ready(result),
            Err(mpsc::TryRecvError::Disconnected) => {
                return Poll::Ready(Err(WorkbenchError::RecoveryRequired {
                    message: "The native worker stopped before completing its request.".into(),
                }));
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        match self.waker.lock() {
            Ok(mut waker) => *waker = Some(context.waker().clone()),
            Err(_) => {
                return Poll::Ready(Err(WorkbenchError::RecoveryRequired {
                    message: "The native worker wake state was interrupted.".into(),
                }));
            }
        }
        match self.receiver.try_recv() {
            Ok(result) => Poll::Ready(result),
            Err(mpsc::TryRecvError::Disconnected) => {
                Poll::Ready(Err(WorkbenchError::RecoveryRequired {
                    message: "The native worker stopped before completing its request.".into(),
                }))
            }
            Err(mpsc::TryRecvError::Empty) => Poll::Pending,
        }
    }
}
impl<T> Drop for NativeTask<T> {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

fn dispatch<T, F>(
    cancellation: core::Cancellation,
    operation: F,
) -> Result<NativeTask<T>, WorkbenchError>
where
    T: Send + 'static,
    F: FnOnce(core::Cancellation) -> Result<T, WorkbenchError> + Send + 'static,
{
    dispatch_on(Dispatcher::global()?, cancellation, operation)
}

/// Separate bounded queues keep long background transformations from occupying storage/UI workers.
fn dispatch_on<T, F>(
    dispatcher: &Dispatcher,
    cancellation: core::Cancellation,
    operation: F,
) -> Result<NativeTask<T>, WorkbenchError>
where
    T: Send + 'static,
    F: FnOnce(core::Cancellation) -> Result<T, WorkbenchError> + Send + 'static,
{
    let (sender, receiver) = mpsc::sync_channel(1);
    let waker = Arc::new(Mutex::new(None::<Waker>));
    let wake_on_finish = waker.clone();
    let task_cancellation = cancellation.clone();
    dispatcher
        .queue
        .try_send(Box::new(move || {
            let result = match task_cancellation.check() {
                Ok(()) => operation(task_cancellation),
                Err(error) => Err(error.into()),
            };
            let _ = sender.send(result);
            let waker = wake_on_finish
                .lock()
                .ok()
                .and_then(|mut waker| waker.take());
            if let Some(waker) = waker {
                waker.wake();
            }
        }))
        .map_err(|error| match error {
            mpsc::TrySendError::Full(_) => WorkbenchError::Limit {
                message: "Too many native requests are pending. Try again shortly.".into(),
            },
            mpsc::TrySendError::Disconnected(_) => WorkbenchError::RecoveryRequired {
                message: "The native worker is unavailable. Restart Peer Spec.".into(),
            },
        })?;
    Ok(NativeTask {
        receiver,
        waker,
        cancellation,
    })
}

/// Native-visible failures retain the responsible core error category and actionable detail.
#[derive(Debug, uniffi::Error)]
pub enum WorkbenchError {
    InvalidInput {
        message: String,
    },
    Unavailable {
        message: String,
    },
    Conflict {
        message: String,
    },
    Limit {
        message: String,
    },
    Storage {
        message: String,
    },
    Io {
        message: String,
    },
    InvalidEncoding {
        message: String,
    },
    RecoveryRequired {
        message: String,
    },
    NotFound {
        message: String,
    },
    /// The data directory was refused before the store opened; `refusal` carries the typed reason.
    StoreRefused {
        refusal: StoreRefusal,
        message: String,
    },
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
    CloudProviderRoot {
        path: String,
    },
    /// Offer Start fresh, which archives the directory beside itself.
    NeedsFreshStart {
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
            core::StoreRefusal::CloudProviderRoot { path } => Self::CloudProviderRoot { path },
            core::StoreRefusal::NeedsFreshStart { path } => Self::NeedsFreshStart { path },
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
            Self::InvalidInput { message }
            | Self::Unavailable { message }
            | Self::Conflict { message }
            | Self::Limit { message }
            | Self::Storage { message }
            | Self::Io { message }
            | Self::InvalidEncoding { message }
            | Self::RecoveryRequired { message }
            | Self::NotFound { message }
            | Self::StoreRefused { message, .. } => message,
        };
        f.write_str(message)
    }
}
impl std::error::Error for WorkbenchError {}
impl From<core::WorkbenchError> for WorkbenchError {
    fn from(error: core::WorkbenchError) -> Self {
        let message = error.to_string();
        match error {
            core::WorkbenchError::InvalidInput(_) => Self::InvalidInput { message },
            core::WorkbenchError::Unavailable(_) => Self::Unavailable { message },
            core::WorkbenchError::Conflict(_) => Self::Conflict { message },
            core::WorkbenchError::Limit(_) => Self::Limit { message },
            core::WorkbenchError::Storage(_) => Self::Storage { message },
            core::WorkbenchError::Io(_) => Self::Io { message },
            core::WorkbenchError::InvalidEncoding(_) => Self::InvalidEncoding { message },
            core::WorkbenchError::RecoveryRequired(_) => Self::RecoveryRequired { message },
            core::WorkbenchError::NotFound(_) => Self::NotFound { message },
            core::WorkbenchError::StoreRefused(refusal) => Self::StoreRefused {
                refusal: refusal.into(),
                message,
            },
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

/// An owned native handle to one serialized Rust workbench. Dropping a view does not transfer state ownership.
#[derive(uniffi::Object)]
pub struct Workbench {
    inner: Arc<core::Workbench>,
    scans: Mutex<HashMap<String, core::Cancellation>>,
    /// Set only for a workbench created by Start fresh.
    archived_directory: Option<String>,
}
impl Workbench {
    fn cancel_scan(&self, project_id: &str) -> Result<(), WorkbenchError> {
        let mut scans = self
            .scans
            .lock()
            .map_err(|_| WorkbenchError::RecoveryRequired {
                message: "An interrupted native request requires restarting Peer Spec.".into(),
            })?;
        if let Some(previous) = scans.remove(project_id) {
            previous.cancel();
        }
        Ok(())
    }

    fn cancellation(&self, project_id: Option<&str>) -> Result<core::Cancellation, WorkbenchError> {
        let cancellation = core::Cancellation::new();
        let Some(project_id) = project_id else {
            return Ok(cancellation);
        };
        let mut scans = self
            .scans
            .lock()
            .map_err(|_| WorkbenchError::RecoveryRequired {
                message: "An interrupted native request requires restarting Peer Spec.".into(),
            })?;
        if let Some(previous) = scans.insert(project_id.into(), cancellation.clone()) {
            previous.cancel();
        }
        Ok(cancellation)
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
        dispatch(core::Cancellation::new(), move |_| {
            Ok(Arc::new(Self {
                inner: Arc::new(core::Workbench::open(
                    data_directory.as_deref(),
                    &interface,
                )?),
                scans: Mutex::new(HashMap::new()),
                archived_directory: None,
            }))
        })?
        .await
    }
    /// After the user confirmed Start fresh for a `NeedsFreshStart` refusal: archives the old
    /// directory beside itself and opens a new baseline store; see `archived_directory`.
    #[uniffi::constructor]
    pub async fn start_fresh(
        data_directory: Option<String>,
        interface: String,
    ) -> Result<Arc<Self>, WorkbenchError> {
        dispatch(core::Cancellation::new(), move |_| {
            let fresh = core::Workbench::start_fresh(data_directory.as_deref(), &interface)?;
            Ok(Arc::new(Self {
                inner: Arc::new(fresh.workbench),
                scans: Mutex::new(HashMap::new()),
                archived_directory: Some(fresh.archived_directory.to_string_lossy().into_owned()),
            }))
        })?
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
    pub async fn list_catalog(&self) -> Result<CatalogSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(
            dispatch(self.cancellation(None)?, move |_| Ok(inner.list_catalog()?))?
                .await?
                .into(),
        )
    }
    /// Searches the cached project/specification catalog and retains matching parent context.
    pub async fn filter_catalog(&self, query: String) -> Result<CatalogSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(self.cancellation(None)?, move |_| {
            Ok(inner.filter_catalog(&query)?)
        })?
        .await?
        .into())
    }
    pub async fn add_project(
        &self,
        path: String,
        label: String,
    ) -> Result<AddProjectResult, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(self.cancellation(None)?, move |cancellation| {
            Ok(inner.add_project_with_cancellation(&path, &label, &cancellation)?)
        })?
        .await?
        .into())
    }
    pub async fn refresh_project(
        &self,
        project_id: String,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let cancellation = self.cancellation(Some(&project_id))?;
        let inner = self.inner.clone();
        Ok(dispatch(cancellation, move |cancellation| {
            Ok(inner.refresh_project_with_cancellation(&project_id, &cancellation)?)
        })?
        .await?
        .into())
    }
    /// Refreshes only previously opened standalone paths; missing source retains archived history.
    pub async fn refresh_standalone_specifications(
        &self,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(self.cancellation(None)?, move |cancellation| {
            Ok(inner.refresh_standalone_specifications(&cancellation)?)
        })?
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
        Ok(dispatch(self.cancellation(None)?, move |_| {
            Ok(inner.rename_specification(&specification_id, &title)?)
        })?
        .await?
        .into())
    }
    /// Persists only the displayed project label against the observed lifecycle generation.
    pub async fn rename_project(
        &self,
        project_id: String,
        label: String,
        expected_generation: u64,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        self.cancel_scan(&project_id)?;
        let inner = self.inner.clone();
        Ok(dispatch(self.cancellation(None)?, move |_| {
            Ok(inner.rename_project(&project_id, &label, expected_generation)?)
        })?
        .await?
        .into())
    }
    /// Cancels discovery and hides retained project rows after the core's pending-operation checks.
    pub async fn remove_project(
        &self,
        project_id: String,
        expected_generation: u64,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        self.cancel_scan(&project_id)?;
        let inner = self.inner.clone();
        Ok(dispatch(self.cancellation(None)?, move |_| {
            Ok(inner.remove_project(&project_id, expected_generation)?)
        })?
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
        dispatch(self.cancellation(None)?, move |cancellation| {
            Ok(inner.complete_project_location(&project_id, &prefix, &cancellation)?)
        })?
        .await
    }

    pub async fn set_project_roots(
        &self,
        project_id: String,
        roots: Vec<String>,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let cancellation = self.cancellation(Some(&project_id))?;
        let inner = self.inner.clone();
        Ok(dispatch(cancellation, move |cancellation| {
            Ok(inner.set_project_roots_with_cancellation(&project_id, roots, &cancellation)?)
        })?
        .await?
        .into())
    }
    pub async fn open_specification(
        &self,
        path: String,
    ) -> Result<SpecificationRow, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(self.cancellation(None)?, move |_| {
            Ok(inner.open_specification(&path)?)
        })?
        .await?
        .into())
    }
    pub async fn repair_specification(
        &self,
        specification_id: String,
        path: String,
    ) -> Result<SpecificationRow, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(self.cancellation(None)?, move |_| {
            Ok(inner.repair_specification(&specification_id, &path)?)
        })?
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
        Ok(dispatch(self.cancellation(None)?, move |cancellation| {
            cancellation.check()?;
            Ok(inner.preview_creation(&project_id, &root, &folder)?)
        })?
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
        Ok(dispatch(self.cancellation(None)?, move |cancellation| {
            // Creation is canonical once started, so cancellation is checked only before its mutation.
            cancellation.check()?;
            Ok(inner.create_specification(&project_id, &root, &title, &folder, &plan_id)?)
        })?
        .await?
        .into())
    }
    pub async fn list_documents(
        &self,
        specification_id: String,
    ) -> Result<Vec<DocumentEntry>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(self.cancellation(None)?, move |cancellation| {
            Ok(inner.list_documents_with_cancellation(&specification_id, &cancellation)?)
        })?
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
    }
    pub async fn read_document(
        &self,
        specification_id: String,
        relative_path: String,
    ) -> Result<DocumentSnapshot, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(self.cancellation(None)?, move |cancellation| {
            Ok(inner.read_document_with_cancellation(
                &specification_id,
                &relative_path,
                &cancellation,
            )?)
        })?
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
        dispatch(self.cancellation(None)?, move |cancellation| {
            Ok(inner.document_revision_with_cancellation(
                &specification_id,
                &relative_path,
                &cancellation,
            )?)
        })?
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
        let value = dispatch(self.cancellation(None)?, move |_| {
            Ok(inner.resolve_rendered_selection(
                &specification_id,
                &relative_path,
                &expected_revision,
                core::RenderedSelection {
                    start_span: selection.start_span,
                    start_offset: selection.start_offset,
                    end_span: selection.end_span,
                    end_offset: selection.end_offset,
                },
            )?)
        })?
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
        Ok(dispatch(self.cancellation(None)?, move |cancellation| {
            Ok(inner.read_asset_with_cancellation(
                &specification_id,
                &relative_path,
                &cancellation,
            )?)
        })?
        .await?
        .into())
    }
    pub async fn read_captured_asset(
        &self,
        resource_id: String,
    ) -> Result<AssetData, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(self.cancellation(None)?, move |_| {
            Ok(inner.read_captured_asset(&resource_id)?)
        })?
        .await?
        .into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn dropped_polled_task_cancels_the_running_worker_operation() {
        let (started_sender, started_receiver) = mpsc::channel();
        let (stopped_sender, stopped_receiver) = mpsc::channel();
        let mut task = dispatch(core::Cancellation::new(), move |cancellation| {
            started_sender.send(()).unwrap();
            loop {
                if let Err(error) = cancellation.check() {
                    stopped_sender.send(()).unwrap();
                    return Err::<(), WorkbenchError>(error.into());
                }
                std::thread::yield_now();
            }
        })
        .unwrap();
        started_receiver
            .recv_timeout(Duration::from_secs(1))
            .unwrap();

        let mut context = Context::from_waker(Waker::noop());
        assert!(matches!(
            Pin::new(&mut task).poll(&mut context),
            Poll::Pending
        ));
        drop(task);
        stopped_receiver
            .recv_timeout(Duration::from_secs(1))
            .unwrap();
    }
}

uniffi::setup_scaffolding!();
