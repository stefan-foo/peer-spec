//! The change feed for each application window (T2.3, design §3, §7.2).
//!
//! A window reads [`latest_change_sequence`] before it loads its snapshots, then calls
//! [`follow_changes`] with that sequence and a Tauri [`Channel`]. The host runs one long-poll loop
//! on the core's `wait_for_changes` per window and forwards every batch of notices over the
//! channel. The loop holds no core worker or thread while it waits. Calling [`follow_changes`]
//! again from the same window (a reload) replaces its loop; closing the window ends it
//! ([`ChangeFeeds::stop`]).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use peer_spec_core::{ChangeNotice, LONGEST_WAIT, Workbench, WorkbenchFailure};
use serde::Serialize;
use tauri::async_runtime::{self, JoinHandle};
use tauri::ipc::Channel;
use tauri::{Runtime, State, WebviewWindow};

use super::{failure, workbench};
use crate::state::LaunchedWorkbench;

/// What a window's change channel carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub enum ChangeFeedEvent {
    /// Notices in sequence order. A `Resync` notice means notices were missed: refetch every
    /// visible snapshot.
    Notices { notices: Vec<ChangeNotice> },
    /// The feed ended, for example because the workbench closed; no further events follow.
    Ended { failure: WorkbenchFailure },
}

/// The running change-feed loop of each window, keyed by window label.
///
/// Managed application state. A loop is started by [`follow_changes`] and ends when its window is
/// destroyed, when the window starts a new one, or when its channel can no longer deliver.
#[derive(Default)]
pub(crate) struct ChangeFeeds {
    loops: Mutex<HashMap<String, JoinHandle<()>>>,
}

impl ChangeFeeds {
    fn replace(&self, window: &str, feed: JoinHandle<()>) {
        if let Some(previous) = self.lock().insert(window.to_owned(), feed) {
            previous.abort();
        }
    }

    /// Ends the loop of `window`, if any. Aborting drops its pending wait, which deregisters the
    /// waiter from the core's feed.
    pub(crate) fn stop(&self, window: &str) {
        if let Some(feed) = self.lock().remove(window) {
            feed.abort();
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, JoinHandle<()>>> {
        // The map holds only join handles; a panic while it was held leaves it consistent.
        self.loops
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// The sequence of the newest change notice (0 before the first). Read it before loading the
/// visible snapshots, then pass it to [`follow_changes`].
#[tauri::command(rename_all = "snake_case")]
pub async fn latest_change_sequence(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<u64, WorkbenchFailure> {
    Ok(workbench(&launched)?.latest_change_sequence())
}

/// Starts this window's change-feed loop after `after_sequence`, forwarding notices over
/// `notices`. Replaces the window's previous loop.
#[tauri::command(rename_all = "snake_case")]
pub async fn follow_changes<R: Runtime>(
    window: WebviewWindow<R>,
    launched: State<'_, LaunchedWorkbench>,
    feeds: State<'_, ChangeFeeds>,
    after_sequence: u64,
    notices: Channel<ChangeFeedEvent>,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let feed = async_runtime::spawn(forward_changes(workbench, after_sequence, notices));
    feeds.replace(window.label(), feed);
    Ok(())
}

async fn forward_changes(
    workbench: Arc<Workbench>,
    mut after_sequence: u64,
    channel: Channel<ChangeFeedEvent>,
) {
    loop {
        match workbench
            .wait_for_changes(after_sequence, LONGEST_WAIT)
            .await
        {
            Ok(notices) => {
                let Some(last) = notices.last() else {
                    continue; // The wait timed out without a notice.
                };
                // A `Resync` carries the newest sequence, so continuing after it is correct too.
                after_sequence = last.sequence;
                if channel.send(ChangeFeedEvent::Notices { notices }).is_err() {
                    // The window can no longer receive; it starts a new loop when it loads again.
                    return;
                }
            }
            Err(error) => {
                // Whether or not this last event arrives, the loop ends here.
                let _ = channel.send(ChangeFeedEvent::Ended {
                    failure: failure(error),
                });
                return;
            }
        }
    }
}
