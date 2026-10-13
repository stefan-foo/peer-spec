//! The core's only operating-system layer (ADR-006, design §2).
//!
//! Domain modules call the narrow function set re-exported here and never use `libc`,
//! `windows-sys`, `std::os::*` or `cfg(target_os)` themselves; `scripts/check-platform-boundary.py`
//! enforces that. Submodules hold one implementation per operating system, modelled on the
//! standard library's `sys`: `unix` for what the Unix targets share, `macos` for Darwin-only calls
//! and `windows` for Windows. Each OS module is self-contained: Windows code does not reuse Unix
//! code, so each file reads as one platform's behaviour. A target without a module fails to
//! compile; a primitive a module cannot provide yet returns [`Unavailable`] at run time, never a
//! silent success. Linux arrives as its own submodule (SPEC-008 T1.6).
//!
//! Dependency direction: domain modules depend on this module, never the reverse; it depends
//! only on `std` and the OS binding crates, never on domain types, so every error is an
//! `std::io::Error` or a neutral type below that the caller maps to its own `WorkbenchError`.
//!
//! Layout. This file owns the neutral types and the re-exported function set; each OS directory
//! is split by concern so every target follows the same shape:
//! - `facts`: the OS metadata name catalog used by source and application-storage rules;
//! - `unix/`: `fs` (descriptor-relative entries, directory streams, guarded opens, links,
//!   durability), `access` (permission bits behind [`AccessMode`]), `metadata` (link count,
//!   timestamps, file index), `paths` (canonical absolute paths), `process` (process groups behind
//!   [`ProcessTree`], signal mask, exit status, Git install locations) and the test-only
//!   `fixtures`.
//! - `macos/`: `identity` (`fgetattrlist` object identity), `fs` (`renameatx_np`, `errno`),
//!   `volume` (`statfs` filesystem kind, `_PC_CASE_SENSITIVE`) and `credentials` (Keychain, not
//!   implemented yet: [`CredentialStoreError::Unavailable`]).
//! - `windows/`: `nt` (handle-relative `NtCreateFile` and NTSTATUS mapping), `names` (Windows
//!   name rules), `fs`, `access` (owner-only DACLs behind [`AccessMode`]), `credentials` (generic
//!   Credential Manager items), `metadata` (including
//!   per-directory case sensitivity), `identity` (`windows-v1` from `FILE_ID_INFO`), `paths`
//!   (verbatim-prefix removal), `volume`, `process` (Job objects behind [`ProcessTree`], Git for
//!   Windows install locations) and the test-only `fixtures`.
//!
//! Absolute paths. Every absolute path the core persists, compares or hands to Git or a provider
//! comes from [`canonicalize`] (or, for a path another program printed, [`reported_path`]), which
//! returns one spelling per OS: on Windows the verbatim `\\?\` and `\\?\UNC\` prefixes that
//! `std::fs::canonicalize` adds are removed whenever the shorter spelling names the same entry
//! (SPEC-008 design §6, REQ-055.5).
//!
//! Advisory leases use the standard library's `File::try_lock` and `File::try_lock_shared`
//! (`flock` on Apple targets, `LockFileEx` on Windows), so no lock primitive lives here.

mod facts;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;
pub(crate) use facts::is_os_metadata;

/// The current Unix target's OS-specific submodule, for calls the shared `unix` code delegates.
#[cfg(target_os = "macos")]
use macos as os;

use std::path::PathBuf;

#[cfg(target_os = "macos")]
pub(crate) use macos::{
    HELD_DIRECTORY_RENAME, NATIVE_TARGET_TRIPLE, SOURCE_REPLACEMENT, codex_fallback,
    codex_locations, codex_relocation, credential_delete, credential_read, credential_write,
    exchange, filesystem_kind, is_sharing_violation, name_case, native_program_refusal,
    object_identity, rename_no_replace, rename_replace,
};
#[cfg(unix)]
pub(crate) use unix::{
    ProcessTree, access_mode, allow_owner_removal, canonicalize, contain_application_processes,
    create_child_directory, create_directory_with, create_file, create_new_child_file, exit_signal,
    file_index, git_install_locations, grants_group_or_other, inherit_access, is_executable,
    launch_outside_application_job, link_count, modified_time, open_child, open_child_metadata,
    open_directory, open_directory_following, open_guarded, open_refusal, operating_system_release,
    path_stat, read_directory, remove_child, reported_path, set_access_mode, set_file_access_mode,
    set_modified_time, sync_directory, sync_directory_path, unblock_child_exit_signal,
    user_folders,
};
#[cfg(windows)]
pub(crate) use windows::{
    HELD_DIRECTORY_RENAME, NATIVE_TARGET_TRIPLE, ProcessTree, SOURCE_REPLACEMENT, access_mode,
    allow_owner_removal, canonicalize, codex_fallback, codex_locations, codex_relocation,
    contain_application_processes, create_child_directory, create_directory_with, create_file,
    create_new_child_file, credential_delete, credential_read, credential_write, exchange,
    exit_signal, file_index, filesystem_kind, git_install_locations, grants_group_or_other,
    inherit_access, is_executable, is_sharing_violation, launch_outside_application_job,
    link_count, modified_time, name_case, native_program_refusal, object_identity, open_child,
    open_child_metadata, open_directory, open_directory_following, open_guarded, open_refusal,
    operating_system_release, path_stat, read_directory, remove_child, rename_no_replace,
    rename_replace, reported_path, set_access_mode, set_file_access_mode, set_modified_time,
    sync_directory, sync_directory_path, unblock_child_exit_signal, user_folders,
};

/// Symbolic links, for tests that build link fixtures. Since the enforcement probe (T1.24)
/// replaced the SPEC-007 proof, no product code creates links.
#[cfg(all(test, unix))]
pub(crate) use unix::symlink;
#[cfg(all(test, windows))]
pub(crate) use windows::symlink;

/// Fixtures for unit tests that need OS-specific access modes, process checks or commands.
#[cfg(all(test, unix))]
pub(crate) use unix::fixtures;
#[cfg(all(test, windows))]
pub(crate) use windows::fixtures;

/// An operating system the core targets. Domain code that keeps per-OS data (the containment
/// policy's credential catalog, SPEC-008 T1.23) matches on it instead of using `cfg`, so every
/// OS's data compiles and is tested on every host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "outside tests only the host's variant is constructed; Linux has no platform module yet (T1.6)"
    )
)]
pub(crate) enum HostOs {
    Macos,
    Linux,
    Windows,
}

/// The operating system this build runs on.
#[cfg(target_os = "macos")]
pub(crate) const HOST_OS: HostOs = HostOs::Macos;
/// The operating system this build runs on.
#[cfg(windows)]
pub(crate) const HOST_OS: HostOs = HostOs::Windows;

/// The user's folders that hold credentials, from [`user_folders`]. A folder the OS does not
/// have, or whose location is not known, is `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct UserFolders {
    /// The home or profile folder.
    pub home: Option<PathBuf>,
    /// Windows: the roaming application-data folder (`APPDATA`).
    pub roaming_app_data: Option<PathBuf>,
    /// Windows: the local application-data folder (`LOCALAPPDATA`).
    pub local_app_data: Option<PathBuf>,
}

/// Where this OS's Codex installations are searched outside the saved path, `CODEX_INSTALL_DIR`
/// and `PATH` (SPEC-008 design §5.5). Only layouts proven on the OS are listed (T0.7).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CodexLocations {
    /// Official installer executables, searched after `CODEX_INSTALL_DIR` and before `PATH`,
    /// newest installation first where an OS keeps several.
    pub official: Vec<PathBuf>,
    /// Fixed package-manager executables, searched after `PATH`.
    pub packages: Vec<PathBuf>,
    /// Global npm `node_modules` directories, searched last: the native binary is found through
    /// the `@openai/codex` package's own metadata, never through its launcher shims.
    pub npm_module_roots: Vec<PathBuf>,
}

/// How a saved Codex path that no longer exists is followed (SPEC-008 design §5.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CodexRelocation {
    /// The installation moved its executable to this fixed path (macOS app bundle layouts).
    #[cfg_attr(
        all(windows, not(test)),
        expect(dead_code, reason = "only macOS app bundles relocate to a fixed path")
    )]
    To(PathBuf),
    /// The path was inside a version-stamped installation that an update replaced (Windows MSIX
    /// package); resolution searches again instead of trusting the saved path.
    #[cfg_attr(
        all(not(windows), not(test)),
        expect(dead_code, reason = "only Windows packages are version-stamped")
    )]
    Reresolve,
}

/// The OS sandbox Claude Code confines its commands with when Peer Spec lets it run them
/// (SPEC-016 DD-08). Where none exists, Claude Code's commands run unconfined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CommandSandbox {
    /// macOS Seatbelt, configured through Claude Code's `sandbox` settings.
    Seatbelt,
}

/// The command sandbox Claude Code has on this OS. Windows has none: Claude Code 2.1.296 refuses
/// its `sandbox` settings there ("the Windows sandbox is not active on this session"). Linux has
/// no platform module yet (T1.6).
pub(crate) fn command_sandbox() -> Option<CommandSandbox> {
    match HOST_OS {
        HostOs::Macos => Some(CommandSandbox::Seatbelt),
        HostOs::Windows | HostOs::Linux => None,
    }
}

/// Why the OS would not start a regular file directly as a native program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProgramRefusal {
    /// Unix: nobody may execute it. Windows: its name does not end in `.exe`, as for `.cmd`,
    /// `.bat` and `.ps1` launchers, which are refused by name without being opened.
    NotExecutable,
    /// Windows: the file is not a PE image for this target's machine type (another
    /// architecture, a script renamed `.exe`, or a zero-byte App Execution Alias).
    #[cfg_attr(
        not(windows),
        expect(dead_code, reason = "only Windows inspects program headers")
    )]
    ForeignFormat,
}

/// Why an open that refuses links failed, for the cases domain code treats as expected.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OpenRefusal {
    /// The final component is a link (on Windows: a name-surrogate or other refused reparse
    /// point) and the open refused to follow it.
    Link,
    /// The entry does not exist.
    NotFound,
    /// A directory was required but the entry is something else.
    NotADirectory,
    /// Windows resolved a short (8.3) alias rather than the stored long name.
    #[cfg_attr(
        not(windows),
        expect(dead_code, reason = "only Windows has short-name aliases")
    )]
    ShortNameAlias,
}

impl std::fmt::Display for OpenRefusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Link => "The entry is a refused link.",
            Self::NotFound => "The entry does not exist.",
            Self::NotADirectory => "The entry is not a directory.",
            Self::ShortNameAlias => "The file name is a short-name (8.3) alias; use its long name.",
        })
    }
}

impl std::error::Error for OpenRefusal {}

/// A primitive this operating system's module cannot provide yet. It travels inside an
/// `std::io::Error` of kind `Unsupported`; [`unavailable_reason`] recovers it so the domain can
/// report `WorkbenchError::Unavailable` with the reason instead of a generic I/O failure.
#[derive(Debug)]
pub(crate) struct Unavailable(pub &'static str);

impl std::fmt::Display for Unavailable {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for Unavailable {}

/// How this application's process tree is held after `contain_application_processes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplicationContainment {
    /// Windows: this process and every process it starts from now on belong to a kill-on-close
    /// job whose only handle this process holds until it ends, so ending the process in any way
    /// ends them too.
    Contained,
    /// Unix: there is no job object. Children are created running, never suspended, and the
    /// core's own children lead process groups that their owners end (`ProcessTree`).
    NotApplicable,
}

/// Why `contain_application_processes` could not place this application in its job. The
/// application still runs: each Git or provider process keeps its own job (`ProcessTree`), but
/// a process the application starts can outlive it when the application is ended abruptly while
/// that process is being created.
#[derive(Debug)]
pub enum ApplicationJobError {
    /// The job could not be created or given its kill-on-close limit.
    Create(std::io::Error),
    /// This process could not be assigned to the job, for example because an enclosing job
    /// refuses nesting.
    Assign(std::io::Error),
}

impl std::fmt::Display for ApplicationJobError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Create(error) => write!(
                formatter,
                "The application job could not be created: {error}"
            ),
            Self::Assign(error) => write!(
                formatter,
                "This process could not be placed in the application job: {error}"
            ),
        }
    }
}

impl std::error::Error for ApplicationJobError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Create(error) | Self::Assign(error) => Some(error),
        }
    }
}

impl Unavailable {
    /// Wraps this reason in an `std::io::Error` of kind `Unsupported`.
    #[cfg_attr(
        not(windows),
        expect(
            dead_code,
            reason = "only the Windows module has unavailable primitives"
        )
    )]
    pub(crate) fn into_error(self) -> std::io::Error {
        std::io::Error::new(std::io::ErrorKind::Unsupported, self)
    }
}

/// The reason carried by an error built from [`Unavailable`], if `error` is one.
pub(crate) fn unavailable_reason(error: &std::io::Error) -> Option<&'static str> {
    error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<Unavailable>())
        .map(|unavailable| unavailable.0)
}

/// Why the OS credential store did not complete a request for a secret the core keeps outside
/// its data directory (SPEC-009 ADR-002). A missing item is not an error: reads return `None`.
#[derive(Debug)]
pub(crate) enum CredentialStoreError {
    /// This operating system's module has no credential store yet; the reason is user-facing.
    #[cfg_attr(
        windows,
        allow(dead_code, reason = "constructed only by modules without a store")
    )]
    Unavailable(&'static str),
    /// The target name is empty or holds a NUL character.
    #[cfg_attr(
        not(windows),
        allow(dead_code, reason = "constructed only by the Windows module")
    )]
    InvalidTarget,
    /// The secret is larger than one item may hold.
    #[cfg_attr(
        not(windows),
        allow(dead_code, reason = "constructed only by the Windows module")
    )]
    TooLarge { length: usize, limit: usize },
    /// The store refused or failed the request (locked, denied, I/O).
    #[cfg_attr(
        not(windows),
        allow(dead_code, reason = "constructed only by the Windows module")
    )]
    Os(std::io::Error),
}

impl std::fmt::Display for CredentialStoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(reason) => formatter.write_str(reason),
            Self::InvalidTarget => formatter.write_str("invalid credential target name"),
            Self::TooLarge { length, limit } => write!(
                formatter,
                "a {length}-byte secret exceeds the credential store's {limit}-byte item limit"
            ),
            Self::Os(error) => write!(formatter, "credential store failure: {error}"),
        }
    }
}

impl std::error::Error for CredentialStoreError {}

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

/// The identity-relevant facts of a file read by path without opening its data
/// ([`path_stat`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PathStat {
    pub index: FileIndex,
    pub size: u64,
    /// When the contents last changed.
    pub modified: Timestamp,
    /// When the contents or metadata last changed (Unix `ctime`, Windows `ChangeTime`).
    pub changed: Timestamp,
}

/// The OS's index of a file on its volume. Valid only while the file exists: it is reused after
/// deletion and is not a durable identity (see [`object_identity`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FileIndex {
    /// The device (Unix `st_dev`) or volume serial number (Windows).
    pub device: u64,
    /// The inode (Unix) or 128-bit file ID (Windows `FILE_ID_INFO`).
    pub file: u128,
}

/// Access granted on a file or directory that Peer Spec creates or carries over.
///
/// The value is Unix permission bits (`0o777` mask); the named constants are the only modes the
/// core assigns. Values read from an existing file are opaque and only re-applied.
///
/// Windows has no permission bits. A mode without group or other bits is an owner-only mode and
/// maps to a protected DACL that grants only the current user (owner read, write and execute
/// bits select the rights). Any other mode means "the access the parent directory grants": the
/// entry keeps the DACL it inherits.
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

    /// Whether only the owner has any access.
    #[cfg_attr(
        not(windows),
        expect(dead_code, reason = "Unix applies the permission bits directly")
    )]
    fn is_owner_only(self) -> bool {
        self.0 & 0o077 == 0
    }
}

/// How [`create_file`] opens a private file by path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FileCreation {
    /// Write-only; the file must not exist yet.
    New,
    /// A lease file: read and write, created when missing and never truncated. A final link is
    /// refused and the handle is not inherited by child processes, so a provider never keeps a
    /// lease alive.
    Lease,
}

/// How an open treats links and special files at its final path component.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OpenGuard {
    /// Refuse a symbolic link (see [`OpenRefusal::Link`]), and a FIFO or device never blocks the
    /// open. Not inherited by child processes.
    NoFollowNonBlocking,
}

/// How proposal application replaces a target file with its staged file on this OS (ADR-003,
/// SPEC-008 design §4.5). Each OS module sets `SOURCE_REPLACEMENT`; the domain journals the
/// matching steps.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SourceReplacement {
    /// One atomic exchange of the target and stage names (SPEC-007 step 4, `SwapIntent` →
    /// `Swapped`).
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "selected only by the macOS module")
    )]
    Exchange,
    /// No atomic exchange: the target moves to a private original slot (step 4a), then the stage
    /// moves to the target name (step 4b). Both renames refuse to replace an entry.
    #[cfg_attr(
        not(windows),
        allow(dead_code, reason = "selected only by the Windows module")
    )]
    MoveAsideThenInstall,
}

/// What renaming a directory requires while this process holds a file inside it open (the
/// data-directory lock), as Start fresh does (SPEC-008 design §4.6).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HeldDirectoryRename {
    /// The rename succeeds while the file stays open; the open file moves with the directory.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "selected only by the macOS module")
    )]
    WhileOpen,
    /// Every handle inside the directory must be closed first, so the directory is guarded by a
    /// sibling lock while its own lock is released.
    #[cfg_attr(
        not(windows),
        allow(dead_code, reason = "selected only by the Windows module")
    )]
    AfterClosingHandles,
}

/// How a directory compares names ([`name_case`]): whether two spellings that differ only in
/// letter case name the same entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NameCase {
    /// Names differing in letter case are different entries.
    Sensitive,
    /// Names differing only in letter case name the same entry.
    Insensitive,
}

/// Where a filesystem keeps its data, for refusing unsupported data-directory locations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FilesystemKind {
    /// Stored on this computer.
    Local,
    /// Mounted from elsewhere (network or otherwise non-local).
    Network,
}

/// A durable object identity read from an open file, in the shape its platform provides.
///
/// Each variant is produced only by its own platform module; the domain formats every variant
/// so recorded identities parse on any target, and comparisons match only the same format.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ObjectIdentity {
    /// `macos-v1`: the volume's UUID and the file's persistent 64-bit object ID.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "constructed only by the macOS module and tests")
    )]
    Macos { volume: [u8; 16], file_id: u64 },
    /// `windows-v1`: the volume serial number and 128-bit file ID of the opened handle.
    #[cfg_attr(
        not(windows),
        allow(dead_code, reason = "constructed only by the Windows module and tests")
    )]
    Windows { volume_serial: u64, file_id: u128 },
}

/// Why [`object_identity`] could not return a durable identity.
#[derive(Debug)]
pub(crate) enum IdentityUnavailable {
    /// The OS query itself failed.
    Query(std::io::Error),
    /// The volume answered but does not provide a valid persistent identity; the reason names
    /// what is missing.
    Unsupported(&'static str),
}
