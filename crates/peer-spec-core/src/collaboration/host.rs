//! The host side of one shared session: enrollment and data listeners, pairing and admission,
//! connection groups, revocation and Stop sharing (SPEC-009 protocol §2.2–§2.8, §3, §7; D6, D9).
//!
//! [`HostSession::start`] binds an enrollment listener and a separate data listener on the
//! interface addresses the caller selected (loopback for tests); unspecified addresses
//! (`0.0.0.0`, `::`) are refused. One acceptor thread polls the non-blocking listeners and hands
//! each accepted socket to its own worker thread, at most [`MAX_ENROLLMENT_CONNECTIONS`] and
//! [`MAX_DATA_CONNECTIONS`] at a time; a socket beyond either bound is closed at once. Every
//! worker runs the blocking `transport` with a deadline on each socket operation, so a silent or
//! slow peer releases its slot at the preface deadline (5 s), the pairing step deadline or the
//! data idle deadline. The acceptor owns and joins its workers; [`HostSession::stop`] (and drop)
//! closes every socket and joins the acceptor, so no thread outlives the session.
//!
//! Enrollment (protocol §2.4): the enrollment listener accepts any proven key, but its
//! connections allow only pairing frames ([`ConnectionPath::Enrollment`]), so before admission
//! only pairing status is available. A request is refused with a typed [`DenyReason`] or offered;
//! after a verified reveal it is pending for the host person ([`HostSession::pending`]). At most
//! [`MAX_PENDING_REQUESTS`] requests are pending; more are refused with `PendingLimit`. In a
//! Secured session [`HostSession::admit`] is refused until the host app has taken the code for
//! display ([`HostSession::show_code`]) and the guest has sent `PairCodeShown`; an Open session
//! needs only Admit. A known person's key (D9) is admitted directly with the last role and
//! produces [`HostEvent::Joined`]; a known name on another key is refused (`NameConflict`) and
//! reported with [`HostEvent::NameConflictRefused`]. A key revoked in this session never takes
//! the known-person route again: it needs a fresh Admit (REQ-084.7).
//!
//! Data (protocol §3): the data listener completes a handshake only for current members' keys
//! ([`tls::data_listener_config`]). A control attach issues a fresh group token (only its HMAC
//! tag is kept); the object and presence attaches must present it with the same key within the
//! attach window. One group per member: a new control attach closes the old group's sockets.
//! When any path of a group ends, the group ends and its unsent control queue is discarded.
//! Membership is checked again for every received frame ([`HostSession::membership`] is the same
//! check for the future command lane).
//!
//! State ownership: all session state sits behind one mutex in [`Shared`]; no socket operation
//! runs while it is held except non-blocking `shutdown`. Lock order: session state, then known
//! people. Membership and known people live in memory only: schema 17 must persist members
//! (`member_id`, `key_pin`, role, label, admitted time, revoked flag), the session's
//! `membership_version`, admission outcomes by operation (for idempotent retry across restart)
//! and the schema-17 `known_people` adapter used in the same transaction as each admission,
//! revocation or Forget (durable session security transactions are still P2),
//! behind the authority restore fence (protocol §1, §2.7).
//!
//! Dependency direction: uses `transport`, `tls`, `identity`, `pairing`, `invitation`, `trust`,
//! `enrollment`, `group` and the codec.
use super::enrollment::{
    Admission, AdmissionResult, AdmissionState, DenyReason, DisplayName, PairCodeShown, PairDenied,
    PairOffer, PairRequest, PairReveal, PairState, PairStatus,
};
use super::group::{GroupAccepted, GroupAttach, GroupPath, GroupToken};
use super::identity::{DeviceIdentity, KeyPin};
use super::invitation::{
    EndpointHint, Invitation, InvitationBook, InvitationError, InvitationRefusal, InvitationTicket,
    MAX_ENDPOINT_HINTS,
};
use super::lifecycle::{
    CollaborationComponent, CollaborationFailure, CollaborationGateError, CollaborationRegistration,
};
use super::pairing::{ComparisonCode, JoinMode, Nonce, PairingExporter, PairingTranscript};
use super::protocol::ControlMessage;
use super::protocol::control::{ErrorCategory, ErrorMessage, Heartbeat, Retry};
use super::protocol::frame::{ConnectionPath, FrameKind, FrameLimits};
use super::protocol::hello::Hello;
use super::protocol::scalar::{Sequence, WireUuid};
use super::tls::{self, AdmittedKeys};
use super::transport::{self, FramedConnection, PREFACE_DEADLINE, TransportError};
use super::trust::{AdmissionRefusal, AdmissionRoute, KnownPeople, MemberRole, TrustStoreError};
use crate::Workbench;
use ring::hmac;
use ring::rand::SystemRandom;
use rustls::{ServerConfig, ServerConnection};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::io;
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Most pending pairing requests per session (protocol §2.4, §7).
pub const MAX_PENDING_REQUESTS: usize = 5;

/// Most simultaneous enrollment connections: the pending requests plus room for handshakes and
/// refusals. A socket beyond this bound is closed without a handshake.
// Provisional until P0 freezes the field tables (SPEC-009 D5).
pub const MAX_ENROLLMENT_CONNECTIONS: usize = 8;

/// Most simultaneous data connections: three per guest for four guests (five people per session,
/// protocol §7) plus room for a reconnecting group.
// Provisional until P0 freezes the field tables (SPEC-009 D5).
pub const MAX_DATA_CONNECTIONS: usize = 16;

/// Most selected interface addresses, equal to the invitation's endpoint-hint bound.
pub const MAX_INTERFACES: usize = MAX_ENDPOINT_HINTS;

/// Unsent control bytes queued per member (protocol §7).
pub const CONTROL_QUEUE_BYTES: usize = 1024 * 1024;

/// Most host events kept for the caller; the oldest is dropped beyond it.
const MAX_EVENTS: usize = 256;

/// Most admission outcomes remembered for idempotent retries; the oldest is dropped beyond it.
// Provisional until P0 freezes the field tables (SPEC-009 D5).
const MAX_OUTCOMES: usize = 64;

/// Interval at which the acceptor polls its non-blocking listeners when none had a connection.
const ACCEPT_POLL: Duration = Duration::from_millis(10);

/// Longest single blocking read of a worker that also watches for decisions, queued sends and
/// Stop, so each of them is seen within this time.
const POLL_SLICE: Duration = Duration::from_millis(20);

/// Deadline for sending one queued batch or one reply.
const SEND_DEADLINE: Duration = Duration::from_secs(5);

/// Time limits of a host session. [`Default`] gives the protocol's values; tests shorten them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostTimings {
    /// From accepting a socket until its TLS handshake and Hello are complete (protocol §3).
    pub preface: Duration,
    /// For each guest pairing message the host waits for (request, reveal).
    // Provisional until P0 freezes the field tables (SPEC-009 D5).
    pub pairing_step: Duration,
    /// Whole life of a pairing connection, including the wait for Admit (protocol §2.4).
    pub pairing_lifetime: Duration,
    /// How long a group token admits object and presence attaches (protocol §3).
    pub attach_window: Duration,
    /// A data connection with no frame from the guest for this long is closed; guests send a
    /// heartbeat every 2 seconds (protocol §6).
    // Provisional until P0 freezes the field tables (SPEC-009 D5).
    pub idle: Duration,
}

impl Default for HostTimings {
    fn default() -> Self {
        Self {
            preface: PREFACE_DEADLINE,
            pairing_step: Duration::from_secs(10),
            pairing_lifetime: Duration::from_secs(120),
            attach_window: super::group::GROUP_ATTACH_WINDOW,
            idle: Duration::from_secs(10),
        }
    }
}

/// What the host shares and where it listens.
#[derive(Debug, Clone)]
pub struct HostConfig {
    pub session: WireUuid,
    pub epoch: WireUuid,
    pub mode: JoinMode,
    /// The host display name sent in `PairOffer`.
    pub host_name: DisplayName,
    /// The selected interface addresses; both listeners bind each of them. Never unspecified.
    pub interfaces: Vec<IpAddr>,
    /// Enrollment port on every interface; 0 takes a free port on the first interface and
    /// reuses it on the others.
    pub enrollment_port: u16,
    /// Data port, chosen the same way.
    pub data_port: u16,
    pub timings: HostTimings,
}

/// Why a host session could not start or stopped uncleanly.
#[derive(Debug)]
pub enum HostError {
    /// The installation capability does not admit this action.
    Capability(CollaborationGateError),
    /// No interface address was selected.
    NoInterface,
    /// More than [`MAX_INTERFACES`] addresses were selected.
    TooManyInterfaces,
    /// An unspecified address (`0.0.0.0` or `::`) would expose every interface.
    UnspecifiedAddress(IpAddr),
    /// A listener could not be bound or configured.
    Bind {
        address: SocketAddr,
        error: io::Error,
    },
    /// A TLS configuration could not be built.
    Tls(rustls::Error),
    /// The system random generator failed.
    Random,
    /// A thread could not be started.
    Thread(io::Error),
    /// A session thread panicked; the session was stopped.
    ThreadPanicked,
    /// An invitation could not be issued.
    Invitation(InvitationError),
    /// The session has ended.
    Ended,
}

impl fmt::Display for HostError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Capability(_) => formatter.write_str("collaboration is not active"),
            Self::NoInterface => formatter.write_str("no network interface was selected"),
            Self::TooManyInterfaces => formatter.write_str("too many network interfaces"),
            Self::UnspecifiedAddress(address) => {
                write!(formatter, "{address} would listen on every interface")
            }
            Self::Bind { address, error } => {
                write!(formatter, "cannot listen on {address}: {error}")
            }
            Self::Tls(error) => write!(formatter, "TLS configuration failed: {error}"),
            Self::Random => formatter.write_str("the system random generator failed"),
            Self::Thread(error) => write!(formatter, "a session thread could not start: {error}"),
            Self::ThreadPanicked => formatter.write_str("a session thread failed"),
            Self::Invitation(error) => write!(formatter, "{error}"),
            Self::Ended => formatter.write_str("the session has ended"),
        }
    }
}

impl std::error::Error for HostError {}

impl From<CollaborationGateError> for HostError {
    fn from(error: CollaborationGateError) -> Self {
        Self::Capability(error)
    }
}

/// Identifies one pending pairing request within a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RequestId(u64);

/// How a pairing request arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    /// With an invitation secret.
    Invitation,
    /// Without one: a discovery listing or a manual address.
    Discovery,
}

/// A first-time pairing request waiting for the host person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRequest {
    pub id: RequestId,
    /// The presented display name, a label.
    pub label: String,
    /// The proven device key; shown as its fingerprint.
    pub pin: KeyPin,
    pub arrival: Arrival,
    /// Secured session: the comparison code must be shown on both screens before Admit.
    pub needs_code: bool,
    /// The host app has taken the code for display.
    pub host_code_shown: bool,
    /// The guest reported showing the code.
    pub guest_code_shown: bool,
}

/// A current member, as the host records it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberSummary {
    pub member: WireUuid,
    pub pin: KeyPin,
    pub label: String,
    pub role: MemberRole,
    /// A connection group is active.
    pub connected: bool,
}

/// A notice for the host app. Notices are bounded; the app re-reads [`HostSession::pending`] and
/// [`HostSession::members`] for the current state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostEvent {
    /// A request is ready for Admit or Decline (after its reveal was verified).
    RequestPending { request: RequestId },
    /// A pending request left without a decision (guest cancelled, disconnected or timed out).
    RequestWithdrawn { request: RequestId },
    /// A known person joined directly with the remembered role (D9).
    Joined {
        member: WireUuid,
        label: String,
        pin: KeyPin,
        role: MemberRole,
    },
    /// The host admitted a first-time device.
    Admitted {
        member: WireUuid,
        label: String,
        pin: KeyPin,
        role: MemberRole,
    },
    /// "Not the device you know as {known_label}": the request was refused (D9).
    NameConflictRefused {
        presented_label: String,
        presented_pin: KeyPin,
        known_label: String,
        known_pin: KeyPin,
    },
    /// A member's connection group became active.
    MemberConnected { member: WireUuid },
    /// A member's connection group ended.
    MemberDisconnected { member: WireUuid },
}

/// Why Admit, Decline or Show code was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdmitError {
    /// The request is not pending (decided, withdrawn or unknown).
    NotPending,
    /// Secured session: the code has not been shown on both screens yet.
    CodeNotShown,
    /// The session has no comparison code for this request (Open mode).
    NoCode,
    /// The known-people store refused the entry; nothing was admitted.
    KnownPeople(TrustStoreError),
    /// The session has ended.
    Ended,
}

impl fmt::Display for AdmitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotPending => formatter.write_str("the request is no longer pending"),
            Self::CodeNotShown => {
                formatter.write_str("the comparison code is not shown on both screens yet")
            }
            Self::NoCode => formatter.write_str("this request has no comparison code"),
            Self::KnownPeople(error) => write!(formatter, "{error}"),
            Self::Ended => formatter.write_str("the session has ended"),
        }
    }
}

impl std::error::Error for AdmitError {}

/// A member's current membership, checked for every command and object request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Membership {
    pub member: WireUuid,
    pub role: MemberRole,
    pub membership_version: Sequence,
}

/// Why a key has no current membership.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MembershipRefusal {
    SessionEnded,
    /// The key's membership was revoked in this session.
    Revoked,
    NotAdmitted,
}

impl MembershipRefusal {
    /// The failure category reported to the peer.
    pub fn category(self) -> ErrorCategory {
        match self {
            Self::SessionEnded => ErrorCategory::SessionEnded,
            Self::Revoked => ErrorCategory::Revoked,
            Self::NotAdmitted => ErrorCategory::NotAdmitted,
        }
    }
}

/// Why a control message was not queued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueError {
    /// The member is not a current member.
    NotMember,
    /// The member has no active connection group.
    NotConnected,
    /// The member's queue would exceed [`CONTROL_QUEUE_BYTES`].
    Full,
    /// The message does not fit the negotiated control limits.
    Encode(super::protocol::EncodeError),
}

/// One shared session's listeners, threads and admission state.
///
/// Dropping it stops the session like [`Self::stop`].
pub struct HostSession {
    shared: Arc<Shared>,
    registration: Arc<CollaborationRegistration>,
    enrollment_addresses: Vec<SocketAddr>,
    data_addresses: Vec<SocketAddr>,
}

impl fmt::Debug for HostSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HostSession")
            .field("session", &self.shared.session)
            .field("enrollment", &self.enrollment_addresses)
            .field("data", &self.data_addresses)
            .finish_non_exhaustive()
    }
}

impl HostSession {
    /// Registers ownership, then binds both listeners and starts the acceptor. Disabled
    /// installations refuse before binding. `known_people` is the P0 in-memory trust projection;
    /// persisted authority must not be supplied without the P0/P2 restore-fence proof.
    pub fn start(
        workbench: &Workbench,
        identity: &DeviceIdentity,
        known_people: Arc<Mutex<KnownPeople>>,
        config: HostConfig,
    ) -> Result<Self, HostError> {
        let component = Arc::new(HostShutdown {
            worker: Mutex::new(None),
        });
        workbench.start_collaboration_component(component.clone(), |registration| {
            Self::start_registered(identity, known_people, config, component, registration)
        })
    }

    fn start_registered(
        identity: &DeviceIdentity,
        known_people: Arc<Mutex<KnownPeople>>,
        config: HostConfig,
        component: Arc<HostShutdown>,
        registration: Arc<CollaborationRegistration>,
    ) -> Result<Self, HostError> {
        check_interfaces(&config.interfaces)?;
        let enrollment = bind_all(&config.interfaces, config.enrollment_port)?;
        let data = bind_all(&config.interfaces, config.data_port)?;
        let enrollment_addresses = local_addresses(&enrollment)?;
        let data_addresses = local_addresses(&data)?;
        let data_port = data_addresses[0].port();
        let random = SystemRandom::new();
        let shared = Arc::new(Shared {
            lifecycle: Arc::clone(&registration),
            session: config.session,
            epoch: config.epoch,
            mode: config.mode,
            host_name: config.host_name,
            host_pin: identity.pin(),
            data_port,
            timings: config.timings,
            stopping: AtomicBool::new(false),
            worker_panicked: AtomicBool::new(false),
            group_key: hmac::Key::generate(hmac::HMAC_SHA256, &random)
                .map_err(|_| HostError::Random)?,
            known_people,
            state: Mutex::new(State {
                ended: false,
                invitations: InvitationBook::new().map_err(HostError::Invitation)?,
                members: HashMap::new(),
                by_pin: HashMap::new(),
                revoked: HashSet::new(),
                membership_version: 0,
                pending: Vec::new(),
                next_request: 0,
                outcomes: VecDeque::new(),
                connections: HashMap::new(),
                next_connection: 0,
                next_group: 0,
                events: VecDeque::new(),
            }),
            changed: Condvar::new(),
        });
        let configs = Configs {
            enrollment: tls::enrollment_listener_config(identity).map_err(HostError::Tls)?,
            data: tls::data_listener_config(identity, Arc::new(MemberKeys(Arc::clone(&shared))))
                .map_err(HostError::Tls)?,
        };
        let listeners = enrollment
            .into_iter()
            .map(|listener| (listener, ListenerKind::Enrollment))
            .chain(
                data.into_iter()
                    .map(|listener| (listener, ListenerKind::Data)),
            )
            .collect();
        let acceptor_shared = Arc::clone(&shared);
        let acceptor = thread::Builder::new()
            .name("peerspec-lan-accept".into())
            .spawn(move || Acceptor::new(acceptor_shared, configs).run(listeners))
            .map_err(HostError::Thread)?;
        *component
            .worker
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some((Arc::clone(&shared), acceptor));
        Ok(Self {
            shared,
            registration,
            enrollment_addresses,
            data_addresses,
        })
    }

    pub fn session(&self) -> WireUuid {
        self.shared.session
    }

    pub fn epoch(&self) -> WireUuid {
        self.shared.epoch
    }

    /// The bound enrollment listener addresses (the invitation's endpoint hints).
    pub fn enrollment_addresses(&self) -> &[SocketAddr] {
        &self.enrollment_addresses
    }

    /// The bound data listener addresses.
    pub fn data_addresses(&self) -> &[SocketAddr] {
        &self.data_addresses
    }

    /// Issues an invitation to this session's enrollment listeners, valid for 10 minutes after
    /// `now_ms` (milliseconds since the Unix epoch on the host's clock).
    pub fn invite(&self, now_ms: u64) -> Result<Invitation, HostError> {
        let endpoints = self
            .enrollment_addresses
            .iter()
            .map(|address| EndpointHint::new(*address))
            .collect::<Result<Vec<_>, _>>()
            .map_err(HostError::Invitation)?;
        let mut state = self.shared.state();
        if state.ended || self.shared.session_ended() {
            return Err(HostError::Ended);
        }
        state
            .invitations
            .issue(
                self.shared.session,
                self.shared.epoch,
                self.shared.mode,
                self.shared.host_pin,
                endpoints,
                now_ms,
            )
            .map_err(HostError::Invitation)
    }

    /// Requests waiting for Admit or Decline, oldest first.
    pub fn pending(&self) -> Vec<PendingRequest> {
        self.shared
            .state()
            .pending
            .iter()
            .filter(|pending| pending.is_open())
            .map(Pending::summary)
            .collect()
    }

    /// The comparison code of a pending Secured request, for the host app to display; taking it
    /// records that the host shows it (protocol §2.4 step 5).
    pub fn show_code(&self, request: RequestId) -> Result<ComparisonCode, AdmitError> {
        if self.shared.session_ended() {
            return Err(AdmitError::Ended);
        }
        let mut state = self.shared.state();
        let pending = state.open_pending(request)?;
        let code = pending.code.ok_or(AdmitError::NoCode)?;
        pending.host_code_shown = true;
        Ok(code)
    }

    /// Admits a pending request with `role`. In a Secured session the code must have been shown
    /// on both screens first.
    pub fn admit(&self, request: RequestId, role: MemberRole) -> Result<Admission, AdmitError> {
        let mut state = self.shared.state();
        let pending = state.open_pending(request)?;
        if pending.needs_code && !(pending.host_code_shown && pending.guest_code_shown) {
            return Err(AdmitError::CodeNotShown);
        }
        let (label, pin) = (pending.label.clone(), pending.pin);
        let admission = self
            .shared
            .admit_locked(&mut state, request, role, &label)?;
        self.shared.push_event(
            &mut state,
            HostEvent::Admitted {
                member: admission.member,
                label,
                pin,
                role,
            },
        );
        Ok(admission)
    }

    /// Declines a pending request; its invitation is consumed and nothing is remembered.
    pub fn decline(&self, request: RequestId) -> Result<(), AdmitError> {
        if self.shared.session_ended() {
            return Err(AdmitError::Ended);
        }
        let mut state = self.shared.state();
        let pending = state.open_pending(request)?;
        let result = AdmissionResult::refused(AdmissionState::Declined);
        pending.decision = Some(result);
        let (op, pin, ticket) = (pending.op, pending.pin, pending.ticket);
        if let Some(ticket) = ticket {
            state.invitations.consume(ticket);
        }
        state.record_outcome(op, pin, result);
        self.shared.changed.notify_all();
        Ok(())
    }

    /// The current members.
    pub fn members(&self) -> Vec<MemberSummary> {
        let state = self.shared.state();
        let mut members: Vec<_> = state
            .members
            .iter()
            .map(|(member, record)| MemberSummary {
                member: *member,
                pin: record.pin,
                label: record.label.clone(),
                role: record.role,
                connected: record.group.is_some(),
            })
            .collect();
        members.sort_by_key(|summary| summary.member);
        members
    }

    /// The current membership of `pin`: the hook every command and object request runs
    /// (protocol §2.2, §4).
    pub fn membership(&self, pin: &KeyPin) -> Result<Membership, MembershipRefusal> {
        self.shared
            .state()
            .membership(pin, self.shared.session_ended())
    }

    /// Revokes a member: its key leaves the data listener, every path closes, its queued unsent
    /// content is discarded and the key needs a fresh Admit to rejoin this session. With
    /// `forget`, the known-people entry is removed too. Returns whether it was a member.
    pub fn revoke(&self, member: WireUuid, forget: bool) -> bool {
        let mut state = self.shared.state();
        let Some(record) = state.members.remove(&member) else {
            return false;
        };
        state.by_pin.remove(&record.pin);
        state.revoked.insert(record.pin);
        state.membership_version += 1;
        state.close_member(member);
        if forget {
            self.shared.known_people().forget(&record.pin);
        }
        // `record` (with its queue) is dropped here: the unsent content is discarded.
        drop(record);
        true
    }

    /// Queues one control message for a connected member, sent in order by its control path.
    pub fn queue_control<M: ControlMessage>(
        &self,
        member: WireUuid,
        message: &M,
    ) -> Result<(), QueueError> {
        if self.shared.session_ended() {
            return Err(QueueError::NotMember);
        }
        let mut state = self.shared.state();
        let record = state
            .members
            .get_mut(&member)
            .ok_or(QueueError::NotMember)?;
        let group = record.group.as_ref().ok_or(QueueError::NotConnected)?;
        let mut encoded = Vec::new();
        message
            .encode(&group.control_limits, &mut encoded)
            .map_err(QueueError::Encode)?;
        if record.queued_bytes + encoded.len() > CONTROL_QUEUE_BYTES {
            return Err(QueueError::Full);
        }
        record.queued_bytes += encoded.len();
        record.queue.push_back(encoded);
        Ok(())
    }

    /// The next host notice, waiting up to `timeout`.
    pub fn wait_event(&self, timeout: Duration) -> Option<HostEvent> {
        let deadline = Instant::now() + timeout;
        let mut state = self.shared.state();
        loop {
            if let Some(event) = state.events.pop_front() {
                return Some(event);
            }
            if state.ended || self.shared.session_ended() {
                return None;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return None;
            }
            state = self
                .shared
                .changed
                .wait_timeout(state, remaining)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Open sockets of this session (handshaking, pairing and data).
    pub fn open_connections(&self) -> usize {
        self.shared.state().connections.len()
    }

    /// Stop sharing: refuses new requests, invalidates every invitation and admission path,
    /// closes every connection and joins every thread. Never waits on a guest beyond the
    /// deadlines of its socket operations.
    pub fn stop(mut self) -> Result<(), HostError> {
        self.shutdown()
    }

    fn shutdown(&mut self) -> Result<(), HostError> {
        self.registration.stop();
        if self.shared.worker_panicked.load(Ordering::SeqCst) {
            return Err(HostError::ThreadPanicked);
        }
        Ok(())
    }
}

/// Runtime ownership of the acceptor and all its workers, independent of the caller's handle.
struct HostShutdown {
    worker: Mutex<Option<(Arc<Shared>, JoinHandle<()>)>>,
}

impl CollaborationComponent for HostShutdown {
    fn stop(&self) -> Result<(), CollaborationFailure> {
        let Some((shared, acceptor)) = self
            .worker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        else {
            return Ok(());
        };
        shared.stopping.store(true, Ordering::SeqCst);
        {
            let mut state = shared.state();
            state.ended = true;
            state.pending.clear();
            state.members.clear();
            state.by_pin.clear();
            state.events.clear();
            for registered in state.connections.values() {
                registered.close();
            }
            shared.changed.notify_all();
        }
        if acceptor.join().is_err() {
            shared.worker_panicked.store(true, Ordering::SeqCst);
        }
        if shared.worker_panicked.load(Ordering::SeqCst) {
            Err(CollaborationFailure::ComponentShutdown)
        } else {
            Ok(())
        }
    }
}

impl Drop for HostSession {
    fn drop(&mut self) {
        // Dropping has no caller to report a panicked thread to; `stop` reports it.
        let _stopped = self.shutdown();
    }
}

/// Session constants and state shared by the acceptor, the workers and the API.
struct Shared {
    lifecycle: Arc<CollaborationRegistration>,
    session: WireUuid,
    epoch: WireUuid,
    mode: JoinMode,
    host_name: DisplayName,
    host_pin: KeyPin,
    data_port: u16,
    timings: HostTimings,
    stopping: AtomicBool,
    worker_panicked: AtomicBool,
    /// Keys the HMAC tags of group tokens.
    group_key: hmac::Key,
    known_people: Arc<Mutex<KnownPeople>>,
    state: Mutex<State>,
    /// Signals events and decisions.
    changed: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn known_people(&self) -> MutexGuard<'_, KnownPeople> {
        self.known_people
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn session_ended(&self) -> bool {
        self.stopping.load(Ordering::SeqCst) || self.lifecycle.with_active(|| ()).is_err()
    }

    fn push_event(&self, state: &mut State, event: HostEvent) {
        if state.events.len() == MAX_EVENTS {
            state.events.pop_front();
        }
        state.events.push_back(event);
        self.changed.notify_all();
    }

    /// Records an admission of the open request `request` with `role` under `label`: the
    /// known-people entry first (the only step that can fail), then the member, the consumed
    /// invitation and the outcome. Nothing changes when it fails.
    fn admit_locked(
        &self,
        state: &mut State,
        request: RequestId,
        role: MemberRole,
        label: &str,
    ) -> Result<Admission, AdmitError> {
        self.lifecycle
            .with_active(|| self.admit_active(state, request, role, label))
            .map_err(|_| AdmitError::Ended)?
    }

    fn admit_active(
        &self,
        state: &mut State,
        request: RequestId,
        role: MemberRole,
        label: &str,
    ) -> Result<Admission, AdmitError> {
        let pending = state.open_pending(request)?;
        let (op, pin, ticket) = (pending.op, pending.pin, pending.ticket);
        self.known_people()
            .remember(pin, label, role, wall_clock_ms())
            .map_err(AdmitError::KnownPeople)?;
        let member = WireUuid(uuid::Uuid::new_v4());
        state.membership_version += 1;
        let admission = Admission {
            member,
            role,
            session: self.session,
            epoch: self.epoch,
            membership_version: Sequence(state.membership_version),
            data_port: self.data_port,
        };
        state.members.insert(
            member,
            Member {
                pin,
                label: label.to_owned(),
                role,
                group: None,
                queue: VecDeque::new(),
                queued_bytes: 0,
            },
        );
        state.by_pin.insert(pin, member);
        state.revoked.remove(&pin);
        if let Some(ticket) = ticket {
            state.invitations.consume(ticket);
        }
        let result = AdmissionResult::admitted(admission);
        state.record_outcome(op, pin, result);
        if let Ok(pending) = state.open_pending(request) {
            pending.decision = Some(result);
        }
        self.changed.notify_all();
        Ok(admission)
    }

    /// Decides how a verified request proceeds: refused, answered with an earlier result, or
    /// offered (and counted as pending until it ends).
    fn request(&self, request: &PairRequest, pin: KeyPin) -> Result<RequestDecision, DenyReason> {
        let mut state = self.state();
        if state.ended || self.session_ended() {
            return Err(DenyReason::SessionEnded);
        }
        if request.session != self.session {
            return Err(DenyReason::UnknownSession);
        }
        let current = state.membership(&pin, false).ok().map(|membership| {
            AdmissionResult::admitted(Admission {
                member: membership.member,
                role: membership.role,
                session: self.session,
                epoch: self.epoch,
                membership_version: membership.membership_version,
                data_port: self.data_port,
            })
        });
        if let Some((bound_pin, result)) = state.outcome(request.op) {
            if bound_pin != pin {
                return Err(DenyReason::OperationConflict);
            }
            // A retry learns the key's membership as it is now, never a revoked or replaced one.
            return match (result.state, current) {
                (AdmissionState::Admitted, Some(current)) => Ok(RequestDecision::Answer(current)),
                (AdmissionState::Admitted, None) => Err(DenyReason::Revoked),
                _ => Ok(RequestDecision::Answer(result)),
            };
        }
        if state.pending.iter().any(|pending| pending.op == request.op) {
            return Err(DenyReason::OperationConflict);
        }
        if let Some(current) = current {
            // The key is already a member: no second device is admitted.
            return Ok(RequestDecision::Answer(current));
        }
        let route = self
            .known_people()
            .route(&pin, request.name.as_str(), self.mode);
        let route = match route {
            Ok(AdmissionRoute::KnownPerson { .. }) if state.revoked.contains(&pin) => {
                mode_route(self.mode)
            }
            Ok(route) => route,
            Err(AdmissionRefusal::NameConflict {
                known_label,
                known_pin,
            }) => {
                self.push_event(
                    &mut state,
                    HostEvent::NameConflictRefused {
                        presented_label: request.name.as_str().to_owned(),
                        presented_pin: pin,
                        known_label,
                        known_pin,
                    },
                );
                return Err(DenyReason::NameConflict);
            }
        };
        let open = state
            .pending
            .iter()
            .filter(|pending| pending.decision.is_none())
            .count();
        if open >= MAX_PENDING_REQUESTS {
            return Err(DenyReason::PendingLimit);
        }
        let ticket = match &request.invitation {
            Some(secret) => Some(
                state
                    .invitations
                    .bind(secret, request.op, pin, wall_clock_ms())
                    .map_err(|refusal| match refusal {
                        InvitationRefusal::Unknown => DenyReason::InvitationUnknown,
                        InvitationRefusal::Expired => DenyReason::InvitationExpired,
                        InvitationRefusal::Consumed => DenyReason::InvitationConsumed,
                        InvitationRefusal::BoundToAnother => DenyReason::OperationConflict,
                    })?,
            ),
            None => None,
        };
        let id = RequestId(state.next_request);
        state.next_request += 1;
        let (known_person, needs_code) = match &route {
            AdmissionRoute::KnownPerson { label, role } => (Some((label.clone(), *role)), false),
            AdmissionRoute::CompareCodeThenAdmit => (None, true),
            AdmissionRoute::Admit => (None, false),
        };
        state.pending.push(Pending {
            id,
            op: request.op,
            pin,
            label: request.name.as_str().to_owned(),
            arrival: if ticket.is_some() {
                Arrival::Invitation
            } else {
                Arrival::Discovery
            },
            ticket,
            known: known_person.clone(),
            needs_code,
            code: None,
            ready: false,
            host_code_shown: false,
            guest_code_shown: false,
            decision: None,
        });
        Ok(RequestDecision::Offer {
            request: id,
            known: known_person.is_some(),
        })
    }

    /// Completes a request after its reveal: a known person is admitted at once (D9); any other
    /// request becomes visible to the host person.
    fn revealed(
        &self,
        request: RequestId,
        code: Option<ComparisonCode>,
    ) -> Result<Option<AdmissionResult>, AdmitError> {
        let mut state = self.state();
        if state.ended || self.session_ended() {
            return Err(AdmitError::Ended);
        }
        let pending = state
            .pending
            .iter_mut()
            .find(|pending| pending.id == request)
            .ok_or(AdmitError::NotPending)?;
        pending.ready = true;
        pending.code = code;
        if let Some((label, role)) = pending.known.clone() {
            let pin = pending.pin;
            let admission = self.admit_locked(&mut state, request, role, &label)?;
            self.push_event(
                &mut state,
                HostEvent::Joined {
                    member: admission.member,
                    label,
                    pin,
                    role,
                },
            );
            return Ok(Some(AdmissionResult::admitted(admission)));
        }
        self.push_event(&mut state, HostEvent::RequestPending { request });
        Ok(None)
    }

    fn guest_code_shown(&self, request: RequestId) -> bool {
        let mut state = self.state();
        match state.open_pending(request) {
            Ok(pending) if pending.needs_code && !pending.guest_code_shown => {
                pending.guest_code_shown = true;
                true
            }
            _ => false,
        }
    }

    fn decision(&self, request: RequestId) -> Option<AdmissionResult> {
        self.state()
            .pending
            .iter()
            .find(|pending| pending.id == request)
            .and_then(|pending| pending.decision)
    }

    /// Ends a request whose connection is ending. Returns its decision if one was made, so the
    /// worker can still deliver it; otherwise the request is withdrawn.
    fn finish_request(&self, request: RequestId) -> Option<AdmissionResult> {
        let mut state = self.state();
        let index = state
            .pending
            .iter()
            .position(|pending| pending.id == request)?;
        let pending = state.pending.remove(index);
        if pending.decision.is_none() && pending.ready {
            self.push_event(&mut state, HostEvent::RequestWithdrawn { request });
        }
        pending.decision
    }

    /// Registers an accepted socket; refused once the session has ended.
    fn register(&self, socket: &TcpStream) -> Option<u64> {
        let handle = socket.try_clone().ok()?;
        let mut state = self.state();
        if state.ended {
            return None;
        }
        let id = state.next_connection;
        state.next_connection += 1;
        state.connections.insert(
            id,
            Registered {
                socket: handle,
                member: None,
                group: None,
            },
        );
        Some(id)
    }

    fn unregister(&self, connection: u64) {
        let mut state = self.state();
        let Some(registered) = state.connections.remove(&connection) else {
            return;
        };
        if let (Some(member), Some(group)) = (registered.member, registered.group)
            && state.end_group(member, group)
        {
            self.push_event(&mut state, HostEvent::MemberDisconnected { member });
        }
    }

    /// Binds a data connection to a group (protocol §3).
    fn attach(
        &self,
        connection: u64,
        pin: KeyPin,
        attach: &GroupAttach,
        control_limits: FrameLimits,
    ) -> Result<GroupAccepted, ErrorCategory> {
        let mut state = self.state();
        let membership = state
            .membership(&pin, state.ended || self.session_ended())
            .map_err(MembershipRefusal::category)?;
        if attach.session != self.session || attach.epoch != self.epoch {
            return Err(ErrorCategory::NotAdmitted);
        }
        let member = membership.member;
        let (group, token) = match (&attach.path, &attach.token) {
            (GroupPath::Control, None) => {
                let token = GroupToken::random().ok_or(ErrorCategory::LimitExceeded)?;
                let id = state.next_group;
                state.next_group += 1;
                let old = state
                    .members
                    .get(&member)
                    .and_then(|record| record.group.as_ref())
                    .map(|group| group.id);
                if let Some(old) = old {
                    state.end_group(member, old);
                }
                let mut tag = [0; 32];
                tag.copy_from_slice(hmac::sign(&self.group_key, &token.0).as_ref());
                if let Some(record) = state.members.get_mut(&member) {
                    record.group = Some(Group {
                        id,
                        tag,
                        issued: Instant::now(),
                        objects: false,
                        presence: false,
                        control_limits,
                    });
                }
                self.push_event(&mut state, HostEvent::MemberConnected { member });
                (id, Some(token))
            }
            (path @ (GroupPath::Objects | GroupPath::Presence), Some(token)) => {
                let window = self.timings.attach_window;
                let group = state
                    .members
                    .get_mut(&member)
                    .and_then(|record| record.group.as_mut())
                    .ok_or(ErrorCategory::NotAdmitted)?;
                // The token is compared through its HMAC tag in constant time.
                hmac::verify(&self.group_key, &token.0, &group.tag)
                    .map_err(|_| ErrorCategory::NotAdmitted)?;
                if group.issued.elapsed() > window {
                    return Err(ErrorCategory::NotAdmitted);
                }
                let attached = match path {
                    GroupPath::Objects => &mut group.objects,
                    _ => &mut group.presence,
                };
                if *attached {
                    return Err(ErrorCategory::OperationConflict);
                }
                *attached = true;
                (group.id, None)
            }
            _ => return Err(ErrorCategory::InvalidFrame),
        };
        if let Some(registered) = state.connections.get_mut(&connection) {
            registered.member = Some(member);
            registered.group = Some(group);
        }
        Ok(GroupAccepted { member, token })
    }

    /// Checks a data connection before it handles a frame: still a member, still its group.
    fn check_connection(&self, connection: u64, pin: &KeyPin) -> Result<(), ErrorCategory> {
        let state = self.state();
        let membership = state
            .membership(pin, state.ended || self.session_ended())
            .map_err(MembershipRefusal::category)?;
        let attached = state
            .connections
            .get(&connection)
            .and_then(|registered| registered.group);
        let active = state
            .members
            .get(&membership.member)
            .and_then(|record| record.group.as_ref())
            .map(|group| group.id);
        if attached.is_some() && attached == active {
            Ok(())
        } else {
            Err(ErrorCategory::NotAdmitted)
        }
    }

    /// Takes the queued control bytes of the connection's member.
    fn take_queue(&self, connection: u64) -> Vec<u8> {
        let mut state = self.state();
        let Some(member) = state
            .connections
            .get(&connection)
            .and_then(|registered| registered.member)
        else {
            return Vec::new();
        };
        let Some(record) = state.members.get_mut(&member) else {
            return Vec::new();
        };
        record.queued_bytes = 0;
        record.queue.drain(..).flatten().collect()
    }
}

/// The admission route of a first-time device under `mode`.
fn mode_route(mode: JoinMode) -> AdmissionRoute {
    match mode {
        JoinMode::Secured => AdmissionRoute::CompareCodeThenAdmit,
        JoinMode::Open => AdmissionRoute::Admit,
    }
}

/// Milliseconds since the Unix epoch. A clock before the epoch reads as the end of time, so
/// every invitation counts as expired rather than valid.
fn wall_clock_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(u64::MAX, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

enum RequestDecision {
    /// Send this earlier (or current) result and end the connection.
    Answer(AdmissionResult),
    /// Send an offer; the request is pending under this id.
    Offer { request: RequestId, known: bool },
}

/// Mutable session state; see the module documentation for ownership.
struct State {
    ended: bool,
    invitations: InvitationBook,
    members: HashMap<WireUuid, Member>,
    by_pin: HashMap<KeyPin, WireUuid>,
    /// Keys revoked in this session: never admitted directly as known people again.
    revoked: HashSet<KeyPin>,
    membership_version: u64,
    pending: Vec<Pending>,
    next_request: u64,
    /// Admission outcomes by operation, oldest first.
    outcomes: VecDeque<(WireUuid, KeyPin, AdmissionResult)>,
    connections: HashMap<u64, Registered>,
    next_connection: u64,
    next_group: u64,
    events: VecDeque<HostEvent>,
}

impl State {
    fn open_pending(&mut self, request: RequestId) -> Result<&mut Pending, AdmitError> {
        if self.ended {
            return Err(AdmitError::Ended);
        }
        self.pending
            .iter_mut()
            .find(|pending| pending.id == request && pending.is_open())
            .ok_or(AdmitError::NotPending)
    }

    fn membership(&self, pin: &KeyPin, ended: bool) -> Result<Membership, MembershipRefusal> {
        if ended || self.ended {
            return Err(MembershipRefusal::SessionEnded);
        }
        let Some((member, record)) = self
            .by_pin
            .get(pin)
            .and_then(|member| Some((member, self.members.get(member)?)))
        else {
            return Err(if self.revoked.contains(pin) {
                MembershipRefusal::Revoked
            } else {
                MembershipRefusal::NotAdmitted
            });
        };
        Ok(Membership {
            member: *member,
            role: record.role,
            membership_version: Sequence(self.membership_version),
        })
    }

    fn outcome(&self, op: WireUuid) -> Option<(KeyPin, AdmissionResult)> {
        self.outcomes
            .iter()
            .find(|(recorded, _, _)| *recorded == op)
            .map(|(_, pin, result)| (*pin, *result))
    }

    fn record_outcome(&mut self, op: WireUuid, pin: KeyPin, result: AdmissionResult) {
        if self.outcomes.len() == MAX_OUTCOMES {
            self.outcomes.pop_front();
        }
        self.outcomes.push_back((op, pin, result));
    }

    /// Ends `member`'s group `group` if it is still the active one: closes its sockets and
    /// discards the member's unsent queue. Returns whether it was active.
    fn end_group(&mut self, member: WireUuid, group: u64) -> bool {
        let Some(record) = self.members.get_mut(&member) else {
            return false;
        };
        if record.group.as_ref().map(|active| active.id) != Some(group) {
            return false;
        }
        record.group = None;
        record.queue.clear();
        record.queued_bytes = 0;
        for registered in self.connections.values() {
            if registered.group == Some(group) {
                registered.close();
            }
        }
        true
    }

    /// Closes every connection of `member` (revocation).
    fn close_member(&self, member: WireUuid) {
        for registered in self.connections.values() {
            if registered.member == Some(member) {
                registered.close();
            }
        }
    }
}

struct Member {
    pin: KeyPin,
    label: String,
    role: MemberRole,
    group: Option<Group>,
    /// Encoded control frames not yet sent.
    queue: VecDeque<Vec<u8>>,
    queued_bytes: usize,
}

/// A member's active connection group. The token itself is not kept, only its HMAC tag.
struct Group {
    id: u64,
    tag: [u8; 32],
    issued: Instant,
    objects: bool,
    presence: bool,
    control_limits: FrameLimits,
}

struct Pending {
    id: RequestId,
    op: WireUuid,
    pin: KeyPin,
    label: String,
    arrival: Arrival,
    ticket: Option<InvitationTicket>,
    /// The remembered label and role of a known person (D9).
    known: Option<(String, MemberRole)>,
    needs_code: bool,
    code: Option<ComparisonCode>,
    /// The reveal was verified; the host person may decide.
    ready: bool,
    host_code_shown: bool,
    guest_code_shown: bool,
    decision: Option<AdmissionResult>,
}

impl Pending {
    fn is_open(&self) -> bool {
        self.ready && self.decision.is_none()
    }

    fn summary(&self) -> PendingRequest {
        PendingRequest {
            id: self.id,
            label: self.label.clone(),
            pin: self.pin,
            arrival: self.arrival,
            needs_code: self.needs_code,
            host_code_shown: self.host_code_shown,
            guest_code_shown: self.guest_code_shown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListenerKind {
    Enrollment,
    Data,
}

/// An open socket of the session, closable from any thread.
struct Registered {
    socket: TcpStream,
    member: Option<WireUuid>,
    group: Option<u64>,
}

impl Registered {
    /// Shuts the socket down so its worker's blocked operation returns at once.
    fn close(&self) {
        // The worker may already have closed it (`NotConnected`); either way it is closed.
        let _closed = self.socket.shutdown(Shutdown::Both);
    }
}

/// The data listener's view of current members.
struct MemberKeys(Arc<Shared>);

impl fmt::Debug for MemberKeys {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("MemberKeys(..)")
    }
}

impl AdmittedKeys for MemberKeys {
    fn admits(&self, pin: &KeyPin) -> bool {
        self.0
            .state()
            .membership(pin, self.0.session_ended())
            .is_ok()
    }
}

struct Configs {
    enrollment: Arc<ServerConfig>,
    data: Arc<ServerConfig>,
}

/// The acceptor thread: polls the listeners and owns every worker thread.
struct Acceptor {
    shared: Arc<Shared>,
    configs: Configs,
    workers: Vec<(ListenerKind, JoinHandle<()>)>,
}

impl Acceptor {
    fn new(shared: Arc<Shared>, configs: Configs) -> Self {
        Self {
            shared,
            configs,
            workers: Vec::new(),
        }
    }

    fn run(mut self, listeners: Vec<(TcpListener, ListenerKind)>) {
        while !self.shared.stopping.load(Ordering::SeqCst) {
            self.reap(false);
            let mut accepted = false;
            for (listener, kind) in &listeners {
                // `WouldBlock` means nothing is waiting. Other accept errors (a reset before
                // accept, descriptor exhaustion) concern one connection; the listener stays open
                // and the next poll retries.
                if let Ok((socket, _)) = listener.accept() {
                    accepted = true;
                    self.dispatch(socket, *kind);
                }
            }
            if !accepted {
                thread::sleep(ACCEPT_POLL);
            }
        }
        drop(listeners);
        self.reap(true);
    }

    /// Joins finished workers, or all of them when `all`.
    fn reap(&mut self, all: bool) {
        let mut index = 0;
        while index < self.workers.len() {
            if all || self.workers[index].1.is_finished() {
                let (_, worker) = self.workers.swap_remove(index);
                if worker.join().is_err() {
                    self.shared.worker_panicked.store(true, Ordering::SeqCst);
                }
            } else {
                index += 1;
            }
        }
    }

    /// Starts a worker for `socket` if its listener has a free slot; otherwise drops (closes)
    /// the socket.
    fn dispatch(&mut self, socket: TcpStream, kind: ListenerKind) {
        let limit = match kind {
            ListenerKind::Enrollment => MAX_ENROLLMENT_CONNECTIONS,
            ListenerKind::Data => MAX_DATA_CONNECTIONS,
        };
        let busy = self
            .workers
            .iter()
            .filter(|(worker_kind, _)| *worker_kind == kind)
            .count();
        if busy >= limit
            || socket.set_nonblocking(false).is_err()
            || socket.set_nodelay(true).is_err()
        {
            return;
        }
        let Some(connection) = self.shared.register(&socket) else {
            return;
        };
        let registration = Registration {
            shared: Arc::clone(&self.shared),
            connection,
        };
        let config = match kind {
            ListenerKind::Enrollment => Arc::clone(&self.configs.enrollment),
            ListenerKind::Data => Arc::clone(&self.configs.data),
        };
        let spawned = thread::Builder::new()
            .name("peerspec-lan-conn".into())
            .spawn(move || {
                let worker = Worker {
                    shared: Arc::clone(&registration.shared),
                    connection,
                    started: Instant::now(),
                };
                // A worker ends on its first failure; the failure concerns only this peer and
                // the registration's drop releases the slot and the session state.
                let _ended = match kind {
                    ListenerKind::Enrollment => worker.enroll(socket, config),
                    ListenerKind::Data => worker.serve_data(socket, config),
                };
                drop(registration);
            });
        // On a spawn failure the closure, with the socket and the registration, is dropped.
        if let Ok(handle) = spawned {
            self.workers.push((kind, handle));
        }
    }
}

/// Unregisters a connection when its worker ends, however it ends.
struct Registration {
    shared: Arc<Shared>,
    connection: u64,
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.shared.unregister(self.connection);
    }
}

/// Ends a request when the worker that serves it ends, however it ends.
struct RequestGuard<'a> {
    shared: &'a Shared,
    request: Option<RequestId>,
}

impl RequestGuard<'_> {
    /// Ends the request now and returns its decision, if one was made.
    fn finish(mut self) -> Option<AdmissionResult> {
        let request = self.request.take()?;
        self.shared.finish_request(request)
    }
}

impl Drop for RequestGuard<'_> {
    fn drop(&mut self) {
        if let Some(request) = self.request.take() {
            // A decision made but not delivered stays recorded as the operation's outcome.
            let _decision = self.shared.finish_request(request);
        }
    }
}

/// Why a worker ended early. Only for control flow: the peer is told through the protocol, and
/// a transport failure concerns only that peer.
#[derive(Debug)]
enum WorkerEnd {
    Transport,
    Protocol,
    Stopped,
    Random,
}

impl From<TransportError> for WorkerEnd {
    fn from(_: TransportError) -> Self {
        Self::Transport
    }
}

/// One accepted connection's thread.
struct Worker {
    shared: Arc<Shared>,
    connection: u64,
    started: Instant,
}

type HostConnection = FramedConnection<ServerConnection>;

impl Worker {
    fn timings(&self) -> HostTimings {
        self.shared.timings
    }

    /// TLS handshake and Hello within the preface deadline.
    fn open(
        &self,
        socket: TcpStream,
        config: Arc<ServerConfig>,
        limits: FrameLimits,
    ) -> Result<HostConnection, WorkerEnd> {
        let deadline = self.started + self.timings().preface;
        let secure = transport::accept_registered(
            socket,
            config,
            deadline,
            Arc::clone(&self.shared.lifecycle),
        )?;
        Ok(FramedConnection::open(
            secure,
            &Hello::local(),
            limits,
            deadline,
        )?)
    }

    /// Receives one frame of kind `M` before `deadline`; a different kind ends the connection.
    fn receive<M: ControlMessage>(
        &self,
        connection: &mut HostConnection,
        deadline: Instant,
    ) -> Result<M, WorkerEnd> {
        let frame = connection.receive(deadline)?;
        match frame.decode::<M>() {
            Ok(message) => Ok(message),
            Err(error) => {
                send_error(connection, error.category());
                Err(WorkerEnd::Protocol)
            }
        }
    }

    /// The enrollment exchange of protocol §2.4.
    fn enroll(&self, socket: TcpStream, config: Arc<ServerConfig>) -> Result<(), WorkerEnd> {
        let timings = self.timings();
        let lifetime = self.started + timings.pairing_lifetime;
        let step = || (Instant::now() + timings.pairing_step).min(lifetime);
        let mut connection = self.open(socket, config, FrameLimits::enrollment())?;
        let guest = connection.peer();
        let request: PairRequest = self.receive(&mut connection, step())?;
        let (request_id, known) = match self.shared.request(&request, guest) {
            Err(reason) => {
                connection.send(&PairDenied { reason }, deadline())?;
                return Ok(());
            }
            Ok(RequestDecision::Answer(result)) => {
                connection.send(&result, deadline())?;
                return Ok(());
            }
            Ok(RequestDecision::Offer { request, known }) => (request, known),
        };
        let guard = RequestGuard {
            shared: &self.shared,
            request: Some(request_id),
        };
        let host_nonce = Nonce::random().map_err(|_| WorkerEnd::Random)?;
        connection.send(
            &PairOffer {
                mode: self.shared.mode,
                epoch: self.shared.epoch,
                nonce: host_nonce,
                host: self.shared.host_name.clone(),
                known,
            },
            deadline(),
        )?;
        let reveal: PairReveal = self.receive(&mut connection, step())?;
        if request.commitment.verify_reveal(&reveal.nonce).is_err() {
            send_error(&mut connection, ErrorCategory::IntegrityFailed);
            return Err(WorkerEnd::Protocol);
        }
        let code = match (self.shared.mode, known) {
            (JoinMode::Secured, false) => {
                let exporter = PairingExporter::of_connection(connection.connection())
                    .map_err(|_| WorkerEnd::Protocol)?;
                Some(
                    PairingTranscript {
                        session_id: self.shared.session,
                        authority_epoch: self.shared.epoch,
                        mode: self.shared.mode,
                        host: self.shared.host_pin,
                        guest,
                        guest_nonce: reveal.nonce,
                        host_nonce,
                    }
                    .comparison_code(&exporter),
                )
            }
            _ => None,
        };
        match self.shared.revealed(request_id, code) {
            Ok(Some(result)) => {
                connection.send(&result, deadline())?;
                return Ok(());
            }
            Ok(None) => {}
            Err(AdmitError::Ended) => {
                connection.send(
                    &PairDenied {
                        reason: DenyReason::SessionEnded,
                    },
                    deadline(),
                )?;
                return Ok(());
            }
            Err(_) => return Err(WorkerEnd::Protocol),
        }
        connection.send(
            &PairStatus {
                state: PairState::Pending,
            },
            deadline(),
        )?;
        loop {
            if let Some(result) = self.shared.decision(request_id) {
                connection.send(&result, deadline())?;
                return Ok(());
            }
            if self.shared.stopping.load(Ordering::SeqCst) {
                return Err(WorkerEnd::Stopped);
            }
            let now = Instant::now();
            if now >= lifetime {
                break;
            }
            match connection.receive((now + POLL_SLICE).min(lifetime)) {
                Ok(frame) if frame.kind == FrameKind::PairCodeShown => {
                    if frame.decode::<PairCodeShown>().is_err()
                        || !self.shared.guest_code_shown(request_id)
                    {
                        send_error(&mut connection, ErrorCategory::InvalidFrame);
                        return Err(WorkerEnd::Protocol);
                    }
                }
                Ok(frame) if frame.kind == FrameKind::Heartbeat => {}
                Ok(_) => {
                    send_error(&mut connection, ErrorCategory::InvalidFrame);
                    return Err(WorkerEnd::Protocol);
                }
                Err(TransportError::TimedOut) => {}
                Err(error) => return Err(error.into()),
            }
        }
        // The lifetime passed: a decision made at the last moment still wins.
        let result = guard
            .finish()
            .unwrap_or(AdmissionResult::refused(AdmissionState::Expired));
        connection.send(&result, deadline())?;
        Ok(())
    }

    /// A data connection: attach to a group, then serve the path until it ends.
    fn serve_data(&self, socket: TcpStream, config: Arc<ServerConfig>) -> Result<(), WorkerEnd> {
        let timings = self.timings();
        let mut connection = self.open(socket, config, FrameLimits::binding())?;
        let pin = connection.peer();
        let attach: GroupAttach = self.receive(
            &mut connection,
            Instant::now() + timings.pairing_step.min(timings.attach_window),
        )?;
        let path = match attach.path {
            GroupPath::Control => ConnectionPath::Control,
            GroupPath::Objects => ConnectionPath::Objects,
            GroupPath::Presence => ConnectionPath::Presence,
        };
        let control_limits =
            FrameLimits::negotiated(ConnectionPath::Control, connection.negotiated());
        let accepted = match self
            .shared
            .attach(self.connection, pin, &attach, control_limits)
        {
            Ok(accepted) => accepted,
            Err(category) => {
                send_error(&mut connection, category);
                return Ok(());
            }
        };
        connection.send(&accepted, deadline())?;
        connection.set_limits(FrameLimits::negotiated(path, connection.negotiated()));
        let mut last_received = Instant::now();
        loop {
            if self.shared.stopping.load(Ordering::SeqCst) {
                return Err(WorkerEnd::Stopped);
            }
            if path == ConnectionPath::Control {
                let queued = self.shared.take_queue(self.connection);
                if !queued.is_empty() {
                    connection.send_encoded(&queued, deadline())?;
                }
            }
            let frame = match connection.receive(Instant::now() + POLL_SLICE) {
                Ok(frame) => frame,
                Err(TransportError::TimedOut) if last_received.elapsed() < timings.idle => {
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            last_received = Instant::now();
            if let Err(category) = self.shared.check_connection(self.connection, &pin) {
                send_error(&mut connection, category);
                return Ok(());
            }
            match frame.kind {
                FrameKind::Heartbeat if frame.decode::<Heartbeat>().is_ok() => {}
                // The peer reports a failure and closes.
                FrameKind::Error => return Ok(()),
                // Commands have no handler in this increment; membership was checked above.
                FrameKind::Command => send_error(&mut connection, ErrorCategory::FeatureDisabled),
                _ => {
                    send_error(&mut connection, ErrorCategory::InvalidFrame);
                    return Err(WorkerEnd::Protocol);
                }
            }
        }
    }
}

fn deadline() -> Instant {
    Instant::now() + SEND_DEADLINE
}

/// Tells the peer why the connection ends. Delivery is best effort: the connection is closed
/// next either way, and the original reason is what the worker acts on.
fn send_error(connection: &mut HostConnection, category: ErrorCategory) {
    let retry = match category {
        ErrorCategory::InvalidFrame | ErrorCategory::LimitExceeded => Retry::Safe,
        _ => Retry::Reconcile,
    };
    let _delivered = connection.send(
        &ErrorMessage {
            category,
            retry,
            op: None,
            detail: None,
        },
        deadline(),
    );
}

fn check_interfaces(interfaces: &[IpAddr]) -> Result<(), HostError> {
    if interfaces.is_empty() {
        return Err(HostError::NoInterface);
    }
    if interfaces.len() > MAX_INTERFACES {
        return Err(HostError::TooManyInterfaces);
    }
    if let Some(address) = interfaces.iter().find(|address| address.is_unspecified()) {
        return Err(HostError::UnspecifiedAddress(*address));
    }
    Ok(())
}

/// Binds `port` on every interface; port 0 takes a free port on the first and reuses it.
fn bind_all(interfaces: &[IpAddr], port: u16) -> Result<Vec<TcpListener>, HostError> {
    let mut listeners = Vec::with_capacity(interfaces.len());
    let mut port = port;
    for interface in interfaces {
        let address = SocketAddr::new(*interface, port);
        let listener = TcpListener::bind(address)
            .and_then(|listener| {
                listener.set_nonblocking(true)?;
                Ok(listener)
            })
            .map_err(|error| HostError::Bind { address, error })?;
        if port == 0 {
            port = listener
                .local_addr()
                .map_err(|error| HostError::Bind { address, error })?
                .port();
        }
        listeners.push(listener);
    }
    Ok(listeners)
}

fn local_addresses(listeners: &[TcpListener]) -> Result<Vec<SocketAddr>, HostError> {
    listeners
        .iter()
        .map(|listener| {
            listener.local_addr().map_err(|error| HostError::Bind {
                address: SocketAddr::from(([0, 0, 0, 0], 0)),
                error,
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "host_tests.rs"]
mod tests;
