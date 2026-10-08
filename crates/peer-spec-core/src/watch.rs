//! The core watch set: watch-root resolution and change coalescing (REQ-047.5; design §6;
//! SCN-213). It replaces the native `ProjectWatchSet.swift`, which kept the same rules per
//! FSEvents stream.
//!
//! **Event sources are platform integration** (AGENTS.md). The native app keeps its FSEvents
//! streams, configures them from [`Workbench::watch_roots`] and forwards the changed paths to
//! [`Workbench::note_file_events`]. The core's own `notify` source ([`Workbench::start_file_events`],
//! SPEC-008 T1.16, D25) feeds the same entry point; see `file_events`.
//!
//! **Owners and sources.** An owner is a project or the set of standalone specifications. Its
//! sources are the locations whose change can affect its catalog rows: a project's configured
//! discovery roots below its folder, or each standalone specification's folder. An event path
//! affects an owner when it equals a source, lies under one, or is an ancestor of one (a removed
//! or recreated parent). All comparisons are by path components, never by string prefix.
//!
//! **Fence.** Every noted event records a fence of its owner: a hash of the owner's resolved
//! sources. When a batch fires, an owner whose fence changed (roots saved, project removed or
//! moved, standalone specification added, removed or repaired) has its events dropped, because the
//! command that changed the configuration scans on its own. A rename changes no source, so it
//! keeps pending events. This is the catalog-generation fence of the design, keyed to what is
//! watched rather than to every publication, so an unrelated publication never discards an event.
//!
//! **Coalescer.** Events of one owner wait for 300 ms without a new event (debounce) but never
//! longer than 2 s after the first pending event (maximum wait), so a process that writes steadily
//! cannot postpone a refresh (SCN-213). Owners are independent. A batch that fires starts one
//! background scan per owner on the external lane (supersession key `ScanKind::Background`) and,
//! when the scan settled, checks the open documents of that owner. At most one watch scan per
//! owner runs at a time: events that arrive meanwhile stay pending and fire when it finishes, so a
//! scan slower than the maximum wait is not cancelled over and over.
//!
//! **Timer.** One alarm future per distinct earliest deadline runs on the executor's timer
//! thread. It is polled by a small detached task ([`spawn_detached`]), so no thread is created
//! per project or per batch and no lane worker waits. The code run on the timer thread only
//! decides what is due and submits jobs.
//!
//! **Open documents.** The interface registers the documents it displays with their revision
//! ([`Workbench::set_open_documents_for_view`]). After an owner's scan, each registered document
//! of that owner is checked with the bounded `document_revision` read (no rendering) and a
//! `DocumentChanged` notice is published when its revision differs from the registered one.
//!
//! **Failures.** A watch scan has no caller. Cancellation (a newer scan), a conflict or an
//! unavailable project (stale configuration, running checkout) are expected and silent. Anything
//! else is published as an `OperationSettled` notice with a failed outcome and the operation id
//! `file-watch:<owner>`. An event that could not be admitted to the lane is noted again.
//!
//! Dependencies: execution (timer and lanes), operations (scan keys), the shared core state.
use crate::execution::{self, Executor, Lane, recover_lock};
use crate::operations::ScanKind;
use crate::spec_path::SpecPath;
use crate::{
    Cancellation, CatalogSnapshot, ChangeKind, CoreState, OperationOutcome, ProjectRow,
    SpecificationRow, Workbench, WorkbenchError, files, platform,
};
use file_events::FileEventSource;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::future::Future;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant};

mod file_events;

/// Quiet time after the last event of an owner before its refresh starts.
const DEBOUNCE: Duration = Duration::from_millis(300);
/// The longest an owner's refresh may wait after its first pending event.
const MAX_WAIT: Duration = Duration::from_secs(2);
/// Documents the interface may register as open at once.
const OPEN_DOCUMENT_LIMIT: usize = 64;
/// Prefix of the operation id under which a failed watch scan is published.
const OPERATION_PREFIX: &str = "file-watch";

/// What a watch root belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum WatchOwner {
    Project {
        project_id: String,
    },
    /// Every standalone specification; one refresh covers them all.
    StandaloneSpecifications,
}

impl WatchOwner {
    fn label(&self) -> String {
        match self {
            Self::Project { project_id } => format!("project:{project_id}"),
            Self::StandaloneSpecifications => "standalone".into(),
        }
    }
}

/// Existing directories the interface should watch for one owner, as absolute paths.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchRoot {
    pub owner: WatchOwner,
    /// Sorted and unique. A project's entry holds, for each configured root, its deepest
    /// existing directory below the project folder; a standalone entry holds each specification's
    /// parent folder (or the specification folder itself when its parent cannot be watched).
    pub paths: Vec<String>,
}

/// The directories to watch for one published catalog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchRoots {
    /// The generation of the published catalog these roots were resolved from. Resolve again
    /// when a `CatalogChanged` notice carries a newer one.
    pub catalog_generation: u64,
    /// Owners with at least one watchable directory, in catalog order, standalone last.
    pub roots: Vec<WatchRoot>,
}

/// A document the interface displays, with the revision it displays.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct OpenDocument {
    pub specification_id: String,
    pub relative_path: String,
    /// The revision the interface has loaded; a `DocumentChanged` notice follows when the saved
    /// bytes have a different one.
    pub revision: String,
}

impl Workbench {
    /// Reports file-system events from an interface-owned event source (REQ-047.5).
    ///
    /// `paths` are absolute paths that changed, as the platform reports them. Paths that affect no
    /// opened project root or standalone specification are ignored. The call only records the
    /// events and arms the shared timer: it never scans, reads source files or waits, so it is
    /// safe on any thread, including a platform callback. The refresh itself runs later as a
    /// background scan; the interface learns of it through `CatalogChanged` and `DocumentChanged`
    /// notices. Fails with [`WorkbenchError::InvalidInput`] and records nothing when a path is not
    /// absolute.
    pub fn note_file_events(&self, paths: &[String]) -> Result<(), WorkbenchError> {
        self.core.watch().note_file_events(&self.core, paths)
    }

    /// Starts the core's file-event source (REQ-073.5, D25): it watches [`Self::watch_roots`]
    /// recursively, follows catalog changes, and reports changes through the coalescing path of
    /// [`Self::note_file_events`]. Interfaces that own an event source (the native app's FSEvents
    /// streams) do not call it. Opening a workbench starts no watcher; call this once after
    /// opening. Idempotent. The source stops on [`Self::close`] or when the workbench is dropped.
    /// Fails with [`WorkbenchError::Io`] when the platform watcher cannot be created; a root that
    /// cannot be watched is reported as a failed `file-watch:events` operation notice instead.
    pub fn start_file_events(&self) -> Result<(), WorkbenchError> {
        self.core.watch().start_file_events(&self.core)
    }

    /// The directories an interface-owned event source should watch for the opened projects and
    /// standalone specifications. Reads the published catalog and checks the folders on disk
    /// without any lock; a folder that is missing, not a directory or reached through a link is
    /// not offered.
    pub fn watch_roots(&self) -> WatchRoots {
        let published = self.core.published_catalog();
        resolve_watch_roots(published.generation, &published.snapshot)
    }

    /// Replaces one view's displayed documents without changing registrations of other views.
    /// Their owners' refreshes check each one for a change of its saved bytes. An empty list
    /// releases the view. Registrations are session-only; the combined list is bounded to 64
    /// entries ([`WorkbenchError::Limit`]), and repeated specification paths within a view are
    /// refused ([`WorkbenchError::InvalidInput`]).
    pub fn set_open_documents_for_view(
        &self,
        view_id: &str,
        documents: Vec<OpenDocument>,
    ) -> Result<(), WorkbenchError> {
        self.core
            .watch()
            .set_open_documents_for_view(view_id, documents)
    }
}

/// Owns the coalescer and the open documents of one workbench.
///
/// Ownership: created with the workbench, shared by its timer and refresh tasks through an `Arc`.
/// Those tasks hold only a weak reference to the core while they sleep, so a dropped workbench
/// releases its data directory without waiting for a timer. A refresh job that is already running
/// holds the core until it settles, like a run worker.
pub(crate) struct ProjectWatchSet {
    state: Mutex<WatchState>,
    /// The core's file-event source once started; a leaf lock like `state`.
    source: Mutex<Option<FileEventSource>>,
}

struct WatchState {
    coalescer: Coalescer,
    /// Deadlines that have a live alarm. The earliest one covers every later deadline: when it
    /// fires it re-arms for whatever is still pending.
    armed: BTreeSet<Instant>,
    open_documents: BTreeMap<String, Vec<OpenDocument>>,
}

impl ProjectWatchSet {
    pub(crate) fn new() -> Self {
        Self::with_timing(DEBOUNCE, MAX_WAIT)
    }

    fn with_timing(debounce: Duration, max_wait: Duration) -> Self {
        Self {
            state: Mutex::new(WatchState {
                coalescer: Coalescer::new(debounce, max_wait),
                armed: BTreeSet::new(),
                open_documents: BTreeMap::new(),
            }),
            source: Mutex::new(None),
        }
    }

    /// Starts the file-event source unless it is running. See [`Workbench::start_file_events`].
    pub(crate) fn start_file_events(&self, core: &Arc<CoreState>) -> Result<(), WorkbenchError> {
        let mut source = recover_lock(&self.source);
        if source.is_none() {
            *source = Some(FileEventSource::start(core)?);
        }
        Ok(())
    }

    /// Tells a running source that its watch roots may have changed: the published catalog
    /// changed, or a watched root was removed or recreated. Never blocks on file-system work, so
    /// the publication or event delivery that calls it is not delayed.
    pub(crate) fn watch_roots_changed(&self) {
        if let Some(source) = recover_lock(&self.source).as_ref() {
            source.roots_changed();
        }
    }

    /// Stops the file-event source, if running.
    pub(crate) fn stop_file_events(&self) {
        recover_lock(&self.source).take();
    }

    fn lock(&self) -> MutexGuard<'_, WatchState> {
        // Every update leaves the state consistent, so a poisoned lock is recovered.
        recover_lock(&self.state)
    }

    pub(crate) fn note_file_events(
        self: &Arc<Self>,
        core: &Arc<CoreState>,
        paths: &[String],
    ) -> Result<(), WorkbenchError> {
        self.note_at(core, paths, Instant::now())?;
        self.arm(core)
    }

    /// Records the events noted at `now`. Separate from the timer so tests drive time directly.
    fn note_at(
        &self,
        core: &CoreState,
        paths: &[String],
        now: Instant,
    ) -> Result<(), WorkbenchError> {
        let events = paths
            .iter()
            .map(|path| {
                normalized(path).ok_or_else(|| {
                    WorkbenchError::InvalidInput(format!(
                        "A file event path must be absolute, not \"{path}\"."
                    ))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if events.is_empty() {
            return Ok(());
        }
        let owners = resolve_owners(&core.catalog());
        let mut state = self.lock();
        for owner in owners
            .iter()
            .filter(|owner| events.iter().any(|event| owner.is_affected_by(event)))
        {
            state.coalescer.note(owner.owner.clone(), owner.fence, now);
        }
        Ok(())
    }

    /// Takes the owners whose refresh is due at `now`, dropping those whose fence changed.
    fn take_due_at(&self, core: &CoreState, now: Instant) -> Due {
        let current = resolve_owners(&core.catalog())
            .into_iter()
            .map(|owner| (owner.owner, owner.fence))
            .collect();
        self.lock().coalescer.take_due(now, &current)
    }

    /// Ensures an alarm exists at or before the earliest pending deadline.
    fn arm(self: &Arc<Self>, core: &Arc<CoreState>) -> Result<(), WorkbenchError> {
        let executor = Executor::shared()?;
        let deadline = {
            let mut state = self.lock();
            let Some(next) = state.coalescer.next_deadline() else {
                return Ok(());
            };
            if state.armed.first().is_some_and(|armed| *armed <= next) {
                return Ok(());
            }
            state.armed.insert(next);
            next
        };
        let sleep = executor.sleep(deadline.saturating_duration_since(Instant::now()));
        let watch = self.clone();
        let core = Arc::downgrade(core);
        spawn_detached(async move {
            sleep.await;
            watch.fire(&core, deadline);
        });
        Ok(())
    }

    /// Runs on the timer thread when an alarm is due: decides what is due, submits one refresh
    /// task per owner and re-arms for what remains. It performs no file-system work.
    fn fire(self: &Arc<Self>, core: &Weak<CoreState>, alarm: Instant) {
        let Some(core) = core.upgrade() else {
            // The workbench was dropped; its pending events have nothing left to refresh.
            return;
        };
        self.lock().armed.remove(&alarm);
        for owner in self.take_due_at(&core, Instant::now()).run {
            spawn_detached(self.clone().refresh(core.clone(), owner));
        }
        if let Err(error) = self.arm(&core) {
            report_failure(&core, "timer", &error);
        }
    }

    /// One owner's refresh on the external lane. Always marks the owner idle again and re-arms.
    async fn refresh(self: Arc<Self>, core: Arc<CoreState>, owner: WatchOwner) {
        let job = {
            let (watch, core, owner) = (self.clone(), core.clone(), owner.clone());
            move |cancellation: Cancellation| watch.refresh_owner(&core, &owner, &cancellation)
        };
        let result = execution::submit(Lane::External, Cancellation::new(), job).await;
        // The lane stayed full: the refresh did not run, so the events are noted again.
        let renote = match result {
            Err(WorkbenchError::NotAdmitted(_)) => resolve_owners(&core.catalog())
                .into_iter()
                .find(|resolved| resolved.owner == owner)
                .map(|resolved| resolved.fence),
            _ => None,
        };
        {
            let mut state = self.lock();
            state.coalescer.finish(&owner);
            if let Some(fence) = renote {
                state.coalescer.note(owner.clone(), fence, Instant::now());
            }
        }
        if let Err(error) = &result {
            report_failure(&core, &owner.label(), error);
        }
        if let Err(error) = self.arm(&core) {
            report_failure(&core, &owner.label(), &error);
        }
    }

    /// Scans `owner` as a background scan, then checks its open documents. Runs on a lane worker.
    fn refresh_owner(
        &self,
        core: &CoreState,
        owner: &WatchOwner,
        cancellation: &Cancellation,
    ) -> Result<(), WorkbenchError> {
        let scanned = match owner {
            WatchOwner::Project { project_id } => core
                .scan_project(ScanKind::Background, project_id, cancellation)
                .map(drop),
            WatchOwner::StandaloneSpecifications => core
                .refresh_standalone_specifications(cancellation)
                .map(drop),
        };
        // A superseded or failed scan does not make the documents' bytes any less current.
        let checked = self.check_open_documents(core, owner, cancellation);
        scanned.and(checked)
    }

    /// Publishes `DocumentChanged` for each registered document of `owner` whose saved revision
    /// differs from the registered one. A document that is gone or replaced is the scan's to
    /// report (the specification becomes unavailable); other failures are returned.
    fn check_open_documents(
        &self,
        core: &CoreState,
        owner: &WatchOwner,
        cancellation: &Cancellation,
    ) -> Result<(), WorkbenchError> {
        let catalog = core.catalog();
        let candidates: Vec<OpenDocument> = self
            .lock()
            .open_documents
            .values()
            .flatten()
            .filter(|document| {
                owner_of_specification(&catalog, &document.specification_id).as_ref() == Some(owner)
            })
            .cloned()
            .collect();
        let mut failure = None;
        let mut published = BTreeSet::new();
        for document in candidates {
            cancellation.check()?;
            match core.document_revision(
                &document.specification_id,
                &document.relative_path,
                cancellation,
            ) {
                Ok(revision) if revision != document.revision => {
                    // Only the registration that was compared may be advanced; a replaced list
                    // keeps the interface's own revision.
                    let advanced = self
                        .lock()
                        .open_documents
                        .values_mut()
                        .flatten()
                        .find(|open| {
                            open.specification_id == document.specification_id
                                && open.relative_path == document.relative_path
                                && open.revision == document.revision
                        })
                        .map(|open| open.revision = revision.clone())
                        .is_some();
                    if advanced
                        && published.insert((
                            document.specification_id.clone(),
                            document.relative_path.clone(),
                        ))
                    {
                        core.changes().publish(ChangeKind::DocumentChanged {
                            specification_id: document.specification_id,
                            relative_path: document.relative_path,
                            revision,
                        });
                    }
                }
                Ok(_) => {}
                Err(
                    WorkbenchError::NotFound(_)
                    | WorkbenchError::Unavailable(_)
                    | WorkbenchError::Conflict(_),
                ) => {}
                Err(error) => {
                    failure.get_or_insert(error);
                }
            }
        }
        failure.map_or(Ok(()), Err)
    }

    fn set_open_documents_for_view(
        &self,
        view_id: &str,
        documents: Vec<OpenDocument>,
    ) -> Result<(), WorkbenchError> {
        let mut keys = BTreeSet::new();
        for document in &documents {
            if !keys.insert((&document.specification_id, &document.relative_path)) {
                return Err(WorkbenchError::InvalidInput(format!(
                    "The open document {} is listed twice.",
                    document.relative_path
                )));
            }
        }
        let mut state = self.lock();
        let other_count: usize = state
            .open_documents
            .iter()
            .filter(|(id, _)| id.as_str() != view_id)
            .map(|(_, documents)| documents.len())
            .sum();
        if other_count + documents.len() > OPEN_DOCUMENT_LIMIT {
            return Err(WorkbenchError::Limit(format!(
                "At most {OPEN_DOCUMENT_LIMIT} open documents can be watched."
            )));
        }
        if documents.is_empty() {
            state.open_documents.remove(view_id);
        } else {
            state.open_documents.insert(view_id.to_owned(), documents);
        }
        Ok(())
    }
}

/// Publishes a failed watch scan, except for the expected outcomes of supersession and stale
/// configuration (see the module documentation).
fn report_failure(core: &CoreState, source: &str, error: &WorkbenchError) {
    if matches!(
        error,
        WorkbenchError::Cancelled(_)
            | WorkbenchError::Conflict(_)
            | WorkbenchError::Unavailable(_)
            | WorkbenchError::NotAdmitted(_)
            | WorkbenchError::Closed(_)
    ) {
        return;
    }
    core.changes().publish(ChangeKind::OperationSettled {
        operation_id: format!("{OPERATION_PREFIX}:{source}"),
        outcome: OperationOutcome::Failed {
            code: error.code().to_owned(),
        },
    });
}

fn owner_of_specification(catalog: &CatalogSnapshot, specification_id: &str) -> Option<WatchOwner> {
    let project = catalog.projects.iter().find(|project| {
        project
            .specifications
            .iter()
            .any(|s| s.id == specification_id)
    });
    match project {
        Some(project) => Some(WatchOwner::Project {
            project_id: project.id.clone(),
        }),
        None => catalog
            .standalone_specs
            .iter()
            .any(|s| s.id == specification_id)
            .then_some(WatchOwner::StandaloneSpecifications),
    }
}

// ---------------------------------------------------------------------------------------------
// Coalescing
// ---------------------------------------------------------------------------------------------

/// Identifies the watch configuration of an owner at the time an event was noted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fence(u64);

/// Per-owner debounce with a maximum wait. Pure state: every method takes the time, so tests
/// drive a virtual clock.
///
/// Invariants: an owner has at most one pending entry; an owner is in flight from the moment its
/// entry was taken until [`Coalescer::finish`], and events noted meanwhile form a new entry that
/// is not taken before then.
struct Coalescer {
    debounce: Duration,
    max_wait: Duration,
    pending: BTreeMap<WatchOwner, Pending>,
    in_flight: BTreeSet<WatchOwner>,
}

struct Pending {
    first: Instant,
    last: Instant,
    fence: Fence,
}

impl Pending {
    fn deadline(&self, debounce: Duration, max_wait: Duration) -> Instant {
        (self.last + debounce).min(self.first + max_wait)
    }
}

/// The owners taken at one time.
#[derive(Debug, Default, PartialEq, Eq)]
struct Due {
    /// Owners to refresh now; each is in flight until [`Coalescer::finish`].
    run: Vec<WatchOwner>,
    /// Owners whose pending events were discarded because their fence changed.
    dropped: Vec<WatchOwner>,
}

impl Coalescer {
    fn new(debounce: Duration, max_wait: Duration) -> Self {
        Self {
            debounce,
            max_wait,
            pending: BTreeMap::new(),
            in_flight: BTreeSet::new(),
        }
    }

    /// Records an event of `owner` under `fence`. Events noted under another fence than the
    /// pending entry's replace it: the older events belong to a configuration that is gone.
    fn note(&mut self, owner: WatchOwner, fence: Fence, now: Instant) {
        match self.pending.get_mut(&owner) {
            Some(pending) if pending.fence == fence => pending.last = now,
            _ => {
                self.pending.insert(
                    owner,
                    Pending {
                        first: now,
                        last: now,
                        fence,
                    },
                );
            }
        }
    }

    /// The earliest deadline of an owner that is not in flight.
    fn next_deadline(&self) -> Option<Instant> {
        self.pending
            .iter()
            .filter(|(owner, _)| !self.in_flight.contains(*owner))
            .map(|(_, pending)| pending.deadline(self.debounce, self.max_wait))
            .min()
    }

    /// Takes every owner that is due at `now` and idle. `current` holds the fence of each owner
    /// that still exists; a due owner with another fence, or none, is dropped.
    fn take_due(&mut self, now: Instant, current: &HashMap<WatchOwner, Fence>) -> Due {
        let due: Vec<WatchOwner> = self
            .pending
            .iter()
            .filter(|(owner, pending)| {
                !self.in_flight.contains(*owner)
                    && pending.deadline(self.debounce, self.max_wait) <= now
            })
            .map(|(owner, _)| owner.clone())
            .collect();
        let mut taken = Due::default();
        for owner in due {
            let Some(pending) = self.pending.remove(&owner) else {
                continue;
            };
            if current.get(&owner) == Some(&pending.fence) {
                self.in_flight.insert(owner.clone());
                taken.run.push(owner);
            } else {
                taken.dropped.push(owner);
            }
        }
        taken
    }

    /// Marks `owner` idle again, so events that arrived during its refresh can fire.
    fn finish(&mut self, owner: &WatchOwner) {
        self.in_flight.remove(owner);
    }
}

// ---------------------------------------------------------------------------------------------
// Resolution
// ---------------------------------------------------------------------------------------------

/// An owner with the locations whose change affects it.
struct ResolvedOwner {
    owner: WatchOwner,
    sources: Vec<PathBuf>,
    fence: Fence,
}

impl ResolvedOwner {
    fn new(owner: WatchOwner, sources: BTreeSet<PathBuf>) -> Self {
        let sources: Vec<PathBuf> = sources.into_iter().collect();
        let mut hasher = DefaultHasher::new();
        owner.hash(&mut hasher);
        sources.hash(&mut hasher);
        Self {
            owner,
            sources,
            fence: Fence(hasher.finish()),
        }
    }

    /// Whether an event at `event` equals, lies under or contains one of the sources.
    fn is_affected_by(&self, event: &Path) -> bool {
        self.sources
            .iter()
            .any(|source| event.starts_with(source) || source.starts_with(event))
    }
}

/// Resolves the owners of a published catalog that have at least one source. Purely lexical: no
/// file is touched, so noting an event never blocks on the file system.
fn resolve_owners(catalog: &CatalogSnapshot) -> Vec<ResolvedOwner> {
    let mut owners = Vec::new();
    for project in &catalog.projects {
        let Some(base) = normalized(&project.path) else {
            continue;
        };
        // A configured root that is not a plain relative path cannot lie under the project.
        let sources = project
            .roots
            .iter()
            .filter_map(|root| SpecPath::parse(root).ok())
            .map(|relative| files::os_path(&base, &relative))
            .collect();
        owners.push(ResolvedOwner::new(
            WatchOwner::Project {
                project_id: project.id.clone(),
            },
            sources,
        ));
    }
    let standalone = catalog
        .standalone_specs
        .iter()
        .filter_map(|specification| normalized(&specification.path))
        .collect();
    owners.push(ResolvedOwner::new(
        WatchOwner::StandaloneSpecifications,
        standalone,
    ));
    owners.retain(|owner| !owner.sources.is_empty());
    owners
}

/// The absolute path with `.` and `..` components resolved lexically; `None` when it is not
/// absolute. Symbolic links are not resolved.
fn normalized(path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
    if !path.is_absolute() {
        return None;
    }
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            other => result.push(other),
        }
    }
    Some(result)
}

/// Resolves the directories to watch for `catalog`, checking the folders on disk.
fn resolve_watch_roots(catalog_generation: u64, catalog: &CatalogSnapshot) -> WatchRoots {
    let mut roots = Vec::new();
    for project in &catalog.projects {
        let paths = project_watch_paths(project);
        if !paths.is_empty() {
            roots.push(WatchRoot {
                owner: WatchOwner::Project {
                    project_id: project.id.clone(),
                },
                paths: path_strings(paths),
            });
        }
    }
    let standalone: BTreeSet<PathBuf> = catalog
        .standalone_specs
        .iter()
        .filter_map(standalone_watch_path)
        .collect();
    if !standalone.is_empty() {
        roots.push(WatchRoot {
            owner: WatchOwner::StandaloneSpecifications,
            paths: path_strings(standalone),
        });
    }
    WatchRoots {
        catalog_generation,
        roots,
    }
}

fn path_strings(paths: BTreeSet<PathBuf>) -> Vec<String> {
    paths
        .into_iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
}

/// For each configured root, its deepest existing directory below the project folder. Nothing is
/// watched for a project whose folder is not a plain directory.
fn project_watch_paths(project: &ProjectRow) -> BTreeSet<PathBuf> {
    let Some(base) = normalized(&project.path).filter(|path| is_plain_directory(path)) else {
        return BTreeSet::new();
    };
    project
        .roots
        .iter()
        .filter_map(|root| SpecPath::parse(root).ok())
        .filter_map(|relative| nearest_existing_directory(&base, &relative))
        .collect()
}

/// The directories [`resolve_watch_roots`] would watch if they existed: every project root and
/// each standalone specification's parent and folder. A missing one is watched through an
/// ancestor (or not at all), so the event source asks cheaply whether one has appeared.
fn desired_watch_directories(catalog: &CatalogSnapshot) -> BTreeSet<PathBuf> {
    let project_roots = catalog.projects.iter().filter_map(|project| {
        normalized(&project.path).map(|base| {
            project
                .roots
                .iter()
                .filter_map(|root| SpecPath::parse(root).ok())
                .map(move |relative| {
                    relative
                        .names()
                        .fold(base.clone(), |path, name| path.join(name))
                })
        })
    });
    let standalone = catalog
        .standalone_specs
        .iter()
        .filter_map(|specification| normalized(&specification.path))
        .flat_map(|path| [path.parent().map(Path::to_path_buf), Some(path)])
        .flatten();
    project_roots.flatten().chain(standalone).collect()
}

/// Walks `relative` below `base` and returns the deepest directory that exists, so a root that is
/// created later is noticed through its parent. A component that is a file, a link or reached
/// through a link ends the walk without a result.
fn nearest_existing_directory(base: &Path, relative: &SpecPath) -> Option<PathBuf> {
    let mut current = base.to_path_buf();
    for name in relative.names() {
        let candidate = current.join(name);
        match std::fs::symlink_metadata(&candidate) {
            Ok(metadata) if metadata.is_dir() && is_canonical(&candidate) => current = candidate,
            Ok(_) => return None,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(current),
            Err(_) => return None,
        }
    }
    Some(current)
}

/// A standalone specification is watched through its parent, so removal and recreation of the
/// folder are noticed; its own folder is used when the parent cannot be watched.
fn standalone_watch_path(specification: &SpecificationRow) -> Option<PathBuf> {
    let path = normalized(&specification.path)?;
    path.parent()
        .filter(|parent| is_plain_directory(parent))
        .map(Path::to_path_buf)
        .or_else(|| is_plain_directory(&path).then_some(path))
}

/// An existing directory that is not a link and is not reached through one.
fn is_plain_directory(path: &Path) -> bool {
    path.is_absolute()
        && std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
        && is_canonical(path)
}

/// Whether `path` is already the platform's one canonical spelling (no link, no verbatim prefix).
fn is_canonical(path: &Path) -> bool {
    platform::canonicalize(path).is_ok_and(|resolved| resolved == path)
}

// ---------------------------------------------------------------------------------------------
// Detached tasks
// ---------------------------------------------------------------------------------------------

/// A future that is driven by its own wake-ups, with no thread and no runtime behind it.
///
/// It is first polled by [`spawn_detached`]'s caller and afterwards by whichever thread wakes it:
/// the executor's timer thread when its alarm is due, or a lane worker when a submitted job
/// completes. A wake-up that arrives while another thread is polling makes that thread poll again,
/// so none is lost and the future is never polled concurrently. A panic while polling drops the
/// future instead of unwinding into the timer thread.
struct DetachedTask {
    future: Mutex<Option<Pin<Box<dyn Future<Output = ()> + Send>>>>,
    notified: AtomicBool,
}

fn spawn_detached(future: impl Future<Output = ()> + Send + 'static) {
    let task = Arc::new(DetachedTask {
        future: Mutex::new(Some(Box::pin(future))),
        notified: AtomicBool::new(false),
    });
    task.run();
}

impl DetachedTask {
    fn run(self: &Arc<Self>) {
        loop {
            let mut slot = match self.future.try_lock() {
                Ok(slot) => slot,
                Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
                // Another thread is polling; it sees `notified` after its poll and polls again.
                Err(std::sync::TryLockError::WouldBlock) => return,
            };
            self.notified.store(false, Ordering::SeqCst);
            if let Some(future) = slot.as_mut() {
                let waker = Waker::from(self.clone());
                let mut context = Context::from_waker(&waker);
                let polled = catch_unwind(AssertUnwindSafe(|| future.as_mut().poll(&mut context)));
                if !matches!(polled, Ok(Poll::Pending)) {
                    *slot = None;
                }
            }
            drop(slot);
            if !self.notified.load(Ordering::SeqCst) {
                return;
            }
        }
    }
}

impl Wake for DetachedTask {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.notified.store(true, Ordering::SeqCst);
        self.run();
    }
}

#[cfg(test)]
mod tests;
