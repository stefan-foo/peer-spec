//! Opening a clicked file citation (SPEC-008 T1.26, §7.4). The core resolves the citation and
//! decides how it may be opened; the host only acts on that decision through the opener plugin's
//! Rust functions. The plugin itself is not registered, so the interface has none of its commands.

use std::path::PathBuf;

use peer_spec_core::conversations::DiscussionOwner;
use peer_spec_core::references::ReferenceTarget;
use peer_spec_core::{Lane, WorkbenchError, WorkbenchFailure};
use tauri::State;

use super::{failure, submit, workbench};
use crate::state::LaunchedWorkbench;

/// Resolves `reference` against the discussion's `owner` (its specification, or a project
/// discussion's repository root) and acts on it: a launcher is
/// revealed in the file manager and a repository text file is opened with the system default
/// application. A specification document is returned unopened, for the interface to show in the
/// reader. Runs only on a user's click; the resolved target is returned in every case.
///
/// The default application is opened without the cited line: on Windows the host cannot tell
/// which application that is, so no editor-specific line argument is added.
#[tauri::command(rename_all = "snake_case")]
pub async fn open_reference(
    launched: State<'_, LaunchedWorkbench>,
    owner: DiscussionOwner,
    reference: String,
) -> Result<ReferenceTarget, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let target = submit(Lane::Interactive, move |cancellation| {
        workbench.resolve_reference(&owner, &reference, &cancellation)
    })
    .await?;
    perform_target(target, false).await
}

/// Opens or reveals the shown inventory document, using only the core's checked destination and
/// opening policy. A reveal request can never upgrade a reveal-only result into an open.
#[tauri::command(rename_all = "snake_case")]
pub async fn open_document_externally(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: String,
    reveal: bool,
) -> Result<ReferenceTarget, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let target = submit(Lane::Interactive, move |cancellation| {
        workbench.resolve_document_reference(&specification_id, &relative_path, &cancellation)
    })
    .await?;
    perform_target(target, reveal).await
}

async fn perform_target(
    target: ReferenceTarget,
    reveal: bool,
) -> Result<ReferenceTarget, WorkbenchFailure> {
    let action = match &target {
        ReferenceTarget::Specification { .. } => return Ok(target),
        ReferenceTarget::OpenInEditor { path, .. } if reveal => {
            External::Reveal(PathBuf::from(path))
        }
        ReferenceTarget::OpenInEditor { path, .. } => External::Open(PathBuf::from(path)),
        ReferenceTarget::RevealOnly { path } => External::Reveal(PathBuf::from(path)),
    };
    // The shell calls can wait on the file manager or the file association, so they run off the
    // async runtime's threads.
    tauri::async_runtime::spawn_blocking(move || action.perform())
        .await
        .map_err(|error| {
            failure(WorkbenchError::Unavailable(format!(
                "The reference could not be opened: {error}"
            )))
        })?
        .map_err(failure)?;
    Ok(target)
}

/// What the host does outside the app with a resolved reference.
enum External {
    /// Open with the system default application.
    Open(PathBuf),
    /// Select in the platform file manager without opening.
    Reveal(PathBuf),
}

impl External {
    fn perform(self) -> Result<(), WorkbenchError> {
        match self {
            Self::Open(path) => {
                tauri_plugin_opener::open_path(&path, None::<&str>).map_err(|error| {
                    WorkbenchError::Unavailable(format!(
                        "{} could not be opened: {error}",
                        path.display()
                    ))
                })
            }
            Self::Reveal(path) => tauri_plugin_opener::reveal_item_in_dir(&path).map_err(|error| {
                WorkbenchError::Unavailable(format!(
                    "{} could not be shown in the file manager: {error}",
                    path.display()
                ))
            }),
        }
    }
}
