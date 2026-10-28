//! WebKit snapshots of the application's own webview. Native handles are used only on the main
//! thread, inside Tauri's `with_webview`; bounded reply IDs outlive neither the request nor its
//! timeout, so a late native completion cannot retain a Rust sender or touch freed memory.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock, PoisonError};

use super::{CAPTURE_TIMEOUT, CaptureFailure, ImageFormat, ScreenshotRequest};

type Reply = Result<Vec<u8>, CaptureFailure>;

/// Native calls share a reply table because a WebKit completion may arrive after its caller
/// timed out. The native side holds only an ID, never a pointer to Rust-owned request state.
#[derive(Default)]
struct Replies(Mutex<HashMap<u64, Sender<Reply>>>);

impl Replies {
    fn insert(&self, id: u64, sender: Sender<Reply>) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, sender);
    }

    fn remove(&self, id: u64) -> Option<Sender<Reply>> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id)
    }

    fn deliver(&self, id: u64, reply: Reply) {
        if let Some(sender) = self.remove(id) {
            // A receiver may have reached its deadline immediately before the completion.
            let _ = sender.send(reply);
        }
    }
}

static REPLIES: OnceLock<Replies> = OnceLock::new();
static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);

fn replies() -> &'static Replies {
    REPLIES.get_or_init(Replies::default)
}

unsafe extern "C" {
    /// `webview` is a live WKWebView used on the main thread. The shim borrows it only for this
    /// call, retains its asynchronous completion, and calls `complete` once before its timeout.
    /// `bytes` passed to `complete` remain valid only for that callback.
    fn peer_spec_snapshot_webview(
        webview: *const c_void,
        id: u64,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        scale: f64,
        jpeg: bool,
        timeout_seconds: f64,
        complete: extern "C" fn(u64, u32, *const u8, usize),
    );
}

/// Copies the native image before its NSData is released. Status codes belong to the private
/// shim ABI; no native error object, app content or unrelated screen data crosses this boundary.
extern "C" fn complete(id: u64, status: u32, bytes: *const u8, length: usize) {
    let reply = match status {
        0 if !bytes.is_null() && length > 0 && length <= 64 * 1024 * 1024 => {
            // SAFETY: the shim supplies the readable NSData buffer and length for this callback;
            // it remains alive until this copy completes. The allocation is bounded above.
            Ok(unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec())
        }
        2 => Err(CaptureFailure::NotVisible),
        3 => Err(CaptureFailure::TimedOut),
        4 | 0 => Err(CaptureFailure::Unreadable),
        _ => Err(CaptureFailure::Refused(
            "WebKit could not take a snapshot".into(),
        )),
    };
    replies().deliver(id, reply);
}

/// Takes snapshots of one app-owned webview; cloning its Tauri handle does not extend the
/// lifetime of a native pointer. Every native use is dispatched through `with_webview`.
pub(super) struct Engine {
    webview: tauri::Webview,
}

impl Engine {
    pub(super) fn new(webview: &tauri::Webview) -> Self {
        Self {
            webview: webview.clone(),
        }
    }

    /// Captures the requested CSS rectangle as PNG or high-quality JPEG, waiting off the main
    /// thread for at most `CAPTURE_TIMEOUT`. The common capture policy checks and corrects the
    /// returned pixel size, including WebKit's backing-scale rounding.
    pub(super) fn screenshot(&self, request: &ScreenshotRequest) -> Reply {
        let id = NEXT_REQUEST
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
                next.checked_add(1)
            })
            .map_err(|_| {
                CaptureFailure::Refused("the snapshot request IDs are exhausted".into())
            })?;
        let (sender, receiver) = mpsc::channel();
        replies().insert(id, sender);
        let request = *request;
        let dispatched = self.webview.with_webview(move |platform| {
            let Some(webview) = platform.downcast_ref::<tauri_runtime_wry::Webview>() else {
                replies().deliver(id, Err(CaptureFailure::Unsupported));
                return;
            };
            // SAFETY: Tauri invokes this closure on the main thread with its live WKWebView.
            // The shim never stores this borrowed pointer or any Rust pointer and copies the
            // callback's image bytes before releasing them. Late callbacks use only `id`.
            unsafe {
                peer_spec_snapshot_webview(
                    webview.inner(),
                    id,
                    request.clip.x,
                    request.clip.y,
                    request.clip.width,
                    request.clip.height,
                    request.scale,
                    request.format == ImageFormat::Jpeg,
                    CAPTURE_TIMEOUT.as_secs_f64(),
                    complete,
                );
            }
        });
        if let Err(error) = dispatched {
            replies().remove(id);
            return Err(CaptureFailure::Refused(error.to_string()));
        }
        let result = receiver.recv_timeout(CAPTURE_TIMEOUT);
        // Also forget a request whose native closure has not run yet. Its later callback is safe.
        replies().remove(id);
        result.unwrap_or(Err(CaptureFailure::TimedOut))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_completion_is_delivered_once_and_late_completions_are_forgotten() {
        let pending = Replies::default();
        let (sender, receiver) = mpsc::channel();
        pending.insert(1, sender);
        pending.deliver(1, Ok(vec![1, 2, 3]));
        pending.deliver(1, Err(CaptureFailure::TimedOut));
        assert_eq!(receiver.try_recv().unwrap(), Ok(vec![1, 2, 3]));
        assert!(receiver.try_recv().is_err());

        let (sender, receiver) = mpsc::channel();
        pending.insert(2, sender);
        pending.remove(2);
        pending.deliver(2, Ok(vec![4]));
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn native_images_are_copied_before_the_callback_returns_and_failures_are_explicit() {
        for (id, status, expected) in [
            (u64::MAX, 0, Ok(vec![1, 2, 3])),
            (u64::MAX - 1, 2, Err(CaptureFailure::NotVisible)),
            (u64::MAX - 2, 3, Err(CaptureFailure::TimedOut)),
            (u64::MAX - 3, 4, Err(CaptureFailure::Unreadable)),
        ] {
            let (sender, receiver) = mpsc::channel();
            replies().insert(id, sender);
            let mut bytes = vec![1, 2, 3];
            complete(id, status, bytes.as_ptr(), bytes.len());
            bytes.fill(0);
            assert_eq!(receiver.try_recv().unwrap(), expected);
        }
        // A success without image bytes is not silently treated as an empty picture.
        let (sender, receiver) = mpsc::channel();
        replies().insert(u64::MAX - 4, sender);
        complete(u64::MAX - 4, 0, std::ptr::null(), 0);
        assert_eq!(
            receiver.try_recv().unwrap(),
            Err(CaptureFailure::Unreadable)
        );
    }
}
