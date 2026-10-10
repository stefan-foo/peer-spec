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
//! Dependency direction: uses `transport`, `tls`, `identity`, `pairing`, `invitation`, `trust`,
//! `enrollment`, `group` and the codec.
use super::enrollment::{
    Admission, AdmissionResult, AdmissionState, DenyReason, DisplayName, PairCodeShown, PairDenied,
    PairOffer, PairRequest, PairReveal,
};
use super::group::{GroupAccepted, GroupAttach, GroupPath, GroupToken};
use super::identity::{DeviceIdentity, KeyPin};
use super::invitation::Invitation;
use super::lifecycle::{CollaborationConnectionScope, CollaborationGateError};
use super::pairing::{
    ComparisonCode, JoinMode, Nonce, NonceCommitment, PairingError, PairingExporter,
    PairingTranscript,
};
use super::protocol::DecodeError;
use super::protocol::control::{ErrorCategory, ErrorMessage};
use super::protocol::frame::{ConnectionPath, FrameKind, FrameLimits};
use super::protocol::hello::Hello;
use super::protocol::scalar::WireUuid;
use super::tls::{self, HostKeyExpectation, PinRefusal};
use super::transport::{self, FramedConnection, OwnedFrame, PREFACE_DEADLINE, TransportError};
use super::trust::{KnownHosts, TrustStoreError};
use crate::Workbench;
use rustls::ClientConnection;
use std::fmt;
use std::io;
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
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
    let socket = connect_any(&scope, &endpoints, preface)?;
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

    let result = loop {
        if cancel.load(Ordering::SeqCst) {
            // Closing tells the host the request is withdrawn; the cancellation is the result.
            let _closed = connection.close(Instant::now() + POLL_SLICE);
            return Err(JoinError::Cancelled);
        }
        let now = Instant::now();
        if now >= lifetime {
            return Err(JoinError::Expired);
        }
        let frame = match connection.receive((now + POLL_SLICE).min(lifetime)) {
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

/// Opens a TCP connection to the first reachable endpoint before `deadline`.
fn connect_any(
    scope: &CollaborationConnectionScope,
    endpoints: &[SocketAddr],
    deadline: Instant,
) -> Result<TcpStream, JoinError> {
    let mut last_error = None;
    for endpoint in endpoints {
        scope.registration.with_active(|| ())?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(JoinError::Unreachable(io::ErrorKind::TimedOut.into()));
        }
        match TcpStream::connect_timeout(endpoint, remaining) {
            Ok(socket) => {
                scope.track(&socket).map_err(JoinError::Unreachable)?;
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
    let open = |path, token| {
        attach(
            scope,
            identity,
            host,
            data_address,
            admission,
            path,
            token,
            timings,
        )
    };
    let (control, token) = open(GroupPath::Control, None)?;
    let token = token.ok_or(JoinError::Protocol("the control attach returned no token"))?;
    let (objects, _) = open(GroupPath::Objects, Some(token.clone()))?;
    let (presence, _) = open(GroupPath::Presence, Some(token))?;
    Ok(ConnectionGroup {
        control,
        objects,
        presence,
        scope: Arc::clone(scope),
    })
}

/// Opens one data connection with the host pinned and attaches it as `path`: a control attach
/// (no token) returns the new group's token; an object or presence attach presents it.
pub fn attach(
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
    let deadline = Instant::now() + timings.preface;
    let socket = connect_any(scope, &[data_address], deadline)?;
    let secure = transport::connect_registered(socket, config, deadline, Arc::clone(scope))?;
    let mut connection =
        FramedConnection::open(secure, &Hello::local(), FrameLimits::binding(), deadline)?;
    connection.send(
        &GroupAttach {
            session: admission.session,
            epoch: admission.epoch,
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
    if accepted.member != admission.member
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
