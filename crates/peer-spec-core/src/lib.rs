//! PeerSpec's reusable workbench: catalog, exact files, persistence and document presentation.
//! Native clients own view state. Serialized commands own all durable/catalog state in this crate.
pub mod agent;
pub mod anchors;
mod application_job;
pub mod attachments;
mod base64;
mod bounded_process;
mod cancellation;
mod catalog;
mod catalog_view;
mod change_feed;
pub mod collaboration;
pub mod conversations;
mod creation;
mod design;
pub mod design_protocol;
mod diagnostics;
mod diagnostics_log;
mod digest;
pub mod discussions;
pub mod domain;
pub mod execution;
pub mod extension_commands;
mod files;
pub mod heading_anchor;
mod instrumentation;
mod journal;
mod json_process;
mod local_history;
mod operations;
mod options_block;
mod own_changes;
pub mod peer_tokens;
pub mod people;
pub mod phone_access;
mod platform;
pub mod plugins;
pub mod preferences;
mod projects;
mod reader;
mod recovery;
pub mod references;
pub mod renderer_protocol;
pub mod repository;
pub mod review;
pub mod skill_mentions;
pub mod source_diff;
mod spec_path;
pub mod spec_references;
mod storage;
pub mod storage_maintenance;
#[cfg(test)]
mod test_support;
mod watch;
pub mod web_browser;
mod wire;
mod workbench_state;
pub use agent::tools::app_view::{AppViewDecision, AppViewState, PendingAppView};
pub use application_job::{
    ApplicationContainment, ApplicationJobError, contain_application_processes,
    launch_outside_application_job,
};
pub use cancellation::Cancellation;
pub use catalog_view::{
    CatalogPresentation, CatalogSort, CatalogVisibility, ProjectSort, SpecificationSort,
};
pub use change_feed::{
    ChangeKind, ChangeNotice, LONGEST_WAIT, OperationOutcome, OperationProgress, SUBSCRIBER_QUEUE,
    SettingsArea,
};
pub use collaboration::hosting::{
    GeneralAccess, ShareOptions, SharePerson, ShareRequest, ShareState, ShareStatus,
};
pub use design::arrange::{ArrangeEdit, MAXIMUM_ARRANGE_EDITS, StepStart};
pub use design::canvas::{
    CanvasContent, CanvasDocument, CanvasLayout, CanvasNode, CanvasNodeKind, CanvasProblem,
    CanvasSide, CanvasStep, ScreenResolution,
};
pub use design::custom_properties::{CustomProperty, CustomPropertyKind, TokenSource};
pub use design::edit::{DesignEdit, DesignEditElement, StyleProperty};
pub use design::look::{LOOK_TIMEOUT, LookedPicture, PendingLook};
pub use design::pictures::{CanvasPicture, PICTURE_CACHE_LIMIT, ScreenPictureKey};
pub use design::request_context::PictureRole;
pub use design::requests::{
    CaptureResult, CapturedPicture, DesignAction, DesignDraft, DesignDraftInput,
    DesignPictureContent, DesignPlace, DesignPlaceBox, DesignPlaceDetails, DesignPlaceInput,
    DesignPlaceTarget, DesignRequestListing, DesignSubmitRequest, DesignViewport, DraftRevision,
    MAXIMUM_PICTURE_EDGE, MAXIMUM_PICTURES, MessageDesignPicture, ScreenOnCanvas, ShownDesignPlace,
    ShownDesignRequest,
};
pub use design::results::{
    AppliedResult, CanvasResult, CanvasResultScreen, CookingRequest, DesignRequestState,
    DesignResult, DesignResults, ResultPlace,
};
pub use design::review::{DesignReviewScreen, DesignReviewViews};
pub use design::source_map::ChangedElements;
pub use design::system::{
    CanvasComponents, ComponentUsage, DesignComponent, DesignSystem, UsedScreen,
};
pub use design::variations::{KeptVariation, ResultVariation};
pub use design::views::{
    BlockedKind, BlockedReason, BlockedRequest, DesignBody, DesignRefusal, DesignRefusalStatus,
    DesignServed, DesignView, DesignViewAccounting, DesignViewCopy, DesignViewRequest,
    DesignViewSource, HistorySide, ReplacedView, design_content_security_policy,
};
pub use diagnostics::{DiagnosticsExport, HostDiagnosticFacts};
pub use diagnostics_log::{LogLevel, record_application_event};
pub use domain::*;
pub use execution::{Executor, ExecutorConfig, Lane, LaneLimits};
pub use instrumentation::HistogramSnapshot;
pub use local_history::{HistoryKind, HistoryScope, OldestVersion, VersionEntry, VersionHistory};
pub use operations::OperationId;
pub use own_changes::{OwnChangeKind, OwnChangeReceipt};
pub use plugins::snapshots::MAXIMUM_VIEWER_SNAPSHOT_BYTES;
pub use plugins::{
    InstalledPlugin, PluginAsset, PluginImportDestination, PluginImportRequest, PluginImporter,
    PluginPackagePreview, PluginViewer, ReviewSide, ReviewViewerFile, ReviewViewers, ViewerAsk,
    ViewerAskContext, ViewerAskDecisions, ViewerAskReceipt, ViewerAskRequest, ViewerAskResult,
    ViewerAskTurn, ViewerContextLabel, ViewerConversation, ViewerDraftRequest, ViewerEditReceipt,
    ViewerPrivateState, ViewerPrivateTarget, ViewerResultState, ViewerUndo,
};
pub use recovery::{RecoveryAction, RecoveryBlocker, RecoveryBlockerKind, RecoveryScope};
use std::path::{Path, PathBuf};
use std::sync::Arc;
pub use watch::{OpenDocument, WatchOwner, WatchRoot, WatchRoots};
pub(crate) use workbench_state::{CoreState, WriterSection};

/// Interface name recorded by [`Workbench::new`], the explicit-directory entry used by core tests
/// and tools that do not name themselves.
const CORE_INTERFACE: &str = "PeerSpec core";

/// A local workbench: one serialized SQLite writer, a read pool and the published catalog used for
/// filtering, shared with its agent workers and queue dispatchers (see [`CoreState`]).
///
/// It exclusively holds its data directory from construction until the last clone of its core
/// state is dropped; see [`Workbench::open`]. Native clients receive independent value snapshots.
pub struct Workbench {
    core: Arc<CoreState>,
    agents: Arc<agent::AgentRuntime>,
    scheduling: agent::scheduling::SchedulingRuntime,
    data_directory: PathBuf,
}
impl Drop for Workbench {
    /// The owning workbench (the one [`Workbench::open`] returned, not the handles its queue
    /// dispatchers and run workers use) stops everything that writes to its store before its
    /// state is released: it marks the runtime closing, so no follow-up is delivered and no queue
    /// starts, then cancels and joins the queue dispatchers (none admits a turn afterwards), then
    /// cancels and joins every run worker, including one that is settling follow-ups. Handles
    /// stop and join nothing, so no thread ever joins itself.
    fn drop(&mut self) {
        if !self.scheduling.is_owner() {
            return;
        }
        self.core.collaboration.close();
        self.agents.begin_closing(&self.core);
        // A tool call waiting for a look ends at once, so no run worker waits for the host.
        self.core.design_looks().close();
        self.scheduling.shut_down();
        self.agents.stop_and_join_workers();
        self.core.peer_spec_tools().close();
        self.core.close_context_processes();
        self.core.opencode_servers().close();
        self.core.plugin_sessions().close();
    }
}

/// A baseline store opened by [`Workbench::start_fresh`], with the archived earlier directory.
/// The core never opens, modifies or deletes the archive.
pub struct FreshStart {
    pub workbench: Workbench,
    pub archived_directory: PathBuf,
}
impl Workbench {
    /// Resolves, checks, locks and opens a data directory for `interface` (REQ-051).
    ///
    /// The directory is `data_directory` when given, else `PEERSPEC_HOME`, else `~/.peerspec`;
    /// it is created owner-only. Network filesystems, unwritable directories, a directory held
    /// by another workbench, a store from before the baseline and a store from a newer version
    /// are refused with [`WorkbenchError::StoreRefused`]; no other
    /// directory is tried. The lock is taken before the store is read, so a refused open runs no
    /// recovery, scan, watcher or provider. Opening never starts a provider, network service or
    /// source scan.
    pub fn open(data_directory: Option<&str>, interface: &str) -> Result<Self, WorkbenchError> {
        let path = storage::data_directory::resolve_for_process(data_directory)?;
        Self::from_store(storage::Store::open(storage::DataDirectory::acquire(
            &path, interface,
        )?)?)
    }

    /// The data directory [`Workbench::open`] and [`Workbench::start_fresh`] would use for
    /// `data_directory`, without opening, creating or locking it. An interface keys per-directory
    /// state (single instance, window state) by it before it opens the workbench.
    pub fn resolve_data_directory(data_directory: Option<&str>) -> Result<PathBuf, WorkbenchError> {
        storage::data_directory::resolve_for_process(data_directory)
    }

    /// Opens an explicit data directory as [`Workbench::open`] does, without consulting the
    /// environment. Used by tests and tools that already know their directory.
    pub fn new(data_directory: &str) -> Result<Self, WorkbenchError> {
        Self::open(Some(data_directory), CORE_INTERFACE)
    }

    /// Start fresh after the user confirmed it for a refused pre-baseline store (REQ-051.5).
    ///
    /// Holding the old directory's lock, re-checks that it still holds a store from before the
    /// baseline, renames it without replacing anything to `<name>-archived-<UTC yyyymmdd-hhmmss>`
    /// beside it, then creates, locks and opens a new baseline directory at the original path.
    /// On Windows the old directory's own lock is closed for the rename and the sibling
    /// `<name>.start-fresh.lock` guards both directories instead (SPEC-008 design §4.6).
    /// Nothing is deleted. A failed rename leaves the original untouched and returns the error.
    pub fn start_fresh(
        data_directory: Option<&str>,
        interface: &str,
    ) -> Result<FreshStart, WorkbenchError> {
        let path = storage::data_directory::resolve_for_process(data_directory)?;
        let previous = storage::DataDirectory::acquire_for_start_fresh(&path, interface)?;
        match storage::inspect(&path)? {
            storage::StoreGeneration::PreBaseline => {}
            storage::StoreGeneration::Newer => {
                return Err(WorkbenchError::StoreRefused(
                    StoreRefusal::CreatedByNewerVersion {
                        path: path.to_string_lossy().into_owned(),
                    },
                ));
            }
            storage::StoreGeneration::Unrelated => {
                return Err(WorkbenchError::StoreRefused(
                    StoreRefusal::NotADataDirectory {
                        path: path.to_string_lossy().into_owned(),
                    },
                ));
            }
            storage::StoreGeneration::Empty | storage::StoreGeneration::Baseline { .. } => {
                return Err(WorkbenchError::Conflict(format!(
                    "The data directory {} no longer needs a fresh start. Open it normally.",
                    path.display()
                )));
            }
        }
        let archived = previous.archive(std::time::SystemTime::now())?;
        let archived_directory = archived.path().to_owned();
        let opened = archived
            .acquire_replacement(interface)
            .and_then(storage::Store::open)
            .and_then(Self::from_store);
        // The archive stays guarded until its replacement is held, so no other process can open
        // either directory in between.
        drop(archived);
        match opened {
            Ok(workbench) => Ok(FreshStart {
                workbench,
                archived_directory,
            }),
            Err(error) => Err(WorkbenchError::RecoveryRequired(format!(
                "The earlier data was archived at {}, but a new data directory could not be opened at {}: {error}",
                archived_directory.display(),
                path.display()
            ))),
        }
    }

    /// The data directory this workbench holds, as resolved (not canonicalized).
    pub fn data_directory(&self) -> &Path {
        &self.data_directory
    }

    /// Recovers interrupted work, then shares the store (design §4.3). Agent runs, source
    /// operations, editing-queue activations and creation journals are recovered in that order,
    /// each record independently: a record that cannot be recovered becomes a recovery blocker
    /// for its specification, project or discussion ([`Workbench::recovery_blockers`]) and never
    /// prevents opening. Only a store that cannot be read at all refuses to open.
    fn from_store(store: storage::Store) -> Result<Self, WorkbenchError> {
        // First, so the warnings recovery reports are logged in this directory. The core state
        // keeps the hold; a failed open releases it here.
        let log = diagnostics_log::attach(&store.directory);
        // The replaced app-wide auto-accept file seeds Access once (SPEC-035 D4).
        // The replaced prompt templates become the instructions once (SPEC-035 D11).
        agent::prompts::adopt_legacy_templates(&store)?;
        let runs = agent::recover(&store)?.failures;
        // Follow-ups are never sent automatically after a restart; the person sends them again.
        agent::hold_follow_ups_after_restart(&store.connection)?;
        // Shared-specification replicas reconnect only when the person asks.
        collaboration::replica::pause_after_restart(&store.connection)?;
        let mut operations: Vec<_> = review::recover(&store)?
            .into_iter()
            .map(|unrecorded| {
                (
                    unrecorded.specification_id,
                    unrecorded.operation_id,
                    unrecorded.diagnostic,
                )
            })
            .collect();
        // Own changes share the source reservation and its blockers (SPEC-024 §22).
        operations.extend(own_changes::recover(&store)?.into_iter().map(|unrecorded| {
            (
                unrecorded.specification_id,
                unrecorded.operation_id,
                unrecorded.diagnostic,
            )
        }));
        // Local history's retention and store cap, as after each append (SPEC-024 §26). A failure
        // keeps more history than the limits allow until the next append; it never blocks opening.
        if let Err(error) = local_history::enforce_limits(&store.connection, &store.directory) {
            diagnostics_log::warning(
                "local_history",
                format_args!(
                    "the limits could not be applied at start-up ({}).",
                    error.code()
                ),
            );
        }
        let activations = agent::scheduling::activate(&store)?;
        let mut session = recovery::RegistryState {
            operations,
            creations: Vec::new(),
            runs,
            activations,
        };
        let initial = store.retained_catalog()?;
        let mut warnings = Vec::new();
        for project in &initial.projects {
            match creation::recover(&store, project) {
                Ok(unrecorded) => {
                    session
                        .creations
                        .extend(unrecorded.into_iter().map(|creation| {
                            (
                                creation.project_id,
                                creation.operation_id,
                                creation.diagnostic,
                            )
                        }))
                }
                // The project's creations could not even be listed.
                Err(error) => warnings.push((project.id.clone(), error.to_string())),
            }
        }
        let mut catalog = store.catalog()?;
        for (id, warning) in warnings {
            if let Some(project) = catalog.projects.iter_mut().find(|p| p.id == id) {
                project.warnings.push(warning);
            }
        }
        let data_directory = store.directory.clone();
        let workbench = Self {
            core: Arc::new(CoreState::new(
                store,
                catalog,
                recovery::RecoveryRegistry::new(session),
                log,
            )?),
            agents: Arc::new(agent::AgentRuntime::default()),
            scheduling: agent::scheduling::SchedulingRuntime::default(),
            data_directory,
        };
        // In-place turns that ended without their turn change (the app stopped first) get it now,
        // after the source operations above were recovered (SPEC-035 D5).
        agent::record_unsettled_in_place(&workbench.core);
        Ok(workbench)
    }
    /// Enters the serialized writer for one short section; see [`CoreState::writer`].
    pub(crate) fn writer(&self) -> Result<WriterSection<'_>, WorkbenchError> {
        self.core.writer()
    }
    /// Returns the published catalog with each specification's last committed activity.
    ///
    /// The published snapshot itself is never modified by reading: activity is read through the
    /// read pool into the returned copy (REQ-050.8).
    pub fn list_catalog(&self) -> Result<CatalogSnapshot, WorkbenchError> {
        Ok(self.catalog_with_activity()?.1)
    }
    /// Searches cached project and specification names and paths without reading source files.
    /// A matching project retains all children; a matching specification retains its parent.
    pub fn filter_catalog(&self, query: &str) -> Result<CatalogSnapshot, WorkbenchError> {
        Ok(catalog::filter(&self.list_catalog()?, query))
    }
    pub fn open_specification(&self, path: &str) -> Result<SpecificationRow, WorkbenchError> {
        let (path, identity) = files::canonical_directory(Path::new(path))?;
        let root = files::open_root(&path, Some(&identity))?;
        let observed =
            files::inspect_candidate_with_cancellation(&root, 0, &mut 0, &Cancellation::new())?;
        let mut state = self.writer()?;
        files::open_root(&path, Some(&identity))?;
        state.store.require_open_specification_project(&identity)?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let id = catalog::register_spec(&state.store, &path, &identity, None, "")?;
        transaction.execute(
            "UPDATE specifications SET modified_at=?1 WHERE id=?2",
            rusqlite::params![observed.modified_at, id],
        )?;
        transaction.commit()?;
        state.publish_catalog()?;
        specification(&state.catalog(), &id)
    }
    /// Saves an explicit display name, including when it equals the current folder name.
    /// Subsequent discovery preserves it. This does not rename or write source files.
    pub fn rename_specification(
        &self,
        specification_id: &str,
        title: &str,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let title = title.trim();
        if title.is_empty() {
            return Err(WorkbenchError::InvalidInput(
                "Give the specification a name.".into(),
            ));
        }
        let mut state = self.writer()?;
        specification(&state.catalog(), specification_id)?;
        state.store.connection.execute(
            "UPDATE specifications SET title=?1,title_is_manual=1 WHERE id=?2",
            rusqlite::params![title, specification_id],
        )?;
        state.publish_catalog()?;
        Ok((*state.catalog()).clone())
    }

    /// Repairs a locator only when the selected folder retains the exact registered filesystem identity.
    pub fn repair_specification(
        &self,
        specification_id: &str,
        path: &str,
    ) -> Result<SpecificationRow, WorkbenchError> {
        let (path, actual) = files::canonical_directory(Path::new(path))?;
        let mut state = self.writer()?;
        let expected = state.store.spec_identity(specification_id)?;
        if actual != expected {
            return Err(WorkbenchError::Conflict(
                "This is a different folder. Open it separately to preserve the original history."
                    .into(),
            ));
        }
        let transaction = state.store.connection.unchecked_transaction()?;
        catalog::register_spec(&state.store, &path, &actual, None, "")?;
        state.store.connection.execute(
            "UPDATE specifications SET project_id=NULL,relative_path='' WHERE id=?",
            [specification_id],
        )?;
        transaction.commit()?;
        state.publish_catalog()?;
        specification(&state.catalog(), specification_id)
    }
    /// Inspects the destination's parents without the writer, then remembers the plan.
    pub fn preview_creation(
        &self,
        project_id: &str,
        root: &str,
        folder: &str,
    ) -> Result<CreationPlan, WorkbenchError> {
        let project = project(&self.core.catalog(), project_id)?;
        let expected = storage::project_identity(&*self.core.reads()?, project_id)?;
        let prepared = creation::preview(&project, &expected, root, folder)?;
        let mut state = self.writer()?;
        if state.creation_previews.len() >= 64 {
            state.creation_previews.clear()
        }
        let plan = prepared.plan.clone();
        state
            .creation_previews
            .insert(plan.plan_id.clone(), prepared);
        Ok(plan)
    }
    pub fn create_specification(
        &self,
        project_id: &str,
        root: &str,
        title: &str,
        folder: &str,
        plan_id: &str,
    ) -> Result<SpecificationRow, WorkbenchError> {
        self.create_with_manifest(
            project_id,
            root,
            title,
            folder,
            plan_id,
            || creation::readme_manifest(&self.core, title),
            |_, _| Ok(()),
        )
    }

    /// Both manual creation and a confirmed import publish through the same exclusive journal.
    fn create_with_manifest(
        &self,
        project_id: &str,
        root: &str,
        title: &str,
        folder: &str,
        plan_id: &str,
        prepare: impl FnOnce() -> Result<Vec<creation::ManifestEntry>, WorkbenchError>,
        authorize: impl FnOnce(&rusqlite::Connection, &std::path::Path) -> Result<(), WorkbenchError>,
    ) -> Result<SpecificationRow, WorkbenchError> {
        let project = project(&self.core.catalog(), project_id)?;
        let prepared = self
            .writer()?
            .creation_previews
            .get(plan_id)
            .cloned()
            .ok_or_else(|| {
                WorkbenchError::Conflict(
                    "Review a current creation preview before creating this specification.".into(),
                )
            })?;
        if prepared.project_id != project_id
            || prepared.root != root
            || prepared.folder != folder
            || prepared.creation_proposal_id.is_some()
        {
            return Err(WorkbenchError::Conflict(
                "The creation draft changed after preview.".into(),
            ));
        }
        let manifest = prepare()?;
        let id = creation::create(&self.core, &project, &prepared, title, manifest, authorize)?;
        self.writer()?.creation_previews.remove(plan_id);
        specification(&self.core.catalog(), &id)
    }

    /// Creates all reviewed files exclusively, then registers and moves the originating project
    /// discussion atomically. The plan must preview this proposal and folder; failures retain evidence.
    pub fn create_specification_from_proposal(
        &self,
        proposal_id: &str,
        folder: &str,
        plan_id: &str,
    ) -> Result<SpecificationRow, WorkbenchError> {
        let proposal = {
            let reads = self.core.reads()?;
            let proposal = review::creation::load(&reads, proposal_id)?;
            review::creation::require_pending(&reads, &proposal)?;
            proposal
        };
        let prepared = self
            .writer()?
            .creation_previews
            .get(plan_id)
            .cloned()
            .ok_or_else(|| {
                WorkbenchError::Conflict(
                    "Review a current creation preview before creating this specification.".into(),
                )
            })?;
        if prepared.creation_proposal_id.as_deref() != Some(proposal_id)
            || prepared.project_id != proposal.summary.project_id
            || prepared.root != proposal.summary.root
            || prepared.folder != folder
        {
            return Err(WorkbenchError::Conflict(
                "The proposal or folder changed after preview.".into(),
            ));
        }
        let project = project(&self.core.catalog(), &proposal.summary.project_id)?;
        let manifest = proposal
            .files
            .iter()
            .map(|f| creation::ManifestEntry {
                relative_path: f.relative_path.clone(),
                digest: f.digest.clone(),
            })
            .collect();
        let id = creation::create(
            &self.core,
            &project,
            &prepared,
            &proposal.summary.title,
            manifest,
            |_, _| Ok(()),
        )?;
        self.writer()?.creation_previews.remove(plan_id);
        specification(&self.core.catalog(), &id)
    }

    pub fn list_documents(
        &self,
        specification_id: &str,
    ) -> Result<Vec<DocumentEntry>, WorkbenchError> {
        self.list_documents_with_cancellation(specification_id, &Cancellation::new())
    }
    pub fn list_documents_with_cancellation(
        &self,
        specification_id: &str,
        cancellation: &Cancellation,
    ) -> Result<Vec<DocumentEntry>, WorkbenchError> {
        Ok(self
            .document_inventory_with_cancellation(specification_id, cancellation)?
            .entries)
    }
    /// The documents of a specification together with a warning for every entry that could not
    /// be inventoried (unreadable, not Unicode, or a name that is no specification path). Such an
    /// entry never fails the inventory; the other documents stay readable (REQ-048.6).
    pub fn document_inventory_with_cancellation(
        &self,
        specification_id: &str,
        cancellation: &Cancellation,
    ) -> Result<DocumentInventory, WorkbenchError> {
        cancellation.check()?;
        let root = self.specification_root(specification_id)?;
        let inventory = files::inventory_with_cancellation(&root, cancellation)?;
        let claims = self.core.plugin_claims()?;
        Ok(DocumentInventory {
            entries: inventory
                .files
                .into_iter()
                .map(|file| DocumentEntry {
                    title: file.relative.file_name().into(),
                    kind: claims.kind(file.relative.as_str()),
                    size: file.metadata.len(),
                    viewer: claims.viewer(file.relative.as_str()).cloned(),
                    relative_path: file.relative.into_string(),
                })
                .collect(),
            warnings: inventory.warnings,
        })
    }
    pub fn read_document(
        &self,
        specification_id: &str,
        relative_path: &str,
    ) -> Result<DocumentSnapshot, WorkbenchError> {
        self.read_document_with_cancellation(specification_id, relative_path, &Cancellation::new())
    }
    /// Renders a saved document without any lock and without storing anything: images are
    /// referenced by specification, path and content digest and served by [`Self::read_asset`].
    /// A file whose suffix an enabled extension claims is read as source text and names that
    /// extension's viewer, with whether the viewer may edit it now.
    pub fn read_document_with_cancellation(
        &self,
        specification_id: &str,
        relative_path: &str,
        cancellation: &Cancellation,
    ) -> Result<DocumentSnapshot, WorkbenchError> {
        cancellation.check()?;
        let root = self.specification_root(specification_id)?;
        let claims = self.core.plugin_claims()?;
        let mut snapshot = reader::render_with_cancellation(
            &root,
            specification_id,
            relative_path,
            claims.kind(relative_path),
            cancellation,
        )?;
        snapshot.viewer = claims.viewer(relative_path).cloned();
        if let Some(viewer) = snapshot.viewer.as_mut() {
            viewer.reveal_artifacts = claims.viewer_reveal_artifacts(relative_path);
            viewer.private_state = claims.viewer_private_state(relative_path)
                && plugins::private_state::supports_private_state(&self.core, specification_id)?;
            viewer.edits = claims.viewer_edits(relative_path)
                && own_changes::refusal(
                    &self.core,
                    &claims,
                    specification_id,
                    &spec_path::SpecPath::parse(relative_path)?,
                )?
                .is_none();
        }
        Ok(snapshot)
    }
    /// Reports the revision [`Self::read_document`] would report for the saved bytes, from one
    /// bounded verified read and digest (REQ-050.7, SCN-202). It does not render, read images,
    /// walk the specification inventory or store anything.
    pub fn document_revision(
        &self,
        specification_id: &str,
        relative_path: &str,
    ) -> Result<String, WorkbenchError> {
        self.document_revision_with_cancellation(
            specification_id,
            relative_path,
            &Cancellation::new(),
        )
    }
    /// [`Self::document_revision`] with caller-owned cancellation.
    pub fn document_revision_with_cancellation(
        &self,
        specification_id: &str,
        relative_path: &str,
        cancellation: &Cancellation,
    ) -> Result<String, WorkbenchError> {
        self.core
            .document_revision(specification_id, relative_path, cancellation)
    }
    /// Converts UTF-16 coordinates after checking the saved revision and retains
    /// the original source object for later relocation.
    pub fn capture_source_anchor_utf16(
        &self,
        specification_id: &str,
        relative_path: &str,
        expected_revision: &str,
        range: anchors::Utf16Range,
        kind: anchors::AnchorKind,
    ) -> Result<anchors::SourceAnchor, WorkbenchError> {
        let snapshot = self.source_snapshot_with_cancellation(
            specification_id,
            relative_path,
            &Cancellation::new(),
        )?;
        snapshot
            .require_revision(expected_revision)
            .map_err(anchor_error)?;
        let anchor =
            anchors::SourceAnchor::capture_utf16(&snapshot, range, kind).map_err(anchor_error)?;
        self.core
            .objects()
            .install(expected_revision, snapshot.source())?;
        Ok(anchor)
    }
    /// Resolves an anchor against a verified saved document using retained original bytes.
    /// Atomic replacement at the original path is eligible; a renamed file must
    /// retain its identity. Missing/corrupt original evidence fails explicitly.
    pub fn resolve_source_anchor(
        &self,
        specification_id: &str,
        current_relative_path: &str,
        anchor: &anchors::SourceAnchor,
    ) -> Result<anchors::AnchorResolution, WorkbenchError> {
        let snapshot = self.source_snapshot_with_cancellation(
            specification_id,
            current_relative_path,
            &Cancellation::new(),
        )?;
        files::identity::RecordedIdentity::require_stable(anchor.original_file_identity())?;
        let source =
            discussions::retained_source(self.core.directory(), anchor.original_revision())?;
        let checked =
            anchors::SourceAnchor::decode(&anchor.encode()?, &anchor.evidence_digest(), &source)?;
        Ok(checked.resolve_current(&snapshot, Some(&source)))
    }
    fn source_snapshot_with_cancellation(
        &self,
        specification_id: &str,
        relative_path: &str,
        cancellation: &Cancellation,
    ) -> Result<anchors::SourceSnapshot, WorkbenchError> {
        cancellation.check()?;
        if !files::kind(relative_path).is_text() {
            return Err(WorkbenchError::InvalidInput(
                "Discussion anchors require a supported Markdown, configuration or design text source file."
                    .into(),
            ));
        }
        let root = self.specification_root(specification_id)?;
        let path = spec_path::SpecPath::parse(relative_path)?;
        let relative_path = path.as_str();
        if files::inventory_entry(&root, &path, cancellation)?.is_none() {
            return Err(WorkbenchError::Unavailable(
                "The anchor source is outside this specification inventory.".into(),
            ));
        }
        let verified = files::read_verified_file_with_cancellation(
            &root,
            &path,
            files::TEXT_LIMIT,
            cancellation,
        )?;
        if matches!(
            files::kind(relative_path),
            DocumentKind::SourceText | DocumentKind::Design | DocumentKind::Canvas
        ) && verified.bytes.contains(&0)
        {
            return Err(WorkbenchError::InvalidEncoding(
                "Binary null bytes cannot be used as configuration, design or canvas source text."
                    .into(),
            ));
        }
        let revision = files::digest(&verified.bytes);
        anchors::SourceSnapshot::verified(
            relative_path,
            &revision,
            &verified.bytes,
            verified.identity,
        )
        .map_err(anchor_error)
    }
    pub fn read_asset(
        &self,
        specification_id: &str,
        relative_path: &str,
    ) -> Result<AssetData, WorkbenchError> {
        self.read_asset_with_cancellation(specification_id, relative_path, &Cancellation::new())
    }
    /// Reads and verifies a live specification image from disk. Nothing is retained: the
    /// returned revision is the content digest that rendered documents put in the image URL.
    pub fn read_asset_with_cancellation(
        &self,
        specification_id: &str,
        relative_path: &str,
        cancellation: &Cancellation,
    ) -> Result<AssetData, WorkbenchError> {
        self.read_asset_with_limit(
            specification_id,
            relative_path,
            files::ASSET_LIMIT,
            cancellation,
        )
    }

    /// Applies a caller's smaller transfer budget before allocating or reading the file.
    pub(crate) fn read_asset_with_limit(
        &self,
        specification_id: &str,
        relative_path: &str,
        limit: u64,
        cancellation: &Cancellation,
    ) -> Result<AssetData, WorkbenchError> {
        cancellation.check()?;
        let root = self.specification_root(specification_id)?;
        let path = spec_path::SpecPath::parse(relative_path)?;
        if files::inventory_entry(&root, &path, cancellation)?.is_none() {
            return Err(WorkbenchError::Unavailable(
                "The asset is outside this specification inventory.".into(),
            ));
        }
        let mime = files::mime(relative_path).ok_or_else(|| {
            WorkbenchError::InvalidInput("This asset format is not supported.".into())
        })?;
        let bytes = files::read_verified_with_cancellation(
            &root,
            &path,
            limit.min(files::ASSET_LIMIT),
            cancellation,
        )?;
        cancellation.check()?;
        Ok(AssetData {
            revision: files::digest(&bytes),
            bytes,
            mime_type: mime.into(),
        })
    }
    fn specification_root(&self, specification_id: &str) -> Result<std::fs::File, WorkbenchError> {
        self.core.specification_root(specification_id)
    }
}
impl CoreState {
    /// Opens a registered specification's root with its recorded identity. The row comes from the
    /// published catalog and the identity from the read pool; no lock is held while opening.
    pub(crate) fn specification_root(
        &self,
        specification_id: &str,
    ) -> Result<std::fs::File, WorkbenchError> {
        let row = specification(&self.catalog(), specification_id)?;
        let expected = storage::spec_identity(&*self.reads()?, specification_id)?;
        files::open_root(Path::new(&row.path), Some(&expected))
    }

    /// The revision [`Workbench::document_revision`] reports, without a [`Workbench`] handle, so
    /// the core watch set can check open documents from a lane worker.
    pub(crate) fn document_revision(
        &self,
        specification_id: &str,
        relative_path: &str,
        cancellation: &Cancellation,
    ) -> Result<String, WorkbenchError> {
        cancellation.check()?;
        let root = self.specification_root(specification_id)?;
        let kind = self.plugin_claims()?.kind(relative_path);
        reader::revision_with_cancellation(&root, relative_path, kind, cancellation)
    }
}
fn project(catalog: &CatalogSnapshot, id: &str) -> Result<ProjectRow, WorkbenchError> {
    catalog
        .projects
        .iter()
        .find(|p| p.id == id)
        .cloned()
        .ok_or_else(|| WorkbenchError::Unavailable("The project is no longer opened.".into()))
}
fn specification(catalog: &CatalogSnapshot, id: &str) -> Result<SpecificationRow, WorkbenchError> {
    catalog
        .projects
        .iter()
        .flat_map(|p| &p.specifications)
        .chain(&catalog.standalone_specs)
        .find(|s| s.id == id)
        .cloned()
        .ok_or_else(|| {
            WorkbenchError::Unavailable("The specification is no longer registered.".into())
        })
}

fn anchor_error(error: anchors::AnchorError) -> WorkbenchError {
    match error {
        anchors::AnchorError::RevisionDigestMismatch { .. } => {
            WorkbenchError::Conflict(error.to_string())
        }
        _ => WorkbenchError::InvalidInput(error.to_string()),
    }
}
