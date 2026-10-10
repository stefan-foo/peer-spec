//! Metadata from open handles: link count, timestamps, file index, normalized names and directory case sensitivity.
use crate::platform::{FileIndex, NameCase, PathStat, Timestamp};
use std::ffi::OsString;
use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES};

/// The index, size and timestamps of the file at `path`, following links. The file is opened
/// for attributes only, so its data is never read.
pub(crate) fn path_stat(path: &Path) -> io::Result<PathStat> {
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let metadata = file.metadata()?;
    Ok(PathStat {
        index: file_index(&file)?,
        size: metadata.len(),
        modified: modified_time(&metadata),
        changed: status_changed_time(&file)?,
    })
}
use std::os::windows::io::AsRawHandle;
use windows_sys::Win32::Foundation::{
    ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_TAG_INFO, FILE_BASIC_INFO, FILE_CASE_SENSITIVE_INFO, FILE_ID_INFO,
    FILE_INFO_BY_HANDLE_CLASS, FILE_STANDARD_INFO, FileAttributeTagInfo, FileBasicInfo,
    FileCaseSensitiveInfo, FileIdInfo, FileStandardInfo, GetFileInformationByHandleEx,
};
use windows_sys::Win32::System::SystemServices::FILE_CS_FLAG_CASE_SENSITIVE_DIR;

/// Seconds between 1601-01-01 (the Windows `FILETIME` epoch) and 1970-01-01.
const EPOCH_DIFFERENCE_SECONDS: i64 = 11_644_473_600;

/// A fixed-size structure that `GetFileInformationByHandleEx` returns for one information class.
///
/// Sealed: only the plain-data structures below implement it, each with the class Windows
/// defines for it and without a trailing variable-length name, so [`query`] can never write
/// operating-system bytes into an unrelated type.
pub(in crate::platform::windows) trait FileInformation:
    Copy + sealed::Sealed
{
    const CLASS: FILE_INFO_BY_HANDLE_CLASS;
}

mod sealed {
    pub trait Sealed {}
    impl Sealed for super::FILE_STANDARD_INFO {}
    impl Sealed for super::FILE_BASIC_INFO {}
    impl Sealed for super::FILE_ID_INFO {}
    impl Sealed for super::FILE_ATTRIBUTE_TAG_INFO {}
    impl Sealed for super::FILE_CASE_SENSITIVE_INFO {}
}

impl FileInformation for FILE_STANDARD_INFO {
    const CLASS: FILE_INFO_BY_HANDLE_CLASS = FileStandardInfo;
}
impl FileInformation for FILE_BASIC_INFO {
    const CLASS: FILE_INFO_BY_HANDLE_CLASS = FileBasicInfo;
}
impl FileInformation for FILE_ID_INFO {
    const CLASS: FILE_INFO_BY_HANDLE_CLASS = FileIdInfo;
}
impl FileInformation for FILE_ATTRIBUTE_TAG_INFO {
    const CLASS: FILE_INFO_BY_HANDLE_CLASS = FileAttributeTagInfo;
}
impl FileInformation for FILE_CASE_SENSITIVE_INFO {
    const CLASS: FILE_INFO_BY_HANDLE_CLASS = FileCaseSensitiveInfo;
}

/// Reads the information class of `T` from an open handle. The call fails rather than
/// truncating a larger answer.
pub(in crate::platform::windows) fn query<T: FileInformation>(file: &File) -> io::Result<T> {
    let mut value = std::mem::MaybeUninit::<T>::zeroed();
    // SAFETY: `file` owns a live handle; `value` is writable storage of exactly size_of::<T>()
    // bytes, and `T::CLASS` returns exactly that structure (the sealed `FileInformation`).
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle() as _,
            T::CLASS,
            value.as_mut_ptr().cast(),
            std::mem::size_of::<T>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the successful call initialized the plain-data structure; zeroed padding is valid.
    Ok(unsafe { value.assume_init() })
}

/// Number of hard links to the open file.
pub(crate) fn link_count(file: &File) -> io::Result<u64> {
    let info: FILE_STANDARD_INFO = query(file)?;
    Ok(u64::from(info.NumberOfLinks))
}

/// When the file's contents last changed, in 100 ns units.
pub(crate) fn modified_time(metadata: &Metadata) -> Timestamp {
    filetime(metadata.last_write_time() as i64)
}

/// When the open file's contents or metadata last changed (`ChangeTime`).
fn status_changed_time(file: &File) -> io::Result<Timestamp> {
    let info: FILE_BASIC_INFO = query(file)?;
    Ok(filetime(info.ChangeTime))
}

/// The stored name of the entry opened by this handle. Normalized names expand 8.3 aliases;
/// the query uses no drive letter and does not reopen the file by a raced pathname.
pub(in crate::platform::windows) fn normalized_name(file: &File) -> io::Result<OsString> {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_NAME_NORMALIZED, GetFinalPathNameByHandleW, VOLUME_NAME_NONE,
    };
    let mut buffer = vec![0u16; 512];
    loop {
        // SAFETY: the live handle and writable UTF-16 buffer outlive the call; the capacity
        // passed is the buffer's length in UTF-16 units, including room for the terminator.
        let length = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle() as _,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                FILE_NAME_NORMALIZED | VOLUME_NAME_NONE,
            )
        } as usize;
        if length == 0 {
            return Err(io::Error::last_os_error());
        }
        if length >= buffer.len() {
            buffer.resize(length + 1, 0);
            continue;
        }
        return Ok(OsString::from_wide(&buffer[..length]));
    }
}

/// The volume serial number and 128-bit file ID of the open file.
pub(crate) fn file_index(file: &File) -> io::Result<FileIndex> {
    let info: FILE_ID_INFO = query(file)?;
    Ok(FileIndex {
        device: info.VolumeSerialNumber,
        file: u128::from_le_bytes(info.FileId.Identifier),
    })
}

/// How the open directory compares names. NTFS directories are case-insensitive unless the
/// per-directory flag `FILE_CS_FLAG_CASE_SENSITIVE_DIR` is set. A filesystem without per-directory
/// case sensitivity (FAT, exFAT, older NTFS drivers) rejects the query as unsupported, and its
/// names compare case-insensitively under Win32.
pub(crate) fn name_case(directory: &File) -> io::Result<NameCase> {
    match query::<FILE_CASE_SENSITIVE_INFO>(directory) {
        Ok(info) if info.Flags & FILE_CS_FLAG_CASE_SENSITIVE_DIR != 0 => Ok(NameCase::Sensitive),
        Ok(_) => Ok(NameCase::Insensitive),
        Err(error)
            if error.raw_os_error().is_some_and(|code| {
                [
                    ERROR_INVALID_FUNCTION,
                    ERROR_INVALID_PARAMETER,
                    ERROR_NOT_SUPPORTED,
                ]
                .contains(&(code as u32))
            }) =>
        {
            Ok(NameCase::Insensitive)
        }
        Err(error) => Err(error),
    }
}

/// A `FILETIME` value (100 ns units since 1601) as a Unix-epoch timestamp.
fn filetime(value: i64) -> Timestamp {
    let seconds = value.div_euclid(10_000_000) - EPOCH_DIFFERENCE_SECONDS;
    let nanoseconds = value.rem_euclid(10_000_000) * 100;
    Timestamp {
        seconds,
        nanoseconds,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ordinary NTFS folder (the temporary folder) compares names case-insensitively; the
    /// query answers from a directory handle opened the way the core opens folders.
    #[test]
    fn an_ordinary_folder_compares_names_case_insensitively() {
        let directory = crate::platform::open_directory(&std::env::temp_dir()).unwrap();
        assert_eq!(name_case(&directory).unwrap(), NameCase::Insensitive);
    }

    #[test]
    fn filetimes_convert_to_unix_timestamps_exactly() {
        assert_eq!(
            filetime(EPOCH_DIFFERENCE_SECONDS * 10_000_000 + 15),
            Timestamp {
                seconds: 0,
                nanoseconds: 1_500
            }
        );
        assert_eq!(
            filetime(EPOCH_DIFFERENCE_SECONDS * 10_000_000 - 1),
            Timestamp {
                seconds: -1,
                nanoseconds: 999_999_900
            }
        );
    }
}
