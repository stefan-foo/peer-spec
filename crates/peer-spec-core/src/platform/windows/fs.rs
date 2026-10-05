//! Handle-relative entries of held directories: opens that refuse reparse points, exclusive
//! creation, removal, handle-based enumeration, guarded opens, renames and durability.
//!
//! Durability differs from Unix: Windows cannot flush a directory, so [`sync_directory`] is a
//! no-op and callers rely on `FlushFileBuffers` of each file (`File::sync_all`) plus the
//! filesystem's own metadata journaling (design §4.4).
use crate::platform::windows::access::{OwnerOnlyDescriptor, wide_path};
use crate::platform::windows::names::{require_component, require_creatable};
use crate::platform::windows::nt::{
    Request, SHARING_RETRIES, is_sharing_violation as nt_sharing_violation, open_relative,
    require_followable, sharing_backoff, status_error,
};
use crate::platform::{
    AccessMode, FileCreation, HeldDirectoryRename, OpenGuard, OpenRefusal, SourceReplacement,
    Unavailable,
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
    FILE_RENAME_POSIX_SEMANTICS, FileRenameInformation, FileRenameInformationEx,
    NtSetInformationFile,
};
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_DIRECTORY, ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER,
    ERROR_NO_MORE_FILES, ERROR_NOT_SUPPORTED, ERROR_PATH_NOT_FOUND, ERROR_STOPPED_ON_SYMLINK,
    GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateFileW, DELETE, FILE_ATTRIBUTE_NORMAL, FILE_DISPOSITION_FLAG_DELETE,
    FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
    FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_FULL_DIR_INFO, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
    FILE_INFO_BY_HANDLE_CLASS, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_WRITE_ATTRIBUTES, FileDispositionInfo,
    FileDispositionInfoEx, FileFullDirectoryInfo, FileFullDirectoryRestartInfo,
    GetFileInformationByHandleEx, OPEN_ALWAYS, READ_CONTROL, SetFileInformationByHandle, WRITE_DAC,
};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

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
/// without traversing a reparse point. `directory` also refuses a non-directory entry.
pub(crate) fn open_child(parent: &File, name: &str, directory: bool) -> io::Result<File> {
    let name = OsStr::new(name);
    require_component(name)?;
    require_followable(open_relative(
        parent,
        &Request {
            access: FILE_GENERIC_READ,
            disposition: FILE_OPEN,
            options: if directory { FILE_DIRECTORY_FILE } else { 0 },
            attributes: 0,
            security: std::ptr::null(),
            name,
        },
    )?)
}

/// Removes one named entry of a held directory: a file, or an empty directory when `directory`.
/// Never recursive; a non-empty directory or a changed entry type fails. A reparse point is
/// removed itself, never its target. The read-only attribute does not block removal, and the
/// name disappears at once even while other handles with delete sharing stay open.
pub(crate) fn remove_child(parent: &File, name: &OsStr, directory: bool) -> io::Result<()> {
    require_component(name)?;
    let entry = open_relative(
        parent,
        &Request {
            access: DELETE | FILE_READ_ATTRIBUTES,
            disposition: FILE_OPEN,
            options: if directory {
                FILE_DIRECTORY_FILE
            } else {
                FILE_NON_DIRECTORY_FILE
            },
            attributes: 0,
            security: std::ptr::null(),
            name,
        },
    )?;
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
    /// The next entry name, including `.` and `..`, or `None` at the end of the directory.
    /// Names keep any unpaired UTF-16 surrogate; converting them to `String` fails.
    pub(crate) fn next_name(&mut self) -> io::Result<Option<OsString>> {
        loop {
            if let Some(offset) = self.next {
                let base = self.buffer.as_ptr().cast::<u8>();
                // SAFETY: `offset` came from the system's NextEntryOffset chain inside the filled
                // buffer; every entry is a FILE_FULL_DIR_INFO followed by its name.
                let (next, name) = unsafe {
                    let entry = base.add(offset).cast::<FILE_FULL_DIR_INFO>();
                    let next = std::ptr::addr_of!((*entry).NextEntryOffset).read_unaligned();
                    let length = std::ptr::addr_of!((*entry).FileNameLength).read_unaligned();
                    let name = std::ptr::addr_of!((*entry).FileName).cast::<u16>();
                    let units = std::slice::from_raw_parts(name, length as usize / 2);
                    (next, OsString::from_wide(units))
                };
                self.next = (next != 0).then(|| offset + next as usize);
                return Ok(Some(name));
            }
            if self.finished {
                return Ok(None);
            }
            let class = if self.restart {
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
                if error.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) {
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
    require_component(from)?;
    require_creatable(to)?;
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
        let result = match rename_by_handle(&entry, to_parent, &target, true) {
            Err(error) if is_unsupported_class(&error) => {
                rename_by_handle(&entry, to_parent, &target, false)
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

/// One rename through `FileRenameInformationEx` (POSIX semantics, never replacing) or, when
/// `extended` is false, `FileRenameInformation` with `ReplaceIfExists` false. `NtSetInformationFile`
/// is used because only it honours a `RootDirectory` handle for the target name.
fn rename_by_handle(
    entry: &File,
    to_parent: &File,
    target: &[u16],
    extended: bool,
) -> io::Result<()> {
    let header = std::mem::size_of::<FILE_RENAME_INFORMATION>();
    let bytes = header + target.len() * 2;
    let mut buffer = vec![0u64; bytes.div_ceil(8)];
    let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFORMATION>();
    // SAFETY: `buffer` is 8-byte aligned, zeroed and large enough for the header plus the name;
    // the name is copied into the trailing FileName array that the buffer extends.
    unsafe {
        if extended {
            (*info).Anonymous.Flags = FILE_RENAME_POSIX_SEMANTICS;
        } else {
            (*info).Anonymous.ReplaceIfExists = false;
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
    // SAFETY: IO_STATUS_BLOCK is plain data for which zero bytes are valid.
    let mut status_block: IO_STATUS_BLOCK = unsafe { std::mem::zeroed() };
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
/// the symbolic-link privilege.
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
        let folder = open_child(&root, "folder", true).expect("open directory");
        let mut file = create_new_child_file(&folder, OsStr::new("a.md"), AccessMode::SHARED_FILE)
            .expect("create file");
        file.write_all(b"bytes").unwrap();
        file.sync_all().unwrap();
        drop(file);
        let mut names = Vec::new();
        let mut entries = read_directory(&folder).expect("enumerate");
        while let Some(name) = entries.next_name().expect("next name") {
            names.push(name.into_string().unwrap());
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
            open_refusal(&open_child(&root, "b.md", false).unwrap_err()),
            Some(OpenRefusal::NotFound)
        );
        assert_eq!(
            open_refusal(&open_child(&root, "c.md", true).unwrap_err()),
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
            let error = open_child(&root, "junction", directory).unwrap_err();
            assert_eq!(open_refusal(&error), Some(OpenRefusal::Link), "{error:?}");
            assert_eq!(open_refusal(&error), Some(OpenRefusal::Link));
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
            assert_eq!(
                open_refusal(&open_child(&root, "link.md", false).unwrap_err()),
                Some(OpenRefusal::Link)
            );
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
    fn names_that_escape_one_component_are_refused() {
        let scratch = scratch();
        std::fs::create_dir(scratch.0.join("inner")).unwrap();
        std::fs::write(scratch.0.join("inner/file.md"), b"x").unwrap();
        let root = open_directory(&scratch.0).unwrap();
        for name in [r"inner\file.md", "inner/file.md", "..", "file.md:stream"] {
            assert_eq!(
                open_child(&root, name, false).unwrap_err().kind(),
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
}
