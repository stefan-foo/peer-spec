//! Known people, known hosts and the admission route of a pairing request (SPEC-009 protocol
//! §2.4 and §2.7, D9, OQ-9).
//!
//! The host's [`KnownPeople`] remembers each admitted device key with the label it presented, its
//! first and last admission and its last role. Under D9 the store is authority-bearing: a
//! pairing request whose proven key matches an entry is admitted with the last role, with no code
//! and no host Admit ([`AdmissionRoute::KnownPerson`]); the host gets a Joined notice and can
//! remove or forget the person. A presented name equal to a known label (after case folding and
//! Unicode normalization) on a different key is refused with a warning
//! ([`AdmissionRefusal::NameConflict`]); a key is never replaced silently. Only the host's own
//! Admit or Forget changes the store, and a revoked member's entry is removed with the revocation.
//!
//! The guest's [`KnownHosts`] remembers each host key it saw admit it. A remembered key for the
//! session being joined becomes the pin the TLS handshake requires
//! ([`KnownHosts::expectation`]), so a changed host key is refused before the guest sends
//! anything; continuing needs Forget and a new pairing.
//!
//! Both stores are local, non-secret trust records bounded to [`MAX_KNOWN_ENTRIES`] entries and
//! have bounded in-memory projections and a schema-17 transaction adapter in `persistence`: a
//! `known_people` table keyed by `key_pin` (lowercase hex) with `label`, `first_admitted_ms`,
//! `last_admitted_ms` and `last_role`, and a `known_hosts` table keyed by `key_pin` with `label`
//! and `last_session_id`, both written in the same transaction as the admission or Forget that
//! changes them. A loaded `known_people` snapshot must pass the authority restore fence before
//! it admits anyone (protocol §2.7); the P0 in-memory session is not a resumable authority.
//!
//! Dependency direction: uses `identity` pins, `pairing` modes and `tls` expectations.
use super::identity::KeyPin;
use super::pairing::JoinMode;
use super::protocol::scalar::WireUuid;
use super::tls::{HostKeyExpectation, PinRefusal};
use crate::catalog::folded;
use std::collections::HashMap;
use std::fmt;

/// Most entries in each store.
pub const MAX_KNOWN_ENTRIES: usize = 1000;

/// Longest label, in UTF-8 bytes.
pub const MAX_LABEL_BYTES: usize = 128;

/// Host trust persistence in the caller's Admit/Forget/revocation transaction. Loading a
/// snapshot supplies no authority-continuity proof; admission also needs the external fence.
pub trait KnownPeopleStore {
    fn people(&self) -> Result<KnownPeople, TrustStoreError>;
    fn remember_person(
        &self,
        pin: KeyPin,
        label: &str,
        role: MemberRole,
        now_ms: u64,
    ) -> Result<(), TrustStoreError>;
    fn forget_person(&self, pin: &KeyPin) -> Result<bool, TrustStoreError>;
}

/// Guest trust persistence in the caller's admission/Forget transaction.
pub trait KnownHostsStore {
    fn hosts(&self) -> Result<KnownHosts, TrustStoreError>;
    fn remember_host(
        &self,
        pin: KeyPin,
        label: &str,
        session: WireUuid,
    ) -> Result<(), TrustStoreError>;
    fn forget_host(&self, pin: &KeyPin) -> Result<bool, TrustStoreError>;
}

/// A guest's role in one shared specification (revision 2026-10-10, D11). The host is the
/// owner, not a member role. Ordered by capability: each role includes the ones before it.
// Provisional until P0 freezes the field tables (SPEC-009 D5): the wire names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MemberRole {
    /// Reads the specification and its discussions.
    Viewer,
    /// Also posts in discussions and publishes their own agents' answers.
    Commenter,
    /// Also has their own agents change the documents (D12).
    Editor,
}

impl MemberRole {
    /// The exact wire name (`AdmissionResult`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Commenter => "commenter",
            Self::Editor => "editor",
        }
    }

    /// The role with this exact wire name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "viewer" => Some(Self::Viewer),
            "commenter" => Some(Self::Commenter),
            "editor" => Some(Self::Editor),
            _ => None,
        }
    }
}

impl serde::Serialize for MemberRole {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for MemberRole {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::from_name(&name).ok_or_else(|| serde::de::Error::custom("unknown MemberRole"))
    }
}

/// Why a trust store refused a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustStoreError {
    /// The store holds [`MAX_KNOWN_ENTRIES`] other entries; the person forgets one first.
    Full,
    /// The label is empty or longer than [`MAX_LABEL_BYTES`].
    Label,
    /// SQLite could not read or write the trust transaction. No change is acknowledged.
    Storage,
    /// A stored pin, session, role or time is invalid; no default authority is supplied.
    InvalidStoredState,
    /// Admission time cannot be represented or predates the last admission.
    InvalidAdmissionTime,
}

impl fmt::Display for TrustStoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Full => "too many remembered devices; forget one first",
            Self::Label => "the name is empty or too long",
            Self::Storage => "the trust transaction could not be read or written",
            Self::InvalidStoredState => "the remembered devices are invalid",
            Self::InvalidAdmissionTime => "the admission time is invalid",
        })
    }
}

impl std::error::Error for TrustStoreError {}

impl From<rusqlite::Error> for TrustStoreError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}

pub(super) fn check_label(label: &str) -> Result<(), TrustStoreError> {
    if label.trim().is_empty() || label.len() > MAX_LABEL_BYTES {
        Err(TrustStoreError::Label)
    } else {
        Ok(())
    }
}

/// A device the host admitted before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownPerson {
    pub pin: KeyPin,
    /// The label the device presented at its last admission. A label, never proof of identity.
    pub label: String,
    /// Milliseconds since the Unix epoch.
    pub first_admitted_ms: u64,
    pub last_admitted_ms: u64,
    pub last_role: MemberRole,
}

/// How the host proceeds with a pairing request whose key is proven.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdmissionRoute {
    /// The key is a known person's: admitted with the remembered role, no code and no Admit
    /// (D9). The host shows a Joined notice with the remembered label, device and role.
    KnownPerson { label: String, role: MemberRole },
    /// A first-time device in a Secured session: both apps show the comparison code, then the
    /// host may Admit.
    CompareCodeThenAdmit,
    /// A first-time device in an Open session: the host may Admit at once.
    Admit,
}

/// Why the host refuses a pairing request outright.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdmissionRefusal {
    /// The presented name matches a known person's label but the key differs: "not the device
    /// you know as {label}" (D9). Nothing is remembered.
    NameConflict {
        known_label: String,
        known_pin: KeyPin,
    },
}

impl fmt::Display for AdmissionRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NameConflict { known_label, .. } => {
                write!(formatter, "not the device you know as {known_label}")
            }
        }
    }
}

impl std::error::Error for AdmissionRefusal {}

/// The host's remembered devices.
#[derive(Debug, Default)]
pub struct KnownPeople {
    people: HashMap<KeyPin, KnownPerson>,
}

impl KnownPeople {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, pin: &KeyPin) -> Option<&KnownPerson> {
        self.people.get(pin)
    }

    /// Decides how a pairing request with the proven key `guest` and the presented name
    /// proceeds in a session of `mode`.
    pub fn route(
        &self,
        guest: &KeyPin,
        presented_name: &str,
        mode: JoinMode,
    ) -> Result<AdmissionRoute, AdmissionRefusal> {
        if let Some(person) = self.people.get(guest) {
            return Ok(AdmissionRoute::KnownPerson {
                label: person.label.clone(),
                role: person.last_role,
            });
        }
        let presented = folded(presented_name);
        if let Some(person) = self
            .people
            .values()
            .find(|person| folded(&person.label) == presented)
        {
            return Err(AdmissionRefusal::NameConflict {
                known_label: person.label.clone(),
                known_pin: person.pin,
            });
        }
        Ok(match mode {
            JoinMode::Secured => AdmissionRoute::CompareCodeThenAdmit,
            JoinMode::Open => AdmissionRoute::Admit,
        })
    }

    /// Records an admission by the host (Admit, or a known person's direct admission): a new
    /// entry, or the same key's label, role and last admission updated.
    pub fn remember(
        &mut self,
        pin: KeyPin,
        label: &str,
        role: MemberRole,
        now_ms: u64,
    ) -> Result<(), TrustStoreError> {
        check_label(label)?;
        if let Some(person) = self.people.get_mut(&pin) {
            person.label = label.to_owned();
            person.last_role = role;
            person.last_admitted_ms = now_ms;
            return Ok(());
        }
        if self.people.len() >= MAX_KNOWN_ENTRIES {
            return Err(TrustStoreError::Full);
        }
        self.people.insert(
            pin,
            KnownPerson {
                pin,
                label: label.to_owned(),
                first_admitted_ms: now_ms,
                last_admitted_ms: now_ms,
                last_role: role,
            },
        );
        Ok(())
    }

    /// Forgets a device (Forget, or the revocation of its membership). Returns whether it was
    /// known.
    pub fn forget(&mut self, pin: &KeyPin) -> bool {
        self.people.remove(pin).is_some()
    }
}

/// A host key the guest saw admit it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownHost {
    pub pin: KeyPin,
    pub label: String,
    pub last_session: WireUuid,
}

/// The guest's remembered hosts.
#[derive(Debug, Default)]
pub struct KnownHosts {
    hosts: HashMap<KeyPin, KnownHost>,
}

impl KnownHosts {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records the host key after `Admitted` for `session`.
    pub fn remember(
        &mut self,
        pin: KeyPin,
        label: &str,
        session: WireUuid,
    ) -> Result<(), TrustStoreError> {
        check_label(label)?;
        if !self.hosts.contains_key(&pin) && self.hosts.len() >= MAX_KNOWN_ENTRIES {
            return Err(TrustStoreError::Full);
        }
        self.hosts.insert(
            pin,
            KnownHost {
                pin,
                label: label.to_owned(),
                last_session: session,
            },
        );
        Ok(())
    }

    /// Forgets a host key. Returns whether it was known.
    pub fn forget(&mut self, pin: &KeyPin) -> bool {
        self.hosts.remove(pin).is_some()
    }

    /// The host key the handshake must present when joining `session`, from a remembered host
    /// of that session and the invitation's pin when joining by invitation. A remembered key
    /// that differs from the invitation's is refused before connecting.
    pub fn expectation(
        &self,
        session: WireUuid,
        invitation_pin: Option<KeyPin>,
    ) -> Result<HostKeyExpectation, PinRefusal> {
        let remembered = self
            .hosts
            .values()
            .find(|host| host.last_session == session)
            .map(|host| host.pin);
        match (remembered, invitation_pin) {
            (Some(expected), Some(presented)) if expected != presented => {
                Err(PinRefusal::HostKeyChanged {
                    expected,
                    presented,
                })
            }
            (_, Some(pin)) | (Some(pin), None) => Ok(HostKeyExpectation::Pinned(pin)),
            (None, None) => Ok(HostKeyExpectation::FirstSeen),
        }
    }
}

#[cfg(test)]
#[path = "trust_tests.rs"]
mod tests;
