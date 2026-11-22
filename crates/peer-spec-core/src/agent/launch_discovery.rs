//! The provider discovery an application launch starts and every interface window adopts
//! (SPEC-014 D12, overriding SPEC-008 REQ-057.5 for the desktop app).
//!
//! The host starts one discovery after the workbench opens ([`Workbench::discover_agent_at_launch`]),
//! on the external lane under a token that [`Workbench::close`] cancels. Close then waits, within
//! its own bound, until the discovery settled: a cancelled discovery's transport closes the
//! provider's stdin and kills its process tree within its teardown bound, so no provider child
//! outlives the quit. A window reads the latest
//! settled discovery, or waits for the running one without holding a lane thread, through
//! [`Workbench::latest_agent_setup`]. Opening a composer therefore never starts a second provider
//! process, and a window opened later reads the result. Every later discovery (Refresh models)
//! replaces the latest result, and a per-provider read (Check again, sign-in) replaces that
//! provider's facts in it; each change publishes [`ChangeKind::AgentSetupChanged`], so every
//! window adopts it. Rendering a view starts nothing; the result also fills the provider cache, as
//! any discovery does.
//!
//! Dependency direction: uses the execution lanes and the change feed; used by the workbench's
//! discovery, provider reads and close.
use super::AgentSetup;
use crate::change_feed::ChangeFeed;
use crate::execution::{self, Lane, recover_lock};
use crate::{Cancellation, ChangeKind, Workbench, WorkbenchError};
use std::future::Future;
use std::sync::{Arc, Condvar, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Instant;

/// The latest provider discovery of one workbench, shared by its interface windows.
///
/// Ownership: part of the agent runtime. Lifecycle: not started until a launch begins it (a host
/// that will start one first schedules it); running while the launch discovery runs; settled with
/// the latest setup afterwards. Invariant: waiters are registered only while it is scheduled or
/// runs and are all woken when it settles.
#[derive(Default)]
pub(crate) struct LatestDiscovery {
    slot: Mutex<Slot>,
    /// Signalled whenever the discovery settles, for [`Self::wait_until_settled`].
    settled: Condvar,
}

#[derive(Default)]
struct Slot {
    state: State,
    waiters: Vec<Waker>,
    /// Per-provider changes made while the launch discovery runs, applied to its setup when it
    /// settles with one, in the order they were made.
    queued: Vec<SetupChange>,
}

/// A change of the latest setup that replaces one provider's facts ([`LatestDiscovery::update`]).
type SetupChange = Box<dyn FnOnce(&mut AgentSetup) + Send>;

#[derive(Default)]
enum State {
    /// No discovery was started in this session.
    #[default]
    NotStarted,
    /// The host will start the launch discovery and has not yet: a window waits for it as it
    /// does for a running one, instead of finding nothing.
    Scheduled,
    /// The launch discovery runs under this token.
    Running(Cancellation),
    /// The latest discovery ended; `None` when the launch discovery produced no setup (it was
    /// cancelled or failed before asking the provider).
    Settled(Option<AgentSetup>),
}

impl LatestDiscovery {
    /// Returns only settled metadata; preference reads never wait while holding the writer.
    pub(crate) fn models(&self) -> Vec<super::AgentModel> {
        match &recover_lock(&self.slot).state {
            State::Settled(Some(setup)) => setup.models.clone(),
            _ => Vec::new(),
        }
    }
    /// Marks the launch discovery as one the host will start. Does nothing once a discovery was
    /// scheduled or started.
    fn schedule(&self) {
        let mut slot = recover_lock(&self.slot);
        if matches!(slot.state, State::NotStarted) {
            slot.state = State::Scheduled;
        }
    }

    /// Marks the launch discovery running and returns its token; `None` when a discovery already
    /// started, so a launch discovers once.
    fn begin(&self) -> Option<Cancellation> {
        let mut slot = recover_lock(&self.slot);
        if !matches!(slot.state, State::NotStarted | State::Scheduled) {
            return None;
        }
        let cancellation = Cancellation::new();
        slot.state = State::Running(cancellation.clone());
        Some(cancellation)
    }

    /// Records the setup of a finished discovery as the latest one and announces it on `changes`.
    pub(super) fn record(&self, setup: &AgentSetup, changes: &ChangeFeed) {
        self.settle(Some(setup.clone()), true);
        changes.publish(ChangeKind::AgentSetupChanged {});
    }

    /// Changes the latest setup with `change` (Check again and sign-in replace one provider's
    /// facts) and announces it on `changes`. While the launch discovery runs, the change waits and
    /// applies to its setup when it settles, which may have read the provider before the change.
    /// Returns the unconsumed change if there is no full setup yet. The caller can discover
    /// the missing providers and apply the facts it already has before publishing the setup.
    pub(super) fn update<F>(&self, change: F, changes: &ChangeFeed) -> Option<F>
    where
        F: FnOnce(&mut AgentSetup) + Send + 'static,
    {
        {
            let mut slot = recover_lock(&self.slot);
            match &mut slot.state {
                State::Scheduled | State::Running(_) => {
                    slot.queued.push(Box::new(change));
                    return None;
                }
                State::Settled(Some(setup)) => change(setup),
                State::NotStarted | State::Settled(None) => return Some(change),
            }
        }
        changes.publish(ChangeKind::AgentSetupChanged {});
        None
    }

    /// Cancels a running launch discovery (shutdown); a scheduled one never starts, so its
    /// waiting windows are released.
    pub(super) fn cancel(&self) {
        let scheduled = match &recover_lock(&self.slot).state {
            State::Running(cancellation) => {
                cancellation.cancel();
                false
            }
            State::Scheduled => true,
            State::NotStarted | State::Settled(_) => false,
        };
        if scheduled {
            self.settle(None, true);
        }
    }

    /// Waits until no launch discovery runs, at most until `deadline`; `false` when it still runs.
    pub(super) fn wait_until_settled(&self, deadline: Instant) -> bool {
        let mut slot = recover_lock(&self.slot);
        while matches!(slot.state, State::Running(_)) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return false;
            }
            slot = self
                .settled
                .wait_timeout(slot, remaining)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        true
    }

    /// Settles with `setup`; a missing setup replaces only a running launch discovery, never an
    /// earlier result.
    fn settle(&self, setup: Option<AgentSetup>, replace: bool) {
        let waiters = {
            let mut slot = recover_lock(&self.slot);
            if !replace && !matches!(slot.state, State::Running(_)) {
                return;
            }
            let queued = std::mem::take(&mut slot.queued);
            // Without a setup the queued changes have nothing to apply to; their callers already
            // returned the provider's status.
            let setup = setup.map(|mut setup| {
                for change in queued {
                    change(&mut setup);
                }
                setup
            });
            slot.state = State::Settled(setup);
            std::mem::take(&mut slot.waiters)
        };
        self.settled.notify_all();
        for waiter in waiters {
            waiter.wake();
        }
    }

    fn poll_settled(&self, context: &mut Context<'_>) -> Poll<Option<AgentSetup>> {
        let mut slot = recover_lock(&self.slot);
        match &slot.state {
            State::NotStarted => Poll::Ready(None),
            State::Settled(setup) => Poll::Ready(setup.clone()),
            State::Scheduled | State::Running(_) => {
                if !slot
                    .waiters
                    .iter()
                    .any(|waiter| waiter.will_wake(context.waker()))
                {
                    slot.waiters.push(context.waker().clone());
                }
                Poll::Pending
            }
        }
    }
}

/// Settles a launch discovery that ends without recording a setup, including a job the lane
/// discarded before it ran, so no window waits forever.
struct Unsettled(Arc<super::AgentRuntime>);

impl Drop for Unsettled {
    fn drop(&mut self) {
        self.0.latest_discovery.settle(None, false);
    }
}

impl Workbench {
    /// Announces that the host will start this launch's discovery ([`Self::discover_agent_at_launch`]).
    /// Until it starts, ends or the workbench closes, a window's [`Self::latest_agent_setup`] waits
    /// for it, so no window finds nothing in the moment between opening and starting. A host that
    /// never starts a launch discovery does not call this; its windows then find no setup at once.
    pub fn schedule_launch_discovery(&self) {
        self.agents.latest_discovery.schedule();
    }

    /// Starts this launch's provider model discovery (SPEC-014 D12) and returns the future that
    /// runs it on the external lane; the host spawns it once after the workbench opens. Only the
    /// first call discovers; later calls return a future that does nothing. The discovery is the
    /// one Refresh models runs (metadata only, never a turn), its result fills the provider cache,
    /// and [`Self::close`] cancels it. Fails only when the discovery fails outright (for example
    /// cancelled or closed); a provider that cannot start is a settled, unavailable setup.
    pub fn discover_agent_at_launch(
        &self,
    ) -> impl Future<Output = Result<(), WorkbenchError>> + Send + 'static {
        let launch = self.agents.latest_discovery.begin().map(|cancellation| {
            let workbench = Workbench {
                core: Arc::clone(&self.core),
                agents: Arc::clone(&self.agents),
                scheduling: self.scheduling.shared(),
                data_directory: self.data_directory.clone(),
            };
            (cancellation, Unsettled(Arc::clone(&self.agents)), workbench)
        });
        async move {
            let Some((cancellation, unsettled, workbench)) = launch else {
                return Ok(());
            };
            execution::submit(Lane::External, cancellation, move |cancellation| {
                let _unsettled = unsettled;
                workbench
                    .discover_agent_with_cancellation(&cancellation)
                    .map(drop)
            })
            .await
        }
    }

    /// The latest provider discovery's setup for a window that opens: waits, without holding a
    /// lane thread, while the launch discovery runs, then returns its setup. `None` when no
    /// discovery ran in this session or the launch discovery produced no setup; the window then
    /// offers its manual discovery. Starts nothing.
    pub async fn latest_agent_setup(&self) -> Option<AgentSetup> {
        std::future::poll_fn(|context| self.agents.latest_discovery.poll_settled(context)).await
    }
}

#[cfg(test)]
#[path = "launch_discovery_tests.rs"]
mod tests;
