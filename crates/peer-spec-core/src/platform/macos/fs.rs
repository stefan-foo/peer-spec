//! Darwin file operations: `renameatx_np` exchange and no-replace renames, and `errno` access.
use crate::platform::unix::c_name;
use crate::platform::{HeldDirectoryRename, SourceReplacement};
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;

/// Darwin exchanges a target with its stage atomically (`RENAME_SWAP`).
pub(crate) const SOURCE_REPLACEMENT: SourceReplacement = SourceReplacement::Exchange;

/// A Darwin directory can be renamed while files inside it are open; an open lock file moves
/// with it.
pub(crate) const HELD_DIRECTORY_RENAME: HeldDirectoryRename = HeldDirectoryRename::WhileOpen;

/// Darwin has no mandatory sharing modes: another process's open file never blocks a rename.
pub(crate) fn is_sharing_violation(_error: &io::Error) -> bool {
    false
}

/// Resets the calling thread's `errno`, so a following call that reports failure only through
/// `errno` (such as `readdir`) can be told apart from success.
pub(in crate::platform) fn clear_errno() {
    // SAFETY: __error returns the calling thread's errno location, which is always valid.
    unsafe {
        *libc::__error() = 0;
    }
}

/// Renames `from` in `from_parent` to `to` in `to_parent`, refusing to replace an existing entry
/// (`RENAME_EXCL`). Both names are single components relative to held directories.
pub(crate) fn rename_no_replace(
    from_parent: &File,
    from: &OsStr,
    to_parent: &File,
    to: &OsStr,
) -> io::Result<()> {
    rename(from_parent, from, to_parent, to, libc::RENAME_EXCL)
}

/// Atomically replaces a core-owned file with its staged contents relative to held directories.
pub(crate) fn rename_replace(
    from_parent: &File,
    from: &OsStr,
    to_parent: &File,
    to: &OsStr,
) -> io::Result<()> {
    rename(from_parent, from, to_parent, to, 0)
}

/// Atomically exchanges two existing entries (`RENAME_SWAP`): both names keep existing and each
/// takes the other's file, including under an external race.
pub(crate) fn exchange(
    first_parent: &File,
    first: &OsStr,
    second_parent: &File,
    second: &OsStr,
) -> io::Result<()> {
    rename(
        first_parent,
        first,
        second_parent,
        second,
        libc::RENAME_SWAP,
    )
}

fn rename(
    from_parent: &File,
    from: &OsStr,
    to_parent: &File,
    to: &OsStr,
    flags: libc::c_uint,
) -> io::Result<()> {
    let from = c_name(from)?;
    let to = c_name(to)?;
    // SAFETY: both single-component names are NUL-terminated and relative to held, open
    // directory descriptors that outlive the call.
    let result = unsafe {
        libc::renameatx_np(
            from_parent.as_raw_fd(),
            from.as_ptr(),
            to_parent.as_raw_fd(),
            to.as_ptr(),
            flags,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
