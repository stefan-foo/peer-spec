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
use super::{AgentConfiguration, AgentModel, AgentSetup, ProviderKind, ProviderStatus};
use crate::change_feed::ChangeFeed;
use crate::execution::{self, Lane, recover_lock};
use crate::{Cancellation, ChangeKind, Workbench, WorkbenchError};
use std::collections::HashMap;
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

/// A complete setup is visible to windows. Before then the same aggregate retains any
/// single-provider checks while the rest of the first catalog is collected.
#[derive(Default)]
struct Slot {
    launch: Launch,
    waiters: Vec<Waker>,
    setup: AgentSetup,
    complete: bool,
    configuration_read: u64,
    providers: HashMap<ProviderKind, ProviderReads>,
}

/// A sign-in changes only the status. Its newer status can coexist with the models of
/// an earlier discovery that subsequently finishes.
#[derive(Default)]
struct ProviderReads {
    status: u64,
    models: u64,
}

impl Slot {
    fn configuration(&mut self, read: u64, configuration: Option<AgentConfiguration>) {
        if read >= self.configuration_read {
            self.setup.configuration = configuration;
            self.configuration_read = read;
        }
    }

    fn observe(&mut self, read: u64, status: &ProviderStatus, models: Option<&[AgentModel]>) {
        let previous = self.providers.entry(status.provider).or_default();
        // A first sign-in can supply its own status before its full discovery supplies models.
        // A re-read by that same operation keeps the authoritative sign-in result.
        if read > previous.status {
            super::replace_status(&mut self.setup, status);
            previous.status = read;
        }
        if let Some(models) = models
            && read > previous.models
        {
            super::replace_models(&mut self.setup, status.provider, models);
            previous.models = read;
        }
    }
}

/// Launch ownership is independent of the latest published setup: a manual refresh can
/// finish first, but shutdown must still cancel and join the actual launch.
#[derive(Default)]
enum Launch {
    #[default]
    NotStarted,
    Scheduled(u64),
    Running(Cancellation),
    Finished,
}

impl LatestDiscovery {
    /// Returns only settled metadata; preference reads never wait while holding the writer.
    pub(crate) fn models(&self) -> Vec<AgentModel> {
        let slot = recover_lock(&self.slot);
        if slot.complete {
            slot.setup.models.clone()
        } else {
            Vec::new()
        }
    }

    /// Samples a read's order before taking its settings snapshot or starting a provider.
    pub(super) fn next_read(&self) -> u64 {
        super::providers::model_reads::next_read()
    }

    fn schedule(&self) {
        let mut slot = recover_lock(&self.slot);
        if matches!(slot.launch, Launch::NotStarted) && !slot.complete {
            slot.launch = Launch::Scheduled(self.next_read());
        }
    }

    fn begin(&self) -> Option<(Cancellation, u64)> {
        let mut slot = recover_lock(&self.slot);
        let read = match slot.launch {
            Launch::Scheduled(read) => read,
            Launch::NotStarted if !slot.complete => self.next_read(),
            _ => return None,
        };
        let cancellation = Cancellation::new();
        slot.launch = Launch::Running(cancellation.clone());
        Some((cancellation, read))
    }

    /// Publishes a complete catalog, retaining newer observations of individual providers.
    /// The initiating window gets the same merged result that other windows adopt.
    pub(super) fn record(
        &self,
        read: u64,
        providers: Vec<(ProviderStatus, Vec<AgentModel>)>,
        configuration: Option<AgentConfiguration>,
        changes: &ChangeFeed,
    ) -> AgentSetup {
        let (setup, waiters) = {
            let mut slot = recover_lock(&self.slot);
            for (status, models) in providers {
                slot.observe(read, &status, Some(&models));
            }
            slot.configuration(read, configuration);
            slot.complete = true;
            (slot.setup.clone(), std::mem::take(&mut slot.waiters))
        };
        for waiter in waiters {
            waiter.wake();
        }
        changes.publish(ChangeKind::AgentSetupChanged {});
        setup
    }

    /// Check again observes the status, models and configuration. Sign-in observes only the
    /// status. Return the accepted status and whether the caller must supply a first full setup.
    pub(super) fn update(
        &self,
        read: u64,
        status: ProviderStatus,
        catalog: Option<(Vec<AgentModel>, Option<AgentConfiguration>)>,
        changes: &ChangeFeed,
    ) -> (ProviderStatus, bool) {
        let mut slot = recover_lock(&self.slot);
        if let Some((models, configuration)) = catalog {
            slot.observe(read, &status, Some(&models));
            slot.configuration(read, configuration);
        } else {
            slot.observe(read, &status, None);
        }
        let accepted = slot
            .setup
            .providers
            .iter()
            .find(|entry| entry.provider == status.provider)
            .expect("a checked provider has an observation")
            .clone();
        let complete = slot.complete;
        let needs_setup =
            !complete && !matches!(slot.launch, Launch::Scheduled(_) | Launch::Running(_));
        drop(slot);
        if complete {
            changes.publish(ChangeKind::AgentSetupChanged {});
        }
        (accepted, needs_setup)
    }

    #[cfg(test)]
    pub(super) fn record_test_models(&self, models: Vec<AgentModel>, changes: &ChangeFeed) {
        let mut slot = recover_lock(&self.slot);
        slot.setup.models = models;
        slot.complete = true;
        drop(slot);
        changes.publish(ChangeKind::AgentSetupChanged {});
    }

    /// Cancels the launch even when a manual refresh has already supplied a full setup.
    pub(super) fn cancel(&self) {
        let mut slot = recover_lock(&self.slot);
        match &slot.launch {
            Launch::Running(cancellation) => cancellation.cancel(),
            Launch::Scheduled(_) => {
                slot.launch = Launch::Finished;
                let waiters = std::mem::take(&mut slot.waiters);
                drop(slot);
                for waiter in waiters {
                    waiter.wake();
                }
            }
            Launch::NotStarted | Launch::Finished => {}
        }
    }

    /// Waits until no launch discovery runs, at most until `deadline`; `false` when it still runs.
    pub(super) fn wait_until_settled(&self, deadline: Instant) -> bool {
        let mut slot = recover_lock(&self.slot);
        while matches!(slot.launch, Launch::Running(_)) {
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

    /// Releases launch waiters and shutdown once the work exits, including cancellation or a
    /// discarded external job. A separately completed manual refresh survives a failed launch.
    fn finish_launch(&self) {
        let waiters = {
            let mut slot = recover_lock(&self.slot);
            slot.launch = Launch::Finished;
            std::mem::take(&mut slot.waiters)
        };
        self.settled.notify_all();
        for waiter in waiters {
            waiter.wake();
        }
    }

    fn poll_settled(&self, context: &mut Context<'_>) -> Poll<Option<AgentSetup>> {
        let mut slot = recover_lock(&self.slot);
        if slot.complete {
            return Poll::Ready(Some(slot.setup.clone()));
        }
        match slot.launch {
            Launch::NotStarted | Launch::Finished => Poll::Ready(None),
            Launch::Scheduled(_) | Launch::Running(_) => {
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
        self.0.latest_discovery.finish_launch();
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
        let launch = self
            .agents
            .latest_discovery
            .begin()
            .map(|(cancellation, read)| {
                let workbench = Workbench {
                    core: Arc::clone(&self.core),
                    agents: Arc::clone(&self.agents),
                    scheduling: self.scheduling.shared(),
                    data_directory: self.data_directory.clone(),
                };
                (
                    cancellation,
                    read,
                    Unsettled(Arc::clone(&self.agents)),
                    workbench,
                )
            });
        async move {
            let Some((cancellation, read, unsettled, workbench)) = launch else {
                return Ok(());
            };
            execution::submit(Lane::External, cancellation, move |cancellation| {
                let _unsettled = unsettled;
                workbench.discover_agent_read(read, &cancellation).map(drop)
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
