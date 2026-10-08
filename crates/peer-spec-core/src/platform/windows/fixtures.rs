//! OS-specific fixtures for unit tests: access modes read back from DACLs, executables and
//! process checks.
use crate::platform::AccessMode;
use crate::platform::windows::access::{NamedDescriptor, allow_entries, current_user, owner_bits};
use std::path::Path;
use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows_sys::Win32::Security::EqualSid;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

/// Shared writable storage outside a user's profile, for fixtures when the profile is a Git
/// root. Windows' system Temp requires elevated access on some installations; Public Documents
/// permits ordinary interactive and batch users to create their own disposable directories.
pub(crate) fn system_temp_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("PUBLIC").expect("Windows has PUBLIC"))
        .join("Documents")
}

/// Checks the kernel inheritance flag of an app-owned lease handle.
pub(crate) fn assert_not_inheritable(file: &std::fs::File) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{GetHandleInformation, HANDLE_FLAG_INHERIT};
    let mut flags = 0;
    // SAFETY: `file` owns the live handle and `flags` is writable for this call.
    assert_ne!(
        unsafe { GetHandleInformation(file.as_raw_handle() as _, &mut flags) },
        0
    );
    assert_eq!(flags & HANDLE_FLAG_INHERIT, 0);
}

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

/// Creates a name containing an unpaired high surrogate. NTFS preserves these UTF-16 units;
/// enumeration must pass them to the domain without lossy conversion.
pub(crate) fn create_non_unicode_file(dir: &Path, contents: &str) -> bool {
    use std::os::windows::ffi::OsStringExt;
    let name = std::ffi::OsString::from_wide(&[
        b'c' as u16,
        b'a' as u16,
        b'f' as u16,
        0xD800,
        b'.' as u16,
        b'm' as u16,
        b'd' as u16,
    ]);
    std::fs::write(dir.join(name), contents).expect("create an unpaired-surrogate name");
    true
}

/// Enables NTFS's per-directory case-sensitive flag on an empty, owned test directory.
pub(crate) fn make_case_sensitive(dir: &Path) -> std::io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_CASE_SENSITIVE_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_ATTRIBUTES,
        FileCaseSensitiveInfo, SetFileInformationByHandle,
    };
    use windows_sys::Win32::System::SystemServices::FILE_CS_FLAG_CASE_SENSITIVE_DIR;
    let directory = std::fs::OpenOptions::new()
        .access_mode(FILE_WRITE_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(dir)?;
    let info = FILE_CASE_SENSITIVE_INFO {
        Flags: FILE_CS_FLAG_CASE_SENSITIVE_DIR,
    };
    // SAFETY: the live handle has write-attributes access; `info` is exactly this class's data.
    if unsafe {
        SetFileInformationByHandle(
            directory.as_raw_handle() as _,
            FileCaseSensitiveInfo,
            (&info as *const FILE_CASE_SENSITIVE_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Marks the existing local file `path` as a placeholder whose data is not on this device by
/// setting `FILE_ATTRIBUTE_OFFLINE`, an attribute applications may set. No sync engine is
/// involved, so nothing is uploaded or downloaded; the attribute only changes how Peer Spec
/// classifies the file. Returns whether the platform can model such a file (always on Windows).
pub(crate) fn make_online_only(path: &Path) -> bool {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_OFFLINE, SetFileAttributesW,
    };
    let wide = crate::platform::windows::nt::wide_path(path.as_os_str());
    // SAFETY: `wide` is a NUL-terminated path that lives for the duration of the call.
    let changed = unsafe {
        SetFileAttributesW(
            wide.as_ptr(),
            FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_ARCHIVE,
        )
    };
    assert_ne!(changed, 0, "{}", std::io::Error::last_os_error());
    true
}

/// Windows has no FIFO in the file namespace (named pipes live in their own namespace), so a file
/// whose read blocks cannot be created; returns `false` and creates nothing.
pub(crate) fn create_fifo(_path: &Path) -> bool {
    false
}
