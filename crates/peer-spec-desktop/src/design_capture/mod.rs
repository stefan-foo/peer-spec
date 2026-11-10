//! Pictures of a design request (SPEC-024 design §11, REQ-183, ADR-002): when the person sends,
//! the host captures each screen of the request from the composited main window, with the
//! interface's numbered places drawn above the frame, and hands the bytes to the core in process
//! (`Workbench::submit_design_request`), so they never cross the interface's JSON channel.
//!
//! This module owns what does not depend on the engine: the clip the interface names
//! ([`DesignPictureClip`]), the request scale that gives the design's CSS size
//! ([`CapturePlan`]), the size policy ([`capture_screen`]: the longest edge and the 3.75 MiB
//! limit, JPEG when PNG is too large), the matching of DevTools replies to requests
//! ([`PendingReplies`]) and the reasons a picture is missing ([`CaptureFailure`]). The engine
//! transport is in `cef` (Windows and Linux) and `macos` (a snapshot of the app's WebKit view,
//! without access to the desktop). [`look`] renders a screen of a run's working folder in an
//! off-screen capture window for the agent's look tool (SPEC-035 D7) on platforms that support it,
//! and
//! [`page_export`] saves a design or a document as PDF or prints it from a window of its own
//! (SPEC-034 D9). Frames cannot call capture commands.
//!
//! Depends on `peer-spec-core` for the limits and image headers; the core decides what it
//! accepts and checks every picture again.

mod app_view;
#[cfg(any(target_os = "windows", target_os = "linux"))]
mod cef;
mod look;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
pub(crate) mod no_activate;
mod page_export;

pub(crate) use app_view::AppViews;
pub(crate) use look::Looks;
pub(crate) use page_export::{ExportedPage, PageFailure, unavailable as page_export_unavailable};

use std::collections::HashMap;
use std::fmt;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use peer_spec_core::{CaptureResult, CapturedPicture, MAXIMUM_PICTURE_EDGE};
use serde::Deserialize;

/// How long one capture may take before its picture is missing (design §11). The probe measured
/// 90 to 200 ms (evidence `t4.1-capture-probe.md`).
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(5);
/// The JPEG quality used when a PNG exceeds the byte limit (REQ-183.1: "JPEG at high quality").
#[cfg(any(target_os = "windows", target_os = "linux"))]
const JPEG_QUALITY: u8 = 90;
/// The longest reason the core records for a missing picture.
const MAXIMUM_REASON_CHARS: usize = 256;

/// Debug builds only: when set to anything but empty, every capture fails as a refused capture
/// would, so a real-window scenario can show the "No picture of ‹screen›" path (SCN-487).
#[cfg(debug_assertions)]
const SIMULATED_FAILURE_VARIABLE: &str = "PEER_SPEC_DEBUG_DESIGN_CAPTURE_FAILURE";

/// One screen of a request as the interface shows it when the person sends: the design frame's
/// rectangle in the main window, in CSS pixels, with the places' overlay above it, and the scale
/// the frame is drawn at (a fixed size scaled down to the room it has). The rectangle is the part
/// of the frame that is visible.
#[derive(Clone, Debug, Deserialize, specta::Type)]
#[serde(deny_unknown_fields)]
pub(crate) struct DesignPictureClip {
    /// The screen, as the request's places name it (relative to their specification's folder).
    pub screen_path: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// The frame's drawn size divided by the design's CSS size; 1 when it is not scaled.
    pub frame_scale: f64,
    /// The number of the request's point or area this clip is a close-up of (SPEC-034 D8);
    /// `null` for the whole screen.
    pub place: Option<u8>,
}

/// The managed state of design capture: the replies of the DevTools requests in flight and the
/// webviews (by label) whose protocol traffic is already observed. The CEF runtime keeps every
/// observer it is given for the life of the browser, so each webview gets exactly one; a
/// destroyed window's labels are forgotten ([`Self::forget_window`]), so a webview created again
/// under the same label is observed again. Cloning shares both.
#[derive(Clone, Default)]
pub(crate) struct DesignCapture {
    replies: Arc<PendingReplies>,
    observed: Arc<Mutex<std::collections::HashSet<String>>>,
}

impl DesignCapture {
    /// Captures bounded application webview content after an explicit core permission grant.
    /// The caller owns window identity and checks that its geometry stays current.
    pub(crate) fn capture_app_view(
        &self,
        webview: &tauri::Webview,
        device_scale: f64,
        width: f64,
        height: f64,
    ) -> Result<Vec<u8>, CaptureFailure> {
        simulated_failure()?;
        let clip = DesignPictureClip {
            screen_path: "Peer Spec window".into(),
            x: 0.0,
            y: 0.0,
            width,
            height,
            frame_scale: 1.0,
            place: None,
        };
        let plan = CapturePlan::new(&clip, device_scale)?;
        capture_screen(&plan, self.engine(webview)?)
    }

    /// Captures an opted-in viewer identified by the trusted parent. Identity, visible bounds
    /// and occlusion are checked around one frozen surface. No OS or unrelated window capture.
    pub(crate) fn capture_viewer_request(
        &self,
        webview: &tauri::Webview,
        device_scale: f64,
        target: &str,
        relative: &str,
    ) -> CaptureResult {
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        let result = (|| {
            simulated_failure()?;
            if target.len() > 128 || target.is_empty() {
                return Err(CaptureFailure::Unreadable);
            }
            let engine = cef::Engine::observe(webview, &self.replies, &self.observed)?;
            let key = serde_json::to_string(target).map_err(|_| CaptureFailure::Unreadable)?;
            let expression = format!(
                r#"(() => {{
                const f = [...document.querySelectorAll('iframe[data-viewer-capture]')].find(f => f.dataset.viewerCapture === {key});
                if (!f || document.visibilityState !== 'visible') return null;
                const r=f.getBoundingClientRect(), x=Math.max(0,r.left), y=Math.max(0,r.top);
                const width=Math.min(innerWidth,r.right)-x, height=Math.min(innerHeight,r.bottom)-y;
                if (width < 2 || height < 2) return null;
                // Refuse every overlapping parent element, even pointer-events:none overlays.
                // A few hit tests cannot establish that all cropped pixels belong to the frame.
                const overlaps = b => b.right>x && b.left<x+width && b.bottom>y && b.top<y+height;
                for (const e of document.querySelectorAll('*')) {{
                    if (e === f || e.contains(f)) continue;
                    const s=getComputedStyle(e);
                    if (s.display === 'none' || s.visibility !== 'visible' || Number(s.opacity) === 0) continue;
                    if ([...e.getClientRects()].some(overlaps)) return null;
                }}
                for (let e=f.parentElement; e; e=e.parentElement) {{
                    for (const pseudo of ['::before','::after']) {{
                        const s=getComputedStyle(e,pseudo);
                        if (s.content !== 'none' && s.content !== 'normal' && s.display !== 'none' && s.visibility === 'visible' && Number(s.opacity) !== 0) return null;
                    }}
                }}
                for (const [px,py] of [[x+1,y+1],[x+width-1,y+1],[x+1,y+height-1],[x+width-1,y+height-1],[x+width/2,y+height/2]])
                    if (document.elementFromPoint(px,py) !== f) return null;
                return {{x,y,width,height,key:f.dataset.viewerCapture,scale:devicePixelRatio}};
            }})()"#
            );
            let before = engine.evaluate(&expression, false, CAPTURE_TIMEOUT)?;
            if before.is_null() {
                return Err(CaptureFailure::Refused(
                    "The viewer is hidden, covered or no longer current.".into(),
                ));
            }
            let number = |key: &str| before[key].as_f64().ok_or(CaptureFailure::Unreadable);
            let clip = DesignPictureClip {
                screen_path: relative.to_owned(),
                x: number("x")?,
                y: number("y")?,
                width: number("width")?,
                height: number("height")?,
                frame_scale: 1.0,
                place: None,
            };
            let plan = CapturePlan::new(&clip, device_scale)?;
            let surface = engine.surface()?;
            if engine.evaluate(&expression, false, CAPTURE_TIMEOUT)? != before {
                return Err(CaptureFailure::Refused(
                    "The viewer changed during capture.".into(),
                ));
            }
            capture_screen_with_limit(
                &plan,
                |request| surface.screenshot(request),
                peer_spec_core::MAXIMUM_VIEWER_SNAPSHOT_BYTES as u64,
            )
        })();
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        let result: Result<Vec<u8>, CaptureFailure> = {
            let _ = (webview, device_scale, target, relative);
            Err(CaptureFailure::Unsupported)
        };
        match result {
            Ok(bytes) => CaptureResult::Captured(bytes),
            Err(error) => CaptureResult::Failed(error.to_string()),
        }
    }

    /// Forgets the observers of `window`'s webviews (its own label, which a single-webview
    /// window's webview shares, and any webview it still lists), once the window is destroyed.
    pub(crate) fn forget_window(&self, window: &tauri::Window) {
        let mut observed = self
            .observed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        observed.remove(window.label());
        for webview in window.webviews() {
            observed.remove(webview.label());
        }
    }

    /// Captures each of `clips` (in order) from `webview`, whose window draws `device_scale`
    /// device pixels per CSS pixel. Never fails as a whole: a screen that could not be captured
    /// is a [`CaptureResult::Failed`] with its reason, so the request is still sent (REQ-183.4).
    /// Blocks while the engine answers (at most [`CAPTURE_TIMEOUT`] per capture); call it off
    /// the main thread, which delivers the replies.
    pub(crate) fn capture_design_request(
        &self,
        webview: &tauri::Webview,
        device_scale: f64,
        clips: Vec<DesignPictureClip>,
    ) -> Vec<CapturedPicture> {
        let engine = simulated_failure().and_then(|()| self.engine(webview));
        clips
            .into_iter()
            .map(|clip| {
                let result = CapturePlan::new(&clip, device_scale).and_then(|plan| match &engine {
                    Ok(screenshot) => capture_screen(&plan, screenshot),
                    Err(failure) => Err(failure.clone()),
                });
                CapturedPicture {
                    screen_path: clip.screen_path,
                    variant: None,
                    place: clip.place,
                    result: match result {
                        Ok(bytes) => CaptureResult::Captured(bytes),
                        Err(failure) => {
                            crate::log::warning(
                                "desktop.design_capture",
                                format_args!("no picture of a design screen: {failure}"),
                            );
                            CaptureResult::Failed(failure.to_string())
                        }
                    },
                }
            })
            .collect()
    }

    /// Captures one visible design as PNG for an explicit file export, without the attachment
    /// byte limit or JPEG fallback. The shared edge limit still applies and output is bounded
    /// to 32 MiB. Call off the main thread, which delivers the engine's reply.
    pub(crate) fn capture_png(
        &self,
        webview: &tauri::Webview,
        device_scale: f64,
        clip: DesignPictureClip,
    ) -> Result<Vec<u8>, CaptureFailure> {
        simulated_failure()?;
        let plan = CapturePlan::new(&clip, device_scale)?;
        export_png(&plan, self.engine(webview)?)
    }

    /// How to take one screenshot of `webview`, or why it cannot be taken at all.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    fn engine(
        &self,
        webview: &tauri::Webview,
    ) -> Result<impl Fn(&ScreenshotRequest) -> Result<Vec<u8>, CaptureFailure>, CaptureFailure>
    {
        let engine = cef::Engine::observe(webview, &self.replies, &self.observed)?;
        // One frozen surface serves the screen, every close-up and any format/scale retry.
        let surface = std::cell::OnceCell::new();
        Ok(move |request: &ScreenshotRequest| {
            let captured = surface.get_or_init(|| engine.surface());
            match captured {
                Ok(surface) => surface.screenshot(request),
                Err(failure) => Err(failure.clone()),
            }
        })
    }

    /// How to take one screenshot of the app's WebKit view, without screen-recording access.
    #[cfg(target_os = "macos")]
    fn engine(
        &self,
        webview: &tauri::Webview,
    ) -> Result<impl Fn(&ScreenshotRequest) -> Result<Vec<u8>, CaptureFailure>, CaptureFailure>
    {
        let engine = macos::Engine::new(webview);
        Ok(move |request: &ScreenshotRequest| engine.screenshot(request))
    }

    /// How to take one screenshot of `webview`: never, on a platform without capture.
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    fn engine(
        &self,
        _webview: &tauri::Webview,
    ) -> Result<fn(&ScreenshotRequest) -> Result<Vec<u8>, CaptureFailure>, CaptureFailure> {
        let _ = &self.replies;
        Err(CaptureFailure::Unsupported)
    }
}

/// The debug-only failure switch ([`SIMULATED_FAILURE_VARIABLE`]); release builds never fail here.
fn simulated_failure() -> Result<(), CaptureFailure> {
    #[cfg(debug_assertions)]
    if std::env::var_os(SIMULATED_FAILURE_VARIABLE).is_some_and(|value| !value.is_empty()) {
        return Err(CaptureFailure::Simulated);
    }
    Ok(())
}

/// Why a screen has no picture. Its text is the reason the message shows after "No picture of
/// ‹screen›: " and the agent context repeats (REQ-183.4), so it is a short sentence for people.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum CaptureFailure {
    /// The clip is empty, outside the window or not a finite rectangle.
    NotVisible,
    /// The engine did not answer within [`CAPTURE_TIMEOUT`] (a hidden or minimised window).
    TimedOut,
    /// The engine refused the request or could not be reached; the detail is its own message.
    Refused(String),
    /// The engine's answer was not an image.
    Unreadable,
    /// The image is larger than the attachment limit even as JPEG.
    TooLarge { maximum_bytes: u64 },
    /// The image is wider or taller than [`MAXIMUM_PICTURE_EDGE`] pixels.
    TooWide { width: u32, height: u32 },
    /// This capture path is unavailable on the current platform.
    #[cfg_attr(any(target_os = "windows", target_os = "linux"), allow(dead_code))]
    Unsupported,
    /// The debug-only failure switch is on.
    Simulated,
}

impl fmt::Display for CaptureFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotVisible => formatter.write_str("the screen was not visible in the window"),
            Self::TimedOut => formatter.write_str(
                "the window did not draw it within 5 seconds; it may have been hidden or minimised",
            ),
            Self::Refused(detail) => {
                let detail: String = detail.chars().take(MAXIMUM_REASON_CHARS - 40).collect();
                write!(formatter, "the web engine refused the capture ({detail})")
            }
            Self::Unreadable => formatter.write_str("the web engine's picture could not be read"),
            Self::TooLarge { maximum_bytes } => write!(
                formatter,
                "the picture is larger than {:.2} MiB, even as JPEG",
                *maximum_bytes as f64 / (1024.0 * 1024.0)
            ),
            Self::TooWide { width, height } => write!(
                formatter,
                "the picture is {width} × {height} pixels, more than {MAXIMUM_PICTURE_EDGE} on its longest side"
            ),
            Self::Unsupported => {
                formatter.write_str("pictures are not available on this platform yet")
            }
            Self::Simulated => formatter.write_str("the capture failed (simulated)"),
        }
    }
}

/// The image format of one capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImageFormat {
    Png,
    /// At high quality.
    Jpeg,
}

/// The rectangle a capture takes, in CSS pixels of the main window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ClipRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// One `Page.captureScreenshot` request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScreenshotRequest {
    pub clip: ClipRect,
    /// The output scale relative to the window's device scale, so
    /// `1 / (frame scale × device scale)` gives the design's CSS size (T4.1 probe).
    pub scale: f64,
    pub format: ImageFormat,
}

/// What to capture for one screen: its clip, the scale that gives the design's CSS size (reduced
/// so the longest edge stays within [`MAXIMUM_PICTURE_EDGE`]) and the pixel size that scale
/// should give.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CapturePlan {
    pub clip: ClipRect,
    pub scale: f64,
    pub expected: (u32, u32),
}

impl CapturePlan {
    /// Plans `clip` in a window of `device_scale` device pixels per CSS pixel. Errors:
    /// [`CaptureFailure::NotVisible`] for an empty or non-finite clip or scale.
    pub(crate) fn new(clip: &DesignPictureClip, device_scale: f64) -> Result<Self, CaptureFailure> {
        let finite = [
            clip.x,
            clip.y,
            clip.width,
            clip.height,
            clip.frame_scale,
            device_scale,
        ]
        .iter()
        .all(|value| value.is_finite());
        if !finite
            || clip.width < 1.0
            || clip.height < 1.0
            || clip.frame_scale <= 0.0
            || device_scale <= 0.0
        {
            return Err(CaptureFailure::NotVisible);
        }
        // The design's own CSS size of the visible part, then the reduction for the edge limit.
        let width = clip.width / clip.frame_scale;
        let height = clip.height / clip.frame_scale;
        let reduction = (f64::from(MAXIMUM_PICTURE_EDGE) / width.max(height)).min(1.0);
        let expected = (
            ((width * reduction).round() as u32).clamp(1, MAXIMUM_PICTURE_EDGE),
            ((height * reduction).round() as u32).clamp(1, MAXIMUM_PICTURE_EDGE),
        );
        Ok(Self {
            clip: ClipRect {
                x: clip.x,
                y: clip.y,
                width: clip.width,
                height: clip.height,
            },
            scale: reduction / (clip.frame_scale * device_scale),
            expected,
        })
    }
}

/// Captures one screen by `plan` through `take` and applies the size policy (REQ-183.1): a PNG
/// at the planned scale; when its pixel size is not the expected one (the window's device scale
/// was not what the engine draws at, for example under page zoom) one more capture at the
/// corrected scale; a picture over [`MAXIMUM_PICTURE_EDGE`] is refused; over the attachment
/// image limit it is taken again as JPEG, and refused when that is still too large.
pub(crate) fn capture_screen(
    plan: &CapturePlan,
    take: impl FnMut(&ScreenshotRequest) -> Result<Vec<u8>, CaptureFailure>,
) -> Result<Vec<u8>, CaptureFailure> {
    capture_screen_with_limit(plan, take, peer_spec_core::attachments::MAX_IMAGE_BYTES)
}

/// Request-time viewer images have a smaller native-tool budget than ordinary attachments.
fn capture_screen_with_limit(
    plan: &CapturePlan,
    mut take: impl FnMut(&ScreenshotRequest) -> Result<Vec<u8>, CaptureFailure>,
    maximum_bytes: u64,
) -> Result<Vec<u8>, CaptureFailure> {
    let (mut bytes, mut request) = capture_png_screen(plan, &mut take)?;
    if bytes.len() as u64 > maximum_bytes {
        request.format = ImageFormat::Jpeg;
        bytes = take(&request)?;
        pixel_size(&bytes)?;
        if bytes.len() as u64 > maximum_bytes {
            return Err(CaptureFailure::TooLarge { maximum_bytes });
        }
    }
    Ok(bytes)
}

/// File exports remain PNG and may exceed the smaller request-attachment limit.
fn export_png(
    plan: &CapturePlan,
    mut take: impl FnMut(&ScreenshotRequest) -> Result<Vec<u8>, CaptureFailure>,
) -> Result<Vec<u8>, CaptureFailure> {
    let (bytes, _) = capture_png_screen(plan, &mut take)?;
    if bytes.len() > 32 * 1024 * 1024 {
        return Err(CaptureFailure::Refused(
            "the PNG is larger than 32 MiB".into(),
        ));
    }
    Ok(bytes)
}

/// Takes the PNG and corrects its scale once when the engine reports another backing scale.
/// Returns the corrected request so the attachment policy can retry it as JPEG if necessary.
fn capture_png_screen(
    plan: &CapturePlan,
    take: &mut impl FnMut(&ScreenshotRequest) -> Result<Vec<u8>, CaptureFailure>,
) -> Result<(Vec<u8>, ScreenshotRequest), CaptureFailure> {
    let mut request = ScreenshotRequest {
        clip: plan.clip,
        scale: plan.scale,
        format: ImageFormat::Png,
    };
    let mut bytes = take(&request)?;
    let (mut width, mut height) = pixel_size(&bytes)?;
    if !near(width, plan.expected.0) || !near(height, plan.expected.1) {
        request.scale *= f64::from(plan.expected.0) / f64::from(width);
        bytes = take(&request)?;
        (width, height) = pixel_size(&bytes)?;
    }
    if width.max(height) > MAXIMUM_PICTURE_EDGE {
        return Err(CaptureFailure::TooWide { width, height });
    }
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(CaptureFailure::Unreadable);
    }
    Ok((bytes, request))
}

/// Whether a captured side is the planned one, allowing the engine's rounding of one pixel.
fn near(actual: u32, expected: u32) -> bool {
    actual.abs_diff(expected) <= 1
}

/// The pixel size of a captured PNG or JPEG.
fn pixel_size(bytes: &[u8]) -> Result<(u32, u32), CaptureFailure> {
    match peer_spec_core::attachments::image_header(bytes) {
        Some(("image/png" | "image/jpeg", width, height)) => Ok((width, height)),
        _ => Err(CaptureFailure::Unreadable),
    }
}

/// The answer to one DevTools request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DevToolsReply {
    pub success: bool,
    /// The JSON `result` object on success, the JSON error object otherwise.
    pub result: Vec<u8>,
}

/// The DevTools requests this module sent and is waiting for, by message id. The runtime's
/// observer sees every result on the browser, including other callers' requests, so a result is
/// delivered only when its id is one registered here; ids come from the runtime's shared
/// allocator and are never reused.
#[derive(Default)]
pub(crate) struct PendingReplies {
    waiting: Mutex<HashMap<i32, Sender<DevToolsReply>>>,
}

impl PendingReplies {
    /// Registers `id` before its request is sent and returns where its reply arrives.
    pub(crate) fn expect(&self, id: i32) -> Receiver<DevToolsReply> {
        let (sender, receiver) = mpsc::channel();
        self.lock().insert(id, sender);
        receiver
    }

    /// Hands `reply` to the request `id`; `false` when no request of this module waits for it
    /// (another caller's request, or one that timed out and was forgotten).
    pub(crate) fn deliver(&self, id: i32, reply: DevToolsReply) -> bool {
        match self.lock().remove(&id) {
            // A receiver that is gone timed out after registering; the reply has no reader.
            Some(sender) => sender.send(reply).is_ok(),
            None => false,
        }
    }

    /// Stops waiting for `id` (its request timed out or was never sent).
    pub(crate) fn forget(&self, id: i32) {
        self.lock().remove(&id);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<i32, Sender<DevToolsReply>>> {
        // The map holds plain senders; a panic while it was locked cannot leave it inconsistent.
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The refusal of an error reply, with the engine's message.
pub(crate) fn refusal(reply: &DevToolsReply) -> CaptureFailure {
    #[derive(Deserialize)]
    struct ProtocolError {
        message: String,
    }
    let message = serde_json::from_slice::<ProtocolError>(&reply.result)
        .map(|error| error.message)
        .unwrap_or_else(|_| "no reason given".to_owned());
    CaptureFailure::Refused(message)
}

/// Decodes standard padded base64 (RFC 4648 §4), the form DevTools sends binary data in; `None`
/// for anything else. The workspace has no decoder dependency and the core's is not shared.
fn decode_base64(text: &str) -> Option<Vec<u8>> {
    fn value(character: u8) -> Option<u32> {
        Some(u32::from(match character {
            b'A'..=b'Z' => character - b'A',
            b'a'..=b'z' => character - b'a' + 26,
            b'0'..=b'9' => character - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        }))
    }
    let bytes = text.as_bytes();
    if bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    let groups = bytes.len() / 4;
    for (index, group) in bytes.chunks_exact(4).enumerate() {
        let padding = group.iter().rev().take_while(|&&byte| byte == b'=').count();
        if padding > 2 || (padding > 0 && index + 1 != groups) {
            return None;
        }
        let mut word = 0u32;
        for &character in &group[..4 - padding] {
            word = (word << 6) | value(character)?;
        }
        word <<= 6 * padding as u32;
        let decoded = [(word >> 16) as u8, (word >> 8) as u8, word as u8];
        out.extend_from_slice(&decoded[..3 - padding]);
    }
    Some(out)
}

#[cfg(test)]
mod tests;
