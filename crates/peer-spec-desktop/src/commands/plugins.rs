//! Extensions (SPEC-022, SPEC-031): the package dialog, and installing, listing, turning on or
//! off and uninstalling extensions in the core, and forwarding a viewer's requests to its
//! program, for a document or for one side of a change on the review page (SPEC-035 T14), and
//! its edits, which the core writes as the person's own changes. The
//! viewer files themselves are served by [`crate::content`]'s extension protocol, not through a
//! command.

use peer_spec_core::conversations::Draft;
use peer_spec_core::{
    DocumentSnapshot, InstalledPlugin, Lane, OwnChangeReceipt, PluginImportRequest, PluginImporter,
    PluginPackagePreview, ReviewSide, ReviewViewers, SpecificationRow, ViewerAsk, ViewerAskReceipt,
    ViewerAskRequest, ViewerDraftRequest, ViewerEditReceipt, ViewerPrivateState,
    ViewerPrivateTarget, WorkbenchError, WorkbenchFailure,
};
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{Runtime, State, WebviewWindow};

use super::folders::chosen_file_path;
use super::{failure, split_frame, submit, workbench};
use crate::external_launch::ShellAction;
use crate::state::LaunchedWorkbench;

/// Reveals a core-authorized raster artifact resolved by the installed viewer's program.
#[tauri::command(rename_all = "snake_case")]
pub async fn reveal_viewer_artifact(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    plugin_id: String,
    path: String,
    revision: String,
    artifact_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let artifact = submit(Lane::External, move |cancellation| {
        workbench.resolve_viewer_artifact(
            &specification_id,
            &plugin_id,
            &path,
            &revision,
            &artifact_id,
            &cancellation,
        )
    })
    .await?;
    tauri::async_runtime::spawn_blocking(move || {
        ShellAction::Reveal(artifact).perform().map_err(|error| {
            failure(peer_spec_core::WorkbenchError::Unavailable(format!(
                "The artifact could not be shown in the file manager: {error}"
            )))
        })
    })
    .await
    .map_err(|error| {
        failure(peer_spec_core::WorkbenchError::Unavailable(
            error.to_string(),
        ))
    })?
}

/// Shows the native file dialog, attached to the calling window, for an extension package
/// (`.zip`), and returns the chosen file's absolute path, or `None` when the user cancelled.
/// `title` names the dialog. Reads nothing in the file: `inspect_plugin_package` checks it.
#[tauri::command(rename_all = "snake_case")]
pub async fn choose_plugin_package<R: Runtime>(
    window: WebviewWindow<R>,
    title: Option<String>,
) -> Result<Option<String>, WorkbenchFailure> {
    rfd::AsyncFileDialog::new()
        .set_title(title.as_deref().unwrap_or("Choose an extension"))
        .set_parent(&window)
        .add_filter("PeerSpec extension", &["zip"])
        .pick_file()
        .await
        .map(|file| chosen_file_path(&file))
        .transpose()
        .map_err(failure)
}

/// What the package at `path` would install, read and checked without installing anything.
#[tauri::command(rename_all = "snake_case")]
pub async fn inspect_plugin_package(
    launched: State<'_, LaunchedWorkbench>,
    path: String,
) -> Result<PluginPackagePreview, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.inspect_plugin_package(&path)
    })
    .await
}

/// Installs the package at `path` when its checksum is still `checksum`, the value the preview
/// showed; replaces an installed version of the same extension.
#[tauri::command(rename_all = "snake_case")]
pub async fn install_plugin(
    launched: State<'_, LaunchedWorkbench>,
    path: String,
    checksum: String,
) -> Result<InstalledPlugin, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.install_plugin(&path, &checksum)
    })
    .await
}

/// The installed extensions, each with whether it is on and why it is not used, if it is not.
#[tauri::command(rename_all = "snake_case")]
pub async fn list_plugins(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<Vec<InstalledPlugin>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.plugins()).await
}

/// Turns extension `plugin_id` on or off and returns its new state.
#[tauri::command(rename_all = "snake_case")]
pub async fn set_plugin_enabled(
    launched: State<'_, LaunchedWorkbench>,
    plugin_id: String,
    enabled: bool,
) -> Result<InstalledPlugin, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.set_plugin_enabled(&plugin_id, enabled)
    })
    .await
}

/// Asks the program of extension `plugin_id` to answer `method` with `params` for its viewer of
/// document `path` (in specification `specification_id`) at `revision`, on the external lane.
/// The core reads the document, checks the revision and the viewer, and runs the program once.
#[tauri::command(rename_all = "snake_case")]
pub async fn plugin_request(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    plugin_id: String,
    path: String,
    revision: String,
    method: String,
    params: serde_json::Value,
) -> Result<serde_json::Value, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |cancellation| {
        workbench.plugin_request(
            &specification_id,
            &plugin_id,
            &path,
            &revision,
            &method,
            &params,
            &cancellation,
        )
    })
    .await
}

/// Changes document `path` (in specification `specification_id`) at `revision` as the person's
/// own change computed by the program of extension `plugin_id` (`method` with `params`), on the
/// external lane. The core checks the viewer, the revision and the own-change rules, runs the
/// program once and writes its answer when it changed the document.
#[tauri::command(rename_all = "snake_case")]
pub async fn edit_from_viewer(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    plugin_id: String,
    path: String,
    revision: String,
    method: String,
    params: serde_json::Value,
) -> Result<ViewerEditReceipt, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |cancellation| {
        workbench.edit_from_viewer(
            &specification_id,
            &plugin_id,
            &path,
            &revision,
            &method,
            &params,
            &cancellation,
        )
    })
    .await
}

/// Undoes the person's own change `change` of document `path` from the viewer that shows it;
/// refused for a change of another document.
#[tauri::command(rename_all = "snake_case")]
pub async fn undo_edit_from_viewer(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    path: String,
    change: i64,
) -> Result<OwnChangeReceipt, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.undo_edit_from_viewer(&specification_id, &path, change)
    })
    .await
}

/// Sends a viewer's request about a passage to your own agent in the background: the next
/// message of the viewer's ongoing discussion of the document, or a new discussion applied
/// directly. Idempotent by `submission_id`; refused when the document changed or another
/// extension draws it, and with every refusal of `submit_and_act`.
#[tauri::command(rename_all = "snake_case")]
pub async fn ask_from_viewer(
    launched: State<'_, LaunchedWorkbench>,
    capture: State<'_, crate::design_capture::DesignCapture>,
    window: tauri::Window,
    webview: tauri::Webview,
    request: ViewerAskRequest,
    snapshot_target: Option<String>,
) -> Result<ViewerAskReceipt, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let snapshot = if let Some(target) = snapshot_target {
        let reader = workbench.clone();
        let specification_id = request.specification_id.clone();
        let relative_path = request.relative_path.clone();
        let document = submit(Lane::Interactive, move |_| {
            reader.read_document(&specification_id, &relative_path)
        })
        .await?;
        if !document
            .viewer
            .as_ref()
            .is_some_and(|v| v.plugin_id == request.plugin_id && v.request_snapshots)
            || document.revision != request.expected_revision
        {
            return Err(failure(peer_spec_core::WorkbenchError::Conflict(
                "The viewer or its source changed before capture.".into(),
            )));
        }
        let scale = window
            .scale_factor()
            .map_err(|e| failure(peer_spec_core::WorkbenchError::Unavailable(e.to_string())))?;
        let capture = capture.inner().clone();
        let relative = request.relative_path.clone();
        Some(
            tauri::async_runtime::spawn_blocking(move || {
                capture.capture_viewer_request(&webview, scale, &target, &relative)
            })
            .await
            .map_err(|e| failure(peer_spec_core::WorkbenchError::Unavailable(e.to_string())))?,
        )
    } else {
        None
    };
    submit(Lane::Mutation, move |cancellation| {
        workbench.ask_from_viewer_with_snapshot(request, snapshot, &cancellation)
    })
    .await
}

/// Opens an unsent own-agent draft with the viewer's checked selection and private context.
/// The core retains all draft evidence atomically and starts no provider.
#[tauri::command(rename_all = "snake_case")]
pub async fn start_viewer_draft(
    launched: State<'_, LaunchedWorkbench>,
    request: ViewerDraftRequest,
) -> Result<Draft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.start_viewer_draft(request)
    })
    .await
}

/// The open discussions the viewer of `plugin_id` started on `relative_path`, newest first, with
/// their agent's turns and newest change. Reads only.
#[tauri::command(rename_all = "snake_case")]
pub async fn viewer_asks(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: String,
    plugin_id: String,
) -> Result<Vec<ViewerAsk>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.viewer_asks(&specification_id, &relative_path, &plugin_id)
    })
    .await
}

/// The files of proposal `proposal_id` that an extension's viewer can draw on the review page, each
/// with its entry kind and viewer. Reads the proposal's record; no object.
#[tauri::command(rename_all = "snake_case")]
pub async fn review_viewers(
    launched: State<'_, LaunchedWorkbench>,
    proposal_id: String,
) -> Result<ReviewViewers, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.review_viewers(&proposal_id)
    })
    .await
}

/// Asks the program of extension `plugin_id` to answer `method` with `params` for its viewer of
/// the `side` of `path` in proposal `proposal_id`, on the external lane. The core reads the
/// side's retained text and answers only the methods the extension names for previews; the
/// viewer cannot save or change anything through it.
#[tauri::command(rename_all = "snake_case")]
pub async fn plugin_review_request(
    launched: State<'_, LaunchedWorkbench>,
    proposal_id: String,
    plugin_id: String,
    path: String,
    side: ReviewSide,
    method: String,
    params: serde_json::Value,
) -> Result<serde_json::Value, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |cancellation| {
        workbench.plugin_review_request(
            &proposal_id,
            &plugin_id,
            &path,
            side,
            &method,
            &params,
            &cancellation,
        )
    })
    .await
}

/// Lists the active menu contributions. This does not start a viewer or run any imports.
#[tauri::command(rename_all = "snake_case")]
pub async fn plugin_importers(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<Vec<PluginImporter>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.plugin_importers()).await
}

/// Rechecks the selected importer and target when the project dialog's page is ready.
#[tauri::command(rename_all = "snake_case")]
pub async fn plugin_import_source(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
    importer: PluginImporter,
    specification_id: Option<String>,
) -> Result<Option<DocumentSnapshot>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.plugin_import_source(&project_id, &importer, specification_id.as_deref())
    })
    .await
}

/// Only the project dialog submits a reviewed result. Import frames have no IPC permissions.
#[tauri::command(rename_all = "snake_case")]
pub async fn import_plugin_document(
    launched: State<'_, LaunchedWorkbench>,
    request: PluginImportRequest,
) -> Result<SpecificationRow, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.import_plugin_document(&request)
    })
    .await
}

/// Returns the local state of the live viewer, never part of the shared specification.
#[tauri::command(rename_all = "snake_case")]
pub async fn plugin_private_state(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    path: String,
    revision: String,
    plugin_id: String,
    checksum: String,
    private_installation: Option<String>,
) -> Result<ViewerPrivateState, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.plugin_private_state(ViewerPrivateTarget {
            specification_id: &specification_id,
            relative_path: &path,
            revision: &revision,
            plugin_id: &plugin_id,
            checksum: &checksum,
            private_installation: private_installation.as_deref(),
        })
    })
    .await
}

/// Saves or clears a viewer's local state only at its current document and data versions.
#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::too_many_arguments)] // The command arguments mirror the host-supplied document identity.
pub async fn save_plugin_private_state(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    path: String,
    revision: String,
    plugin_id: String,
    checksum: String,
    private_installation: Option<String>,
    expected: Option<String>,
    value: Option<String>,
) -> Result<ViewerPrivateState, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_plugin_private_state(
            ViewerPrivateTarget {
                specification_id: &specification_id,
                relative_path: &path,
                revision: &revision,
                plugin_id: &plugin_id,
                checksum: &checksum,
                private_installation: private_installation.as_deref(),
            },
            expected.as_deref(),
            value,
        )
    })
    .await
}

/// A verified local copy of a referenced original, or an empty buffer when unattached.
#[tauri::command(rename_all = "snake_case")]
pub async fn read_plugin_resource(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    path: String,
    revision: String,
    plugin_id: String,
    checksum: String,
    private_installation: Option<String>,
    digest: String,
) -> Result<Response, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let bytes = submit(Lane::Interactive, move |_| {
        workbench.read_plugin_resource(
            ViewerPrivateTarget {
                specification_id: &specification_id,
                relative_path: &path,
                revision: &revision,
                plugin_id: &plugin_id,
                checksum: &checksum,
                private_installation: private_installation.as_deref(),
            },
            &digest,
        )
    })
    .await?;
    Ok(Response::new(bytes))
}

/// The host reader supplies the displayed document and package identity. No local path,
/// original name or MIME type is accepted from the extension.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ResourceUpload {
    specification_id: String,
    path: String,
    revision: String,
    plugin_id: String,
    checksum: String,
    private_installation: Option<String>,
    digest: String,
}

/// Verifies and keeps a single device-only original from a binary upload frame.
#[tauri::command]
pub async fn save_plugin_resource(
    launched: State<'_, LaunchedWorkbench>,
    request: Request<'_>,
) -> Result<(), WorkbenchFailure> {
    let InvokeBody::Raw(body) = request.body() else {
        return Err(failure(WorkbenchError::InvalidInput(
            "An original file is uploaded as raw bytes.".into(),
        )));
    };
    let (header, bytes): (ResourceUpload, _) = split_frame(body).map_err(failure)?;
    ViewerPrivateTarget::check_resource_size(bytes.len()).map_err(failure)?;
    let workbench = workbench(&launched)?;
    let bytes = bytes.to_vec();
    submit(Lane::Mutation, move |_| {
        workbench.save_plugin_resource(
            ViewerPrivateTarget {
                specification_id: &header.specification_id,
                relative_path: &header.path,
                revision: &header.revision,
                plugin_id: &header.plugin_id,
                checksum: &header.checksum,
                private_installation: header.private_installation.as_deref(),
            },
            &header.digest,
            &bytes,
        )
    })
    .await
}

/// The preferences the viewer of extension `plugin_id` saved, as JSON object text, or `None`.
#[tauri::command(rename_all = "snake_case")]
pub async fn plugin_preferences(
    launched: State<'_, LaunchedWorkbench>,
    plugin_id: String,
) -> Result<Option<String>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.plugin_preferences(&plugin_id)
    })
    .await
}

/// Saves `preferences` (JSON object text, at most 16 KiB) for the viewer of extension
/// `plugin_id`, replacing what it saved before.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_plugin_preferences(
    launched: State<'_, LaunchedWorkbench>,
    plugin_id: String,
    preferences: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_plugin_preferences(&plugin_id, preferences)
    })
    .await
}

/// Removes extension `plugin_id`, its files and its saved preferences.
#[tauri::command(rename_all = "snake_case")]
pub async fn uninstall_plugin(
    launched: State<'_, LaunchedWorkbench>,
    plugin_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.uninstall_plugin(&plugin_id)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_uploads_require_the_displayed_identity_and_never_accept_an_extra_path() {
        let mut header = serde_json::json!({
            "specification_id":"s1", "path":"Board.cards.json", "revision":"r1",
            "plugin_id":"cards", "checksum":"build", "digest":"content"
        });
        let frame = |value: &serde_json::Value| {
            let json = serde_json::to_vec(value).unwrap();
            let mut body = u32::try_from(json.len()).unwrap().to_be_bytes().to_vec();
            body.extend_from_slice(&json);
            body.extend_from_slice(&[0, 255, 7]);
            body
        };
        let body = frame(&header);
        let (original, data) = split_frame::<ResourceUpload>(&body).unwrap();
        assert_eq!(original.path, "Board.cards.json");
        assert_eq!(original.checksum, "build");
        assert_eq!(data, [0, 255, 7]);
        header["local_path"] = "outside".into();
        assert!(split_frame::<ResourceUpload>(&frame(&header)).is_err());
        let fields = header.as_object_mut().unwrap();
        fields.remove("local_path");
        fields.remove("checksum");
        assert!(split_frame::<ResourceUpload>(&frame(&header)).is_err());
    }
}
