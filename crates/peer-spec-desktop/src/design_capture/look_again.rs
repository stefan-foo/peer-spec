//! The capture window that renders a screen of a run's working copy (the agent's copy) for the
//! agent's look tool (SPEC-035 D6, D7; the window of SPEC-024 design §10, §11, ADR-002). The
//! flow that uses it (follow the core's notices of a pending look, render each screen, answer the
//! look) is still to be wired (SPEC-035 T6); the earlier look-again pass that drove it is removed.
//!
//! - **Rendering.** Each screen is an `AgentCopy` view registered for the capture window
//!   ([`crate::app_windows::DESIGN_CAPTURE`]), shown in the packaged capture page
//!   (`desktop/public/design-capture.html`) in a sandboxed frame like the design frame, at the
//!   asked size through `Emulation.setDeviceMetricsOverride` with a device scale of 1, so the
//!   picture has the design's CSS size. The probe's `ready` with loaded fonts goes through the
//!   core's `check_design_message`, as a design frame's does; a project not marked trusted runs no
//!   probe, and its frame's `load` counts instead.
//! - **The window.** Opened when a look needs it and closed when none is left: shown inactive
//!   (Chromium focuses its new browser view anyway: on Windows the window is made unactivatable
//!   before it is shown, `no_activate`; on Linux the window whose page had the focus gets it
//!   back), undecorated, without a taskbar entry and beyond every monitor, because Chromium stops
//!   painting a hidden or minimised window but keeps painting one that is merely off-screen
//!   (evidence `t4.1-capture-probe.md`). The window has no capability, so its pages can call no
//!   command.
//! - **Bounds.** Each DevTools call waits a bounded time and each screen's load and fonts at most
//!   [`READY_TIMEOUT`], within the caller's deadline. A screen that cannot be rendered or captured
//!   is answered as [`CaptureResult::Failed`] with its reason.
//!
//! Depends on the core's design views (an `AgentCopy` view, which the core shows only while a
//! look of the run is pending), on [`super`] for the capture and size policy and on `app_windows`
//! for the window.

use std::time::{Duration, Instant};

use peer_spec_core::{CaptureResult, Workbench, WorkbenchError};
use tauri::AppHandle;
#[cfg(any(target_os = "windows", target_os = "linux"))]
use tauri::Manager;

#[cfg(any(target_os = "windows", target_os = "linux"))]
use super::DesignCapture;

/// The longest one screen may take to load with its fonts (design §10).
#[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
const READY_TIMEOUT: Duration = Duration::from_secs(15);
/// What a screen still needs after its load: the capture itself (5 s at most) and the size check.
#[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
const CAPTURE_RESERVE: Duration = Duration::from_secs(6);

/// A refusal's message as a reason shown with a missing picture (at most 256 characters, not
/// blank).
fn reason_of(error: &WorkbenchError) -> String {
    let message = peer_spec_core::WorkbenchFailure::from(error).message;
    let reason: String = message.trim().chars().take(256).collect();
    if reason.is_empty() {
        "the design was refused".to_owned()
    } else {
        reason
    }
}

/// How long reading one window's focus may take.
#[cfg(target_os = "linux")]
const FOCUS_READ_TIMEOUT: Duration = Duration::from_secs(1);

/// Whether the page of `window` has the focus. The runtime's window focus cannot tell under CEF
/// (the browser view, not the window, holds the input focus), so the page answers itself; a page
/// that cannot be asked counts as not focused.
#[cfg(target_os = "linux")]
fn page_focused(capture: &DesignCapture, window: &tauri::WebviewWindow) -> bool {
    let answer = super::cef::Engine::observe(window.as_ref(), &capture.replies, &capture.observed)
        .and_then(|engine| {
            engine.call(
                "Runtime.evaluate",
                serde_json::json!({"expression": "document.hasFocus()", "returnByValue": true}),
                FOCUS_READ_TIMEOUT,
            )
        });
    match answer {
        Ok(result) => result["result"]["value"] == serde_json::Value::Bool(true),
        Err(failure) => {
            crate::log::warning(
                "desktop.capture_window",
                format_args!("the focus of window {} could not be read: {failure}", window.label()),
            );
            false
        }
    }
}

/// The application window whose page has the focus now, if one has.
#[cfg(target_os = "linux")]
fn focused_window(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    let capture = app.state::<DesignCapture>();
    app.webview_windows()
        .into_values()
        .filter(|window| window.label() != crate::app_windows::DESIGN_CAPTURE)
        .find(|window| page_focused(&capture, window))
}

/// Gives `focused` the focus again when it lost it: to its window and to its page, because
/// activating the window alone leaves the input focus where Chromium put it. A window minimised
/// meanwhile stays minimised (focusing it would restore it); one whose state cannot be read is
/// left alone.
#[cfg(target_os = "linux")]
fn give_focus_back(app: &AppHandle, focused: &tauri::WebviewWindow) {
    if !matches!(focused.is_minimized(), Ok(false))
        || page_focused(&app.state::<DesignCapture>(), focused)
    {
        return;
    }
    let restored = focused
        .set_focus()
        .and_then(|()| tauri::Webview::set_focus(focused.as_ref()));
    if let Err(error) = restored {
        crate::log::warning(
            "desktop.capture_window",
            format_args!("the focus could not be given back after the capture window opened: {error}"),
        );
    }
}

/// The open capture window and how to drive its page; closed by [`Self::close`].
// TODO(SPEC-035 T6): used by the look tool's render flow once it is wired.
#[allow(dead_code)]
pub(crate) struct CaptureWindow {
    window: tauri::WebviewWindow,
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    engine: super::cef::Engine,
}

// TODO(SPEC-035 T6): used by the look tool's render flow once it is wired.
#[allow(dead_code)]
impl CaptureWindow {
    /// Opens the capture window and waits until its page can show a design. Errors: why no window
    /// could render it, for people.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    pub(crate) fn open(app: &AppHandle) -> Result<Self, String> {
        let unavailable = |detail: &dyn std::fmt::Display| {
            format!("the window that renders it could not be opened ({detail})")
        };
        #[cfg(target_os = "linux")]
        let focused = focused_window(app);
        let window =
            crate::app_windows::open_design_capture(app).map_err(|error| unavailable(&error))?;
        let capture = app.state::<DesignCapture>();
        let opened = super::cef::Engine::observe(
            window.as_ref(),
            &capture.replies,
            &capture.observed,
        )
        .and_then(|engine| {
            let page = Self {
                window: window.clone(),
                engine,
            };
            page.wait_for_page().map(|()| page)
        });
        // Linux: Chromium focuses a new browser view, which activates its window although the
        // window was shown inactive; the window the person was in gets the focus back once the
        // page exists.
        #[cfg(target_os = "linux")]
        if let Some(focused) = focused {
            give_focus_back(app, &focused);
        }
        opened.map_err(|failure| {
            // A window whose page never became ready is not kept for the next look.
            let _ = window.destroy();
            unavailable(&failure)
        })
    }

    /// No capture on this platform yet (macOS, REQ-190): every look gets the reason.
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    pub(crate) fn open(_app: &AppHandle) -> Result<Self, String> {
        Err(super::CaptureFailure::Unsupported.to_string())
    }

    /// Waits up to 5 s for the capture page's script. A new window has no page to evaluate in
    /// until its first document commits, so a refusal is asked again until the deadline, after
    /// which the last refusal is the reason.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    fn wait_for_page(&self) -> Result<(), super::CaptureFailure> {
        let deadline = Instant::now() + super::CAPTURE_TIMEOUT;
        loop {
            let refusal = match self.engine.evaluate(
                "document.readyState === 'complete' && typeof window.peerSpecDesignCapture === 'object'",
                false,
                super::CAPTURE_TIMEOUT,
            ) {
                Ok(serde_json::Value::Bool(true)) => return Ok(()),
                Ok(_) => None,
                Err(refused @ super::CaptureFailure::Refused(_)) => Some(refused),
                Err(failure) => return Err(failure),
            };
            if Instant::now() >= deadline {
                return Err(refusal.unwrap_or(super::CaptureFailure::TimedOut));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The picture of the screen `screen_path` (relative to the folder of `specification_id`) of
    /// the agent's copy of run `run_id` at `width` × `height`, or why there is none; `deadline`
    /// bounds its load and capture.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn picture(
        &self,
        workbench: &Workbench,
        specification_id: &str,
        run_id: &str,
        screen_path: &str,
        width: u32,
        height: u32,
        deadline: Instant,
    ) -> CaptureResult {
        let label = crate::app_windows::DESIGN_CAPTURE;
        let view = workbench.register_design_view(
            label,
            &crate::content::origin_of(crate::content::DESIGN_SCHEME),
            peer_spec_core::DesignViewRequest {
                specification_id: specification_id.to_owned(),
                relative_path: screen_path.to_owned(),
                source: peer_spec_core::DesignViewSource::AgentCopy {
                    run_id: run_id.to_owned(),
                    variant: None,
                },
                replaces: None,
            },
            &peer_spec_core::Cancellation::new(),
        );
        let view = match view {
            Ok(view) => view,
            Err(error) => {
                return CaptureResult::Failed(format!(
                    "the design could not be shown ({})",
                    reason_of(&error)
                ));
            }
        };
        let result = self.render(workbench, (width, height), &view, deadline);
        workbench.end_design_view(label, &view.view_id);
        match result {
            Ok(bytes) => CaptureResult::Captured(bytes),
            Err(failure) => CaptureResult::Failed(failure.to_string()),
        }
    }

    /// Shows `view` at `width` × `height`, waits for its load and fonts and captures it.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    fn render(
        &self,
        workbench: &Workbench,
        (width, height): (u32, u32),
        view: &peer_spec_core::DesignView,
        deadline: Instant,
    ) -> Result<Vec<u8>, LookFailure> {
        self.engine.call(
            "Emulation.setDeviceMetricsOverride",
            serde_json::json!({
                "width": width,
                "height": height,
                "deviceScaleFactor": 1,
                "mobile": width < 768,
            }),
            super::CAPTURE_TIMEOUT,
        )?;
        let wait = READY_TIMEOUT.min(
            deadline
                .saturating_duration_since(Instant::now())
                .saturating_sub(CAPTURE_RESERVE),
        );
        if wait.is_zero() {
            return Err(LookFailure::OutOfTime);
        }
        let shown = self.engine.evaluate(
            &format!(
                "window.peerSpecDesignCapture.show({}, {}, {})",
                serde_json::Value::String(view.url.clone()),
                view.scripts,
                wait.as_millis()
            ),
            true,
            // The page answers within `wait`; this bounds a page that stopped running.
            wait + Duration::from_secs(1),
        )?;
        let ready = if view.scripts {
            // The probe's report is checked by the core as a design frame's is.
            shown.get("ready").is_some_and(|envelope| {
                matches!(
                    workbench.check_design_message(
                        crate::app_windows::DESIGN_CAPTURE,
                        &view.view_id,
                        envelope,
                        false,
                    ),
                    Ok(peer_spec_core::design_protocol::DesignMessage::Ready {
                        fonts_ready: true,
                        ..
                    })
                )
            })
        } else {
            shown.get("loaded") == Some(&serde_json::Value::Bool(true))
        };
        if !ready {
            return Err(LookFailure::NotReady(wait));
        }
        let clip = super::DesignPictureClip {
            screen_path: String::new(),
            x: 0.0,
            y: 0.0,
            width: f64::from(width),
            height: f64::from(height),
            frame_scale: 1.0,
            place: None,
        };
        // The device scale is emulated as 1, so the clip's scale gives the CSS size.
        let plan = super::CapturePlan::new(&clip, 1.0)?;
        Ok(super::capture_screen(&plan, |request| {
            self.engine.screenshot(request)
        })?)
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    fn render(
        &self,
        _workbench: &Workbench,
        _size: (u32, u32),
        _view: &peer_spec_core::DesignView,
        _deadline: Instant,
    ) -> Result<Vec<u8>, LookFailure> {
        Err(LookFailure::Capture(super::CaptureFailure::Unsupported))
    }

    /// Closes the window once no look is left; its views end and its observer is forgotten when
    /// it is destroyed (`lib.rs`).
    pub(crate) fn close(self) {
        if let Err(error) = self.window.destroy() {
            crate::log::warning(
                "desktop.capture_window",
                format_args!("could not close the capture window: {error}"),
            );
        }
    }
}

/// Why one screen of the agent's copy has no picture.
#[derive(Debug)]
enum LookFailure {
    /// The design did not report its load and fonts in time.
    #[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
    NotReady(Duration),
    /// The look's time ran out before this screen.
    #[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
    OutOfTime,
    Capture(super::CaptureFailure),
}

impl From<super::CaptureFailure> for LookFailure {
    fn from(failure: super::CaptureFailure) -> Self {
        Self::Capture(failure)
    }
}

impl std::fmt::Display for LookFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotReady(wait) => write!(
                formatter,
                "the design did not finish loading within {} seconds",
                wait.as_secs().max(1)
            ),
            Self::OutOfTime => formatter.write_str("there was no time left to look at it"),
            Self::Capture(failure) => failure.fmt(formatter),
        }
    }
}
