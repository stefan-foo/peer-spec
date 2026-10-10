//! Presence messages (SPEC-009 revision 2026-10-10, architecture §6; D14): which file each
//! person has open. Presence is transient, latest-value only and never stored or logged.
//!
//! A guest sends [`PresenceUpdate`] on its presence connection; the host drops updates that
//! arrive less than 200 ms after the member's previous accepted one and sends every attached
//! member the whole [`PresenceState`] on attach and on change, at most five times per second.
//!
//! Dependency direction: uses `frame` and the shared [`PresenceEntry`] contract.
use super::frame::FrameKind;
use super::{ControlMessage, DecodeError};
use crate::collaboration::share::PresenceEntry;
use serde::{Deserialize, Serialize};

/// Longest open-file path in UTF-8 bytes. A longer path is reported as no open file, so a full
/// [`PresenceState`] always fits the protocol's 4 KiB presence frame.
// Provisional until P0 freezes the field tables (SPEC-009 D5).
pub const MAX_PRESENCE_FILE_BYTES: usize = 384;

/// Most entries in one [`PresenceState`]: the host and every member with a connected group
/// (at most five groups fit the host's data connection bound), with room to spare.
// Provisional until P0 freezes the field tables (SPEC-009 D5).
pub const MAX_PRESENCE_ENTRIES: usize = 8;

/// The sender's open file, or `None` when no file is open.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresenceUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

impl ControlMessage for PresenceUpdate {
    const KIND: FrameKind = FrameKind::PresenceUpdate;

    fn check(&self) -> Result<(), DecodeError> {
        check_file(self.file.as_deref())
    }
}

/// Everyone's presence, host first (its `member` is `None`), then members by ID.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresenceState {
    pub entries: Vec<PresenceEntry>,
}

impl ControlMessage for PresenceState {
    const KIND: FrameKind = FrameKind::PresenceState;

    fn check(&self) -> Result<(), DecodeError> {
        if self.entries.len() > MAX_PRESENCE_ENTRIES {
            return Err(DecodeError::TooManyItems {
                limit: MAX_PRESENCE_ENTRIES,
            });
        }
        self.entries
            .iter()
            .try_for_each(|entry| check_file(entry.file.as_deref()))
    }
}

/// The file a presence message may carry: `file` itself when it fits, otherwise `None`.
pub fn presence_file(file: Option<String>) -> Option<String> {
    file.filter(|file| file.len() <= MAX_PRESENCE_FILE_BYTES)
}

fn check_file(file: Option<&str>) -> Result<(), DecodeError> {
    if file.is_some_and(|file| file.len() > MAX_PRESENCE_FILE_BYTES) {
        Err(DecodeError::Schema)
    } else {
        Ok(())
    }
}

#[cfg(test)]
#[path = "presence_tests.rs"]
mod tests;
