//! Stable-read metadata fields: hard-link count, timestamps and device/inode index.
use crate::platform::{FileIndex, Timestamp};
use std::fs::Metadata;
use std::os::unix::fs::MetadataExt;

/// Number of hard links to the file.
pub(crate) fn link_count(metadata: &Metadata) -> u64 {
    metadata.nlink()
}

/// When the file's contents last changed.
pub(crate) fn modified_time(metadata: &Metadata) -> Timestamp {
    Timestamp {
        seconds: metadata.mtime(),
        nanoseconds: metadata.mtime_nsec(),
    }
}

/// When the file's contents or metadata last changed (Unix `ctime`).
pub(crate) fn status_changed_time(metadata: &Metadata) -> Timestamp {
    Timestamp {
        seconds: metadata.ctime(),
        nanoseconds: metadata.ctime_nsec(),
    }
}

/// The device and inode of the file.
pub(crate) fn file_index(metadata: &Metadata) -> FileIndex {
    FileIndex {
        device: metadata.dev(),
        inode: metadata.ino(),
    }
}
