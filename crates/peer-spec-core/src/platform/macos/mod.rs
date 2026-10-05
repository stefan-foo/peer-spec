//! Darwin-only implementation, grouped by concern: object identities, renames and `errno`,
//! and volume facts (including directory case sensitivity). Shared POSIX calls live in `unix`.
mod fs;
mod identity;
mod volume;

pub(in crate::platform) use fs::clear_errno;
pub(crate) use fs::{
    HELD_DIRECTORY_RENAME, SOURCE_REPLACEMENT, exchange, is_sharing_violation, rename_no_replace,
};
pub(crate) use identity::object_identity;
pub(crate) use volume::{filesystem_kind, is_cloud_synced, name_case};
