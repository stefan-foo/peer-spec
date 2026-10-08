//! Cloud Files placeholders (OneDrive Files On-Demand and other sync engines; SPEC-008 design
//! §4.3, D26, DR-24): whether an entry's data is on this device, from attributes only.
//!
//! Peer Spec's own reads never request data access to an entry whose attributes say its data is
//! not local:
//! - directory enumeration reports each entry's attributes, so an inventory classifies entries
//!   without opening them ([`residency`]);
//! - [`super::fs::open_child`] first opens the entry for attributes only (no data access, the
//!   reparse point itself), refuses a placeholder with [`OpenRefusal::OnlineOnly`], then reopens
//!   that same file object for reading and checks the attributes again on the handle that reads
//!   ([`require_local`]). The reopen is relative to the checked handle, so no rename can swap the
//!   entry between the check and the data open.
//!
//! `FILE_OPEN_NO_RECALL` is not used: NTFS rejected it with "invalid parameter" together with the
//! handle-relative open options on the development host, and Microsoft documents it for the open
//! only, not for later reads. What remains is the race D26 accepts: a sync engine that dehydrates
//! the file after the check on the reading handle and before a read makes that read download it.
//! Proof P6 (`scripts/proof.py p6`) measures this on a real OneDrive folder.
use crate::platform::windows::metadata::query;
use crate::platform::{OpenRefusal, Residency};
use std::fs::File;
use std::io;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    FILE_ATTRIBUTE_TAG_INFO,
};

/// Attributes by which reading (`RECALL_ON_DATA_ACCESS`) or opening (`RECALL_ON_OPEN`) an entry
/// makes the sync engine fetch its data.
pub(in crate::platform::windows) const RECALL: u32 =
    FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | FILE_ATTRIBUTE_RECALL_ON_OPEN;

/// Attributes that mark data which is not on this device: [`RECALL`], and `OFFLINE` data stored
/// elsewhere. Pin states and the cloud reparse tag alone do not: a hydrated OneDrive file keeps
/// its tag.
const NOT_LOCAL: u32 = RECALL | FILE_ATTRIBUTE_OFFLINE;

/// Where the data of an entry with these file attributes is.
pub(in crate::platform::windows) fn residency(attributes: u32) -> Residency {
    if attributes & NOT_LOCAL != 0 {
        Residency::OnlineOnly
    } else {
        Residency::Local
    }
}

/// Refuses `file` with [`OpenRefusal::OnlineOnly`] when its handle reports a placeholder whose
/// data is not local. Reads only the attributes of the handle.
pub(in crate::platform::windows) fn require_local(file: &File) -> io::Result<()> {
    let info: FILE_ATTRIBUTE_TAG_INFO = query(file)?;
    match residency(info.FileAttributes) {
        Residency::Local => Ok(()),
        Residency::OnlineOnly => Err(io::Error::other(OpenRefusal::OnlineOnly)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_PINNED,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SPARSE_FILE, FILE_ATTRIBUTE_UNPINNED,
    };

    #[test]
    fn recall_and_offline_attributes_are_online_only_while_hydrated_placeholders_are_local() {
        // Attributes the OneDrive client on the development host reports: an online-only file
        // (0x00401620), a locally available file (0x420) and a synchronized folder (0x411).
        assert_eq!(residency(0x0040_1620), Residency::OnlineOnly);
        assert_eq!(residency(0x0000_0420), Residency::Local);
        assert_eq!(residency(0x0000_0411), Residency::Local);
        for attribute in [
            FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
            FILE_ATTRIBUTE_RECALL_ON_OPEN,
            FILE_ATTRIBUTE_OFFLINE,
        ] {
            assert_eq!(
                residency(attribute | FILE_ATTRIBUTE_ARCHIVE),
                Residency::OnlineOnly,
                "{attribute:#x}"
            );
        }
        // Pinned ("always keep on this device") and unpinned-but-hydrated entries are local.
        for attributes in [
            FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_PINNED,
            FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_UNPINNED | FILE_ATTRIBUTE_SPARSE_FILE,
            FILE_ATTRIBUTE_DIRECTORY,
        ] {
            assert_eq!(residency(attributes), Residency::Local, "{attributes:#x}");
        }
    }
}
