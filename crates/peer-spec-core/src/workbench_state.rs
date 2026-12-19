//! Shared core state split by access pattern (design §3.1, ADR-001).
//!
//! [`CoreState`] replaces the former single state mutex. Each part has one access rule:
//!
//! - the writer ([`WriterState`] behind a mutex, entered through [`WriterSection`]) owns the
//!   SQLite writer connection and the in-memory records that change together with SQL rows. It is
//!   held only for one short transaction, never across directory walks, source-file reads or
//!   hashing, rendering, Git, provider processes or file deletion. The remaining exceptions are
//!   startup recovery (it runs before the store is shared) and bounded reads or writes of
//!   retained objects and personal settings files;
//! - the [`ReadPool`] lends one of two read-only WAL connections per query and is never held
//!   across file-system work;
//! - the [`CatalogView`] publishes immutable catalog snapshots that readers clone without waiting;
//! - the [`ObjectStore`] (content-addressed files) is shared without any of these locks;
//! - the [`OperationRegistry`] maps running operations and scans to their cancellation tokens;
//! - the [`ChangeFeed`] numbers change notices, which writer sections append after their commit
//!   ([`WriterSection::publish`]);
//! - the [`QueueWakeups`] hold each running queue dispatcher's wake signal, raised by the commits
//!   that can make its head eligible;
//! - the [`RecoveryRegistry`] holds this session's recovery blockers that have no durable record
//!   (design §4.3); its lock is a leaf like the wake-up registry.
//! - the [`ProjectWatchSet`] coalesces file-event notifications from the interface and starts the
//!   background refreshes they call for.
//! - the [`ProviderCache`] keeps provider discovery and compatibility results per executable and
//!   configuration (a leaf lock, never held across provider work).
//! - the [`ClaudeModelCache`] keeps Claude Code's discovered models per program and discovery
//!   invocation (a leaf lock, never held across provider work).
//! - the [`ProviderLimitsStore`] keeps each provider's account limits in memory (SPEC-012 D4; a
//!   leaf lock, never held across provider work or while publishing).
//! - the [`DesignViews`] registry holds the registered design views (SPEC-024 design §4; a leaf
//!   lock, never held across file-system work).
//! - the [`ClaimsCache`] keeps the installed extensions' claims between registry writes
//!   (SPEC-022; a leaf lock, never held while reading files).
//! - the [`ValidationCache`] keeps extension validators' answers for the app session (SPEC-031;
//!   a leaf lock, never held while a program runs).
//!
//! Closing (`Workbench::close`, T4.6): [`CoreState::close`] takes the writer state out of its
//! mutex, closes the read pool, checkpoints the log and drops the store, which releases the
//! data-directory lock even while other references to the core remain. Afterwards the writer and
//! the read pool refuse with [`WorkbenchError::Closed`], and the change feed wakes every pending
//! wait with the same error.
//!
//! Poisoned locks (a panic while one was held; lanes contain such panics, design §3.2): the writer
//! rolls back any open transaction and continues with the same connection, and the in-memory
//! records beside it are revalidated by the next command's checks. The read pool and catalog
//! recover with `into_inner`, because their contents cannot be left half-changed.
//!
//! Every writer section is timed into a hold-time histogram (REQ-072.4); see
//! `Workbench::writer_hold_times`.
//!
//! Lock order: writer, then the catalog write lock (taken only inside
//! [`WriterSection::publish_catalog`]), then the change feed. No path holds a read connection, the
//! catalog lock or the feed lock while waiting for the writer, and agent lifecycle state
//! (`AgentRuntime::active`) is only taken after the writer, never before it. The queue wake-up
//! registry and the watch set are leaves: each is taken last and never held while taking another lock.
//!
//! Slow commands follow prepare → commit: inputs are gathered through the read pool or the
//! published catalog, slow work runs with no lock, and a short `BEGIN IMMEDIATE` transaction on the
//! writer revalidates generations, revisions and identities before it commits.
use crate::agent::scheduling::QueueWakeups;
use crate::agent::{
    ClaudeModelCache, ClaudeProcesses, CodexProcesses, OpenCodeProcesses, OpenCodeServers, ProviderCache, ProviderLimitsStore,
};
use crate::change_feed::{ChangeFeed, ChangeKind, SettingsArea};
use crate::design::views::DesignViews;
use crate::diagnostics_log::Attachment;
use crate::instrumentation::{Histogram, HistogramSnapshot};
use crate::operations::OperationRegistry;
use crate::plugins::{ClaimsCache, ValidationCache};
use crate::recovery::RecoveryRegistry;
use crate::watch::ProjectWatchSet;
use crate::{CatalogSnapshot, Workbench, WorkbenchError, conversations, creation, storage};
use rusqlite::Connection;
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, RwLock};
use std::time::Instant;

/// Number of read-only connections lent to interactive queries (design §3.1).
const READ_CONNECTIONS: usize = 2;

/// The parts of one opened workbench that every command, run worker and queue dispatcher shares.
///
/// Ownership: created once by `Workbench` after recovery and shared through an `Arc`; it lives
/// until the last worker that writes storage has finished. Dropping it truncates the write-ahead
/// log after the read connections are closed (REQ-052.4).
pub(crate) struct CoreState {
    /// Declared first so it drops first: the log's writer is stopped, with its queue written,
    /// before the store and the data-directory hold are released.
    log: Attachment,
    /// `None` only after [`CoreState::close`]; a [`WriterSection`] is created only while it holds
    /// the state, and closing takes the mutex, so no section exists without a state.
    writer: Mutex<Option<WriterState>>,
    reads: ReadPool,
    catalog: CatalogView,
    objects: Arc<storage::ObjectStore>,
    operations: OperationRegistry,
    changes: Arc<ChangeFeed>,
    pub(crate) collaboration: Arc<crate::collaboration::lifecycle::CollaborationRuntime>,
    /// The shared specifications this process hosts (SPEC-009 WP-B).
    pub(crate) shares: crate::collaboration::hosting::Shares,
    /// Live guest replicas, joins in progress and the nearby search (SPEC-009 WP-C).
    replicas: crate::collaboration::replica::ReplicaRuntime,
    queue_wakeups: QueueWakeups,
    watch: Arc<ProjectWatchSet>,
    recovery: RecoveryRegistry,
    provider_cache: ProviderCache,
    claude_models: ClaudeModelCache,
    /// The agent contexts' long-lived Claude Code processes (SPEC-026 D10), ended on close.
    claude_processes: ClaudeProcesses,
    /// Verified Codex threads retained only between settled turns of one context.
    codex_processes: CodexProcesses,
    /// OpenCode 1.x ACP sessions, each isolated to one agent context.
    opencode_processes: OpenCodeProcesses,
    /// The shared OpenCode 2.x server, ended on close.
    opencode_servers: OpenCodeServers,
    provider_limits: ProviderLimitsStore,
    design_views: DesignViews,
    /// The active extensions' claims, kept between registry writes (SPEC-022).
    plugin_claims: ClaimsCache,
    plugin_sessions: crate::plugins::sessions::Sessions,
    /// Extension validators' answers for proposed files (SPEC-031).
    plugin_validations: ValidationCache,
    /// The in-place turns that hold their specification now (SPEC-035 D5).
    in_place_turns: crate::agent::in_place::InPlaceTurns,
    /// PeerSpec's own tools server for agents (SPEC-035 D7), stopped on close.
    peer_spec_tools: crate::agent::tools::PeerSpecTools,
    /// The agents' looks at designs waiting for the host (SPEC-035 D7), ended on close.
    design_looks: crate::design::look::Looks,
    writer_hold: Histogram,
    directory: PathBuf,
    /// Writer sections and read connections handed out, for tests that prove a path reads
    /// nothing from SQLite; absent from production builds.
    #[cfg(test)]
    store_accesses: std::sync::atomic::AtomicU64,
}

/// Everything that must change together with SQLite rows, owned by the writer mutex.
///
/// Invariant: these fields are read or modified only while the writer section is held, so an
/// in-memory value never disagrees with the transaction that committed alongside it.
pub(crate) struct WriterState {
    pub(crate) store: storage::Store,
    pub(crate) creation_previews: HashMap<String, creation::PreparedCreation>,
    pub(crate) transient_drafts: HashMap<String, conversations::TransientDraft>,
    pub(crate) checkouts: CheckoutReservations,
}

/// The writer held for one short section. Dereferences to [`WriterState`].
///
/// A section may read the published catalog (writer → catalog order) and is the only place that
/// publishes a new one, after its transaction committed and before the writer is released.
pub(crate) struct WriterSection<'a> {
    /// Always `Some`: [`CoreState::writer`] refuses a closed state before creating a section.
    guard: MutexGuard<'a, Option<WriterState>>,
    core: &'a CoreState,
    entered: Instant,
}

/// A catalog snapshot with the publication generation that produced it.
///
/// Generations increase by one per publication; a snapshot is always derived from committed rows,
/// so a later generation includes every change an earlier one contained (REQ-050.8).
#[derive(Clone)]
pub(crate) struct PublishedCatalog {
    pub(crate) generation: u64,
    pub(crate) snapshot: Arc<CatalogSnapshot>,
}

/// The current published catalog. Readers clone the `Arc` and release the lock immediately.
pub(crate) struct CatalogView {
    published: RwLock<PublishedCatalog>,
}

/// Two read-only WAL connections lent per query.
///
/// Invariant: a borrowed [`ReadConnection`] is returned on drop and is never held across
/// file-system work or while waiting for the writer.
pub(crate) struct ReadPool {
    idle: Mutex<ReadConnections>,
    returned: Condvar,
}

/// The idle connections, and whether the pool was closed (connections returned afterwards are
/// closed instead of kept).
struct ReadConnections {
    connections: Vec<Connection>,
    closed: bool,
}

/// One borrowed read-only connection; returns to its pool when dropped.
pub(crate) struct ReadConnection<'a> {
    pool: &'a ReadPool,
    connection: Option<Connection>,
}

/// Checkout roots reserved by an in-progress Git branch switch, worktree creation or worktree
/// deletion. Owned by the writer state so a reservation is taken and checked under the writer.
///
/// Invariant: while a root is reserved, no agent admission, source operation, specification
/// creation, project removal, scan publication or other checkout command touches a path that
/// overlaps it. The reservation replaces the former IMMEDIATE transaction held across Git.
#[derive(Default)]
pub(crate) struct CheckoutReservations {
    roots: Vec<PathBuf>,
}

/// An active checkout reservation, created only by consuming the writer section that reserved it.
///
/// Release it inside a later writer section with [`CheckoutReservation::release`] so that its
/// removal commits together with the checkout's result. Dropping it unreleased, including during
/// unwinding, takes the writer to release the root; it must therefore not be dropped by a thread
/// that holds the writer.
pub(crate) struct CheckoutReservation<'a> {
    core: &'a CoreState,
    root: PathBuf,
    held: bool,
}

impl CoreState {
    /// Opens the read pool for `store` and publishes `catalog` as generation 1, keeping the
    /// blockers that startup recovery could not record durably.
    pub(crate) fn new(
        store: storage::Store,
        catalog: CatalogSnapshot,
        recovery: RecoveryRegistry,
        log: Attachment,
    ) -> Result<Self, WorkbenchError> {
        let directory = store.directory.clone();
        let objects = store.objects().clone();
        let changes = Arc::new(ChangeFeed::new());
        let collaboration = Arc::new(crate::collaboration::lifecycle::CollaborationRuntime::new(
            &store.connection,
            Arc::clone(&changes),
        ));
        Ok(Self {
            log,
            reads: ReadPool::open(&directory)?,
            catalog: CatalogView {
                published: RwLock::new(PublishedCatalog {
                    generation: 1,
                    snapshot: Arc::new(catalog),
                }),
            },
            writer: Mutex::new(Some(WriterState {
                store,
                creation_previews: HashMap::new(),
                transient_drafts: HashMap::new(),
                checkouts: CheckoutReservations::default(),
            })),
            objects,
            operations: OperationRegistry::new(),
            changes,
            collaboration,
            shares: crate::collaboration::hosting::Shares::default(),
            replicas: crate::collaboration::replica::ReplicaRuntime::default(),
            queue_wakeups: QueueWakeups::default(),
            watch: Arc::new(ProjectWatchSet::new()),
            recovery,
            provider_cache: ProviderCache::default(),
            claude_models: ClaudeModelCache::default(),
            claude_processes: ClaudeProcesses::default(),
            codex_processes: CodexProcesses::default(),
            opencode_processes: OpenCodeProcesses::default(),
            opencode_servers: OpenCodeServers::default(),
            provider_limits: ProviderLimitsStore::default(),
            design_views: DesignViews::default(),
            plugin_claims: ClaimsCache::default(),
            plugin_sessions: Default::default(),
            plugin_validations: ValidationCache::default(),
            in_place_turns: Default::default(),
            peer_spec_tools: Default::default(),
            design_looks: Default::default(),
            writer_hold: Histogram::new(),
            directory,
            #[cfg(test)]
            store_accesses: std::sync::atomic::AtomicU64::new(0),
        })
    }

    /// Enters the writer for one short section.
    ///
    /// A writer poisoned by a panic in an earlier section is recovered: a transaction that the
    /// panic left open is rolled back, so nothing of that section commits, and the same connection
    /// continues. Only a failed rollback reports [`WorkbenchError::RecoveryRequired`]. A closed
    /// core refuses with [`WorkbenchError::Closed`].
    pub(crate) fn writer(&self) -> Result<WriterSection<'_>, WorkbenchError> {
        #[cfg(test)]
        self.count_store_access();
        let guard = match self.writer.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                let guard = poisoned.into_inner();
                if let Some(state) = guard.as_ref()
                    && !state.store.connection.is_autocommit()
                {
                    state
                        .store
                        .connection
                        .execute_batch("ROLLBACK")
                        .map_err(|error| {
                            WorkbenchError::RecoveryRequired(format!(
                                "An interrupted core operation left local data in an open transaction that could not be rolled back. Restart the workbench. {error}"
                            ))
                        })?;
                }
                self.writer.clear_poison();
                guard
            }
        };
        if guard.is_none() {
            return Err(closed());
        }
        Ok(WriterSection {
            guard,
            core: self,
            entered: Instant::now(),
        })
    }

    pub(crate) fn operations(&self) -> &OperationRegistry {
        &self.operations
    }

    /// The change feed. Committed changes are published through [`WriterSection::publish`];
    /// only notices that belong to no commit are appended here directly.
    pub(crate) fn changes(&self) -> &ChangeFeed {
        &self.changes
    }

    /// The live guest replicas of this workbench.
    pub(crate) fn replicas(&self) -> &crate::collaboration::replica::ReplicaRuntime {
        &self.replicas
    }

    /// The wake signals of this workbench's running queue dispatchers.
    pub(crate) fn queue_wakeups(&self) -> &QueueWakeups {
        &self.queue_wakeups
    }

    /// The watch set that coalesces file events into background refreshes.
    pub(crate) fn watch(&self) -> &Arc<ProjectWatchSet> {
        &self.watch
    }

    /// This session's recovery blockers without a durable record.
    pub(crate) fn recovery(&self) -> &RecoveryRegistry {
        &self.recovery
    }

    /// Cached provider discovery and compatibility results.
    pub(crate) fn provider_cache(&self) -> &ProviderCache {
        &self.provider_cache
    }

    /// Claude Code's discovered models by program identity (SPEC-021 REQ-140.1).
    pub(crate) fn claude_models(&self) -> &ClaudeModelCache {
        &self.claude_models
    }

    /// Release every provider's handle before deleting or moving a context's folders.
    pub(crate) fn stop_context_processes(&self, context_id: &str) {
        self.claude_processes.stop(context_id);
        self.codex_processes.stop(context_id);
        self.opencode_processes.stop(context_id);
    }

    /// End idle processes concurrently so slow teardown bounds do not add up on quit.
    pub(crate) fn close_context_processes(&self) {
        std::thread::scope(|scope| {
            scope.spawn(|| self.claude_processes.close());
            scope.spawn(|| self.codex_processes.close());
            self.opencode_processes.close();
        });
    }

    /// The agent contexts' live Claude Code processes.
    pub(crate) fn claude_processes(&self) -> &ClaudeProcesses {
        &self.claude_processes
    }

    pub(crate) fn codex_processes(&self) -> &CodexProcesses {
        &self.codex_processes
    }

    pub(crate) fn opencode_processes(&self) -> &OpenCodeProcesses {
        &self.opencode_processes
    }

    /// The shared OpenCode 2.x server.
    pub(crate) fn opencode_servers(&self) -> &OpenCodeServers {
        &self.opencode_servers
    }

    /// Account limits held in memory for every provider.
    pub(crate) fn provider_limits(&self) -> &ProviderLimitsStore {
        &self.provider_limits
    }

    /// The registered design views.
    pub(crate) fn design_views(&self) -> &DesignViews {
        &self.design_views
    }

    /// Releases storage deterministically (see the module documentation): waits for the current
    /// writer section, takes the writer state, closes the read pool, truncates the log and drops
    /// the store with its data-directory lock. Pending change waits resolve with
    /// [`WorkbenchError::Closed`]. Idempotent. The caller stops every worker that writes storage
    /// first; a worker still running afterwards receives `Closed` from its next writer section.
    pub(crate) fn close(&self) {
        self.plugin_sessions.close();
        self.collaboration.close();
        let state = crate::execution::recover_lock(&self.writer).take();
        self.watch.stop_file_events();
        self.reads.close();
        if let Some(state) = state {
            checkpoint_at_close(&state.store);
            drop(state);
        }
        self.changes.close();
    }

    /// Whether [`Self::close`] ran.
    pub(crate) fn is_closed(&self) -> bool {
        crate::execution::recover_lock(&self.writer).is_none()
    }

    /// Borrows a read-only connection for one query.
    pub(crate) fn reads(&self) -> Result<ReadConnection<'_>, WorkbenchError> {
        #[cfg(test)]
        self.count_store_access();
        self.reads.connection()
    }

    #[cfg(test)]
    fn count_store_access(&self) {
        self.store_accesses
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    /// How many writer sections and read connections were requested so far (tests only).
    #[cfg(test)]
    pub(crate) fn store_accesses(&self) -> u64 {
        self.store_accesses
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The current published catalog snapshot.
    pub(crate) fn catalog(&self) -> Arc<CatalogSnapshot> {
        self.catalog.current().snapshot
    }

    /// The current published catalog with its publication generation, which `CatalogChanged`
    /// notices carry.
    pub(crate) fn published_catalog(&self) -> PublishedCatalog {
        self.catalog.current()
    }

    pub(crate) fn objects(&self) -> &Arc<storage::ObjectStore> {
        &self.objects
    }

    /// The kept claims of the installed extensions; [`CoreState::plugin_claims`] reads through it.
    pub(crate) fn plugin_claims_cache(&self) -> &ClaimsCache {
        &self.plugin_claims
    }

    pub(crate) fn plugin_sessions(&self) -> &crate::plugins::sessions::Sessions {
        &self.plugin_sessions
    }

    /// The kept answers of extension validators; [`CoreState::validate_proposed`] reads through
    /// it.
    /// The in-place turns that hold their specification now (SPEC-035 D5).
    pub(crate) fn in_place_turns(&self) -> &crate::agent::in_place::InPlaceTurns {
        &self.in_place_turns
    }

    pub(crate) fn peer_spec_tools(&self) -> &crate::agent::tools::PeerSpecTools {
        &self.peer_spec_tools
    }

    pub(crate) fn design_looks(&self) -> &crate::design::look::Looks {
        &self.design_looks
    }

    pub(crate) fn plugin_validations(&self) -> &ValidationCache {
        &self.plugin_validations
    }

    /// The held data directory.
    pub(crate) fn directory(&self) -> &Path {
        &self.directory
    }

    /// The application log of the held data directory, with its writer thread.
    pub(crate) fn application_log(&self) -> &Attachment {
        &self.log
    }
}

impl Drop for CoreState {
    fn drop(&mut self) {
        // Close the readers first so that the checkpoint can truncate the whole log.
        self.reads.close();
        let writer = self
            .writer
            .get_mut()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // A closed core checkpointed when it closed.
        if let Some(writer) = writer {
            checkpoint_at_close(&writer.store);
        }
    }
}

/// Truncates the write-ahead log at shutdown (REQ-052.4), reporting an incomplete checkpoint.
fn checkpoint_at_close(store: &storage::Store) {
    match store.checkpoint_wal() {
        Ok(checkpoint) if checkpoint.complete => {}
        Ok(_) => crate::diagnostics_log::warning(
            "storage.shutdown",
            "the shutdown checkpoint left frames in the database log.",
        ),
        // The code only: a storage error's text can carry the text of the row it failed on.
        Err(error) => crate::diagnostics_log::warning(
            "storage.shutdown",
            format_args!("the shutdown checkpoint failed ({}).", error.code()),
        ),
    }
}

/// The refusal of every storage access after [`CoreState::close`].
pub(crate) fn closed() -> WorkbenchError {
    WorkbenchError::Closed(
        "This workbench was closed. Open the data directory again to continue.".into(),
    )
}

impl<'a> WriterSection<'a> {
    /// The current published catalog. Callers holding the writer see the snapshot that the last
    /// committed catalog change published.
    pub(crate) fn catalog(&self) -> Arc<CatalogSnapshot> {
        self.core.catalog()
    }

    /// The core this section belongs to.
    #[cfg(test)]
    pub(crate) fn core(&self) -> &'a CoreState {
        self.core
    }

    /// Rebuilds the catalog from committed rows and publishes it (REV-9, SCN-204).
    ///
    /// Call after a transaction that changed catalog rows has committed and before the section is
    /// released. Per-project warnings of the previous snapshot are kept for every project that is
    /// still open, as the former `reload` did. Returns the new publication generation, which the
    /// `CatalogChanged` notice appended here carries.
    pub(crate) fn publish_catalog(&mut self) -> Result<u64, WorkbenchError> {
        self.publish_catalog_with(|_| {})
    }

    /// Publishes like [`Self::publish_catalog`] and replaces one project's warnings with the
    /// warnings of the scan that was just committed.
    pub(crate) fn publish_catalog_with_warnings(
        &mut self,
        project_id: &str,
        warnings: Vec<String>,
    ) -> Result<u64, WorkbenchError> {
        let mut warnings = Some(warnings);
        self.publish_catalog_with(|catalog| {
            if let Some(row) = catalog.projects.iter_mut().find(|p| p.id == project_id) {
                row.warnings = warnings.take().unwrap_or_default();
            }
        })
    }

    fn publish_catalog_with(
        &mut self,
        adjust: impl FnOnce(&mut CatalogSnapshot),
    ) -> Result<u64, WorkbenchError> {
        self.require_committed("A catalog snapshot")?;
        let previous = self.core.catalog();
        let mut catalog = self.store.catalog()?;
        for row in &mut catalog.projects {
            if let Some(prior) = previous.projects.iter().find(|p| p.id == row.id) {
                row.warnings = prior.warnings.clone();
            }
        }
        adjust(&mut catalog);
        let generation = self.core.catalog.replace(catalog);
        self.core
            .changes
            .publish(ChangeKind::CatalogChanged { generation });
        self.core.watch.watch_roots_changed();
        Ok(generation)
    }

    /// Appends a change notice for state this section committed (design §3.4).
    ///
    /// Call after the transaction committed and before the section is released, with the version
    /// read from committed rows; notice order then follows commit order. Refuses with
    /// [`WorkbenchError::RecoveryRequired`] while a transaction is open, so a change that may
    /// still roll back is never announced. Returns whether a notice was appended (a versioned
    /// notice whose version was already published is skipped).
    pub(crate) fn publish(&self, kind: ChangeKind) -> Result<bool, WorkbenchError> {
        self.require_committed("A change notice")?;
        Ok(self.core.changes.publish(kind))
    }

    /// Announces the group and attention just derived from committed rows for discussions of
    /// one owner when it changed (`ChangeFeed::publish_groups`), and returns the discussions whose
    /// "needs you" state changed. Refuses while a transaction is open, like [`Self::publish`].
    pub(crate) fn publish_groups(
        &self,
        project_id: Option<String>,
        specification_id: Option<&str>,
        observed: Vec<(
            String,
            Option<crate::conversations::DiscussionAttention>,
            Option<crate::conversations::DiscussionGroup>,
        )>,
    ) -> Result<Vec<String>, WorkbenchError> {
        self.require_committed("A change notice")?;
        Ok(self
            .core
            .changes
            .publish_groups(project_id, specification_id, observed))
    }

    /// Replaces the personal settings file `filename` of the data directory (see
    /// [`storage::write_personal_settings`]) and announces that the saved settings of `area`
    /// changed. The notice follows the write, so a reader that reacts to it finds the new file.
    pub(crate) fn save_personal_settings(
        &self,
        filename: &str,
        bytes: &[u8],
        area: SettingsArea,
    ) -> Result<(), WorkbenchError> {
        storage::write_personal_settings(&self.store.directory, filename, bytes)?;
        self.publish_settings_changed(area)
    }

    /// Announces that the saved settings of `area` changed, for settings written elsewhere (the
    /// database, or a file the agent persistence owns). Call after the write committed.
    pub(crate) fn publish_settings_changed(
        &self,
        area: SettingsArea,
    ) -> Result<(), WorkbenchError> {
        self.publish(ChangeKind::SettingsChanged { area })?;
        Ok(())
    }

    /// The wake signals of running queue dispatchers, raised by commits that can make a queue's
    /// head eligible.
    pub(crate) fn queue_wakeups(&self) -> &'a QueueWakeups {
        &self.core.queue_wakeups
    }

    /// This session's recovery blockers without a durable record.
    pub(crate) fn recovery(&self) -> &'a RecoveryRegistry {
        &self.core.recovery
    }

    /// The shared specifications this process hosts.
    pub(crate) fn shares(&self) -> &'a crate::collaboration::hosting::Shares {
        &self.core.shares
    }

    /// The live guest replicas of this workbench.
    pub(crate) fn replicas(&self) -> &'a crate::collaboration::replica::ReplicaRuntime {
        &self.core.replicas
    }

    /// Tells the members of the shares this process hosts about the committed outcome of
    /// `message_id` (see [`crate::collaboration::hosting::Shares::agent_outcome_recorded`]).
    pub(crate) fn relay_agent_outcome(&self, message_id: &str) {
        self.core
            .shares
            .agent_outcome_recorded(self.core, message_id);
    }

    fn require_committed(&self, what: &str) -> Result<(), WorkbenchError> {
        if !self.store.connection.is_autocommit() {
            return Err(WorkbenchError::RecoveryRequired(format!(
                "{what} cannot be published before its transaction commits."
            )));
        }
        Ok(())
    }

    /// Reserves `root` for a Git checkout command and releases the writer. Call after the
    /// section's admission transaction committed; refuses a root that overlaps a reservation.
    pub(crate) fn reserve_checkout(
        mut self,
        root: &Path,
    ) -> Result<CheckoutReservation<'a>, WorkbenchError> {
        self.checkouts.require_unreserved(root)?;
        self.checkouts.roots.push(root.to_owned());
        Ok(CheckoutReservation {
            core: self.core,
            root: root.to_owned(),
            held: true,
        })
    }
}

impl Drop for WriterSection<'_> {
    fn drop(&mut self) {
        self.core.writer_hold.record(self.entered.elapsed());
    }
}

impl Deref for WriterSection<'_> {
    type Target = WriterState;
    fn deref(&self) -> &WriterState {
        // Invariant of `guard`: a section exists only while the state is present.
        self.guard
            .as_ref()
            .expect("an open writer section holds the writer state")
    }
}
impl DerefMut for WriterSection<'_> {
    fn deref_mut(&mut self) -> &mut WriterState {
        // Invariant of `guard`: a section exists only while the state is present.
        self.guard
            .as_mut()
            .expect("an open writer section holds the writer state")
    }
}

impl CatalogView {
    fn current(&self) -> PublishedCatalog {
        // A panic cannot leave a half-replaced `Arc`; the contents stay valid after poisoning.
        self.published
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Only [`WriterSection`] publishes, so generations follow commit order.
    fn replace(&self, snapshot: CatalogSnapshot) -> u64 {
        let mut published = self
            .published
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        published.generation += 1;
        published.snapshot = Arc::new(snapshot);
        published.generation
    }
}

impl ReadPool {
    fn open(directory: &Path) -> Result<Self, WorkbenchError> {
        let connections = (0..READ_CONNECTIONS)
            .map(|_| storage::open_reader(directory))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            idle: Mutex::new(ReadConnections {
                connections,
                closed: false,
            }),
            returned: Condvar::new(),
        })
    }

    /// Waits for an idle connection. Connections are lent for one query at a time, so the wait is
    /// bounded by the slowest concurrent query. A closed pool refuses with
    /// [`WorkbenchError::Closed`].
    fn connection(&self) -> Result<ReadConnection<'_>, WorkbenchError> {
        // A poisoned pool still holds valid idle connections.
        let mut idle = crate::execution::recover_lock(&self.idle);
        loop {
            if idle.closed {
                return Err(closed());
            }
            if let Some(connection) = idle.connections.pop() {
                return Ok(ReadConnection {
                    pool: self,
                    connection: Some(connection),
                });
            }
            idle = self
                .returned
                .wait(idle)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    /// Closes the idle connections now and every lent one when it is returned; wakes waiters so
    /// they observe the closed pool.
    fn close(&self) {
        let mut idle = crate::execution::recover_lock(&self.idle);
        idle.closed = true;
        idle.connections.clear();
        drop(idle);
        self.returned.notify_all();
    }
}

impl Deref for ReadConnection<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        // The connection is present from checkout until drop.
        self.connection.as_ref().expect("borrowed read connection")
    }
}

impl Drop for ReadConnection<'_> {
    fn drop(&mut self) {
        if let Some(connection) = self.connection.take() {
            // A poisoned pool still holds valid connections; returning this one keeps its size.
            let mut idle = crate::execution::recover_lock(&self.pool.idle);
            if idle.closed {
                drop(idle);
                drop(connection);
                return;
            }
            idle.connections.push(connection);
            drop(idle);
            self.pool.returned.notify_one();
        }
    }
}

impl CheckoutReservations {
    /// Refuses `path` while a Git checkout reserves an overlapping root.
    pub(crate) fn require_unreserved(&self, path: &Path) -> Result<(), WorkbenchError> {
        if self.reserves(path) {
            return Err(WorkbenchError::Conflict(
                "A Git checkout is changing this folder. Try again after it finishes.".into(),
            ));
        }
        Ok(())
    }

    /// Whether no Git checkout reserves anything.
    pub(crate) fn is_empty(&self) -> bool {
        self.roots.is_empty()
    }

    /// Whether a Git checkout reserves a root that overlaps `path`.
    pub(crate) fn reserves(&self, path: &Path) -> bool {
        self.roots
            .iter()
            .any(|root| path.starts_with(root) || root.starts_with(path))
    }
}

impl CheckoutReservations {
    /// The checkout roots reserved now, for shutdown preparation.
    pub(crate) fn reserved_roots(&self) -> &[PathBuf] {
        &self.roots
    }

    fn remove(&mut self, root: &Path) {
        if let Some(index) = self.roots.iter().position(|r| r == root) {
            self.roots.swap_remove(index);
        }
    }
}

impl CheckoutReservation<'_> {
    /// Releases the root inside a writer section of the same core, and wakes the queue
    /// dispatchers whose head waited for it.
    pub(crate) fn release(mut self, writer: &mut WriterSection<'_>) {
        writer.checkouts.remove(&self.root);
        self.held = false;
        writer.queue_wakeups().raise_all();
    }
}

impl Drop for CheckoutReservation<'_> {
    fn drop(&mut self) {
        if !self.held {
            return;
        }
        // Release even when the writer was poisoned by a panic elsewhere: the reservation list is
        // independent of any half-finished transaction. A closed core has no reservations left.
        if let Some(state) = self
            .core
            .writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_mut()
        {
            state.checkouts.remove(&self.root);
        }
        // A queue head may have waited for this root.
        self.core.queue_wakeups.raise_all();
    }
}

impl Workbench {
    /// How long writer sections held the SQLite writer since open or the last reset (REQ-072.4).
    pub fn writer_hold_times(&self) -> HistogramSnapshot {
        self.core.writer_hold.snapshot()
    }

    /// Clears [`Self::writer_hold_times`], to measure from a known point.
    pub fn reset_writer_hold_times(&self) {
        self.core.writer_hold.reset();
    }
}

#[cfg(test)]
mod tests;
