//! Descriptor-relative entries of held directories: opens that refuse links, exclusive
//! creation, removal, directory streams, guarded opens, durability and symbolic links.
use crate::platform::{AccessMode, ListedEntry, OpenGuard, OpenRefusal, Residency};
use std::ffi::{CStr, CString, OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::SystemTime;

/// A single-component name as the NUL-terminated string the `*at` calls take.
pub(in crate::platform) fn c_name(name: &OsStr) -> io::Result<CString> {
    CString::new(name.as_encoded_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Invalid file name"))
}

/// Opens a directory for reading without following a final symbolic link.
pub(crate) fn open_directory(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
}

/// Opens the directory at `path` for reading, following links in every component. Used only for
/// a parent the caller named itself, such as the data directory's parent.
pub(crate) fn open_directory_following(path: &Path) -> io::Result<File> {
    File::open(path)
}

/// Opens one named child of a held directory, read-only, without following a link and without
/// blocking on a FIFO or device. `directory` also refuses a non-directory entry.
pub(crate) fn open_child(parent: &File, name: &OsStr, directory: bool) -> io::Result<File> {
    let name = c_name(name)?;
    let flags = libc::O_RDONLY
        | libc::O_NOFOLLOW
        | libc::O_CLOEXEC
        | libc::O_NONBLOCK
        | if directory { libc::O_DIRECTORY } else { 0 };
    // SAFETY: parent stays open, name is NUL terminated, and a successful fresh descriptor is owned once.
    let fd = unsafe { libc::openat(parent.as_raw_fd(), name.as_ptr(), flags) };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        // SAFETY: `fd` is a fresh descriptor that nothing else owns.
        Ok(unsafe { File::from_raw_fd(fd) })
    }
}

/// Opens one named child of a held directory for its metadata, as [`open_child`] does; Unix opens
/// have no share modes that another process could use to refuse this.
pub(crate) fn open_child_metadata(parent: &File, name: &OsStr) -> io::Result<File> {
    open_child(parent, name, false)
}

/// Removes one named entry of a held directory: a file, or an empty directory when `directory`.
/// Never recursive; a non-empty directory or a changed entry type fails.
pub(crate) fn remove_child(parent: &File, name: &OsStr, directory: bool) -> io::Result<()> {
    let name = c_name(name)?;
    // SAFETY: the held parent descriptor anchors this single NUL-terminated name; unlinkat with
    // AT_REMOVEDIR removes only an empty directory.
    if unsafe {
        libc::unlinkat(
            parent.as_raw_fd(),
            name.as_ptr(),
            if directory { libc::AT_REMOVEDIR } else { 0 },
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Creates one named directory in a held directory. Fails on any existing entry.
pub(crate) fn create_child_directory(
    parent: &File,
    name: &OsStr,
    mode: AccessMode,
) -> io::Result<()> {
    let name = c_name(name)?;
    // SAFETY: the held parent descriptor anchors this single child; mkdirat fails on any collision.
    if unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), mode.0 as libc::mode_t) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Exclusively creates one named ordinary file in a held directory and opens it for writing.
/// Refuses any existing entry, including a link.
pub(crate) fn create_new_child_file(
    parent: &File,
    name: &OsStr,
    mode: AccessMode,
) -> io::Result<File> {
    let name = c_name(name)?;
    // SAFETY: the held parent descriptor and NUL-terminated name remain live. O_EXCL refuses
    // collisions; a successful descriptor has exactly one File owner.
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            mode.0 as libc::c_uint,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is a fresh descriptor that nothing else owns.
    Ok(unsafe { File::from_raw_fd(fd) })
}

/// A directory stream that owns a duplicate of a held directory's descriptor until it closes.
pub(crate) struct DirectoryEntries(*mut libc::DIR);

impl Drop for DirectoryEntries {
    fn drop(&mut self) {
        // SAFETY: the stream was opened by `read_directory` and is closed exactly once.
        unsafe {
            libc::closedir(self.0);
        }
    }
}

/// Lists a held directory from its start, through a duplicate descriptor.
pub(crate) fn read_directory(directory: &File) -> io::Result<DirectoryEntries> {
    // SAFETY: dup only duplicates the live descriptor `directory` owns; the duplicate is owned
    // here until fdopendir takes it.
    let fd = unsafe { libc::dup(directory.as_raw_fd()) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is a live descriptor owned here; fdopendir takes ownership only on success.
    let pointer = unsafe { libc::fdopendir(fd) };
    if pointer.is_null() {
        // Captured before close, which may overwrite errno.
        let error = io::Error::last_os_error();
        // SAFETY: fdopendir failed, so `fd` is still owned here and closed once.
        unsafe { libc::close(fd) };
        return Err(error);
    }
    let stream = DirectoryEntries(pointer);
    // SAFETY: the stream is live.
    unsafe {
        libc::rewinddir(stream.0);
    }
    Ok(stream)
}

impl DirectoryEntries {
    /// The next entry, including `.` and `..`, or `None` at the end of the directory. Every entry
    /// is reported [`Residency::Local`]: the macOS dataless-file check (`SF_DATALESS`) is SPEC-008
    /// T1.12's Mac session, and Linux has no placeholder system.
    pub(crate) fn next_entry(&mut self) -> io::Result<Option<ListedEntry>> {
        Ok(self.next_name()?.map(|name| ListedEntry {
            name,
            residency: Residency::Local,
        }))
    }

    /// The next entry name, including `.` and `..`, or `None` at the end of the directory.
    fn next_name(&mut self) -> io::Result<Option<OsString>> {
        crate::platform::os::clear_errno();
        // SAFETY: stream remains live; readdir's entry is copied before the next call.
        let entry = unsafe { libc::readdir(self.0) };
        if entry.is_null() {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(0) {
                return Err(error);
            }
            return Ok(None);
        }
        // SAFETY: a non-null entry holds a NUL-terminated name valid until the next readdir.
        let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) };
        Ok(Some(OsString::from_vec(name.to_bytes().to_vec())))
    }
}

/// Classifies the open failures that domain code handles as expected outcomes.
pub(crate) fn open_refusal(error: &io::Error) -> Option<OpenRefusal> {
    match error.raw_os_error()? {
        libc::ELOOP => Some(OpenRefusal::Link),
        libc::ENOENT => Some(OpenRefusal::NotFound),
        libc::ENOTDIR => Some(OpenRefusal::NotADirectory),
        _ => None,
    }
}

/// Opens `path` with `options` under `guard`, which replaces any earlier custom flags on the
/// options. A refused link fails with [`OpenRefusal::Link`] (`ELOOP`).
pub(crate) fn open_guarded(
    options: &mut OpenOptions,
    path: &Path,
    guard: OpenGuard,
) -> io::Result<File> {
    options
        .custom_flags(match guard {
            OpenGuard::NoFollowNonBlocking => libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
        })
        .open(path)
}

/// Makes a held directory's entries durable (`fsync` on the directory; `F_FULLFSYNC` on Apple).
pub(crate) fn sync_directory(directory: &File) -> io::Result<()> {
    directory.sync_all()
}

/// Opens the directory at `path` and makes its entries durable, as [`sync_directory`].
pub(crate) fn sync_directory_path(path: &Path) -> io::Result<()> {
    File::open(path)?.sync_all()
}

/// Sets the modification time of the file at `path`, following links. Needs ownership, not
/// write access, so a read-only file works too.
pub(crate) fn set_modified_time(path: &Path, time: SystemTime) -> io::Result<()> {
    File::open(path)?.set_modified(time)
}

/// Creates a symbolic link at `link` that points to `target`. Test fixtures only.
#[cfg(test)]
pub(crate) fn symlink(target: impl AsRef<Path>, link: impl AsRef<Path>) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}
