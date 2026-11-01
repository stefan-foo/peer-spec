//! Finding and joining a shared specification, and starting a replica's live link.
//!
//! Nearby browsing runs only while the Join sheet is open ([`Workbench::start_nearby_browse`]
//! to [`Workbench::stop_nearby_browse`]). A join runs [`guest::join`] on its own thread, never on
//! an execution lane; after admission it remembers the host key, closes the admission's group and
//! starts the replica link. Genesis registers a fresh replica; verified event or checkpoint receipt
//! reopens a retained replica and completes its explicit rejoin without replaying Genesis.
use super::binding;
use super::outbox::Follower;
use super::runtime::{Live, LiveStatus, PresenceIdentities};
use super::sink::Sink;
use crate::collaboration::activity;
use crate::collaboration::discovery::{Browser, DiscoveredSession, InterfacePolicy, JoinModeHint};
use crate::collaboration::enrollment::{DenyReason, DisplayName};
use crate::collaboration::guest::{self, JoinError, JoinRequest, JoinTimings, ReplicaLink};
use crate::collaboration::identity::{DeviceIdentity, KeyPin};
use crate::collaboration::invitation::Invitation;
use crate::collaboration::lifecycle::CollaborationPhase;
use crate::collaboration::pairing::JoinMode;
use crate::collaboration::persistence::SqliteTrustStore;
use crate::collaboration::protocol::control::ErrorCategory;
use crate::collaboration::protocol::scalar::WireUuid;
use crate::collaboration::share::LinkTarget;
use crate::collaboration::trust::{KnownHosts, KnownHostsStore};
use crate::execution::recover_lock;
use crate::{Workbench, WorkbenchError};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// A listing found nearby while the Join sheet is open. Untrusted: pairing proves the host.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct NearbyShare {
    /// The session to pass in [`JoinTarget::Nearby`].
    pub session: String,
    /// The listing's label.
    pub title: String,
    pub host_name: String,
    /// The listing's join mode hint; the host's offer is authoritative and may not be weaker.
    pub join_mode: NearbyJoinMode,
    /// This device already paired with the host of this session.
    pub known_host: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum NearbyJoinMode {
    /// A first-time pairing compares a code on both screens.
    Secured,
    /// The host admits without a code.
    Open,
}

/// What to join.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum JoinTarget {
    /// A listing of [`Workbench::nearby_shares`]; the nearby search must still be running.
    Nearby { session: String },
    /// A pasted invitation link.
    Invitation { link: String },
}

/// The identity of one join in progress.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct JoinId(pub String);

/// Where a join is.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum JoinStatus {
    /// Connecting to the host and pairing.
    Connecting,
    /// A first-time Secured pairing: show this code; the person compares it with the host's
    /// screen and cancels the join when the codes differ.
    CompareCode {
        code: String,
    },
    /// Admitted; receiving the shared specification.
    WaitingForHost,
    Joined {
        specification_id: String,
    },
    Failed {
        reason: JoinFailure,
    },
}

/// Why a join failed. Reachability, pairing and admission stay apart (REQ-018.4).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum JoinFailure {
    /// Collaboration is off, or was turned off during the join.
    CollaborationOff,
    /// The device key could not be read or created.
    Identity,
    /// The host could not be reached.
    Unreachable,
    /// The host presented another key than the one this device remembers or the invitation
    /// names.
    HostKeyChanged,
    /// The host refused the request; `reason` is its typed refusal name.
    Refused {
        reason: String,
    },
    Declined,
    /// The request waited too long for the host person.
    Expired,
    /// The host offered a weaker join mode than promised.
    ModeDowngraded,
    /// The host broke the protocol.
    Protocol,
    /// Local storage failed.
    Storage,
    /// The person cancelled (also "Codes differ").
    Cancelled,
    /// The link ended before the specification arrived.
    Ended {
        reason: String,
    },
}

impl From<&JoinError> for JoinFailure {
    fn from(error: &JoinError) -> Self {
        match error {
            JoinError::Capability(_) => Self::CollaborationOff,
            JoinError::NoEndpoint | JoinError::Unreachable(_) => Self::Unreachable,
            JoinError::HostKeyChanged(_) => Self::HostKeyChanged,
            JoinError::Transport(
                crate::collaboration::transport::TransportError::PeerKeyRefused(_),
            ) => Self::HostKeyChanged,
            // No common protocol: this build or the host's is older (SPEC-033 D19). Shown as the
            // host's `IncompatibleProtocol` refusal, which asks the person to update.
            JoinError::Transport(
                crate::collaboration::transport::TransportError::Incompatible(_),
            ) => Self::Refused {
                reason: ErrorCategory::IncompatibleProtocol.as_str().into(),
            },
            JoinError::Transport(_) | JoinError::Protocol(_) | JoinError::Decode(_) => {
                Self::Protocol
            }
            JoinError::Denied(reason) => Self::Refused {
                reason: deny_name(*reason).into(),
            },
            JoinError::Refused(category) => Self::Refused {
                reason: category.as_str().into(),
            },
            JoinError::Declined => Self::Declined,
            JoinError::Expired => Self::Expired,
            JoinError::ModeDowngraded { .. } => Self::ModeDowngraded,
            JoinError::Pairing(_) | JoinError::Tls(_) => Self::Identity,
            JoinError::KnownHosts(_) => Self::Storage,
            JoinError::Cancelled => Self::Cancelled,
        }
    }
}

fn deny_name(reason: DenyReason) -> &'static str {
    reason.as_str()
}

/// How long a finished join's outcome stays readable after it was first read.
const FINISHED_JOIN_RETENTION: Duration = Duration::from_secs(120);

/// The most joins kept in memory, in progress or finished.
const MAX_JOINS: usize = 16;

/// One join's shared state: written by its thread and by the replica sink, read by status.
pub(crate) struct JoinSlot {
    status: Mutex<JoinStatus>,
    cancel: AtomicBool,
    /// The admitted session once the link started.
    session: Mutex<Option<WireUuid>>,
    thread: Mutex<Option<JoinHandle<()>>>,
    started: Instant,
    /// When the finished outcome (joined, failed or cancelled) was first read.
    outcome_read: Mutex<Option<Instant>>,
}

impl JoinSlot {
    fn new(started: Instant) -> Self {
        Self {
            status: Mutex::new(JoinStatus::Connecting),
            cancel: AtomicBool::new(false),
            session: Mutex::new(None),
            thread: Mutex::new(None),
            started,
            outcome_read: Mutex::new(None),
        }
    }

    /// The current status; reading a finished outcome the first time starts its retention.
    fn read(&self, now: Instant) -> JoinStatus {
        let status = recover_lock(&self.status).clone();
        if finished(&status) {
            recover_lock(&self.outcome_read).get_or_insert(now);
        }
        status
    }

    /// Finished, with its thread ended (and joined here).
    fn settled(&self) -> bool {
        if !finished(&recover_lock(&self.status)) {
            return false;
        }
        let mut thread = recover_lock(&self.thread);
        if thread.as_ref().is_some_and(|thread| !thread.is_finished()) {
            return false;
        }
        // The thread reports only through its slot, which already holds the outcome.
        if let Some(finished) = thread.take() {
            let _outcome = finished.join();
        }
        true
    }

    fn set(&self, status: JoinStatus) {
        let mut current = recover_lock(&self.status);
        // A finished join keeps its outcome.
        if !matches!(
            *current,
            JoinStatus::Joined { .. } | JoinStatus::Failed { .. }
        ) {
            *current = status;
        }
    }

    pub(super) fn joined(&self, specification_id: String) {
        self.set(JoinStatus::Joined { specification_id });
    }

    /// Whether authenticated receipt may still complete this join and reopen its replica.
    pub(super) fn receiving(&self) -> bool {
        !self.cancel.load(Ordering::SeqCst)
            && matches!(*recover_lock(&self.status), JoinStatus::WaitingForHost)
    }

    pub(super) fn ended(&self, reason: ErrorCategory) {
        self.set(JoinStatus::Failed {
            reason: JoinFailure::Ended {
                reason: reason.as_str().into(),
            },
        });
    }

    fn fail(&self, reason: JoinFailure) {
        self.set(JoinStatus::Failed { reason });
    }
}

/// A join ended: joined, failed or cancelled.
fn finished(status: &JoinStatus) -> bool {
    matches!(
        status,
        JoinStatus::Joined { .. } | JoinStatus::Failed { .. }
    )
}

/// Drops settled joins whose outcome was read at least [`FINISHED_JOIN_RETENTION`] ago. To make
/// room for a new join at [`MAX_JOINS`], the oldest settled joins go first even if unread;
/// `false` when every kept join is still in progress.
fn prune_joins(joins: &mut HashMap<String, Arc<JoinSlot>>, now: Instant, room: bool) -> bool {
    joins.retain(|_, slot| {
        let expired = recover_lock(&slot.outcome_read)
            .is_some_and(|read| now.saturating_duration_since(read) >= FINISHED_JOIN_RETENTION);
        !(expired && slot.settled())
    });
    if !room || joins.len() < MAX_JOINS {
        return true;
    }
    let mut settled: Vec<_> = joins
        .iter()
        .filter(|(_, slot)| slot.settled())
        .map(|(id, slot)| (slot.started, id.clone()))
        .collect();
    settled.sort();
    for (_, id) in settled.into_iter().take(joins.len() + 1 - MAX_JOINS) {
        joins.remove(&id);
    }
    joins.len() < MAX_JOINS
}

fn storage(error: impl std::fmt::Display) -> WorkbenchError {
    WorkbenchError::Storage(error.to_string())
}

/// The remembered host keys, read in one short writer section.
fn known_hosts(workbench: &Workbench) -> Result<KnownHosts, WorkbenchError> {
    let state = workbench.writer()?;
    let transaction = rusqlite::Transaction::new_unchecked(
        &state.store.connection,
        rusqlite::TransactionBehavior::Deferred,
    )?;
    SqliteTrustStore::new(&transaction).hosts().map_err(storage)
}

fn remember_host(
    workbench: &Workbench,
    host: KeyPin,
    label: &str,
    session: WireUuid,
) -> Result<(), WorkbenchError> {
    let state = workbench.writer()?;
    let transaction = rusqlite::Transaction::new_unchecked(
        &state.store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    SqliteTrustStore::new(&transaction)
        .remember_host(host, label, session)
        .map_err(storage)?;
    transaction.commit()?;
    Ok(())
}

fn require_collaboration(workbench: &Workbench) -> Result<(), WorkbenchError> {
    match workbench.collaboration_state()?.phase {
        CollaborationPhase::EnabledIdle | CollaborationPhase::Active => Ok(()),
        _ => Err(WorkbenchError::Unavailable(
            "Turn on Collaboration in Settings first.".into(),
        )),
    }
}

/// The user key of the data directory: created on the first Join (protocol §2.1).
pub(super) fn device_identity(
    workbench: &Workbench,
    create: bool,
) -> Result<DeviceIdentity, WorkbenchError> {
    let data_directory = workbench.data_directory();
    let identity = if create {
        Some(DeviceIdentity::load_or_create(data_directory))
    } else {
        DeviceIdentity::load(data_directory).transpose()
    };
    match identity {
        Some(Ok(identity)) => Ok(identity),
        Some(Err(error)) => Err(error.unavailable()),
        None => Err(WorkbenchError::Unavailable(
            "There is no collaboration key in this data directory; join the specification again."
                .into(),
        )),
    }
}

/// Starts the live link and outbox follower of a replica from its stored or admitted target and
/// replaces any earlier live entry of the session.
pub(super) fn start_live(
    workbench: &Workbench,
    identity: &DeviceIdentity,
    target: LinkTarget,
    join: Option<Arc<JoinSlot>>,
) -> Result<(), WorkbenchError> {
    let session = target.session;
    let host_pin = super::parse_host_pin(&target.host_pin)?;
    // Read once here, so presence names people from memory while the link runs.
    let (specification, members) = {
        let reads = workbench.core.reads()?;
        (
            binding::by_session(&reads, session)?.map(|binding| binding.specification_id),
            super::member_pins(&reads, session)?,
        )
    };
    let status = LiveStatus::new(
        PresenceIdentities {
            host_pin,
            own_member: target.member,
            own_pin: identity.pin(),
            members: Mutex::new(members),
        },
        specification,
    );
    let sink = Arc::new(Sink {
        core: Arc::clone(&workbench.core),
        target: target.clone(),
        status: Arc::clone(&status),
        join,
        materializing: Mutex::new(()),
    });
    let known = Mutex::new(known_hosts(workbench)?);
    let link = ReplicaLink::start(workbench, identity, target, &known, sink).map_err(|error| {
        WorkbenchError::Unavailable(format!("The share could not connect: {error}"))
    })?;
    let follower = match Follower::start(workbench, session, identity.pin()) {
        Ok(follower) => follower,
        Err(error) => {
            link.stop();
            return Err(error);
        }
    };
    let code = match super::watch_linked_code(workbench, session) {
        Ok(code) => code,
        Err(error) => {
            follower.stop();
            link.stop();
            return Err(error);
        }
    };
    let replaced = workbench.core.replicas().insert(
        session,
        Live {
            link,
            follower,
            status,
            code,
        },
    );
    if let Some(replaced) = replaced {
        replaced.stop();
    }
    // The first read may have run before the replica was live.
    workbench.core.replicas().refresh_code(session);
    seed_activity(workbench, session);
    Ok(())
}

/// Seeds the live replica's shared discussions and agent activity once from the store
/// (SPEC-018 design §6), under the writer so no run publication interleaves. A failure is
/// logged; the link's next refresh and the next run commit correct them.
fn seed_activity(workbench: &Workbench, session: WireUuid) {
    let seeded = (|| -> Result<(), WorkbenchError> {
        let state = workbench.core.writer()?;
        let connection = &state.store.connection;
        let replicas = workbench.core.replicas();
        let Some(status) = replicas.status(session) else {
            return Ok(());
        };
        status.set_shared_discussions(super::shared_discussions(connection, session)?);
        let mut version = None;
        for (run_id, conversation_id, waiting_for_owner) in activity::active_turns(connection)? {
            let turn = crate::collaboration::hosting::wire_id(&conversation_id).map(|discussion| {
                activity::Turn {
                    discussion,
                    waiting_for_owner,
                }
            });
            version = replicas
                .session_run_activity(session, &run_id, turn)
                .or(version);
        }
        let specification = status.specification.get().cloned();
        if let (Some(version), Some(specification_id)) = (version, specification) {
            state.publish(crate::ChangeKind::PresenceChanged {
                specification_id,
                version,
            })?;
        }
        Ok(())
    })();
    if let Err(error) = seeded {
        crate::diagnostics_log::warning(
            "replica",
            format_args!("The agent activity could not be read: {error}"),
        );
    }
}

/// The join thread: pairing and admission, then the replica link.
fn run_join(
    workbench: &Workbench,
    slot: &Arc<JoinSlot>,
    target: guest::JoinTarget,
    name: DisplayName,
) {
    let identity = match device_identity(workbench, true) {
        Ok(identity) => identity,
        Err(_) => return slot.fail(JoinFailure::Identity),
    };
    let known = match known_hosts(workbench) {
        Ok(known) => Mutex::new(known),
        Err(_) => return slot.fail(JoinFailure::Storage),
    };
    let request = JoinRequest {
        identity: &identity,
        name: &name,
        target: &target,
        timings: JoinTimings::default(),
    };
    let mut show_code = |code: crate::collaboration::pairing::ComparisonCode| {
        slot.set(JoinStatus::CompareCode {
            code: code.to_string(),
        });
    };
    let joined = match guest::join(workbench, request, &known, &mut show_code, &slot.cancel) {
        Ok(joined) => joined,
        Err(error) => return slot.fail(JoinFailure::from(&error)),
    };
    let link_target = joined.link_target();
    // The link opens its own group; the admission's group has done its work.
    joined.group.stop();
    drop(joined);
    let Ok(host) = KeyPin::parse(&link_target.host_pin) else {
        return slot.fail(JoinFailure::Protocol);
    };
    if remember_host(workbench, host, &link_target.host_name, link_target.session).is_err() {
        return slot.fail(JoinFailure::Storage);
    }
    slot.set(JoinStatus::WaitingForHost);
    *recover_lock(&slot.session) = Some(link_target.session);
    if slot.cancel.load(Ordering::SeqCst) {
        return slot.fail(JoinFailure::Cancelled);
    }
    let session = link_target.session;
    if start_live(workbench, &identity, link_target, Some(Arc::clone(slot))).is_err() {
        return slot.fail(JoinFailure::CollaborationOff);
    }
    // A cancel between the check above and the start found no live link to stop.
    if slot.cancel.load(Ordering::SeqCst)
        && let Err(error) = stop_unregistered(workbench, session)
    {
        crate::diagnostics_log::warning(
            "replica",
            format_args!("A cancelled join's link could not be stopped: {error}"),
        );
    }
}

/// Stops the live link of a cancelled join whose replica genesis has not registered yet; a
/// registered replica stays (the person leaves it instead).
fn stop_unregistered(workbench: &Workbench, session: WireUuid) -> Result<(), WorkbenchError> {
    let registered = binding::by_session(&*workbench.core.reads()?, session)?.is_some();
    if !registered && let Some(live) = workbench.core.replicas().remove(session) {
        live.stop();
    }
    Ok(())
}

/// Retained host sessions belong to this installation even while paused or ended. The session's
/// unique index makes this check independent of display names and network endpoint hints.
fn is_owned_share(
    connection: &rusqlite::Connection,
    session: WireUuid,
) -> Result<bool, WorkbenchError> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM shares WHERE session=?1)",
            [session.to_string()],
            |row| row.get(0),
        )
        .map_err(Into::into)
}

/// Lists only other installations' shares for every nearby entry point, including Home and menus.
fn joinable_nearby_shares(
    connection: &rusqlite::Connection,
    sessions: Vec<DiscoveredSession>,
) -> Result<Vec<NearbyShare>, WorkbenchError> {
    let mut shares = Vec::new();
    for listing in sessions {
        if is_owned_share(connection, listing.session_id)? {
            continue;
        }
        let known_host = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM known_hosts WHERE last_session_id=?1)",
            [listing.session_id.to_string()],
            |row| row.get(0),
        )?;
        shares.push(NearbyShare {
            session: listing.session_id.to_string(),
            title: listing.label.as_str().to_owned(),
            host_name: listing.host.as_str().to_owned(),
            join_mode: match listing.join_mode_hint {
                JoinModeHint::Secured => NearbyJoinMode::Secured,
                JoinModeHint::Open => NearbyJoinMode::Open,
            },
            known_host,
        });
    }
    Ok(shares)
}

const OWN_SHARE_MESSAGE: &str =
    "You already host this specification. Open your local specification instead of joining it.";

impl Workbench {
    /// Starts looking for nearby shared specifications while the Join sheet is open. Requires
    /// Collaboration; starting again while it runs does nothing.
    pub fn start_nearby_browse(&self) -> Result<(), WorkbenchError> {
        require_collaboration(self)?;
        let mut nearby = recover_lock(&self.core.replicas().nearby);
        if nearby.is_none() {
            *nearby = Some(
                Browser::start(self, &InterfacePolicy::automatic())
                    .map_err(|error| WorkbenchError::Unavailable(error.to_string()))?,
            );
        }
        Ok(())
    }

    /// Other installations' listings found so far; empty when the nearby search is not running.
    pub fn nearby_shares(&self) -> Result<Vec<NearbyShare>, WorkbenchError> {
        let sessions = {
            let mut nearby = recover_lock(&self.core.replicas().nearby);
            let Some(browser) = nearby.as_mut() else {
                return Ok(Vec::new());
            };
            browser
                .poll(Duration::ZERO)
                .and_then(|_| browser.sessions())
                .map_err(|error| WorkbenchError::Unavailable(error.to_string()))?
        };
        let reads = self.core.reads()?;
        joinable_nearby_shares(&reads, sessions)
    }

    /// Ends the nearby search (the Join sheet closed).
    pub fn stop_nearby_browse(&self) -> Result<(), WorkbenchError> {
        let browser = recover_lock(&self.core.replicas().nearby).take();
        match browser {
            Some(browser) => browser
                .stop()
                .map_err(|error| WorkbenchError::Unavailable(error.to_string())),
            None => Ok(()),
        }
    }

    /// Starts joining a shared specification on its own thread and returns at once; follow it
    /// with [`Self::join_status`]. `display_name` is the name the host sees. A nearby target must
    /// be a current listing; an invitation must decode and be unexpired. This installation's
    /// own session or host key is refused before a join thread or network connection starts.
    pub fn begin_join(
        &self,
        target: JoinTarget,
        display_name: String,
    ) -> Result<JoinId, WorkbenchError> {
        require_collaboration(self)?;
        let name = DisplayName::new(display_name.trim()).map_err(|_| {
            WorkbenchError::InvalidInput("Enter a name of at most 128 bytes.".into())
        })?;
        let target = match target {
            JoinTarget::Invitation { link } => {
                let invitation = Invitation::decode(link.trim()).map_err(|error| {
                    WorkbenchError::InvalidInput(format!(
                        "This invitation link is invalid: {error}"
                    ))
                })?;
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |elapsed| elapsed.as_millis() as u64);
                invitation.check_unexpired(now).map_err(|_| {
                    WorkbenchError::Conflict("This invitation link has expired.".into())
                })?;
                if is_owned_share(&*self.core.reads()?, invitation.session)?
                    || self
                        .own_key_pin()?
                        .is_some_and(|pin| pin == invitation.host.to_string())
                {
                    return Err(WorkbenchError::Conflict(OWN_SHARE_MESSAGE.into()));
                }
                guest::JoinTarget::Invitation(invitation)
            }
            JoinTarget::Nearby { session } => {
                let session = WireUuid::parse(&session)
                    .map_err(|_| WorkbenchError::InvalidInput("Unknown nearby share.".into()))?;
                if is_owned_share(&*self.core.reads()?, session)? {
                    return Err(WorkbenchError::Conflict(OWN_SHARE_MESSAGE.into()));
                }
                let listing = {
                    let nearby = recover_lock(&self.core.replicas().nearby);
                    let browser = nearby.as_ref().ok_or_else(|| {
                        WorkbenchError::Unavailable("The nearby search is not running.".into())
                    })?;
                    browser
                        .sessions()
                        .map_err(|error| WorkbenchError::Unavailable(error.to_string()))?
                        .into_iter()
                        .find(|listing| listing.session_id == session)
                        .ok_or_else(|| {
                            WorkbenchError::Unavailable("This share is no longer nearby.".into())
                        })?
                };
                guest::JoinTarget::Discovered {
                    session,
                    endpoints: listing.endpoints,
                    mode_hint: Some(match listing.join_mode_hint {
                        JoinModeHint::Secured => JoinMode::Secured,
                        JoinModeHint::Open => JoinMode::Open,
                    }),
                }
            }
        };
        let mut joins = recover_lock(&self.core.replicas().joins);
        if !prune_joins(&mut joins, Instant::now(), true) {
            return Err(WorkbenchError::Limit(
                "Too many joins are in progress. Wait for one to finish or cancel it.".into(),
            ));
        }
        let id = JoinId(uuid::Uuid::new_v4().to_string());
        let slot = Arc::new(JoinSlot::new(Instant::now()));
        let handle = self.thread_handle();
        let thread_slot = Arc::clone(&slot);
        let thread = std::thread::Builder::new()
            .name("peerspec-replica-join".into())
            .spawn(move || run_join(&handle, &thread_slot, target, name))
            .map_err(|error| WorkbenchError::Io(format!("The join could not start: {error}")))?;
        *recover_lock(&slot.thread) = Some(thread);
        joins.insert(id.0.clone(), slot);
        Ok(id)
    }

    /// The current state of a join. A finished join stays readable for
    /// [`FINISHED_JOIN_RETENTION`] after its outcome was first read, then it is unknown.
    pub fn join_status(&self, id: &JoinId) -> Result<JoinStatus, WorkbenchError> {
        let now = Instant::now();
        let mut joins = recover_lock(&self.core.replicas().joins);
        prune_joins(&mut joins, now, false);
        joins
            .get(&id.0)
            .map(|slot| slot.read(now))
            .ok_or_else(|| WorkbenchError::Unavailable("This join is unknown.".into()))
    }

    /// Cancels a join (also "Codes differ"). After admission it stops the started link; a join
    /// that already completed is not undone (use [`Self::leave_share`]).
    pub fn cancel_join(&self, id: &JoinId) -> Result<(), WorkbenchError> {
        let slot = recover_lock(&self.core.replicas().joins)
            .get(&id.0)
            .cloned()
            .ok_or_else(|| WorkbenchError::Unavailable("This join is unknown.".into()))?;
        slot.cancel.store(true, Ordering::SeqCst);
        if matches!(*recover_lock(&slot.status), JoinStatus::Joined { .. }) {
            return Ok(());
        }
        slot.fail(JoinFailure::Cancelled);
        let session = *recover_lock(&slot.session);
        match session {
            Some(session) => stop_unregistered(self, session),
            None => Ok(()),
        }
    }
}

/// Reads the stored target and identity, then starts the live link (reconnect).
pub(super) fn reconnect(workbench: &Workbench, target: LinkTarget) -> Result<(), WorkbenchError> {
    require_collaboration(workbench)?;
    let identity = device_identity(workbench, false)?;
    start_live(workbench, &identity, target, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collaboration::discovery::{DisplayIdentity, SessionLabel};
    use crate::collaboration::invitation::{EndpointHint, InvitationBook};

    #[test]
    fn rejoining_a_removed_replica_uses_verified_receipt_and_preserves_its_history() {
        use crate::collaboration::protocol::events::{
            Actor, EventKind, EventRecord, KnownEventKind,
        };
        use crate::collaboration::protocol::hello::ProtocolVersion;
        use crate::collaboration::protocol::scalar::{Sequence, Sha256Digest};
        use crate::collaboration::share::{
            GenesisBody, LinkState, MemberAdmittedBody, ReplicaFailure, ReplicaSink,
            SourceRevisionBody,
        };

        for scenario in [
            "checkpoint",
            "new records",
            "cancelled",
            "ended",
            "missing folder",
        ] {
            let fixture = Fixture::new();
            let app = fixture.app();
            let target = LinkTarget {
                session: WireUuid(uuid::Uuid::new_v4()),
                epoch: WireUuid(uuid::Uuid::new_v4()),
                member: WireUuid(uuid::Uuid::new_v4()),
                host_pin: KeyPin::from([1; 32]).to_string(),
                host_name: "Host".into(),
                data_address: "127.0.0.1:1".parse().unwrap(),
                role: "viewer".into(),
            };
            let status = LiveStatus::new(
                PresenceIdentities {
                    host_pin: KeyPin::from([1; 32]),
                    own_member: target.member,
                    own_pin: KeyPin::from([2; 32]),
                    members: Mutex::new(HashMap::new()),
                },
                None,
            );
            let first = Arc::new(JoinSlot::new(Instant::now()));
            first.set(JoinStatus::WaitingForHost);
            let sink = Sink {
                core: Arc::clone(&app.core),
                target: target.clone(),
                status,
                join: Some(Arc::clone(&first)),
                materializing: Mutex::new(()),
            };
            let record = |seq: u64, prev_hash, kind, body: serde_json::Value| EventRecord {
                v: ProtocolVersion,
                session: target.session,
                epoch: target.epoch,
                seq: Sequence(seq),
                event_id: WireUuid(uuid::Uuid::new_v4()),
                prev_hash,
                kind: EventKind::Known(kind),
                actor: Actor::Host,
                recorded_at_ms: Sequence(1_000 + seq),
                body: body.as_object().unwrap().clone(),
            };
            let genesis = record(
                0,
                Sha256Digest::ZERO,
                KnownEventKind::Genesis,
                serde_json::to_value(GenesisBody {
                    specification_title: "Plan".into(),
                    specification_folder: "shared-plan".into(),
                    project_label: "Host project".into(),
                    host_pin: target.host_pin.clone(),
                    host_label: "Host".into(),
                    repository_identity: Some("a".repeat(40)),
                })
                .unwrap(),
            );
            let files = if matches!(scenario, "checkpoint" | "new records") {
                let bytes = b"# Retained\n";
                let digest = crate::files::digest(bytes);
                app.core.objects().install(&digest, bytes).unwrap();
                vec![crate::collaboration::share::ManifestFile {
                    relative_path: "README.md".into(),
                    digest,
                    size: bytes.len() as u64,
                }]
            } else {
                Vec::new()
            };
            let manifest = record(
                1,
                genesis.chain_digest().unwrap(),
                KnownEventKind::SourceRevisionPublished,
                serde_json::to_value(SourceRevisionBody {
                    files,
                    proposal: None,
                    agent: None,
                })
                .unwrap(),
            );
            sink.apply(&[genesis.clone()]).unwrap();
            assert!(matches!(
                first.read(Instant::now()),
                JoinStatus::Joined { .. }
            ));
            sink.apply(&[genesis.clone()]).unwrap();
            sink.apply(&[manifest.clone()]).unwrap();
            let retained = binding::by_session(&app.core.reads().unwrap(), target.session)
                .unwrap()
                .unwrap();
            assert_eq!(
                first.read(Instant::now()),
                JoinStatus::Joined {
                    specification_id: retained.specification_id.clone()
                }
            );
            assert!(
                binding::linked_checkout(&app.core.reads().unwrap(), &retained.specification_id)
                    .unwrap()
                    .is_none()
            );

            let generation = app
                .core
                .catalog()
                .projects
                .iter()
                .find(|project| project.id == retained.project_id)
                .unwrap()
                .catalog_generation;
            app.remove_project(&retained.project_id, generation)
                .unwrap();
            binding::set_state(
                &app.core.writer().unwrap().store.connection,
                target.session,
                super::super::ReplicaState::Paused,
            )
            .unwrap();
            let retry = Arc::new(JoinSlot::new(Instant::now()));
            retry.set(JoinStatus::WaitingForHost);
            let retry_sink = Sink {
                core: Arc::clone(&app.core),
                target: target.clone(),
                status: LiveStatus::new(
                    PresenceIdentities {
                        host_pin: KeyPin::from([1; 32]),
                        own_member: target.member,
                        own_pin: KeyPin::from([2; 32]),
                        members: Mutex::new(HashMap::new()),
                    },
                    Some(retained.specification_id.clone()),
                ),
                join: Some(Arc::clone(&retry)),
                materializing: Mutex::new(()),
            };
            assert_eq!(retry_sink.last_applied().unwrap().0, Sequence(1));
            retry_sink.link_state(LinkState::Connected);
            retry_sink.apply(&[]).unwrap();
            retry_sink.apply(&[genesis]).unwrap();
            assert_eq!(retry_sink.last_applied().unwrap().0, Sequence(1));
            assert_eq!(retry.read(Instant::now()), JoinStatus::WaitingForHost);
            assert!(
                !app.core
                    .catalog()
                    .projects
                    .iter()
                    .any(|project| project.id == retained.project_id)
            );
            let mut forged = manifest.clone();
            forged.event_id = WireUuid(uuid::Uuid::new_v4());
            assert_eq!(retry_sink.apply(&[forged]), Err(ReplicaFailure::Diverged));
            assert!(
                !app.core
                    .catalog()
                    .projects
                    .iter()
                    .any(|project| project.id == retained.project_id)
            );
            let admitted = record(
                2,
                manifest.chain_digest().unwrap(),
                KnownEventKind::MemberAdmitted,
                serde_json::to_value(MemberAdmittedBody {
                    member: target.member,
                    pin: KeyPin::from([2; 32]).to_string(),
                    label: "Guest".into(),
                    role: "viewer".into(),
                })
                .unwrap(),
            );
            if scenario == "cancelled" {
                retry.cancel.store(true, Ordering::SeqCst);
                retry.fail(JoinFailure::Cancelled);
            } else if scenario == "ended" {
                retry.ended(ErrorCategory::Revoked);
            } else if scenario == "missing folder" {
                let folder = crate::collaboration::replica::materialize::replica_root(
                    app.core.directory(),
                    target.session,
                );
                let moved = folder.with_extension("moved");
                std::fs::rename(&folder, &moved).unwrap();
                assert!(retry_sink.apply(&[manifest.clone()]).is_err());
                assert_eq!(retry.read(Instant::now()), JoinStatus::WaitingForHost);
                assert!(
                    !app.core
                        .catalog()
                        .projects
                        .iter()
                        .any(|project| project.id == retained.project_id)
                );
                std::fs::rename(&moved, &folder).unwrap();
            }
            let received = if scenario == "new records" {
                admitted
            } else {
                manifest
            };
            retry_sink.apply(&[received]).unwrap();

            assert_eq!(
                retry_sink.last_applied().unwrap().0,
                Sequence(if scenario == "new records" { 2 } else { 1 })
            );
            let reopened = app
                .core
                .catalog()
                .projects
                .iter()
                .any(|project| project.id == retained.project_id);
            if matches!(scenario, "cancelled" | "ended") {
                assert!(!reopened, "{scenario}");
                assert!(matches!(
                    retry.read(Instant::now()),
                    JoinStatus::Failed { .. }
                ));
            } else {
                assert!(reopened, "{scenario}");
                assert_eq!(
                    retry.read(Instant::now()),
                    JoinStatus::Joined {
                        specification_id: retained.specification_id.clone()
                    }
                );
                let after = binding::by_session(&app.core.reads().unwrap(), target.session)
                    .unwrap()
                    .unwrap();
                assert_eq!(after.specification_id, retained.specification_id);
                assert_eq!(after.project_id, retained.project_id);
                if matches!(scenario, "checkpoint" | "new records") {
                    assert_eq!(after.state, super::super::ReplicaState::Active);
                    let row = app
                        .core
                        .catalog()
                        .projects
                        .iter()
                        .find(|project| project.id == after.project_id)
                        .unwrap()
                        .clone();
                    assert_eq!(row.trust, crate::ProjectTrust::Trusted);
                    let path = crate::collaboration::replica::materialize::replica_root(
                        app.core.directory(),
                        target.session,
                    )
                    .join("shared-plan/README.md");
                    assert_eq!(std::fs::read(path).unwrap(), b"# Retained\n");
                } else {
                    assert_eq!(after.state, super::super::ReplicaState::Joining);
                }
            }
        }
    }

    /// A real store with a retained host session; no listener or nearby browse is started.
    struct Fixture {
        root: std::path::PathBuf,
        app: Option<Workbench>,
        session: WireUuid,
    }

    impl Fixture {
        fn new() -> Self {
            let root = crate::test_support::non_repository_temp_dir()
                .join(format!("peer-self-join-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(root.join("spec")).unwrap();
            std::fs::write(root.join("spec/README.md"), "# Plan\n").unwrap();
            let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
            let specification = app
                .open_specification(root.join("spec").to_str().unwrap())
                .unwrap();
            app.set_collaboration_enabled(true).unwrap();
            let session = WireUuid(uuid::Uuid::new_v4());
            app.core.writer().unwrap().store.connection.execute(
                "INSERT INTO shares(specification_id,session,epoch,general_access,auto_apply,join_mode,enrollment_port,data_port,started_at_ms,state,disclosed_after_ordinal)
                 VALUES(?1,?2,?3,'nearby',0,'secured',47000,47001,0,'paused',0)",
                rusqlite::params![specification.id, session.to_string(), uuid::Uuid::new_v4().to_string()],
            ).unwrap();
            Self {
                root,
                app: Some(app),
                session,
            }
        }

        fn app(&self) -> &Workbench {
            self.app.as_ref().unwrap()
        }

        fn invitation(&self, session: WireUuid, host: KeyPin) -> Invitation {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64;
            InvitationBook::new()
                .unwrap()
                .issue(
                    session,
                    WireUuid(uuid::Uuid::new_v4()),
                    JoinMode::Secured,
                    host,
                    vec![EndpointHint::new("127.0.0.1:47000".parse().unwrap()).unwrap()],
                    now,
                )
                .unwrap()
        }

        fn assert_no_join_side_effects(&self) {
            assert!(recover_lock(&self.app().core.replicas().joins).is_empty());
            let reads = self.app().core.reads().unwrap();
            for table in ["known_hosts", "share_members", "replica_bindings"] {
                let count: i64 = reads
                    .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                        row.get(0)
                    })
                    .unwrap();
                assert_eq!(count, 0, "self-joining changed {table}");
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            if let Some(app) = self.app.take() {
                let _ = app.close();
            }
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn listing(session_id: WireUuid) -> DiscoveredSession {
        DiscoveredSession {
            instance: format!("{session_id}"),
            label: SessionLabel::sanitize("Plan").unwrap(),
            session_id,
            host: DisplayIdentity::sanitize("Alex").unwrap(),
            protocol_major: crate::collaboration::protocol::hello::PROTOCOL_MAJOR,
            join_mode_hint: JoinModeHint::Secured,
            endpoints: vec!["127.0.0.1:47000".parse().unwrap()],
        }
    }

    #[test]
    fn nearby_choices_exclude_own_active_paused_and_ended_sessions_but_keep_namesakes() {
        let fixture = Fixture::new();
        let foreign = WireUuid(uuid::Uuid::new_v4());
        for state in ["active", "paused", "ended"] {
            fixture
                .app()
                .core
                .writer()
                .unwrap()
                .store
                .connection
                .execute("UPDATE shares SET state=?1", [state])
                .unwrap();
            let reads = fixture.app().core.reads().unwrap();
            let choices =
                joinable_nearby_shares(&reads, vec![listing(fixture.session), listing(foreign)])
                    .unwrap();
            assert_eq!(choices.len(), 1);
            assert_eq!(choices[0].session, foreign.to_string());
            assert_eq!(choices[0].title, "Plan");
            assert_eq!(choices[0].host_name, "Alex");
            assert!(!choices[0].known_host);
        }
    }

    #[test]
    fn own_nearby_and_invitation_targets_are_refused_before_starting_a_join() {
        let fixture = Fixture::new();
        let invitation = fixture.invitation(fixture.session, DeviceIdentity::ephemeral().pin());
        for target in [
            JoinTarget::Nearby {
                session: fixture.session.to_string(),
            },
            JoinTarget::Invitation {
                link: invitation.encode(),
            },
        ] {
            let error = fixture
                .app()
                .begin_join(target, "Alex".into())
                .unwrap_err();
            assert!(
                matches!(error, WorkbenchError::Conflict(ref message) if message == OWN_SHARE_MESSAGE)
            );
            fixture.assert_no_join_side_effects();
        }
    }

    #[test]
    fn own_host_key_is_refused_even_when_the_invitation_names_another_session() {
        let fixture = Fixture::new();
        let identity = DeviceIdentity::load_or_create(fixture.app().data_directory()).unwrap();
        let invitation = fixture.invitation(WireUuid(uuid::Uuid::new_v4()), identity.pin());
        let error = fixture
            .app()
            .begin_join(
                JoinTarget::Invitation {
                    link: invitation.encode(),
                },
                "Alex".into(),
            )
            .unwrap_err();
        assert!(
            matches!(error, WorkbenchError::Conflict(ref message) if message == OWN_SHARE_MESSAGE)
        );
        fixture.assert_no_join_side_effects();
    }

    fn slot(
        joins: &mut HashMap<String, Arc<JoinSlot>>,
        started: Instant,
        status: JoinStatus,
    ) -> String {
        let slot = JoinSlot::new(started);
        *recover_lock(&slot.status) = status;
        let id = uuid::Uuid::new_v4().to_string();
        joins.insert(id.clone(), Arc::new(slot));
        id
    }

    #[test]
    fn a_finished_join_is_kept_until_two_minutes_after_its_outcome_was_read() {
        let start = Instant::now();
        let mut joins = HashMap::new();
        let failed = JoinStatus::Failed {
            reason: JoinFailure::Cancelled,
        };
        let unread = slot(&mut joins, start, failed.clone());
        let read = slot(&mut joins, start, failed);
        let running = slot(&mut joins, start, JoinStatus::Connecting);
        joins[&read].read(start);
        joins[&running].read(start);

        prune_joins(&mut joins, start + Duration::from_secs(119), false);
        assert_eq!(joins.len(), 3);
        prune_joins(&mut joins, start + FINISHED_JOIN_RETENTION, false);
        assert!(!joins.contains_key(&read));
        assert!(joins.contains_key(&unread) && joins.contains_key(&running));
    }

    #[test]
    fn the_map_is_capped_by_dropping_the_oldest_finished_joins() {
        let start = Instant::now();
        let mut joins = HashMap::new();
        let oldest = slot(
            &mut joins,
            start,
            JoinStatus::Joined {
                specification_id: "s".into(),
            },
        );
        for index in 1..MAX_JOINS {
            slot(
                &mut joins,
                start + Duration::from_secs(index as u64),
                JoinStatus::Connecting,
            );
        }
        assert!(prune_joins(&mut joins, start, true));
        assert_eq!(joins.len(), MAX_JOINS - 1);
        assert!(!joins.contains_key(&oldest));

        slot(&mut joins, start, JoinStatus::Connecting);
        // Every join is in progress: no room.
        assert!(!prune_joins(&mut joins, start, true));
        assert_eq!(joins.len(), MAX_JOINS);
    }

    /// A link whose end the binding recorded releases its live entry: the follower and the link
    /// leave the collaboration lifecycle without Leave, so no thread keeps running for it.
    #[test]
    fn an_ended_link_releases_its_live_replica() {
        use crate::collaboration::host::{HostConfig, HostSession, HostTimings};
        use crate::collaboration::test_fixture::{FakeAuthority, Installation};
        use crate::collaboration::trust::{KnownPeople, MemberRole};

        let host_installation = Installation::new();
        let authority = Arc::new(FakeAuthority::new());
        let host = HostSession::start(
            &host_installation,
            &DeviceIdentity::ephemeral(),
            Arc::new(Mutex::new(KnownPeople::new())),
            authority.clone(),
            HostConfig {
                session: authority.session,
                epoch: authority.epoch,
                mode: JoinMode::Open,
                host_name: DisplayName::new("Alice").unwrap(),
                interfaces: vec![std::net::IpAddr::from([127, 0, 0, 1])],
                enrollment_port: 0,
                data_port: 0,
                timings: HostTimings::default(),
            },
        )
        .unwrap();
        authority.set_notifier(host.commit_notifier());
        let app = Installation::new();
        let identity = device_identity(&app, true).unwrap();
        let name = DisplayName::new("Bob").unwrap();
        let target = guest::JoinTarget::Discovered {
            session: host.session(),
            endpoints: host.enrollment_addresses().to_vec(),
            mode_hint: None,
        };
        let joined = std::thread::scope(|scope| {
            let joining = scope.spawn(|| {
                guest::join(
                    &app,
                    JoinRequest {
                        identity: &identity,
                        name: &name,
                        target: &target,
                        timings: JoinTimings::default(),
                    },
                    &Mutex::new(KnownHosts::new()),
                    &mut |_| {},
                    &AtomicBool::new(false),
                )
            });
            let request = wait_until(|| host.pending().pop());
            host.admit(request.id, MemberRole::Viewer).unwrap();
            joining.join().unwrap().unwrap()
        });
        let mut target = joined.link_target();
        joined.group.stop();
        drop(joined);
        // Another authority epoch: the host refuses the attach with NotAdmitted, which ends the
        // link at once.
        target.epoch = WireUuid(uuid::Uuid::new_v4());
        let session = target.session;
        start_live(&app, &identity, target, None).unwrap();

        wait_until(|| (!app.core.replicas().any_live()).then_some(()));
        assert!(!app.core.replicas().is_running(session));
        // The released entry stops after its removal; then no component of it is registered.
        wait_until(|| {
            (app.collaboration_state().unwrap().phase == CollaborationPhase::EnabledIdle)
                .then_some(())
        });
        host.stop().unwrap();
    }

    fn wait_until<T>(mut probe: impl FnMut() -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(value) = probe() {
                return value;
            }
            assert!(Instant::now() < deadline, "condition not reached");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// SPEC-033 D19: a host on an older build is refused in Hello, and the join fails as the
    /// host's `IncompatibleProtocol` refusal, the text that asks the person to update.
    #[test]
    fn excerpt_share_an_older_peer_fails_the_join_as_incompatible() {
        use crate::collaboration::protocol::hello::Incompatible;
        use crate::collaboration::transport::TransportError;
        let failure = JoinFailure::from(&JoinError::Transport(TransportError::Incompatible(
            Incompatible::NoCommonMinor,
        )));
        assert_eq!(
            failure,
            JoinFailure::Refused {
                reason: "IncompatibleProtocol".into()
            }
        );
    }
}
