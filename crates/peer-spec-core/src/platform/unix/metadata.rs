//! Stable-read metadata fields: hard-link count, timestamps and device/inode index.
use crate::platform::{FileIndex, PathStat, Timestamp};
use std::fs::{File, Metadata};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// The index, size and timestamps of the file at `path`, following links, from `stat` alone:
/// the file is not opened, so an execute-only file and a FIFO work too.
pub(crate) fn path_stat(path: &Path) -> io::Result<PathStat> {
    let metadata = std::fs::metadata(path)?;
    Ok(PathStat {
        index: FileIndex {
            device: metadata.dev(),
            file: u128::from(metadata.ino()),
        },
        size: metadata.len(),
        modified: modified_time(&metadata),
        changed: Timestamp {
            seconds: metadata.ctime(),
            nanoseconds: metadata.ctime_nsec(),
        },
    })
}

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

/// The device and inode of the open file.
#[cfg(test)]
pub(crate) fn file_index(file: &File) -> io::Result<FileIndex> {
    let metadata = file.metadata()?;
    Ok(FileIndex {
        device: metadata.dev(),
        file: u128::from(metadata.ino()),
    })
}
