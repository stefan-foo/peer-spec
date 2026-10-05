//! OS-specific fixtures for unit tests: access modes read back from DACLs, executables, a long
//! running command and process checks.
use crate::platform::AccessMode;
use crate::platform::windows::access::{NamedDescriptor, allow_entries, current_user, owner_bits};
use std::path::Path;
use std::process::Command;
use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows_sys::Win32::Security::EqualSid;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

/// The access mode `path` grants, read back from its DACL: an owner-only mode when the DACL is
/// protected and allows only the current user (owner bits from that entry's rights); otherwise
/// the owner bits plus read for others, as a shared mode.
pub(crate) fn access_mode(path: &Path) -> AccessMode {
    let descriptor = NamedDescriptor::read(path).unwrap();
    let user = current_user().unwrap();
    let Some(acl) = descriptor.dacl() else {
        return AccessMode(0o777);
    };
    let mut owner = 0;
    let mut others = false;
    for entry in allow_entries(acl).unwrap() {
        // SAFETY: both SIDs are valid while `user` and `descriptor` live.
        if unsafe { EqualSid(user.sid(), entry.sid) } != 0 {
            owner |= owner_bits(entry.rights);
        } else {
            others = true;
        }
    }
    if descriptor.is_protected().unwrap() && !others {
        AccessMode(owner)
    } else {
        AccessMode(owner | 0o044)
    }
}

/// Opens `path` for reading as an editor that does not share delete access would, so a rename
/// of the file fails with a sharing violation while the handle lives.
pub(crate) fn hold_without_delete_sharing(path: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(path)
        .unwrap()
}

/// Opens `path` for reading with read, write and delete sharing, as most editors do.
pub(crate) fn hold_with_delete_sharing(path: &Path) -> std::fs::File {
    std::fs::File::open(path).unwrap()
}

/// Marks a fixture file executable. Windows has no executable bit; nothing changes.
pub(crate) fn make_executable(_path: &Path) {}

/// A command that runs for about `seconds` seconds and then exits successfully.
pub(crate) fn sleep_command(seconds: u32) -> Command {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut command = Command::new(Path::new(&root).join(r"System32\PING.EXE"));
    command.args(["-n", &(seconds + 1).to_string(), "127.0.0.1"]);
    command
}

/// Whether no running process with `pid` exists: it cannot be opened, or it has exited.
pub(crate) fn process_is_gone(pid: u32) -> bool {
    // SAFETY: opening by PID only queries; a null result means no such process is accessible.
    let handle = unsafe {
        OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            pid,
        )
    };
    if handle.is_null() {
        return true;
    }
    // SAFETY: the handle is live; a zero timeout only polls; the handle is closed once.
    unsafe {
        let exited = WaitForSingleObject(handle, 0) == WAIT_OBJECT_0;
        CloseHandle(handle);
        exited
    }
}

/// Whether `pid` is no longer an unreaped child. Windows has no zombie children: a process that
/// has exited counts as reaped.
pub(crate) fn child_is_reaped(pid: u32) -> bool {
    process_is_gone(pid)
}

/// Kills and reaps the tree of `pid` if it still runs. On Windows the owning `ProcessTree`'s job
/// handle already terminates the tree when it is dropped, so nothing is needed here.
pub(crate) fn reap_child_group(_pid: u32) {}

/// Another spelling of the existing absolute `path` that names the same folder, as another
/// program may record it (SCN-229): upper-case letters, which NTFS folders compare equal.
pub(crate) fn alternate_spelling(path: &Path) -> std::path::PathBuf {
    std::path::PathBuf::from(path.to_str().unwrap().to_uppercase())
}

/// A file that cannot be opened while this value lives: another program holds it with no
/// sharing, so every open fails with a sharing violation.
pub(crate) struct UnreadableEntry(#[allow(dead_code)] std::fs::File);

/// Makes the existing file `path` unreadable until the returned value is dropped.
pub(crate) fn make_unreadable(path: &Path) -> UnreadableEntry {
    use std::os::windows::fs::OpenOptionsExt;
    UnreadableEntry(
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
            .unwrap(),
    )
}

/// Windows names cannot contain a backslash; tests that need one are ignored on Windows.
pub(crate) fn create_file_with_backslash(_dir: &Path, _contents: &str) -> String {
    unreachable!("a backslash cannot be part of a Windows file name")
}

/// These fixtures cannot create a file whose name is not Unicode on Windows; returns `false`.
pub(crate) fn create_non_unicode_file(_dir: &Path, _contents: &str) -> bool {
    false
}
