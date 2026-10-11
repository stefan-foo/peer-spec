//! Invitation links and the host's single-use invitation secrets (SPEC-009 protocol §2.6).
//!
//! An [`Invitation`] carries the session, authority epoch, join mode, endpoint hints, the host's
//! key pin, a 256-bit single-use secret from the system random generator and an expiry (10
//! minutes after issue). Its text form is `peerspec-invitation:` followed by the unpadded
//! base64url encoding of strict control JSON; decoding accepts exactly one form and refuses
//! unknown fields, another version, oversize input and non-canonical values. The guest uses the
//! pin to verify the host during the TLS handshake before it sends the secret.
//!
//! The host keeps only an HMAC-SHA-256 tag of each secret under a per-book random key
//! ([`InvitationBook`]), compares presented secrets with `ring::hmac::verify` (constant-time),
//! binds a secret to the first valid pairing request (operation UUID and guest key pin) and
//! consumes it at Admit, Decline or expiry. An invitation never replaces Admit.
//!
//! Dependency direction: uses `identity` pins, `pairing` modes and the codec's strict JSON and
//! scalars.
use super::identity::KeyPin;
use super::pairing::JoinMode;
use super::protocol::scalar::{Sequence, Sha256Digest, WireUuid};
use super::protocol::strict_json;
use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::net::SocketAddr;
use std::time::Duration;
use zeroize::Zeroize;

/// The text before the encoded payload.
pub const INVITATION_PREFIX: &str = "peerspec-invitation:";

/// The payload version this build writes and reads.
// Provisional until P0 freezes the field tables (SPEC-009 D5): the version, the field names and
// the text form.
pub const INVITATION_VERSION: u64 = 1;

/// How long an invitation admits a first pairing request.
pub const INVITATION_LIFETIME: Duration = Duration::from_secs(10 * 60);

/// Most endpoint hints in one invitation.
pub const MAX_ENDPOINT_HINTS: usize = 8;

/// Longest invitation text accepted, before decoding.
pub const MAX_INVITATION_TEXT: usize = 2048;

/// Most unexpired invitations one book holds.
pub const MAX_OPEN_INVITATIONS: usize = 16;

/// Why an invitation text was refused or could not be issued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvitationError {
    /// Not an invitation: wrong prefix, oversize, invalid base64url or malformed JSON.
    Malformed,
    /// Another payload version.
    UnsupportedVersion,
    /// No endpoint hint, too many, or one that is not a canonical socket address with a port.
    Endpoints,
    /// The invitation's expiry has passed.
    Expired,
    /// The system random generator failed.
    Random,
    /// The book already holds [`MAX_OPEN_INVITATIONS`] unexpired invitations.
    TooMany,
}

impl fmt::Display for InvitationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Malformed => "this is not a Peer Spec invitation",
            Self::UnsupportedVersion => "the invitation was made by an incompatible version",
            Self::Endpoints => "the invitation has no usable address",
            Self::Expired => "the invitation has expired",
            Self::Random => "the system random generator failed",
            Self::TooMany => "too many open invitations",
        })
    }
}

impl std::error::Error for InvitationError {}

/// A single-use 256-bit enrollment secret. Redacted in `Debug`, wiped on drop, never logged.
#[derive(Clone, PartialEq, Eq)]
pub struct InvitationSecret([u8; 32]);

impl InvitationSecret {
    fn random() -> Result<Self, InvitationError> {
        let mut bytes = [0; 32];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| InvitationError::Random)?;
        Ok(Self(bytes))
    }
}

impl Drop for InvitationSecret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for InvitationSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("InvitationSecret(..)")
    }
}

// The 32 bytes travel in the same 64-lowercase-hex form as the codec's digests.
impl Serialize for InvitationSecret {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Sha256Digest(self.0).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for InvitationSecret {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Sha256Digest::deserialize(deserializer).map(|digest| Self(digest.0))
    }
}

/// An address where the host's enrollment listener may be reached. Choosing one never
/// authorizes anything; the host pin and Admit do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndpointHint(SocketAddr);

impl EndpointHint {
    /// A hint for `address`; refuses port 0 and unspecified addresses.
    pub fn new(address: SocketAddr) -> Result<Self, InvitationError> {
        if address.port() == 0 || address.ip().is_unspecified() {
            return Err(InvitationError::Endpoints);
        }
        Ok(Self(address))
    }

    pub fn address(&self) -> SocketAddr {
        self.0
    }

    /// Parses the canonical text form, including an IPv6 interface scope (`[fe80::1%12]:47000`).
    fn parse(text: &str) -> Result<Self, InvitationError> {
        let address: SocketAddr = text.parse().map_err(|_| InvitationError::Endpoints)?;
        if address.to_string() != text {
            return Err(InvitationError::Endpoints);
        }
        Self::new(address)
    }
}

impl Serialize for EndpointHint {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for EndpointHint {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// A direct invitation to one session.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invitation {
    pub v: u64,
    pub session: WireUuid,
    pub epoch: WireUuid,
    pub mode: JoinMode,
    /// The host's key pin; the guest refuses any other host key before sending anything.
    pub host: KeyPin,
    pub endpoints: Vec<EndpointHint>,
    pub secret: InvitationSecret,
    /// Milliseconds since the Unix epoch on the host's clock.
    pub expires: Sequence,
}

impl Invitation {
    /// The text a person copies.
    pub fn encode(&self) -> String {
        let json = serde_json::to_vec(self)
            .expect("an invitation has only string, integer and string-list fields");
        let mut text = String::from(INVITATION_PREFIX);
        base64url_encode(&json, &mut text);
        text
    }

    /// Decodes and validates an invitation text. Expiry is checked separately
    /// ([`Self::check_unexpired`]), because the host's clock decides.
    pub fn decode(text: &str) -> Result<Self, InvitationError> {
        if text.len() > MAX_INVITATION_TEXT {
            return Err(InvitationError::Malformed);
        }
        let encoded = text
            .strip_prefix(INVITATION_PREFIX)
            .ok_or(InvitationError::Malformed)?;
        let json = base64url_decode(encoded).ok_or(InvitationError::Malformed)?;
        let version: VersionProbe =
            serde_json::from_slice(&json).map_err(|_| InvitationError::Malformed)?;
        if version.v != INVITATION_VERSION {
            return Err(InvitationError::UnsupportedVersion);
        }
        let invitation: Self =
            strict_json::decode(&json).map_err(|_| InvitationError::Malformed)?;
        if invitation.endpoints.is_empty() || invitation.endpoints.len() > MAX_ENDPOINT_HINTS {
            return Err(InvitationError::Endpoints);
        }
        Ok(invitation)
    }

    /// Refuses an invitation whose expiry is at or before `now_ms` (milliseconds since the Unix
    /// epoch). The guest checks this as a courtesy; the host's book is authoritative.
    pub fn check_unexpired(&self, now_ms: u64) -> Result<(), InvitationError> {
        if now_ms >= self.expires.0 {
            Err(InvitationError::Expired)
        } else {
            Ok(())
        }
    }
}

/// Reads only the version, so another version is reported as such before its fields are
/// checked against this version's table.
#[derive(Deserialize)]
struct VersionProbe {
    v: u64,
}

/// Why the host refused a presented invitation secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvitationRefusal {
    /// No open invitation of this book has this secret.
    Unknown,
    /// The invitation expired.
    Expired,
    /// The invitation was consumed by an Admit or Decline.
    Consumed,
    /// The invitation is bound to another pairing operation or device key (`OperationConflict`).
    BoundToAnother,
}

impl fmt::Display for InvitationRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Unknown => "the invitation is not known",
            Self::Expired => "the invitation has expired",
            Self::Consumed => "the invitation was already used",
            Self::BoundToAnother => "the invitation is in use by another device",
        })
    }
}

impl std::error::Error for InvitationRefusal {}

/// A bound invitation, consumed with [`InvitationBook::consume`] at Admit or Decline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvitationTicket(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InvitationState {
    Open,
    Bound { operation: WireUuid, guest: KeyPin },
    Consumed,
}

struct IssuedInvitation {
    id: u64,
    tag: [u8; 32],
    expires_ms: u64,
    state: InvitationState,
}

/// The host's open invitations for one session. Holds secrets only as HMAC tags.
pub struct InvitationBook {
    key: hmac::Key,
    issued: Vec<IssuedInvitation>,
    next_id: u64,
}

impl fmt::Debug for InvitationBook {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InvitationBook")
            .field("issued", &self.issued.len())
            .finish_non_exhaustive()
    }
}

impl InvitationBook {
    /// An empty book with a fresh random tag key.
    pub fn new() -> Result<Self, InvitationError> {
        let key = hmac::Key::generate(hmac::HMAC_SHA256, &SystemRandom::new())
            .map_err(|_| InvitationError::Random)?;
        Ok(Self {
            key,
            issued: Vec::new(),
            next_id: 0,
        })
    }

    /// Issues an invitation that expires [`INVITATION_LIFETIME`] after `now_ms`.
    pub fn issue(
        &mut self,
        session: WireUuid,
        epoch: WireUuid,
        mode: JoinMode,
        host: KeyPin,
        endpoints: Vec<EndpointHint>,
        now_ms: u64,
    ) -> Result<Invitation, InvitationError> {
        if endpoints.is_empty() || endpoints.len() > MAX_ENDPOINT_HINTS {
            return Err(InvitationError::Endpoints);
        }
        self.issued.retain(|issued| issued.expires_ms > now_ms);
        if self.issued.len() >= MAX_OPEN_INVITATIONS {
            return Err(InvitationError::TooMany);
        }
        let secret = InvitationSecret::random()?;
        let mut tag = [0; 32];
        tag.copy_from_slice(hmac::sign(&self.key, &secret.0).as_ref());
        let expires_ms = now_ms.saturating_add(INVITATION_LIFETIME.as_millis() as u64);
        self.issued.push(IssuedInvitation {
            id: self.next_id,
            tag,
            expires_ms,
            state: InvitationState::Open,
        });
        self.next_id += 1;
        Ok(Invitation {
            v: INVITATION_VERSION,
            session,
            epoch,
            mode,
            host,
            endpoints,
            secret,
            expires: Sequence(expires_ms),
        })
    }

    /// Binds a presented secret to a pairing request. A retry of the same operation by the same
    /// key returns the same ticket; anything else after the first binding is refused.
    pub fn bind(
        &mut self,
        secret: &InvitationSecret,
        operation: WireUuid,
        guest: KeyPin,
        now_ms: u64,
    ) -> Result<InvitationTicket, InvitationRefusal> {
        let issued = self
            .issued
            .iter_mut()
            .find(|issued| hmac::verify(&self.key, &secret.0, &issued.tag).is_ok())
            .ok_or(InvitationRefusal::Unknown)?;
        match issued.state {
            InvitationState::Consumed => return Err(InvitationRefusal::Consumed),
            _ if now_ms >= issued.expires_ms => return Err(InvitationRefusal::Expired),
            InvitationState::Open => {
                issued.state = InvitationState::Bound { operation, guest };
            }
            InvitationState::Bound {
                operation: bound_operation,
                guest: bound_guest,
            } => {
                if bound_operation != operation || bound_guest != guest {
                    return Err(InvitationRefusal::BoundToAnother);
                }
            }
        }
        Ok(InvitationTicket(issued.id))
    }

    /// Consumes a bound invitation at Admit or Decline; it can never bind again.
    pub fn consume(&mut self, ticket: InvitationTicket) {
        if let Some(issued) = self.issued.iter_mut().find(|issued| issued.id == ticket.0) {
            issued.state = InvitationState::Consumed;
        }
    }
}

const BASE64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Appends the unpadded base64url form of `bytes` (RFC 4648 §5).
fn base64url_encode(bytes: &[u8], out: &mut String) {
    for chunk in bytes.chunks(3) {
        let group = chunk.iter().enumerate().fold(0u32, |group, (index, byte)| {
            group | (u32::from(*byte) << (16 - 8 * index))
        });
        for index in 0..=chunk.len() {
            out.push(char::from(
                BASE64URL[((group >> (18 - 6 * index)) & 0x3f) as usize],
            ));
        }
    }
}

/// Decodes unpadded base64url, refusing padding, other alphabets, a dangling character and
/// non-zero unused bits, so each byte string has exactly one accepted text.
fn base64url_decode(text: &str) -> Option<Vec<u8>> {
    fn value(character: u8) -> Option<u32> {
        BASE64URL
            .iter()
            .position(|known| *known == character)
            .map(|position| position as u32)
    }
    let bytes = text.as_bytes();
    if bytes.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3 + 2);
    for chunk in bytes.chunks(4) {
        let mut group = 0u32;
        for (index, character) in chunk.iter().enumerate() {
            group |= value(*character)? << (18 - 6 * index);
        }
        let produced = chunk.len() - 1;
        let unused_bits = group & ((1 << (24 - 8 * produced)) - 1);
        if unused_bits != 0 {
            return None;
        }
        out.extend((0..produced).map(|index| (group >> (16 - 8 * index)) as u8));
    }
    Some(out)
}

#[cfg(test)]
#[path = "invitation_tests.rs"]
mod tests;
