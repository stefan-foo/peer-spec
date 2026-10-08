//! Optional collaboration capability (REQ-043). SQLite owns the choice; this runtime owns
//! generation-scoped admission and every registered collaboration resource. No provider is used.
//! Lock order: transition → gate; neither is held across component shutdown or the SQLite writer.
use super::persistence::{read_capability, write_capability};
use crate::change_feed::ChangeFeed;
use crate::execution::recover_lock;
use crate::{ChangeKind, Workbench, WorkbenchError};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// Visible fail-closed reasons. Error messages never include identity or received content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CollaborationFailure {
    MissingStoredState,
    InvalidStoredState,
    PreferenceWrite,
    GenerationExhausted,
    ComponentShutdown,
}

/// Capability phase; only EnabledIdle and Active admit collaboration work.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CollaborationPhase {
    Disabled,
    EnabledIdle,
    Active,
    ShuttingDown,
    Failed(CollaborationFailure),
}

/// Installation-local snapshot. Missing/invalid persisted state has no known generation.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CollaborationState {
    pub phase: CollaborationPhase,
    pub generation: Option<u64>,
}

/// Why a registration or callback was not admitted. Nothing has been started or applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollaborationGateError {
    Inactive,
    Obsolete,
    Full,
}

/// A collaboration-owned listener, session, browser, connection, retry or Follow subscription.
/// Register before starting it. `stop` must cancel all owned work, discard queued sends/grants,
/// end hosting/leave guests and join its workers within its own bound. It must not wait for peers,
/// re-enter this lifecycle or cancel local source recovery. A security commit/fence failure is
/// returned only after networking is closed. The runtime retains failed handles for a stop retry.
pub trait CollaborationComponent: Send + Sync {
    fn stop(&self) -> Result<(), CollaborationFailure>;
}

/// Process-local gate and ownership registry, shared by all Workbench handles. SQLite's exclusive
/// data-directory lock prevents a second process/runtime from using this installation concurrently.
pub(crate) struct CollaborationRuntime {
    transition: Mutex<()>,
    gate: Mutex<Gate>,
    changes: Arc<ChangeFeed>,
}

/// Mutable capability under the gate; callbacks hold it only for bounded local effects.
struct Gate {
    state: CollaborationState,
    epoch: u64,
    next_id: u64,
    components: BTreeMap<u64, Arc<dyn CollaborationComponent>>,
    failed_stops: Vec<Arc<dyn CollaborationComponent>>,
    closed: bool,
}

/// Registration and callback token. Call `stop` when the explicit action finishes; dropping
/// a token does not release runtime ownership, so forgotten handles still stop on disable.
/// Every ingress,
/// egress and admission effect must go through `with_active`; cloning a raw generation is not
/// authorization. Deactivation invalidates tokens before calling any component's stop.
pub struct CollaborationRegistration {
    runtime: Arc<CollaborationRuntime>,
    id: u64,
    epoch: u64,
}

impl CollaborationRuntime {
    pub(crate) fn new(connection: &rusqlite::Connection, changes: Arc<ChangeFeed>) -> Self {
        let state = match read_capability(connection) {
            Ok(saved) => CollaborationState { phase: if saved.enabled { CollaborationPhase::EnabledIdle } else { CollaborationPhase::Disabled }, generation: Some(saved.generation) },
            Err(error) => CollaborationState { phase: CollaborationPhase::Failed(error), generation: None },
        };
        Self { transition: Mutex::new(()), gate: Mutex::new(Gate { state, epoch: 0, next_id: 0, components: BTreeMap::new(), failed_stops: Vec::new(), closed: false }), changes }
    }

    fn announce(&self) { self.changes.publish(ChangeKind::CollaborationChanged); }

    fn snapshot(&self) -> CollaborationState { recover_lock(&self.gate).state.clone() }

    /// Fence first, drain ownership, then stop without the gate or writer. Retry failed stops
    /// before re-enabling. Must be called under `transition`.
    fn stop_components(&self) -> Result<(), CollaborationFailure> {
        let components = {
            let mut gate = recover_lock(&self.gate);
            gate.epoch = gate.epoch.checked_add(1).ok_or(CollaborationFailure::GenerationExhausted)?;
            gate.state.phase = CollaborationPhase::ShuttingDown;
            self.announce();
            let mut components = std::mem::take(&mut gate.failed_stops);
            components.extend(std::mem::take(&mut gate.components).into_values());
            components
        };
        let mut failed = Vec::new();
        for component in components {
            if component.stop().is_err() { failed.push(component); }
        }
        let mut gate = recover_lock(&self.gate);
        gate.failed_stops = failed;
        if gate.failed_stops.is_empty() { Ok(()) } else { Err(CollaborationFailure::ComponentShutdown) }
    }

    pub(crate) fn close(&self) {
        let _transition = recover_lock(&self.transition);
        recover_lock(&self.gate).closed = true;
        let stopped = self.stop_components();
        recover_lock(&self.gate).state.phase = match stopped { Ok(()) => CollaborationPhase::Disabled, Err(error) => CollaborationPhase::Failed(error) };
        self.announce();
    }

    fn register(self: &Arc<Self>, component: Arc<dyn CollaborationComponent>) -> Result<CollaborationRegistration, CollaborationGateError> {
        let mut gate = recover_lock(&self.gate);
        if gate.closed || !matches!(gate.state.phase, CollaborationPhase::EnabledIdle | CollaborationPhase::Active) { return Err(CollaborationGateError::Inactive); }
        if gate.components.len() >= 1024 { return Err(CollaborationGateError::Full); }
        gate.next_id = gate.next_id.checked_add(1).ok_or(CollaborationGateError::Full)?;
        let id = gate.next_id;
        gate.components.insert(id, component);
        gate.state.phase = CollaborationPhase::Active;
        self.announce();
        Ok(CollaborationRegistration { runtime: Arc::clone(self), id, epoch: gate.epoch })
    }
}

impl CollaborationRegistration {
    /// Serializes a short local effect against deactivation. No blocking I/O, waits, component
    /// stop or lifecycle calls inside `effect`. Start work only here after registration; long
    /// workers re-check for each queued effect and are cancelled/joined by the component's stop.
    /// Source recovery already admitted outside collaboration continues through its own owner.
    pub fn with_active<T>(&self, effect: impl FnOnce() -> T) -> Result<T, CollaborationGateError> {
        let gate = recover_lock(&self.runtime.gate);
        if gate.epoch != self.epoch || !gate.components.contains_key(&self.id) { return Err(CollaborationGateError::Obsolete); }
        if gate.closed || !matches!(gate.state.phase, CollaborationPhase::EnabledIdle | CollaborationPhase::Active) { return Err(CollaborationGateError::Inactive); }
        Ok(effect())
    }
}

impl CollaborationRegistration {
    /// Stops and unregisters a completed action. Not called from a worker the component joins.
    /// Idempotent after deactivation. Failed stops fence every remaining component.
    pub fn stop(&self) {
        let _transition = recover_lock(&self.runtime.transition);
        let component = recover_lock(&self.runtime.gate).components.remove(&self.id);
        if let Some(component) = component {
            let failed = component.stop().is_err();
            let mut gate = recover_lock(&self.runtime.gate);
            if failed {
                gate.failed_stops.push(component);
                gate.state.phase = CollaborationPhase::Failed(CollaborationFailure::ComponentShutdown);
            } else if gate.components.is_empty() && matches!(gate.state.phase, CollaborationPhase::Active) {
                gate.state.phase = CollaborationPhase::EnabledIdle;
            }
            drop(gate);
            if failed {
                let _ = self.runtime.stop_components();
                recover_lock(&self.runtime.gate).state.phase = CollaborationPhase::Failed(CollaborationFailure::ComponentShutdown);
            }
            self.runtime.announce();
        }
    }
}

impl Workbench {
    /// Snapshot without provider discovery, identity creation or network activity.
    pub fn collaboration_state(&self) -> Result<CollaborationState, WorkbenchError> {
        if self.core.is_closed() { return Err(WorkbenchError::Closed); }
        Ok(self.core.collaboration.snapshot())
    }

    /// Fence/stop all collaboration before persisting either choice. A failed commit leaves the
    /// runtime fail-closed with a typed visible error; re-enable never replays or starts work.
    /// Run on the control lane. No writer is held while a component stops.
    pub fn set_collaboration_enabled(&self, enabled: bool) -> Result<CollaborationState, WorkbenchError> {
        let runtime = &self.core.collaboration;
        let _transition = recover_lock(&runtime.transition);
        if self.core.is_closed() || recover_lock(&runtime.gate).closed { return Err(WorkbenchError::Closed); }
        if enabled && matches!(runtime.snapshot().phase, CollaborationPhase::EnabledIdle | CollaborationPhase::Active) {
            return Ok(runtime.snapshot());
        }
        let stopped = runtime.stop_components();
        let written = {
            let writer = self.writer()?;
            write_capability(&writer.store.connection, enabled && stopped.is_ok())
        };
        let mut gate = recover_lock(&runtime.gate);
        if let Ok(generation) = written { gate.state.generation = Some(generation); }
        gate.state.phase = match (stopped, written) {
            (_, Err(error)) | (Err(error), _) => CollaborationPhase::Failed(error),
            (Ok(()), Ok(_)) if enabled => CollaborationPhase::EnabledIdle,
            _ => CollaborationPhase::Disabled,
        };
        runtime.announce();
        Ok(gate.state.clone())
    }

    /// Register ownership before starting an explicit Share/Join/Resume/Recover action.
    /// Disabled/failed/closing runtimes refuse. Rejected resources must never have started.
    pub fn register_collaboration_component(&self, component: Arc<dyn CollaborationComponent>) -> Result<CollaborationRegistration, CollaborationGateError> {
        self.core.collaboration.register(component)
    }

    /// Read the stable installation namespace. Does not create/load any credential or key.
    pub fn collaboration_identity_namespace(&self) -> Result<super::identity::IdentityNamespace, WorkbenchError> {
        let writer = self.writer()?;
        read_capability(&writer.store.connection).map(|saved| saved.namespace)
            .map_err(|_| WorkbenchError::RecoveryRequired("The collaboration installation record is missing or invalid.".into()))
    }
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;
