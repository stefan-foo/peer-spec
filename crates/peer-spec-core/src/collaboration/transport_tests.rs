//! Loopback TLS over real sockets on `127.0.0.1`, one thread per side: pinned mutual TLS with the
//! Hello exchange, refusals of a wrong host key and of an unknown device, the pairing code with
//! and without an interposed device, and the deadline.
use super::*;
use crate::collaboration::identity::DeviceIdentity;
use crate::collaboration::pairing::{
    ComparisonCode, JoinMode, Nonce, NonceCommitment, PairingExporter, PairingTranscript,
};
use crate::collaboration::protocol::frame::{ConnectionPath, FrameKind};
use crate::collaboration::protocol::hello::PROTOCOL_MINOR;
use crate::collaboration::protocol::scalar::WireUuid;
use crate::collaboration::tls::{
    AdmittedKeys, HostKeyExpectation, data_listener_config, enrollment_listener_config,
    guest_config,
};
use crate::collaboration::trust::KnownHosts;
use std::net::{SocketAddr, TcpListener};
use std::thread::{self, JoinHandle};

#[derive(Debug)]
struct Members(Vec<KeyPin>);

impl AdmittedKeys for Members {
    fn admits(&self, pin: &KeyPin) -> bool {
        self.0.contains(pin)
    }
}

fn deadline() -> Instant {
    Instant::now() + PREFACE_DEADLINE
}

/// Accepts one connection on a fresh loopback listener and hands the result to `then`.
fn serve<T: Send + 'static>(
    config: Arc<ServerConfig>,
    then: impl FnOnce(Result<SecureConnection<ServerConnection>, TransportError>) -> T + Send + 'static,
) -> (SocketAddr, JoinHandle<T>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        then(accept(socket, config, deadline()))
    });
    (address, handle)
}

fn dial(
    address: SocketAddr,
    config: Arc<ClientConfig>,
) -> Result<SecureConnection<ClientConnection>, TransportError> {
    connect(TcpStream::connect(address).unwrap(), config, deadline())
}

#[test]
fn pinned_mutual_tls_carries_the_preface_and_hello_within_the_deadline() {
    let host = DeviceIdentity::ephemeral();
    let guest = DeviceIdentity::ephemeral();
    let guest_pin = guest.pin();
    let admitted = Arc::new(Members(vec![guest_pin]));
    let started = Instant::now();
    let (address, server) = serve(
        data_listener_config(&host, admitted).unwrap(),
        move |accepted| {
            let mut connection = accepted.unwrap();
            assert_eq!(connection.peer(), guest_pin);
            let exchange = connection
                .exchange_hello(&Hello::local(), deadline())
                .unwrap();
            // The guest's first frame after Hello arrives through the returned decoder.
            let mut decoder = exchange.decoder;
            decoder.set_limits(FrameLimits::negotiated(
                ConnectionPath::Control,
                &exchange.negotiated,
            ));
            let mut chunk = [0; 64];
            loop {
                if let Some(frame) = decoder.next_frame().unwrap() {
                    assert_eq!(frame.kind, FrameKind::Heartbeat);
                    assert_eq!(frame.payload, b"{}");
                    break;
                }
                let read = connection.read(&mut chunk, deadline()).unwrap();
                assert!(read > 0);
                assert_eq!(decoder.fill(&chunk[..read]), read);
            }
            exchange.negotiated
        },
    );

    let mut connection = dial(
        address,
        guest_config(&guest, HostKeyExpectation::Pinned(host.pin())).unwrap(),
    )
    .unwrap();
    assert_eq!(connection.peer(), host.pin());
    assert_eq!(
        connection.connection().protocol_version(),
        Some(rustls::ProtocolVersion::TLSv1_3)
    );
    assert_eq!(connection.connection().alpn_protocol(), Some(ALPN));
    let exchange = connection
        .exchange_hello(&Hello::local(), deadline())
        .unwrap();
    assert_eq!(exchange.peer, Hello::local());
    assert_eq!(exchange.negotiated.minor, PROTOCOL_MINOR);
    let mut heartbeat = (3u32).to_be_bytes().to_vec();
    heartbeat.push(FrameKind::Heartbeat.byte());
    heartbeat.extend_from_slice(b"{}");
    connection.write_all(&heartbeat, deadline()).unwrap();

    assert_eq!(server.join().unwrap(), exchange.negotiated);
    assert!(started.elapsed() < PREFACE_DEADLINE);
}

#[test]
fn a_changed_host_key_is_refused_before_any_application_data() {
    let host = DeviceIdentity::ephemeral();
    let remembered_host = DeviceIdentity::ephemeral();
    let guest = DeviceIdentity::ephemeral();
    let session = WireUuid::parse("00000000-0000-4000-8000-000000000001").unwrap();
    let mut known_hosts = KnownHosts::new();
    known_hosts
        .remember(remembered_host.pin(), "Host", session)
        .unwrap();
    let expectation = known_hosts.expectation(session, None).unwrap();
    assert_eq!(
        expectation,
        HostKeyExpectation::Pinned(remembered_host.pin())
    );

    let admitted = Arc::new(Members(vec![guest.pin()]));
    let (address, server) = serve(data_listener_config(&host, admitted).unwrap(), |accepted| {
        accepted.map(|_| ()).unwrap_err()
    });
    let refused = dial(address, guest_config(&guest, expectation).unwrap()).unwrap_err();
    assert!(
        matches!(
            refused,
            TransportError::PeerKeyRefused(PinRefusal::HostKeyChanged { expected, presented })
                if expected == remembered_host.pin() && presented == host.pin()
        ),
        "{refused:?}"
    );
    // The host's handshake never completed, so no application byte reached it.
    let host_side = server.join().unwrap();
    assert!(
        matches!(
            host_side,
            TransportError::Tls(_) | TransportError::Closed | TransportError::Io(_)
        ),
        "{host_side:?}"
    );
}

#[test]
fn a_copied_certificate_without_its_key_fails_the_handshake_signature() {
    let host = DeviceIdentity::ephemeral();
    let attacker = DeviceIdentity::ephemeral();
    let guest = DeviceIdentity::ephemeral();
    let impostor = DeviceIdentity::impostor(&host, &attacker);
    let admitted = Arc::new(Members(vec![guest.pin()]));
    let (address, server) = serve(
        data_listener_config(&impostor, admitted).unwrap(),
        |accepted| accepted.map(|_| ()).unwrap_err(),
    );
    let refused = dial(
        address,
        guest_config(&guest, HostKeyExpectation::Pinned(host.pin())).unwrap(),
    )
    .unwrap_err();
    assert!(
        matches!(
            refused,
            TransportError::Tls(rustls::Error::InvalidCertificate(
                rustls::CertificateError::BadSignature
            ))
        ),
        "{refused:?}"
    );
    server.join().unwrap();

    // The same impostor as a guest is refused by a host that admits the copied key.
    let impostor_guest = DeviceIdentity::impostor(&guest, &attacker);
    let admitted = Arc::new(Members(vec![guest.pin()]));
    let (address, server) = serve(data_listener_config(&host, admitted).unwrap(), |accepted| {
        accepted.map(|_| ()).unwrap_err()
    });
    let guest_side = dial(
        address,
        guest_config(&impostor_guest, HostKeyExpectation::Pinned(host.pin())).unwrap(),
    )
    .and_then(|mut connection| connection.exchange_hello(&Hello::local(), deadline()));
    assert!(guest_side.is_err());
    let host_side = server.join().unwrap();
    assert!(
        matches!(
            host_side,
            TransportError::Tls(rustls::Error::InvalidCertificate(
                rustls::CertificateError::BadSignature
            ))
        ),
        "{host_side:?}"
    );
}

#[test]
fn an_unknown_device_is_refused_on_the_data_listener() {
    let host = DeviceIdentity::ephemeral();
    let member = DeviceIdentity::ephemeral();
    let stranger = DeviceIdentity::ephemeral();
    let stranger_pin = stranger.pin();
    let admitted = Arc::new(Members(vec![member.pin()]));
    let (address, server) = serve(data_listener_config(&host, admitted).unwrap(), |accepted| {
        accepted.map(|_| ()).unwrap_err()
    });
    let guest_side = dial(
        address,
        guest_config(&stranger, HostKeyExpectation::Pinned(host.pin())).unwrap(),
    )
    .and_then(|mut connection| connection.exchange_hello(&Hello::local(), deadline()));
    assert!(guest_side.is_err());
    let host_side = server.join().unwrap();
    assert!(
        matches!(
            host_side,
            TransportError::PeerKeyRefused(PinRefusal::UnknownDevice { presented })
                if presented == stranger_pin
        ),
        "{host_side:?}"
    );
}

/// The pairing values one side ends with.
struct Paired {
    exporter: PairingExporter,
    host: KeyPin,
    guest: KeyPin,
}

fn paired_guest(connection: &SecureConnection<ClientConnection>, own: KeyPin) -> Paired {
    Paired {
        exporter: PairingExporter::of_connection(connection.connection()).unwrap(),
        host: connection.peer(),
        guest: own,
    }
}

fn paired_host(connection: &SecureConnection<ServerConnection>, own: KeyPin) -> Paired {
    Paired {
        exporter: PairingExporter::of_connection(connection.connection()).unwrap(),
        host: own,
        guest: connection.peer(),
    }
}

fn code(paired: &Paired, guest_nonce: Nonce, host_nonce: Nonce) -> ComparisonCode {
    PairingTranscript {
        session_id: WireUuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
        authority_epoch: WireUuid::parse("00000000-0000-4000-8000-000000000002").unwrap(),
        mode: JoinMode::Secured,
        host: paired.host,
        guest: paired.guest,
        guest_nonce,
        host_nonce,
    }
    .comparison_code(&paired.exporter)
}

#[test]
fn a_genuine_enrollment_connection_shows_the_same_code_on_both_sides() {
    let host = DeviceIdentity::ephemeral();
    let guest = DeviceIdentity::ephemeral();
    let host_pin = host.pin();
    let (address, server) = serve(
        enrollment_listener_config(&host).unwrap(),
        move |accepted| paired_host(&accepted.unwrap(), host_pin),
    );
    // A first discovery contact: no expected pin.
    let connection = dial(
        address,
        guest_config(&guest, HostKeyExpectation::FirstSeen).unwrap(),
    )
    .unwrap();
    let guest_side = paired_guest(&connection, guest.pin());
    let host_side = server.join().unwrap();
    assert_eq!(guest_side.host, host.pin());
    assert_eq!(host_side.guest, guest.pin());

    // The guest commits before the host's nonce exists; the host checks the reveal.
    let guest_nonce = Nonce::random().unwrap();
    let commitment = NonceCommitment::of(&guest_nonce);
    let host_nonce = Nonce::random().unwrap();
    assert_eq!(commitment.verify_reveal(&guest_nonce), Ok(()));
    assert_eq!(
        code(&guest_side, guest_nonce, host_nonce),
        code(&host_side, guest_nonce, host_nonce)
    );
}

#[test]
fn an_interposed_device_yields_different_codes() {
    let host = DeviceIdentity::ephemeral();
    let guest = DeviceIdentity::ephemeral();
    let interposer = DeviceIdentity::ephemeral();
    let host_pin = host.pin();
    let interposer_pin = interposer.pin();

    let (host_address, host_server) = serve(
        enrollment_listener_config(&host).unwrap(),
        move |accepted| paired_host(&accepted.unwrap(), host_pin),
    );
    // The interposer terminates TLS toward the guest and opens its own session to the host.
    let toward_host = guest_config(&interposer, HostKeyExpectation::FirstSeen).unwrap();
    let (relay_address, relay) = serve(
        enrollment_listener_config(&interposer).unwrap(),
        move |accepted| {
            let toward_guest = accepted.unwrap();
            let upstream = dial(host_address, toward_host).unwrap();
            (toward_guest.peer(), upstream.peer())
        },
    );
    let connection = dial(
        relay_address,
        guest_config(&guest, HostKeyExpectation::FirstSeen).unwrap(),
    )
    .unwrap();
    let guest_side = paired_guest(&connection, guest.pin());
    let (relayed_guest, relayed_host) = relay.join().unwrap();
    let host_side = host_server.join().unwrap();
    assert_eq!((relayed_guest, relayed_host), (guest.pin(), host.pin()));
    // Each side sees the interposer's key, not the other side's.
    assert_eq!(guest_side.host, interposer_pin);
    assert_eq!(host_side.guest, interposer_pin);

    // Even with the nonces relayed unchanged, the codes differ.
    let guest_nonce = Nonce([1; 16]);
    let host_nonce = Nonce([2; 16]);
    assert_ne!(
        code(&guest_side, guest_nonce, host_nonce),
        code(&host_side, guest_nonce, host_nonce)
    );
}

#[test]
fn a_silent_peer_times_out_at_the_deadline() {
    let guest = DeviceIdentity::ephemeral();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let silent = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        thread::sleep(Duration::from_millis(1500));
        drop(socket);
    });
    let started = Instant::now();
    let refused = connect(
        TcpStream::connect(address).unwrap(),
        guest_config(&guest, HostKeyExpectation::FirstSeen).unwrap(),
        Instant::now() + Duration::from_millis(200),
    )
    .unwrap_err();
    assert!(matches!(refused, TransportError::TimedOut), "{refused:?}");
    assert!(started.elapsed() < Duration::from_millis(1200));
    silent.join().unwrap();
}

/// Short receive deadlines and a reader that stalls longer than any single wait, on several
/// connections at once, never lose or repeat a byte: a wait that ends without progress moves
/// nothing (a timed-out Windows socket call could, which broke the TLS stream under load).
#[test]
fn short_deadlines_and_stalls_during_large_transfers_keep_every_stream_intact() {
    let transfers: Vec<_> = (0..6_u64)
        .map(|index| thread::spawn(move || transfer(Duration::from_millis(20 + 15 * index))))
        .collect();
    for transfer in transfers {
        transfer.join().unwrap();
    }
}

/// Sends 4 MiB over one connection while the receiver polls with 1 ms deadlines and pauses for
/// `stall` every 32 reads.
fn transfer(stall: Duration) {
    const TOTAL: usize = 4 * 1024 * 1024;
    let pattern = |index: usize| (index % 251) as u8;
    let host = DeviceIdentity::ephemeral();
    let guest = DeviceIdentity::ephemeral();
    let admitted = Arc::new(Members(vec![guest.pin()]));
    let (address, server) = serve(
        data_listener_config(&host, admitted).unwrap(),
        move |accepted| {
            let mut connection = accepted.unwrap();
            let bytes: Vec<u8> = (0..TOTAL).map(pattern).collect();
            for chunk in bytes.chunks(64 * 1024) {
                connection
                    .write_all(chunk, Instant::now() + Duration::from_secs(30))
                    .unwrap();
            }
            connection
        },
    );
    let mut connection = dial(
        address,
        guest_config(&guest, HostKeyExpectation::Pinned(host.pin())).unwrap(),
    )
    .unwrap();
    let mut received = Vec::with_capacity(TOTAL);
    let mut buffer = [0; 4096];
    let mut polls = 0_u32;
    let until = Instant::now() + Duration::from_secs(60);
    while received.len() < TOTAL {
        assert!(
            Instant::now() < until,
            "transfer stalled at {}",
            received.len()
        );
        polls += 1;
        // The sender's buffers fill meanwhile, so it waits for space.
        if polls.is_multiple_of(32) {
            thread::sleep(stall);
        }
        match connection.read(&mut buffer, Instant::now() + Duration::from_millis(1)) {
            Ok(read) => received.extend_from_slice(&buffer[..read]),
            Err(TransportError::TimedOut) => {}
            Err(error) => panic!("the stream broke after {} bytes: {error:?}", received.len()),
        }
    }
    assert!(
        received
            .iter()
            .enumerate()
            .all(|(index, byte)| *byte == pattern(index))
    );
    drop(server.join().unwrap());
}
