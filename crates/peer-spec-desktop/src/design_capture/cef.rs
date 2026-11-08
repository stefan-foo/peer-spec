//! CEF design capture (Windows and Linux, ADR-002). One unmodified composited surface is captured
//! in process, then cropped in an isolated JavaScript world. A clipped Chromium screenshot would
//! temporarily resize the live view. No DevTools port or listener is involved.

use std::collections::HashSet;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tauri_runtime_cef::{DevToolsProtocol, WebviewCefExt, allocate_devtools_message_id};

use super::{
    CAPTURE_TIMEOUT, CaptureFailure, DevToolsReply, ImageFormat, JPEG_QUALITY, PendingReplies,
    ScreenshotRequest, decode_base64, refusal,
};

/// Captures from one webview whose protocol results reach [`PendingReplies`].
#[derive(Clone)]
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

    /// Captures the current surface once for a batch of screen pictures and close-ups. Cropping
    /// runs in an isolated world so neither the app nor a design can read the full-window image.
    /// Errors are the engine's refusal, timeout or an unreadable protocol result.
    pub(super) fn surface(&self) -> Result<Surface, CaptureFailure> {
        let tree = self.call("Page.getFrameTree", serde_json::json!({}), CAPTURE_TIMEOUT)?;
        let frame = tree["frameTree"]["frame"]["id"]
            .as_str()
            .ok_or(CaptureFailure::Unreadable)?;
        let world = self.call(
            "Page.createIsolatedWorld",
            serde_json::json!({"frameId": frame, "worldName": "Peer Spec design capture"}),
            CAPTURE_TIMEOUT,
        )?;
        let context = world["executionContextId"]
            .as_i64()
            .ok_or(CaptureFailure::Unreadable)?;
        let measured = self.call(
            "Runtime.evaluate",
            serde_json::json!({
                "contextId": context,
                "expression": "({width: innerWidth, height: innerHeight, deviceScale: devicePixelRatio})",
                "returnByValue": true,
            }),
            CAPTURE_TIMEOUT,
        )?;
        let viewport = measured["result"]
            .get("value")
            .ok_or(CaptureFailure::Unreadable)?;
        let screenshot = self.call(
            "Page.captureScreenshot",
            surface_parameters(),
            CAPTURE_TIMEOUT,
        )?;
        let data = screenshot["data"]
            .as_str()
            .ok_or(CaptureFailure::Unreadable)?;
        let initialized = self.call(
            "Runtime.callFunctionOn",
            serde_json::json!({
                "executionContextId": context,
                "functionDeclaration": include_str!("surface.js"),
                "arguments": [{"value": data}, {"value": viewport}],
                "awaitPromise": true,
            }),
            CAPTURE_TIMEOUT,
        )?;
        let object = initialized["result"]["objectId"]
            .as_str()
            .ok_or(CaptureFailure::Unreadable)?;
        Ok(Surface {
            engine: self.clone(),
            object: object.to_owned(),
        })
    }

    /// Sends the DevTools method `method` with `params` and waits up to `timeout` for its reply,
    /// returning the reply's `result` object. Errors: [`CaptureFailure::TimedOut`],
    /// [`CaptureFailure::Refused`] when the request cannot be sent or the engine refuses it (with
    /// its message), [`CaptureFailure::Unreadable`] for a result that is not JSON.
    pub(super) fn call(
        &self,
        method: &str,
        params: serde_json::Value,
        timeout: Duration,
    ) -> Result<serde_json::Value, CaptureFailure> {
        let reply = self.send(
            |id| serde_json::json!({"id": id, "method": method, "params": params}).to_string(),
            timeout,
        )?;
        if !reply.success {
            return Err(refusal(&reply));
        }
        let result: serde_json::Value =
            serde_json::from_slice(&reply.result).map_err(|_| CaptureFailure::Unreadable)?;
        if let Some(exception) = result.get("exceptionDetails") {
            let text = exception
                .get("exception")
                .and_then(|exception| exception.get("description"))
                .or_else(|| exception.get("text"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("the page's script failed");
            return Err(CaptureFailure::Refused(text.to_owned()));
        }
        Ok(result)
    }

    /// Evaluates `expression` in the page (awaiting a promise when `promise`) and returns its
    /// value, `null` when it has none. Errors: those of [`Self::call`], and
    /// [`CaptureFailure::Refused`] with the exception's text when the expression throws.
    pub(super) fn evaluate(
        &self,
        expression: &str,
        promise: bool,
        timeout: Duration,
    ) -> Result<serde_json::Value, CaptureFailure> {
        let result = self.call(
            "Runtime.evaluate",
            serde_json::json!({
                "expression": expression,
                "awaitPromise": promise,
                "returnByValue": true,
            }),
            timeout,
        )?;
        Ok(result
            .get("result")
            .and_then(|value| value.get("value"))
            .cloned()
            .unwrap_or(serde_json::Value::Null))
    }

    /// Sends the message `message(id)` under a fresh id and waits up to `timeout` for its reply.
    fn send(
        &self,
        message: impl FnOnce(i32) -> String,
        timeout: Duration,
    ) -> Result<DevToolsReply, CaptureFailure> {
        let id = allocate_devtools_message_id()
            .map_err(|error| CaptureFailure::Refused(error.to_string()))?;
        let reply = self.replies.expect(id);
        if let Err(error) = self.webview.send_dev_tools_message(message(id).as_bytes()) {
            self.replies.forget(id);
            return Err(CaptureFailure::Refused(error.to_string()));
        }
        match reply.recv_timeout(timeout) {
            Ok(reply) => Ok(reply),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                self.replies.forget(id);
                Err(CaptureFailure::TimedOut)
            }
        }
    }
}

/// Screenshot parameters deliberately omit a clip and any scale: Chromium otherwise changes the
/// renderer viewport and native view size even when `captureBeyondViewport` is false.
fn surface_parameters() -> serde_json::Value {
    serde_json::json!({"format": "png", "fromSurface": true, "captureBeyondViewport": false})
}

/// A batch's frozen bitmap, retained only by a remote object in the host's isolated world.
/// Dropping it releases that object; only cropped images are returned to the core.
pub(super) struct Surface {
    engine: Engine,
    object: String,
}

impl Surface {
    /// Crops and resamples the frozen surface without changing the live page or recapturing it.
    pub(super) fn screenshot(
        &self,
        request: &ScreenshotRequest,
    ) -> Result<Vec<u8>, CaptureFailure> {
        let result = self.engine.call(
            "Runtime.callFunctionOn",
            serde_json::json!({
                "objectId": self.object,
                "functionDeclaration": include_str!("crop.js"),
                "arguments": [{"value": {
                    "x": request.clip.x, "y": request.clip.y,
                    "width": request.clip.width, "height": request.clip.height,
                    "scale": request.scale,
                    "format": if request.format == ImageFormat::Png { "image/png" } else { "image/jpeg" },
                    "quality": f64::from(JPEG_QUALITY) / 100.0,
                }}],
                "awaitPromise": true,
                "returnByValue": true,
            }),
            CAPTURE_TIMEOUT,
        )?;
        let data = result["result"]["value"]
            .as_str()
            .ok_or(CaptureFailure::Unreadable)?;
        decode_base64(data).ok_or(CaptureFailure::Unreadable)
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // No caller can act on a failed release during shutdown. The object also dies with its
        // execution context; do not wait for a reply while dropping the batch.
        if let Ok(id) = allocate_devtools_message_id() {
            let message = serde_json::json!({
                "id": id, "method": "Runtime.releaseObject", "params": {"objectId": self.object},
            })
            .to_string();
            let _ = self
                .engine
                .webview
                .send_dev_tools_message(message.as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn surface_capture_never_overrides_the_viewport() {
        assert_eq!(
            super::surface_parameters(),
            serde_json::json!({
                "format": "png", "fromSurface": true, "captureBeyondViewport": false,
            })
        );
    }
}
