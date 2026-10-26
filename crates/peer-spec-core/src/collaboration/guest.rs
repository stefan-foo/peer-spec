//! The guest side of joining a session (SPEC-009 protocol §2.4–§2.8, §3; D6, D9).
//!
//! [`join`] runs on the caller's thread and blocks until the guest is admitted with its
//! connection group open, refused, cancelled or past a deadline:
//!
//! 1. the expected host key comes from the invitation's pin and the remembered known hosts
//!    ([`KnownHosts::expectation`]); a remembered key that differs from the invitation's is
//!    refused before connecting, and a presented key that differs from the expectation aborts the
//!    TLS handshake before anything is sent;
//! 2. the pinned TLS enrollment connection, Hello, `PairRequest` with the nonce commitment,
//!    `PairOffer` (a weaker mode than the invitation or the discovery hint promised is refused),
//!    `PairReveal`, and in a Secured first-time pairing the comparison code handed to
//!    `show_code` before `PairCodeShown` is sent;
//! 3. the wait for `AdmissionResult` up to the pairing lifetime, in short slices so `cancel` is
//!    seen promptly;
//! 4. after `Admitted`, the host key is remembered (known hosts) and the control, object and
//!    presence connections to the data listener are opened with mutual pin authentication and
//!    bound into one group with the token the control attach returned.
//!
//! Every socket operation has a deadline. The returned [`JoinedSession`] owns its three
//! connections; nothing runs in the background.
//!
//! [`ReplicaLink`] keeps a joined (or previously joined) replica connected from a stored
//! [`LinkTarget`]: see its documentation.
//!
//! Dependency direction: uses `transport`, `tls`, `identity`, `pairing`, `invitation`, `trust`,
//! `enrollment`, `group`, `share` (the replica contract) and the codec.
use super::attachment_notes::AttachmentNotes;
use super::design_notes::{DesignNotes, uploads_of};
use super::enrollment::{
    Admission, AdmissionResult, AdmissionState, DenyReason, DisplayName, PairCodeShown, PairDenied,
    PairOffer, PairRequest, PairReveal,
};
use super::group::{GroupAccepted, GroupAttach, GroupPath, GroupToken};
use super::identity::{DeviceIdentity, KeyPin};
use super::invitation::Invitation;
use super::lifecycle::{
    CollaborationComponent, CollaborationConnectionScope, CollaborationFailure,
    CollaborationGateError, CollaborationRegistration,
};
use super::pairing::{
    ComparisonCode, JoinMode, Nonce, NonceCommitment, PairingError, PairingExporter,
    PairingTranscript,
};
use super::protocol::DecodeError;
use super::protocol::command::{CommandEnvelope, Receipt};
use super::protocol::control::{ErrorCategory, ErrorMessage, Heartbeat};
use super::protocol::events::{EventBatch, EventRecord};
use super::protocol::frame::{
    CHUNK_SIZE, ConnectionPath, Frame, FrameKind, FrameLimits, ObjectChunk,
};
use super::protocol::hello::{AGENT_REQUESTS, ATTACHMENTS, DESIGN, Hello, PRESENCE_ACTIVITY};
use super::protocol::presence::{
    PresenceState, PresenceUpdate, presence_file, presence_repository,
};
use super::protocol::replication::{
    MAX_OBJECT_BYTES, MAX_OBJECT_REQUEST_DIGESTS, MAX_UPLOAD_BYTES, ObjectReply, ObjectRequest,
    ObjectUpload, Resume, UploadOutcome, UploadReply,
};
use super::protocol::scalar::{Sha256Digest, WireUuid};
use super::share::{
    ActivityRecord, AgentNotes, HostCapabilities, LinkState, LinkTarget, ReplicaFailure,
    ReplicaSink, RepositoryState, TypingLease, for_host,
};
use super::tls::{self, HostKeyExpectation, PinRefusal};
use super::transport::{self, FramedConnection, OwnedFrame, PREFACE_DEADLINE, TransportError};
use super::trust::{KnownHosts, TrustStoreError};
use crate::Workbench;
use rustls::{ClientConfig, ClientConnection};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io;
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Longest single read while waiting for the host person, so cancellation is seen within it.
const POLL_SLICE: Duration = Duration::from_millis(20);

/// Time limits of a join. [`Default`] gives the protocol's values; tests shorten them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JoinTimings {
    /// TCP connect, TLS handshake and Hello of each connection (protocol §3).
    pub preface: Duration,
    /// Each host answer the guest waits for, except the wait for Admit.
    // Provisional until P0 freezes the field tables (SPEC-009 D5).
    pub step: Duration,
    /// Whole pairing connection, including the wait for Admit (protocol §2.4).
    pub pairing_lifetime: Duration,
}

impl Default for JoinTimings {
    fn default() -> Self {
        Self {
            preface: PREFACE_DEADLINE,
            step: Duration::from_secs(10),
            pairing_lifetime: Duration::from_secs(120),
        }
    }
}

/// Which session to join and how it was found.
#[derive(Debug, Clone)]
pub enum JoinTarget {
    /// A pasted invitation: the host pin, secret, mode and endpoints come from it.
    Invitation(Invitation),
    /// A discovery listing or a manual address. The listing is untrusted; the host pin comes
    /// from a remembered host of `session`, or is accepted as first seen.
    Discovered {
        session: WireUuid,
        endpoints: Vec<SocketAddr>,
        /// The listing's mode hint: an offer of a weaker mode is refused.
        mode_hint: Option<JoinMode>,
    },
}

/// What a join needs from the guest.
#[derive(Debug, Clone, Copy)]
pub struct JoinRequest<'a> {
    pub identity: &'a DeviceIdentity,
    /// The label sent to the host.
    pub name: &'a DisplayName,
    pub target: &'a JoinTarget,
    pub timings: JoinTimings,
}

/// Why a join failed. The variants keep reachability, pairing and admission apart (REQ-018.4).
#[derive(Debug)]
pub enum JoinError {
    /// The installation capability is inactive or this operation's token is obsolete.
    Capability(CollaborationGateError),
    /// The target has no endpoint.
    NoEndpoint,
    /// No endpoint accepted a TCP connection before the deadline.
    Unreachable(io::Error),
    /// The remembered host key differs from the invitation's; nothing was sent.
    HostKeyChanged(PinRefusal),
    /// A connection failed, including a host key refused during the handshake
    /// ([`TransportError::PeerKeyRefused`]) and an incompatible Hello.
    Transport(TransportError),
    /// The host refused the request.
    Denied(DenyReason),
    /// The host person declined.
    Declined,
    /// The pairing connection's lifetime passed without a decision.
    Expired,
    /// The host offered a weaker mode than the invitation or listing promised.
    ModeDowngraded {
        expected: JoinMode,
        offered: JoinMode,
    },
    /// The host reported a failure.
    Refused(ErrorCategory),
    /// The host broke the pairing or attach exchange.
    Protocol(&'static str),
    /// A host message did not decode.
    Decode(DecodeError),
    /// A pairing step failed locally (random generator, exporter).
    Pairing(PairingError),
    /// The guest configuration could not be built.
    Tls(rustls::Error),
    /// The known-hosts store refused the host's entry; the membership exists but the guest has
    /// not opened its data connections.
    KnownHosts(TrustStoreError),
    /// The caller cancelled.
    Cancelled,
}

impl fmt::Display for JoinError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Capability(_) => formatter.write_str("collaboration is not active"),
            Self::NoEndpoint => formatter.write_str("the session has no address"),
            Self::Unreachable(error) => write!(formatter, "the host is not reachable: {error}"),
            Self::HostKeyChanged(refusal) => write!(formatter, "{refusal}"),
            Self::Transport(error) => write!(formatter, "{error}"),
            Self::Denied(reason) => write!(formatter, "the host refused: {}", reason.as_str()),
            Self::Declined => formatter.write_str("the host declined the request"),
            Self::Expired => formatter.write_str("the request expired"),
            Self::ModeDowngraded { expected, offered } => write!(
                formatter,
                "the host offered {} instead of {}",
                offered.as_str(),
                expected.as_str()
            ),
            Self::Refused(category) => write!(formatter, "the host reported {}", category.as_str()),
            Self::Protocol(what) => write!(formatter, "the host broke the protocol: {what}"),
            Self::Decode(error) => write!(formatter, "invalid host message: {error}"),
            Self::Pairing(error) => write!(formatter, "{error}"),
            Self::Tls(error) => write!(formatter, "TLS configuration failed: {error}"),
            Self::KnownHosts(error) => write!(formatter, "{error}"),
            Self::Cancelled => formatter.write_str("joining was cancelled"),
        }
    }
}

impl std::error::Error for JoinError {}

impl From<CollaborationGateError> for JoinError {
    fn from(error: CollaborationGateError) -> Self {
        Self::Capability(error)
    }
}

impl From<TransportError> for JoinError {
    fn from(error: TransportError) -> Self {
        Self::Transport(error)
    }
}

impl From<DecodeError> for JoinError {
    fn from(error: DecodeError) -> Self {
        Self::Decode(error)
    }
}

/// One of the guest's data connections.
pub type GuestConnection = FramedConnection<ClientConnection>;

/// One member's three data connections, bound into one group (protocol §3).
pub struct ConnectionGroup {
    pub control: GuestConnection,
    pub objects: GuestConnection,
    pub presence: GuestConnection,
    scope: Arc<CollaborationConnectionScope>,
}

impl fmt::Debug for ConnectionGroup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectionGroup").finish_non_exhaustive()
    }
}

impl ConnectionGroup {
    /// Cancels the whole group and invalidates all its queued effects.
    pub fn stop(&self) {
        self.scope.stop();
    }
}

/// An admitted guest with its open connection group.
#[derive(Debug)]
pub struct JoinedSession {
    pub admission: Admission,
    /// The host key verified at pairing and on every data connection.
    pub host: KeyPin,
    /// The host's display name from the offer; `None` when the key was already a member and the
    /// host answered at once.
    pub host_name: Option<String>,
    /// The data listener: the enrollment address's IP with the admitted data port. A reconnect
    /// opens a new group here ([`open_group`]).
    pub data_address: SocketAddr,
    pub group: ConnectionGroup,
}

impl JoinedSession {
    /// Everything a [`ReplicaLink`] needs to reconnect, also after an app restart. The host name
    /// is the offer's; when the host answered at once (the key was already a member) and sent no
    /// name, it is the host key's fingerprint, the label the person can verify.
    pub fn link_target(&self) -> LinkTarget {
        LinkTarget {
            session: self.admission.session,
            epoch: self.admission.epoch,
            member: self.admission.member,
            host_pin: self.host.to_string(),
            host_name: self
                .host_name
                .clone()
                .unwrap_or_else(|| self.host.fingerprint()),
            data_address: self.data_address,
            role: self.admission.role.as_str().to_owned(),
        }
    }
}

/// Joins a session; see the module documentation. `show_code` receives the comparison code of a
/// Secured first-time pairing to show the person. `cancel` is checked between steps and while
/// waiting for the host person. The Workbench owns socket shutdown during a pending join and
/// after admission. `show_code` is a bounded local callback and must not re-enter the lifecycle.
pub fn join(
    workbench: &Workbench,
    request: JoinRequest<'_>,
    known_hosts: &Mutex<KnownHosts>,
    show_code: &mut dyn FnMut(ComparisonCode),
    cancel: &AtomicBool,
) -> Result<JoinedSession, JoinError> {
    let scope = CollaborationConnectionScope::new(workbench)?;
    let started = Instant::now();
    let timings = request.timings;
    let lifetime = started + timings.pairing_lifetime;
    let (session, endpoints, invitation, minimum_mode) = match request.target {
        JoinTarget::Invitation(invitation) => (
            invitation.session,
            invitation
                .endpoints
                .iter()
                .map(|hint| hint.address())
                .collect(),
            Some(invitation),
            Some(invitation.mode),
        ),
        JoinTarget::Discovered {
            session,
            endpoints,
            mode_hint,
        } => (*session, endpoints.clone(), None, *mode_hint),
    };
    let expectation = known_hosts
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .expectation(session, invitation.map(|invitation| invitation.host))
        .map_err(JoinError::HostKeyChanged)?;
    check_cancel(cancel)?;

    let preface = started + timings.preface;
    let socket = connect_any(SocketOwner::Scope(&scope), &endpoints, preface)?;
    let host_address = socket.peer_addr().map_err(JoinError::Unreachable)?;
    let config = tls::guest_config(request.identity, expectation).map_err(JoinError::Tls)?;
    let secure = transport::connect_registered(socket, config, preface, Arc::clone(&scope))?;
    let host = secure.peer();
    let mut connection =
        FramedConnection::open(secure, &Hello::local(), FrameLimits::enrollment(), preface)?;
    let step = || (Instant::now() + timings.step).min(lifetime);

    let guest_nonce = Nonce::random().map_err(JoinError::Pairing)?;
    connection.send(
        &PairRequest {
            op: WireUuid(uuid::Uuid::new_v4()),
            session,
            name: request.name.clone(),
            invitation: invitation.map(|invitation| invitation.secret.clone()),
            commitment: NonceCommitment::of(&guest_nonce),
        },
        step(),
    )?;
    let answer = connection.receive(step())?;
    let offer = match answer.kind {
        FrameKind::PairOffer => answer.decode::<PairOffer>()?,
        FrameKind::AdmissionResult => {
            // The key is already a member: the host answers at once.
            let admission = admitted(&answer, session, invitation.map(|i| i.epoch))?;
            return joined(&scope, request, host, host_address, admission, None);
        }
        _ => return Err(refusal(&answer)),
    };
    if minimum_mode == Some(JoinMode::Secured) && offer.mode == JoinMode::Open {
        return Err(JoinError::ModeDowngraded {
            expected: JoinMode::Secured,
            offered: offer.mode,
        });
    }
    if invitation.is_some_and(|invitation| invitation.epoch != offer.epoch) {
        return Err(JoinError::Protocol(
            "the offer names another authority epoch",
        ));
    }
    check_cancel(cancel)?;
    connection.send(&PairReveal { nonce: guest_nonce }, step())?;
    if offer.mode == JoinMode::Secured && !offer.known {
        let exporter =
            PairingExporter::of_connection(connection.connection()).map_err(JoinError::Pairing)?;
        let code = PairingTranscript {
            session_id: session,
            authority_epoch: offer.epoch,
            mode: offer.mode,
            host,
            guest: request.identity.pin(),
            guest_nonce,
            host_nonce: offer.nonce,
        }
        .comparison_code(&exporter);
        scope.registration.with_active(|| show_code(code))?;
        connection.send(&PairCodeShown {}, step())?;
    }

    // The host's clock decides expiry: its lifetime started when it accepted this connection, a
    // moment after ours, and it then tells us and lists the request as expired (REQ-111.7). Closing
    // at our own lifetime would reach the host first and withdraw the request instead, so we wait
    // one more step for its answer before giving up on a silent host.
    let verdict = lifetime + timings.step;
    let result = loop {
        if cancel.load(Ordering::SeqCst) {
            // Closing tells the host the request is withdrawn; the cancellation is the result.
            let _closed = connection.close(Instant::now() + POLL_SLICE);
            return Err(JoinError::Cancelled);
        }
        let now = Instant::now();
        if now >= verdict {
            return Err(JoinError::Expired);
        }
        let frame = match connection.receive((now + POLL_SLICE).min(verdict)) {
            Ok(frame) => frame,
            Err(TransportError::TimedOut) => continue,
            Err(error) => return Err(error.into()),
        };
        match frame.kind {
            FrameKind::PairStatus | FrameKind::Heartbeat => {}
            FrameKind::AdmissionResult => break frame,
            _ => return Err(refusal(&frame)),
        }
    };
    let admission = admitted(&result, session, Some(offer.epoch))?;
    // The enrollment connection has done its work; a failed close_notify changes nothing.
    let _closed = connection.close(step());
    scope.registration.with_active(|| {
        known_hosts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remember(host, offer.host.as_str(), session)
            .map_err(JoinError::KnownHosts)
    })??;
    joined(
        &scope,
        request,
        host,
        host_address,
        admission,
        Some(offer.host.as_str().to_owned()),
    )
}

fn joined(
    scope: &Arc<CollaborationConnectionScope>,
    request: JoinRequest<'_>,
    host: KeyPin,
    host_address: SocketAddr,
    admission: Admission,
    host_name: Option<String>,
) -> Result<JoinedSession, JoinError> {
    let data_address = SocketAddr::new(host_address.ip(), admission.data_port);
    let group = open_group(
        scope,
        request.identity,
        host,
        data_address,
        &admission,
        request.timings,
    )?;
    Ok(JoinedSession {
        admission,
        host,
        host_name,
        data_address,
        group,
    })
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), JoinError> {
    if cancel.load(Ordering::SeqCst) {
        Err(JoinError::Cancelled)
    } else {
        Ok(())
    }
}

/// The admission of an `AdmissionResult` frame for `session` (and `epoch` when known).
fn admitted(
    frame: &OwnedFrame,
    session: WireUuid,
    epoch: Option<WireUuid>,
) -> Result<Admission, JoinError> {
    let result: AdmissionResult = frame.decode()?;
    match result.state {
        AdmissionState::Declined => return Err(JoinError::Declined),
        AdmissionState::Expired => return Err(JoinError::Expired),
        AdmissionState::Admitted => {}
    }
    let admission = result
        .admission()
        .ok_or(JoinError::Protocol("an admission without its membership"))?;
    if admission.session != session || epoch.is_some_and(|epoch| epoch != admission.epoch) {
        return Err(JoinError::Protocol("the admission names another session"));
    }
    Ok(admission)
}

/// The refusal a frame other than the expected one carries.
fn refusal(frame: &OwnedFrame) -> JoinError {
    match frame.kind {
        FrameKind::PairDenied => match frame.decode::<PairDenied>() {
            Ok(denied) => JoinError::Denied(denied.reason),
            Err(error) => JoinError::Decode(error),
        },
        FrameKind::Error => match frame.decode::<ErrorMessage>() {
            Ok(error) => JoinError::Refused(error.category),
            Err(error) => JoinError::Decode(error),
        },
        _ => JoinError::Protocol("an unexpected message"),
    }
}

/// Who owns a guest connection's socket: the shutdown handle registered for it and the token
/// every socket operation checks.
#[derive(Clone, Copy)]
enum SocketOwner<'a> {
    /// A join or an explicit reconnect ([`CollaborationConnectionScope`]).
    Scope(&'a Arc<CollaborationConnectionScope>),
    /// A [`ReplicaLink`], which keeps the current group's sockets itself.
    Link(&'a LinkSockets),
}

impl SocketOwner<'_> {
    fn registration(&self) -> &Arc<CollaborationRegistration> {
        match self {
            Self::Scope(scope) => &scope.registration,
            Self::Link(link) => &link.registration,
        }
    }

    fn track(&self, socket: &TcpStream) -> io::Result<()> {
        match self {
            Self::Scope(scope) => scope.track(socket),
            Self::Link(link) => link.track(socket),
        }
    }

    fn secure(
        &self,
        socket: TcpStream,
        config: Arc<ClientConfig>,
        deadline: Instant,
    ) -> Result<transport::SecureConnection<ClientConnection>, TransportError> {
        match self {
            Self::Scope(scope) => {
                transport::connect_registered(socket, config, deadline, Arc::clone(scope))
            }
            Self::Link(link) => {
                transport::connect_in(socket, config, deadline, Arc::clone(&link.registration))
            }
        }
    }
}

/// Opens a TCP connection to the first reachable endpoint before `deadline`.
fn connect_any(
    owner: SocketOwner<'_>,
    endpoints: &[SocketAddr],
    deadline: Instant,
) -> Result<TcpStream, JoinError> {
    let mut last_error = None;
    for endpoint in endpoints {
        owner.registration().with_active(|| ())?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(JoinError::Unreachable(io::ErrorKind::TimedOut.into()));
        }
        match TcpStream::connect_timeout(endpoint, remaining) {
            Ok(socket) => {
                owner.track(&socket).map_err(JoinError::Unreachable)?;
                socket.set_nodelay(true).map_err(JoinError::Unreachable)?;
                return Ok(socket);
            }
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.map_or(JoinError::NoEndpoint, JoinError::Unreachable))
}

/// Opens a new connection group: the control connection, then the object and presence
/// connections with its token. A new group replaces (and closes) the member's previous one.
pub fn open_group(
    scope: &Arc<CollaborationConnectionScope>,
    identity: &DeviceIdentity,
    host: KeyPin,
    data_address: SocketAddr,
    admission: &Admission,
    timings: JoinTimings,
) -> Result<ConnectionGroup, JoinError> {
    let config =
        tls::guest_config(identity, HostKeyExpectation::Pinned(host)).map_err(JoinError::Tls)?;
    let membership = GroupMembership {
        session: admission.session,
        epoch: admission.epoch,
        member: admission.member,
    };
    let paths = open_paths(
        SocketOwner::Scope(scope),
        &config,
        data_address,
        membership,
        timings,
        &Hello::local(),
    )?;
    Ok(ConnectionGroup {
        control: paths.control,
        objects: paths.objects,
        presence: paths.presence,
        scope: Arc::clone(scope),
    })
}

/// The three connections of one group, before an owner wraps them.
struct GroupPaths {
    control: GuestConnection,
    objects: GuestConnection,
    presence: GuestConnection,
}

/// [`open_group`] for `joined` in `scope`, sending `hello` instead of this build's: a test stands
/// in for an older build with it.
#[cfg(test)]
pub(crate) fn open_group_with_hello(
    scope: &Arc<CollaborationConnectionScope>,
    joined: &JoinedSession,
    identity: &DeviceIdentity,
    hello: &Hello,
) -> Result<ConnectionGroup, JoinError> {
    let config = tls::guest_config(identity, HostKeyExpectation::Pinned(joined.host))
        .map_err(JoinError::Tls)?;
    let paths = open_paths(
        SocketOwner::Scope(scope),
        &config,
        joined.data_address,
        GroupMembership {
            session: joined.admission.session,
            epoch: joined.admission.epoch,
            member: joined.admission.member,
        },
        JoinTimings::default(),
        hello,
    )?;
    Ok(ConnectionGroup {
        control: paths.control,
        objects: paths.objects,
        presence: paths.presence,
        scope: Arc::clone(scope),
    })
}

/// Opens the control connection, then the object and presence connections with its token, each
/// sending `hello`.
fn open_paths(
    owner: SocketOwner<'_>,
    config: &Arc<ClientConfig>,
    data_address: SocketAddr,
    membership: GroupMembership,
    timings: JoinTimings,
    hello: &Hello,
) -> Result<GroupPaths, JoinError> {
    let open = |path, token| {
        attach_path(
            owner,
            Arc::clone(config),
            data_address,
            membership,
            path,
            token,
            timings,
            hello,
        )
    };
    let (control, token) = open(GroupPath::Control, None)?;
    let token = token.ok_or(JoinError::Protocol("the control attach returned no token"))?;
    let (objects, _) = open(GroupPath::Objects, Some(token.clone()))?;
    let (presence, _) = open(GroupPath::Presence, Some(token))?;
    Ok(GroupPaths {
        control,
        objects,
        presence,
    })
}

/// Opens one data connection with the host pinned and attaches it as `path`: a control attach
/// (no token) returns the new group's token; an object or presence attach presents it.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn attach(
    scope: &Arc<CollaborationConnectionScope>,
    identity: &DeviceIdentity,
    host: KeyPin,
    data_address: SocketAddr,
    admission: &Admission,
    path: GroupPath,
    token: Option<GroupToken>,
    timings: JoinTimings,
) -> Result<(GuestConnection, Option<GroupToken>), JoinError> {
    let config =
        tls::guest_config(identity, HostKeyExpectation::Pinned(host)).map_err(JoinError::Tls)?;
    let membership = GroupMembership {
        session: admission.session,
        epoch: admission.epoch,
        member: admission.member,
    };
    attach_path(
        SocketOwner::Scope(scope),
        config,
        data_address,
        membership,
        path,
        token,
        timings,
        &Hello::local(),
    )
}

/// The identities a connection group binds to.
#[derive(Debug, Clone, Copy)]
struct GroupMembership {
    session: WireUuid,
    epoch: WireUuid,
    member: WireUuid,
}

/// Opens one data connection for `owner` with the pinned `config` and attaches it as `path`,
/// sending `hello`: a control attach (no token) returns the new group's token; an object or
/// presence attach presents it.
#[allow(clippy::too_many_arguments)]
fn attach_path(
    owner: SocketOwner<'_>,
    config: Arc<ClientConfig>,
    data_address: SocketAddr,
    membership: GroupMembership,
    path: GroupPath,
    token: Option<GroupToken>,
    timings: JoinTimings,
    hello: &Hello,
) -> Result<(GuestConnection, Option<GroupToken>), JoinError> {
    let deadline = Instant::now() + timings.preface;
    let socket = connect_any(owner, &[data_address], deadline)?;
    let secure = owner.secure(socket, config, deadline)?;
    let mut connection = FramedConnection::open(secure, hello, FrameLimits::binding(), deadline)?;
    connection.send(
        &GroupAttach {
            session: membership.session,
            epoch: membership.epoch,
            path,
            token,
        },
        deadline,
    )?;
    let answer = connection.receive(Instant::now() + timings.step)?;
    if answer.kind != FrameKind::GroupAccepted {
        return Err(refusal(&answer));
    }
    let accepted: GroupAccepted = answer.decode()?;
    if accepted.member != membership.member
        || accepted.token.is_some() != (path == GroupPath::Control)
    {
        return Err(JoinError::Protocol("the attach answer does not match"));
    }
    let limits = match path {
        GroupPath::Control => ConnectionPath::Control,
        GroupPath::Objects => ConnectionPath::Objects,
        GroupPath::Presence => ConnectionPath::Presence,
    };
    connection.set_limits(FrameLimits::negotiated(limits, connection.negotiated()));
    Ok((connection, accepted.token))
}

// ---- Replica link ----

/// Interval of the guest's heartbeats on each path (protocol §6).
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(2);

/// Control silence after which the link treats the host as gone; the host sends a heartbeat
/// after 2 seconds without other control output.
const HOST_SILENCE: Duration = Duration::from_secs(10);

/// Delay before reconnect attempt 1, 2, 3 and every later attempt.
const RECONNECT_BACKOFF: [Duration; 4] = [
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
];

/// A group that stayed connected this long resets the backoff to its first step.
const STABLE_GROUP: Duration = Duration::from_secs(10);

/// Delay before a command the host answered with a transient failure is sent again, for the
/// first, second, third and every later such answer while the group stays connected.
const TRANSIENT_RESEND_BACKOFF: [Duration; 4] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(15),
];

/// Transient answers to one command after which the link stops sending it while the group stays
/// connected: after the 1, 2, 5 and 15 second delays and three more 15 second tries (about a
/// minute), the eighth such answer settles the command like a definitive failure.
const MAX_TRANSIENT_ANSWERS: u32 = 8;

/// Shortest interval between two presence updates the link sends; the host accepts one update
/// per member every 200 ms and keeps a sooner one pending, so the latest value always follows.
const PRESENCE_SEND_INTERVAL: Duration = Duration::from_millis(250);

/// Deadline for one send of the link.
const LINK_SEND_DEADLINE: Duration = Duration::from_secs(5);

/// Longest wait for each frame of an object transfer.
const OBJECT_STEP: Duration = Duration::from_secs(10);

/// Sockets one link tracks: the control, object and presence connections of its group.
const MAX_LINK_SOCKETS: usize = 3;

/// Why a replica link could not start.
#[derive(Debug)]
pub enum LinkError {
    /// The installation capability does not admit this action.
    Capability(CollaborationGateError),
    /// The stored target's host key is not a valid pin.
    InvalidTarget,
    /// The remembered host of this session has another key than the target.
    HostKeyChanged(PinRefusal),
    /// The guest configuration could not be built.
    Tls(rustls::Error),
    /// The link thread could not start.
    Thread(io::Error),
}

impl fmt::Display for LinkError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Capability(_) => formatter.write_str("collaboration is not active"),
            Self::InvalidTarget => formatter.write_str("the stored host key is invalid"),
            Self::HostKeyChanged(refusal) => write!(formatter, "{refusal}"),
            Self::Tls(error) => write!(formatter, "TLS configuration failed: {error}"),
            Self::Thread(error) => write!(formatter, "the link thread could not start: {error}"),
        }
    }
}

impl std::error::Error for LinkError {}

impl From<CollaborationGateError> for LinkError {
    fn from(error: CollaborationGateError) -> Self {
        Self::Capability(error)
    }
}

/// A guest replica's live connection to its host for one shared specification.
///
/// One link thread owns the connection group: it attaches the control, object and presence
/// connections from the [`LinkTarget`] (pinned to the target's host key), sends
/// [`Resume`] with [`ReplicaSink::last_applied`] and then serves the three paths on the link
/// thread and two scoped threads joined before the group is replaced:
/// - control: event batches go to [`ReplicaSink::apply`] in order (a `Diverged` chain ends the
///   link with `HistoryMismatch`), receipts to [`ReplicaSink::receipt`]; commands from
///   [`ReplicaSink::outgoing`] are sent once per group, so every unanswered command is sent
///   again after a reconnect (the host deduplicates by operation); a command the host answered
///   with a transient failure ([`ErrorCategory::is_transient`]) stays in the outbox and is sent
///   again under the same operation after 1, 2, 5 and then 15 seconds, until the
///   [`MAX_TRANSIENT_ANSWERS`]th such answer goes to [`ReplicaSink::resends_exhausted`];
/// - objects: [`ReplicaSink::missing_objects`] are fetched, at most
///   [`MAX_OBJECT_REQUEST_DIGESTS`] per request, into [`ReplicaSink::store_object`]; with
///   `design`, the pictures of the next outgoing design command ([`uploads_of`]) are uploaded
///   just before it, one command at a time, and the control path holds that command until the
///   host kept every one of them (a refused picture settles the command as refused,
///   `IntegrityFailed`; a host still holding unused pictures, `Busy`, ends the group); a sent
///   command's pictures are forgotten, so a resend uploads them again; a command with a design
///   request is refused (`IncompatibleProtocol`) by a host without `design`;
/// - presence: [`Self::set_presence`] (and the code context, agent activity and typing) is sent
///   at most every 250 ms and the host's states go to [`ReplicaSink::presence`]; activity and
///   typing only when the host negotiated `presence-activity`.
///
/// Every path sends a heartbeat every 2 seconds. When any path fails the group ends and the
/// link reconnects after 0.5, 1, 2 and then 5 seconds, reporting [`LinkState`]. The host ending
/// the session or the membership (`SessionEnded`, `Revoked`, `RoleDenied`, `NotAdmitted`) or a
/// history mismatch ends the link with [`LinkState::Ended`]. The link is a collaboration
/// component: disabling collaboration, [`Self::stop`] or dropping it closes its sockets and
/// joins its threads; it never outlives the installation's capability.
pub struct ReplicaLink {
    shared: Arc<LinkShared>,
    registration: Arc<CollaborationRegistration>,
}

impl fmt::Debug for ReplicaLink {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ReplicaLink")
            .finish_non_exhaustive()
    }
}

impl ReplicaLink {
    /// Registers the link and starts its thread. Refused before any connection when the
    /// capability is inactive, the target's host key is invalid or differs from the remembered
    /// host of the session.
    pub fn start(
        workbench: &Workbench,
        identity: &DeviceIdentity,
        target: LinkTarget,
        known_hosts: &Mutex<KnownHosts>,
        sink: Arc<dyn ReplicaSink>,
    ) -> Result<Self, LinkError> {
        let host = KeyPin::parse(&target.host_pin).map_err(|_| LinkError::InvalidTarget)?;
        let expectation = known_hosts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .expectation(target.session, Some(host))
            .map_err(LinkError::HostKeyChanged)?;
        let config = tls::guest_config(identity, expectation).map_err(LinkError::Tls)?;
        let shared = Arc::new(LinkShared {
            stopping: AtomicBool::new(false),
            panicked: AtomicBool::new(false),
            outbox_wake: AtomicBool::new(false),
            objects_wake: AtomicBool::new(false),
            presence: Mutex::new(LocalPresence {
                file: None,
                repository: None,
                activity: None,
                typing: None,
            }),
            presence_version: AtomicU64::new(0),
            sockets: Mutex::new(Vec::new()),
        });
        let component = Arc::new(LinkShutdown {
            shared: Arc::clone(&shared),
            worker: Mutex::new(None),
        });
        workbench.start_collaboration_component(component.clone(), |registration| {
            let worker = LinkWorker {
                sockets: LinkSockets {
                    registration: Arc::clone(&registration),
                    shared: Arc::clone(&shared),
                },
                sink,
                config,
                data_address: target.data_address,
                membership: GroupMembership {
                    session: target.session,
                    epoch: target.epoch,
                    member: target.member,
                },
            };
            let handle = thread::Builder::new()
                .name("peerspec-lan-link".into())
                .spawn(move || worker.run())
                .map_err(LinkError::Thread)?;
            *component
                .worker
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(handle);
            Ok(Self {
                shared,
                registration,
            })
        })
    }

    /// Sets this person's open file (`None`: no file open), sent to the host promptly. A path
    /// longer than the presence bound is sent as no open file.
    pub fn set_presence(&self, file: Option<String>) {
        let mut presence = self
            .shared
            .presence
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let file = presence_file(file);
        if presence.file != file {
            presence.file = file;
            self.shared.presence_version.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// Sets this person's code context (D16; `None`: no code context), sent to the host promptly.
    /// A branch longer than the presence bound is shortened.
    pub fn set_presence_repository(&self, repository: Option<RepositoryState>) {
        let mut presence = self
            .shared
            .presence
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let repository = presence_repository(repository);
        if presence.repository != repository {
            presence.repository = repository;
            self.shared.presence_version.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// Sets this person's agent turn in a shared discussion (`None`: none), sent to the host
    /// promptly. Only discussions the host knows may be named (REQ-117.4).
    pub fn set_presence_activity(&self, activity: Option<ActivityRecord>) {
        let mut presence = self
            .shared
            .presence
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !ActivityRecord::same_turn(presence.activity.as_ref(), activity.as_ref()) {
            presence.activity = activity;
            self.shared.presence_version.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// Reports that this person is typing in the shared discussion `discussion` (`None`:
    /// stopped). Every report is sent, so it renews the host's lease; the caller reports at most
    /// every 3 s. A report older than its [`TypingLease`] is no longer sent.
    pub fn set_presence_typing(&self, discussion: Option<WireUuid>) {
        let mut presence = self
            .shared
            .presence
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if discussion.is_none() && presence.typing.is_none() {
            return;
        }
        let now = Instant::now();
        presence.typing = discussion.map(|discussion| TypingLease::renew(discussion, now));
        self.shared.presence_version.fetch_add(1, Ordering::SeqCst);
    }

    /// Whether the link still runs: false once it stopped or Collaboration was turned off.
    pub fn is_active(&self) -> bool {
        self.registration.with_active(|| ()).is_ok()
    }

    /// Tells the link that [`ReplicaSink::outgoing`] or [`ReplicaSink::missing_objects`] may
    /// have grown, so it sends and fetches within one poll slice.
    pub fn wake(&self) {
        self.shared.outbox_wake.store(true, Ordering::SeqCst);
        self.shared.objects_wake.store(true, Ordering::SeqCst);
    }

    /// Disconnects: closes the sockets and joins the link's threads. Unanswered commands stay in
    /// the sink's outbox for the next link.
    pub fn stop(self) {
        self.registration.stop();
    }
}

impl Drop for ReplicaLink {
    fn drop(&mut self) {
        self.registration.stop();
    }
}

/// State shared by the link's handle, its threads and its shutdown.
struct LinkShared {
    stopping: AtomicBool,
    /// A link thread panicked; the link stopped and its shutdown reports the failure.
    panicked: AtomicBool,
    outbox_wake: AtomicBool,
    objects_wake: AtomicBool,
    presence: Mutex<LocalPresence>,
    /// Increases with every change of `presence`, always while it is locked; the presence path
    /// compares it before it locks or copies `presence`.
    presence_version: AtomicU64,
    /// The current group's sockets: shutdown handles only, never used for I/O.
    sockets: Mutex<Vec<TcpStream>>,
}

impl LinkShared {
    fn close_sockets(&self) {
        let sockets =
            std::mem::take(&mut *self.sockets.lock().unwrap_or_else(PoisonError::into_inner));
        for socket in sockets {
            // A socket the peer already closed reports `NotConnected`; either way it is closed.
            let _closed = socket.shutdown(Shutdown::Both);
        }
    }
}

/// This person's presence as last set.
struct LocalPresence {
    file: Option<String>,
    repository: Option<RepositoryState>,
    activity: Option<ActivityRecord>,
    typing: Option<TypingLease>,
}

/// The link's socket ownership: the registration that gates every operation and the tracked
/// shutdown handles.
struct LinkSockets {
    registration: Arc<CollaborationRegistration>,
    shared: Arc<LinkShared>,
}

impl LinkSockets {
    fn track(&self, socket: &TcpStream) -> io::Result<()> {
        let owned = socket.try_clone()?;
        self.registration
            .with_active(|| {
                let mut sockets = self
                    .shared
                    .sockets
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                if sockets.len() >= MAX_LINK_SOCKETS {
                    return Err(io::Error::from(io::ErrorKind::OutOfMemory));
                }
                sockets.push(owned);
                Ok(())
            })
            .map_err(|_| io::Error::from(io::ErrorKind::ConnectionAborted))?
    }
}

/// Runtime ownership of the link thread, independent of the caller's handle.
struct LinkShutdown {
    shared: Arc<LinkShared>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl CollaborationComponent for LinkShutdown {
    fn stop(&self) -> Result<(), CollaborationFailure> {
        self.shared.stopping.store(true, Ordering::SeqCst);
        self.shared.close_sockets();
        let worker = self
            .worker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(worker) = worker
            && worker.join().is_err()
        {
            self.shared.panicked.store(true, Ordering::SeqCst);
        }
        if self.shared.panicked.load(Ordering::SeqCst) {
            Err(CollaborationFailure::ComponentShutdown)
        } else {
            Ok(())
        }
    }
}

/// How one connection group ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GroupEnd {
    /// A connection failed or the host broke the protocol: reconnect and resume.
    Retry,
    /// The host ended the session or the membership, or the histories differ: stop.
    Ended(ErrorCategory),
    /// The link is stopping.
    Stopped,
}

/// Failure categories after which reconnecting cannot succeed.
fn ends_link(category: ErrorCategory) -> bool {
    matches!(
        category,
        ErrorCategory::SessionEnded
            | ErrorCategory::Revoked
            | ErrorCategory::RoleDenied
            | ErrorCategory::NotAdmitted
            | ErrorCategory::HistoryMismatch
    )
}

/// The commands of one connection group that the host answered with a transient failure: each
/// is sent again under its operation once its delay ([`TRANSIENT_RESEND_BACKOFF`], growing with
/// every such answer) has passed, at most until its [`MAX_TRANSIENT_ANSWERS`]th answer. Owned by
/// the control loop; a new group starts empty and sends every queued command anyway.
#[derive(Debug, Default)]
struct TransientResends {
    /// Transient answers so far and, while waiting, when the command is sent again.
    commands: HashMap<WireUuid, (u32, Option<Instant>)>,
}

/// What follows a transient answer to a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TransientAnswer {
    /// The command is sent again once its delay has passed.
    Resend,
    /// The command was answered transiently too often: it is not sent again and settles as
    /// refused.
    Exhausted,
}

impl TransientResends {
    /// Records a transient answer to `op` received at `now`.
    fn failed(&mut self, op: WireUuid, now: Instant) -> TransientAnswer {
        let (answers, due) = self.commands.entry(op).or_insert((0, None));
        *answers = answers.saturating_add(1);
        if *answers >= MAX_TRANSIENT_ANSWERS {
            self.commands.remove(&op);
            return TransientAnswer::Exhausted;
        }
        let step = usize::try_from(*answers - 1)
            .unwrap_or(usize::MAX)
            .min(TRANSIENT_RESEND_BACKOFF.len() - 1);
        *due = Some(now + TRANSIENT_RESEND_BACKOFF[step]);
        TransientAnswer::Resend
    }

    /// The operations whose delay has passed at `now`; each is returned once per answer.
    fn take_due(&mut self, now: Instant) -> Vec<WireUuid> {
        let mut ready = Vec::new();
        for (op, (_, due)) in &mut self.commands {
            if due.is_some_and(|due| due <= now) {
                *due = None;
                ready.push(*op);
            }
        }
        ready
    }

    /// Forgets commands that left the outbox (answered definitively or committed).
    fn retain_queued(&mut self, outgoing: &[CommandEnvelope]) {
        self.commands
            .retain(|op, _| outgoing.iter().any(|command| command.op == *op));
    }
}

/// The link thread and, by shared reference, its scoped path threads.
struct LinkWorker {
    sockets: LinkSockets,
    sink: Arc<dyn ReplicaSink>,
    config: Arc<ClientConfig>,
    data_address: SocketAddr,
    membership: GroupMembership,
}

impl LinkWorker {
    fn shared(&self) -> &LinkShared {
        &self.sockets.shared
    }

    fn stopping(&self) -> bool {
        self.shared().stopping.load(Ordering::SeqCst)
            || self.sockets.registration.with_active(|| ()).is_err()
    }

    fn run(self) {
        let mut attempt: u32 = 0;
        loop {
            if self.stopping() {
                return;
            }
            self.sink.link_state(if attempt == 0 {
                LinkState::Connecting
            } else {
                LinkState::Reconnecting { attempt }
            });
            let (end, connected) = match open_paths(
                SocketOwner::Link(&self.sockets),
                &self.config,
                self.data_address,
                self.membership,
                JoinTimings::default(),
                &Hello::local(),
            ) {
                Ok(paths) => self.serve(paths),
                Err(JoinError::Refused(category)) if ends_link(category) => {
                    (GroupEnd::Ended(category), None)
                }
                Err(_) => (GroupEnd::Retry, None),
            };
            self.shared().close_sockets();
            match end {
                GroupEnd::Ended(reason) => {
                    self.sink.link_state(LinkState::Ended { reason });
                    return;
                }
                GroupEnd::Stopped => return,
                GroupEnd::Retry => {}
            }
            attempt = match connected {
                Some(since) if since.elapsed() >= STABLE_GROUP => 1,
                _ => attempt.saturating_add(1),
            };
            if !self.back_off(attempt) {
                return;
            }
        }
    }

    /// Waits the backoff delay of `attempt`; `false` when the link stopped meanwhile.
    fn back_off(&self, attempt: u32) -> bool {
        let step = usize::try_from(attempt.saturating_sub(1))
            .unwrap_or(usize::MAX)
            .min(RECONNECT_BACKOFF.len() - 1);
        let until = Instant::now() + RECONNECT_BACKOFF[step];
        while Instant::now() < until {
            if self.stopping() {
                return false;
            }
            thread::sleep(POLL_SLICE);
        }
        !self.stopping()
    }

    /// Serves one group until a path ends; returns how and since when it was connected.
    fn serve(&self, paths: GroupPaths) -> (GroupEnd, Option<Instant>) {
        let group_end = AtomicBool::new(false);
        let uploads = Mutex::new(GroupUploads::default());
        let GroupPaths {
            control,
            objects,
            presence,
        } = paths;
        thread::scope(|scope| {
            let objects = thread::Builder::new()
                .name("peerspec-lan-objects".into())
                .spawn_scoped(scope, || {
                    let end = self.serve_objects(objects, &group_end, &uploads);
                    group_end.store(true, Ordering::SeqCst);
                    end
                });
            let presence = thread::Builder::new()
                .name("peerspec-lan-presence".into())
                .spawn_scoped(scope, || {
                    let end = self.serve_presence(presence, &group_end);
                    group_end.store(true, Ordering::SeqCst);
                    end
                });
            let (control_end, connected) = if objects.is_ok() && presence.is_ok() {
                self.serve_control(control, &group_end, &uploads)
            } else {
                (GroupEnd::Retry, None)
            };
            group_end.store(true, Ordering::SeqCst);
            // Unblocks the path threads at once instead of at their next poll.
            self.shared().close_sockets();
            let mut end = control_end;
            for path in [objects, presence] {
                let path_end = match path.map(|handle| handle.join()) {
                    Ok(Ok(path_end)) => path_end,
                    Ok(Err(_panic)) => {
                        self.shared().panicked.store(true, Ordering::SeqCst);
                        GroupEnd::Stopped
                    }
                    Err(_spawn) => GroupEnd::Retry,
                };
                if end == GroupEnd::Retry || path_end == GroupEnd::Stopped {
                    end = path_end;
                }
            }
            (end, connected)
        })
    }

    /// Sends one message on a path; a failure ends the group.
    fn send<M: super::protocol::ControlMessage>(
        connection: &mut GuestConnection,
        message: &M,
    ) -> Result<(), GroupEnd> {
        connection
            .send(message, Instant::now() + LINK_SEND_DEADLINE)
            .map_err(|_| GroupEnd::Retry)
    }

    /// Checks whether the group must end before the next step.
    fn check(&self, group_end: &AtomicBool) -> Result<(), GroupEnd> {
        if self.stopping() {
            Err(GroupEnd::Stopped)
        } else if group_end.load(Ordering::SeqCst) {
            Err(GroupEnd::Retry)
        } else {
            Ok(())
        }
    }

    fn serve_control(
        &self,
        mut connection: GuestConnection,
        group_end: &AtomicBool,
        uploads: &Mutex<GroupUploads>,
    ) -> (GroupEnd, Option<Instant>) {
        let resume = Resume::from_applied(self.sink.last_applied());
        if Self::send(&mut connection, &resume).is_err() {
            return (GroupEnd::Retry, None);
        }
        let connected = Instant::now();
        self.sink.link_state(LinkState::Connected);
        let end = self
            .control_loop(&mut connection, group_end, uploads)
            .err()
            .unwrap_or(GroupEnd::Retry);
        (end, Some(connected))
    }

    fn control_loop(
        &self,
        connection: &mut GuestConnection,
        group_end: &AtomicBool,
        uploads: &Mutex<GroupUploads>,
    ) -> Result<(), GroupEnd> {
        let negotiated = connection.negotiated().limits;
        let capabilities = HostCapabilities {
            agent_requests: connection.negotiated().has(AGENT_REQUESTS),
            design: connection.negotiated().has(DESIGN),
        };
        let mut sent: HashSet<WireUuid> = HashSet::new();
        let mut resends = TransientResends::default();
        let mut flush_outbox = true;
        let mut last_sent = Instant::now();
        let mut last_received = Instant::now();
        loop {
            self.check(group_end)?;
            for op in resends.take_due(Instant::now()) {
                sent.remove(&op);
                flush_outbox = true;
            }
            if self.shared().outbox_wake.swap(false, Ordering::SeqCst) || flush_outbox {
                flush_outbox = false;
                let outgoing = self.sink.outgoing();
                sent.retain(|op| outgoing.iter().any(|command| command.op == *op));
                resends.retain_queued(&outgoing);
                lock(uploads).retain_outgoing(&outgoing);
                for command in &outgoing {
                    if sent.contains(&command.op) {
                        continue;
                    }
                    // A host without an optional capability never sees its fields or commands.
                    let Some(command) = for_host(command, capabilities) else {
                        sent.insert(command.op);
                        self.sink
                            .receipt(&failed(command.op, ErrorCategory::IncompatibleProtocol));
                        continue;
                    };
                    // A design request waits until the host kept each of its pictures, uploaded
                    // just before it, one command at a time.
                    let pictures = uploads_of(&command);
                    if !pictures.is_empty() {
                        let state = lock(uploads).state(command.op, &pictures);
                        match state {
                            UploadState::Started => {
                                self.shared().objects_wake.store(true, Ordering::SeqCst);
                                continue;
                            }
                            UploadState::Waiting => continue,
                            UploadState::Refused => {
                                sent.insert(command.op);
                                self.sink
                                    .receipt(&failed(command.op, ErrorCategory::IntegrityFailed));
                                continue;
                            }
                            UploadState::Kept => lock(uploads).sent(command.op),
                        }
                    }
                    sent.insert(command.op);
                    match connection.send(&command, Instant::now() + LINK_SEND_DEADLINE) {
                        Ok(()) => last_sent = Instant::now(),
                        // Never sent: the command itself is outside the protocol bounds, so
                        // the outcome is certain without the host.
                        Err(TransportError::Encode(_)) => self
                            .sink
                            .receipt(&failed(command.op, ErrorCategory::LimitExceeded)),
                        Err(_) => return Err(GroupEnd::Retry),
                    }
                }
            }
            if last_sent.elapsed() >= HEARTBEAT_INTERVAL {
                Self::send(connection, &Heartbeat {})?;
                last_sent = Instant::now();
            }
            let frame = match connection.receive(Instant::now() + POLL_SLICE) {
                Ok(frame) => frame,
                Err(TransportError::TimedOut) if last_received.elapsed() < HOST_SILENCE => {
                    continue;
                }
                Err(_) => return Err(GroupEnd::Retry),
            };
            last_received = Instant::now();
            self.control_frame(&frame, &negotiated, &mut resends)?;
        }
    }

    /// Handles one host frame on the control path.
    fn control_frame(
        &self,
        frame: &OwnedFrame,
        negotiated: &super::protocol::hello::ReceiveLimits,
        resends: &mut TransientResends,
    ) -> Result<(), GroupEnd> {
        match frame.kind {
            FrameKind::EventBatch => {
                let batch = EventBatch::decode(
                    Frame {
                        kind: frame.kind,
                        payload: &frame.payload,
                    },
                    negotiated,
                )
                .map_err(|_| GroupEnd::Retry)?;
                let records = batch
                    .records()
                    .map(EventRecord::decode)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| GroupEnd::Retry)?;
                match self.sink.apply(&records) {
                    Ok(()) => {
                        self.shared().objects_wake.store(true, Ordering::SeqCst);
                        Ok(())
                    }
                    Err(ReplicaFailure::Diverged) => {
                        Err(GroupEnd::Ended(ErrorCategory::HistoryMismatch))
                    }
                    // Resumes from the last applied record after reconnecting.
                    Err(ReplicaFailure::Invalid | ReplicaFailure::Storage) => Err(GroupEnd::Retry),
                }
            }
            FrameKind::Receipt => {
                let receipt: Receipt = frame.decode().map_err(|_| GroupEnd::Retry)?;
                if receipt.state == super::protocol::command::ReceiptState::Failed
                    && receipt.failure.is_some_and(ErrorCategory::is_transient)
                    && resends.failed(receipt.op, Instant::now()) == TransientAnswer::Exhausted
                {
                    self.sink.resends_exhausted(&receipt);
                } else {
                    self.sink.receipt(&receipt);
                }
                Ok(())
            }
            FrameKind::AgentNotes => {
                let notes: AgentNotes = frame.decode().map_err(|_| GroupEnd::Retry)?;
                self.sink.agent_notes(&notes.notes);
                Ok(())
            }
            FrameKind::AttachmentNotes => {
                let notes: AttachmentNotes = frame.decode().map_err(|_| GroupEnd::Retry)?;
                self.sink.attachment_notes(&notes.notes);
                Ok(())
            }
            FrameKind::DesignNotes => {
                let notes: DesignNotes = frame.decode().map_err(|_| GroupEnd::Retry)?;
                self.sink.design_notes(&notes.notes);
                Ok(())
            }
            FrameKind::Heartbeat => Ok(()),
            FrameKind::Error => match frame.decode::<ErrorMessage>() {
                Ok(error) if ends_link(error.category) => Err(GroupEnd::Ended(error.category)),
                _ => Err(GroupEnd::Retry),
            },
            _ => Err(GroupEnd::Retry),
        }
    }

    fn serve_objects(
        &self,
        mut connection: GuestConnection,
        group_end: &AtomicBool,
        uploads: &Mutex<GroupUploads>,
    ) -> GroupEnd {
        self.objects_loop(&mut connection, group_end, uploads)
            .err()
            .unwrap_or(GroupEnd::Retry)
    }

    fn objects_loop(
        &self,
        connection: &mut GuestConnection,
        group_end: &AtomicBool,
        uploads: &Mutex<GroupUploads>,
    ) -> Result<(), GroupEnd> {
        let mut unavailable: HashSet<Sha256Digest> = HashSet::new();
        let mut pending = true;
        let mut last_sent = Instant::now();
        let design = connection.negotiated().has(DESIGN);
        loop {
            self.check(group_end)?;
            if self.shared().objects_wake.swap(false, Ordering::SeqCst) {
                // New records may make an unavailable object available.
                unavailable.clear();
                pending = true;
            }
            if pending && design && self.upload_pictures(connection, group_end, uploads)? {
                last_sent = Instant::now();
            }
            if pending {
                let mut wanted: Vec<_> = self
                    .sink
                    .missing_objects()
                    .into_iter()
                    .filter(|digest| !unavailable.contains(digest))
                    .collect();
                wanted.sort_unstable();
                wanted.dedup();
                wanted.truncate(MAX_OBJECT_REQUEST_DIGESTS);
                if wanted.is_empty() {
                    pending = false;
                } else {
                    Self::send(
                        connection,
                        &ObjectRequest {
                            digests: wanted.clone(),
                        },
                    )?;
                    last_sent = Instant::now();
                    for digest in wanted {
                        self.check(group_end)?;
                        match fetch_object(connection, digest)? {
                            Some(bytes) => match self.sink.store_object(&digest, bytes) {
                                Ok(()) => {}
                                Err(ReplicaFailure::Storage) => return Err(GroupEnd::Retry),
                                Err(ReplicaFailure::Invalid | ReplicaFailure::Diverged) => {
                                    unavailable.insert(digest);
                                    self.sink.object_unavailable(&digest);
                                }
                            },
                            None => {
                                unavailable.insert(digest);
                                self.sink.object_unavailable(&digest);
                            }
                        }
                    }
                    continue;
                }
            }
            if last_sent.elapsed() >= HEARTBEAT_INTERVAL {
                Self::send(connection, &Heartbeat {})?;
                last_sent = Instant::now();
            }
            // The host sends nothing unrequested on this path; the receive is the wait.
            match connection.receive(Instant::now() + POLL_SLICE) {
                Err(TransportError::TimedOut) => {}
                Ok(frame) if frame.kind == FrameKind::Heartbeat => {}
                _ => return Err(GroupEnd::Retry),
            }
        }
    }

    /// Uploads the pictures of the design command the control path holds that the host has not
    /// answered yet, and records each answer; wakes the control path after each. A picture this
    /// device no longer holds is recorded as refused without asking the host. A `Busy` host still
    /// holds pictures no command used: the group ends, and the host forgets them when the next
    /// group attaches. Returns whether anything was sent.
    fn upload_pictures(
        &self,
        connection: &mut GuestConnection,
        group_end: &AtomicBool,
        uploads: &Mutex<GroupUploads>,
    ) -> Result<bool, GroupEnd> {
        let Some((op, wanted)) = lock(uploads).unanswered() else {
            return Ok(false);
        };
        let mut sent = false;
        for digest in wanted {
            self.check(group_end)?;
            let kept = match self
                .sink
                .upload_bytes(&digest)
                .filter(|bytes| (1..=MAX_UPLOAD_BYTES).contains(&(bytes.len() as u64)))
            {
                Some(bytes) => {
                    sent = true;
                    match upload_object(connection, digest, &bytes)? {
                        UploadOutcome::Kept => true,
                        UploadOutcome::Refused => false,
                        UploadOutcome::Busy => return Err(GroupEnd::Retry),
                    }
                }
                None => false,
            };
            lock(uploads).record(op, digest, kept);
            self.shared().outbox_wake.store(true, Ordering::SeqCst);
        }
        Ok(sent)
    }

    fn serve_presence(&self, mut connection: GuestConnection, group_end: &AtomicBool) -> GroupEnd {
        self.presence_loop(&mut connection, group_end)
            .err()
            .unwrap_or(GroupEnd::Retry)
    }

    fn presence_loop(
        &self,
        connection: &mut GuestConnection,
        group_end: &AtomicBool,
    ) -> Result<(), GroupEnd> {
        let mut sent_version = None;
        let mut last_update: Option<Instant> = None;
        let mut last_sent = Instant::now();
        loop {
            self.check(group_end)?;
            let shared = self.shared();
            let due = last_update.is_none_or(|sent| sent.elapsed() >= PRESENCE_SEND_INTERVAL);
            if due && sent_version != Some(shared.presence_version.load(Ordering::SeqCst)) {
                let (version, update) = {
                    let presence = shared
                        .presence
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    let now = Instant::now();
                    (
                        shared.presence_version.load(Ordering::SeqCst),
                        PresenceUpdate {
                            file: presence.file.clone(),
                            repository: presence.repository.clone(),
                            activity: presence.activity.map(|activity| activity.at(now)),
                            typing: presence.typing.and_then(|typing| typing.active(now)),
                        }
                        .for_peer(connection.negotiated().has(PRESENCE_ACTIVITY)),
                    )
                };
                Self::send(connection, &update)?;
                sent_version = Some(version);
                last_update = Some(Instant::now());
                last_sent = Instant::now();
            }
            if last_sent.elapsed() >= HEARTBEAT_INTERVAL {
                Self::send(connection, &Heartbeat {})?;
                last_sent = Instant::now();
            }
            match connection.receive(Instant::now() + POLL_SLICE) {
                Err(TransportError::TimedOut) => {}
                Ok(frame) if frame.kind == FrameKind::Heartbeat => {}
                Ok(frame) if frame.kind == FrameKind::PresenceState => {
                    let state: PresenceState = frame.decode().map_err(|_| GroupEnd::Retry)?;
                    self.sink.presence(state.entries);
                }
                _ => return Err(GroupEnd::Retry),
            }
        }
    }
}

/// A group's upload of design pictures (`design`): one command's pictures at a time. The control
/// path names the design command it holds; the object path uploads that command's pictures just
/// before it is sent, and the record is forgotten once the command is sent or settled refused.
/// The host uses an upload up with the command that references it, so a resent command uploads
/// its pictures again.
#[derive(Debug, Default)]
struct GroupUploads {
    current: Option<CommandUploads>,
}

/// The pictures of the design command being uploaded and the host's answers so far.
#[derive(Debug)]
struct CommandUploads {
    op: WireUuid,
    pictures: Vec<Sha256Digest>,
    kept: HashSet<Sha256Digest>,
    refused: bool,
}

/// Whether a command's pictures may go to the host ([`GroupUploads::state`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UploadState {
    /// Every picture was kept: send the command now.
    Kept,
    /// The command's pictures are now the ones to upload: wake the object path and hold it.
    Started,
    /// A picture has no answer yet, or another command's pictures are being uploaded: hold it.
    Waiting,
    /// The host refused a picture: the command cannot succeed.
    Refused,
}

impl GroupUploads {
    /// What the pictures `digests` of command `op` allow; starts uploading them when no other
    /// command's pictures are being uploaded. A refused command's record is forgotten here; a
    /// kept one's once it is sent ([`Self::sent`]).
    fn state(&mut self, op: WireUuid, digests: &[Sha256Digest]) -> UploadState {
        let Some(current) = &self.current else {
            self.current = Some(CommandUploads {
                op,
                pictures: digests.to_vec(),
                kept: HashSet::new(),
                refused: false,
            });
            return UploadState::Started;
        };
        if current.op != op {
            UploadState::Waiting
        } else if current.refused {
            self.current = None;
            UploadState::Refused
        } else if current
            .pictures
            .iter()
            .all(|digest| current.kept.contains(digest))
        {
            UploadState::Kept
        } else {
            UploadState::Waiting
        }
    }

    /// The command `op` was sent (or settled without the host): its pictures are forgotten.
    fn sent(&mut self, op: WireUuid) {
        if self
            .current
            .as_ref()
            .is_some_and(|current| current.op == op)
        {
            self.current = None;
        }
    }

    /// Forgets the command being uploaded when it is no longer outgoing.
    fn retain_outgoing(&mut self, outgoing: &[CommandEnvelope]) {
        if let Some(current) = &self.current
            && !outgoing.iter().any(|command| command.op == current.op)
        {
            self.current = None;
        }
    }

    /// The command being uploaded and its pictures the host has not answered yet.
    fn unanswered(&self) -> Option<(WireUuid, Vec<Sha256Digest>)> {
        let current = self.current.as_ref().filter(|current| !current.refused)?;
        Some((
            current.op,
            current
                .pictures
                .iter()
                .filter(|digest| !current.kept.contains(*digest))
                .copied()
                .collect(),
        ))
    }

    /// Records the host's answer for picture `digest` of command `op` (ignored when that command
    /// is no longer the one being uploaded).
    fn record(&mut self, op: WireUuid, digest: Sha256Digest, kept: bool) {
        let Some(current) = self.current.as_mut().filter(|current| current.op == op) else {
            return;
        };
        if kept {
            current.kept.insert(digest);
        } else {
            current.refused = true;
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A refused command's receipt, settled by the guest itself when the outcome is certain without
/// the host.
fn failed(op: WireUuid, category: ErrorCategory) -> Receipt {
    Receipt {
        op,
        state: super::protocol::command::ReceiptState::Failed,
        through_seq: None,
        result: None,
        failure: Some(category),
    }
}

/// Offers `bytes` as the object `digest`, sends its chunks and receives the host's answer.
fn upload_object(
    connection: &mut GuestConnection,
    digest: Sha256Digest,
    bytes: &[u8],
) -> Result<UploadOutcome, GroupEnd> {
    LinkWorker::send(
        connection,
        &ObjectUpload {
            object: digest,
            size: bytes.len() as u64,
        },
    )?;
    let limits = FrameLimits::negotiated(ConnectionPath::Objects, connection.negotiated());
    let mut out = Vec::new();
    for (index, data) in bytes.chunks(CHUNK_SIZE).enumerate() {
        out.clear();
        ObjectChunk {
            object: digest,
            // At most MAX_UPLOAD_BYTES / CHUNK_SIZE chunks.
            index: u32::try_from(index).map_err(|_| GroupEnd::Retry)?,
            data,
        }
        .encode(&limits, &mut out)
        .map_err(|_| GroupEnd::Retry)?;
        connection
            .send_encoded(&out, Instant::now() + LINK_SEND_DEADLINE)
            .map_err(|_| GroupEnd::Retry)?;
    }
    let frame = connection
        .receive(Instant::now() + OBJECT_STEP)
        .map_err(|_| GroupEnd::Retry)?;
    let reply: UploadReply = frame.decode().map_err(|_| GroupEnd::Retry)?;
    if reply.object != digest {
        return Err(GroupEnd::Retry);
    }
    Ok(reply.outcome)
}

/// Receives the host's reply for `digest` and, when available, its chunks in order.
fn fetch_object(
    connection: &mut GuestConnection,
    digest: Sha256Digest,
) -> Result<Option<Vec<u8>>, GroupEnd> {
    let receive = |connection: &mut GuestConnection| {
        connection
            .receive(Instant::now() + OBJECT_STEP)
            .map_err(|_| GroupEnd::Retry)
    };
    let frame = receive(connection)?;
    let reply: ObjectReply = frame.decode().map_err(|_| GroupEnd::Retry)?;
    if reply.object != digest {
        return Err(GroupEnd::Retry);
    }
    let Some(size) = reply.size else {
        return Ok(None);
    };
    // At most MAX_ATTACHMENT_OBJECT_BYTES, checked when the reply was decoded; an object above
    // MAX_OBJECT_BYTES is an attachment, which only a host that negotiated `attachments` sends.
    if size > MAX_OBJECT_BYTES && !connection.negotiated().has(ATTACHMENTS) {
        return Err(GroupEnd::Retry);
    }
    let size = usize::try_from(size).map_err(|_| GroupEnd::Retry)?;
    let mut bytes = Vec::with_capacity(size);
    for index in 0..size.div_ceil(CHUNK_SIZE) {
        let frame = receive(connection)?;
        let chunk = ObjectChunk::decode(Frame {
            kind: frame.kind,
            payload: &frame.payload,
        })
        .map_err(|_| GroupEnd::Retry)?;
        let expected = (size - index * CHUNK_SIZE).min(CHUNK_SIZE);
        if chunk.object != digest
            || usize::try_from(chunk.index).ok() != Some(index)
            || chunk.data.len() != expected
        {
            return Err(GroupEnd::Retry);
        }
        bytes.extend_from_slice(chunk.data);
    }
    Ok(Some(bytes))
}

#[cfg(test)]
#[path = "guest_tests.rs"]
mod tests;
