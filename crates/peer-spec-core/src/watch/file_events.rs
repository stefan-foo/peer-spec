//! The core-owned file-event source (SPEC-008 T1.16, D25): one `notify` watcher per workbench
//! that feeds the watch set of the parent module on Windows, Linux and macOS.
//!
//! **What is watched.** The directories of [`Workbench::watch_roots`], each recursively. Every
//! catalog publication wakes a follower thread that resolves the roots again and watches or
//! unwatches only the difference, so the source follows projects, discovery roots and standalone
//! specifications as they are added, changed and removed. A root that is removed, recreated or
//! renamed (seen as an event on the root or an ancestor, an error naming it, or a root that is no
//! longer a directory at the next resolution) is forgotten and watched again while still wanted.
//! A periodic check re-arms a returning root even when no watched ancestor or catalog
//! publication can announce its return. The check is cheap: each tick only asks whether a watched
//! root is still a directory and whether a failed root or a missing wanted directory has
//! appeared, and the full resolution (which canonicalizes every project and root) runs only on an
//! explicit wake (a publication or a root event) or when that check finds a change. Failed roots
//! are reported once per outage and retried; this never scans outside the configured roots.
//!
//! **What is reported.** Each change event is passed, as absolute paths, to the same entry that
//! interface-owned sources use (`ProjectWatchSet::note_file_events`), so debounce, the maximum
//! wait, fencing and the open-document check are shared. Access events are not changes and are
//! dropped. When the platform reports that events may have been lost (for example an overflowing
//! inotify queue), the source publishes a failed `file-watch:events` operation and notes every
//! watched root, so the next refresh rescans what may have changed.
//!
//! **Ownership and lifetime.** The follower thread owns the `notify` watcher, so the watcher is
//! never dropped on its own callback thread. Both threads hold the core only weakly: a dropped
//! workbench is never kept alive by its event source. The source value held by the watch set owns
//! the wake channel; dropping it (workbench close or drop) ends the follower, which drops the
//! watcher and stops the platform watches. The work is bounded: one follower thread, the
//! platform's own callback thread and no per-event allocation beyond the reported paths.
//!
//! Dependencies: the parent module (root resolution and failure reporting) and `notify`, which
//! is the only place the core touches a platform event API.
use super::{desired_watch_directories, report_failure, resolve_watch_roots};
use crate::execution::recover_lock;
use crate::{CoreState, WorkbenchError};
use notify::event::ModifyKind;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

/// Identifies the source in the operation id of a failure notice (`file-watch:events`).
const SOURCE_LABEL: &str = "events";
/// A root can lose its platform watch silently; reconciliation bounds the unwatched interval.
const ROOT_RECHECK: Duration = Duration::from_secs(1);

/// The running event source of one workbench; dropping it stops the watches.
pub(super) struct FileEventSource {
    /// Wakes the follower thread; the thread ends when this sender is dropped.
    roots_changed: Sender<()>,
    #[cfg(test)]
    roots: Arc<Mutex<RootChanges>>,
}

impl FileEventSource {
    /// Creates the platform watcher and the follower thread, which watches the current roots
    /// before it waits for the next catalog publication. Fails with [`WorkbenchError::Io`] when
    /// the platform watcher or the thread cannot be created; watching an individual root can fail
    /// later and is reported as a failed `file-watch:events` operation.
    pub(super) fn start(core: &Arc<CoreState>) -> Result<Self, WorkbenchError> {
        let handler_core = Arc::downgrade(core);
        let roots = Arc::new(Mutex::new(RootChanges::default()));
        let handler_roots = roots.clone();
        let watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            deliver(&handler_core, &handler_roots, event);
        })
        .map_err(|error| io_error("The file-event watcher could not be created", &error))?;
        let (roots_changed, wakes) = channel();
        let follower_core = Arc::downgrade(core);
        let follower_roots = roots.clone();
        std::thread::Builder::new()
            .name("peer-spec-file-events".into())
            .spawn(move || follow_roots(watcher, follower_core, follower_roots, wakes))
            .map_err(|error| io_error("The file-event thread could not be started", &error))?;
        // The first wake makes the follower watch the roots that exist now.
        roots_changed
            .send(())
            .map_err(|error| io_error("The file-event thread ended at once", &error))?;
        Ok(Self {
            roots_changed,
            #[cfg(test)]
            roots,
        })
    }

    /// Observes a completed watch registration, so tests do not guess readiness from elapsed time.
    #[cfg(test)]
    pub(super) fn is_watched(&self, path: &std::path::Path) -> bool {
        recover_lock(&self.roots).watched.contains(path)
    }

    /// Asks the follower to resolve the roots again. Never blocks, so the catalog publication
    /// that calls it is not delayed by file-system work.
    pub(super) fn roots_changed(&self) {
        // A send fails only when the follower has already ended, which means the core is gone.
        let _ = self.roots_changed.send(());
    }
}

fn io_error(context: &str, error: &dyn std::fmt::Display) -> WorkbenchError {
    WorkbenchError::Io(format!("{context}: {error}"))
}

/// The roots the follower last resolved and the roots whose platform watch may no longer be
/// live, shared by the callback thread and the follower. Neither thread holds the lock while it
/// calls the watcher, because a platform watcher may wait for its callback thread.
#[derive(Default)]
struct RootChanges {
    wanted: BTreeSet<PathBuf>,
    /// Roots that were removed, recreated or renamed (or an ancestor was), or that the watcher
    /// reported an error for. The follower unwatches them and watches them again if wanted.
    stale: BTreeSet<PathBuf>,
    #[cfg(test)]
    watched: BTreeSet<PathBuf>,
}

impl RootChanges {
    /// Marks every wanted root that is one of `paths` or lies below one of them. Returns whether
    /// any root was marked.
    fn mark_stale(&mut self, paths: &[PathBuf]) -> bool {
        let affected: Vec<PathBuf> = self
            .wanted
            .iter()
            .filter(|root| paths.iter().any(|path| root.starts_with(path)))
            .cloned()
            .collect();
        let marked = !affected.is_empty();
        self.stale.extend(affected);
        marked
    }
}

/// Whether an event can remove, recreate or rename a directory (and so a root's platform watch).
/// Content modifications are excluded: Windows reports them for a directory whose children
/// change, and re-watching a root on each of them would lose events.
fn changes_directory_entries(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))
    )
}

/// Runs on the platform's callback thread: records one event batch, or the loss of events. An
/// event or error that touches a watch root also asks the follower to watch that root again.
fn deliver(core: &Weak<CoreState>, roots: &Mutex<RootChanges>, event: notify::Result<Event>) {
    let Some(core) = core.upgrade() else {
        return;
    };
    let root_paths = match &event {
        Ok(event) if changes_directory_entries(&event.kind) => event.paths.as_slice(),
        Ok(_) => &[],
        Err(error) => error.paths.as_slice(),
    };
    if !root_paths.is_empty() && recover_lock(roots).mark_stale(root_paths) {
        core.watch().watch_roots_changed();
    }
    let paths: Vec<String> = match event {
        Ok(event) if matches!(event.kind, EventKind::Access(_)) => return,
        Ok(event) => event
            .paths
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
        Err(error) => {
            report_failure(
                &core,
                SOURCE_LABEL,
                &io_error("File events were lost", &error),
            );
            // Anything under any root may have changed.
            let published = core.published_catalog();
            resolve_watch_roots(published.generation, &published.snapshot)
                .roots
                .into_iter()
                .flat_map(|root| root.paths)
                .collect()
        }
    };
    if let Err(error) = core.watch().note_file_events(&core, &paths) {
        report_failure(&core, SOURCE_LABEL, &error);
    }
}

/// The follower thread: reconciles current roots on publication, root events and a bounded timer.
fn follow_roots(
    mut watcher: RecommendedWatcher,
    core: Weak<CoreState>,
    roots: Arc<Mutex<RootChanges>>,
    wakes: Receiver<()>,
) {
    let mut watched = BTreeSet::<PathBuf>::new();
    let mut unavailable = BTreeSet::<PathBuf>::new();
    // Directories that should be watched but did not exist at the last resolution (they are
    // watched through an ancestor, or not at all, until one appears).
    let mut missing = BTreeSet::<PathBuf>::new();
    loop {
        match wakes.recv_timeout(ROOT_RECHECK) {
            Ok(()) => {}
            Err(RecvTimeoutError::Timeout) => {
                // Nothing announced a change: resolve only when a watched root vanished or a
                // failed root returned.
                let vanished = watched.iter().any(|root| !root.is_dir());
                let returned = unavailable.iter().any(|root| root.is_dir())
                    || missing.iter().any(|root| root.symlink_metadata().is_ok());
                if !vanished && !returned {
                    continue;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // One resolution covers every publication that arrived meanwhile.
        while wakes.try_recv().is_ok() {}
        let Some(core) = core.upgrade() else {
            return;
        };
        let published = core.published_catalog();
        let wanted: BTreeSet<PathBuf> =
            resolve_watch_roots(published.generation, &published.snapshot)
                .roots
                .into_iter()
                .flat_map(|root| root.paths)
                .map(PathBuf::from)
                .collect();
        let stale = {
            let mut roots = recover_lock(&roots);
            roots.wanted = wanted.clone();
            std::mem::take(&mut roots.stale)
        };
        unavailable.retain(|root| wanted.contains(root));
        missing = desired_watch_directories(&published.snapshot)
            .into_iter()
            .filter(|root| !wanted.contains(root) && root.symlink_metadata().is_err())
            .collect();
        // A root that was deleted (some platforms drop its watch silently) or recreated keeps no
        // live platform watch, so it is forgotten and, while still wanted, watched again below.
        let lost: Vec<PathBuf> = watched
            .iter()
            .filter(|root| stale.contains(*root) || !root.is_dir())
            .cloned()
            .collect();
        for gone in watched
            .difference(&wanted)
            .cloned()
            .chain(lost)
            .collect::<Vec<_>>()
        {
            // A directory that no longer exists has lost its platform watch with it, so an
            // unwatch error here has nothing left to undo.
            let _ = watcher.unwatch(&gone);
            watched.remove(&gone);
        }
        for added in wanted.difference(&watched).cloned().collect::<Vec<_>>() {
            match watcher.watch(&added, RecursiveMode::Recursive) {
                Ok(()) => {
                    unavailable.remove(&added);
                    watched.insert(added);
                }
                Err(error) => {
                    // Retry at the next reconciliation, but report only once per outage.
                    if unavailable.insert(added.clone()) {
                        report_failure(
                            &core,
                            SOURCE_LABEL,
                            &io_error(&format!("{} could not be watched", added.display()), &error),
                        );
                    }
                }
            }
        }
        #[cfg(test)]
        {
            recover_lock(&roots).watched = watched.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::wait_until;
    use std::time::Instant;

    /// Use the real watcher with its events observed directly, so no catalog refresh can wake
    /// the follower. Both deletion detection and re-registration must come from reconciliation.
    #[test]
    fn a_deleted_root_is_rearmed_without_a_catalog_publication() {
        let base = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-watch-return-{}", uuid::Uuid::new_v4()));
        let root = base.join("watched");
        let spec = root.join("Spec");
        std::fs::create_dir_all(&spec).unwrap();
        std::fs::write(spec.join("README.md"), "# Specification\n").unwrap();
        let app = crate::Workbench::new(base.join("state").to_str().unwrap()).unwrap();
        app.open_specification(spec.to_str().unwrap()).unwrap();
        let root = crate::platform::canonicalize(&root).unwrap();
        let generation = app.core.published_catalog().generation;
        let (events, received) = channel();
        let watcher = notify::recommended_watcher(move |event| {
            let _ = events.send(event);
        })
        .unwrap();
        let roots = Arc::new(Mutex::new(RootChanges::default()));
        let follower_roots = roots.clone();
        let core = Arc::downgrade(&app.core);
        let (wake, wakes) = channel();
        let follower =
            std::thread::spawn(move || follow_roots(watcher, core, follower_roots, wakes));
        wake.send(()).unwrap();
        let observed = |watched| {
            wait_until(Duration::from_secs(5), || {
                recover_lock(&roots).watched.contains(&root) == watched
            })
        };
        let registered = observed(true);
        assert!(registered);
        std::fs::remove_dir_all(&root).unwrap();
        let removed = observed(false);
        std::fs::create_dir(&root).unwrap();
        let restored = observed(true);
        let unchanged = app.core.published_catalog().generation == generation;
        while received.try_recv().is_ok() {}
        let file = root.join("return.txt");
        std::fs::write(&file, "events are live again").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut delivered = false;
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            match received.recv_timeout(remaining) {
                Ok(Ok(event)) if event.paths.contains(&file) => {
                    delivered = true;
                    break;
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        drop(wake);
        follower.join().unwrap();
        drop(app);
        std::fs::remove_dir_all(base).unwrap();
        assert!(removed, "the deleted root remained registered");
        assert!(restored, "the returning root was not re-registered");
        assert!(unchanged, "no catalog publication should have been needed");
        assert!(
            delivered,
            "the replacement watch did not deliver a real file event"
        );
    }
}
