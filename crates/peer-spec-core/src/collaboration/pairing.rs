//! The Secured comparison code and its nonce commitment (SPEC-009 protocol §2.4 and §2.5, OQ-7).
//!
//! The guest commits to a fresh 16-byte nonce before it learns the host's nonce:
//! `C = SHA-256(lp("peerspec/1 pairing commit") || n_g)`. After the host's offer it reveals `n_g`
//! and the host checks it against `C` ([`NonceCommitment::verify_reveal`]). Both apps then
//! compute the comparison code only from values they hold:
//!
//! - `E = TLS-Exporter("EXPORTER-peerspec/1 pairing", "", 32)` of the enrollment connection
//!   ([`PairingExporter::of_connection`]);
//! - `T = lp("peerspec/1 pairing code") || lp(session_id) || lp(authority_epoch) || lp(mode) ||
//!   lp(host key_pin) || lp(guest key_pin) || lp(n_g) || lp(n_h)`, with canonical lowercase UUID
//!   text, raw 32-byte pins and the mode's wire name ([`PairingTranscript`]);
//! - `M = HMAC-SHA-256(E, T)`, and the code is the first 8 bytes of `M` as a big-endian integer
//!   modulo 1,000,000, shown as `123 456` ([`ComparisonCode`]).
//!
//! `lp(x)` is a 4-byte big-endian length followed by `x`. An interposed device that terminates
//! TLS toward each side holds two different exporters and keys, so the two codes differ with
//! probability 1 - 10^-6; the commitment stops it from searching for a matching handshake. Only
//! `ring`'s SHA-256, HMAC and system random generator are used; no primitive is written here.
//!
//! The code is a comparison for people, never a credential: it is not transmitted, typed, stored
//! or logged, and no message accepts it. Its `Debug` form is redacted.
//!
//! Dependency direction: uses `identity` pins and the codec's scalars; reads the exporter of a
//! rustls connection.
use super::identity::KeyPin;
use super::protocol::scalar::{Sha256Digest, WireUuid};
use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use rustls::ConnectionCommon;
use std::fmt;
use std::ops::Deref;
use zeroize::Zeroize;

/// Bytes of each pairing nonce.
pub const NONCE_BYTES: usize = 16;

const EXPORTER_LABEL: &[u8] = b"EXPORTER-peerspec/1 pairing";
const COMMIT_LABEL: &[u8] = b"peerspec/1 pairing commit";
const CODE_LABEL: &[u8] = b"peerspec/1 pairing code";

/// The modulus of the six-digit code.
const CODE_MODULUS: u64 = 1_000_000;

/// Why a pairing step failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingError {
    /// The system random generator failed.
    Random,
    /// The revealed guest nonce does not match its commitment; the connection ends.
    RevealMismatch,
    /// The TLS connection could not export keying material (handshake not complete).
    Exporter,
}

impl fmt::Display for PairingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Random => "the system random generator failed",
            Self::RevealMismatch => "the revealed pairing nonce does not match its commitment",
            Self::Exporter => "the pairing value could not be derived from the connection",
        })
    }
}

impl std::error::Error for PairingError {}

/// How a session admits first-time devices (protocol §2.4, D6c). Default Secured (OQ-8).
// Provisional until P0 freezes the field tables (SPEC-009 D5): the wire names below.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum JoinMode {
    /// A first-time pairing shows the comparison code on both screens before Admit.
    #[default]
    Secured,
    /// No code; the host sees the name and device and admits explicitly (trust on first use).
    Open,
}

impl JoinMode {
    /// The exact wire name, also hashed into the transcript.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Secured => "secured",
            Self::Open => "open",
        }
    }

    /// The mode with this exact wire name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "secured" => Some(Self::Secured),
            "open" => Some(Self::Open),
            _ => None,
        }
    }
}

impl serde::Serialize for JoinMode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for JoinMode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::from_name(&name).ok_or_else(|| serde::de::Error::custom("unknown JoinMode"))
    }
}

/// A fresh pairing nonce (`n_g` or `n_h`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Nonce(pub [u8; NONCE_BYTES]);

impl Nonce {
    /// A nonce from the system random generator.
    pub fn random() -> Result<Self, PairingError> {
        let mut bytes = [0; NONCE_BYTES];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| PairingError::Random)?;
        Ok(Self(bytes))
    }
}

impl fmt::Debug for Nonce {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Nonce(..)")
    }
}

// The nonce travels as 32 lowercase hex digits (`PairOffer`, `PairReveal`).
// Provisional until P0 freezes the field tables (SPEC-009 D5).
impl serde::Serialize for Nonce {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut text = String::with_capacity(2 * NONCE_BYTES);
        for byte in self.0 {
            text.push(char::from(HEX[usize::from(byte >> 4)]));
            text.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
        serializer.serialize_str(&text)
    }
}

impl<'de> serde::Deserialize<'de> for Nonce {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        parse_nonce(&text).ok_or_else(|| serde::de::Error::custom("not a pairing nonce"))
    }
}

const HEX: &[u8; 16] = b"0123456789abcdef";

/// Parses exactly `2 * NONCE_BYTES` lowercase hex digits.
fn parse_nonce(text: &str) -> Option<Nonce> {
    fn nibble(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            _ => None,
        }
    }
    let bytes = text.as_bytes();
    if bytes.len() != 2 * NONCE_BYTES {
        return None;
    }
    let mut nonce = [0; NONCE_BYTES];
    for (target, [high, low]) in nonce.iter_mut().zip(bytes.as_chunks::<2>().0) {
        *target = (nibble(*high)? << 4) | nibble(*low)?;
    }
    Some(Nonce(nonce))
}

/// The guest's commitment to its nonce, sent in `PairRequest` before the host's nonce exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NonceCommitment(pub [u8; 32]);

impl NonceCommitment {
    /// `SHA-256(lp("peerspec/1 pairing commit") || nonce)`.
    pub fn of(nonce: &Nonce) -> Self {
        let mut context = ring::digest::Context::new(&ring::digest::SHA256);
        update_length_prefixed(&mut context, COMMIT_LABEL);
        context.update(&nonce.0);
        let mut bytes = [0; 32];
        bytes.copy_from_slice(context.finish().as_ref());
        Self(bytes)
    }

    /// Checks the guest's revealed nonce. Both values are public by the time they are compared
    /// (the commitment was sent, the nonce is being revealed), so the comparison need not be
    /// constant-time.
    pub fn verify_reveal(&self, revealed: &Nonce) -> Result<(), PairingError> {
        if Self::of(revealed) == *self {
            Ok(())
        } else {
            Err(PairingError::RevealMismatch)
        }
    }
}

// The commitment travels in the codec's lowercase-hex SHA-256 form.
impl serde::Serialize for NonceCommitment {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serde::Serialize::serialize(&Sha256Digest(self.0), serializer)
    }
}

impl<'de> serde::Deserialize<'de> for NonceCommitment {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        <Sha256Digest as serde::Deserialize>::deserialize(deserializer).map(|digest| Self(digest.0))
    }
}

/// The TLS exporter value `E` of one enrollment connection. Secret for the life of the pairing
/// connection: redacted in `Debug` and wiped on drop.
pub struct PairingExporter([u8; 32]);

impl PairingExporter {
    /// Exports `E` from a connection whose handshake has completed.
    pub fn of_connection<C, D>(connection: &C) -> Result<Self, PairingError>
    where
        C: Deref<Target = ConnectionCommon<D>>,
    {
        connection
            .export_keying_material([0; 32], EXPORTER_LABEL, Some(b""))
            .map(Self)
            .map_err(|_| PairingError::Exporter)
    }
}

impl Drop for PairingExporter {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for PairingExporter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PairingExporter(..)")
    }
}

/// The values one side hashes into the comparison code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairingTranscript {
    pub session_id: WireUuid,
    pub authority_epoch: WireUuid,
    /// The mode as received from the host.
    pub mode: JoinMode,
    /// The host key pin this side saw (its own, on the host).
    pub host: KeyPin,
    /// The guest key pin this side saw (its own, on the guest).
    pub guest: KeyPin,
    pub guest_nonce: Nonce,
    pub host_nonce: Nonce,
}

impl PairingTranscript {
    /// The comparison code of this transcript under `exporter`.
    pub fn comparison_code(&self, exporter: &PairingExporter) -> ComparisonCode {
        let key = hmac::Key::new(hmac::HMAC_SHA256, &exporter.0);
        let mut context = hmac::Context::with_key(&key);
        let mut part = |bytes: &[u8]| {
            // Every part is far below 4 GiB; the cast cannot truncate.
            context.update(&(bytes.len() as u32).to_be_bytes());
            context.update(bytes);
        };
        part(CODE_LABEL);
        part(self.session_id.to_string().as_bytes());
        part(self.authority_epoch.to_string().as_bytes());
        part(self.mode.as_str().as_bytes());
        part(self.host.as_bytes());
        part(self.guest.as_bytes());
        part(&self.guest_nonce.0);
        part(&self.host_nonce.0);
        let tag = context.sign();
        let mut first = [0; 8];
        first.copy_from_slice(&tag.as_ref()[..8]);
        // Below 1,000,000, so it fits in u32.
        ComparisonCode((u64::from_be_bytes(first) % CODE_MODULUS) as u32)
    }
}

/// A six-digit comparison code. Shown to people as `123 456`; never sent, stored or logged.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ComparisonCode(u32);

impl fmt::Display for ComparisonCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:03} {:03}", self.0 / 1000, self.0 % 1000)
    }
}

impl fmt::Debug for ComparisonCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ComparisonCode(..)")
    }
}

fn update_length_prefixed(context: &mut ring::digest::Context, bytes: &[u8]) {
    // Every part is far below 4 GiB; the cast cannot truncate.
    context.update(&(bytes.len() as u32).to_be_bytes());
    context.update(bytes);
}

#[cfg(test)]
#[path = "pairing_tests.rs"]
mod tests;
