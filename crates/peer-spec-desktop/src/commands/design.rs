//! Design views (SPEC-024 design §4, §6): the interface registers a view before its design frame
//! loads, ends it when the frame closes, and hands every envelope the frame posts to
//! [`check_design_message`] after checking that it came from that frame's window. Views belong to
//! the calling window; no command takes a window identity from the interface.
//!
//! Design drafts and requests (design §8): the tray's durable draft, the selection dialog's
//! composer, the send with its pictures (`design_capture`, §11) and the places a posted request
//! shows. The core owns every rule.
//!
//! Direct edits (design §25): a design's tokens, and one edit written as the person's own change.
//!
//! Rendered review (REQ-186): the designs a proposal contains and the elements to outline.
//!
//! Canvases (REQ-231): a canvas with its screens resolved to the specification's designs.

use peer_spec_core::agent::{ComposerState, DesignComposerRequest, SubmitReceipt};
use peer_spec_core::conversations::Draft;
use peer_spec_core::design_protocol::DesignMessage;
use peer_spec_core::discussions::{DiscussionAnchor, ElementReattachmentRequest};
use peer_spec_core::{
    CanvasDocument, CustomProperty, DesignDraft, DesignDraftInput, DesignEdit, DesignPlaceTarget,
    DesignResults, DesignReviewViews, DesignSubmitRequest, DesignView, DesignViewAccounting,
    DesignViewRequest, KeptVariation, Lane, MAXIMUM_PICTURES, OwnChangeReceipt, ShownDesignRequest,
    WorkbenchError, WorkbenchFailure,
};
use tauri::State;

use super::{submit, workbench};
use crate::content::DESIGN_SCHEME;
use crate::design_capture::{DesignCapture, DesignPictureClip};
use crate::state::LaunchedWorkbench;

/// Captures the visible design without interface controls, then lets the person save its PNG
/// with the native file dialog. The view must belong to this window. Cancellation writes nothing;
/// image bytes remain in process and never pass through renderer IPC.
#[tauri::command(rename_all = "snake_case")]
pub async fn export_design_picture(
    launched: State<'_, LaunchedWorkbench>,
    capture: State<'_, DesignCapture>,
    window: tauri::WebviewWindow,
    view_id: String,
    clip: DesignPictureClip,
) -> Result<(), WorkbenchFailure> {
    workbench(&launched)?
        .design_view_accounting(window.label(), &view_id)
        .map_err(super::failure)?;
    let name = std::path::Path::new(&clip.screen_path)
        .file_stem()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            super::failure(WorkbenchError::InvalidInput(
                "The design has no file name.".into(),
            ))
        })?;
    let name = format!("{name}.png");
    let scale = window.scale_factor().map_err(|error| {
        super::failure(WorkbenchError::Unavailable(format!(
            "The window’s scale could not be read: {error}"
        )))
    })?;
    let capture = capture.inner().clone();
    let webview = tauri::Webview::clone(window.as_ref());
    let bytes =
        tauri::async_runtime::spawn_blocking(move || capture.capture_png(&webview, scale, clip))
            .await
            .map_err(|error| {
                super::failure(WorkbenchError::Unavailable(format!(
                    "The picture could not be taken: {error}"
                )))
            })?
            .map_err(|error| super::failure(WorkbenchError::Unavailable(error.to_string())))?;
    let chosen = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .set_title("Export design as PNG")
        .set_file_name(&name)
        .add_filter("PNG image", &["png"])
        .save_file()
        .await;
    if let Some(file) = chosen {
        file.write(&bytes).await.map_err(|error| {
            super::failure(WorkbenchError::Unavailable(format!(
                "The PNG could not be saved: {error}"
            )))
        })?;
    }
    Ok(())
}

/// Registers a view of a design for the calling window's frames and returns the URL to load.
/// The core reads the design once to check its revision; nothing is written.
#[tauri::command(rename_all = "snake_case")]
pub async fn register_design_view(
    launched: State<'_, LaunchedWorkbench>,
    window: tauri::Window,
    request: DesignViewRequest,
) -> Result<DesignView, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let window = window.label().to_owned();
    let origin = crate::content::origin_of(DESIGN_SCHEME);
    submit(Lane::Interactive, move |cancellation| {
        workbench.register_design_view(&window, &origin, request, &cancellation)
    })
    .await
}

/// Ends the calling window's view `view_id` when its frame closes; ending it again changes
/// nothing. Async like every design command, so Tauri runs it off the main thread.
#[tauri::command(rename_all = "snake_case")]
pub async fn end_design_view(
    launched: State<'_, LaunchedWorkbench>,
    window: tauri::Window,
    view_id: String,
) -> Result<(), WorkbenchFailure> {
    workbench(&launched)?.end_design_view(window.label(), &view_id);
    Ok(())
}

/// What the calling window's view `view_id` blocked and loaded so far, for the design bar's
/// blocked-requests control (REQ-173.5). Reads the view's in-memory lists only.
#[tauri::command(rename_all = "snake_case")]
pub async fn design_view_accounting(
    launched: State<'_, LaunchedWorkbench>,
    window: tauri::Window,
    view_id: String,
) -> Result<DesignViewAccounting, WorkbenchFailure> {
    workbench(&launched)?
        .design_view_accounting(window.label(), &view_id)
        .map_err(super::failure)
}

/// The core's verdict on an envelope the frame of view `view_id` posted. `tool_active` is the
/// interface's own tool state, never the frame's. Touches no files.
#[tauri::command(rename_all = "snake_case")]
pub async fn check_design_message(
    launched: State<'_, LaunchedWorkbench>,
    window: tauri::Window,
    view_id: String,
    message: serde_json::Value,
    tool_active: bool,
) -> Result<DesignMessage, WorkbenchFailure> {
    workbench(&launched)?
        .check_design_message(window.label(), &view_id, &message, tool_active)
        .map_err(super::failure)
}

/// The design draft of `relative_path`, or `null` when it has none. Opening a design writes
/// nothing (REQ-178.3).
#[tauri::command(rename_all = "snake_case")]
pub async fn open_design_draft(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: String,
) -> Result<Option<DesignDraft>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.open_design_draft(&specification_id, &relative_path)
    })
    .await
}

/// Saves the whole design draft of `relative_path` (`expected_revision` `null` creates it) and
/// returns it with the bumped revision.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_design_draft(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: String,
    expected_revision: Option<i64>,
    draft: DesignDraftInput,
) -> Result<DesignDraft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_design_draft(&specification_id, &relative_path, expected_revision, draft)
    })
    .await
}

/// Relocates the draft's places on one screen to that design's saved revision
/// `new_source_revision`, marking those it cannot find "Not found".
#[tauri::command(rename_all = "snake_case")]
pub async fn relocate_design_draft(
    launched: State<'_, LaunchedWorkbench>,
    draft_id: String,
    expected_revision: i64,
    specification_id: String,
    screen_path: String,
    new_source_revision: String,
) -> Result<DesignDraft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.relocate_design_draft(
            &draft_id,
            expected_revision,
            &specification_id,
            &screen_path,
            &new_source_revision,
        )
    })
    .await
}

/// Discards the design draft with its places (the tray's Clear, after confirmation).
#[tauri::command(rename_all = "snake_case")]
pub async fn clear_design_draft(
    launched: State<'_, LaunchedWorkbench>,
    draft_id: String,
    expected_revision: i64,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.clear_design_draft(&draft_id, expected_revision)
    })
    .await
}

/// Opens the selection dialog's composer on one place of the saved design at
/// `expected_revision`, without durable data until its first nonblank save.
#[tauri::command(rename_all = "snake_case")]
pub async fn start_design_discussion_draft(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    draft_id: String,
    relative_path: String,
    expected_revision: String,
    target: DesignPlaceTarget,
) -> Result<Draft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.start_design_discussion_draft(
            &specification_id,
            &draft_id,
            &relative_path,
            &expected_revision,
            &target,
        )
    })
    .await
}

/// The selection dialog's composer state; `send_without_text` says an empty field may be sent
/// (as Polish).
#[tauri::command(rename_all = "snake_case")]
pub async fn design_composer_state(
    launched: State<'_, LaunchedWorkbench>,
    request: DesignComposerRequest,
) -> Result<ComposerState, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.design_composer_state(request)
    })
    .await
}

/// Sends a design request from the calling window: captures each screen of `clips` from the
/// window (design §11, REQ-183), then posts one discussion, its first message with the pictures
/// and the recipient's action in one transaction. Its `view_ids` name views of this window. A
/// screen that cannot be captured is sent without its picture and with the reason (REQ-183.4).
/// Idempotent by `submission_id` and digest, like `submit_and_act`; a replay drops its pictures.
/// Errors: `limit` for more clips than a request has pictures, and every refusal of the core's
/// `submit_design_request`.
#[tauri::command(rename_all = "snake_case")]
pub async fn send_design_request(
    launched: State<'_, LaunchedWorkbench>,
    capture: State<'_, DesignCapture>,
    window: tauri::Window,
    webview: tauri::Webview,
    request: DesignSubmitRequest,
    clips: Vec<DesignPictureClip>,
) -> Result<SubmitReceipt, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    if clips.len() > MAXIMUM_PICTURES {
        return Err(super::failure(WorkbenchError::Limit(format!(
            "A request has pictures of at most {MAXIMUM_PICTURES} screens."
        ))));
    }
    let device_scale = window.scale_factor().map_err(|error| {
        super::failure(WorkbenchError::Unavailable(format!(
            "The window's scale could not be read: {error}"
        )))
    })?;
    let capture = capture.inner().clone();
    // The engine answers on the main thread, so the capture waits on a blocking thread.
    let pictures = tauri::async_runtime::spawn_blocking(move || {
        capture.capture_design_request(&webview, device_scale, clips)
    })
    .await
    .map_err(|error| {
        super::failure(WorkbenchError::Unavailable(format!(
            "The pictures could not be taken: {error}"
        )))
    })?;
    let window = window.label().to_owned();
    submit(Lane::Mutation, move |_| {
        workbench.submit_design_request(&window, request, pictures)
    })
    .await
}

/// The places of the design request that started `conversation_id`, located in the current
/// designs, or `null` for another discussion. Reads only.
#[tauri::command(rename_all = "snake_case")]
pub async fn design_request_places(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
) -> Result<Option<ShownDesignRequest>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.design_request_places(&conversation_id)
    })
    .await
}

/// Attaches an unattached design discussion to the clicked element `target` of `relative_path` at the
/// displayed `expected_revision` (REQ-182.3), appending evidence without rewriting the original.
/// A repeat of the same `request_id` with the same input returns the same attachment; a stale
/// `expected_anchor_version` conflicts; the core refuses a target that is not an element.
#[tauri::command(rename_all = "snake_case")]
pub async fn reattach_discussion_to_element(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
    request_id: String,
    expected_anchor_version: i64,
    relative_path: String,
    expected_revision: String,
    target: DesignPlaceTarget,
) -> Result<DiscussionAnchor, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.reattach_discussion_to_element(
            &conversation_id,
            &request_id,
            ElementReattachmentRequest {
                expected_anchor_version,
                relative_path: &relative_path,
                expected_revision: &expected_revision,
                target,
            },
        )
    })
    .await
}

/// Applies a direct edit to the design `relative_path` at `expected_revision` and writes it at
/// once as the person's own change (SPEC-024 REQ-180, D44). The core refuses a stale revision, a
/// stand-in, Text on an element holding markup, a token declared outside the specification and a
/// guest, with nothing written; a Token edit may write a stylesheet instead of the design.
#[tauri::command(rename_all = "snake_case")]
pub async fn apply_design_edit(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: String,
    expected_revision: String,
    edit: DesignEdit,
) -> Result<OwnChangeReceipt, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.apply_design_edit(&specification_id, &relative_path, &expected_revision, &edit)
    })
    .await
}

/// The tokens of the design `relative_path` at `expected_revision` for Tweaks and the properties
/// panel (REQ-180.2, REQ-180.5), with where each is declared. Reads files only.
#[tauri::command(rename_all = "snake_case")]
pub async fn design_custom_properties(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: String,
    expected_revision: String,
) -> Result<Vec<CustomProperty>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.design_custom_properties(&specification_id, &relative_path, &expected_revision)
    })
    .await
}

/// The canvas `relative_path` with its nodes, steps and start, each screen resolved to a design
/// of the specification and its revision; a canvas that does not parse comes with its problem and
/// position (REQ-231.4). Reads the canvas and its screens only.
#[tauri::command(rename_all = "snake_case")]
pub async fn open_canvas(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: String,
) -> Result<CanvasDocument, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |cancellation| {
        workbench.open_canvas(&specification_id, &relative_path, &cancellation)
    })
    .await
}

/// The agent results of design `relative_path` (SPEC-024 design §18): pending results newest
/// first, the edits applied automatically and still on disk, and the requests on this screen
/// whose agent is cooking. Reads the store, retained objects and the proposals' files.
#[tauri::command(rename_all = "snake_case")]
pub async fn design_results(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: String,
) -> Result<DesignResults, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |cancellation| {
        workbench.design_results(&specification_id, &relative_path, &cancellation)
    })
    .await
}

/// Try again on a shown result (REQ-229.7): rejects the current proposal of design request
/// `message_id` and starts one more turn of the same agent context on that request; posts no
/// message. Refused while the agent is still cooking or a look-again check is pending.
#[tauri::command(rename_all = "snake_case")]
pub async fn retry_design_request(
    launched: State<'_, LaunchedWorkbench>,
    message_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.retry_design_request(&message_id)
    })
    .await
}

/// Keep this on a variation result (REQ-230.4, D36): rewrites the agent's copy to alternative
/// `variant` (1–3), re-derives the proposal and accepts it, or leaves it for the change card when
/// it also changes other files or a file changed since. Starts no agent turn. Refused while the
/// agent is still cooking or a look-again check is pending.
#[tauri::command(rename_all = "snake_case")]
pub async fn keep_design_variation(
    launched: State<'_, LaunchedWorkbench>,
    proposal_id: String,
    group_digest: String,
    variant: u8,
) -> Result<KeptVariation, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.keep_design_variation(&proposal_id, &group_digest, variant)
    })
    .await
}

/// The designs a proposal contains with the elements to outline on each side, for the change
/// card's Rendered display (REQ-186). Each side is then shown by registering a view with a
/// `ProposalBefore` or `ProposalAfter` source. Reads the proposal's record and retained objects.
#[tauri::command(rename_all = "snake_case")]
pub async fn design_review_views(
    launched: State<'_, LaunchedWorkbench>,
    proposal_id: String,
) -> Result<DesignReviewViews, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |cancellation| {
        workbench.design_review_views(&proposal_id, &cancellation)
    })
    .await
}
