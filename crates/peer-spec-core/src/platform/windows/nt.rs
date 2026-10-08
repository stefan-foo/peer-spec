//! Handle-relative opens through `NtCreateFile` (`RootDirectory`) and the reparse-point policy.
//!
//! Every descendant of a held directory is opened by one name relative to the parent's handle,
//! with `FILE_OPEN_REPARSE_POINT` so no reparse point is ever traversed, and with read, write and
//! delete sharing so editors are not blocked. After the open, the handle's own reparse tag decides
//! whether the entry is refused like a Unix symbolic link (design §4.3, DR-15).
use crate::platform::windows::metadata::query;
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::time::Duration;
use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_OPEN_REPARSE_POINT, FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile,
};
use windows_sys::Win32::Foundation::{
    ERROR_SHARING_VIOLATION, ERROR_STOPPED_ON_SYMLINK, HANDLE, NTSTATUS, OBJ_CASE_INSENSITIVE,
    RtlNtStatusToDosError, UNICODE_STRING,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, SYNCHRONIZE,
};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;
use windows_sys::Win32::System::SystemServices::{
    IO_REPARSE_TAG_AF_UNIX, IO_REPARSE_TAG_APPEXECLINK,
};

/// WSL special files (FIFO, character and block devices) carry these non-surrogate tags.
const IO_REPARSE_TAG_LX_FIFO: u32 = 0x8000_0024;
const IO_REPARSE_TAG_LX_CHR: u32 = 0x8000_0025;
const IO_REPARSE_TAG_LX_BLK: u32 = 0x8000_0026;
/// The name-surrogate bit of a reparse tag (`IsReparseTagNameSurrogate`): symbolic links,
/// junctions and mount points, WSL symlinks and other tags that redirect a name.
const NAME_SURROGATE_BIT: u32 = 0x2000_0000;

/// How many times a transient sharing violation (an antivirus scanner or the search indexer
/// holding the entry briefly) is retried before it is reported (DR-12).
pub(in crate::platform::windows) const SHARING_RETRIES: u32 = 5;

/// One request to [`open_relative`].
pub(in crate::platform::windows) struct Request<'a> {
    pub access: u32,
    pub disposition: u32,
    /// `FILE_DIRECTORY_FILE`, `FILE_NON_DIRECTORY_FILE` or 0, plus any further create options.
    pub options: u32,
    /// File attributes for a created entry; 0 for an open.
    pub attributes: u32,
    /// A self-relative or absolute security descriptor for a created entry, or null to inherit.
    pub security: *const core::ffi::c_void,
    pub name: &'a OsStr,
}

/// Opens or creates one single-component `name` relative to the held directory `parent`,
/// without traversing any reparse point, and with read, write and delete sharing. The handle is
/// synchronous and not inheritable, so `std` I/O works on it and provider children never receive
/// it. The name must already satisfy the caller's name rules; an empty name reopens `parent`.
/// Existing entries must use their long name: an 8.3 alias is refused from the opened handle.
///
/// `FILE_OPEN_NO_RECALL` is not added: it failed with an invalid-parameter error in combination
/// with these options on NTFS. Callers that read data check placeholder attributes on an
/// attributes-only handle first (see `placeholders`, SPEC-008 T1.12).
pub(in crate::platform::windows) fn open_relative(
    parent: &File,
    request: &Request<'_>,
) -> io::Result<File> {
    let mut wide: Vec<u16> = request.name.encode_wide().collect();
    let length = u16::try_from(wide.len() * 2)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "The file name is too long"))?;
    let name = UNICODE_STRING {
        Length: length,
        MaximumLength: length,
        Buffer: wide.as_mut_ptr(),
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: std::mem::size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: parent.as_raw_handle() as HANDLE,
        ObjectName: &name,
        // Win32 opens are case-insensitive; per-directory case sensitivity still applies.
        Attributes: OBJ_CASE_INSENSITIVE,
        SecurityDescriptor: request.security.cast(),
        SecurityQualityOfService: std::ptr::null(),
    };
    let mut attempt = 0;
    loop {
        let mut handle: HANDLE = std::ptr::null_mut();
        let mut status_block: IO_STATUS_BLOCK = zeroed_status_block();
        // SAFETY: every pointer refers to initialized locals that outlive the call: `attributes`
        // points at `name`, whose buffer `wide` is live; `parent` keeps its handle open. On
        // success the fresh handle is owned exactly once by the returned File.
        let status: NTSTATUS = unsafe {
            NtCreateFile(
                &mut handle,
                request.access | SYNCHRONIZE,
                &attributes,
                &mut status_block,
                std::ptr::null(),
                request.attributes,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                request.disposition,
                request.options | FILE_SYNCHRONOUS_IO_NONALERT | FILE_OPEN_REPARSE_POINT,
                std::ptr::null(),
                0,
            )
        };
        if status >= 0 {
            // SAFETY: a successful NtCreateFile returned a fresh handle nothing else owns.
            let file = unsafe { File::from_raw_handle(handle as _) };
            if !request.name.is_empty()
                && request.disposition == windows_sys::Wdk::Storage::FileSystem::FILE_OPEN
            {
                super::names::require_long_name(&file, request.name)?;
            }
            return Ok(file);
        }
        let error = status_error(status);
        if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) && attempt < SHARING_RETRIES
        {
            attempt += 1;
            std::thread::sleep(sharing_backoff(attempt));
            continue;
        }
        return Err(error);
    }
}

/// An `IO_STATUS_BLOCK` for one NT call to fill.
pub(in crate::platform::windows) fn zeroed_status_block() -> IO_STATUS_BLOCK {
    // SAFETY: IO_STATUS_BLOCK is plain old data for which all-zero bytes are a valid value.
    unsafe { std::mem::zeroed() }
}

/// A path as the NUL-terminated wide string Win32 calls take.
pub(in crate::platform::windows) fn wide_path(path: &OsStr) -> Vec<u16> {
    path.encode_wide().chain(std::iter::once(0)).collect()
}

/// The delay before retry `attempt` of a sharing violation: 20, 40, 80, 160, 320 ms.
pub(in crate::platform::windows) fn sharing_backoff(attempt: u32) -> Duration {
    Duration::from_millis(10 << attempt)
}

/// Whether `error` is a transient sharing violation worth one more bounded attempt.
pub(in crate::platform::windows) fn is_sharing_violation(error: &io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32)
}

/// Converts a failed NTSTATUS to the Win32 error `std` and [`super::fs::open_refusal`] read.
pub(in crate::platform::windows) fn status_error(status: NTSTATUS) -> io::Error {
    // SAFETY: RtlNtStatusToDosError only maps a status value; it reads no caller memory.
    let code = unsafe { RtlNtStatusToDosError(status) };
    io::Error::from_raw_os_error(code as i32)
}

/// The error an open returns for a refused reparse point, classified as `OpenRefusal::Link`.
pub(in crate::platform::windows) fn link_refused() -> io::Error {
    io::Error::from_raw_os_error(ERROR_STOPPED_ON_SYMLINK as i32)
}

/// Whether a reparse tag must be refused like a symbolic link: name surrogates (symbolic links,
/// junctions, mount points, WSL symlinks), App Execution Aliases and WSL special files. Data
/// tags (cloud files, WOF compression, deduplication) are ordinary content and accepted.
pub(in crate::platform::windows) fn refuses_reparse_tag(tag: u32) -> bool {
    tag & NAME_SURROGATE_BIT != 0
        || matches!(
            tag,
            IO_REPARSE_TAG_APPEXECLINK
                | IO_REPARSE_TAG_AF_UNIX
                | IO_REPARSE_TAG_LX_FIFO
                | IO_REPARSE_TAG_LX_CHR
                | IO_REPARSE_TAG_LX_BLK
        )
}

/// Refuses an opened handle whose own entry carries a refused reparse tag.
pub(in crate::platform::windows) fn require_followable(file: File) -> io::Result<File> {
    let info: FILE_ATTRIBUTE_TAG_INFO = query(&file)?;
    if info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        && refuses_reparse_tag(info.ReparseTag)
    {
        return Err(link_refused());
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_surrogates_and_special_tags_are_refused_but_data_tags_are_read() {
        // Symbolic link, mount point (junction), WSL symlink.
        for tag in [0xA000_000C, 0xA000_0003, 0xA000_001D] {
            assert!(refuses_reparse_tag(tag), "{tag:#x}");
        }
        assert!(refuses_reparse_tag(IO_REPARSE_TAG_APPEXECLINK));
        assert!(refuses_reparse_tag(IO_REPARSE_TAG_AF_UNIX));
        // WOF compression, deduplication and a cloud-files tag are ordinary data.
        for tag in [0x8000_0017, 0x8000_0013, 0x9000_301A] {
            assert!(!refuses_reparse_tag(tag), "{tag:#x}");
        }
    }
}
