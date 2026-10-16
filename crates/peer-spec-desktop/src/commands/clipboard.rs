//! Native clipboard access for explicit Copy actions. macOS WebKit rejects asynchronous browser
//! writes after a renderer message or text read, so the host writes plain text on its application
//! thread. Other desktop engines continue using their browser clipboard API.
#[cfg(target_os = "macos")]
mod macos;

use peer_spec_core::{WorkbenchError, WorkbenchFailure};
#[cfg(target_os = "macos")]
use tauri::Manager;
use tauri::{Runtime, WebviewWindow};

/// Writes plain text only; exposes no clipboard read or caller-selected pasteboard. Permission is
/// limited to application windows. The macOS call is serialized on Tauri's application thread.
#[tauri::command(rename_all = "snake_case")]
pub async fn write_clipboard_text<R: Runtime>(
    window: WebviewWindow<R>,
    text: String,
) -> Result<(), WorkbenchFailure> {
    #[cfg(target_os = "macos")]
    {
        let (sent, mut received) = tauri::async_runtime::channel(1);
        window
            .run_on_main_thread(move || {
                // The single result fits without waiting. A dropped receiver means the caller
                // cancelled; the already-requested Copy still finishes on the application thread.
                let _ = sent.try_send(macos::write(&text));
            })
            .map_err(|error| super::failure(WorkbenchError::Unavailable(error.to_string())))?;
        received
            .recv()
            .await
            .ok_or_else(|| {
                super::failure(WorkbenchError::Unavailable(
                    "The clipboard write was interrupted.".into(),
                ))
            })?
            .map_err(super::failure)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, text);
        Err(super::failure(WorkbenchError::Unavailable(
            "This platform uses the browser clipboard.".into(),
        )))
    }
}
