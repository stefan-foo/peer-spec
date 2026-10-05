//! The core-owned file-event source (SPEC-008 T1.16, D25): one `notify` watcher per workbench
//! that feeds the watch set of the parent module on Windows, Linux and macOS.
//!
//! **What is watched.** The directories of [`Workbench::watch_roots`], each recursively. Every
//! catalog publication wakes a follower thread that resolves the roots again and watches or
//! unwatches only the difference, so the source follows projects, discovery roots and standalone
//! specifications as they are added, changed and removed.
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
use super::{report_failure, resolve_watch_roots};
use crate::{CoreState, WorkbenchError};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Weak};

/// Identifies the source in the operation id of a failure notice (`file-watch:events`).
const SOURCE_LABEL: &str = "events";

/// The running event source of one workbench; dropping it stops the watches.
pub(super) struct FileEventSource {
    /// Wakes the follower thread; the thread ends when this sender is dropped.
    roots_changed: Sender<()>,
}

impl FileEventSource {
    /// Creates the platform watcher and the follower thread, which watches the current roots
    /// before it waits for the next catalog publication. Fails with [`WorkbenchError::Io`] when
    /// the platform watcher or the thread cannot be created; watching an individual root can fail
    /// later and is reported as a failed `file-watch:events` operation.
    pub(super) fn start(core: &Arc<CoreState>) -> Result<Self, WorkbenchError> {
        let handler_core = Arc::downgrade(core);
        let watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            deliver(&handler_core, event);
        })
        .map_err(|error| io_error("The file-event watcher could not be created", &error))?;
        let (roots_changed, wakes) = channel();
        let follower_core = Arc::downgrade(core);
        std::thread::Builder::new()
            .name("peer-spec-file-events".into())
            .spawn(move || follow_roots(watcher, follower_core, wakes))
            .map_err(|error| io_error("The file-event thread could not be started", &error))?;
        // The first wake makes the follower watch the roots that exist now.
        roots_changed
            .send(())
            .map_err(|error| io_error("The file-event thread ended at once", &error))?;
        Ok(Self { roots_changed })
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

/// Runs on the platform's callback thread: records one event batch, or the loss of events.
fn deliver(core: &Weak<CoreState>, event: notify::Result<Event>) {
    let Some(core) = core.upgrade() else {
        return;
    };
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

/// The follower thread: keeps `watcher` on the current watch roots, once per wake.
fn follow_roots(mut watcher: RecommendedWatcher, core: Weak<CoreState>, wakes: Receiver<()>) {
    let mut watched = BTreeSet::<PathBuf>::new();
    while wakes.recv().is_ok() {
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
        for gone in watched.difference(&wanted).cloned().collect::<Vec<_>>() {
            // A directory that no longer exists has lost its platform watch with it, so an
            // unwatch error here has nothing left to undo.
            let _ = watcher.unwatch(&gone);
            watched.remove(&gone);
        }
        for added in wanted.difference(&watched).cloned().collect::<Vec<_>>() {
            match watcher.watch(&added, RecursiveMode::Recursive) {
                Ok(()) => {
                    watched.insert(added);
                }
                // Not remembered, so the next publication tries this root again.
                Err(error) => report_failure(
                    &core,
                    SOURCE_LABEL,
                    &io_error(&format!("{} could not be watched", added.display()), &error),
                ),
            }
        }
    }
}
