//! Optional collaboration capability (REQ-043). SQLite owns the choice; this runtime owns
//! generation-scoped admission and every registered collaboration resource. No provider is used.
//! Lock order: transition → gate. Transitions serialize startup, teardown and preference commits;
//! the gate is released before stopping a component or acquiring the SQLite writer.
use super::persistence::{read_capability, write_capability};
use crate::change_feed::ChangeFeed;
use crate::execution::recover_lock;
use crate::{ChangeKind, Workbench, WorkbenchError};
use std::collections::BTreeMap;
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex, Weak};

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

/// Ownership of one guest enrollment/data group. Shutdown closes even a socket in TLS setup;
/// transport checks the token between bounded calls. No connection survives deactivation.
pub struct CollaborationConnectionScope {
    sockets: Arc<GuestSockets>,
    pub(crate) registration: Arc<CollaborationRegistration>,
}

/// Socket clones are shutdown handles only, never used to send or receive.
struct GuestSockets(Mutex<Vec<TcpStream>>);

impl CollaborationComponent for GuestSockets {
    fn stop(&self) -> Result<(), CollaborationFailure> {
        for socket in recover_lock(&self.0).drain(..) {
            let _ = socket.shutdown(Shutdown::Both);
        }
        Ok(())
    }
}

impl CollaborationConnectionScope {
    /// Explicit Join/reconnect ownership. A fresh scope requires an enabled installation.
    pub fn new(workbench: &Workbench) -> Result<Arc<Self>, CollaborationGateError> {
        let sockets = Arc::new(GuestSockets(Mutex::new(Vec::new())));
        let registration = Arc::new(workbench.register_collaboration_component(sockets.clone())?);
        Ok(Arc::new(Self {
            sockets,
            registration,
        }))
    }

    pub(crate) fn track(&self, socket: &TcpStream) -> std::io::Result<()> {
        let owned = socket.try_clone()?;
        self.registration
            .with_active(|| {
                let mut sockets = recover_lock(&self.sockets.0);
                if sockets.len() >= 4 {
                    return Err(std::io::ErrorKind::OutOfMemory.into());
                }
                sockets.push(owned);
                Ok(())
            })
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::ConnectionAborted))?
    }

    /// Ends the pending join or connected group without changing the persisted capability.
    pub fn stop(&self) {
        self.registration.stop();
    }
}

impl Drop for CollaborationConnectionScope {
    fn drop(&mut self) {
        self.registration.stop();
    }
}

/// A bounded discovery resource whose shutdown runs independently of its interface handle.
pub(crate) trait CollaborationResource: Send {
    fn shutdown(&mut self) -> Result<(), CollaborationFailure>;
}

/// Mutable resource slot. The lifecycle retains ownership until shutdown is confirmed.
struct ResourceSlot<T: CollaborationResource>(Mutex<Option<T>>);

impl<T: CollaborationResource> CollaborationComponent for ResourceSlot<T> {
    fn stop(&self) -> Result<(), CollaborationFailure> {
        let mut slot = recover_lock(&self.0);
        if let Some(resource) = slot.as_mut() {
            resource.shutdown()?;
        }
        *slot = None;
        Ok(())
    }
}

/// Registration before bounded discovery startup; polling is serialized with resource shutdown.
pub(crate) struct RegisteredResource<T: CollaborationResource> {
    slot: Arc<ResourceSlot<T>>,
    registration: Arc<CollaborationRegistration>,
}

impl<T: CollaborationResource + 'static> RegisteredResource<T> {
    pub(crate) fn start<E: From<CollaborationGateError>>(
        workbench: &Workbench,
        start: impl FnOnce() -> Result<T, E>,
    ) -> Result<Self, E> {
        let slot = Arc::new(ResourceSlot(Mutex::new(None)));
        workbench.start_collaboration_component(slot.clone(), |registration| {
            *recover_lock(&slot.0) = Some(start()?);
            Ok(Self { slot, registration })
        })
    }

    /// Runs bounded I/O outside the gate, then checks the token before publishing its result.
    /// Disable fences first and waits for the resource lock before shutting down its worker.
    pub(crate) fn with<U, E: From<CollaborationGateError>>(
        &self,
        effect: impl FnOnce(&mut T) -> Result<U, E>,
    ) -> Result<U, E> {
        let mut slot = recover_lock(&self.slot.0);
        self.registration.with_active(|| ())?;
        let value = effect(slot.as_mut().ok_or(CollaborationGateError::Obsolete)?)?;
        self.registration.with_active(|| ())?;
        Ok(value)
    }

    pub(crate) fn stop(&self) {
        self.registration.stop();
    }
}

impl<T: CollaborationResource> Drop for RegisteredResource<T> {
    fn drop(&mut self) {
        self.registration.stop();
    }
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
    runtime: Weak<CollaborationRuntime>,
    id: u64,
    epoch: u64,
}

impl CollaborationRuntime {
    pub(crate) fn new(connection: &rusqlite::Connection, changes: Arc<ChangeFeed>) -> Self {
        let state = match read_capability(connection) {
            Ok(saved) => CollaborationState {
                phase: if saved.enabled {
                    CollaborationPhase::EnabledIdle
                } else {
                    CollaborationPhase::Disabled
                },
                generation: Some(saved.generation),
            },
            Err(error) => CollaborationState {
                phase: CollaborationPhase::Failed(error),
                generation: None,
            },
        };
        Self {
            transition: Mutex::new(()),
            gate: Mutex::new(Gate {
                state,
                epoch: 0,
                next_id: 0,
                components: BTreeMap::new(),
                failed_stops: Vec::new(),
                closed: false,
            }),
            changes,
        }
    }

    fn announce(&self, generation: Option<u64>) {
        self.changes
            .publish(ChangeKind::CollaborationChanged { generation });
    }

    fn snapshot(&self) -> CollaborationState {
        recover_lock(&self.gate).state.clone()
    }

    /// Fence first, drain ownership, then stop without the gate or writer. Retry failed stops
    /// before re-enabling. Must be called under `transition`.
    fn stop_components(&self) -> Result<(), CollaborationFailure> {
        let (components, exhausted) = {
            let mut gate = recover_lock(&self.gate);
            gate.state.phase = CollaborationPhase::ShuttingDown;
            let exhausted = match gate.epoch.checked_add(1) {
                Some(next) => {
                    gate.epoch = next;
                    false
                }
                None => true,
            };
            self.announce(gate.state.generation);
            let mut components = std::mem::take(&mut gate.failed_stops);
            components.extend(std::mem::take(&mut gate.components).into_values());
            (components, exhausted)
        };
        let mut failed = Vec::new();
        for component in components {
            if component.stop().is_err() {
                failed.push(component);
            }
        }
        let mut gate = recover_lock(&self.gate);
        gate.failed_stops = failed;
        if !gate.failed_stops.is_empty() {
            Err(CollaborationFailure::ComponentShutdown)
        } else if exhausted {
            Err(CollaborationFailure::GenerationExhausted)
        } else {
            Ok(())
        }
    }

    pub(crate) fn close(&self) {
        let _transition = recover_lock(&self.transition);
        if recover_lock(&self.gate).closed {
            return;
        }
        recover_lock(&self.gate).closed = true;
        let stopped = self.stop_components();
        recover_lock(&self.gate).state.phase = match stopped {
            Ok(()) => CollaborationPhase::Disabled,
            Err(error) => CollaborationPhase::Failed(error),
        };
        self.announce(self.snapshot().generation);
    }

    fn register(
        self: &Arc<Self>,
        component: Arc<dyn CollaborationComponent>,
    ) -> Result<CollaborationRegistration, CollaborationGateError> {
        let mut gate = recover_lock(&self.gate);
        if gate.closed
            || !matches!(
                gate.state.phase,
                CollaborationPhase::EnabledIdle | CollaborationPhase::Active
            )
        {
            return Err(CollaborationGateError::Inactive);
        }
        if gate.components.len() >= 1024 {
            return Err(CollaborationGateError::Full);
        }
        gate.next_id = gate
            .next_id
            .checked_add(1)
            .ok_or(CollaborationGateError::Full)?;
        let id = gate.next_id;
        gate.components.insert(id, component);
        gate.state.phase = CollaborationPhase::Active;
        self.announce(gate.state.generation);
        Ok(CollaborationRegistration {
            runtime: Arc::downgrade(self),
            id,
            epoch: gate.epoch,
        })
    }
}

impl CollaborationRegistration {
    /// Serializes a short local effect against deactivation. No blocking I/O, waits, component
    /// stop or lifecycle calls inside `effect`. Start work only here after registration; long
    /// workers re-check for each queued effect and are cancelled/joined by the component's stop.
    /// Source recovery already admitted outside collaboration continues through its own owner.
    pub fn with_active<T>(&self, effect: impl FnOnce() -> T) -> Result<T, CollaborationGateError> {
        let runtime = self
            .runtime
            .upgrade()
            .ok_or(CollaborationGateError::Obsolete)?;
        let gate = recover_lock(&runtime.gate);
        if gate.epoch != self.epoch || !gate.components.contains_key(&self.id) {
            return Err(CollaborationGateError::Obsolete);
        }
        if gate.closed
            || !matches!(
                gate.state.phase,
                CollaborationPhase::EnabledIdle | CollaborationPhase::Active
            )
        {
            return Err(CollaborationGateError::Inactive);
        }
        Ok(effect())
    }
}

impl CollaborationRegistration {
    /// Stops and unregisters a completed action. Not called from a worker the component joins.
    /// Idempotent after deactivation. Failed stops fence every remaining component.
    pub fn stop(&self) {
        let Some(runtime) = self.runtime.upgrade() else {
            return;
        };
        let _transition = recover_lock(&runtime.transition);
        let component = recover_lock(&runtime.gate).components.remove(&self.id);
        if let Some(component) = component {
            let failed = component.stop().is_err();
            let mut gate = recover_lock(&runtime.gate);
            if failed {
                gate.failed_stops.push(component);
                gate.state.phase =
                    CollaborationPhase::Failed(CollaborationFailure::ComponentShutdown);
            } else if gate.components.is_empty()
                && matches!(gate.state.phase, CollaborationPhase::Active)
            {
                gate.state.phase = CollaborationPhase::EnabledIdle;
            }
            drop(gate);
            if failed {
                let _ = runtime.stop_components();
                recover_lock(&runtime.gate).state.phase =
                    CollaborationPhase::Failed(CollaborationFailure::ComponentShutdown);
            }
            runtime.announce(runtime.snapshot().generation);
        }
    }
}

impl Workbench {
    /// Registers a component before its bounded startup, serialized with enable/disable.
    /// The initializer may bind/spawn but must not wait for peers. Workers carry the token and
    /// fence every admission and queued effect. On startup failure ownership is stopped/released.
    pub(crate) fn start_collaboration_component<T, E: From<CollaborationGateError>>(
        &self,
        component: Arc<dyn CollaborationComponent>,
        start: impl FnOnce(Arc<CollaborationRegistration>) -> Result<T, E>,
    ) -> Result<T, E> {
        let runtime = &self.core.collaboration;
        let transition = recover_lock(&runtime.transition);
        let token = Arc::new(runtime.register(component)?);
        let result = start(Arc::clone(&token));
        drop(transition);
        match result {
            Ok(value) => match token.with_active(|| ()) {
                Ok(()) => Ok(value),
                Err(error) => {
                    token.stop();
                    Err(error.into())
                }
            },
            Err(error) => {
                token.stop();
                Err(error)
            }
        }
    }
    /// Snapshot without provider discovery, identity creation or network activity.
    pub fn collaboration_state(&self) -> Result<CollaborationState, WorkbenchError> {
        if self.core.is_closed() {
            return Err(WorkbenchError::Closed("The workbench is closed.".into()));
        }
        Ok(self.core.collaboration.snapshot())
    }

    /// Fence/stop all collaboration before persisting either choice. A failed commit leaves the
    /// runtime fail-closed with a typed visible error; re-enable never replays or starts work.
    /// Run on the control lane. No writer is held while a component stops.
    pub fn set_collaboration_enabled(
        &self,
        enabled: bool,
    ) -> Result<CollaborationState, WorkbenchError> {
        let runtime = &self.core.collaboration;
        // Startup can be waiting for a bounded discovery-daemon reply under `transition`.
        // Fence callbacks immediately, before waiting for that startup to hand over ownership.
        if !enabled {
            let mut gate = recover_lock(&runtime.gate);
            if !gate.closed {
                gate.state.phase = CollaborationPhase::ShuttingDown;
                runtime.announce(gate.state.generation);
            }
        }
        let _transition = recover_lock(&runtime.transition);
        if self.core.is_closed() || recover_lock(&runtime.gate).closed {
            return Err(WorkbenchError::Closed("The workbench is closed.".into()));
        }
        if enabled
            && matches!(
                runtime.snapshot().phase,
                CollaborationPhase::EnabledIdle | CollaborationPhase::Active
            )
        {
            return Ok(runtime.snapshot());
        }
        let stopped = runtime.stop_components();
        let written = {
            let writer = self.writer()?;
            write_capability(&writer.store.connection, enabled && stopped.is_ok())
        };
        let mut gate = recover_lock(&runtime.gate);
        if let Ok(generation) = written {
            gate.state.generation = Some(generation);
        }
        gate.state.phase = match (stopped, written) {
            (_, Err(error)) | (Err(error), _) => CollaborationPhase::Failed(error),
            (Ok(()), Ok(_)) if enabled => CollaborationPhase::EnabledIdle,
            _ => CollaborationPhase::Disabled,
        };
        runtime.announce(gate.state.generation);
        Ok(gate.state.clone())
    }

    /// Register ownership before starting an explicit Share/Join/Resume/Recover action.
    /// Disabled/failed/closing runtimes refuse. Rejected resources must never have started.
    pub fn register_collaboration_component(
        &self,
        component: Arc<dyn CollaborationComponent>,
    ) -> Result<CollaborationRegistration, CollaborationGateError> {
        self.core.collaboration.register(component)
    }

    /// Read the stable installation namespace. Does not create/load any credential or key.
    pub fn collaboration_identity_namespace(
        &self,
    ) -> Result<super::identity::IdentityNamespace, WorkbenchError> {
        let writer = self.writer()?;
        read_capability(&writer.store.connection)
            .map(|saved| saved.namespace)
            .map_err(|_| {
                WorkbenchError::RecoveryRequired(
                    "The collaboration installation record is missing or invalid.".into(),
                )
            })
    }
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;
