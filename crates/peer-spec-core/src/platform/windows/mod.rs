//! Windows implementation, grouped by concern and independent of the Unix modules:
//! - `nt`: handle-relative `NtCreateFile` opens, NTSTATUS mapping, the reparse-point policy and
//!   the bounded sharing-violation retry;
//! - `names`: single-component and creatable-name rules;
//! - `fs`: entries of held directories, enumeration, guarded opens, renames and durability;
//! - `access`: owner-only DACLs behind `AccessMode`;
//! - `credentials`: generic Credential Manager items for the LAN device key;
//! - `metadata`: link count, timestamps, file index and directory case sensitivity from handles;
//! - `identity`: `windows-v1` identities and volume admission;
//! - `paths`: canonical absolute paths without the verbatim prefix;
//! - `volume`: network-drive detection;
//! - `process`: Job objects behind `ProcessTree`;
//! - `programs`: Codex search locations and native-program checks;
//! - `fixtures` (tests only).
mod access;
mod credentials;
mod fs;
mod identity;
mod metadata;
mod names;
mod nt;
mod paths;
mod process;
mod programs;
mod volume;

#[cfg(test)]
pub(crate) mod fixtures;

pub(crate) use access::{
    access_mode, create_directory_with, grants_group_or_other, inherit_access, is_executable,
    set_access_mode, set_file_access_mode,
};
pub(crate) use credentials::{credential_delete, credential_read, credential_write};
#[cfg(test)]
pub(crate) use fs::symlink;
pub(crate) use fs::{
    HELD_DIRECTORY_RENAME, SOURCE_REPLACEMENT, create_child_directory, create_file,
    create_new_child_file, exchange, is_sharing_violation, open_child, open_child_metadata,
    open_directory, open_directory_following, open_guarded, open_refusal, read_directory,
    remove_child, rename_no_replace, rename_replace, set_modified_time, sync_directory,
    sync_directory_path,
};
pub(crate) use identity::object_identity;
#[cfg(test)]
pub(crate) use metadata::file_index;
pub(crate) use metadata::{link_count, modified_time, name_case, path_stat};
pub(crate) use paths::{canonicalize, reported_path, user_folders};
pub(crate) use process::{
    ProcessTree, contain_application_processes, exit_signal, git_install_locations,
    launch_outside_application_job, operating_system_release, unblock_child_exit_signal,
};
pub(crate) use programs::{
    NATIVE_TARGET_TRIPLE, codex_fallback, codex_locations, codex_relocation, native_program_refusal,
};
pub(crate) use volume::filesystem_kind;
