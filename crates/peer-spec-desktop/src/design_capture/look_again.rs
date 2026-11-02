//! The host side of the look-again pass (SPEC-024 design §10, §11, REQ-185, ADR-002, ADR-004):
//! the core decides that a turn's result is checked and owns the check's state, deadline and
//! recovery; this module renders the agent's copy of each screen and answers the check once.
//!
//! - **Following checks.** [`LookAgain`] runs one task per opened workbench that reads the pending
//!   checks at its start, after every `LookAgainRequested` notice and after a `Resync` (notices
//!   were missed), and answers them one at a time, oldest first. The core holds at most four
//!   pending checks and skips any further one as "Busy", so the queue is bounded there.
//! - **Rendering.** Each screen is an `AgentCopy` view registered for the capture window
//!   ([`crate::app_windows::DESIGN_CAPTURE`]), shown in the packaged capture page
//!   (`desktop/public/design-capture.html`) in a sandboxed frame like the design frame, at the
//!   request's size through `Emulation.setDeviceMetricsOverride` with a device scale of 1, so the
//!   picture has the design's CSS size. The probe's `ready` with loaded fonts goes through the
//!   core's `check_design_message`, as a design frame's does; a project not marked trusted runs no
//!   probe, and its frame's `load` counts instead.
//! - **The window.** Created when a check needs it and closed once no check is left: shown
//!   inactive (Chromium focuses its new browser view anyway: on Windows the window is made
//!   unactivatable before it is shown, `no_activate`; on Linux the window whose page had the focus gets it back),
//!   undecorated, without a taskbar entry and beyond every monitor, because Chromium stops
//!   painting a hidden or minimised window but keeps painting one that is merely off-screen
//!   (evidence `t4.1-capture-probe.md`). The window has no capability, so its pages can call no
//!   command.
//! - **Bounds.** Each DevTools call waits a bounded time, each screen's load and fonts at most
//!   [`READY_TIMEOUT`], and a whole check stops at [`CHECK_BUDGET`], inside the core's 30 s
//!   deadline. A screen that cannot be rendered or captured is answered as missing with its
//!   reason, so the core posts "Couldn't look at the result: ‹reason›" when none could be. A
//!   check the core stopped meanwhile (the run was stopped, the deadline passed) is not finished.
//!
//! Depends on the core's look-again seam (`Workbench::pending_look_again_checks`,
//! `attach_look_again_pictures`, `skip_look_again`) and design views, on [`super`] for the
//! capture and size policy and on `app_windows` for the window.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use peer_spec_core::{
    CaptureResult, CapturedPicture, ChangeKind, LONGEST_WAIT, LookAgainCheck, LookAgainScreen,
    Workbench, WorkbenchError,
};
use tauri::async_runtime::{self, JoinHandle};
use tauri::{AppHandle, Manager};

use super::DesignCapture;
use crate::state::LaunchedWorkbench;

/// The longest a check's screens may take together, from the moment the host starts on it: inside
/// the core's 30 s deadline (`LOOK_AGAIN_TIMEOUT`), which counts from the notice.
const CHECK_BUDGET: Duration = Duration::from_secs(25);
/// The longest one screen may take to load with its fonts (design §10).
#[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
const READY_TIMEOUT: Duration = Duration::from_secs(15);
/// What a screen still needs after its load: the capture itself (5 s at most) and the size check.
#[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
const CAPTURE_RESERVE: Duration = Duration::from_secs(6);

/// Debug builds only: when set to anything but empty, the host leaves every check unanswered, so a
/// real-window scenario can show the core's timeout (SCN-481) and a check pending at close
/// (SCN-581).
#[cfg(debug_assertions)]
const UNANSWERED_VARIABLE: &str = "PEER_SPEC_DEBUG_LOOK_AGAIN_UNANSWERED";

/// The look-again task of the opened workbench: managed application state. Started when the launch,
/// a retry or a Start fresh opened the workbench ([`Self::start`]); it ends when the workbench
/// closes (its change feed ends), when it is replaced, and when the application exits
/// ([`Self::stop`]). A check being rendered runs on a blocking thread that is bounded by
/// [`CHECK_BUDGET`].
#[derive(Default)]
pub(crate) struct LookAgain {
    task: Mutex<Option<JoinHandle<()>>>,
}

impl LookAgain {
    /// Follows the opened workbench's look-again checks, replacing an earlier task. Does nothing
    /// while the open is refused.
    pub(crate) fn start(&self, app: &AppHandle) {
        let Ok(workbench) = app.state::<LaunchedWorkbench>().workbench() else {
            return;
        };
        let task = async_runtime::spawn(follow_checks(app.clone(), workbench));
        if let Some(previous) = self.lock().replace(task) {
            previous.abort();
        }
    }

    /// Ends the task; a check it is rendering finishes within its bound and is not answered by a
    /// later task twice, because the core accepts one answer.
    pub(crate) fn stop(&self) {
        if let Some(task) = self.lock().take() {
            task.abort();
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<JoinHandle<()>>> {
        // The slot holds a join handle only; a panic while it was held leaves it consistent.
        self.task.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Answers the checks pending now, then those each notice announces, until the change feed ends.
async fn follow_checks(app: AppHandle, workbench: Arc<Workbench>) {
    let mut after = workbench.latest_change_sequence();
    let mut answered = HashSet::new();
    answered = answer_pending(&app, &workbench, answered).await;
    loop {
        let notices = match workbench.wait_for_changes(after, LONGEST_WAIT).await {
            Ok(notices) => notices,
            // The workbench closed: no check can be answered any more.
            Err(_) => return,
        };
        let Some(last) = notices.last() else {
            continue; // The wait timed out without a notice.
        };
        after = last.sequence;
        let asked = notices.iter().any(|notice| {
            matches!(
                notice.kind,
                ChangeKind::LookAgainRequested { .. } | ChangeKind::Resync
            )
        });
        if asked {
            answered = answer_pending(&app, &workbench, answered).await;
        }
    }
}

/// Answers every pending check not answered yet, oldest first, on a blocking thread (the engine
/// replies on the main thread), then closes the capture window. `answered` names the checks this
/// task already answered, which the core may still list until its answer committed.
async fn answer_pending(
    app: &AppHandle,
    workbench: &Arc<Workbench>,
    answered: HashSet<String>,
) -> HashSet<String> {
    let app = app.clone();
    let workbench = Arc::clone(workbench);
    let kept = answered.clone();
    async_runtime::spawn_blocking(move || {
        let mut answered = answered;
        let mut window = None;
        loop {
            let checks = match workbench.pending_look_again_checks() {
                Ok(checks) => checks,
                Err(error) => {
                    crate::log::warning("desktop.look_again", error.code());
                    break;
                }
            };
            answered.retain(|run_id| checks.iter().any(|check| &check.run_id == run_id));
            let Some(check) = checks
                .into_iter()
                .find(|check| !answered.contains(&check.run_id))
            else {
                break;
            };
            answered.insert(check.run_id.clone());
            answer_check(&app, &workbench, &mut window, check);
        }
        if let Some(window) = window {
            window.close();
        }
        answered
    })
    .await
    .unwrap_or_else(|error| {
        crate::log::warning(
            "desktop.look_again",
            format_args!("a look-again check was not answered: {error}"),
        );
        kept
    })
}

/// Renders and captures each screen of `check` in the capture window (opened in `window` when
/// none is yet) and answers it, or skips it when no window can be opened.
fn answer_check(
    app: &AppHandle,
    workbench: &Workbench,
    window: &mut Option<CaptureWindow>,
    check: LookAgainCheck,
) {
    #[cfg(debug_assertions)]
    if std::env::var_os(UNANSWERED_VARIABLE).is_some_and(|value| !value.is_empty()) {
        crate::log::warning(
            "desktop.look_again",
            format_args!("{UNANSWERED_VARIABLE} leaves the check of run {} unanswered", check.run_id),
        );
        return;
    }
    let deadline = Instant::now() + CHECK_BUDGET;
    let opened = match window.take() {
        Some(open) => Ok(open),
        None => CaptureWindow::open(app),
    };
    let capture_window = match opened {
        Ok(open) => window.insert(open),
        Err(reason) => {
            answer(workbench.skip_look_again(&check.run_id, &reason), &check.run_id);
            return;
        }
    };
    let mut pictures = Vec::with_capacity(check.screens.len());
    for screen in &check.screens {
        // The run was stopped or the deadline passed: the core answered the check itself.
        if !matches!(workbench.look_again_check(&check.run_id), Ok(Some(_))) {
            return;
        }
        let result = capture_window.picture(workbench, &check, screen, deadline);
        if let CaptureResult::Failed(reason) = &result {
            crate::log::warning(
                "desktop.look_again",
                format_args!("no picture of a screen of the agent's copy: {reason}"),
            );
        }
        pictures.push(CapturedPicture {
            screen_path: screen.screen_path.clone(),
            variant: screen.variant,
            place: None,
            result,
        });
    }
    match workbench.attach_look_again_pictures(&check.run_id, pictures) {
        // Pictures the core refuses (limits it checks again) still end the check at once.
        Err(error @ (WorkbenchError::InvalidInput(_) | WorkbenchError::Limit(_))) => answer(
            workbench.skip_look_again(&check.run_id, &reason_of(&error)),
            &check.run_id,
        ),
        outcome => answer(outcome, &check.run_id),
    }
}

/// Logs an answer the core did not take; a check it already ended (`NotFound`) is not a failure.
fn answer(outcome: Result<(), WorkbenchError>, run_id: &str) {
    match outcome {
        Ok(()) | Err(WorkbenchError::NotFound(_)) => {}
        Err(error) => crate::log::warning(
            "desktop.look_again",
            format_args!("the check of run {run_id} was not answered ({})", error.code()),
        ),
    }
}

/// A refusal's message as a reason the core accepts (at most 256 characters, not blank).
fn reason_of(error: &WorkbenchError) -> String {
    let message = peer_spec_core::WorkbenchFailure::from(error).message;
    let reason: String = message.trim().chars().take(256).collect();
    if reason.is_empty() {
        "the pictures were refused".to_owned()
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
                "desktop.look_again",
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
            "desktop.look_again",
            format_args!("the focus could not be given back after the capture window opened: {error}"),
        );
    }
}

/// The open capture window and how to drive its page; closed by [`Self::close`].
pub(crate) struct CaptureWindow {
    window: tauri::WebviewWindow,
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    engine: super::cef::Engine,
}

impl CaptureWindow {
    /// Opens the capture window and waits until its page can show a design. Errors: the reason
    /// the check is skipped with, for people ("No window could render it: …").
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    fn open(app: &AppHandle) -> Result<Self, String> {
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
            // A window whose page never became ready is not kept for the next check.
            let _ = window.destroy();
            unavailable(&failure)
        })
    }

    /// No capture on this platform yet (macOS, REQ-190): every check is skipped with the reason.
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    fn open(_app: &AppHandle) -> Result<Self, String> {
        Err(super::CaptureFailure::Unsupported.to_string())
    }

    /// Waits up to 5 s for the capture page's script. A new window has no page to evaluate in
    /// until its first document commits, so a refusal is asked again until the deadline, after
    /// which the last refusal is the reason.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    fn wait_for_page(&self) -> Result<(), super::CaptureFailure> {
        let deadline = Instant::now() + super::CAPTURE_TIMEOUT;
        loop {
            let refusal = match self.evaluate(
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

    /// Evaluates `expression` in the capture page (awaiting a promise when `promise`) and returns
    /// its value.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    fn evaluate(
        &self,
        expression: &str,
        promise: bool,
        timeout: Duration,
    ) -> Result<serde_json::Value, super::CaptureFailure> {
        let result = self.engine.call(
            "Runtime.evaluate",
            serde_json::json!({
                "expression": expression,
                "awaitPromise": promise,
                "returnByValue": true,
            }),
            timeout,
        )?;
        if let Some(exception) = result.get("exceptionDetails") {
            let text = exception
                .get("text")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("the capture page failed");
            return Err(super::CaptureFailure::Refused(text.to_owned()));
        }
        Ok(result
            .get("result")
            .and_then(|value| value.get("value"))
            .cloned()
            .unwrap_or(serde_json::Value::Null))
    }

    /// The picture of one screen of the agent's copy at the check's size, or why there is none.
    fn picture(
        &self,
        workbench: &Workbench,
        check: &LookAgainCheck,
        screen: &LookAgainScreen,
        deadline: Instant,
    ) -> CaptureResult {
        let label = crate::app_windows::DESIGN_CAPTURE;
        let view = workbench.register_design_view(
            label,
            &crate::content::origin_of(crate::content::DESIGN_SCHEME),
            peer_spec_core::DesignViewRequest {
                specification_id: check.specification_id.clone(),
                relative_path: screen.screen_path.clone(),
                source: peer_spec_core::DesignViewSource::AgentCopy {
                    run_id: check.run_id.clone(),
                    variant: screen.variant,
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
        let result = self.render(workbench, check, &view, deadline);
        workbench.end_design_view(label, &view.view_id);
        match result {
            Ok(bytes) => CaptureResult::Captured(bytes),
            Err(failure) => CaptureResult::Failed(failure.to_string()),
        }
    }

    /// Shows `view` at the check's size, waits for its load and fonts and captures it.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    fn render(
        &self,
        workbench: &Workbench,
        check: &LookAgainCheck,
        view: &peer_spec_core::DesignView,
        deadline: Instant,
    ) -> Result<Vec<u8>, LookFailure> {
        let (width, height) = (check.viewport.width, check.viewport.height);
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
        let shown = self.evaluate(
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
        _check: &LookAgainCheck,
        _view: &peer_spec_core::DesignView,
        _deadline: Instant,
    ) -> Result<Vec<u8>, LookFailure> {
        Err(LookFailure::Capture(super::CaptureFailure::Unsupported))
    }

    /// Closes the window once no check is left; its views end and its observer is forgotten when
    /// it is destroyed (`lib.rs`).
    fn close(self) {
        if let Err(error) = self.window.destroy() {
            crate::log::warning(
                "desktop.look_again",
                format_args!("could not close the capture window: {error}"),
            );
        }
    }
}

/// Why one screen of the agent's copy has no picture; its text follows "Couldn't look at the
/// result: " when no screen has one.
#[derive(Debug)]
enum LookFailure {
    /// The design did not report its load and fonts in time.
    #[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
    NotReady(Duration),
    /// The check's time ran out before this screen.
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
