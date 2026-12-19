//! Bounded TLS 1.3 and length-prefixed JSON transport for the phone endpoint.
//!
//! This protocol deliberately does not reuse the collaboration Hello and frame grammar. A phone
//! endpoint has one request per short-lived connection, so keeping the wire envelope small makes
//! the mobile implementation auditable while the existing device-key TLS verifier still owns
//! authentication.

use crate::collaboration::identity::KeyPin;
use crate::collaboration::pairing::{PairingError, PairingExporter};
use rustls::{ServerConfig, ServerConnection};
use std::fmt;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// ALPN selected by the phone endpoint. It is intentionally separate from LAN collaboration.
pub(crate) const ALPN: &[u8] = b"peerspec-phone/1";

/// Deadline for the handshake, ordinary requests, or each chunk of an admitted upload.
const OPERATION_DEADLINE: Duration = Duration::from_secs(10);
const UPLOAD_DEADLINE: Duration = Duration::from_secs(60);

/// The request body is a single JSON value with a bounded size.
pub(crate) const MAX_REQUEST_BYTES: usize = 64 * 1024;

/// The response body is bounded so a peer cannot make the host buffer unbounded data.
pub(crate) const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

/// Why a phone connection was refused or ended. The listener deliberately exposes no details to
/// the peer beyond the stable protocol error returned by its caller.
#[derive(Debug)]
pub(crate) enum TransportError {
    Io(io::Error),
    Tls(rustls::Error),
    Closed,
    TimedOut,
    WrongProtocol,
    LimitExceeded,
}

impl TransportError {
    /// A bounded category safe for debug-only diagnostics; never includes peer data or TLS text.
    pub(crate) const fn diagnostic_category(&self) -> &'static str {
        match self {
            Self::Io(_) => "io",
            Self::Tls(error) => match error {
                rustls::Error::NoCertificatesPresented => "tls-no-client-certificate",
                rustls::Error::NoApplicationProtocol => "tls-no-alpn",
                rustls::Error::InvalidMessage(_) => "tls-invalid-message",
                rustls::Error::PeerMisbehaved(_) => "tls-peer-misbehaved",
                rustls::Error::AlertReceived(_) => "tls-alert",
                rustls::Error::InvalidCertificate(_) => "tls-invalid-certificate",
                _ => "tls",
            },
            Self::Closed => "closed",
            Self::TimedOut => "timeout",
            Self::WrongProtocol => "wrong-protocol",
            Self::LimitExceeded => "limit",
        }
    }
}

impl fmt::Display for TransportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "I/O failure: {error}"),
            Self::Tls(error) => write!(formatter, "TLS failure: {error}"),
            Self::Closed => formatter.write_str("the peer closed the connection"),
            Self::TimedOut => formatter.write_str("the connection timed out"),
            Self::WrongProtocol => formatter.write_str("the connection used the wrong protocol"),
            Self::LimitExceeded => formatter.write_str("the message exceeded its limit"),
        }
    }
}

/// A phone connection after the mutual TLS handshake. The peer key is proven by the existing
/// collaboration verifier before any JSON bytes are accepted.
pub(crate) struct Connection {
    connection: ServerConnection,
    socket: TcpStream,
    peer: KeyPin,
}

impl fmt::Debug for Connection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PhoneConnection")
            .finish_non_exhaustive()
    }
}

impl Connection {
    /// Completes the handshake, checks the phone ALPN and returns the authenticated peer pin.
    pub(crate) fn accept(
        mut socket: TcpStream,
        config: Arc<ServerConfig>,
    ) -> Result<Self, TransportError> {
        socket.set_nonblocking(true).map_err(TransportError::Io)?;
        let mut connection = ServerConnection::new(config).map_err(TransportError::Tls)?;
        let deadline = Instant::now() + OPERATION_DEADLINE;
        while connection.is_handshaking() {
            if connection.wants_write() {
                flush(&mut connection, &mut socket, deadline)?;
            } else {
                receive(&mut connection, &mut socket, deadline)?;
            }
        }
        flush(&mut connection, &mut socket, deadline)?;
        if connection.alpn_protocol() != Some(ALPN) {
            return Err(TransportError::WrongProtocol);
        }
        let certificate = connection
            .peer_certificates()
            .and_then(<[_]>::first)
            .ok_or(TransportError::Tls(rustls::Error::NoCertificatesPresented))?;
        let peer = KeyPin::of_certificate(certificate).map_err(TransportError::Tls)?;
        Ok(Self {
            connection,
            socket,
            peer,
        })
    }

    pub(crate) fn peer(&self) -> KeyPin {
        self.peer
    }

    /// Exports the completed TLS connection's pairing secret.  The caller must consume it while
    /// this connection remains open; the exporter is zeroized when it leaves the pairing flow.
    pub(crate) fn pairing_exporter(&self) -> Result<PairingExporter, PairingError> {
        PairingExporter::of_connection(&self.connection)
    }

    /// Pairing and ordinary requests stay small. Photos and named files share a single
    /// transfer budget. Reserve it before allocating and recheck the lease between reads.
    pub(crate) fn read_request(
        &mut self,
        mut admit_upload: impl FnMut() -> bool,
    ) -> Result<Vec<u8>, TransportError> {
        let deadline = Instant::now() + OPERATION_DEADLINE;
        let mut prefix = [0; 4];
        self.read_exact(&mut prefix, deadline)?;
        let size = u32::from_be_bytes(prefix) as usize;
        if size == 0 || size > MAX_REQUEST_BYTES + super::images::MAX_ENCODED_BYTES {
            return Err(TransportError::LimitExceeded);
        }
        if size > MAX_REQUEST_BYTES {
            if !admit_upload() {
                return Err(TransportError::LimitExceeded);
            }
            let end = Instant::now() + UPLOAD_DEADLINE;
            let mut body = vec![0; size];
            for (index, chunk) in body.chunks_mut(1024 * 1024).enumerate() {
                if index != 0 && !admit_upload() {
                    return Err(TransportError::Closed);
                }
                self.read_exact(chunk, end.min(Instant::now() + OPERATION_DEADLINE))?;
            }
            return Ok(body);
        }
        let mut body = vec![0; size];
        self.read_exact(&mut body, deadline)?;
        Ok(body)
    }

    /// Writes exactly one bounded length-prefixed JSON response.
    pub(crate) fn write_response(&mut self, body: &[u8]) -> Result<(), TransportError> {
        if body.is_empty() || body.len() > MAX_RESPONSE_BYTES {
            return Err(TransportError::LimitExceeded);
        }
        let deadline = Instant::now() + OPERATION_DEADLINE;
        let mut prefix = (body.len() as u32).to_be_bytes().to_vec();
        prefix.extend_from_slice(body);
        self.write_all(&prefix, deadline)
    }

    fn read_exact(&mut self, buffer: &mut [u8], deadline: Instant) -> Result<(), TransportError> {
        let mut offset = 0;
        while offset < buffer.len() {
            if Instant::now() >= deadline {
                return Err(TransportError::TimedOut);
            }
            match self.connection.reader().read(&mut buffer[offset..]) {
                Ok(0) => return Err(TransportError::Closed),
                Ok(read) => offset += read,
                Err(error) if would_block(&error) => {
                    receive(&mut self.connection, &mut self.socket, deadline)?;
                }
                Err(error) => return Err(TransportError::Io(error)),
            }
        }
        Ok(())
    }

    fn write_all(&mut self, mut bytes: &[u8], deadline: Instant) -> Result<(), TransportError> {
        while !bytes.is_empty() {
            match self.connection.writer().write(bytes) {
                Ok(0) => return Err(TransportError::Closed),
                Ok(written) => bytes = &bytes[written..],
                Err(error) if would_block(&error) => {
                    flush(&mut self.connection, &mut self.socket, deadline)?;
                }
                Err(error) => return Err(TransportError::Io(error)),
            }
            flush(&mut self.connection, &mut self.socket, deadline)?;
        }
        flush(&mut self.connection, &mut self.socket, deadline)
    }
}

fn receive(
    connection: &mut ServerConnection,
    socket: &mut TcpStream,
    deadline: Instant,
) -> Result<(), TransportError> {
    let read = loop {
        match connection.read_tls(socket) {
            Ok(read) => break read,
            Err(error) if would_block(&error) => wait(deadline)?,
            Err(error) => return Err(TransportError::Io(error)),
        }
    };
    if read == 0 {
        return Err(TransportError::Closed);
    }
    connection
        .process_new_packets()
        .map_err(TransportError::Tls)?;
    flush(connection, socket, deadline)
}

fn flush(
    connection: &mut ServerConnection,
    socket: &mut TcpStream,
    deadline: Instant,
) -> Result<(), TransportError> {
    while connection.wants_write() {
        match connection.write_tls(socket) {
            Ok(0) => return Err(TransportError::Closed),
            Ok(_) => {}
            Err(error) if would_block(&error) => wait(deadline)?,
            Err(error) => return Err(TransportError::Io(error)),
        }
    }
    socket.flush().map_err(TransportError::Io)
}

fn wait(deadline: Instant) -> Result<(), TransportError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(TransportError::TimedOut);
    }
    std::thread::sleep(Duration::from_millis(2).min(remaining));
    Ok(())
}

fn would_block(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}
