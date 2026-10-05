//! Managed application state: the workbench this process opened at launch.

use peer_spec_core::{Workbench, WorkbenchError, WorkbenchFailure};

use crate::{INTERFACE_NAME, launch};

/// The workbench this process opened at launch, or why it could not.
///
/// Opened once before the event loop starts and shared by every window for the life of the
/// process. A refused open is kept rather than ending the process, so the interface can present
/// the typed refusal (in use, Start fresh, newer store, location) once the startup screens exist
/// (T2.7).
pub(crate) struct LaunchedWorkbench(Result<Workbench, WorkbenchFailure>);

impl LaunchedWorkbench {
    /// Opens the data directory named by `arguments` (see [`launch::data_directory_argument`])
    /// for this interface. Opening starts no provider, network service or scan.
    pub(crate) fn open(arguments: impl IntoIterator<Item = String>) -> Self {
        let opened = launch::data_directory_argument(arguments)
            .and_then(|data_directory| Workbench::open(data_directory.as_deref(), INTERFACE_NAME));
        Self(opened.map_err(|error: WorkbenchError| WorkbenchFailure::from(&error)))
    }

    /// The open workbench, or the failure that refused it.
    pub(crate) fn workbench(&self) -> Result<&Workbench, WorkbenchFailure> {
        self.0.as_ref().map_err(Clone::clone)
    }
}
