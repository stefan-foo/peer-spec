//! Darwin-only implementation, grouped by concern: object identities, renames and `errno`,
//! volume facts (including directory case sensitivity), Codex search locations and the
//! credential store (not implemented yet). Shared POSIX calls live in `unix`.
mod credentials;
mod fs;
mod identity;
mod programs;
mod volume;

pub(crate) use credentials::{credential_delete, credential_read, credential_write};
pub(in crate::platform) use fs::clear_errno;
pub(crate) use fs::{
    HELD_DIRECTORY_RENAME, SOURCE_REPLACEMENT, exchange, is_sharing_violation, rename_no_replace,
    rename_replace,
};
pub(crate) use identity::object_identity;
pub(crate) use programs::{
    NATIVE_TARGET_TRIPLE, codex_fallback, codex_locations, codex_relocation, native_program_refusal,
};
pub(crate) use volume::{filesystem_kind, name_case};
