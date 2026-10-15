//! The presence interfaces show (SPEC-018 design §7, ADR-001): who is present in a shared
//! specification, with their open file and code context, read from memory only.
//!
//! Presence is transient: it is never read from or written to the store. The host's session
//! ([`super::host::HostSession`]) and the guest's replica link ([`super::replica`]) each keep it
//! with a presence version and announce every change as
//! [`crate::ChangeKind::PresenceChanged`]; [`Workbench::presence_status`] copies it. This device's
//! own key pin, the identity people are matched (and coloured) by on every device, is
//! [`Workbench::own_key_pin`].
//!
//! Dependency direction: uses `hosting` and `replica` for the in-memory state and `identity` for
//! the key; nothing in `collaboration` depends on it.
use super::identity::{DeviceIdentity, IdentityError, KeyPin};
use super::share::{PresenceActivity, PresenceTyping, RepositoryState};
use crate::{Workbench, WorkbenchError};

/// Everyone present in a shared specification as this device hosts or joined it now.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PresenceStatus {
    /// The hosted session's or the replica link's presence version: the
    /// [`crate::ChangeKind::PresenceChanged`] notices of this state carry at most this value. It
    /// starts again with a new session or link.
    pub version: u64,
    /// The host first, then the members as the host orders them; this device's person included.
    pub people: Vec<PresencePerson>,
}

/// One present person.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PresencePerson {
    /// The device key pin, lowercase hex: the identity interfaces match people on (and derive a
    /// person's colour from).
    #[cfg_attr(feature = "specta", specta(type = String))]
    pub pin: KeyPin,
    pub is_self: bool,
    pub is_host: bool,
    /// The specification-relative path of the file they have open.
    pub open_file: Option<String>,
    /// Their code context (D16); `None` without one.
    pub repository: Option<PresenceRepository>,
    /// Their agent's turn in a shared discussion (SPEC-018 REQ-117); `None` without one, and
    /// always `None` from a peer without the `presence-activity` capability.
    pub activity: Option<PersonActivity>,
    /// The shared discussion they are typing in (REQ-119.3).
    pub typing: Option<PersonTyping>,
}

/// A present person's agent turn as interfaces read it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PersonActivity {
    /// The shared discussion's identity in wire form (lowercase); compare it with a local
    /// discussion identity without regard to letter case.
    pub discussion: String,
    /// How long the turn has run at this read; interfaces count on locally from here
    /// (REQ-117.5).
    pub elapsed_ms: u64,
    /// The agent waits for its owner's answer (Q4).
    pub waiting_for_owner: bool,
}

impl From<PresenceActivity> for PersonActivity {
    fn from(activity: PresenceActivity) -> Self {
        Self {
            discussion: activity.discussion.to_string(),
            elapsed_ms: activity.elapsed_ms,
            waiting_for_owner: activity.waiting_for_owner,
        }
    }
}

/// The shared discussion a present person is typing in.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PersonTyping {
    /// The discussion's identity in wire form, as in [`PersonActivity::discussion`].
    pub discussion: String,
}

impl From<PresenceTyping> for PersonTyping {
    fn from(typing: PresenceTyping) -> Self {
        Self {
            discussion: typing.discussion.to_string(),
        }
    }
}

/// A present person's code context (D16) as interfaces read it: the wire's [`RepositoryState`]
/// without its wire encoding. `code_context` owns how it compares with the host's.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PresenceRepository {
    /// The checked-out branch; `None` when HEAD is detached. Informational only.
    pub branch: Option<String>,
    /// The full lowercase-hex HEAD commit; `None` before the first commit.
    pub head: Option<String>,
    /// Uncommitted changes (untracked files included) outside the specification roots.
    pub outside_spec_changes: bool,
}

impl From<RepositoryState> for PresenceRepository {
    fn from(state: RepositoryState) -> Self {
        Self {
            branch: state.branch,
            head: state.head,
            outside_spec_changes: state.outside_spec_changes,
        }
    }
}

impl Workbench {
    /// The presence of `specification_id` from memory: its hosted session's while this device
    /// shares it, else its replica link's while that link is connected; `None` otherwise (never
    /// shared or joined, paused, stopped, left or not connected). Reads nothing from the store,
    /// so it may run on any lane.
    pub fn presence_status(&self, specification_id: &str) -> Option<PresenceStatus> {
        self.host_presence(specification_id)
            .or_else(|| self.core.replicas().presence_status(specification_id))
    }

    /// This device's key pin (lowercase hex) once a collaboration key exists (the first Share or
    /// Join creates it); `None` before. Never creates the key. The device's own person is stored
    /// without a pin, so interfaces read it here to colour their own person like peers do.
    pub fn own_key_pin(&self) -> Result<Option<String>, WorkbenchError> {
        DeviceIdentity::load(self.data_directory())
            .map(|identity| identity.map(|identity| identity.pin().to_string()))
            .map_err(IdentityError::unavailable)
    }
}
