//! The core's only operating-system layer (ADR-006, design §2).
//!
//! Domain modules call the narrow function set re-exported here and never use `libc`,
//! `std::os::*` or `cfg(target_os)` themselves; `scripts/check-platform-boundary.py` enforces
//! that. Submodules hold one implementation per operating system, modelled on the standard
//! library's `sys`: `unix` for what the Unix targets share and `macos` for Darwin-only calls.
//! Only macOS is implemented: on other targets the missing functions are compile errors, never
//! runtime stubs. Linux and Windows arrive as their own submodules (SPEC-008 T1.6, T1.8, T1.9).
//!
//! Dependency direction: domain modules depend on this module, never the reverse; it depends
//! only on `std` and `libc`, never on domain types, so every error is an `std::io::Error` or a
//! neutral type below that the caller maps to its own `WorkbenchError` message.
//!
//! Layout. This file owns the neutral types and the re-exported function set; each OS directory
//! is split by concern so later targets follow the same shape:
//! - `unix/`: `fs` (descriptor-relative entries, directory streams, open guards, links),
//!   `access` (permission bits behind [`AccessMode`]), `metadata` (link count, timestamps, file
//!   index), `lock` (`flock` leases), `process` (process groups, signal mask, exit status) and
//!   the test-only `fixtures`.
//! - `macos/`: `identity` (`fgetattrlist` object identity), `fs` (`renameatx_np`, `errno`) and
//!   `volume` (`statfs` filesystem kind).

#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;

/// The current target's OS-specific submodule, for calls the shared `unix` code delegates.
#[cfg(target_os = "macos")]
use macos as os;

#[cfg(target_os = "macos")]
pub(crate) use macos::{exchange, filesystem_kind, object_identity, rename_no_replace};
#[cfg(unix)]
pub(crate) use unix::{
    access_mode, create_child_directory, create_directory_with, create_new_child_file, create_with,
    exit_signal, file_index, grants_group_or_other, guard_open, is_executable, kill_process_group,
    link_count, modified_time, open_child, open_directory, open_refusal, own_process_group,
    read_directory, remove_child, set_access_mode, set_file_access_mode, status_changed_time,
    symlink, try_lock, unblock_child_exit_signal,
};

/// Fixtures for unit tests that need OS-specific file modes, signal masks or process checks.
#[cfg(all(test, unix))]
pub(crate) use unix::fixtures;

/// Whether the provider's runtime profile has been verified on this operating system.
pub(crate) const PROVIDER_PROFILE_VERIFIED: bool = cfg!(target_os = "macos");

/// Why an open that refuses links failed, for the cases domain code treats as expected.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OpenRefusal {
    /// The final component is a symbolic link and the open refused to follow it.
    Link,
    /// The entry does not exist.
    NotFound,
    /// A directory was required but the entry is something else.
    NotADirectory,
}

/// A filesystem timestamp with the precision the OS reports, compared exactly.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Timestamp {
    /// Whole seconds since the Unix epoch; negative before it.
    pub seconds: i64,
    /// Nanoseconds within `seconds`.
    pub nanoseconds: i64,
}

impl Timestamp {
    /// Nanoseconds since the Unix epoch, without overflow.
    pub(crate) fn as_nanoseconds(self) -> i128 {
        i128::from(self.seconds) * 1_000_000_000 + i128::from(self.nanoseconds)
    }
}

/// The OS's index of a file on its device. Valid only while the file exists: it is reused after
/// deletion and is not a durable identity (see [`object_identity`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FileIndex {
    pub device: u64,
    pub inode: u64,
}

/// Access granted on a file or directory that Peer Spec creates or carries over.
///
/// On Unix the value is the permission bits (`0o777` mask); the named constants are the only
/// modes the core assigns. Values read from an existing file are opaque and only re-applied.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct AccessMode(u32);

impl AccessMode {
    /// A private file the owner reads and writes (`0o600`).
    pub(crate) const OWNER_READ_WRITE: Self = Self(0o600);
    /// An immutable private file (`0o400`).
    pub(crate) const OWNER_READ: Self = Self(0o400);
    /// An immutable private executable (`0o500`).
    pub(crate) const OWNER_READ_EXECUTE: Self = Self(0o500);
    /// A private directory only the owner can list, enter or change (`0o700`).
    pub(crate) const OWNER_ONLY_DIRECTORY: Self = Self(0o700);
    /// An ordinary user document: owner writes, everyone reads (`0o644`).
    pub(crate) const SHARED_FILE: Self = Self(0o644);
    /// An ordinary user folder: owner writes, everyone lists and enters (`0o755`).
    pub(crate) const SHARED_DIRECTORY: Self = Self(0o755);
}

/// How an open treats links and special files at its final path component.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OpenGuard {
    /// Refuse a symbolic link (see [`OpenRefusal::Link`]); not inherited by child processes.
    NoFollow,
    /// As [`Self::NoFollow`], and a FIFO or device never blocks the open.
    NoFollowNonBlocking,
    /// Follow links, but a FIFO or device never blocks the open.
    NonBlocking,
}

/// Advisory lock modes for leases held through an open file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LockMode {
    Exclusive,
    Shared,
}

/// Where a filesystem keeps its data, for refusing unsupported data-directory locations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FilesystemKind {
    /// Stored on this computer.
    Local,
    /// Mounted from elsewhere (network or otherwise non-local).
    Network,
}

/// A durable object identity: the volume's UUID and the file's persistent 64-bit object ID.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct VolumeObjectId {
    pub volume: [u8; 16],
    pub file_id: u64,
}

/// Why [`object_identity`] could not return a durable identity.
#[derive(Debug)]
pub(crate) enum IdentityUnavailable {
    /// The OS query itself failed.
    Query(std::io::Error),
    /// The volume answered but does not provide a valid persistent identity.
    Unsupported,
}
