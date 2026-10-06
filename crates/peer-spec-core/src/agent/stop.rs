//! How a provider worker observes a stop: one checkpoint passed through every setup phase and the
//! turn loop (REQ-054.3, design §5.1).
//!
//! A stop reaches a run in two ways. `stop_agent` and `stop_all_agents` cancel the worker's
//! in-memory [`Cancellation`] directly, and they also commit `cancel_requested` on the run's
//! reservation. The durable flag covers stops that have no access to the token: a stop recorded by
//! another thread or `Workbench` value of this process, or before a crash. The token is checked on
//! every call; the durable flag is read through the read pool (never the writer) at most once per
//! [`DURABLE_INTERVAL`], so with the 100 ms provider receive loop a durable stop is observed within
//! one second without a database read per iteration.
//!
//! A periodic read that fails for any reason other than a stop or a closed workbench does not end
//! the turn: the token still stops it at once, and the flag is read again at the next interval.
//! After [`MAXIMUM_FAILED_READS`] failures in a row the error ends the turn, so storage that stays
//! unreadable cannot keep a turn running whose stop could not be observed.
use crate::{Cancellation, CoreState, WorkbenchError};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Minimum spacing of durable stop-flag reads. Shorter than one second so that, with loop
/// iterations of at most 100 ms, a committed stop is observed within one second.
pub(super) const DURABLE_INTERVAL: Duration = Duration::from_millis(900);

/// Consecutive failed periodic reads of the durable flag tolerated before the error ends the turn.
const MAXIMUM_FAILED_READS: u32 = 10;

/// A run's stop signal, shared by its setup phases and turn loop.
///
/// Cloning shares the token and the durable read schedule. A checkpoint built from a bare
/// [`Cancellation`] (discovery from Settings, prompt refinement, skill catalogs) observes only the
/// token, because no run reservation exists for it.
#[derive(Clone)]
pub(crate) struct StopCheckpoint {
    cancellation: Cancellation,
    durable: Option<Arc<DurableStop>>,
}

/// The durable half of a run's checkpoint: its reservation's `cancel_requested` flag.
struct DurableStop {
    core: Arc<CoreState>,
    run_id: String,
    /// When the flag may be read next. Taken only for the comparison, never across the read.
    next_read: Mutex<Instant>,
    /// Periodic reads that failed in a row; a successful read resets it.
    failed_reads: AtomicU32,
}

impl StopCheckpoint {
    /// The checkpoint of an admitted run. The first [`Self::check`] reads the durable flag.
    pub(super) fn for_run(core: Arc<CoreState>, run_id: &str, cancellation: &Cancellation) -> Self {
        Self {
            cancellation: cancellation.clone(),
            durable: Some(Arc::new(DurableStop {
                core,
                run_id: run_id.to_owned(),
                next_read: Mutex::new(Instant::now()),
                failed_reads: AtomicU32::new(0),
            })),
        }
    }

    /// The in-memory token this checkpoint cancels when it observes a durable stop.
    pub(crate) fn cancellation(&self) -> &Cancellation {
        &self.cancellation
    }

    /// Fails with [`WorkbenchError::Cancelled`] once the run was stopped. Checks the token on
    /// every call and the durable flag at most once per [`DURABLE_INTERVAL`]; a durable stop also
    /// cancels the token, so every later check of either kind fails at once. A failed read is
    /// tolerated up to [`MAXIMUM_FAILED_READS`] times in a row (see the module documentation).
    pub(crate) fn check(&self) -> Result<(), WorkbenchError> {
        self.cancellation.check()?;
        let Some(durable) = &self.durable else {
            return Ok(());
        };
        {
            let mut next_read = crate::execution::recover_lock(&durable.next_read);
            let now = Instant::now();
            if now < *next_read {
                return Ok(());
            }
            *next_read = now + DURABLE_INTERVAL;
        }
        match self.read_durable(durable) {
            Ok(()) => {
                durable.failed_reads.store(0, Ordering::Relaxed);
                Ok(())
            }
            Err(error @ (WorkbenchError::Cancelled(_) | WorkbenchError::Closed(_))) => Err(error),
            Err(error) => {
                let failed = durable.failed_reads.fetch_add(1, Ordering::Relaxed) + 1;
                if failed >= MAXIMUM_FAILED_READS {
                    return Err(error);
                }
                if failed == 1 {
                    // The code only: an error's text can name paths and database rows.
                    crate::diagnostics_log::warning(
                        "agent.stop",
                        format_args!(
                            "the stop request of a running turn could not be read ({}); retrying.",
                            error.code()
                        ),
                    );
                }
                Ok(())
            }
        }
    }

    /// Reads the durable flag now, regardless of the interval. Used where a decision must not act
    /// on a stop that may already be recorded, such as before reporting a failure as `Failed`.
    pub(super) fn check_now(&self) -> Result<(), WorkbenchError> {
        self.cancellation.check()?;
        match &self.durable {
            Some(durable) => self.read_durable(durable),
            None => Ok(()),
        }
    }

    fn read_durable(&self, durable: &DurableStop) -> Result<(), WorkbenchError> {
        // A committed stop request is visible through the read pool; reading never takes the writer.
        let requested = {
            let reads = durable.core.reads().map_err(|error| match error {
                WorkbenchError::Closed(_) => error,
                _ => super::unavailable("Workbench storage is unavailable."),
            })?;
            super::persistence::cancellation_requested(&reads, &durable.run_id)?
        };
        if requested {
            self.cancellation.cancel();
        }
        self.cancellation.check()
    }
}

impl From<&Cancellation> for StopCheckpoint {
    /// A token-only checkpoint, for provider processes that belong to no admitted run.
    fn from(cancellation: &Cancellation) -> Self {
        Self {
            cancellation: cancellation.clone(),
            durable: None,
        }
    }
}

#[cfg(test)]
#[path = "stop_tests.rs"]
mod tests;
