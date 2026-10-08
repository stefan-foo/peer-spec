//! Handle-relative entries of held directories: opens that refuse reparse points, exclusive
//! creation, removal, handle-based enumeration, guarded opens, renames and durability.
//!
//! Durability differs from Unix: Windows cannot flush a directory, so [`sync_directory`] is a
//! no-op and callers rely on `FlushFileBuffers` of each file (`File::sync_all`) plus the
//! filesystem's own metadata journaling (design §4.4).
use crate::platform::windows::access::OwnerOnlyDescriptor;
use crate::platform::windows::metadata::query;
use crate::platform::windows::names::{require_component, require_creatable};
use crate::platform::windows::nt::{
    Request, SHARING_RETRIES, is_sharing_violation as nt_sharing_violation, open_relative,
    refuses_reparse_tag, require_followable, sharing_backoff, status_error, wide_path,
    zeroed_status_block,
};
use crate::platform::windows::placeholders::{require_local, residency};
use crate::platform::{
    AccessMode, FileCreation, HeldDirectoryRename, ListedEntry, OpenGuard, OpenRefusal,
    SourceReplacement, Unavailable,
};
use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::Path;
use std::time::SystemTime;
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_CREATE, FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN, FILE_RENAME_INFORMATION,
    FILE_RENAME_POSIX_SEMANTICS, FILE_RENAME_REPLACE_IF_EXISTS, FileRenameInformation,
    FileRenameInformationEx, NtSetInformationFile,
};
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_DIRECTORY, ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER,
    ERROR_NO_MORE_FILES, ERROR_NOT_SUPPORTED, ERROR_PATH_NOT_FOUND, ERROR_STOPPED_ON_SYMLINK,
    GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateFileW, DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO, FILE_DISPOSITION_FLAG_DELETE,
    FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
    FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_FULL_DIR_INFO, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
    FILE_INFO_BY_HANDLE_CLASS, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_WRITE_ATTRIBUTES, FileDispositionInfo,
    FileDispositionInfoEx, FileFullDirectoryInfo, FileFullDirectoryRestartInfo,
    GetFileInformationByHandleEx, OPEN_ALWAYS, READ_CONTROL, SetFileInformationByHandle, WRITE_DAC,
};

/// Opens a directory for reading without following a final reparse point. A refused reparse
/// point is [`OpenRefusal::Link`]; any other non-directory is [`OpenRefusal::NotADirectory`].
pub(crate) fn open_directory(path: &Path) -> io::Result<File> {
    let file = require_followable(
        OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?,
    )?;
    if !file.metadata()?.is_dir() {
        return Err(io::Error::from_raw_os_error(ERROR_DIRECTORY as i32));
    }
    Ok(file)
}

/// Opens the directory at `path` for reading, following reparse points in every component.
/// Used only for a parent the caller named itself, such as the data directory's parent.
pub(crate) fn open_directory_following(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    if !file.metadata()?.is_dir() {
        return Err(io::Error::from_raw_os_error(ERROR_DIRECTORY as i32));
    }
    Ok(file)
}

/// Opens one named child of a held directory, read-only, relative to the parent's handle and
/// without traversing a reparse point. `directory` also refuses a non-directory entry; a refused
/// reparse point is [`OpenRefusal::Link`] either way, as a link is on Unix.
///
/// Data access is requested only for an entry whose data is on this device (design §4.3): the
/// entry is first opened for attributes only, a link or a placeholder whose data is not local is
/// refused there ([`OpenRefusal::OnlineOnly`]), and only then is that same file object reopened for
/// reading. The reading handle's attributes are checked again; see `placeholders` for the race
/// that remains.
pub(crate) fn open_child(parent: &File, name: &OsStr, directory: bool) -> io::Result<File> {
    let entry = open_child_metadata(parent, name)?;
    require_local(&entry)?;
    // An empty name relative to the checked handle reopens the same file object, so the data
    // handle names exactly the entry whose attributes were just read.
    let data = open_relative(
        &entry,
        &Request {
            access: FILE_GENERIC_READ,
            disposition: FILE_OPEN,
            options: if directory { FILE_DIRECTORY_FILE } else { 0 },
            attributes: 0,
            security: std::ptr::null(),
            name: OsStr::new(""),
        },
    )?;
    require_local(&data)?;
    Ok(data)
}

/// Opens one named child of a held directory for its metadata only, relative to the parent's
/// handle and without traversing a reparse point. Without data access the open does not conflict
/// with another process's share mode, so a file that process holds exclusively (the web view's
/// cookie store) can still be measured. A refused reparse point is [`OpenRefusal::Link`]. The
/// handle cannot read content or list a directory; open a directory with [`open_child`] for that.
pub(crate) fn open_child_metadata(parent: &File, name: &OsStr) -> io::Result<File> {
    require_component(name)?;
    require_followable(open_relative(
        parent,
        &Request {
            access: FILE_READ_ATTRIBUTES,
            disposition: FILE_OPEN,
            options: 0,
            attributes: 0,
            security: std::ptr::null(),
            name,
        },
    )?)
}

/// Removes one named entry of a held directory: a file, or an empty directory when `directory`.
/// Never recursive; a non-empty directory or a changed entry type fails. A refused reparse point
/// (a symbolic link or junction, even to a directory) is a non-directory entry, as `unlinkat`
/// treats a link, and is removed itself, never its target. The read-only attribute does not
/// block removal. With POSIX deletion the name disappears at once even while other handles with
/// delete sharing stay open; on filesystems without it (FAT) the name goes when the last handle
/// closes.
pub(crate) fn remove_child(parent: &File, name: &OsStr, directory: bool) -> io::Result<()> {
    require_component(name)?;
    let entry = open_relative(
        parent,
        &Request {
            access: DELETE | FILE_READ_ATTRIBUTES,
            disposition: FILE_OPEN,
            options: if directory { FILE_DIRECTORY_FILE } else { 0 },
            attributes: 0,
            security: std::ptr::null(),
            name,
        },
    )?;
    if !directory {
        let info: FILE_ATTRIBUTE_TAG_INFO = query(&entry)?;
        let link = info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
            && refuses_reparse_tag(info.ReparseTag);
        if info.FileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 && !link {
            return Err(io::Error::new(
                io::ErrorKind::IsADirectory,
                "The entry is a directory",
            ));
        }
    }
    let posix = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_DELETE
            | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS
            | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
    };
    match set_information(&entry, FileDispositionInfoEx, &posix) {
        Err(error) if is_unsupported_class(&error) => {
            // FAT and older filesystems lack POSIX deletion: the name goes when the last
            // handle closes.
            set_information(
                &entry,
                FileDispositionInfo,
                &FILE_DISPOSITION_INFO { DeleteFile: true },
            )
        }
        result => result,
    }
}

/// Creates one named directory in a held directory. Fails on any existing entry. An owner-only
/// mode gives it a protected owner-only DACL at creation; otherwise it inherits.
pub(crate) fn create_child_directory(
    parent: &File,
    name: &OsStr,
    mode: AccessMode,
) -> io::Result<()> {
    require_creatable(name)?;
    let descriptor = OwnerOnlyDescriptor::for_mode(mode, true)?;
    open_relative(
        parent,
        &Request {
            access: FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES,
            disposition: FILE_CREATE,
            options: FILE_DIRECTORY_FILE,
            attributes: 0,
            security: descriptor
                .as_ref()
                .map_or(std::ptr::null(), OwnerOnlyDescriptor::as_ptr),
            name,
        },
    )?;
    Ok(())
}

/// Exclusively creates one named ordinary file in a held directory and opens it for writing.
/// Refuses any existing entry, including a reparse point.
pub(crate) fn create_new_child_file(
    parent: &File,
    name: &OsStr,
    mode: AccessMode,
) -> io::Result<File> {
    require_creatable(name)?;
    let descriptor = OwnerOnlyDescriptor::for_mode(mode, false)?;
    open_relative(
        parent,
        &Request {
            access: FILE_GENERIC_WRITE | FILE_READ_ATTRIBUTES | READ_CONTROL | WRITE_DAC,
            disposition: FILE_CREATE,
            options: FILE_NON_DIRECTORY_FILE,
            attributes: FILE_ATTRIBUTE_NORMAL,
            security: descriptor
                .as_ref()
                .map_or(std::ptr::null(), OwnerOnlyDescriptor::as_ptr),
            name,
        },
    )
}

/// Creates or opens a private file by path, as `creation` describes. An owner-only mode gives a
/// newly created file a protected owner-only DACL from the start; an existing file keeps its
/// access. The handle is not inherited by child processes.
pub(crate) fn create_file(
    path: &Path,
    creation: FileCreation,
    mode: AccessMode,
) -> io::Result<File> {
    let descriptor = OwnerOnlyDescriptor::for_mode(mode, false)?;
    let security = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor
            .as_ref()
            .map_or(std::ptr::null(), OwnerOnlyDescriptor::as_ptr)
            .cast_mut(),
        bInheritHandle: 0,
    };
    let (access, disposition) = match creation {
        FileCreation::New => (GENERIC_WRITE | FILE_READ_ATTRIBUTES, CREATE_NEW),
        FileCreation::Lease => (GENERIC_READ | GENERIC_WRITE, OPEN_ALWAYS),
    };
    let wide = wide_path(path.as_os_str());
    // SAFETY: `wide` is NUL-terminated; `security` and its descriptor outlive the call; a valid
    // returned handle is fresh and owned exactly once by the File.
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            &security,
            disposition,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the handle is valid and owned only here.
    let file = unsafe { File::from_raw_handle(handle as _) };
    match creation {
        FileCreation::New => Ok(file),
        FileCreation::Lease => require_followable(file),
    }
}

/// A handle-based directory enumeration over its own handle to the directory, so it never
/// disturbs another enumeration of the held handle.
pub(crate) struct DirectoryEntries {
    directory: File,
    buffer: Vec<u64>,
    /// Byte offset of the next unread entry in `buffer`, or `None` when the buffer is consumed.
    next: Option<usize>,
    restart: bool,
    finished: bool,
}

/// Lists a held directory from its start.
pub(crate) fn read_directory(directory: &File) -> io::Result<DirectoryEntries> {
    // An empty name relative to the held handle opens the same directory again: a separate file
    // object with its own enumeration position.
    let directory = open_relative(
        directory,
        &Request {
            access: FILE_LIST_DIRECTORY,
            disposition: FILE_OPEN,
            options: FILE_DIRECTORY_FILE,
            attributes: 0,
            security: std::ptr::null(),
            name: OsStr::new(""),
        },
    )?;
    Ok(DirectoryEntries {
        directory,
        buffer: vec![0u64; 8 * 1024],
        next: None,
        restart: true,
        finished: false,
    })
}
impl DirectoryEntries {
    /// The next entry, including `.` and `..`, or `None` at the end of the directory. Its
    /// residency comes from the attributes the enumeration reports, so a placeholder is classified
    /// without being opened. Names keep any unpaired UTF-16 surrogate; converting them to `String`
    /// fails.
    pub(crate) fn next_entry(&mut self) -> io::Result<Option<ListedEntry>> {
        loop {
            if let Some(offset) = self.next {
                let base = self.buffer.as_ptr().cast::<u8>();
                // SAFETY: the kernel filled the buffer and is trusted to return a consistent
                // NextEntryOffset chain: `offset` is 0 or a sum of those offsets, so it points at
                // a FILE_FULL_DIR_INFO followed by its FileNameLength bytes of name inside the
                // filled part of the buffer. Fields are read unaligned.
                let (next, attributes, name) = unsafe {
                    let entry = base.add(offset).cast::<FILE_FULL_DIR_INFO>();
                    let next = std::ptr::addr_of!((*entry).NextEntryOffset).read_unaligned();
                    let attributes = std::ptr::addr_of!((*entry).FileAttributes).read_unaligned();
                    let length = std::ptr::addr_of!((*entry).FileNameLength).read_unaligned();
                    let name = std::ptr::addr_of!((*entry).FileName).cast::<u16>();
                    let units = std::slice::from_raw_parts(name, length as usize / 2);
                    (next, attributes, OsString::from_wide(units))
                };
                self.next = (next != 0).then(|| offset + next as usize);
                return Ok(Some(ListedEntry {
                    name,
                    residency: residency(attributes),
                }));
            }
            if self.finished {
                return Ok(None);
            }
            let first = self.restart;
            let class = if first {
                FileFullDirectoryRestartInfo
            } else {
                FileFullDirectoryInfo
            };
            self.restart = false;
            // SAFETY: the reopened handle is live and the buffer is writable for its full
            // byte length, 8-byte aligned as FILE_FULL_DIR_INFO requires.
            let ok = unsafe {
                GetFileInformationByHandleEx(
                    self.directory.as_raw_handle() as HANDLE,
                    class,
                    self.buffer.as_mut_ptr().cast(),
                    (self.buffer.len() * 8) as u32,
                )
            };
            if ok == 0 {
                let error = io::Error::last_os_error();
                // A directory without even `.` and `..` (an empty volume root) answers the first
                // query with "file not found".
                if error.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32)
                    || (first && error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32))
                {
                    self.finished = true;
                    return Ok(None);
                }
                return Err(error);
            }
            self.next = Some(0);
        }
    }
}

/// Classifies the open failures that domain code handles as expected outcomes.
pub(crate) fn open_refusal(error: &io::Error) -> Option<OpenRefusal> {
    if let Some(refusal) = error
        .get_ref()
        .and_then(|reason| reason.downcast_ref::<OpenRefusal>())
    {
        return Some(*refusal);
    }
    match error.raw_os_error()? as u32 {
        ERROR_STOPPED_ON_SYMLINK => Some(OpenRefusal::Link),
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Some(OpenRefusal::NotFound),
        ERROR_DIRECTORY => Some(OpenRefusal::NotADirectory),
        _ => None,
    }
}

/// Opens `path` with `options` under `guard`, which replaces any earlier custom flags on the
/// options. Directories open too. With a no-follow guard, a final reparse point is not traversed
/// and a refused one fails with [`OpenRefusal::Link`]. Windows opens never block on special
/// files, and `std` handles are never inherited by child processes.
pub(crate) fn open_guarded(
    options: &mut OpenOptions,
    path: &Path,
    guard: OpenGuard,
) -> io::Result<File> {
    let no_follow = guard == OpenGuard::NoFollowNonBlocking;
    let file = options
        .custom_flags(
            FILE_FLAG_BACKUP_SEMANTICS
                | if no_follow {
                    FILE_FLAG_OPEN_REPARSE_POINT
                } else {
                    0
                },
        )
        .open(path)?;
    if no_follow {
        require_followable(file)
    } else {
        Ok(file)
    }
}

/// Renames `from` in `from_parent` to `to` in `to_parent`, refusing to replace an existing entry.
/// Both names are single components relative to held directories. The rename goes through a
/// handle to `from` opened without traversing reparse points, with POSIX semantics where the
/// filesystem supports them. Transient sharing violations are retried within a bound (DR-12).
pub(crate) fn rename_no_replace(
    from_parent: &File,
    from: &OsStr,
    to_parent: &File,
    to: &OsStr,
) -> io::Result<()> {
    rename(from_parent, from, to_parent, to, false)
}

/// Atomically replaces a core-owned file with a staged sibling. Sharing violations are retried
/// within the same bound as no-replace publication; existing readers without delete sharing
/// keep the old target intact and receive a conflict from the domain caller.
pub(crate) fn rename_replace(
    from_parent: &File,
    from: &OsStr,
    to_parent: &File,
    to: &OsStr,
) -> io::Result<()> {
    rename(from_parent, from, to_parent, to, true)
}

/// One owner for both rename policies, including source-open and rename sharing retries.
fn rename(
    from_parent: &File,
    from: &OsStr,
    to_parent: &File,
    to: &OsStr,
    replace: bool,
) -> io::Result<()> {
    require_component(from)?;
    require_creatable(to)?;
    if replace {
        // NT replacement can report access denied for a target held without delete sharing.
        // Request its required delete access first: the open distinguishes a sharing violation
        // (with the existing bounded retry) from a permissions failure. Release this handle
        // before the non-POSIX replacement, which needs the target's file object to close.
        match open_relative(
            to_parent,
            &Request {
                access: DELETE | FILE_READ_ATTRIBUTES,
                disposition: FILE_OPEN,
                options: 0,
                attributes: 0,
                security: std::ptr::null(),
                name: to,
            },
        ) {
            Ok(target) => drop(target),
            Err(error) if open_refusal(&error) == Some(OpenRefusal::NotFound) => {}
            Err(error) => return Err(error),
        }
    }
    let entry = open_relative(
        from_parent,
        &Request {
            access: DELETE | FILE_READ_ATTRIBUTES,
            disposition: FILE_OPEN,
            options: 0,
            attributes: 0,
            security: std::ptr::null(),
            name: from,
        },
    )?;
    let target: Vec<u16> = to.encode_wide().collect();
    // A directory cannot be renamed while any file inside it is open, which an antivirus scanner
    // or the search indexer does briefly; that refusal is access denied, so it is retried too.
    let directory = entry.metadata()?.is_dir();
    let mut attempt = 0;
    loop {
        let result = match rename_by_handle(&entry, to_parent, &target, true, replace) {
            Err(error) if is_unsupported_class(&error) => {
                rename_by_handle(&entry, to_parent, &target, false, replace)
            }
            result => result,
        };
        match result {
            Err(error)
                if attempt < SHARING_RETRIES
                    && (nt_sharing_violation(&error)
                        || (directory
                            && error.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32))) =>
            {
                attempt += 1;
                std::thread::sleep(sharing_backoff(attempt));
            }
            result => return result,
        }
    }
}

/// One rename through `FileRenameInformationEx` or, when `extended` is false,
/// `FileRenameInformation`, with the requested replacement policy. `NtSetInformationFile`
/// is used because only it honours a `RootDirectory` handle for the target name.
fn rename_by_handle(
    entry: &File,
    to_parent: &File,
    target: &[u16],
    extended: bool,
    replace: bool,
) -> io::Result<()> {
    let header = std::mem::size_of::<FILE_RENAME_INFORMATION>();
    let bytes = header + target.len() * 2;
    let mut buffer = vec![0u64; bytes.div_ceil(8)];
    let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFORMATION>();
    // SAFETY: `buffer` is 8-byte aligned, zeroed and large enough for the header plus the name;
    // the name is copied into the trailing FileName array that the buffer extends.
    unsafe {
        if extended {
            // Settings replacement respects a reader's refusal of delete sharing. POSIX
            // replacement could bypass it, so that flag is used only for no-replace moves.
            (*info).Anonymous.Flags = if replace {
                FILE_RENAME_REPLACE_IF_EXISTS
            } else {
                FILE_RENAME_POSIX_SEMANTICS
            };
        } else {
            (*info).Anonymous.ReplaceIfExists = replace;
        }
        (*info).RootDirectory = to_parent.as_raw_handle() as HANDLE;
        (*info).FileNameLength = (target.len() * 2) as u32;
        std::ptr::copy_nonoverlapping(
            target.as_ptr(),
            std::ptr::addr_of_mut!((*info).FileName).cast::<u16>(),
            target.len(),
        );
    }
    let class = if extended {
        FileRenameInformationEx
    } else {
        FileRenameInformation
    };
    let mut status_block = zeroed_status_block();
    // SAFETY: `entry` holds DELETE access; the buffer is a complete FILE_RENAME_INFORMATION of
    // `bytes` bytes whose RootDirectory handle (`to_parent`) outlives the call.
    let status = unsafe {
        NtSetInformationFile(
            entry.as_raw_handle() as HANDLE,
            &mut status_block,
            buffer.as_ptr().cast(),
            bytes as u32,
            class,
        )
    };
    if status < 0 {
        return Err(status_error(status));
    }
    Ok(())
}
/// Windows has no atomic exchange: a target moves aside to its original slot, then the stage is
/// installed, each by [`rename_no_replace`] (ADR-003, SPEC-008 design §4.5).
pub(crate) const SOURCE_REPLACEMENT: SourceReplacement = SourceReplacement::MoveAsideThenInstall;

/// A directory cannot be renamed while any file inside it is open, so Start fresh closes the
/// data-directory lock first (SPEC-008 design §4.6).
pub(crate) const HELD_DIRECTORY_RENAME: HeldDirectoryRename =
    HeldDirectoryRename::AfterClosingHandles;

/// Whether `error` is a sharing violation: another program holds the entry open without the
/// sharing the operation needs. [`rename_no_replace`] returns it only after its bounded retries.
pub(crate) fn is_sharing_violation(error: &io::Error) -> bool {
    nt_sharing_violation(error)
}

/// Windows has no atomic exchange of two names (ADR-003); proposal application uses
/// [`SOURCE_REPLACEMENT`] instead and never calls this. It always fails with [`Unavailable`]
/// before anything changes.
pub(crate) fn exchange(
    _first_parent: &File,
    _first: &OsStr,
    _second_parent: &File,
    _second: &OsStr,
) -> io::Result<()> {
    Err(Unavailable("Windows has no atomic file exchange.").into_error())
}

/// Makes a held directory's entries durable. Windows cannot flush a directory handle; renames
/// and creations are journaled by NTFS and ReFS, and file contents are flushed per file.
pub(crate) fn sync_directory(_directory: &File) -> io::Result<()> {
    Ok(())
}

/// As [`sync_directory`] for a directory path; the directory is not opened.
pub(crate) fn sync_directory_path(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// Sets the modification time of the file at `path`, following links, through a handle opened
/// only for attribute writes, so a read-only file works too.
pub(crate) fn set_modified_time(path: &Path, time: SystemTime) -> io::Result<()> {
    OpenOptions::new()
        .access_mode(FILE_WRITE_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?
        .set_modified(time)
}

/// Creates a symbolic link at `link` that points to `target`: a directory link when the target
/// (resolved against the link's directory when relative) is a directory. Needs Developer Mode or
/// the symbolic-link privilege. Test fixtures only.
#[cfg(test)]
pub(crate) fn symlink(target: impl AsRef<Path>, link: impl AsRef<Path>) -> io::Result<()> {
    let (target, link) = (target.as_ref(), link.as_ref());
    let resolved = match link.parent() {
        Some(parent) if target.is_relative() => parent.join(target),
        _ => target.to_owned(),
    };
    if resolved.is_dir() {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    }
}

fn set_information<T>(file: &File, class: FILE_INFO_BY_HANDLE_CLASS, value: &T) -> io::Result<()> {
    // SAFETY: `file` owns a live handle and `value` is the exact structure for `class`.
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle() as HANDLE,
            class,
            (value as *const T).cast(),
            std::mem::size_of::<T>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Whether a filesystem rejected an information class it does not implement.
fn is_unsupported_class(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error().map(|code| code as u32),
        Some(ERROR_INVALID_PARAMETER | ERROR_NOT_SUPPORTED)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Residency;
    use std::io::Write;

    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn scratch() -> Scratch {
        let path = std::env::temp_dir().join(format!("peer-windows-fs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        Scratch(path)
    }

    #[test]
    fn held_directories_create_list_rename_and_remove_children() {
        let scratch = scratch();
        let root = open_directory(&scratch.0).expect("open root");
        create_child_directory(&root, OsStr::new("folder"), AccessMode::SHARED_DIRECTORY)
            .expect("create directory");
        let folder = open_child(&root, OsStr::new("folder"), true).expect("open directory");
        let mut file = create_new_child_file(&folder, OsStr::new("a.md"), AccessMode::SHARED_FILE)
            .expect("create file");
        file.write_all(b"bytes").unwrap();
        file.sync_all().unwrap();
        drop(file);
        let mut names = Vec::new();
        let mut entries = read_directory(&folder).expect("enumerate");
        while let Some(entry) = entries.next_entry().expect("next entry") {
            assert_eq!(entry.residency, Residency::Local);
            names.push(entry.name.into_string().unwrap());
        }
        names.sort();
        assert_eq!(names, [".", "..", "a.md"]);
        assert!(
            create_new_child_file(&folder, OsStr::new("a.md"), AccessMode::SHARED_FILE).is_err()
        );
        rename_no_replace(&folder, OsStr::new("a.md"), &root, OsStr::new("b.md")).expect("rename");
        std::fs::write(scratch.0.join("c.md"), b"other").unwrap();
        let refused =
            rename_no_replace(&root, OsStr::new("b.md"), &root, OsStr::new("c.md")).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(scratch.0.join("b.md")).unwrap(), b"bytes");
        assert_eq!(std::fs::read(scratch.0.join("c.md")).unwrap(), b"other");
        assert!(remove_child(&root, OsStr::new("folder"), false).is_err());
        remove_child(&root, OsStr::new("folder"), true).expect("remove directory");
        remove_child(&root, OsStr::new("b.md"), false).expect("remove file");
        assert_eq!(
            open_refusal(&open_child(&root, OsStr::new("b.md"), false).unwrap_err()),
            Some(OpenRefusal::NotFound)
        );
        assert_eq!(
            open_refusal(&open_child(&root, OsStr::new("c.md"), true).unwrap_err()),
            Some(OpenRefusal::NotADirectory)
        );
    }

    #[test]
    fn junctions_and_symbolic_links_are_not_followed() {
        let scratch = scratch();
        std::fs::create_dir(scratch.0.join("target")).unwrap();
        std::fs::write(scratch.0.join("target/secret.md"), b"secret").unwrap();
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(scratch.0.join("junction"))
            .arg(scratch.0.join("target"))
            .output()
            .unwrap();
        assert!(status.status.success(), "{status:?}");
        let root = open_directory(&scratch.0).unwrap();
        for directory in [false, true] {
            let error = open_child(&root, OsStr::new("junction"), directory).unwrap_err();
            assert_eq!(open_refusal(&error), Some(OpenRefusal::Link), "{error:?}");
        }
        assert_eq!(
            open_refusal(&open_directory(&scratch.0.join("junction")).unwrap_err()),
            Some(OpenRefusal::Link)
        );
        if symlink(
            scratch.0.join("target/secret.md"),
            scratch.0.join("link.md"),
        )
        .is_ok()
        {
            // A file link is a link whether a file or a directory was asked for, as on Unix.
            for directory in [false, true] {
                assert_eq!(
                    open_refusal(&open_child(&root, OsStr::new("link.md"), directory).unwrap_err()),
                    Some(OpenRefusal::Link),
                    "{directory}"
                );
            }
            assert_eq!(
                open_refusal(
                    &open_guarded(
                        OpenOptions::new().read(true),
                        &scratch.0.join("link.md"),
                        OpenGuard::NoFollowNonBlocking
                    )
                    .unwrap_err()
                ),
                Some(OpenRefusal::Link)
            );
        }
        // Removing the junction removes the link, never the target's contents.
        remove_child(&root, OsStr::new("junction"), true).unwrap();
        assert!(scratch.0.join("target/secret.md").exists());
    }

    #[test]
    fn a_directory_link_is_removed_as_a_non_directory_entry_like_unlinkat() {
        let scratch = scratch();
        std::fs::create_dir(scratch.0.join("target")).unwrap();
        std::fs::write(scratch.0.join("target/keep.md"), b"keep").unwrap();
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(scratch.0.join("junction"))
            .arg(scratch.0.join("target"))
            .output()
            .unwrap();
        assert!(status.status.success(), "{status:?}");
        let root = open_directory(&scratch.0).unwrap();
        remove_child(&root, OsStr::new("junction"), false).expect("remove the link entry");
        assert!(!scratch.0.join("junction").exists());
        assert!(scratch.0.join("target/keep.md").exists());
        // A real directory is still refused without `directory`.
        assert!(remove_child(&root, OsStr::new("target"), false).is_err());
    }

    #[test]
    fn a_compressed_file_reads_its_bytes() {
        let scratch = scratch();
        let content: Vec<u8> = (0..64 * 1024).map(|index| (index % 251) as u8).collect();
        let path = scratch.0.join("compressed.md");
        std::fs::write(&path, &content).unwrap();
        // `compact /EXE` stores the file through the WOF filter (an IO_REPARSE_TAG_WOF data tag,
        // which the filter hides from queries), so the read goes through the filter.
        let status = std::process::Command::new("compact")
            .args(["/C", "/EXE:XPRESS4K", "/F"])
            .arg(&path)
            .output()
            .unwrap();
        assert!(status.status.success(), "{status:?}");
        let listing = std::process::Command::new("compact")
            .arg("/Q")
            .arg(&path)
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&listing.stdout).contains("1 are compressed"),
            "{listing:?}"
        );
        let root = open_directory(&scratch.0).unwrap();
        let mut file = open_child(&root, OsStr::new("compressed.md"), false).unwrap();
        let mut read = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut read).unwrap();
        assert_eq!(read.len(), content.len());
        assert!(read == content, "the compressed file read different bytes");
    }

    /// SCN-155 and SCN-219 at the platform boundary, with `FILE_ATTRIBUTE_OFFLINE` standing in for
    /// a sync engine's placeholder: enumeration classifies the entry without opening it, and an
    /// open refuses it before requesting data access, also when it became a placeholder after
    /// being listed as local.
    #[test]
    fn placeholders_are_listed_online_only_and_refused_before_data_access() {
        let scratch = scratch();
        std::fs::write(scratch.0.join("local.md"), b"local").unwrap();
        std::fs::write(scratch.0.join("remote.md"), b"remote").unwrap();
        let root = open_directory(&scratch.0).unwrap();
        assert!(crate::platform::fixtures::make_online_only(
            &scratch.0.join("remote.md")
        ));
        let mut listed = Vec::new();
        let mut entries = read_directory(&root).unwrap();
        while let Some(entry) = entries.next_entry().unwrap() {
            listed.push((entry.name.into_string().unwrap(), entry.residency));
        }
        listed.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            listed,
            [
                (".".to_owned(), Residency::Local),
                ("..".to_owned(), Residency::Local),
                ("local.md".to_owned(), Residency::Local),
                ("remote.md".to_owned(), Residency::OnlineOnly),
            ]
        );
        let refused = open_child(&root, OsStr::new("remote.md"), false).unwrap_err();
        assert_eq!(open_refusal(&refused), Some(OpenRefusal::OnlineOnly));
        assert!(crate::platform::is_online_only(&refused));
        // Attributes stay readable, and a local sibling reads through the reopened handle.
        assert!(open_child_metadata(&root, OsStr::new("remote.md")).is_ok());
        let mut read = Vec::new();
        std::io::Read::read_to_end(
            &mut open_child(&root, OsStr::new("local.md"), false).unwrap(),
            &mut read,
        )
        .unwrap();
        assert_eq!(read, b"local");
        // A local directory is opened as one, and a file still is not a directory.
        std::fs::create_dir(scratch.0.join("folder")).unwrap();
        assert!(open_child(&root, OsStr::new("folder"), true).is_ok());
        assert_eq!(
            open_refusal(&open_child(&root, OsStr::new("local.md"), true).unwrap_err()),
            Some(OpenRefusal::NotADirectory)
        );
    }

    #[test]
    fn names_that_escape_one_component_are_refused() {
        let scratch = scratch();
        std::fs::create_dir(scratch.0.join("inner")).unwrap();
        std::fs::write(scratch.0.join("inner/file.md"), b"x").unwrap();
        let root = open_directory(&scratch.0).unwrap();
        for name in [r"inner\file.md", "inner/file.md", "..", "file.md:stream"] {
            assert_eq!(
                open_child(&root, OsStr::new(name), false)
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::InvalidInput,
                "{name}"
            );
        }
        assert!(
            create_new_child_file(&root, OsStr::new("CON.md"), AccessMode::SHARED_FILE).is_err()
        );
        assert!(
            create_child_directory(&root, OsStr::new("trailing."), AccessMode::SHARED_DIRECTORY)
                .is_err()
        );
    }

    #[test]
    fn exchange_is_unavailable_with_a_reason() {
        let scratch = scratch();
        let root = open_directory(&scratch.0).unwrap();
        let error = exchange(&root, OsStr::new("a"), &root, OsStr::new("b")).unwrap_err();
        assert!(crate::platform::unavailable_reason(&error).is_some());
    }

    #[test]
    fn short_aliases_are_refused_while_long_names_and_hard_links_keep_their_identity() {
        use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
        let scratch = scratch();
        let long = scratch.0.join("A long document filename.md");
        std::fs::write(&long, b"# Long name\n").unwrap();
        let wide = wide_path(long.as_os_str());
        let mut buffer = vec![0u16; 32_768];
        // SAFETY: the NUL-terminated input and writable buffer live for the duration of the call.
        let length =
            unsafe { GetShortPathNameW(wide.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32) }
                as usize;
        assert!(
            length > 0 && length < buffer.len(),
            "query the fixture's short name: {}",
            io::Error::last_os_error()
        );
        let short = OsString::from_wide(&buffer[..length]);
        let alias = Path::new(&short).file_name().unwrap();
        assert_ne!(
            alias,
            long.file_name().unwrap(),
            "the test volume must support 8.3 alias creation"
        );
        let root = open_directory(&scratch.0).unwrap();
        let long_file = open_child(&root, long.file_name().unwrap(), false).unwrap();
        let direct_alias = File::open(scratch.0.join(alias)).unwrap();
        assert_eq!(
            crate::platform::file_index(&long_file).unwrap(),
            crate::platform::file_index(&direct_alias).unwrap()
        );
        drop(direct_alias);
        let refused = open_child(&root, alias, false).unwrap_err();
        assert_eq!(open_refusal(&refused), Some(OpenRefusal::ShortNameAlias));
        assert_eq!(
            open_refusal(&open_child_metadata(&root, alias).unwrap_err()),
            Some(OpenRefusal::ShortNameAlias)
        );
        let relative = crate::spec_path::SpecPath::name(alias.to_str().unwrap()).unwrap();
        assert!(matches!(
            crate::files::open_relative(&root, &relative, false),
            Err(crate::WorkbenchError::InvalidInput(_))
        ));
        assert_eq!(
            crate::platform::canonicalize(&scratch.0.join(alias)).unwrap(),
            crate::platform::canonicalize(&long).unwrap()
        );
        assert!(open_child(&root, OsStr::new("a LONG document FILENAME.md"), false).is_ok());
        std::fs::hard_link(&long, scratch.0.join("Another long name.md")).unwrap();
        let linked = open_child(&root, OsStr::new("Another long name.md"), false).unwrap();
        assert_eq!(
            crate::platform::file_index(&long_file).unwrap(),
            crate::platform::file_index(&linked).unwrap()
        );
        std::fs::write(scratch.0.join("literal~1.md"), b"literal").unwrap();
        assert!(open_child(&root, OsStr::new("literal~1.md"), false).is_ok());
        let inventory =
            crate::files::inventory_with_cancellation(&root, &crate::Cancellation::new()).unwrap();
        assert!(inventory.warnings.is_empty(), "{:?}", inventory.warnings);
        assert_eq!(inventory.files.len(), 3);
    }
}
