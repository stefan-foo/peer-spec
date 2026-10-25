//! The CEF transport of design capture (Windows and Linux, ADR-002): `Page.captureScreenshot`
//! sent in process through the runtime's `send_dev_tools_message`, with ids from its shared
//! allocator, and the result read back through one protocol observer per webview. No DevTools
//! port or listener is involved.

use std::collections::HashSet;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, PoisonError};

use tauri_runtime_cef::{DevToolsProtocol, WebviewCefExt, allocate_devtools_message_id};

use super::{
    CAPTURE_TIMEOUT, CaptureFailure, DevToolsReply, PendingReplies, ScreenshotRequest,
    screenshot_bytes,
};

/// Captures from one webview whose protocol results reach [`PendingReplies`].
pub(super) struct Engine {
    webview: tauri::Webview,
    replies: Arc<PendingReplies>,
}

impl Engine {
    /// The engine of `webview`, registering the webview's one observer the first time (`observed`
    /// holds the labels already observed). Errors: [`CaptureFailure::Refused`] when the runtime
    /// cannot observe the webview.
    pub(super) fn observe(
        webview: &tauri::Webview,
        replies: &Arc<PendingReplies>,
        observed: &Mutex<HashSet<String>>,
    ) -> Result<Self, CaptureFailure> {
        let mut observed = observed.lock().unwrap_or_else(PoisonError::into_inner);
        if !observed.contains(webview.label()) {
            let delivered = Arc::clone(replies);
            webview
                .on_dev_tools_protocol(move |protocol| {
                    if let DevToolsProtocol::MethodResult {
                        message_id,
                        success,
                        result,
                    } = protocol
                    {
                        // Results of the runtime's and other callers' requests are not ours.
                        delivered.deliver(message_id, DevToolsReply { success, result });
                    }
                })
                .map_err(|error| CaptureFailure::Refused(error.to_string()))?;
            observed.insert(webview.label().to_owned());
        }
        Ok(Self {
            webview: webview.clone(),
            replies: Arc::clone(replies),
        })
    }

    /// Takes one screenshot and waits up to [`CAPTURE_TIMEOUT`] for it. Errors:
    /// [`CaptureFailure::TimedOut`], [`CaptureFailure::Refused`] when the request cannot be sent
    /// or the engine refuses it, [`CaptureFailure::Unreadable`] for an answer without an image.
    pub(super) fn screenshot(
        &self,
        request: &ScreenshotRequest,
    ) -> Result<Vec<u8>, CaptureFailure> {
        let id = allocate_devtools_message_id()
            .map_err(|error| CaptureFailure::Refused(error.to_string()))?;
        let reply = self.replies.expect(id);
        if let Err(error) = self
            .webview
            .send_dev_tools_message(request.devtools_message(id).as_bytes())
        {
            self.replies.forget(id);
            return Err(CaptureFailure::Refused(error.to_string()));
        }
        match reply.recv_timeout(CAPTURE_TIMEOUT) {
            Ok(reply) => screenshot_bytes(&reply),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                self.replies.forget(id);
                Err(CaptureFailure::TimedOut)
            }
        }
    }
}
