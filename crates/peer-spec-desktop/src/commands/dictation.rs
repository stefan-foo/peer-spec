//! Native microphone sessions belong to the trusted window that requested them. No captured
//! audio, recognized text or microphone details are persisted or logged by the host.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use peer_spec_core::{OperationId, WorkbenchError, WorkbenchFailure};
use tauri::{Runtime, State, WebviewWindow};

use super::failure;

#[cfg(windows)]
mod windows;

// Keep the same bounded out-of-order cancellation history as the core operation registry.
const EARLY_STOPS: usize = 256;
const LISTENING: u8 = 0;
const FINISH: u8 = 1;
const DISCARD: u8 = 2;

struct Active {
    window: String,
    id: OperationId,
    control: Arc<AtomicU8>,
}

#[derive(Default)]
struct Sessions {
    active: Option<Active>,
    // A later action must not consume another session's stop when IPC arrives out of order.
    early: VecDeque<(String, OperationId, u8)>,
}

#[derive(Clone, Default)]
pub(crate) struct Dictation(Arc<Mutex<Sessions>>);

impl Dictation {
    fn lock(&self) -> std::sync::MutexGuard<'_, Sessions> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn begin(&self, window: &str, id: OperationId) -> Result<Arc<AtomicU8>, WorkbenchError> {
        let mut sessions = self.lock();
        let index = sessions
            .early
            .iter()
            .position(|(owner, early, _)| owner == window && *early == id);
        if let Some((_, _, signal)) = index.and_then(|index| sessions.early.remove(index)) {
            return if signal == DISCARD {
                Err(cancelled())
            } else {
                Ok(Arc::new(AtomicU8::new(FINISH)))
            };
        }
        if sessions.active.is_some() {
            return Err(WorkbenchError::Conflict("The microphone is already in use by another dictation. Finish it before starting again.".into()));
        }
        let control = Arc::new(AtomicU8::new(LISTENING));
        sessions.active = Some(Active {
            window: window.into(),
            id,
            control: control.clone(),
        });
        Ok(control)
    }

    fn end(&self, window: &str, id: OperationId, discard: bool) {
        let mut sessions = self.lock();
        let signal = if discard { DISCARD } else { FINISH };
        if let Some(active) = &sessions.active
            && active.id == id
            && active.window == window
        {
            active.control.fetch_max(signal, Ordering::Release);
        } else if let Some((_, _, previous)) = sessions
            .early
            .iter_mut()
            .find(|(owner, early, _)| owner == window && *early == id)
        {
            *previous = (*previous).max(signal);
        } else {
            if sessions.early.len() == EARLY_STOPS {
                sessions.early.pop_front();
            }
            sessions.early.push_back((window.to_owned(), id, signal));
        }
    }

    pub(crate) fn forget_window(&self, window: &str) {
        let sessions = self.lock();
        // Keep already cancelled IDs: an earlier request can still be queued on the async runtime.
        if let Some(active) = &sessions.active
            && active.window == window
        {
            active.control.store(DISCARD, Ordering::Release);
        }
    }

    fn completed(&self, control: &Arc<AtomicU8>) {
        let mut sessions = self.lock();
        if sessions
            .active
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(&active.control, control))
        {
            sessions.active = None;
        }
    }
}

fn cancelled() -> WorkbenchError {
    WorkbenchError::Cancelled("Dictation was cancelled.".into())
}

fn valid_language(language: &str) -> bool {
    !language.is_empty()
        && language.len() <= 64
        && language.split('-').all(|part| {
            !part.is_empty()
                && part.len() <= 8
                && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
}

/// Checks the installed Windows engine and grammar for this language without opening a microphone.
#[tauri::command(rename_all = "snake_case")]
pub async fn available_windows_dictation_language(
    language: String,
) -> Result<Option<String>, WorkbenchFailure> {
    if !valid_language(&language) {
        return Err(failure(WorkbenchError::InvalidInput(
            "Choose a supported dictation language.".into(),
        )));
    }
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || windows::available_language(&language))
            .await
            .map_err(|_| {
                failure(WorkbenchError::Unavailable(
                    "The dictation service closed.".into(),
                ))
            })?
            .map_err(failure)
    }
    #[cfg(not(windows))]
    Ok(None)
}

/// Starts a bounded local microphone capture on an explicit composer action. An installed
/// matching Windows recognizer is required. The host never falls back to a network service.
#[tauri::command(rename_all = "snake_case")]
pub async fn recognize_local_dictation<R: Runtime>(
    window: WebviewWindow<R>,
    sessions: State<'_, Dictation>,
    operation_id: String,
    language: String,
) -> Result<String, WorkbenchFailure> {
    let id = OperationId::new(operation_id).map_err(failure)?;
    if !valid_language(&language) {
        return Err(failure(WorkbenchError::InvalidInput(
            "Choose a supported dictation language.".into(),
        )));
    }
    let sessions = sessions.inner().clone();
    let control = sessions.begin(window.label(), id).map_err(failure)?;
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(windows)]
        let result = windows::recognize(&language, &control);
        #[cfg(not(windows))]
        let result: Result<String, WorkbenchError> = Err(WorkbenchError::Unavailable(
            "Native dictation is available on Windows with an installed speech language.".into(),
        ));
        sessions.completed(&control);
        if control.load(Ordering::Acquire) == DISCARD {
            return Err(cancelled());
        }
        result
    })
    .await
    .map_err(|_| {
        failure(WorkbenchError::Unavailable(
            "The dictation service closed.".into(),
        ))
    })?
    .map_err(failure)
}

/// Finishes or discards only the calling window's identified session.
#[tauri::command(rename_all = "snake_case")]
pub async fn end_local_dictation<R: Runtime>(
    window: WebviewWindow<R>,
    sessions: State<'_, Dictation>,
    operation_id: String,
    discard: bool,
) -> Result<(), WorkbenchFailure> {
    sessions.end(
        window.label(),
        OperationId::new(operation_id).map_err(failure)?,
        discard,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_ownership_and_early_cancellation_protect_capture() {
        let sessions = Dictation::default();
        let id = OperationId::new("first").unwrap();
        let control = sessions.begin("main", id.clone()).unwrap();
        sessions.end("discussion-other", id.clone(), true);
        assert_eq!(control.load(Ordering::Acquire), LISTENING);
        assert!(
            sessions
                .begin("discussion-other", OperationId::new("second").unwrap())
                .is_err()
        );
        sessions.end("main", id.clone(), false);
        assert_eq!(control.load(Ordering::Acquire), FINISH);
        sessions.forget_window("main");
        sessions.end("main", id.clone(), false);
        assert_eq!(control.load(Ordering::Acquire), DISCARD);
        sessions.completed(&control);
        sessions.end("main", id.clone(), true);
        assert!(matches!(
            sessions.begin("main", id),
            Err(WorkbenchError::Cancelled(_))
        ));
    }

    #[test]
    fn another_start_and_a_reload_do_not_consume_an_earlier_discard() {
        let sessions = Dictation::default();
        let first = OperationId::new("first").unwrap();
        let second = OperationId::new("second").unwrap();
        sessions.end("main", first.clone(), true);
        sessions.end("main", first.clone(), false);
        sessions.end("main", second.clone(), false);
        let third = sessions
            .begin("main", OperationId::new("third").unwrap())
            .unwrap();
        sessions.forget_window("main");
        sessions.completed(&third);
        assert_eq!(
            sessions
                .begin("main", second)
                .unwrap()
                .load(Ordering::Acquire),
            FINISH
        );
        assert!(matches!(
            sessions.begin("main", first),
            Err(WorkbenchError::Cancelled(_))
        ));
    }

    #[test]
    fn language_is_bounded_and_contains_only_tag_components() {
        assert!(valid_language("en-US"));
        assert!(valid_language("zh-Hant-TW"));
        assert!(!valid_language("en-"));
        assert!(!valid_language("en\nother"));
        assert!(!valid_language(&"a".repeat(65)));
    }
}
