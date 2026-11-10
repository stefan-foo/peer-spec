//! Captures the main application webview only after the core grants an agent's request.
//! The core owns permission, cancellation and image evidence; this host task owns window identity
//! and engine access. No desktop pixel API or helper window is used.

use std::sync::{Arc, Mutex, PoisonError};

use peer_spec_core::{
    AppViewState, CaptureResult, ChangeKind, LONGEST_WAIT, Workbench, WorkbenchError,
};
use tauri::async_runtime::{self, JoinHandle};
use tauri::{AppHandle, Manager};

use super::DesignCapture;
use crate::state::LaunchedWorkbench;

/// One managed capture follower for the opened workbench, replaced on retry and stopped at exit.
#[derive(Default)]
pub(crate) struct AppViews {
    task: Mutex<Option<JoinHandle<()>>>,
}

impl AppViews {
    /// Follows the current workbench's ready requests; a refused workbench starts no follower.
    pub(crate) fn start(&self, app: &AppHandle) {
        let Ok(workbench) = app.state::<LaunchedWorkbench>().workbench() else {
            return;
        };
        let task = async_runtime::spawn(follow(app.clone(), workbench));
        if let Some(previous) = self
            .task
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(task)
        {
            previous.abort();
        }
    }

    /// Stops following the feed. An engine call already in progress finishes within its bound.
    pub(crate) fn stop(&self) {
        if let Some(task) = self
            .task
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            task.abort();
        }
    }
}

async fn follow(app: AppHandle, workbench: Arc<Workbench>) {
    let mut after = workbench.latest_change_sequence();
    answer_pending(&app, &workbench).await;
    loop {
        let notices = match workbench.wait_for_changes(after, LONGEST_WAIT).await {
            Ok(notices) => notices,
            Err(_) => return,
        };
        let Some(last) = notices.last() else { continue };
        after = last.sequence;
        if notices.iter().any(|notice| {
            matches!(
                notice.kind,
                ChangeKind::AppViewRequested { .. } | ChangeKind::Resync
            )
        }) {
            answer_pending(&app, &workbench).await;
        }
    }
}

async fn answer_pending(app: &AppHandle, workbench: &Arc<Workbench>) {
    let app = app.clone();
    let workbench = Arc::clone(workbench);
    let answered = async_runtime::spawn_blocking(move || {
        for request in workbench
            .pending_app_views()
            .into_iter()
            .filter(|request| request.state == AppViewState::ReadyForCapture)
        {
            // The earlier list is only a hint. A stop, timeout or revoked grant may have ended
            // this request before the host could take it.
            match workbench.begin_app_view_capture(&request.request_id) {
                Ok(()) => {}
                Err(WorkbenchError::NotFound(_)) => continue,
                Err(error) => {
                    crate::log::warning(
                        "desktop.app_view",
                        format_args!("an app-view capture could not start ({})", error.code()),
                    );
                    continue;
                }
            }
            let result = capture(&app);
            match workbench.answer_app_view(&request.request_id, result) {
                Ok(()) | Err(WorkbenchError::NotFound(_)) => {}
                Err(error) => crate::log::warning(
                    "desktop.app_view",
                    format_args!("an app-view capture was not answered ({})", error.code()),
                ),
            }
        }
    })
    .await;
    if let Err(error) = answered {
        crate::log::warning(
            "desktop.app_view",
            format_args!("an app-view capture failed: {error}"),
        );
    }
}

/// Captures only the known main webview, refusing hidden, minimized or changed window geometry.
fn capture(app: &AppHandle) -> CaptureResult {
    let captured = (|| {
        let window = app
            .get_webview_window(crate::app_windows::MAIN)
            .ok_or_else(|| "The main Peer Spec window is unavailable.".to_owned())?;
        let geometry = || -> Result<_, String> {
            if !window.is_visible().map_err(|error| error.to_string())?
                || window.is_minimized().map_err(|error| error.to_string())?
            {
                return Err("The main Peer Spec window must be visible and not minimized.".into());
            }
            let size = window.inner_size().map_err(|error| error.to_string())?;
            let scale = window.scale_factor().map_err(|error| error.to_string())?;
            if size.width == 0 || size.height == 0 || !scale.is_finite() || scale <= 0.0 {
                return Err("The main Peer Spec window has no capturable content.".into());
            }
            Ok((size, scale))
        };
        let (size, scale) = geometry()?;
        let bytes = app
            .state::<DesignCapture>()
            .capture_app_view(
                window.as_ref(),
                scale,
                f64::from(size.width) / scale,
                f64::from(size.height) / scale,
            )
            .map_err(|error| error.to_string())?;
        if geometry()? != (size, scale) {
            return Err(
                "The Peer Spec window changed size while its picture was being taken. Try again."
                    .into(),
            );
        }
        Ok(bytes)
    })();
    match captured {
        Ok(bytes) => CaptureResult::Captured(bytes),
        Err(reason) => CaptureResult::Failed(reason),
    }
}
