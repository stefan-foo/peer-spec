//! Volume facts: whether a path is on a network drive or in a cloud-synchronized folder
//! (design §4.6).
use crate::platform::FilesystemKind;
use crate::platform::windows::metadata::query;
use crate::platform::windows::nt::wide_path;
use std::fs::OpenOptions;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_PINNED, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO, FILE_ATTRIBUTE_UNPINNED,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, GetDriveTypeW,
    GetVolumePathNameW,
};
use windows_sys::Win32::System::SystemServices::{IO_REPARSE_TAG_CLOUD, IO_REPARSE_TAG_CLOUD_MASK};
use windows_sys::Win32::System::WindowsProgramming::DRIVE_REMOTE;

/// Environment variables the OneDrive client sets to its synchronization roots.
const ONEDRIVE_ROOT_VARIABLES: [&str; 3] = ["OneDrive", "OneDriveCommercial", "OneDriveConsumer"];

/// Whether the existing directory `path` lies in a cloud-synchronized folder: under a OneDrive
/// root named by `%OneDrive%`, `%OneDriveCommercial%` or `%OneDriveConsumer%`, or below an
/// ancestor (itself included) that carries cloud-provider attributes (design §4.6). `path` must
/// be canonical. Only attributes are read, so no placeholder is hydrated.
pub(crate) fn is_cloud_synced(path: &Path) -> io::Result<bool> {
    let mut roots = Vec::new();
    for variable in ONEDRIVE_ROOT_VARIABLES {
        let Some(root) = std::env::var_os(variable).filter(|root| !root.is_empty()) else {
            continue;
        };
        match crate::platform::windows::paths::canonicalize(Path::new(&root)) {
            Ok(root) => roots.push(root),
            // A configured root that does not exist cannot contain the path.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    if is_under_any(path, &roots) {
        return Ok(true);
    }
    for ancestor in path.ancestors() {
        if carries_cloud_attributes(ancestor)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `path` is one of `roots` or below one. Both sides are canonical.
fn is_under_any(path: &Path, roots: &[PathBuf]) -> bool {
    roots.iter().any(|root| path.starts_with(root))
}

/// Whether the entry at `path` is a cloud-file placeholder or synchronization root: a cloud
/// reparse tag, pin state or recall attributes. The entry itself is opened for attributes only,
/// without following or recalling it.
fn carries_cloud_attributes(path: &Path) -> io::Result<bool> {
    let entry = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let info: FILE_ATTRIBUTE_TAG_INFO = query(&entry)?;
    Ok(is_cloud_entry(info.FileAttributes, info.ReparseTag))
}

/// Whether attributes and a reparse tag describe a cloud-file entry.
fn is_cloud_entry(attributes: u32, tag: u32) -> bool {
    let cloud_tag = attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        && tag & !IO_REPARSE_TAG_CLOUD_MASK == IO_REPARSE_TAG_CLOUD;
    cloud_tag
        || attributes
            & (FILE_ATTRIBUTE_PINNED
                | FILE_ATTRIBUTE_UNPINNED
                | FILE_ATTRIBUTE_RECALL_ON_OPEN
                | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
            != 0
}

/// Whether the filesystem holding `path` is local to this computer. UNC paths (`\\server\share`,
/// `\\?\UNC\…`) and mapped network drives (`DRIVE_REMOTE`) are [`FilesystemKind::Network`].
pub(crate) fn filesystem_kind(path: &Path) -> io::Result<FilesystemKind> {
    if is_unc(path) {
        return Ok(FilesystemKind::Network);
    }
    let wide = wide_path(path.as_os_str());
    let mut root = [0u16; 1024];
    // SAFETY: `wide` is NUL-terminated and `root` is a writable buffer of the passed length.
    if unsafe { GetVolumePathNameW(wide.as_ptr(), root.as_mut_ptr(), root.len() as u32) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: GetVolumePathNameW wrote a NUL-terminated root path into `root`.
    let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
    Ok(if kind == DRIVE_REMOTE {
        FilesystemKind::Network
    } else {
        FilesystemKind::Local
    })
}

/// Whether `path` names a network share rather than a drive.
fn is_unc(path: &Path) -> bool {
    let text = path.as_os_str().to_string_lossy();
    let text = text.replace('/', "\\");
    if let Some(rest) = text
        .strip_prefix(r"\\?\")
        .or_else(|| text.strip_prefix(r"\\.\"))
    {
        return rest
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(r"UNC\"));
    }
    text.starts_with(r"\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unc_paths_are_network_and_drive_paths_are_local() {
        for path in [
            r"\\server\share\data",
            r"\\?\UNC\server\share",
            "//server/share",
        ] {
            assert!(is_unc(Path::new(path)), "{path}");
        }
        for path in [r"C:\Users\a", r"\\?\C:\Users\a", r"\\?\Cé", r"\\?\é\x"] {
            assert!(!is_unc(Path::new(path)), "{path}");
        }
        assert_eq!(
            filesystem_kind(&std::env::temp_dir()).unwrap(),
            FilesystemKind::Local
        );
    }

    #[test]
    fn cloud_tags_pin_states_and_recall_attributes_mark_cloud_entries() {
        // OneDrive's root carries 0x9000701A; every IO_REPARSE_TAG_CLOUD_n variant counts.
        for tag in [0x9000_001A, 0x9000_701A, 0x9000_F01A] {
            assert!(
                is_cloud_entry(FILE_ATTRIBUTE_REPARSE_POINT, tag),
                "{tag:#x}"
            );
        }
        assert!(!is_cloud_entry(0, 0x9000_701A));
        // WOF compression and a symbolic link are not cloud entries.
        assert!(!is_cloud_entry(FILE_ATTRIBUTE_REPARSE_POINT, 0x8000_0017));
        assert!(!is_cloud_entry(FILE_ATTRIBUTE_REPARSE_POINT, 0xA000_000C));
        for attribute in [
            FILE_ATTRIBUTE_PINNED,
            FILE_ATTRIBUTE_UNPINNED,
            FILE_ATTRIBUTE_RECALL_ON_OPEN,
            FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
        ] {
            assert!(is_cloud_entry(attribute, 0), "{attribute:#x}");
        }
    }

    #[test]
    fn onedrive_roots_contain_their_descendants_only() {
        let roots = [PathBuf::from(r"\\?\C:\Users\a\OneDrive")];
        assert!(is_under_any(Path::new(r"\\?\C:\Users\a\OneDrive"), &roots));
        assert!(is_under_any(
            Path::new(r"\\?\C:\Users\a\OneDrive\Documents\data"),
            &roots
        ));
        assert!(!is_under_any(
            Path::new(r"\\?\C:\Users\a\OneDriveOther"),
            &roots
        ));
        assert!(!is_under_any(
            Path::new(r"\\?\C:\Users\a\.peerspec"),
            &roots
        ));
    }

    #[test]
    fn the_temporary_directory_is_not_cloud_synced() {
        let temp = crate::platform::windows::paths::canonicalize(&std::env::temp_dir()).unwrap();
        assert!(!is_cloud_synced(&temp).unwrap());
    }

    /// Runs only where OneDrive is configured, as on the development host.
    #[test]
    fn a_configured_onedrive_root_is_cloud_synced() {
        let Some(root) = std::env::var_os("OneDrive").filter(|root| !root.is_empty()) else {
            return;
        };
        let Ok(root) = crate::platform::windows::paths::canonicalize(Path::new(&root)) else {
            return;
        };
        assert!(is_cloud_synced(&root).unwrap());
    }
}
