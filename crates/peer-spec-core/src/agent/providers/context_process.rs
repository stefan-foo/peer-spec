//! Exclusive checkout and bounded idle lifetime for per-context CLI processes.
//! The provider decides whether a checked-out process can accept its next turn.
//! A failed turn drops its process unless it explicitly confirms a clean boundary.
//!
//! The registry is owned by the workbench's [`CoreState`](crate::workbench_state::CoreState):
//!
//! - At most [`CAPACITY`] processes stay alive. When a returned process makes more, the least
//!   recently used idle ones stop. A process with a turn in progress is never stopped: if every
//!   live process is busy, a further context starts its own process anyway and the count drops
//!   back when the turns return (the simplest rule that never blocks or fails a turn).
//! - An idle process stops after [`IDLE_LIMIT`]. One reaper thread, started with the first
//!   returned process and joined by [`ContextProcesses::close`], ends idle and evicted processes,
//!   so no turn waits for another process's teardown.
//! - [`ContextProcesses::stop`] ends a context's process when the context is reset or closed; a
//!   busy one ends when its turn returns it.
//! - [`ContextProcesses::close`] (workbench close) ends every process within one teardown bound,
//!   in parallel.
//!

use crate::WorkbenchError;
use crate::agent::unavailable;
use crate::execution::recover_lock;
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// A context owns the child and its protocol state. Dropping it ends the process tree.
pub(crate) trait ContextProcess: Send + 'static {
    const PROVIDER: &'static str;
    /// Reject exited processes and streams that are no longer between turns.
    fn usable(&mut self) -> bool;
}

/// How long a process may stay idle before it stops.
pub(in crate::agent) const IDLE_LIMIT: Duration = Duration::from_secs(5 * 60);
/// How many processes stay alive at most while none of them is busy.
pub(in crate::agent) const CAPACITY: usize = 3;

/// One context's entry.
enum Slot<P> {
    Idle {
        live: P,
        since: Instant,
    },
    /// A turn holds the process (or is starting one); `retire` ends it when it is returned.
    Busy {
        retire: bool,
    },
}

/// All active leases, idle children and pending evictions of this provider.
struct Registry<P> {
    slots: HashMap<String, Slot<P>>,
    /// Evicted or expired processes the reaper ends.
    retired: Vec<P>,
    closed: bool,
    idle_limit: Duration,
}

/// The reaper and borrowers synchronize only while moving ownership.
struct Shared<P> {
    registry: Mutex<Registry<P>>,
    changed: Condvar,
}

/// The registry of live provider processes by agent context; see the module documentation.
pub(crate) struct ContextProcesses<P: ContextProcess> {
    shared: Arc<Shared<P>>,
    reaper: Mutex<Option<JoinHandle<()>>>,
}

impl<P: ContextProcess> Default for ContextProcesses<P> {
    fn default() -> Self {
        Self {
            shared: Arc::new(Shared {
                registry: Mutex::new(Registry {
                    slots: HashMap::new(),
                    retired: Vec::new(),
                    closed: false,
                    idle_limit: IDLE_LIMIT,
                }),
                changed: Condvar::new(),
            }),
            reaper: Mutex::new(None),
        }
    }
}

/// A turn's hold on its context's entry. Dropping it without [`Lease::keep`] ends the process
/// (on the turn's thread, like the end of a one-process turn) and frees the entry.
pub(in crate::agent) struct Lease<'a, P: ContextProcess> {
    processes: &'a ContextProcesses<P>,
    context_id: String,
    /// The process this turn uses, once there is one.
    pub live: Option<P>,
    keep: bool,
}

impl<P: ContextProcess> Lease<'_, P> {
    /// Returns the process to the registry when the lease ends: the provider confirmed completion.
    pub(in crate::agent) fn keep(&mut self) {
        self.keep = true;
    }
}

impl<P: ContextProcess> Drop for Lease<'_, P> {
    fn drop(&mut self) {
        let live = self.live.take().filter(|_| self.keep);
        self.processes.check_in(&self.context_id, live);
    }
}

/// A registry dropped without [`ContextProcesses::close`] (a state that was never closed) still
/// stops its reaper and ends its idle processes.
impl<P: ContextProcess> Drop for ContextProcesses<P> {
    fn drop(&mut self) {
        self.close();
    }
}

impl<P: ContextProcess> ContextProcesses<P> {
    /// Takes the context's entry for one turn, with its idle process when it has a usable one.
    /// A process that is no longer usable is ended here.
    ///
    /// Errors: the workbench is closing, or another turn of the context holds the entry.
    pub(in crate::agent) fn checkout(
        &self,
        context_id: &str,
    ) -> Result<Lease<'_, P>, WorkbenchError> {
        let live = {
            let mut registry = recover_lock(&self.shared.registry);
            if registry.closed {
                return Err(unavailable(
                    "PeerSpec is closing. No agent turn was started.",
                ));
            }
            match registry
                .slots
                .insert(context_id.to_owned(), Slot::Busy { retire: false })
            {
                Some(Slot::Idle { live, .. }) => Some(live),
                None => None,
                Some(busy @ Slot::Busy { .. }) => {
                    registry.slots.insert(context_id.to_owned(), busy);
                    return Err(unavailable(&format!(
                        "Another {} turn of this discussion is still running.",
                        P::PROVIDER
                    )));
                }
            }
        };
        let live = live.and_then(|mut live| live.usable().then_some(live));
        Ok(Lease {
            processes: self,
            context_id: context_id.to_owned(),
            live,
            keep: false,
        })
    }

    /// Frees the context's entry, keeping `live` idle unless the entry was retired or the
    /// registry closed, then stops the least recently used idle processes above [`CAPACITY`].
    fn check_in(&self, context_id: &str, live: Option<P>) {
        let mut ended = Vec::new();
        {
            let mut registry = recover_lock(&self.shared.registry);
            let retire = match registry.slots.remove(context_id) {
                Some(Slot::Busy { retire }) => retire,
                // The entry is always Busy while a lease exists.
                Some(Slot::Idle { live, .. }) => {
                    ended.push(live);
                    true
                }
                None => true,
            };
            if let Some(live) = live {
                if retire || registry.closed {
                    ended.push(live);
                } else {
                    registry.slots.insert(
                        context_id.to_owned(),
                        Slot::Idle {
                            live,
                            since: Instant::now(),
                        },
                    );
                }
            }
            while registry.slots.len() > CAPACITY {
                let oldest = registry
                    .slots
                    .iter()
                    .filter_map(|(id, slot)| match slot {
                        Slot::Idle { since, .. } => Some((id.clone(), *since)),
                        Slot::Busy { .. } => None,
                    })
                    .min_by_key(|(_, since)| *since);
                let Some((id, _)) = oldest else { break };
                if let Some(Slot::Idle { live, .. }) = registry.slots.remove(&id) {
                    registry.retired.push(live);
                }
            }
            if !registry.closed {
                registry.retired.append(&mut ended);
                self.start_reaper();
                self.shared.changed.notify_all();
            }
        }
        // Closed: no reaper runs any more, so this thread ends what it returned.
        drop(ended);
    }

    /// Ends the context's process (its context is reset or closed): an idle one now, waiting for
    /// the teardown so the context's folders can be removed afterwards; a busy one when its turn
    /// returns it, without waiting.
    pub(crate) fn stop(&self, context_id: &str) {
        let live = {
            let mut registry = recover_lock(&self.shared.registry);
            match registry.slots.get_mut(context_id) {
                Some(Slot::Busy { retire }) => {
                    *retire = true;
                    None
                }
                Some(Slot::Idle { .. }) => match registry.slots.remove(context_id) {
                    Some(Slot::Idle { live, .. }) => Some(live),
                    _ => None,
                },
                None => None,
            }
        };
        drop(live);
    }

    /// Ends every process (workbench close): refuses later turns, ends the idle and retired
    /// processes in parallel while the reaper finishes what it is ending, then joins it, so the
    /// whole close takes one teardown bound. A process still busy ends when its turn returns it.
    /// Idempotent.
    pub(crate) fn close(&self) {
        let ending: Vec<P> = {
            let mut registry = recover_lock(&self.shared.registry);
            registry.closed = true;
            self.shared.changed.notify_all();
            let ids: Vec<String> = registry
                .slots
                .iter()
                .filter(|(_, slot)| matches!(slot, Slot::Idle { .. }))
                .map(|(id, _)| id.clone())
                .collect();
            let mut ending: Vec<P> = ids
                .into_iter()
                .filter_map(|id| match registry.slots.remove(&id) {
                    Some(Slot::Idle { live, .. }) => Some(live),
                    _ => None,
                })
                .collect();
            // Closed under this lock, so the reaper takes nothing more.
            ending.append(&mut registry.retired);
            ending
        };
        end_all(ending);
        if let Some(reaper) = recover_lock(&self.reaper).take()
            && reaper.join().is_err()
        {
            crate::diagnostics_log::warning(
                "agent.provider",
                "the provider process reaper stopped unexpectedly.",
            );
        }
    }

    /// Starts the reaper thread unless it runs. Called with the registry locked, so it starts at
    /// most once and never after close.
    fn start_reaper(&self) {
        let mut reaper = recover_lock(&self.reaper);
        if reaper.is_some() {
            return;
        }
        let shared = Arc::clone(&self.shared);
        match std::thread::Builder::new()
            .name("peer-provider-reaper".into())
            .spawn(move || reap(&shared))
        {
            Ok(handle) => *reaper = Some(handle),
            // Without a reaper idle processes stay until the cap, a reset or close ends them.
            Err(error) => crate::diagnostics_log::warning(
                "agent.provider",
                format_args!("the provider process reaper did not start: {error}"),
            ),
        }
    }

    /// Changes the idle limit (tests of the idle stop).
    #[cfg(test)]
    pub(in crate::agent) fn set_idle_limit(&self, limit: Duration) {
        recover_lock(&self.shared.registry).idle_limit = limit;
        self.shared.changed.notify_all();
    }

    /// How many contexts hold a live or starting process.
    #[cfg(test)]
    pub(in crate::agent) fn live_count(&self) -> usize {
        recover_lock(&self.shared.registry).slots.len()
    }
}

/// The reaper: ends retired processes and idle ones past the limit, until close.
fn reap<P: ContextProcess>(shared: &Shared<P>) {
    let mut registry = recover_lock(&shared.registry);
    loop {
        if registry.closed {
            return;
        }
        let now = Instant::now();
        let limit = registry.idle_limit;
        let expired: Vec<String> = registry
            .slots
            .iter()
            .filter(|(_, slot)| matches!(slot, Slot::Idle { since, .. } if now.duration_since(*since) >= limit))
            .map(|(id, _)| id.clone())
            .collect();
        let mut ending = std::mem::take(&mut registry.retired);
        for id in expired {
            if let Some(Slot::Idle { live, .. }) = registry.slots.remove(&id) {
                ending.push(live);
            }
        }
        if !ending.is_empty() {
            drop(registry);
            end_all(ending);
            registry = recover_lock(&shared.registry);
            continue;
        }
        let next = registry
            .slots
            .values()
            .filter_map(|slot| match slot {
                Slot::Idle { since, .. } => Some((*since + limit).saturating_duration_since(now)),
                Slot::Busy { .. } => None,
            })
            .min()
            .unwrap_or(limit);
        registry = shared
            .changed
            .wait_timeout(registry, next.max(Duration::from_millis(10)))
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .0;
    }
}

/// Ends `processes` in parallel, so ending several takes one teardown bound.
fn end_all<P: ContextProcess>(processes: Vec<P>) {
    std::thread::scope(|scope| {
        for live in processes {
            scope.spawn(move || drop(live));
        }
    });
}
