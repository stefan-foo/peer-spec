//! Opening a clicked file citation (SPEC-008 T1.26, §7.4) or web link. The core resolves the
//! citation (or checks the link) and decides how it may be opened; the host only acts on that
//! decision through [`ShellAction`], which uses the opener plugin's Rust functions. The plugin
//! itself is not registered, so the interface has none of its commands.

use std::path::PathBuf;

use peer_spec_core::conversations::DiscussionOwner;
use peer_spec_core::references::ReferenceTarget;
use peer_spec_core::renderer_protocol::checked_external_url;
use peer_spec_core::{Lane, WorkbenchError, WorkbenchFailure};
use tauri::State;

use super::{failure, submit, workbench};
use crate::external_launch::ShellAction;
use crate::state::LaunchedWorkbench;

/// Resolves `reference` against the discussion's `owner` (its specification, or a project
/// discussion's repository root) and acts on it: a launcher is
/// revealed in the file manager and a repository text file is opened with the system default
/// application. A specification document is returned unopened, for the interface to show in the
/// reader. Runs only on a user's click; the resolved target is returned in every case.
///
/// On macOS the saved external application is used; IntelliJ receives the verified line and
/// chooses an already-open containing project. Other platforms keep their system association.
/// An outside-repository target is returned unopened unless `confirmed_outside_path` exactly
/// matches its freshly resolved path, as shown in the interface's confirmation dialog.
#[tauri::command(rename_all = "snake_case")]
pub async fn open_reference(
    launched: State<'_, LaunchedWorkbench>,
    owner: DiscussionOwner,
    reference: String,
    confirmed_outside_path: Option<String>,
) -> Result<ReferenceTarget, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let (target, application) = submit(Lane::Interactive, move |cancellation| {
        let target = confirmed_reference_target(
            workbench.resolve_reference(&owner, &reference, &cancellation)?,
            confirmed_outside_path.as_deref(),
        )?;
        let application = if matches!(&target, ReferenceTarget::OpenInEditor { .. }) {
            editor_application(&workbench)?
        } else {
            String::new()
        };
        Ok((target, application))
    })
    .await?;
    perform_target(target, false, application).await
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
    let (target, application) = submit(Lane::Interactive, move |cancellation| {
        let target = workbench.resolve_document_reference(
            &specification_id,
            &relative_path,
            &cancellation,
        )?;
        let application = if !reveal && matches!(&target, ReferenceTarget::OpenInEditor { .. }) {
            editor_application(&workbench)?
        } else {
            String::new()
        };
        Ok((target, application))
    })
    .await?;
    perform_target(target, reveal, application).await
}

/// Opens a followed web or mail link in the system's default application. The core's
/// `checked_external_url` decides what is a link (http, https or mailto, no user information);
/// anything else is refused and nothing is started. Runs only on a user's click or menu choice.
#[tauri::command(rename_all = "snake_case")]
pub async fn open_external_link(url: String) -> Result<(), WorkbenchFailure> {
    let url = checked_external_url(&url)
        .map_err(|reason| {
            failure(WorkbenchError::InvalidInput(format!(
                "This link cannot be opened: {reason}."
            )))
        })?
        .to_owned();
    let action = ShellAction::OpenUrl(url);
    // The shell call can wait on the default browser, so it runs off the async runtime's threads.
    tauri::async_runtime::spawn_blocking(move || {
        action
            .perform()
            .map_err(|error| WorkbenchError::Unavailable(action.failure_message(&error)))
    })
    .await
    .map_err(|error| {
        failure(WorkbenchError::Unavailable(format!(
            "The link could not be opened: {error}"
        )))
    })?
    .map_err(failure)
}

/// Open in browser (SPEC-024 REQ-176): the core checks that `relative_path` is a design of the
/// specification and returns its absolute path; only that path goes to the shell action, which
/// opens the saved file in the default web browser (the `.html` association when none is set,
/// D27). Outside the app the design runs without the design frame's rules. Runs only on a user's
/// menu choice.
#[tauri::command(rename_all = "snake_case")]
pub async fn open_design_in_browser(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let file = submit(Lane::Interactive, move |cancellation| {
        workbench.resolve_design_file(&specification_id, &relative_path, &cancellation)
    })
    .await?;
    let action = ShellAction::OpenInBrowser { file };
    // Starting the browser can wait on the shell helper, so it runs off the async runtime's threads.
    tauri::async_runtime::spawn_blocking(move || {
        action
            .perform()
            .map_err(|error| WorkbenchError::Unavailable(action.failure_message(&error)))
    })
    .await
    .map_err(|error| {
        failure(WorkbenchError::Unavailable(format!(
            "The design could not be opened in the browser: {error}"
        )))
    })?
    .map_err(failure)
}

async fn perform_target(
    target: ReferenceTarget,
    reveal: bool,
    application: String,
) -> Result<ReferenceTarget, WorkbenchFailure> {
    let action = match &target {
        ReferenceTarget::Specification { .. } | ReferenceTarget::OutsideRepository { .. } => {
            return Ok(target);
        }
        ReferenceTarget::OpenInEditor { path, .. } if reveal => {
            ShellAction::Reveal(PathBuf::from(path))
        }
        ReferenceTarget::OpenInEditor { path, .. } => ShellAction::Open(PathBuf::from(path)),
        ReferenceTarget::RevealOnly { path } => ShellAction::Reveal(PathBuf::from(path)),
    };
    #[cfg(target_os = "macos")]
    let line = match &target {
        ReferenceTarget::OpenInEditor { line, .. } => *line,
        _ => 1,
    };
    // The shell calls can wait on the file manager or the file association, so they run off the
    // async runtime's threads.
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(target_os = "macos")]
        let opened = match &action {
            ShellAction::Open(path) => {
                crate::external_launch::open_in_editor(path, line, &application)
            }
            _ => action.perform(),
        };
        #[cfg(not(target_os = "macos"))]
        let opened = {
            let _ = application;
            action.perform()
        };
        opened.map_err(|error| WorkbenchError::Unavailable(action.failure_message(&error)))
    })
    .await
    .map_err(|error| {
        failure(WorkbenchError::Unavailable(format!(
            "The reference could not be opened: {error}"
        )))
    })?
    .map_err(failure)?;
    Ok(target)
}

/// A confirmation authorizes only the outside path the person saw, for this opening attempt.
fn confirmed_reference_target(
    target: ReferenceTarget,
    confirmed_outside_path: Option<&str>,
) -> Result<ReferenceTarget, WorkbenchError> {
    let Some(confirmed_path) = confirmed_outside_path else {
        return Ok(target);
    };
    match target {
        ReferenceTarget::OutsideRepository {
            path,
            line,
            reveal_only,
        } if path == confirmed_path => {
            if reveal_only {
                Ok(ReferenceTarget::RevealOnly { path })
            } else {
                Ok(ReferenceTarget::OpenInEditor { path, line })
            }
        }
        _ => Err(WorkbenchError::Conflict(
            "The reference destination changed. Click the link again to confirm it.".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_reference_requires_confirmation_of_the_same_path() {
        let outside = |reveal_only| ReferenceTarget::OutsideRepository {
            path: "/other/file.rs".into(),
            line: 2,
            reveal_only,
        };
        assert_eq!(
            confirmed_reference_target(outside(false), None).unwrap(),
            outside(false)
        );
        assert_eq!(
            confirmed_reference_target(outside(false), Some("/other/file.rs")).unwrap(),
            ReferenceTarget::OpenInEditor {
                path: "/other/file.rs".into(),
                line: 2
            },
        );
        assert_eq!(
            confirmed_reference_target(outside(true), Some("/other/file.rs")).unwrap(),
            ReferenceTarget::RevealOnly {
                path: "/other/file.rs".into()
            },
        );
        assert!(matches!(
            confirmed_reference_target(outside(false), Some("/other/changed.rs")),
            Err(WorkbenchError::Conflict(_)),
        ));
        assert!(matches!(
            confirmed_reference_target(
                ReferenceTarget::OpenInEditor {
                    path: "/repo/file.rs".into(),
                    line: 2
                },
                Some("/other/file.rs"),
            ),
            Err(WorkbenchError::Conflict(_)),
        ));
    }
}

/// Reads only the platform's supported saved editor; Windows/Linux retain their shell association.
fn editor_application(workbench: &peer_spec_core::Workbench) -> Result<String, WorkbenchError> {
    #[cfg(target_os = "macos")]
    {
        Ok(workbench
            .presentation_preferences()?
            .external_application_path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = workbench;
        Ok(String::new())
    }
}
