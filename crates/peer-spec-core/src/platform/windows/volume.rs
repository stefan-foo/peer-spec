//! Volume facts: whether a path is on a network drive (design §4.6).
use crate::platform::FilesystemKind;
use crate::platform::windows::nt::wide_path;
use std::io;
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumePathNameW};
use windows_sys::Win32::System::WindowsProgramming::DRIVE_REMOTE;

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
}
