//! Stable-read metadata fields: hard-link count, timestamps and device/inode index.
use crate::platform::{FileIndex, Timestamp};
use std::fs::{File, Metadata};
use std::io;
use std::os::unix::fs::MetadataExt;

/// Number of hard links to the open file.
pub(crate) fn link_count(file: &File) -> io::Result<u64> {
    Ok(file.metadata()?.nlink())
}

/// When the file's contents last changed.
pub(crate) fn modified_time(metadata: &Metadata) -> Timestamp {
    Timestamp {
        seconds: metadata.mtime(),
        nanoseconds: metadata.mtime_nsec(),
    }
}

/// When the open file's contents or metadata last changed (Unix `ctime`).
pub(crate) fn status_changed_time(file: &File) -> io::Result<Timestamp> {
    let metadata = file.metadata()?;
    Ok(Timestamp {
        seconds: metadata.ctime(),
        nanoseconds: metadata.ctime_nsec(),
    })
}

/// The device and inode of the open file.
pub(crate) fn file_index(file: &File) -> io::Result<FileIndex> {
    let metadata = file.metadata()?;
    Ok(FileIndex {
        device: metadata.dev(),
        file: u128::from(metadata.ino()),
    })
}
