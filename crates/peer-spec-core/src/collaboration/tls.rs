//! TLS 1.3 configurations with pinned device keys (SPEC-009 protocol §2.2, ADR-002).
//!
//! Every configuration is TLS 1.3 only with the `ring` provider, ALPN `peerspec/1`, no early
//! data, no session resumption (every connection runs a full handshake, so every connection
//! proves possession of the device key again) and no SNI. Both ends present their self-signed
//! device certificate. The verifiers here replace certificate-authority path building only: each
//! one parses the peer certificate, refuses certificate chains, and checks the handshake
//! signature with rustls' own [`rustls::crypto::verify_tls13_signature`] and the provider's
//! algorithms, restricted to ECDSA P-256 with SHA-256 (OQ-5). Certificate names and validity
//! dates are not used. On top of that each listener applies its pin rule:
//!
//! - guest ([`guest_config`]): the host's pin must equal the expected pin of an invitation or a
//!   known host, or, on a first discovery contact only, is accepted as first seen
//!   ([`HostKeyExpectation`]);
//! - data listener ([`data_listener_config`]): the guest's pin must be a current member's
//!   recorded key ([`AdmittedKeys`]);
//! - enrollment listener ([`enrollment_listener_config`]): any well-formed client certificate,
//!   so the host learns a proven key; this listener carries pairing messages only.
//!
//! A refusal is a [`PinRefusal`] inside the handshake error, so callers can tell a changed host
//! key from other TLS failures ([`PinRefusal::from_tls_error`]).
//!
//! Dependency direction: uses `identity` for the device key and pins; used by `transport`.
use super::identity::{DeviceIdentity, KeyPin};
use rustls::client::Resumption;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::server::NoServerSessionStorage;
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::sign::SingleCertAndKey;
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, DistinguishedName, Error, OtherError,
    PeerMisbehaved, ServerConfig, SignatureScheme,
};
use std::fmt;
use std::sync::Arc;

/// The application protocol of every Peer Spec connection.
pub const ALPN: &[u8] = b"peerspec/1";

/// The only handshake signature scheme: device keys are ECDSA P-256 (OQ-5).
const SIGNATURE_SCHEME: SignatureScheme = SignatureScheme::ECDSA_NISTP256_SHA256;

/// The name the guest presents to rustls. It is never sent (SNI is off) and never checked: the
/// host is identified by its key pin only.
const SERVER_NAME: &str = "peerspec.invalid";

/// The host key a guest accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKeyExpectation {
    /// Exactly this pin, from an invitation or a known host. Any other key aborts the handshake
    /// before the guest sends anything ([`PinRefusal::HostKeyChanged`]).
    Pinned(KeyPin),
    /// A first discovery contact with no expected pin: any proven key is accepted and the pairing
    /// mode decides what follows (protocol §2.4). Never used for a data connection.
    FirstSeen,
}

/// The current members' recorded keys, consulted by the data listener during each handshake.
/// The implementation reads host records; a key not listed is refused. Membership is checked
/// again for each command and object request, so this is only the first gate.
pub trait AdmittedKeys: fmt::Debug + Send + Sync {
    /// Whether `pin` is the recorded key of a current member of a session this host serves.
    fn admits(&self, pin: &KeyPin) -> bool;
}

/// Why a verifier refused the peer's certificate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinRefusal {
    /// The host presented another key than the expected pin.
    HostKeyChanged { expected: KeyPin, presented: KeyPin },
    /// The guest's key is not a current member's key on the data listener.
    UnknownDevice { presented: KeyPin },
    /// The peer sent a certificate chain instead of one self-signed certificate.
    CertificateChain,
}

impl PinRefusal {
    /// The refusal inside a handshake error, if a verifier of this module raised it.
    pub fn from_tls_error(error: &Error) -> Option<Self> {
        match error {
            Error::InvalidCertificate(CertificateError::Other(OtherError(inner))) => {
                inner.downcast_ref::<Self>().copied()
            }
            _ => None,
        }
    }

    fn into_error(self) -> Error {
        Error::InvalidCertificate(CertificateError::Other(OtherError(Arc::new(self))))
    }
}

impl fmt::Display for PinRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HostKeyChanged {
                expected,
                presented,
            } => write!(
                formatter,
                "the host presented key {} instead of the expected key {}",
                presented.fingerprint(),
                expected.fingerprint()
            ),
            Self::UnknownDevice { presented } => write!(
                formatter,
                "device key {} is not a member's key",
                presented.fingerprint()
            ),
            Self::CertificateChain => formatter.write_str("the peer sent a certificate chain"),
        }
    }
}

impl std::error::Error for PinRefusal {}

/// The guest's configuration for a connection to a host.
pub fn guest_config(
    identity: &DeviceIdentity,
    host: HostKeyExpectation,
) -> Result<Arc<ClientConfig>, Error> {
    let provider = provider();
    let verifier = Arc::new(HostVerifier {
        expectation: host,
        algorithms: provider.signature_verification_algorithms,
    });
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_cert_resolver(Arc::new(SingleCertAndKey::from(identity.certified_key())));
    config.alpn_protocols = vec![ALPN.to_vec()];
    config.resumption = Resumption::disabled();
    config.enable_sni = false;
    config.enable_early_data = false;
    Ok(Arc::new(config))
}

/// The host's data-listener configuration: only current members' keys complete a handshake.
pub fn data_listener_config(
    identity: &DeviceIdentity,
    admitted: Arc<dyn AdmittedKeys>,
) -> Result<Arc<ServerConfig>, Error> {
    let provider = provider();
    let verifier = Arc::new(GuestVerifier {
        rule: GuestRule::Member(admitted),
        algorithms: provider.signature_verification_algorithms,
    });
    server_config(identity, provider, verifier)
}

/// The host's enrollment-listener configuration: any well-formed device certificate whose key
/// the guest proves, for pairing messages only.
pub fn enrollment_listener_config(identity: &DeviceIdentity) -> Result<Arc<ServerConfig>, Error> {
    let provider = provider();
    let verifier = Arc::new(GuestVerifier {
        rule: GuestRule::AnyProvenKey,
        algorithms: provider.signature_verification_algorithms,
    });
    server_config(identity, provider, verifier)
}

/// The name a guest connection is opened with.
pub(crate) fn server_name() -> ServerName<'static> {
    ServerName::try_from(SERVER_NAME).expect("the fixed server name is a valid DNS name")
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn server_config(
    identity: &DeviceIdentity,
    provider: Arc<CryptoProvider>,
    verifier: Arc<dyn ClientCertVerifier>,
) -> Result<Arc<ServerConfig>, Error> {
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(verifier)
        .with_cert_resolver(Arc::new(SingleCertAndKey::from(identity.certified_key())));
    config.alpn_protocols = vec![ALPN.to_vec()];
    config.max_early_data_size = 0;
    config.send_tls13_tickets = 0;
    config.session_storage = Arc::new(NoServerSessionStorage {});
    Ok(Arc::new(config))
}

/// The pin of a peer's single certificate; refuses a chain and an unparsable certificate.
fn presented_pin(
    end_entity: &CertificateDer<'_>,
    intermediates: &[CertificateDer<'_>],
) -> Result<KeyPin, Error> {
    if !intermediates.is_empty() {
        return Err(PinRefusal::CertificateChain.into_error());
    }
    KeyPin::of_certificate(end_entity)
}

/// Checks the TLS 1.3 handshake signature over `message` with the key in `certificate`: the
/// peer's proof of possession. Only [`SIGNATURE_SCHEME`] is accepted.
fn verify_signature(
    message: &[u8],
    certificate: &CertificateDer<'_>,
    signature: &DigitallySignedStruct,
    algorithms: &WebPkiSupportedAlgorithms,
) -> Result<HandshakeSignatureValid, Error> {
    if signature.scheme != SIGNATURE_SCHEME {
        return Err(PeerMisbehaved::SignedHandshakeWithUnadvertisedSigScheme.into());
    }
    rustls::crypto::verify_tls13_signature(message, certificate, signature, algorithms)
}

fn tls12_refused() -> Error {
    Error::General("TLS 1.2 is not supported".into())
}

/// The guest's view of the host certificate.
#[derive(Debug)]
struct HostVerifier {
    expectation: HostKeyExpectation,
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for HostVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let presented = presented_pin(end_entity, intermediates)?;
        match self.expectation {
            HostKeyExpectation::Pinned(expected) if expected != presented => {
                Err(PinRefusal::HostKeyChanged {
                    expected,
                    presented,
                }
                .into_error())
            }
            HostKeyExpectation::Pinned(_) | HostKeyExpectation::FirstSeen => {
                Ok(ServerCertVerified::assertion())
            }
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _certificate: &CertificateDer<'_>,
        _signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(tls12_refused())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_signature(message, certificate, signature, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SIGNATURE_SCHEME]
    }
}

/// Which guest keys a host listener accepts.
#[derive(Debug)]
enum GuestRule {
    /// Data listener: current members only.
    Member(Arc<dyn AdmittedKeys>),
    /// Enrollment listener: any proven key.
    AnyProvenKey,
}

/// The host's view of the guest certificate.
#[derive(Debug)]
struct GuestVerifier {
    rule: GuestRule,
    algorithms: WebPkiSupportedAlgorithms,
}

impl ClientCertVerifier for GuestVerifier {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        let presented = presented_pin(end_entity, intermediates)?;
        match &self.rule {
            GuestRule::Member(admitted) if !admitted.admits(&presented) => {
                Err(PinRefusal::UnknownDevice { presented }.into_error())
            }
            GuestRule::Member(_) | GuestRule::AnyProvenKey => Ok(ClientCertVerified::assertion()),
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _certificate: &CertificateDer<'_>,
        _signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(tls12_refused())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_signature(message, certificate, signature, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SIGNATURE_SCHEME]
    }
}
