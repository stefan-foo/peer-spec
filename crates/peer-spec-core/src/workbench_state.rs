//! Shared core state split by access pattern (design §3.1, ADR-001).
//!
//! [`CoreState`] replaces the former single state mutex. Each part has one access rule:
//!
//! - the writer ([`WriterState`] behind a mutex, entered through [`WriterSection`]) owns the
//!   SQLite writer connection and the in-memory records that change together with SQL rows. It is
//!   held only for one short transaction, never across directory walks, source-file reads or
//!   hashing, rendering, Git, provider processes or file deletion. The remaining exceptions are
//!   `recover_source_review` (it observes and settles one specification's blocked source
//!   operations; startup recovery runs before the store is shared) and bounded reads or writes of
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
use crate::change_feed::{ChangeFeed, ChangeKind};
use crate::instrumentation::{Histogram, HistogramSnapshot};
use crate::operations::OperationRegistry;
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
    writer: Mutex<WriterState>,
    reads: ReadPool,
    catalog: CatalogView,
    objects: Arc<storage::ObjectStore>,
    operations: OperationRegistry,
    changes: ChangeFeed,
    queue_wakeups: QueueWakeups,
    watch: Arc<ProjectWatchSet>,
    recovery: RecoveryRegistry,
    writer_hold: Histogram,
    directory: PathBuf,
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
    guard: MutexGuard<'a, WriterState>,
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
    idle: Mutex<Vec<Connection>>,
    returned: Condvar,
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
    ) -> Result<Self, WorkbenchError> {
        let directory = store.directory.clone();
        let objects = store.objects().clone();
        Ok(Self {
            reads: ReadPool::open(&directory)?,
            catalog: CatalogView {
                published: RwLock::new(PublishedCatalog {
                    generation: 1,
                    snapshot: Arc::new(catalog),
                }),
            },
            writer: Mutex::new(WriterState {
                store,
                creation_previews: HashMap::new(),
                transient_drafts: HashMap::new(),
                checkouts: CheckoutReservations::default(),
            }),
            objects,
            operations: OperationRegistry::new(),
            changes: ChangeFeed::new(),
            queue_wakeups: QueueWakeups::default(),
            watch: Arc::new(ProjectWatchSet::new()),
            recovery,
            writer_hold: Histogram::new(),
            directory,
        })
    }

    /// Enters the writer for one short section.
    ///
    /// A writer poisoned by a panic in an earlier section is recovered: a transaction that the
    /// panic left open is rolled back, so nothing of that section commits, and the same connection
    /// continues. Only a failed rollback reports [`WorkbenchError::RecoveryRequired`].
    pub(crate) fn writer(&self) -> Result<WriterSection<'_>, WorkbenchError> {
        let guard = match self.writer.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                let guard = poisoned.into_inner();
                if !guard.store.connection.is_autocommit() {
                    guard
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

    /// Borrows a read-only connection for one query.
    pub(crate) fn reads(&self) -> Result<ReadConnection<'_>, WorkbenchError> {
        self.reads.connection()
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

    /// The held data directory.
    pub(crate) fn directory(&self) -> &Path {
        &self.directory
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
        match writer.store.checkpoint_wal() {
            Ok(checkpoint) if checkpoint.complete => {}
            Ok(_) => {
                eprintln!("Peer Spec: the shutdown checkpoint left frames in the database log.")
            }
            Err(error) => eprintln!("Peer Spec: the shutdown checkpoint failed: {error}"),
        }
    }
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
        let mut catalog = self.guard.store.catalog()?;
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

    /// The wake signals of running queue dispatchers, raised by commits that can make a queue's
    /// head eligible.
    pub(crate) fn queue_wakeups(&self) -> &'a QueueWakeups {
        &self.core.queue_wakeups
    }

    /// This session's recovery blockers without a durable record.
    pub(crate) fn recovery(&self) -> &'a RecoveryRegistry {
        &self.core.recovery
    }

    fn require_committed(&self, what: &str) -> Result<(), WorkbenchError> {
        if !self.guard.store.connection.is_autocommit() {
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
        self.guard.checkouts.require_unreserved(root)?;
        self.guard.checkouts.roots.push(root.to_owned());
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
        &self.guard
    }
}
impl DerefMut for WriterSection<'_> {
    fn deref_mut(&mut self) -> &mut WriterState {
        &mut self.guard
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
        let idle = (0..READ_CONNECTIONS)
            .map(|_| storage::open_reader(directory))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            idle: Mutex::new(idle),
            returned: Condvar::new(),
        })
    }

    /// Waits for an idle connection. Connections are lent for one query at a time, so the wait is
    /// bounded by the slowest concurrent query.
    fn connection(&self) -> Result<ReadConnection<'_>, WorkbenchError> {
        // A poisoned pool still holds valid idle connections.
        let mut idle = crate::execution::recover_lock(&self.idle);
        loop {
            if let Some(connection) = idle.pop() {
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

    fn close(&mut self) {
        self.idle
            .get_mut()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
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
            self.pool
                .idle
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(connection);
            self.pool.returned.notify_one();
        }
    }
}

impl CheckoutReservations {
    /// Refuses `path` while a Git checkout reserves an overlapping root.
    pub(crate) fn require_unreserved(&self, path: &Path) -> Result<(), WorkbenchError> {
        if self
            .roots
            .iter()
            .any(|root| path.starts_with(root) || root.starts_with(path))
        {
            return Err(WorkbenchError::Conflict(
                "A Git checkout is changing this folder. Try again after it finishes.".into(),
            ));
        }
        Ok(())
    }
}

impl CheckoutReservations {
    fn remove(&mut self, root: &Path) {
        if let Some(index) = self.roots.iter().position(|r| r == root) {
            self.roots.swap_remove(index);
        }
    }
}

impl CheckoutReservation<'_> {
    /// Releases the root inside a writer section of the same core.
    pub(crate) fn release(mut self, writer: &mut WriterSection<'_>) {
        writer.checkouts.remove(&self.root);
        self.held = false;
    }
}

impl Drop for CheckoutReservation<'_> {
    fn drop(&mut self) {
        if !self.held {
            return;
        }
        // Release even when the writer was poisoned by a panic elsewhere: the reservation list is
        // independent of any half-finished transaction.
        self.core
            .writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .checkouts
            .remove(&self.root);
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
