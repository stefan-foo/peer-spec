//! Canvas pictures (SPEC-024 D41, REQ-232.3, design §11, §20): a canvas shows a picture of a
//! screen's last render where it runs no live frame. The interface asks which screens have one
//! ([`canvas_pictures`]) and, once a live screen has rendered and lies wholly in view, has the host
//! capture it from the window ([`picture_screen`]) through the same capture as a design request's
//! pictures. The core keeps the pictures in its cache folder; the asset protocol serves them.

use peer_spec_core::{CanvasPicture, CaptureResult, Lane, ScreenPictureKey, WorkbenchError, WorkbenchFailure};
use serde::Serialize;
use tauri::State;

use super::{submit, workbench};
use crate::content::canvas_picture_url;
use crate::design_capture::{DesignCapture, DesignPictureClip};
use crate::state::LaunchedWorkbench;

/// Most screens one [`canvas_pictures`] call names: a canvas holds at most 200 nodes.
const MAXIMUM_SCREENS: usize = 200;

/// A kept canvas picture as the interface shows it: its URL on the asset origin and its pixel size.
#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct ShownCanvasPicture {
    pub url: String,
    pub width: u32,
    pub height: u32,
}

impl From<CanvasPicture> for ShownCanvasPicture {
    fn from(picture: CanvasPicture) -> Self {
        Self {
            url: canvas_picture_url(&picture.name),
            width: picture.width,
            height: picture.height,
        }
    }
}

/// The kept picture of each screen of `screens`, in order, or `null` for one that has none yet.
/// Reads the core's picture folder only.
#[tauri::command(rename_all = "snake_case")]
pub async fn canvas_pictures(
    launched: State<'_, LaunchedWorkbench>,
    screens: Vec<ScreenPictureKey>,
) -> Result<Vec<Option<ShownCanvasPicture>>, WorkbenchFailure> {
    if screens.len() > MAXIMUM_SCREENS {
        return Err(super::failure(WorkbenchError::Limit(format!(
            "A canvas has at most {MAXIMUM_SCREENS} screens."
        ))));
    }
    let workbench = workbench(&launched)?;
    let pictures = submit(Lane::Interactive, move |_| workbench.canvas_pictures(&screens)).await?;
    Ok(pictures
        .into_iter()
        .map(|picture| picture.map(ShownCanvasPicture::from))
        .collect())
}

/// Captures the screen `screen` from the calling window where `clip` says it is drawn (wholly in
/// view, nothing over it) and keeps the picture in the core's cache, replacing an earlier one of the
/// same key. Writes the picture folder only. Errors: `unavailable` when the window could not draw
/// or capture it (the reason is the capture's), and the core's refusals of the key or the image.
#[tauri::command(rename_all = "snake_case")]
pub async fn picture_screen(
    launched: State<'_, LaunchedWorkbench>,
    capture: State<'_, DesignCapture>,
    window: tauri::Window,
    webview: tauri::Webview,
    screen: ScreenPictureKey,
    clip: DesignPictureClip,
) -> Result<ShownCanvasPicture, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let device_scale = window.scale_factor().map_err(|error| {
        super::failure(WorkbenchError::Unavailable(format!(
            "The window's scale could not be read: {error}"
        )))
    })?;
    let capture = capture.inner().clone();
    // The engine answers on the main thread, so the capture waits on a blocking thread.
    let captured = tauri::async_runtime::spawn_blocking(move || {
        capture.capture_design_request(&webview, device_scale, vec![clip])
    })
    .await
    .map_err(|error| {
        super::failure(WorkbenchError::Unavailable(format!(
            "The picture could not be taken: {error}"
        )))
    })?;
    let bytes = match captured.into_iter().next().map(|picture| picture.result) {
        Some(CaptureResult::Captured(bytes)) => bytes,
        Some(CaptureResult::Failed(reason)) => {
            return Err(super::failure(WorkbenchError::Unavailable(format!(
                "No picture of the screen: {reason}"
            ))));
        }
        None => {
            return Err(super::failure(WorkbenchError::Unavailable(
                "No picture of the screen was taken.".into(),
            )));
        }
    };
    let picture = submit(Lane::Interactive, move |_| {
        workbench.store_canvas_picture(&screen, &bytes)
    })
    .await?;
    Ok(picture.into())
}
