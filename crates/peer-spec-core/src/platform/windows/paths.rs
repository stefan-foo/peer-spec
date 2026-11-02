//! One spelling for absolute paths (SPEC-008 design §6, REQ-055.5, X-10).
//!
//! `std::fs::canonicalize` returns verbatim paths (`\\?\C:\…`, `\\?\UNC\server\share\…`). Git,
//! Codex and most Windows programs print and expect the ordinary spelling, so a verbatim path
//! never equals a path they report. Every canonical path is therefore returned without the
//! verbatim prefix whenever the ordinary spelling names the same entry under Win32 path parsing.
//! Otherwise the verbatim spelling is kept, explicitly: a path of `MAX_PATH` characters or more, a
//! name Win32 parsing would alter (a trailing dot or space, a reserved device name), and verbatim
//! forms without an ordinary spelling (`\\?\Volume{…}\`).
use crate::platform::windows::names::is_reserved_device;
use std::io;
use std::path::{Path, PathBuf};

/// Win32 `MAX_PATH`, including the terminating NUL.
const MAX_PATH: usize = 260;

/// The canonical absolute spelling of an existing `path`: links resolved, letter case as stored
/// on disk, and no verbatim prefix where the ordinary spelling is equivalent.
pub(crate) fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    Ok(without_verbatim_prefix(std::fs::canonicalize(path)?))
}

/// An absolute path another program printed (Git's `C:/…` with forward slashes, possibly with a
/// verbatim prefix), in the spelling [`canonicalize`] produces for the same text. Nothing is
/// resolved on disk: a reported path may name an entry that no longer exists, and its letter
/// case is kept, so callers compare an existing entry by identity.
pub(crate) fn reported_path(text: &str) -> PathBuf {
    without_verbatim_prefix(PathBuf::from(text.replace('/', "\\")))
}

fn without_verbatim_prefix(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path;
    };
    let ordinary = if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        let drive = bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'\\';
        if !drive {
            return path;
        }
        rest.to_owned()
    } else {
        return path;
    };
    if ordinary.encode_utf16().count() >= MAX_PATH
        || ordinary
            .split('\\')
            .skip(1)
            .any(|name| name.ends_with(['.', ' ']) || is_reserved_device(name))
    {
        return path;
    }
    PathBuf::from(ordinary)
}

/// The roots of the local fixed drives (`C:\`, `D:\`, ...). Full access adds them to an agent's
/// readable folders. Read from the drive bitmask and drive types only, so a disconnected network
/// drive or an empty removable drive neither blocks nor is added.
pub(crate) fn filesystem_roots() -> Vec<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    /// `DRIVE_FIXED` of `GetDriveTypeW` (a feature of `windows-sys` this crate does not enable).
    const DRIVE_FIXED: u32 = 3;
    // SAFETY: takes no arguments and only reads the process's view of the drive letters.
    let drives = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|bit| drives & (1 << bit) != 0)
        .map(|bit| format!("{}:\\", (b'A' + bit) as char))
        .filter(|root| {
            let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: `wide` is a NUL-terminated root path that outlives the call.
            unsafe { GetDriveTypeW(wide.as_ptr()) == DRIVE_FIXED }
        })
        .map(PathBuf::from)
        .collect()
}

/// The user's folders the containment policy names (SPEC-008 T1.23): the profile folder
/// (`USERPROFILE`) and the roaming and local application-data folders (`APPDATA`,
/// `LOCALAPPDATA`), as Windows sets them for the signed-in user. A relative value is unknown.
pub(crate) fn user_folders() -> crate::platform::UserFolders {
    let folder = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    crate::platform::UserFolders {
        home: folder("USERPROFILE"),
        roaming_app_data: folder("APPDATA"),
        local_app_data: folder("LOCALAPPDATA"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbatim_prefixes_are_removed_where_the_ordinary_spelling_is_equivalent() {
        for (verbatim, ordinary) in [
            (r"\\?\C:\Users\a\repo", r"C:\Users\a\repo"),
            (r"\\?\C:\", r"C:\"),
            (r"\\?\UNC\server\share\repo", r"\\server\share\repo"),
            (r"C:\Users\a", r"C:\Users\a"),
        ] {
            assert_eq!(
                without_verbatim_prefix(PathBuf::from(verbatim)),
                Path::new(ordinary)
            );
        }
        for kept in [
            r"\\?\Volume{0b1c2d3e-0000-0000-0000-100000000000}\repo",
            r"\\?\C:\Users\a\trailing.",
            r"\\?\C:\Users\a\space ",
            r"\\?\C:\Users\a\CON",
            r"\\?\C:\Users\a\nul.md",
        ] {
            assert_eq!(
                without_verbatim_prefix(PathBuf::from(kept)),
                Path::new(kept)
            );
        }
        let long = format!(r"\\?\C:\{}", "a".repeat(MAX_PATH));
        assert_eq!(
            without_verbatim_prefix(PathBuf::from(&long)),
            Path::new(&long)
        );
    }

    #[test]
    fn reported_paths_take_the_canonical_spelling() {
        assert_eq!(
            reported_path("C:/Users/a/repo"),
            Path::new(r"C:\Users\a\repo")
        );
        assert_eq!(
            reported_path("//?/C:/Users/a/repo"),
            Path::new(r"C:\Users\a\repo")
        );
        assert_eq!(
            reported_path(r"\\?\UNC\server\share"),
            Path::new(r"\\server\share")
        );
    }

    #[test]
    fn canonical_paths_of_existing_directories_have_no_verbatim_prefix() {
        let temp = canonicalize(&std::env::temp_dir()).unwrap();
        assert!(
            !temp.to_str().unwrap().starts_with(r"\\?\"),
            "{}",
            temp.display()
        );
        assert_eq!(canonicalize(&temp).unwrap(), temp);
    }
}
