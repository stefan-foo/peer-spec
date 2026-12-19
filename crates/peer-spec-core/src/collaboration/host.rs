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
//! needs only Admit. A known person's key (D9) is admitted directly only while the session's
//! [`SessionAuthority`] gives it a role for this specification, and then with that role; it
//! produces [`HostEvent::Joined`]. A known person without access takes the first-time route. A
//! known name on another key is refused (`NameConflict`) and reported with
//! [`HostEvent::NameConflictRefused`]. A key revoked in this session never takes the
//! known-person route again: it needs a fresh Admit (REQ-084.7).
//!
//! Data (protocol §3): the data listener completes a handshake only for current members' keys
//! ([`tls::data_listener_config`]). A control attach issues a fresh group token (only its HMAC
//! tag is kept); the object and presence attaches must present it with the same key within the
//! attach window. One group per member: a new control attach closes the old group's sockets.
//! When any path of a group ends, the group ends and its unsent control queue is discarded.
//! Membership is checked again for every received frame.
//!
//! Replication (revision 2026-10-10): each path's worker thread serves its member alone, so a
//! slow or stalled guest delays only itself (its blocked send ends at the 5 s send deadline).
//! - Control: the guest's first message is [`Resume`]; the host verifies the guest's last record
//!   digest and then streams committed records in [`EventBatch`]es pulled from
//!   [`SessionAuthority::events_after`], up to the negotiated batch size and frame bound. Delivery
//!   is pull-based: [`HostSession::notify_committed`] (or a [`CommitNotifier`]) bumps a commit
//!   counter that every control worker checks each poll slice (20 ms), so catch-up and live
//!   delivery share one path and no per-member record queue exists. Commands run on the member's
//!   control worker, in order: the role is resolved again through [`SessionAuthority::role`]
//!   (no role ends the membership with `RoleDenied`), [`SessionAuthority::command`] executes it,
//!   the worker delivers the committed records and then sends the [`Receipt`]. The host sends a
//!   heartbeat after 2 seconds without other control output.
//! - Objects: [`ObjectRequest`]s are answered per digest with an [`ObjectReply`] and the object's
//!   chunks from [`SessionAuthority::object`]; to members that negotiated `attachments` also
//!   from [`SessionAuthority::attachment_object`], up to the larger attachment bound. A member
//!   that negotiated `design` may upload a design picture ([`ObjectUpload`] and its chunks),
//!   answered with an [`UploadReply`] once [`SessionAuthority::upload`] kept or refused it.
//! - Presence: a member's [`PresenceUpdate`]s (open file and code context, D16) are accepted at
//!   most every 200 ms; one that arrives sooner is kept as the member's pending latest update and
//!   accepted once the interval allows (protocol §6). Every presence worker sends the whole
//!   [`PresenceState`] on attach and on change, at most every 200 ms, and compares the presence
//!   version before it locks or copies the state. A member's entry exists while its presence
//!   path is attached and is hidden after [`HostTimings::presence_expiry`] without any frame on
//!   that path (guests send a heartbeat every 2 seconds), until its next frame. Every change of
//!   the presence (and the session's end) is announced to [`SessionAuthority::presence_changed`]
//!   with the new presence version. Agent activity and typing (SPEC-018 §8) are sent to, and
//!   taken from, only members that negotiated `presence-activity`; activity keeps its start on
//!   this device's clock and goes out with its age, and typing is a [`TypingLease`] the host
//!   clears after its last refresh ([`HostSession::expire_typing`]).
//!
//! Ending and resuming (revision 2026-10-10): the share domain persists members and ports;
//! [`HostSession::restore_member`] restores a member under its earlier ID when a share resumes on
//! its stored ports, and [`HostSession::await_delivery`] lets a session's end or a member's
//! removal reach connected members (bounded) before their connections close.
//!
//! State ownership: all session state sits behind one mutex in [`Shared`]; no socket operation
//! runs while it is held except non-blocking `shutdown`. Lock order: session state, then known
//! people. A share's durable admission acquires the writer and view before both, and keeps them
//! through commit; it does not call the network while any of these locks are held. Membership
//! and known people live in memory only: schema 17 must persist members
//! (`member_id`, `key_pin`, role, label, admitted time, revoked flag), the session's
//! `membership_version`, admission outcomes by operation (for idempotent retry across restart)
//! and the schema-17 `known_people` adapter used in the same transaction as each admission,
//! revocation or Forget (durable session security transactions are still P2),
//! behind the authority restore fence (protocol §1, §2.7).
//!
//! Dependency direction: uses `transport`, `tls`, `identity`, `pairing`, `invitation`, `trust`,
//! `enrollment`, `group`, `share` (the authority contract) and the codec.
use super::attachment_notes::{AttachmentNote, AttachmentNotes, MAX_ATTACHMENT_NOTES};
use super::design_notes::{DesignNote, DesignNotes, MAX_DESIGN_NOTES};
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
use super::protocol::command::{CommandEnvelope, Receipt, ReceiptState};
use super::protocol::control::{ErrorCategory, ErrorMessage, Heartbeat, Retry};
use super::protocol::events::{EventBatch, EventRecord};
use super::protocol::frame::{
    CHUNK_SIZE, ConnectionPath, Frame, FrameKind, FrameLimits, ObjectChunk,
};
use super::protocol::hello::{
    AGENT_REQUESTS, ATTACHMENTS, DESIGN, Hello, PRESENCE_ACTIVITY, ReceiveLimits,
};
use super::protocol::presence::{
    PresenceState, PresenceUpdate, presence_file, presence_repository,
};
use super::protocol::replication::{
    MAX_ATTACHMENT_OBJECT_BYTES, MAX_OBJECT_BYTES, ObjectReply, ObjectRequest, ObjectUpload,
    Resume, UploadOutcome, UploadReply,
};
use super::protocol::scalar::{Sequence, Sha256Digest, WireUuid};
use super::share::{
    ActivityRecord, AgentNote, AgentNotes, MAX_AGENT_NOTES, MemberIdentity, PresenceEntry,
    RepositoryState, SessionAuthority, TypingLease,
};
use super::tls::{self, AdmittedKeys};
use super::transport::{self, FramedConnection, OwnedFrame, PREFACE_DEADLINE, TransportError};
use super::trust::{AdmissionRefusal, AdmissionRoute, KnownPeople, MemberRole, TrustStoreError};
use crate::Workbench;
use ring::hmac;
use ring::rand::SystemRandom;
use rustls::{ServerConfig, ServerConnection};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::io;
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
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

/// Control output silence after which the host sends a heartbeat (protocol §6).
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(2);

/// Most event batches a control worker sends before it reads from its guest again.
const MAX_BATCHES_PER_TURN: usize = 8;

/// Shortest interval between two accepted presence updates of one member, and between two
/// presence states sent to one member (at most five per second).
const PRESENCE_INTERVAL: Duration = Duration::from_millis(200);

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
    /// A member whose presence path received no frame for this long is hidden from presence
    /// until its next frame (protocol §6: 2 s heartbeat, 6 s expiry).
    pub presence_expiry: Duration,
    /// How long a request whose pairing lifetime passed stays listed as expired before it
    /// leaves, so the host app can say so (SPEC-018 REQ-111.7).
    pub expired_shown: Duration,
}

impl Default for HostTimings {
    fn default() -> Self {
        Self {
            preface: PREFACE_DEADLINE,
            pairing_step: Duration::from_secs(10),
            pairing_lifetime: Duration::from_secs(120),
            attach_window: super::group::GROUP_ATTACH_WINDOW,
            idle: Duration::from_secs(10),
            presence_expiry: Duration::from_secs(6),
            expired_shown: Duration::from_secs(5),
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

impl RequestId {
    /// The request's number within its session, for interfaces that name a request.
    pub fn number(self) -> u64 {
        self.0
    }

    /// The request named by [`Self::number`]; an unknown number is refused as `NotPending` by
    /// every decision.
    pub fn from_number(number: u64) -> Self {
        Self(number)
    }
}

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
    /// Wall-clock time the request arrived, in milliseconds since the Unix epoch.
    pub arrived_at_ms: u64,
    /// The pairing lifetime passed: the guest was told, Admit and Decline are refused, and the
    /// request leaves after [`HostTimings::expired_shown`].
    pub expired: bool,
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
    /// A pending request's pairing lifetime passed; it is listed as expired until withdrawn.
    RequestExpired { request: RequestId },
    /// A known person joined directly with its role for this specification (D9, D10).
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

/// One shared session's listeners, threads and admission state.
///
/// Dropping it stops the session like [`Self::stop`].
pub struct HostSession {
    shared: Arc<Shared>,
    registration: Arc<CollaborationRegistration>,
    enrollment_addresses: Vec<SocketAddr>,
    data_addresses: Vec<SocketAddr>,
}

/// A first-time admission reserved under the host state lock. The guest cannot see the member
/// or its successful pairing outcome until [`Self::commit`] runs after durable storage commits.
pub(crate) struct PreparedAdmission<'a> {
    host: &'a HostSession,
    state: MutexGuard<'a, State>,
    known: MutexGuard<'a, KnownPeople>,
    previous: Option<super::trust::KnownPerson>,
    request: RequestId,
    pin: KeyPin,
    label: String,
    role: MemberRole,
    member: WireUuid,
    committed: bool,
}

/// Limits a departing member's control stream to its revocation record. A failed transaction
/// restores the earlier limit; a committed one keeps it until the member is removed.
pub(crate) struct DeliveryFence<'a> {
    host: &'a HostSession,
    member: WireUuid,
    previous: Option<Sequence>,
    committed: bool,
}

impl DeliveryFence<'_> {
    pub(crate) fn member(&self) -> WireUuid {
        self.member
    }

    pub(crate) fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for DeliveryFence<'_> {
    fn drop(&mut self) {
        if !self.committed {
            if let Some(record) = self.host.shared.state().members.get_mut(&self.member) {
                record.delivery_through = self.previous;
            }
        }
    }
}

impl PreparedAdmission<'_> {
    pub(crate) fn member(&self) -> WireUuid {
        self.member
    }

    /// Publishes the member and pairing result only after the caller's transaction committed.
    pub(crate) fn commit(mut self) {
        self.host.shared.finish_admission(
            &mut self.state,
            self.request,
            self.role,
            &self.label,
            self.member,
        );
        self.host.shared.push_event(
            &mut self.state,
            HostEvent::Admitted {
                member: self.member,
                label: self.label.clone(),
                pin: self.pin,
                role: self.role,
            },
        );
        self.committed = true;
    }
}

impl Drop for PreparedAdmission<'_> {
    fn drop(&mut self) {
        if !self.committed {
            match self.previous.take() {
                Some(person) => self.known.restore(person),
                None => {
                    self.known.forget(&self.pin);
                }
            }
        }
    }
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
    /// `authority` is the shared specification's domain side: it decides access and roles,
    /// executes commands and serves records and objects (see [`SessionAuthority`]).
    pub fn start(
        workbench: &Workbench,
        identity: &DeviceIdentity,
        known_people: Arc<Mutex<KnownPeople>>,
        authority: Arc<dyn SessionAuthority>,
        config: HostConfig,
    ) -> Result<Self, HostError> {
        let component = Arc::new(HostShutdown {
            worker: Mutex::new(None),
        });
        workbench.start_collaboration_component(component.clone(), |registration| {
            Self::start_registered(
                identity,
                known_people,
                authority,
                config,
                component,
                registration,
            )
        })
    }

    fn start_registered(
        identity: &DeviceIdentity,
        known_people: Arc<Mutex<KnownPeople>>,
        authority: Arc<dyn SessionAuthority>,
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
            authority,
            committed: AtomicU64::new(0),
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
                host_presence: None,
                host_repository: None,
                host_activity: None,
                host_typing: None,
            }),
            presence_version: AtomicU64::new(0),
            typing_leases: AtomicBool::new(false),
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
        self.listed_where(Pending::is_open)
    }

    /// What the host's request list shows, oldest first: the requests waiting for Admit or
    /// Decline and those that expired a moment ago (`expired`), which refuse both.
    pub fn listed(&self) -> Vec<PendingRequest> {
        self.listed_where(|pending| pending.ready && pending.decision.is_none())
    }

    fn listed_where(&self, listed: impl Fn(&Pending) -> bool) -> Vec<PendingRequest> {
        self.shared
            .state()
            .pending
            .iter()
            .filter(|pending| listed(pending))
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

    /// Reserves an admission while a caller with the durable writer commits its access and
    /// member record. This takes host state then known people; callers acquire the writer first.
    pub(crate) fn prepare_admission(
        &self,
        request: RequestId,
        role: MemberRole,
    ) -> Result<PreparedAdmission<'_>, AdmitError> {
        if self.shared.session_ended() {
            return Err(AdmitError::Ended);
        }
        let mut state = self.shared.state();
        let pending = state.open_pending(request)?;
        if pending.needs_code && !(pending.host_code_shown && pending.guest_code_shown) {
            return Err(AdmitError::CodeNotShown);
        }
        let (pin, label) = (pending.pin, pending.label.clone());
        let mut known = self.shared.known_people();
        let previous = known.get(&pin).cloned();
        known
            .remember(pin, &label, role, wall_clock_ms())
            .map_err(AdmitError::KnownPeople)?;
        Ok(PreparedAdmission {
            host: self,
            state,
            known,
            previous,
            request,
            pin,
            label,
            role,
            member: WireUuid(uuid::Uuid::new_v4()),
            committed: false,
        })
    }

    /// Declines a pending request; its invitation is consumed and nothing is remembered.
    pub fn decline(&self, request: RequestId) -> Result<(), AdmitError> {
        if self.shared.session_ended() {
            return Err(AdmitError::Ended);
        }
        let mut state = self.shared.state();
        self.shared.decline_locked(&mut state, request).map(|_| ())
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

    /// Restores a member admitted before the host app restarted, under its earlier member ID, so
    /// the guest's link reattaches with its key without pairing again (revision 2026-10-10,
    /// Resume). Call right after [`Self::start`]; a key that is already a member keeps its
    /// membership. Returns whether the member was restored.
    pub fn restore_member(
        &self,
        member: WireUuid,
        pin: KeyPin,
        label: &str,
        role: MemberRole,
    ) -> bool {
        let mut state = self.shared.state();
        if state.ended || state.members.contains_key(&member) || state.by_pin.contains_key(&pin) {
            return false;
        }
        state.membership_version += 1;
        state.members.insert(
            member,
            Member {
                pin,
                label: label.to_owned(),
                role,
                group: None,
                queue: VecDeque::new(),
                queued_bytes: 0,
                delivery_through: None,
                presence: None,
            },
        );
        state.by_pin.insert(pin, member);
        true
    }

    /// Waits until every connected member's control path (or only `member`'s) has sent the
    /// committed records through `through`, at most `grace`. Used to deliver a session's end or a
    /// member's revocation before the connections close. Returns whether everyone was reached;
    /// members without a connection group are not waited for.
    pub fn await_delivery(
        &self,
        through: Sequence,
        member: Option<WireUuid>,
        grace: Duration,
    ) -> bool {
        self.shared.notify_committed();
        let deadline = Instant::now() + grace;
        loop {
            let reached = {
                let state = self.shared.state();
                state
                    .members
                    .iter()
                    .filter(|(id, _)| member.is_none_or(|wanted| wanted == **id))
                    .filter_map(|(_, record)| record.group.as_ref())
                    .all(|group| group.delivered.is_some_and(|sent| sent >= through))
            };
            if reached {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(ACCEPT_POLL);
        }
    }

    /// Fences a member's control stream at `through` before the revocation transaction commits.
    /// The returned guard restores the prior limit if that transaction rolls back.
    pub(crate) fn fence_delivery(
        &self,
        pin: &KeyPin,
        through: Sequence,
    ) -> Option<DeliveryFence<'_>> {
        let mut state = self.shared.state();
        let member = *state.by_pin.get(pin)?;
        let record = state.members.get_mut(&member)?;
        let previous = record.delivery_through.replace(through);
        Some(DeliveryFence {
            host: self,
            member,
            previous,
            committed: false,
        })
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
        if record
            .presence
            .as_ref()
            .is_some_and(MemberPresence::is_visible)
        {
            self.shared.presence_changed();
        }
        state.close_member(member);
        if forget {
            self.shared.known_people().forget(&record.pin);
        }
        // `record` (with its queue) is dropped here: the unsent content is discarded.
        drop(record);
        true
    }

    /// Wakes every attached member's control writer after the authority committed records; each
    /// pulls them through [`SessionAuthority::events_after`] within one poll slice. Never blocks.
    pub fn notify_committed(&self) {
        self.shared.notify_committed();
    }

    /// A handle the authority keeps to call [`Self::notify_committed`] after its own commits. It
    /// does nothing once the session is gone.
    pub fn commit_notifier(&self) -> CommitNotifier {
        CommitNotifier {
            shared: Arc::downgrade(&self.shared),
        }
    }

    /// Sets the host's own open file (`None`: no file open). A path longer than the presence
    /// bound is shown as no open file.
    pub fn set_presence(&self, file: Option<String>) {
        let mut state = self.shared.state();
        let file = presence_file(file);
        if state.host_presence != file {
            state.host_presence = file;
            self.shared.presence_changed();
        }
    }

    /// Sets the host's own code context (D16; `None`: no code context). A branch longer than the
    /// presence bound is shortened.
    pub fn set_presence_repository(&self, repository: Option<RepositoryState>) {
        let mut state = self.shared.state();
        let repository = presence_repository(repository);
        if state.host_repository != repository {
            state.host_repository = repository;
            self.shared.presence_changed();
        }
    }

    /// Sets the host's own agent turn in a shared discussion (`None`: none). Only the domain's
    /// disclosed discussions may be named here (REQ-117.4).
    pub fn set_presence_activity(&self, activity: Option<ActivityRecord>) {
        let mut state = self.shared.state();
        if !ActivityRecord::same_turn(state.host_activity.as_ref(), activity.as_ref()) {
            state.host_activity = activity;
            self.shared.presence_changed();
        }
    }

    /// Reports that the host is typing in the disclosed discussion `discussion` (`None`: stopped).
    /// Each report renews a [`TypingLease`]; only a change of discussion is a presence change.
    pub fn set_presence_typing(&self, discussion: Option<WireUuid>) {
        let mut state = self.shared.state();
        let changed = state.host_typing.map(|typing| typing.discussion) != discussion;
        let now = Instant::now();
        state.host_typing = discussion.map(|discussion| TypingLease::renew(discussion, now));
        if discussion.is_some() {
            self.shared.typing_leases.store(true, Ordering::SeqCst);
        }
        if changed {
            self.shared.presence_changed();
        }
    }

    /// Clears every typing lease (the host's and the members') that ran out; a cleared one is a
    /// presence change. Reads only an atomic while no lease is held.
    pub fn expire_typing(&self) {
        if !self.shared.typing_leases.load(Ordering::SeqCst) {
            return;
        }
        let now = Instant::now();
        let mut state = self.shared.state();
        let mut expired = false;
        let mut held = false;
        let mut check = |typing: &mut Option<TypingLease>| match typing {
            Some(lease) if lease.active(now).is_none() => {
                *typing = None;
                expired = true;
            }
            Some(_) => held = true,
            None => {}
        };
        check(&mut state.host_typing);
        for record in state.members.values_mut() {
            if let Some(presence) = record.presence.as_mut() {
                check(&mut presence.typing);
            }
        }
        self.shared.typing_leases.store(held, Ordering::SeqCst);
        if expired {
            self.shared.presence_changed();
        }
    }

    /// Everyone's presence: the host first, then each member whose presence path is attached
    /// and not expired.
    pub fn presence(&self) -> Vec<PresenceEntry> {
        self.shared.state().presence()
    }

    /// Increases with every change of [`Self::presence`]; read without a lock, so a caller can
    /// skip copying an unchanged presence.
    pub fn presence_version(&self) -> u64 {
        self.shared.presence_version.load(Ordering::SeqCst)
    }

    /// [`Self::presence`] with each entry's device key pin (the host's own for the host entry)
    /// and the presence version it belongs to, read under one lock.
    pub fn presence_snapshot(&self) -> (u64, Vec<(KeyPin, PresenceEntry)>) {
        let state = self.shared.state();
        let version = self.shared.presence_version.load(Ordering::SeqCst);
        let entries = state
            .presence()
            .into_iter()
            .filter_map(|entry| match entry.member {
                None => Some((self.shared.host_pin, entry)),
                Some(member) => state.members.get(&member).map(|record| (record.pin, entry)),
            })
            .collect();
        (version, entries)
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
    #[cfg(test)]
    pub(crate) fn open_connections(&self) -> usize {
        self.shared.state().connections.len()
    }

    /// Stop sharing: refuses new requests, invalidates every invitation and admission path,
    /// closes every connection and joins every thread. Never waits on a guest beyond the
    /// deadlines of its socket operations.
    pub fn stop(self) -> Result<(), HostError> {
        self.shutdown()
    }

    /// Stops the listeners even when another owner still holds the session handle.
    pub(super) fn shutdown(&self) -> Result<(), HostError> {
        self.registration.stop();
        if self.shared.worker_panicked.load(Ordering::SeqCst) {
            return Err(HostError::ThreadPanicked);
        }
        Ok(())
    }
}

/// Wakes a session's control writers after a commit ([`HostSession::notify_committed`]). Holds
/// the session weakly: it neither keeps the session alive nor fails after it ended.
#[derive(Clone)]
pub struct CommitNotifier {
    shared: Weak<Shared>,
}

impl fmt::Debug for CommitNotifier {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CommitNotifier(..)")
    }
}

impl CommitNotifier {
    pub fn notify_committed(&self) {
        if let Some(shared) = self.shared.upgrade() {
            shared.notify_committed();
        }
    }

    /// Queues `notes` for every connected member that negotiated `agent-requests`; others never
    /// receive them. A member whose queue is full misses them until it resumes.
    pub fn queue_agent_notes(&self, notes: &AgentNotes) {
        if let Some(shared) = self.shared.upgrade() {
            shared.queue_agent_notes(notes);
        }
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
            // Nobody is present in an ended session.
            shared.presence_changed();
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
    /// The shared specification's domain side; called only without the state lock.
    authority: Arc<dyn SessionAuthority>,
    /// Counts commit notifications; control writers pull records when it changes.
    committed: AtomicU64,
    state: Mutex<State>,
    /// Increases with every presence change, always while `state` is held; presence writers
    /// compare it before they lock `state` or copy the presence.
    presence_version: AtomicU64,
    /// Some typing lease may be held: [`HostSession::expire_typing`] locks only then.
    typing_leases: AtomicBool,
    /// Signals events and decisions.
    changed: Condvar,
}

impl Shared {
    fn notify_committed(&self) {
        self.committed.fetch_add(1, Ordering::SeqCst);
    }

    fn queue_agent_notes(&self, notes: &AgentNotes) {
        if self.session_ended() {
            return;
        }
        let mut state = self.state();
        for record in state.members.values_mut() {
            let Some(group) = record.group.as_ref().filter(|group| group.agent_requests) else {
                continue;
            };
            let mut encoded = Vec::new();
            if notes.encode(&group.control_limits, &mut encoded).is_err()
                || record.queued_bytes + encoded.len() > CONTROL_QUEUE_BYTES
            {
                continue;
            }
            record.queued_bytes += encoded.len();
            record.queue.push_back(encoded);
        }
    }

    /// Records a presence change and announces its version to the authority; call while holding
    /// the state lock, so announcements follow version order.
    fn presence_changed(&self) {
        let version = self.presence_version.fetch_add(1, Ordering::SeqCst) + 1;
        self.authority.presence_changed(version);
    }

    /// The member's identity for one command or request with its current `role`, which is also
    /// recorded for [`HostSession::members`]; `None` when it is no longer a member.
    fn member_identity(&self, member: WireUuid, role: MemberRole) -> Option<MemberIdentity> {
        let mut state = self.state();
        let record = state.members.get_mut(&member)?;
        record.role = role;
        Some(MemberIdentity {
            member,
            pin: record.pin,
            label: record.label.clone(),
            role,
        })
    }

    /// Records the last record a member's control path sent, for [`HostSession::await_delivery`].
    fn record_delivered(&self, member: WireUuid, through: Sequence) {
        let mut state = self.state();
        if let Some(group) = state
            .members
            .get_mut(&member)
            .and_then(|record| record.group.as_mut())
        {
            group.delivered = Some(through);
        }
    }

    /// Ends the membership of a member the authority no longer gives a role: its paths close and
    /// its key leaves the data listener. Unlike revocation the key is not marked revoked, so a
    /// renewed access lets the known person join directly again.
    fn end_access(&self, member: WireUuid) {
        let mut state = self.state();
        let Some(record) = state.members.remove(&member) else {
            return;
        };
        state.by_pin.remove(&record.pin);
        state.membership_version += 1;
        if record
            .presence
            .as_ref()
            .is_some_and(MemberPresence::is_visible)
        {
            self.presence_changed();
        }
        state.close_member(member);
        self.push_event(&mut state, HostEvent::MemberDisconnected { member });
    }

    /// Accepts a member's presence update, or keeps it as the member's pending latest update
    /// (replacing an earlier pending one) when it follows the previous accepted one within
    /// [`PRESENCE_INTERVAL`]. Returns when the pending update is due for
    /// [`Self::accept_pending_presence`]; `None` when nothing is pending.
    fn update_presence(&self, member: WireUuid, update: PresenceUpdate) -> Option<Instant> {
        let mut state = self.state();
        let presence = state
            .members
            .get_mut(&member)
            .and_then(|record| record.presence.as_mut())?;
        let now = Instant::now();
        if let Some(due) = presence.next_accept(now) {
            presence.pending = Some(update);
            return Some(due);
        }
        presence.pending = None;
        if presence.accept(update, now) {
            self.presence_changed();
        }
        if presence.typing.is_some() {
            self.typing_leases.store(true, Ordering::SeqCst);
        }
        None
    }

    /// Accepts the member's pending presence update once [`PRESENCE_INTERVAL`] allows. Returns
    /// when it is due while it is still early; `None` when nothing is pending any more.
    fn accept_pending_presence(&self, member: WireUuid) -> Option<Instant> {
        let mut state = self.state();
        let presence = state
            .members
            .get_mut(&member)
            .and_then(|record| record.presence.as_mut())?;
        let now = Instant::now();
        if presence.pending.is_some()
            && let Some(due) = presence.next_accept(now)
        {
            return Some(due);
        }
        let update = presence.pending.take()?;
        if presence.accept(update, now) {
            self.presence_changed();
        }
        if presence.typing.is_some() {
            self.typing_leases.store(true, Ordering::SeqCst);
        }
        None
    }

    /// Hides (`expired`) or shows again the member's presence entry (protocol §6 expiry).
    fn set_presence_expired(&self, member: WireUuid, expired: bool) {
        let mut state = self.state();
        let Some(presence) = state
            .members
            .get_mut(&member)
            .and_then(|record| record.presence.as_mut())
        else {
            return;
        };
        if presence.expired != expired {
            presence.expired = expired;
            self.presence_changed();
        }
    }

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
        let pin = pending.pin;
        self.known_people()
            .remember(pin, label, role, wall_clock_ms())
            .map_err(AdmitError::KnownPeople)?;
        let member = WireUuid(uuid::Uuid::new_v4());
        Ok(self.finish_admission(state, request, role, label, member))
    }

    /// Records a validated admission while state is held. It has no fallible work or I/O.
    fn finish_admission(
        &self,
        state: &mut State,
        request: RequestId,
        role: MemberRole,
        label: &str,
        member: WireUuid,
    ) -> Admission {
        let pending = state
            .open_pending(request)
            .expect("reserved admission stays pending");
        let (op, pin, ticket) = (pending.op, pending.pin, pending.ticket);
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
                delivery_through: None,
                presence: None,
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
        admission
    }

    /// Declines the open request `request`: its invitation is consumed, the outcome recorded and
    /// nothing remembered. Returns the result the guest receives.
    fn decline_locked(
        &self,
        state: &mut State,
        request: RequestId,
    ) -> Result<AdmissionResult, AdmitError> {
        let pending = state.open_pending(request)?;
        let result = AdmissionResult::refused(AdmissionState::Declined);
        pending.decision = Some(result);
        let (op, pin, ticket) = (pending.op, pending.pin, pending.ticket);
        if let Some(ticket) = ticket {
            state.invitations.consume(ticket);
        }
        state.record_outcome(op, pin, result);
        self.changed.notify_all();
        Ok(result)
    }

    /// Decides how a verified request proceeds: refused, answered with an earlier result, or
    /// offered (and counted as pending until it ends).
    fn request(&self, request: &PairRequest, pin: KeyPin) -> Result<RequestDecision, DenyReason> {
        // The specification's access decides a known person's direct join and role (D9, D10);
        // resolved before the state lock, which never waits on the authority.
        let access = self.authority.role(&pin);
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
            Ok(AdmissionRoute::KnownPerson { label, .. }) => match access {
                Some(role) => AdmissionRoute::KnownPerson { label, role },
                None => mode_route(self.mode),
            },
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
            .filter(|pending| pending.is_undecided())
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
            AdmissionRoute::KnownPerson { label, .. } => (Some(label.clone()), false),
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
            arrived_at_ms: wall_clock_ms(),
            expired: false,
        });
        Ok(RequestDecision::Offer {
            request: id,
            known: known_person.is_some(),
        })
    }

    /// Completes `pin`'s request after its reveal: a known person is admitted at once with the
    /// specification's current role (D9), or declined when that access ended since the request;
    /// any other request becomes visible to the host person.
    fn revealed(
        &self,
        request: RequestId,
        pin: KeyPin,
        code: Option<ComparisonCode>,
    ) -> Result<Option<AdmissionResult>, AdmitError> {
        let mut state = self.state();
        if state.ended || self.session_ended() {
            return Err(AdmitError::Ended);
        }
        // Resolve under the state lock: a concurrent access removal must not admit a known
        // person using a role sampled before that removal.
        let access = self.authority.role(&pin);
        let pending = state
            .pending
            .iter_mut()
            .find(|pending| pending.id == request)
            .ok_or(AdmitError::NotPending)?;
        pending.ready = true;
        pending.code = code;
        if let Some(label) = pending.known.clone() {
            let Some(role) = access else {
                return self.decline_locked(&mut state, request).map(Some);
            };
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

    /// Marks a listed request whose pairing lifetime passed as expired, unless a decision came at
    /// the last moment: that decision is returned and still wins.
    fn expire(&self, request: RequestId) -> Option<AdmissionResult> {
        let mut state = self.state();
        let pending = state
            .pending
            .iter_mut()
            .find(|pending| pending.id == request)?;
        if pending.decision.is_some() || !pending.ready {
            return pending.decision;
        }
        pending.expired = true;
        self.push_event(&mut state, HostEvent::RequestExpired { request });
        None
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
            && state.end_group(member, group, self)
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
        agent_requests: bool,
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
                    state.end_group(member, old, self);
                }
                // Pictures uploaded in an earlier group wait for no command any more.
                self.authority.group_started(member);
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
                        agent_requests,
                        delivered: None,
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
                let id = group.id;
                if *path == GroupPath::Presence
                    && let Some(record) = state.members.get_mut(&member)
                {
                    record.presence = Some(MemberPresence {
                        file: None,
                        repository: None,
                        activity: None,
                        typing: None,
                        accepted: None,
                        pending: None,
                        expired: false,
                    });
                    self.presence_changed();
                }
                (id, None)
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

    /// The last record the member may receive during revocation, if fenced.
    fn delivery_limit(&self, member: WireUuid) -> DeliveryLimit {
        match self.state().members.get(&member) {
            Some(record) => match record.delivery_through {
                Some(through) => DeliveryLimit::Through(through),
                None => DeliveryLimit::Unlimited,
            },
            None => DeliveryLimit::Removed,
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
        if record.delivery_through.is_some() {
            return Vec::new();
        }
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
    /// The host's own open file.
    host_presence: Option<String>,
    /// The host's own code context (D16).
    host_repository: Option<RepositoryState>,
    /// The host's own agent turn in a disclosed discussion.
    host_activity: Option<ActivityRecord>,
    /// The disclosed discussion the host is typing in, until its lease ends.
    host_typing: Option<TypingLease>,
}

impl State {
    /// The host first, then members with an attached presence path that has not expired, by ID.
    fn presence(&self) -> Vec<PresenceEntry> {
        let now = Instant::now();
        let typing = |typing: &Option<TypingLease>| typing.and_then(|typing| typing.active(now));
        let mut members: Vec<_> = self
            .members
            .iter()
            .filter_map(|(member, record)| {
                let presence = record.presence.as_ref().filter(|p| p.is_visible())?;
                Some(PresenceEntry {
                    member: Some(*member),
                    file: presence.file.clone(),
                    repository: presence.repository.clone(),
                    activity: presence.activity.map(|activity| activity.at(now)),
                    typing: typing(&presence.typing),
                })
            })
            .collect();
        members.sort_by_key(|entry| entry.member);
        let mut entries = vec![PresenceEntry {
            member: None,
            file: self.host_presence.clone(),
            repository: self.host_repository.clone(),
            activity: self.host_activity.map(|activity| activity.at(now)),
            typing: typing(&self.host_typing),
        }];
        entries.extend(members);
        entries
    }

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
    /// discards the member's unsent queue; a visible presence entry leaving is a presence change
    /// of `shared`, whose state this is. Returns whether it was active.
    fn end_group(&mut self, member: WireUuid, group: u64, shared: &Shared) -> bool {
        let Some(record) = self.members.get_mut(&member) else {
            return false;
        };
        if record.group.as_ref().map(|active| active.id) != Some(group) {
            return false;
        }
        record.group = None;
        record.queue.clear();
        record.queued_bytes = 0;
        if record
            .presence
            .take()
            .is_some_and(|presence| presence.is_visible())
        {
            shared.presence_changed();
        }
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
    /// Last event this member may receive while its revocation is being delivered.
    delivery_through: Option<Sequence>,
    /// Present while the member's presence path is attached.
    presence: Option<MemberPresence>,
}

/// A member's transient presence.
struct MemberPresence {
    file: Option<String>,
    repository: Option<RepositoryState>,
    /// The member's agent turn, counted from the age its update gave.
    activity: Option<ActivityRecord>,
    /// The discussion the member is typing in, until its lease ends.
    typing: Option<TypingLease>,
    /// When the last update was accepted; the next is accepted [`PRESENCE_INTERVAL`] later.
    accepted: Option<Instant>,
    /// The latest update that arrived within [`PRESENCE_INTERVAL`] of the accepted one.
    pending: Option<PresenceUpdate>,
    /// No frame arrived on the presence path for [`HostTimings::presence_expiry`].
    expired: bool,
}

impl MemberPresence {
    fn is_visible(&self) -> bool {
        !self.expired
    }

    /// When the next update may be accepted, if not yet at `now`.
    fn next_accept(&self, now: Instant) -> Option<Instant> {
        let due = self.accepted? + PRESENCE_INTERVAL;
        (now < due).then_some(due)
    }

    /// Accepts `update` at `now`; whether the visible presence changed.
    /// The activity's start is kept while the update names the same turn, and typing renews its
    /// lease without a change unless the discussion changed.
    fn accept(&mut self, update: PresenceUpdate, now: Instant) -> bool {
        self.accepted = Some(now);
        let activity = update
            .activity
            .as_ref()
            .map(|activity| ActivityRecord::received(activity, now));
        let same_activity = ActivityRecord::same_turn(self.activity.as_ref(), activity.as_ref());
        let typing = update.typing.map(|typing| typing.discussion);
        let changed = self.file != update.file
            || self.repository != update.repository
            || !same_activity
            || self.typing.map(|typing| typing.discussion) != typing;
        self.file = update.file;
        self.repository = update.repository;
        if !same_activity {
            self.activity = activity;
        }
        self.typing = typing.map(|discussion| TypingLease::renew(discussion, now));
        changed && self.is_visible()
    }
}

/// A member's active connection group. The token itself is not kept, only its HMAC tag.
struct Group {
    id: u64,
    tag: [u8; 32],
    issued: Instant,
    objects: bool,
    presence: bool,
    control_limits: FrameLimits,
    /// The control path negotiated `agent-requests`: it receives [`AgentNotes`].
    agent_requests: bool,
    /// The last record the group's control path sent.
    delivered: Option<Sequence>,
}

struct Pending {
    id: RequestId,
    op: WireUuid,
    pin: KeyPin,
    label: String,
    arrival: Arrival,
    ticket: Option<InvitationTicket>,
    /// The remembered label of a known person (D9); the role is read again at the reveal.
    known: Option<String>,
    needs_code: bool,
    code: Option<ComparisonCode>,
    /// The reveal was verified; the host person may decide.
    ready: bool,
    host_code_shown: bool,
    guest_code_shown: bool,
    decision: Option<AdmissionResult>,
    arrived_at_ms: u64,
    /// The pairing lifetime passed; listed until the worker ends the request.
    expired: bool,
}

impl Pending {
    /// Neither decided nor expired: counts toward [`MAX_PENDING_REQUESTS`] even before its
    /// reveal is verified.
    fn is_undecided(&self) -> bool {
        self.decision.is_none() && !self.expired
    }

    /// Waiting for the host person's Admit or Decline.
    fn is_open(&self) -> bool {
        self.ready && self.is_undecided()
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
            arrived_at_ms: self.arrived_at_ms,
            expired: self.expired,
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
        match self.shared.revealed(request_id, guest, code) {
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
        if let Some(result) = self.shared.expire(request_id) {
            connection.send(&result, deadline())?;
            return Ok(());
        }
        connection.send(
            &AdmissionResult::refused(AdmissionState::Expired),
            deadline(),
        )?;
        drop(connection);
        // The request stays listed as expired for a moment (REQ-111.7); the worker keeps its
        // enrollment slot meanwhile.
        let shown = Instant::now() + timings.expired_shown;
        while Instant::now() < shown && !self.shared.stopping.load(Ordering::SeqCst) {
            std::thread::sleep(POLL_SLICE);
        }
        let _undecided = guard.finish();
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
        let accepted = match self.shared.attach(
            self.connection,
            pin,
            &attach,
            control_limits,
            connection.negotiated().has(AGENT_REQUESTS),
        ) {
            Ok(accepted) => accepted,
            Err(category) => {
                send_error(&mut connection, category);
                return Ok(());
            }
        };
        connection.send(&accepted, deadline())?;
        connection.set_limits(FrameLimits::negotiated(path, connection.negotiated()));
        let mut path_connection = PathConnection {
            connection,
            pin,
            member: accepted.member,
            last_received: Instant::now(),
            idle: timings.idle,
        };
        match path {
            ConnectionPath::Objects => self.serve_objects(&mut path_connection),
            ConnectionPath::Presence => self.serve_presence(&mut path_connection),
            _ => self.serve_control(&mut path_connection),
        }
    }

    /// Receives the next frame within `wait`: `None` when none arrived (or a heartbeat did).
    /// Ends the path when the guest was idle too long, is no longer a member of this group, or
    /// reported an error.
    fn next_frame(
        &self,
        path: &mut PathConnection,
        wait: Duration,
    ) -> Result<Option<OwnedFrame>, WorkerEnd> {
        if self.shared.stopping.load(Ordering::SeqCst) {
            return Err(WorkerEnd::Stopped);
        }
        let frame = match path.connection.receive(Instant::now() + wait) {
            Ok(frame) => frame,
            Err(TransportError::TimedOut) if path.last_received.elapsed() < path.idle => {
                return Ok(None);
            }
            Err(error) => return Err(error.into()),
        };
        path.last_received = Instant::now();
        if let Err(category) = self.shared.check_connection(self.connection, &path.pin) {
            send_error(&mut path.connection, category);
            return Err(WorkerEnd::Protocol);
        }
        match frame.kind {
            FrameKind::Heartbeat if frame.decode::<Heartbeat>().is_ok() => Ok(None),
            // The peer reports a failure and closes.
            FrameKind::Error => Err(WorkerEnd::Protocol),
            _ => Ok(Some(frame)),
        }
    }

    /// Decodes a frame of the expected kind; anything else ends the path with `InvalidFrame`.
    fn decode<M: ControlMessage>(
        path: &mut PathConnection,
        frame: &OwnedFrame,
    ) -> Result<M, WorkerEnd> {
        frame.decode::<M>().map_err(|error| {
            send_error(&mut path.connection, error.category());
            WorkerEnd::Protocol
        })
    }

    /// The member's current role from the authority. Without one the membership ends with
    /// `RoleDenied` (for the operation `op`, if any) and so does this path.
    fn current_role(
        &self,
        path: &mut PathConnection,
        op: Option<WireUuid>,
    ) -> Result<MemberIdentity, WorkerEnd> {
        let identity = self
            .shared
            .authority
            .role(&path.pin)
            .and_then(|role| self.shared.member_identity(path.member, role));
        identity.ok_or_else(|| {
            send_failure(&mut path.connection, ErrorCategory::RoleDenied, op);
            self.shared.end_access(path.member);
            WorkerEnd::Protocol
        })
    }

    /// A missing member ends its worker; it must never be treated as an unlimited stream.
    fn checked_delivery_limit(&self, member: WireUuid) -> Result<Option<Sequence>, WorkerEnd> {
        match self.shared.delivery_limit(member) {
            DeliveryLimit::Unlimited => Ok(None),
            DeliveryLimit::Through(through) => Ok(Some(through)),
            DeliveryLimit::Removed => Err(WorkerEnd::Protocol),
        }
    }

    /// The control path: queued control messages, Resume, event delivery, commands and
    /// receipts, and heartbeats.
    fn serve_control(&self, path: &mut PathConnection) -> Result<(), WorkerEnd> {
        let negotiated = path.connection.negotiated().limits;
        let mut delivery: Option<Delivery> = None;
        let mut seen_commit = 0;
        let mut last_sent = Instant::now();
        loop {
            let queued = self.shared.take_queue(self.connection);
            if !queued.is_empty() {
                path.connection.send_encoded(&queued, deadline())?;
                last_sent = Instant::now();
            }
            if let Some(delivery) = delivery.as_mut() {
                let commit = self.shared.committed.load(Ordering::SeqCst);
                if commit != seen_commit || !delivery.caught_up {
                    seen_commit = commit;
                    if self.deliver(path, delivery, &negotiated)? {
                        last_sent = Instant::now();
                    }
                }
            }
            if last_sent.elapsed() >= HEARTBEAT_INTERVAL {
                path.connection.send(&Heartbeat {}, deadline())?;
                last_sent = Instant::now();
            }
            let wait = match &delivery {
                Some(delivery) if !delivery.caught_up => Duration::from_millis(1),
                _ => POLL_SLICE,
            };
            let Some(frame) = self.next_frame(path, wait)? else {
                continue;
            };
            match (frame.kind, &mut delivery) {
                (FrameKind::Resume, slot) if slot.is_none() => {
                    let resume: Resume = Self::decode(path, &frame)?;
                    *slot = Some(self.resume(path, &resume)?);
                    if self.checked_delivery_limit(path.member)?.is_none() {
                        // Outcomes may have changed while the member was away. A revoked
                        // member receives only records through its final revocation event.
                        self.send_agent_notes(path, |authority| authority.agent_outcomes())?;
                        self.send_attachment_notes(path, |authority| {
                            authority.all_attachment_notes()
                        })?;
                        self.send_design_notes(path, |authority| authority.all_design_notes())?;
                    }
                }
                (FrameKind::Command, Some(position)) => {
                    let command: CommandEnvelope = Self::decode(path, &frame)?;
                    let receipt = self.command(path, &command)?;
                    // The guest receives the operation's records before its receipt.
                    self.deliver(path, position, &negotiated)?;
                    path.connection.send(&receipt, deadline())?;
                    last_sent = Instant::now();
                }
                _ => {
                    send_error(&mut path.connection, ErrorCategory::InvalidFrame);
                    return Err(WorkerEnd::Protocol);
                }
            }
        }
    }

    /// Checks the guest's resume point against the host's record at that sequence.
    fn resume(&self, path: &mut PathConnection, resume: &Resume) -> Result<Delivery, WorkerEnd> {
        let cutoff = self.checked_delivery_limit(path.member)?;
        let Some((seq, hash)) = resume.applied() else {
            return Ok(Delivery {
                after: None,
                caught_up: false,
            });
        };
        if cutoff.is_some_and(|through| seq > through) {
            send_error(&mut path.connection, ErrorCategory::RoleDenied);
            return Err(WorkerEnd::Protocol);
        }
        let before = seq.0.checked_sub(1).map(Sequence);
        let record = match self.shared.authority.events_after(before, 1) {
            Ok(records) => records.into_iter().next(),
            Err(category) => {
                send_error(&mut path.connection, category);
                return Err(WorkerEnd::Protocol);
            }
        };
        let record =
            record.filter(|record| record.seq == seq && record.chain_digest().ok() == Some(hash));
        let Some(record) = record else {
            send_error(&mut path.connection, ErrorCategory::HistoryMismatch);
            return Err(WorkerEnd::Protocol);
        };
        // Replaying the exact accepted checkpoint confirms Resume even when no newer event
        // exists. Replicas already verify and ignore an identical last-applied record.
        let bytes = record.encode().map_err(|_| WorkerEnd::Protocol)?;
        let limits = &path.connection.negotiated().limits;
        let frame_limits =
            FrameLimits::negotiated(ConnectionPath::Control, path.connection.negotiated());
        let frame =
            batch_frames(&[bytes], limits, &frame_limits).map_err(|_| WorkerEnd::Protocol)?;
        path.connection.send_encoded(&frame, deadline())?;
        Ok(Delivery {
            after: Some(seq),
            caught_up: false,
        })
    }

    /// Runs one command for the member, in arrival order on this worker.
    fn command(
        &self,
        path: &mut PathConnection,
        command: &CommandEnvelope,
    ) -> Result<Receipt, WorkerEnd> {
        if command.session != self.shared.session || command.epoch != self.shared.epoch {
            return Ok(Receipt {
                op: command.op,
                state: ReceiptState::Failed,
                through_seq: None,
                result: None,
                failure: Some(ErrorCategory::NotAdmitted),
            });
        }
        let identity = self.current_role(path, Some(command.op))?;
        Ok(self.shared.authority.command(&identity, command))
    }

    /// Sends committed records after the delivery position, at most [`MAX_BATCHES_PER_TURN`]
    /// batches. Returns whether anything was sent; marks the delivery caught up when the
    /// authority had no more records.
    fn deliver(
        &self,
        path: &mut PathConnection,
        delivery: &mut Delivery,
        negotiated: &ReceiveLimits,
    ) -> Result<bool, WorkerEnd> {
        let limit = negotiated.event_batch_events as usize;
        let frame_limits =
            FrameLimits::negotiated(ConnectionPath::Control, path.connection.negotiated());
        let mut sent = false;
        for _ in 0..MAX_BATCHES_PER_TURN {
            if self
                .checked_delivery_limit(path.member)?
                .is_some_and(|through| delivery.after.is_some_and(|after| after >= through))
            {
                delivery.caught_up = true;
                return Ok(sent);
            }
            let mut records = match self.shared.authority.events_after(delivery.after, limit) {
                Ok(records) => records,
                Err(category) => {
                    send_error(&mut path.connection, category);
                    return Err(WorkerEnd::Protocol);
                }
            };
            let cutoff = self.checked_delivery_limit(path.member)?;
            if let Some(through) = cutoff {
                records.retain(|record| record.seq <= through);
            }
            let Some(last) = records.last().map(|record| record.seq) else {
                delivery.caught_up = true;
                return Ok(sent);
            };
            let full = records.len() >= limit && cutoff.is_none_or(|through| last < through);
            let encoded = records
                .iter()
                .map(EventRecord::encode)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| WorkerEnd::Protocol)?;
            let frames = match batch_frames(&encoded, negotiated, &frame_limits) {
                Ok(frames) => frames,
                Err(category) => {
                    send_error(&mut path.connection, category);
                    return Err(WorkerEnd::Protocol);
                }
            };
            self.checked_delivery_limit(path.member)?;
            path.connection.send_encoded(&frames, deadline())?;
            if self.checked_delivery_limit(path.member)?.is_none() {
                self.send_agent_notes(path, |authority| authority.agent_notes(&records))?;
                self.send_attachment_notes(path, |authority| authority.attachment_notes(&records))?;
                self.send_design_notes(path, |authority| authority.design_notes(&records))?;
            }
            sent = true;
            delivery.after = Some(last);
            self.shared.record_delivered(path.member, last);
            if !full {
                delivery.caught_up = true;
                return Ok(sent);
            }
        }
        delivery.caught_up = false;
        Ok(sent)
    }

    /// Sends the notes `read` yields from the authority to a control path that negotiated
    /// `capability`, in messages of at most `limit` notes built by `message`; a path without the
    /// capability gets none and `read` does not run.
    fn send_notes<N: Clone, M: ControlMessage>(
        &self,
        path: &mut PathConnection,
        capability: &str,
        read: impl FnOnce(&dyn SessionAuthority) -> Vec<N>,
        limit: usize,
        message: impl Fn(Vec<N>) -> M,
    ) -> Result<(), WorkerEnd> {
        if !path.connection.negotiated().has(capability) {
            return Ok(());
        }
        let notes = read(self.shared.authority.as_ref());
        if self.checked_delivery_limit(path.member)?.is_some() {
            return Ok(());
        }
        for chunk in notes.chunks(limit) {
            if self.checked_delivery_limit(path.member)?.is_some() {
                return Ok(());
            }
            path.connection.send(&message(chunk.to_vec()), deadline())?;
        }
        Ok(())
    }

    /// [`Self::send_notes`] of agent notes (`agent-requests`).
    fn send_agent_notes(
        &self,
        path: &mut PathConnection,
        read: impl FnOnce(&dyn SessionAuthority) -> Vec<AgentNote>,
    ) -> Result<(), WorkerEnd> {
        self.send_notes(path, AGENT_REQUESTS, read, MAX_AGENT_NOTES, |notes| {
            AgentNotes { notes }
        })
    }

    /// [`Self::send_notes`] of attachment notes (`attachments`).
    fn send_attachment_notes(
        &self,
        path: &mut PathConnection,
        read: impl FnOnce(&dyn SessionAuthority) -> Vec<AttachmentNote>,
    ) -> Result<(), WorkerEnd> {
        self.send_notes(path, ATTACHMENTS, read, MAX_ATTACHMENT_NOTES, |notes| {
            AttachmentNotes { notes }
        })
    }

    /// Sends the design notes `read` yields (`design`) to a control path that also negotiated
    /// `attachments`, since a note names its pictures' attachments: one note per message, and a
    /// note too large for the negotiated control bound is not sent (the member sees the plain
    /// message with its attachments) rather than ending the path.
    fn send_design_notes(
        &self,
        path: &mut PathConnection,
        read: impl FnOnce(&dyn SessionAuthority) -> Vec<DesignNote>,
    ) -> Result<(), WorkerEnd> {
        let negotiated = path.connection.negotiated();
        if !negotiated.has(DESIGN) || !negotiated.has(ATTACHMENTS) {
            return Ok(());
        }
        let limits = FrameLimits::negotiated(ConnectionPath::Control, negotiated);
        let notes = read(self.shared.authority.as_ref());
        if self.checked_delivery_limit(path.member)?.is_some() {
            return Ok(());
        }
        let mut out = Vec::new();
        for chunk in notes.chunks(MAX_DESIGN_NOTES) {
            if self.checked_delivery_limit(path.member)?.is_some() {
                return Ok(());
            }
            out.clear();
            let message = DesignNotes {
                notes: chunk.to_vec(),
            };
            if message.encode(&limits, &mut out).is_err() {
                crate::diagnostics_log::warning(
                    "lan.host",
                    format_args!("A design request is too large to share its places."),
                );
                continue;
            }
            path.connection.send_encoded(&out, deadline())?;
        }
        Ok(())
    }

    /// The object path: each request is answered per digest with a reply and the object's
    /// chunks; with `design`, an upload is received and answered.
    fn serve_objects(&self, path: &mut PathConnection) -> Result<(), WorkerEnd> {
        let limits = FrameLimits::negotiated(ConnectionPath::Objects, path.connection.negotiated());
        let uploads = path.connection.negotiated().has(DESIGN);
        loop {
            let Some(frame) = self.next_frame(path, POLL_SLICE)? else {
                continue;
            };
            match frame.kind {
                FrameKind::ObjectRequest => {
                    let request: ObjectRequest = Self::decode(path, &frame)?;
                    for digest in request.digests {
                        if self.shared.authority.role(&path.pin).is_none() {
                            return Err(WorkerEnd::Protocol);
                        }
                        self.send_object(path, &limits, digest)?;
                    }
                }
                FrameKind::ObjectUpload if uploads => {
                    let upload: ObjectUpload = Self::decode(path, &frame)?;
                    self.receive_upload(path, upload)?;
                }
                _ => {
                    send_error(&mut path.connection, ErrorCategory::InvalidFrame);
                    return Err(WorkerEnd::Protocol);
                }
            }
        }
    }

    /// Receives the chunks of `upload` in order and answers with an [`UploadReply`]: the outcome
    /// of [`SessionAuthority::upload`] when the member may post (Commenter or above), which is
    /// checked before any chunk is read; otherwise the chunks are read and dropped unbuffered and
    /// the upload is refused. Chunks that do not continue the upload end the path with
    /// `InvalidFrame`.
    fn receive_upload(
        &self,
        path: &mut PathConnection,
        upload: ObjectUpload,
    ) -> Result<(), WorkerEnd> {
        let Some(role) = self.shared.authority.role(&path.pin) else {
            return Err(WorkerEnd::Protocol);
        };
        let may_post = role >= MemberRole::Commenter;
        // At most MAX_UPLOAD_BYTES, checked when the offer was decoded.
        let size = usize::try_from(upload.size).map_err(|_| WorkerEnd::Protocol)?;
        let mut bytes = Vec::with_capacity(if may_post { size } else { 0 });
        for index in 0..size.div_ceil(CHUNK_SIZE) {
            let frame = loop {
                if let Some(frame) = self.next_frame(path, POLL_SLICE)? {
                    break frame;
                }
            };
            let expected = (size - index * CHUNK_SIZE).min(CHUNK_SIZE);
            let chunk = ObjectChunk::decode(Frame {
                kind: frame.kind,
                payload: &frame.payload,
            })
            .ok()
            .filter(|chunk| {
                chunk.object == upload.object
                    && usize::try_from(chunk.index).ok() == Some(index)
                    && chunk.data.len() == expected
            });
            let Some(chunk) = chunk else {
                send_error(&mut path.connection, ErrorCategory::InvalidFrame);
                return Err(WorkerEnd::Protocol);
            };
            if may_post {
                bytes.extend_from_slice(chunk.data);
            }
        }
        let outcome = if may_post {
            if self.shared.authority.role(&path.pin).is_none() {
                return Err(WorkerEnd::Protocol);
            }
            self.shared
                .authority
                .upload(path.member, &upload.object, &bytes)
        } else {
            UploadOutcome::Refused
        };
        path.connection.send(
            &UploadReply {
                object: upload.object,
                outcome,
            },
            deadline(),
        )?;
        Ok(())
    }

    fn send_object(
        &self,
        path: &mut PathConnection,
        limits: &FrameLimits,
        digest: Sha256Digest,
    ) -> Result<(), WorkerEnd> {
        // Attachment objects are served only to a peer that negotiated `attachments`, and may be
        // larger than a source object.
        let bytes = self
            .shared
            .authority
            .object(&digest)
            .filter(|bytes| bytes.len() as u64 <= MAX_OBJECT_BYTES)
            .or_else(|| {
                path.connection
                    .negotiated()
                    .has(ATTACHMENTS)
                    .then(|| self.shared.authority.attachment_object(&digest))
                    .flatten()
                    .filter(|bytes| bytes.len() as u64 <= MAX_ATTACHMENT_OBJECT_BYTES)
            });
        let reply = ObjectReply {
            object: digest,
            size: bytes.as_ref().map(|bytes| bytes.len() as u64),
        };
        if self.shared.authority.role(&path.pin).is_none() {
            return Err(WorkerEnd::Protocol);
        }
        path.connection.send(&reply, deadline())?;
        let Some(bytes) = bytes else {
            return Ok(());
        };
        let mut out = Vec::new();
        for (index, data) in bytes.chunks(CHUNK_SIZE).enumerate() {
            out.clear();
            ObjectChunk {
                object: digest,
                // At most MAX_OBJECT_BYTES / CHUNK_SIZE chunks.
                index: u32::try_from(index).map_err(|_| WorkerEnd::Protocol)?,
                data,
            }
            .encode(limits, &mut out)
            .map_err(|_| WorkerEnd::Protocol)?;
            path.connection.send_encoded(&out, deadline())?;
        }
        Ok(())
    }

    /// The presence path: accepts throttled updates (the latest pending one once the interval
    /// allows), hides the member's entry after [`HostTimings::presence_expiry`] without a frame,
    /// and sends the whole state on attach and on change, at most every [`PRESENCE_INTERVAL`].
    fn serve_presence(&self, path: &mut PathConnection) -> Result<(), WorkerEnd> {
        let expiry = self.timings().presence_expiry;
        let mut sent_version = None;
        let mut last_sent: Option<Instant> = None;
        let mut pending_due: Option<Instant> = None;
        let mut expired = false;
        loop {
            if self.shared.delivery_limit(path.member) != DeliveryLimit::Unlimited {
                return Err(WorkerEnd::Protocol);
            }
            if pending_due.is_some_and(|due| Instant::now() >= due) {
                pending_due = self.shared.accept_pending_presence(path.member);
            }
            if !expired && path.last_received.elapsed() >= expiry {
                self.shared.set_presence_expired(path.member, true);
                expired = true;
            }
            let due = last_sent.is_none_or(|sent| sent.elapsed() >= PRESENCE_INTERVAL);
            if due && sent_version != Some(self.shared.presence_version.load(Ordering::SeqCst)) {
                let (version, entries) = {
                    let state = self.shared.state();
                    let version = self.shared.presence_version.load(Ordering::SeqCst);
                    (version, state.presence())
                };
                if self.shared.delivery_limit(path.member) != DeliveryLimit::Unlimited {
                    return Err(WorkerEnd::Protocol);
                }
                let activity = path.connection.negotiated().has(PRESENCE_ACTIVITY);
                path.connection
                    .send(&PresenceState { entries }.for_peer(activity), deadline())?;
                sent_version = Some(version);
                last_sent = Some(Instant::now());
            }
            let received = path.last_received;
            let frame = self.next_frame(path, POLL_SLICE)?;
            if expired && path.last_received != received {
                self.shared.set_presence_expired(path.member, false);
                expired = false;
            }
            let Some(frame) = frame else {
                continue;
            };
            if frame.kind != FrameKind::PresenceUpdate {
                send_error(&mut path.connection, ErrorCategory::InvalidFrame);
                return Err(WorkerEnd::Protocol);
            }
            let update: PresenceUpdate = Self::decode(path, &frame)?;
            // A peer without the capability never sends these; ignore them if it does.
            let update = update.for_peer(path.connection.negotiated().has(PRESENCE_ACTIVITY));
            pending_due = self.shared.update_presence(path.member, update);
        }
    }
}

/// One attached data connection of a member's group, as its worker serves it.
struct PathConnection {
    connection: HostConnection,
    pin: KeyPin,
    member: WireUuid,
    last_received: Instant,
    idle: Duration,
}

/// A control path's event delivery position after Resume.
struct Delivery {
    /// The last record sent; `None` before genesis.
    after: Option<Sequence>,
    /// The authority had no record after `after` at the last pull.
    caught_up: bool,
}

/// The current member's outbound limit. Removal is distinct from an unlimited live member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeliveryLimit {
    Unlimited,
    Through(Sequence),
    Removed,
}

/// Encodes `records` as event batch frames, each within the negotiated batch size and control
/// frame bound. A record that does not fit a batch alone is `LimitExceeded`.
fn batch_frames(
    records: &[Vec<u8>],
    negotiated: &ReceiveLimits,
    frame_limits: &FrameLimits,
) -> Result<Vec<u8>, ErrorCategory> {
    let bound = frame_limits
        .max_payload(FrameKind::EventBatch)
        .ok_or(ErrorCategory::InvalidFrame)? as usize;
    let mut out = Vec::new();
    let mut batch: Vec<&[u8]> = Vec::new();
    // The count prefix, then a length prefix per record.
    let mut size = 2;
    for record in records {
        let added = 4 + record.len();
        if !batch.is_empty() && size + added > bound {
            EventBatch::encode(&batch, negotiated, frame_limits, &mut out)
                .map_err(|_| ErrorCategory::LimitExceeded)?;
            batch.clear();
            size = 2;
        }
        batch.push(record);
        size += added;
    }
    if !batch.is_empty() {
        EventBatch::encode(&batch, negotiated, frame_limits, &mut out)
            .map_err(|_| ErrorCategory::LimitExceeded)?;
    }
    Ok(out)
}

fn deadline() -> Instant {
    Instant::now() + SEND_DEADLINE
}

/// Tells the peer why the connection ends. Delivery is best effort: the connection is closed
/// next either way, and the original reason is what the worker acts on.
fn send_error(connection: &mut HostConnection, category: ErrorCategory) {
    send_failure(connection, category, None);
}

/// [`send_error`] for the operation `op`, when the failure answers one.
fn send_failure(connection: &mut HostConnection, category: ErrorCategory, op: Option<WireUuid>) {
    let retry = match category {
        ErrorCategory::InvalidFrame | ErrorCategory::LimitExceeded => Retry::Safe,
        _ => Retry::Reconcile,
    };
    let _delivered = connection.send(
        &ErrorMessage {
            category,
            retry,
            op,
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
