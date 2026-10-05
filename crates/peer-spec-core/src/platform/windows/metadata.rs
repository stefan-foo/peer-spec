//! Stable-read metadata from open handles: hard-link count, timestamps and the volume file index.
use crate::platform::{FileIndex, Timestamp};
use std::fs::{File, Metadata};
use std::io;
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::AsRawHandle;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_BASIC_INFO, FILE_ID_INFO, FILE_INFO_BY_HANDLE_CLASS, FILE_STANDARD_INFO, FileBasicInfo,
    FileIdInfo, FileStandardInfo, GetFileInformationByHandleEx,
};

/// Seconds between 1601-01-01 (the Windows `FILETIME` epoch) and 1970-01-01.
const EPOCH_DIFFERENCE_SECONDS: i64 = 11_644_473_600;

/// Reads one fixed-size information class of an open handle.
///
/// `T` must be the exact plain-data structure Windows defines for `class` (no trailing
/// variable-length name); the call fails rather than truncating a larger answer.
pub(in crate::platform::windows) fn query<T: Copy>(
    file: &File,
    class: FILE_INFO_BY_HANDLE_CLASS,
) -> io::Result<T> {
    let mut value = std::mem::MaybeUninit::<T>::zeroed();
    // SAFETY: `file` owns a live handle; `value` is writable storage of exactly
    // size_of::<T>() bytes for the structure that `class` returns.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle() as _,
            class,
            value.as_mut_ptr().cast(),
            std::mem::size_of::<T>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the successful call initialized the structure; zeroed padding is valid for T.
    Ok(unsafe { value.assume_init() })
}

/// Number of hard links to the open file.
pub(crate) fn link_count(file: &File) -> io::Result<u64> {
    let info: FILE_STANDARD_INFO = query(file, FileStandardInfo)?;
    Ok(u64::from(info.NumberOfLinks))
}

/// When the file's contents last changed, in 100 ns units.
pub(crate) fn modified_time(metadata: &Metadata) -> Timestamp {
    filetime(metadata.last_write_time() as i64)
}

/// When the open file's contents or metadata last changed (`ChangeTime`).
pub(crate) fn status_changed_time(file: &File) -> io::Result<Timestamp> {
    let info: FILE_BASIC_INFO = query(file, FileBasicInfo)?;
    Ok(filetime(info.ChangeTime))
}

/// The volume serial number and 128-bit file ID of the open file.
pub(crate) fn file_index(file: &File) -> io::Result<FileIndex> {
    let info: FILE_ID_INFO = query(file, FileIdInfo)?;
    Ok(FileIndex {
        device: info.VolumeSerialNumber,
        file: u128::from_le_bytes(info.FileId.Identifier),
    })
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
