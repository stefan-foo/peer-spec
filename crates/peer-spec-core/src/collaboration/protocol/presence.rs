//! Presence messages (SPEC-009 revision 2026-10-10, architecture §6; D14, D16): which file each
//! person has open and their code context. Presence is transient, latest-value only and never
//! stored or logged.
//!
//! A guest sends [`PresenceUpdate`] on its presence connection; the host drops updates that
//! arrive less than 200 ms after the member's previous accepted one and sends every attached
//! member the whole [`PresenceState`] on attach and on change, at most five times per second.
//!
//! Dependency direction: uses `frame` and the shared [`PresenceEntry`] and [`RepositoryState`]
//! contracts.
use super::frame::FrameKind;
use super::{ControlMessage, DecodeError};
use crate::collaboration::share::{PresenceEntry, RepositoryState};
use serde::{Deserialize, Serialize};

/// Longest open-file path in UTF-8 bytes. A longer path is reported as no open file, so a full
/// [`PresenceState`] always fits the protocol's presence frame.
// Provisional until P0 freezes the field tables (SPEC-009 D5).
pub const MAX_PRESENCE_FILE_BYTES: usize = 384;

/// Longest branch name in UTF-8 bytes; a longer name is shortened at a character boundary
/// (branch names are informational only, D16).
// Provisional until P0 freezes the field tables (SPEC-009 D5).
pub const MAX_PRESENCE_BRANCH_BYTES: usize = 128;

/// Most entries in one [`PresenceState`]: the host and every member with a connected group
/// (at most five groups fit the host's data connection bound), with room to spare.
// Provisional until P0 freezes the field tables (SPEC-009 D5).
pub const MAX_PRESENCE_ENTRIES: usize = 8;

/// The sender's open file, or `None` when no file is open, and its code context.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresenceUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<RepositoryState>,
}

impl ControlMessage for PresenceUpdate {
    const KIND: FrameKind = FrameKind::PresenceUpdate;

    fn check(&self) -> Result<(), DecodeError> {
        check_file(self.file.as_deref())?;
        check_repository(self.repository.as_ref())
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
        self.entries.iter().try_for_each(|entry| {
            check_file(entry.file.as_deref())?;
            check_repository(entry.repository.as_ref())
        })
    }
}

/// The file a presence message may carry: `file` itself when it fits, otherwise `None`.
pub fn presence_file(file: Option<String>) -> Option<String> {
    file.filter(|file| file.len() <= MAX_PRESENCE_FILE_BYTES)
}

/// The code context a presence message may carry: a branch longer than
/// [`MAX_PRESENCE_BRANCH_BYTES`] is shortened at a character boundary, an empty branch name is
/// none, and a state whose HEAD is not a full lowercase-hex commit name is reported as none.
pub fn presence_repository(repository: Option<RepositoryState>) -> Option<RepositoryState> {
    let mut repository = repository?;
    if repository
        .head
        .as_deref()
        .is_some_and(|head| !is_commit(head))
    {
        return None;
    }
    repository.branch = repository.branch.filter(|branch| !branch.is_empty());
    if let Some(branch) = &mut repository.branch
        && branch.len() > MAX_PRESENCE_BRANCH_BYTES
    {
        let mut end = MAX_PRESENCE_BRANCH_BYTES;
        while !branch.is_char_boundary(end) {
            end -= 1;
        }
        branch.truncate(end);
    }
    Some(repository)
}

/// Whether `name` is a full commit name: 40 (SHA-1) or 64 (SHA-256) lowercase hex digits.
pub fn is_commit(name: &str) -> bool {
    matches!(name.len(), 40 | 64)
        && name
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn check_file(file: Option<&str>) -> Result<(), DecodeError> {
    if file.is_some_and(|file| file.len() > MAX_PRESENCE_FILE_BYTES) {
        Err(DecodeError::Schema)
    } else {
        Ok(())
    }
}

fn check_repository(repository: Option<&RepositoryState>) -> Result<(), DecodeError> {
    let Some(repository) = repository else {
        return Ok(());
    };
    let branch_invalid = repository
        .branch
        .as_ref()
        .is_some_and(|branch| branch.is_empty() || branch.len() > MAX_PRESENCE_BRANCH_BYTES);
    if branch_invalid
        || repository
            .head
            .as_deref()
            .is_some_and(|head| !is_commit(head))
    {
        Err(DecodeError::Schema)
    } else {
        Ok(())
    }
}

#[cfg(test)]
#[path = "presence_tests.rs"]
mod tests;
