//! Managed application state: the workbench this process opened at launch.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use peer_spec_core::{StoreRefusal, Workbench, WorkbenchError, WorkbenchFailure};

use crate::{INTERFACE_NAME, launch};

/// The workbench this process opened at launch, or why it could not.
///
/// Opened once before the event loop starts and shared by every window for the life of the
/// process. A refused open is kept rather than ending the process, so the interface presents the
/// typed refusal (in use, Start fresh, newer store, location) and can ask for a retry or a Start
/// fresh, which replace the refusal with the open workbench.
pub(crate) struct LaunchedWorkbench {
    /// The command-line arguments the open uses, kept so a retry opens the same directory.
    arguments: Vec<OsString>,
    /// Shared with the jobs commands submit to core lanes, which must own what they use.
    opened: RwLock<Result<Arc<Workbench>, WorkbenchFailure>>,
    /// Serializes retry and Start fresh, so two attempts never compete for the directory lock.
    transition: Mutex<()>,
    /// The quit flow's [`Self::release`] closed the open workbench.
    released: AtomicBool,
}

impl LaunchedWorkbench {
    /// Opens the data directory named by `arguments` (see [`launch::data_directory_argument`])
    /// for this interface. Opening starts no provider, network service or scan.
    pub(crate) fn open(arguments: impl IntoIterator<Item = OsString>) -> Self {
        let arguments: Vec<OsString> = arguments.into_iter().collect();
        let opened = open_workbench(&arguments);
        Self {
            arguments,
            opened: RwLock::new(opened),
            transition: Mutex::new(()),
            released: AtomicBool::new(false),
        }
    }

    /// The open workbench, or the failure that refused it.
    pub(crate) fn workbench(&self) -> Result<Arc<Workbench>, WorkbenchFailure> {
        self.opened
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The data directory of the open workbench; `None` while the open is refused. Per-directory
    /// state the host writes (the web engine profile, window state) lives only in a directory the
    /// core opened, never in one it refused (an in-use or archived directory).
    pub(crate) fn opened_data_directory(&self) -> Option<PathBuf> {
        self.workbench()
            .ok()
            .map(|workbench| workbench.data_directory().to_owned())
    }

    /// The data directory named on the command line, or the core's default, as the core resolves
    /// it. Keys the single instance, so it is known whether or not the open succeeded.
    pub(crate) fn resolved_data_directory(&self) -> Result<PathBuf, WorkbenchError> {
        let explicit = launch::data_directory_argument(self.arguments.iter().cloned())?;
        Workbench::resolve_data_directory(explicit.as_deref())
    }

    /// Opens the workbench again after a refusal the user can resolve (another process held the
    /// directory, or it was not writable). Does nothing when the workbench is already open.
    pub(crate) fn retry_open(&self) -> Result<(), WorkbenchFailure> {
        let _transition = self
            .transition
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.workbench().is_ok() {
            return Ok(());
        }
        let opened = open_workbench(&self.arguments)?;
        *self
            .opened
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Ok(opened);
        Ok(())
    }

    /// Start fresh, after the user confirmed it: archives the pre-baseline store the launch was
    /// refused for and opens a new one. Returns the archive's path. Refused unless the launch
    /// failed with [`StoreRefusal::NeedsFreshStart`]; the core re-checks the directory itself.
    pub(crate) fn start_fresh(&self) -> Result<PathBuf, WorkbenchFailure> {
        let _transition = self
            .transition
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let needs_fresh_start = matches!(
            self.workbench(),
            Err(WorkbenchFailure {
                store_refusal: Some(StoreRefusal::NeedsFreshStart { .. }),
                ..
            })
        );
        if !needs_fresh_start {
            return Err(WorkbenchFailure::from(&WorkbenchError::Conflict(
                "Start fresh applies only to a data directory from an earlier development version."
                    .into(),
            )));
        }
        let failure = |error: WorkbenchError| WorkbenchFailure::from(&error);
        let explicit =
            launch::data_directory_argument(self.arguments.iter().cloned()).map_err(failure)?;
        let fresh = Workbench::start_fresh(explicit.as_deref(), INTERFACE_NAME).map_err(failure)?;
        follow_file_events(&fresh.workbench);
        fresh.workbench.schedule_launch_discovery();
        *self
            .opened
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Ok(Arc::new(fresh.workbench));
        Ok(fresh.archived_directory)
    }

    /// Starts the open workbench's provider model discovery for this launch (SPEC-014 D12), so
    /// the first composer has its models without a manual step. The core runs it on its external
    /// lane, records the result for every window and cancels it when the workbench closes; a
    /// second call discovers nothing more. Does nothing while the open is refused. Call it after
    /// the launch, a retry or a Start fresh opened the workbench.
    pub(crate) fn discover_provider(&self) {
        let Ok(workbench) = self.workbench() else {
            return;
        };
        let discovery = workbench.discover_agent_at_launch();
        tauri::async_runtime::spawn(async move {
            // A provider that cannot start settles as an unavailable setup the composer shows;
            // only a discovery that failed outright (other than a shutdown cancel) is logged.
            if let Err(error) = discovery.await
                && !matches!(
                    error,
                    WorkbenchError::Cancelled(_) | WorkbenchError::Closed(_)
                )
            {
                crate::log::warning("desktop.provider", error.code());
            }
        });
    }

    /// Releases the data directory before the process exits, the last step of the quit flow
    /// (T3.5): the core stops every agent and queue dispatcher (queues are paused, not cancelled),
    /// joins them within its own bound and closes storage and the directory lock. Fails with the
    /// core's `unavailable` while a worker is still stopping after that bound; storage then stays
    /// open and usable, and the caller may try again or exit anyway. A launch that was refused
    /// holds nothing, so there is nothing to release. Blocks; call it off the event loop.
    pub(crate) fn release(&self) -> Result<(), WorkbenchFailure> {
        let _transition = self
            .transition
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match self.workbench() {
            Ok(workbench) => workbench
                .close()
                .map(|()| self.released.store(true, Ordering::SeqCst))
                .map_err(|error| WorkbenchFailure::from(&error)),
            Err(_) => Ok(()),
        }
    }

    /// Whether this process still holds an open data directory: the open succeeded and
    /// [`Self::release`] has not closed it.
    pub(crate) fn holds_data_directory(&self) -> bool {
        self.workbench().is_ok() && !self.released.load(Ordering::SeqCst)
    }
}

fn open_workbench(arguments: &[OsString]) -> Result<Arc<Workbench>, WorkbenchFailure> {
    launch::data_directory_argument(arguments.iter().cloned())
        .and_then(|data_directory| Workbench::open(data_directory.as_deref(), INTERFACE_NAME))
        .inspect(follow_file_events)
        // The launch starts the provider discovery right after (`discover_provider`); a window that
        // asks first waits for it instead of finding no setup.
        .inspect(Workbench::schedule_launch_discovery)
        .map(Arc::new)
        .map_err(|error| WorkbenchFailure::from(&error))
}

/// Starts the core's file-event source for an opened workbench (T1.16, D25): this interface owns
/// no event source of its own. A watcher that cannot be created does not refuse the open, because
/// the workbench stays usable with explicit refresh; the failure is reported on stderr like the
/// host's other non-fatal failures.
fn follow_file_events(workbench: &Workbench) {
    if let Err(error) = workbench.start_file_events() {
        crate::log::warning(
            "desktop.watch",
            format_args!("could not watch project folders for changes: {error}"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(directory: &std::path::Path) -> Vec<OsString> {
        vec!["--data-directory".into(), directory.as_os_str().to_owned()]
    }

    /// A launch refused because another workbench holds the directory opens on retry once the
    /// holder is gone, and Start fresh is refused for a directory that needs none.
    #[test]
    fn a_retry_opens_the_directory_after_its_holder_closes() {
        let directory =
            std::env::temp_dir().join(format!("peerspec-launched-{}", std::process::id()));
        let holder = LaunchedWorkbench::open(arguments(&directory));
        assert!(holder.workbench().is_ok(), "an empty directory opens");
        assert_eq!(
            holder.opened_data_directory().as_deref(),
            Some(directory.as_path())
        );

        let waiting = LaunchedWorkbench::open(arguments(&directory));
        let refusal = waiting
            .workbench()
            .err()
            .expect("the holder keeps the lock");
        assert!(matches!(
            refusal.store_refusal,
            Some(StoreRefusal::InUse { .. })
        ));
        assert_eq!(waiting.opened_data_directory(), None);
        assert_eq!(
            waiting.start_fresh().expect_err("no earlier store").code,
            "conflict"
        );

        drop(holder);
        waiting.retry_open().expect("the directory is free now");
        assert!(waiting.opened_data_directory().is_some());
        // Open already: a retry changes nothing.
        waiting
            .retry_open()
            .expect("retrying an open workbench is a no-op");

        drop(waiting);
        std::fs::remove_dir_all(&directory).expect("the temporary directory is removed");
    }

    /// Releasing frees the data directory while the workbench is still referenced (the quit flow
    /// exits only afterwards), and releasing a refused launch is a no-op.
    #[test]
    fn release_frees_the_directory_and_a_refused_launch_holds_nothing() {
        let directory =
            std::env::temp_dir().join(format!("peerspec-release-{}", std::process::id()));
        let holder = LaunchedWorkbench::open(arguments(&directory));
        let still_referenced = holder.workbench().expect("an empty directory opens");
        let refused = LaunchedWorkbench::open(arguments(&directory));
        assert!(refused.workbench().is_err(), "the holder keeps the lock");
        refused
            .release()
            .expect("a refused launch has nothing to release");

        assert!(holder.holds_data_directory());
        assert!(
            !refused.holds_data_directory(),
            "a refused launch holds nothing"
        );
        holder.release().expect("an idle workbench closes");
        assert!(!holder.holds_data_directory(), "the release closed it");
        assert!(matches!(
            still_referenced.prepare_shutdown(),
            Err(WorkbenchError::Closed(_))
        ));
        refused
            .retry_open()
            .expect("the released directory opens again");

        drop((holder, still_referenced, refused));
        std::fs::remove_dir_all(&directory).expect("the temporary directory is removed");
    }
}
