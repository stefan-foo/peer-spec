//! Managed application state: the workbench this process opened at launch.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use peer_spec_core::{Workbench, WorkbenchError, WorkbenchFailure};

use crate::{INTERFACE_NAME, launch};

/// The workbench this process opened at launch, or why it could not.
///
/// Opened once before the event loop starts and shared by every window for the life of the
/// process. A refused open is kept rather than ending the process, so the interface can present
/// the typed refusal (in use, Start fresh, newer store, location) once the startup screens exist
/// (T2.7).
pub(crate) struct LaunchedWorkbench {
    /// Shared with the jobs commands submit to core lanes, which must own what they use.
    opened: Result<Arc<Workbench>, WorkbenchFailure>,
    /// The data directory named on the command line, kept for a refused open.
    requested_directory: Option<PathBuf>,
}

impl LaunchedWorkbench {
    /// Opens the data directory named by `arguments` (see [`launch::data_directory_argument`])
    /// for this interface. Opening starts no provider, network service or scan.
    pub(crate) fn open(arguments: impl IntoIterator<Item = OsString>) -> Self {
        let requested = launch::data_directory_argument(arguments);
        let requested_directory = requested
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .map(PathBuf::from);
        let opened = requested
            .and_then(|data_directory| Workbench::open(data_directory.as_deref(), INTERFACE_NAME));
        Self {
            opened: opened
                .map(Arc::new)
                .map_err(|error: WorkbenchError| WorkbenchFailure::from(&error)),
            requested_directory,
        }
    }

    /// The open workbench, or the failure that refused it.
    pub(crate) fn workbench(&self) -> Result<&Arc<Workbench>, WorkbenchFailure> {
        self.opened.as_ref().map_err(Clone::clone)
    }

    /// The data directory this process uses, when known: the directory the core resolved, else
    /// the one named on the command line when the open was refused. `None` when the open was
    /// refused without an explicit directory, because the host never resolves the default itself.
    pub(crate) fn data_directory(&self) -> Option<&Path> {
        match &self.opened {
            Ok(workbench) => Some(workbench.data_directory()),
            Err(_) => self.requested_directory.as_deref(),
        }
    }
}
