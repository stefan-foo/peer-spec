//! Cooperative cancellation for filesystem-bound work.
use crate::domain::WorkbenchError;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// A request-owned signal checked between bounded filesystem operations.
#[derive(Clone, Debug)]
pub struct Cancellation {
    cancelled: Arc<AtomicBool>,
    remaining_checkpoints: Arc<std::sync::atomic::AtomicUsize>,
}

impl Default for Cancellation {
    fn default() -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
            remaining_checkpoints: Arc::new(std::sync::atomic::AtomicUsize::new(usize::MAX)),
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
            remaining_checkpoints: Arc::new(std::sync::atomic::AtomicUsize::new(checkpoints)),
        }
    }

    /// Requests prompt termination at the next cooperative checkpoint.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    /// Returns an explicit unavailable result before work can observe or publish more state.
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
            Err(WorkbenchError::Unavailable(
                "The operation was cancelled.".into(),
            ))
        } else {
            Ok(())
        }
    }
}
