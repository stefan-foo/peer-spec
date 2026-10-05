//! Cooperative cancellation for filesystem-bound, Git and provider work.
use crate::domain::WorkbenchError;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

/// A request-owned signal checked between bounded steps and before a commit.
///
/// Clones share one signal. Cancelling is idempotent and cannot be undone. Work that observes it
/// returns [`WorkbenchError::Cancelled`] and commits nothing further.
#[derive(Clone, Debug)]
pub struct Cancellation {
    cancelled: Arc<AtomicBool>,
    remaining_checkpoints: Arc<AtomicUsize>,
}

impl Default for Cancellation {
    fn default() -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
            remaining_checkpoints: Arc::new(AtomicUsize::new(usize::MAX)),
        }
    }
}
impl Cancellation {
    /// Creates a signal that remains active until its owner drops or cancels it.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a bounded signal that cancels at the first checkpoint after the supplied budget.
    pub fn after_checkpoints(checkpoints: usize) -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
            remaining_checkpoints: Arc::new(AtomicUsize::new(checkpoints)),
        }
    }

    /// Requests prompt termination at the next cooperative checkpoint.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    /// Reports whether cancellation was requested, without using a checkpoint.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    /// Returns [`WorkbenchError::Cancelled`] before work can observe or publish more state.
    pub fn check(&self) -> Result<(), WorkbenchError> {
        if self.cancelled.load(Ordering::Acquire)
            || self
                .remaining_checkpoints
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |remaining| {
                    remaining.checked_sub(1)
                })
                .is_err()
        {
            self.cancel();
            Err(Self::cancelled())
        } else {
            Ok(())
        }
    }

    /// The error that cancelled work returns.
    pub(crate) fn cancelled() -> WorkbenchError {
        WorkbenchError::Cancelled("The operation was cancelled.".into())
    }
}
