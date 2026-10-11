//! Blocking TLS connections over `std::net::TcpStream` with a whole-operation deadline
//! (SPEC-009 protocol §2.2 and §3).
//!
//! [`connect`] and [`accept`] run the full TLS 1.3 handshake of a [`super::tls`] configuration,
//! then require ALPN `peerspec/1` and take the peer's proven [`KeyPin`]. Sockets are
//! non-blocking: a read or write that cannot progress waits a short, growing pause (at most
//! [`MAX_IO_PAUSE`]) and retries until the caller's deadline, so a peer that sends slowly cannot
//! stretch an operation past it and a socket shut down by another thread ends the operation
//! promptly. Socket timeouts are never used: on Windows a send or receive that times out may
//! already have moved bytes the caller is not told about, which corrupts the TLS stream.
//! Protocol §3 gives each connection 5 seconds ([`PREFACE_DEADLINE`]) for the handshake, the `PSP1` preface and Hello
//! together ([`SecureConnection::exchange_hello`]). Reads are bounded by rustls' record buffers and the
//! codec's [`FrameDecoder`], never by a peer-declared size. After Hello, [`FramedConnection`]
//! sends and receives whole frames under the connection's [`FrameLimits`]. One thread per
//! connection; no async runtime.
//!
//! Dependency direction: uses `tls` configurations, `identity` pins and the `protocol` codec.
use super::identity::KeyPin;
use super::lifecycle::{CollaborationConnectionScope, CollaborationRegistration};
use super::protocol::ControlMessage;
use super::protocol::frame::{self, Frame, FrameDecoder, FrameError, FrameKind, FrameLimits};
use super::protocol::hello::{Hello, Incompatible, Negotiated, negotiate};
use super::protocol::{DecodeError, EncodeError};
use super::tls::{self, ALPN, PinRefusal};
use rustls::{ClientConfig, ClientConnection, ConnectionCommon, ServerConfig, ServerConnection};
use rustls::{Error, SideData};
use std::fmt;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::ops::DerefMut;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Time from accepting or opening a connection until its TLS handshake, `PSP1` preface and Hello
/// are complete (protocol §3).
pub const PREFACE_DEADLINE: Duration = Duration::from_secs(5);

/// Bytes read from the TLS stream per call while waiting for Hello.
const READ_CHUNK: usize = 4096;

/// First pause after a socket call that could not progress; each further pause doubles up to
/// [`MAX_IO_PAUSE`], and progress starts again from this one.
const MIN_IO_PAUSE: Duration = Duration::from_millis(1);

/// Longest pause between two attempts of a waiting operation, and so the latency of noticing
/// data, buffer space or a socket another thread shut down (revocation, Stop sharing).
const MAX_IO_PAUSE: Duration = Duration::from_millis(10);

/// Why a connection failed or was refused. Texts carry no secrets.
#[derive(Debug)]
pub enum TransportError {
    /// The deadline passed.
    TimedOut,
    /// The peer closed the connection before the expected bytes.
    Closed,
    /// A socket error.
    Io(io::Error),
    /// This side's verifier refused the peer's key: a changed host key, a device that is not a
    /// member, or a certificate chain. Nothing was sent after the refusal.
    PeerKeyRefused(PinRefusal),
    /// Any other TLS failure, including an alert from a peer that refused this side.
    Tls(Error),
    /// The handshake completed without ALPN `peerspec/1`.
    NoApplicationProtocol,
    /// The peer's byte stream broke the framing rules.
    Frame(FrameError),
    /// The peer's Hello did not decode.
    Decode(DecodeError),
    /// This side could not encode its own Hello.
    Encode(EncodeError),
    /// The Hellos have no common protocol (`IncompatibleProtocol`).
    Incompatible(Incompatible),
}

impl TransportError {
    fn from_tls(error: Error) -> Self {
        match PinRefusal::from_tls_error(&error) {
            Some(refusal) => Self::PeerKeyRefused(refusal),
            None => Self::Tls(error),
        }
    }

    /// Maps an error of rustls' socket calls: rustls reports its own failures inside an
    /// `InvalidData` I/O error.
    fn from_io(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => Self::TimedOut,
            _ => match error
                .get_ref()
                .and_then(|inner| inner.downcast_ref::<Error>())
            {
                Some(tls) => Self::from_tls(tls.clone()),
                None => Self::Io(error),
            },
        }
    }
}

impl fmt::Display for TransportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TimedOut => formatter.write_str("the connection timed out"),
            Self::Closed => formatter.write_str("the peer closed the connection"),
            Self::Io(error) => write!(formatter, "connection failure: {error}"),
            Self::PeerKeyRefused(refusal) => write!(formatter, "peer refused: {refusal}"),
            Self::Tls(error) => write!(formatter, "TLS failure: {error}"),
            Self::NoApplicationProtocol => {
                formatter.write_str("the peer does not speak peerspec/1")
            }
            Self::Frame(error) => write!(formatter, "framing failure: {error}"),
            Self::Decode(error) => write!(formatter, "invalid Hello: {error}"),
            Self::Encode(error) => write!(formatter, "Hello not encoded: {error}"),
            Self::Incompatible(error) => write!(formatter, "incompatible protocol: {error}"),
        }
    }
}

impl std::error::Error for TransportError {}

/// Opens the guest side of a connection over a connected socket.
pub fn connect(
    socket: TcpStream,
    config: Arc<ClientConfig>,
    deadline: Instant,
) -> Result<SecureConnection<ClientConnection>, TransportError> {
    let connection =
        ClientConnection::new(config, tls::server_name()).map_err(TransportError::Tls)?;
    SecureConnection::establish(connection, socket, deadline, None)
}

/// Connects within an explicitly registered guest scope.
pub(crate) fn connect_registered(
    socket: TcpStream,
    config: Arc<ClientConfig>,
    deadline: Instant,
    scope: Arc<CollaborationConnectionScope>,
) -> Result<SecureConnection<ClientConnection>, TransportError> {
    let connection =
        ClientConnection::new(config, tls::server_name()).map_err(TransportError::Tls)?;
    let mut secure = SecureConnection::establish(
        connection,
        socket,
        deadline,
        Some(Arc::clone(&scope.registration)),
    )?;
    secure.ownership = Some(scope);
    Ok(secure)
}

/// Connects for a registered component that owns its sockets itself (the guest replica link);
/// every socket operation checks `registration`.
pub(crate) fn connect_in(
    socket: TcpStream,
    config: Arc<ClientConfig>,
    deadline: Instant,
    registration: Arc<CollaborationRegistration>,
) -> Result<SecureConnection<ClientConnection>, TransportError> {
    let connection =
        ClientConnection::new(config, tls::server_name()).map_err(TransportError::Tls)?;
    SecureConnection::establish(connection, socket, deadline, Some(registration))
}

/// Accepts the host side of a connection over an accepted socket.
pub fn accept(
    socket: TcpStream,
    config: Arc<ServerConfig>,
    deadline: Instant,
) -> Result<SecureConnection<ServerConnection>, TransportError> {
    let connection = ServerConnection::new(config).map_err(TransportError::Tls)?;
    SecureConnection::establish(connection, socket, deadline, None)
}

/// Accepts within an explicitly registered host session.
pub(crate) fn accept_registered(
    socket: TcpStream,
    config: Arc<ServerConfig>,
    deadline: Instant,
    registration: Arc<CollaborationRegistration>,
) -> Result<SecureConnection<ServerConnection>, TransportError> {
    let connection = ServerConnection::new(config).map_err(TransportError::Tls)?;
    SecureConnection::establish(connection, socket, deadline, Some(registration))
}

/// An established TLS connection with a proven peer key.
pub struct SecureConnection<C> {
    connection: C,
    socket: TcpStream,
    peer: KeyPin,
    registration: Option<Arc<CollaborationRegistration>>,
    ownership: Option<Arc<CollaborationConnectionScope>>,
}

impl<C> fmt::Debug for SecureConnection<C> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SecureConnection")
            .field("peer", &self.peer)
            .finish_non_exhaustive()
    }
}

/// The outcome of the Hello exchange.
#[derive(Debug)]
pub struct HelloExchange {
    /// The peer's Hello.
    pub peer: Hello,
    /// The agreed parameters; the caller applies their frame limits to [`Self::decoder`].
    pub negotiated: Negotiated,
    /// The connection's decoder, holding any bytes the peer sent after Hello.
    pub decoder: FrameDecoder,
    /// Bytes read after Hello that the decoder could not take yet; offer them to it after
    /// draining its frames.
    pub unread: Vec<u8>,
}

impl<C, S> SecureConnection<C>
where
    C: DerefMut<Target = ConnectionCommon<S>>,
    S: SideData,
{
    fn establish(
        connection: C,
        socket: TcpStream,
        deadline: Instant,
        registration: Option<Arc<CollaborationRegistration>>,
    ) -> Result<Self, TransportError> {
        socket.set_nonblocking(true).map_err(TransportError::Io)?;
        let mut pending = PendingConnection {
            connection,
            socket,
            registration,
        };
        pending.handshake(deadline)?;
        let PendingConnection {
            connection,
            socket,
            registration,
        } = pending;
        if connection.alpn_protocol() != Some(ALPN) {
            return Err(TransportError::NoApplicationProtocol);
        }
        let certificate = connection
            .peer_certificates()
            .and_then(<[_]>::first)
            .ok_or(TransportError::Tls(Error::NoCertificatesPresented))?;
        let peer = KeyPin::of_certificate(certificate).map_err(TransportError::Tls)?;
        Ok(Self {
            connection,
            socket,
            peer,
            registration,
            ownership: None,
        })
    }

    /// The peer's proven key pin.
    pub fn peer(&self) -> KeyPin {
        self.peer
    }

    /// The TLS connection, for the pairing exporter.
    pub fn connection(&self) -> &C {
        &self.connection
    }

    /// Sends the `PSP1` preface and `local`, then reads the peer's preface and Hello, all before
    /// `deadline`, and negotiates.
    pub fn exchange_hello(
        &mut self,
        local: &Hello,
        deadline: Instant,
    ) -> Result<HelloExchange, TransportError> {
        let mut out = Vec::new();
        frame::encode_preface(&mut out);
        local
            .encode(&FrameLimits::handshake(), &mut out)
            .map_err(TransportError::Encode)?;
        self.write_all(&out, deadline)?;

        let mut decoder = FrameDecoder::new(FrameLimits::handshake());
        let mut unread = Vec::new();
        let mut chunk = [0; READ_CHUNK];
        loop {
            let peer = match decoder.next_frame() {
                Ok(Some(frame)) => Some(Hello::decode(frame).map_err(TransportError::Decode)?),
                Ok(None) => None,
                Err(error) => return Err(TransportError::Frame(error)),
            };
            if let Some(peer) = peer {
                let negotiated = negotiate(local, &peer).map_err(TransportError::Incompatible)?;
                return Ok(HelloExchange {
                    peer,
                    negotiated,
                    decoder,
                    unread,
                });
            }
            let read = self.read(&mut chunk, deadline)?;
            if read == 0 {
                return Err(TransportError::Closed);
            }
            let taken = decoder.fill(&chunk[..read]);
            // The decoder takes less only when one maximal frame is already buffered, so the
            // next `next_frame` returns it; keep the rest for the caller.
            unread.extend_from_slice(&chunk[taken..read]);
        }
    }

    /// Writes `bytes` as application data and flushes them before `deadline`.
    pub fn write_all(&mut self, mut bytes: &[u8], deadline: Instant) -> Result<(), TransportError> {
        check_registration(self.registration.as_deref())?;
        while !bytes.is_empty() {
            let written = self
                .connection
                .writer()
                .write(bytes)
                .map_err(TransportError::Io)?;
            if written == 0 && !self.connection.wants_write() {
                return Err(TransportError::Io(io::ErrorKind::WriteZero.into()));
            }
            bytes = &bytes[written..];
            flush(
                &mut self.connection,
                &mut self.socket,
                deadline,
                self.registration.as_deref(),
            )?;
        }
        flush(
            &mut self.connection,
            &mut self.socket,
            deadline,
            self.registration.as_deref(),
        )
    }

    /// Reads application data into `buffer` before `deadline`; `Ok(0)` after the peer's
    /// `close_notify`.
    pub fn read(&mut self, buffer: &mut [u8], deadline: Instant) -> Result<usize, TransportError> {
        loop {
            check_registration(self.registration.as_deref())?;
            match self.connection.reader().read(buffer) {
                Ok(read) => return Ok(read),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                    return Err(TransportError::Closed);
                }
                Err(error) => return Err(TransportError::Io(error)),
            }
            receive(
                &mut self.connection,
                &mut self.socket,
                deadline,
                self.registration.as_deref(),
            )?;
        }
    }

    /// Sends `close_notify` before `deadline`.
    pub fn close(mut self, deadline: Instant) -> Result<(), TransportError> {
        self.connection.send_close_notify();
        flush(
            &mut self.connection,
            &mut self.socket,
            deadline,
            self.registration.as_deref(),
        )
    }
}

/// One received frame, copied out of the decoder (at most the connection's largest bound).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedFrame {
    pub kind: FrameKind,
    pub payload: Vec<u8>,
}

impl OwnedFrame {
    /// Decodes this frame as `M`, refusing another kind.
    pub fn decode<M: ControlMessage>(&self) -> Result<M, DecodeError> {
        M::decode(Frame {
            kind: self.kind,
            payload: &self.payload,
        })
    }
}

/// A connection after the Hello exchange: whole frames in both directions under one
/// [`FrameLimits`], which the owner changes as the connection moves through its phases.
///
/// Received bytes are buffered by the codec's decoder (at most one maximal frame) plus at most
/// one read chunk, so a peer cannot grow memory. A receive that times out leaves every buffered
/// byte in place, so callers may poll with short deadlines.
pub struct FramedConnection<C> {
    secure: SecureConnection<C>,
    negotiated: Negotiated,
    decoder: FrameDecoder,
    unread: Vec<u8>,
    limits: FrameLimits,
}

impl<C> fmt::Debug for FramedConnection<C> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FramedConnection")
            .field("peer", &self.secure.peer)
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

impl<C, S> FramedConnection<C>
where
    C: DerefMut<Target = ConnectionCommon<S>>,
    S: SideData,
{
    /// Exchanges Hello on `secure` before `deadline`, then applies `limits` to every following
    /// frame in both directions.
    pub fn open(
        mut secure: SecureConnection<C>,
        local: &Hello,
        limits: FrameLimits,
        deadline: Instant,
    ) -> Result<Self, TransportError> {
        let exchange = secure.exchange_hello(local, deadline)?;
        let mut decoder = exchange.decoder;
        decoder.set_limits(limits);
        Ok(Self {
            secure,
            negotiated: exchange.negotiated,
            decoder,
            unread: exchange.unread,
            limits,
        })
    }

    /// The peer's proven key pin.
    pub fn peer(&self) -> KeyPin {
        self.secure.peer
    }

    /// The parameters agreed in Hello.
    pub fn negotiated(&self) -> &Negotiated {
        &self.negotiated
    }

    /// The TLS connection, for the pairing exporter.
    pub fn connection(&self) -> &C {
        &self.secure.connection
    }

    /// Applies new limits to frames not yet received and to frames sent from now on.
    pub fn set_limits(&mut self, limits: FrameLimits) {
        self.limits = limits;
        self.decoder.set_limits(limits);
    }

    /// Encodes `message` as one frame and sends it before `deadline`.
    pub fn send<M: ControlMessage>(
        &mut self,
        message: &M,
        deadline: Instant,
    ) -> Result<(), TransportError> {
        let mut out = Vec::new();
        message
            .encode(&self.limits, &mut out)
            .map_err(TransportError::Encode)?;
        self.secure.write_all(&out, deadline)
    }

    /// Sends bytes that already hold whole frames encoded under this connection's limits.
    pub fn send_encoded(&mut self, frames: &[u8], deadline: Instant) -> Result<(), TransportError> {
        self.secure.write_all(frames, deadline)
    }

    /// Receives the next frame before `deadline`. [`TransportError::TimedOut`] leaves the
    /// connection usable; every other error is final.
    pub fn receive(&mut self, deadline: Instant) -> Result<OwnedFrame, TransportError> {
        check_registration(self.secure.registration.as_deref())?;
        let mut chunk = [0; READ_CHUNK];
        loop {
            match self.decoder.next_frame() {
                Ok(Some(frame)) => {
                    return Ok(OwnedFrame {
                        kind: frame.kind,
                        payload: frame.payload.to_vec(),
                    });
                }
                Ok(None) => {}
                Err(error) => return Err(TransportError::Frame(error)),
            }
            if !self.unread.is_empty() {
                let taken = self.decoder.fill(&self.unread);
                self.unread.drain(..taken);
                if taken > 0 {
                    continue;
                }
            }
            let read = self.secure.read(&mut chunk, deadline)?;
            if read == 0 {
                return Err(TransportError::Closed);
            }
            let taken = self.decoder.fill(&chunk[..read]);
            self.unread.extend_from_slice(&chunk[taken..read]);
        }
    }

    /// Sends `close_notify` before `deadline`.
    pub fn close(self, deadline: Instant) -> Result<(), TransportError> {
        self.secure.close(deadline)
    }
}

/// A connection whose handshake has not completed.
struct PendingConnection<C> {
    connection: C,
    socket: TcpStream,
    registration: Option<Arc<CollaborationRegistration>>,
}

impl<C, S> PendingConnection<C>
where
    C: DerefMut<Target = ConnectionCommon<S>>,
    S: SideData,
{
    fn handshake(&mut self, deadline: Instant) -> Result<(), TransportError> {
        while self.connection.is_handshaking() {
            if self.connection.wants_write() {
                flush(
                    &mut self.connection,
                    &mut self.socket,
                    deadline,
                    self.registration.as_deref(),
                )?;
                continue;
            }
            receive(
                &mut self.connection,
                &mut self.socket,
                deadline,
                self.registration.as_deref(),
            )?;
        }
        flush(
            &mut self.connection,
            &mut self.socket,
            deadline,
            self.registration.as_deref(),
        )
    }
}

/// Reads one batch of TLS records and processes them. On a TLS failure the alert rustls queued
/// is sent before the error is returned.
fn receive<C, S>(
    connection: &mut C,
    socket: &mut TcpStream,
    deadline: Instant,
    registration: Option<&CollaborationRegistration>,
) -> Result<(), TransportError>
where
    C: DerefMut<Target = ConnectionCommon<S>>,
    S: SideData,
{
    let mut pause = IoPause::new(deadline);
    let read = loop {
        check_registration(registration)?;
        match connection.read_tls(socket) {
            Ok(read) => break read,
            Err(error) if would_block(&error) => pause.wait()?,
            Err(error) => return Err(TransportError::from_io(error)),
        }
    };
    if read == 0 {
        return Err(TransportError::Closed);
    }
    if let Err(error) = connection.process_new_packets() {
        // The alert tells the peer why; the original failure is what the caller needs, so a
        // failure to deliver the alert is not reported over it.
        let _alert_delivery = flush(connection, socket, deadline, registration);
        return Err(TransportError::from_tls(error));
    }
    flush(connection, socket, deadline, registration)
}

/// Writes every pending TLS record before `deadline`.
fn flush<C, S>(
    connection: &mut C,
    socket: &mut TcpStream,
    deadline: Instant,
    registration: Option<&CollaborationRegistration>,
) -> Result<(), TransportError>
where
    C: DerefMut<Target = ConnectionCommon<S>>,
    S: SideData,
{
    let mut pause = IoPause::new(deadline);
    while connection.wants_write() {
        check_registration(registration)?;
        let written = match connection.write_tls(socket) {
            Ok(written) => written,
            Err(error) if would_block(&error) => {
                pause.wait()?;
                continue;
            }
            Err(error) => return Err(TransportError::from_io(error)),
        };
        if written == 0 {
            return Err(TransportError::Closed);
        }
        pause.reset();
    }
    socket.flush().map_err(TransportError::from_io)
}

fn check_registration(
    registration: Option<&CollaborationRegistration>,
) -> Result<(), TransportError> {
    if let Some(registration) = registration {
        registration
            .with_active(|| ())
            .map_err(|_| TransportError::Closed)?;
    }
    Ok(())
}

/// Whether a non-blocking socket call could not progress yet; it moved no bytes.
fn would_block(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

/// The pauses of one operation between socket calls that could not progress, bounded by the
/// operation's deadline.
struct IoPause {
    deadline: Instant,
    next: Duration,
}

impl IoPause {
    fn new(deadline: Instant) -> Self {
        Self {
            deadline,
            next: MIN_IO_PAUSE,
        }
    }

    /// Sleeps the next pause, never past the deadline; [`TransportError::TimedOut`] once the
    /// deadline has passed.
    fn wait(&mut self) -> Result<(), TransportError> {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(TransportError::TimedOut);
        }
        std::thread::sleep(self.next.min(remaining));
        self.next = (self.next * 2).min(MAX_IO_PAUSE);
        Ok(())
    }

    /// The socket progressed: the next wait starts from the shortest pause again.
    fn reset(&mut self) {
        self.next = MIN_IO_PAUSE;
    }
}

#[cfg(test)]
#[path = "transport_tests.rs"]
mod tests;
