//! Owner-only DACLs behind [`AccessMode`] (design §4.4, §4.6; T1.9).
//!
//! An owner-only mode (no group or other bits) becomes a *protected* DACL with a single allow
//! entry for the current user; the owner's read, write and execute bits select its rights (see
//! `owner_rights`), and the owner can always read and change the DACL.
//! Directories pass the entry on to everything created inside them, so files the core creates in
//! an owner-only directory are owner-only too. Any other mode leaves the inherited DACL in place.
use crate::platform::AccessMode;
use crate::platform::windows::names::require_component;
use crate::platform::windows::nt::{Request, open_relative};
use std::ffi::OsStr;
use std::fs::{DirBuilder, File, Metadata};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use windows_sys::Wdk::Storage::FileSystem::{FILE_NON_DIRECTORY_FILE, FILE_OPEN};
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    GetNamedSecurityInfoW, SE_FILE_OBJECT, SetNamedSecurityInfoW, SetSecurityInfo,
};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_REVISION, AddAccessAllowedAceEx,
    CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetLengthSid,
    GetTokenInformation, InitializeAcl, InitializeSecurityDescriptor, OBJECT_INHERIT_ACE,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SE_DACL_PROTECTED,
    SECURITY_DESCRIPTOR, SetSecurityDescriptorControl, SetSecurityDescriptorDacl, TOKEN_QUERY,
    TOKEN_USER, TokenUser, UNPROTECTED_DACL_SECURITY_INFORMATION,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_DELETE_CHILD, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
    FILE_READ_ATTRIBUTES, FILE_WRITE_ATTRIBUTES, READ_CONTROL, SYNCHRONIZE, WRITE_DAC,
};
use windows_sys::Win32::System::SystemServices::{
    ACCESS_ALLOWED_ACE_TYPE, SECURITY_DESCRIPTOR_REVISION,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// The access directories created by this builder receive. Windows: a no-op; callers narrow an
/// owner-only directory after creating it with [`set_access_mode`].
pub(crate) fn create_directory_with(
    builder: &mut DirBuilder,
    _mode: AccessMode,
) -> &mut DirBuilder {
    builder
}

/// The access an existing entry grants, to carry over to a replacement. Windows: the access a
/// replacement inherits from its directory; an explicit DACL is not carried over.
pub(crate) fn access_mode(metadata: &Metadata) -> AccessMode {
    if metadata.is_dir() {
        AccessMode::SHARED_DIRECTORY
    } else {
        AccessMode::SHARED_FILE
    }
}

/// Whether anyone may execute the entry. Windows has no executable permission bit, so this is
/// always false; whether a file runs depends on its extension.
pub(crate) fn is_executable(_metadata: &Metadata) -> bool {
    false
}

/// Whether anyone other than the current user is allowed any access to the entry at `path`: a
/// missing (null) DACL, or any allow entry for another account (including SYSTEM and
/// Administrators that a profile folder normally grants).
pub(crate) fn grants_group_or_other(path: &Path) -> io::Result<bool> {
    let user = current_user()?;
    let descriptor = NamedDescriptor::read(path)?;
    let Some(acl) = descriptor.dacl() else {
        return Ok(true);
    };
    for entry in allow_entries(acl)? {
        // SAFETY: both SIDs are valid for the duration of the call: `user` owns its buffer and
        // the entry's SID lies inside the descriptor that `descriptor` keeps allocated.
        if unsafe { EqualSid(user.sid(), entry.sid) } == 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Replaces the access of the entry at `path`, following links. An owner-only mode installs a
/// protected owner-only DACL (propagated to inheriting children); any other mode removes the
/// protection and leaves only inherited entries.
pub(crate) fn set_access_mode(path: &Path, mode: AccessMode) -> io::Result<()> {
    let directory = std::fs::metadata(path)?.is_dir();
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let (acl, information) = if mode.is_owner_only() {
        (
            OwnerOnlyAcl::new(mode, directory)?,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
        )
    } else {
        (
            OwnerOnlyAcl::empty()?,
            DACL_SECURITY_INFORMATION | UNPROTECTED_DACL_SECURITY_INFORMATION,
        )
    };
    // SAFETY: `wide` is a NUL-terminated path; `acl` is an initialized ACL that outlives the call;
    // the owner, group and SACL pointers are null because they are not being set.
    let status = unsafe {
        SetNamedSecurityInfoW(
            wide.as_ptr(),
            SE_FILE_OBJECT,
            information,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            acl.as_ptr(),
            std::ptr::null(),
        )
    };
    win32(status)
}

/// Lets the owner remove the entries of the directory at `path`. Windows: nothing to change. The
/// read-only attribute does not block removal (POSIX deletion with
/// `FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE`, as `std::fs::remove_dir_all` and
/// `remove_child` use), and a file another program holds open without delete sharing blocks it
/// until that program closes the file, which no change of access can lift.
pub(crate) fn allow_owner_removal(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// Replaces the access of an open file. An owner-only mode installs a protected owner-only DACL
/// through the handle; any other mode keeps the access the file inherited when it was created.
pub(crate) fn set_file_access_mode(file: &File, mode: AccessMode) -> io::Result<()> {
    if !mode.is_owner_only() {
        return Ok(());
    }
    let acl = OwnerOnlyAcl::new(mode, file.metadata()?.is_dir())?;
    // SAFETY: `file` owns a live handle opened with WRITE_DAC by the creating functions; `acl` is
    // an initialized ACL that outlives the call; unused descriptor parts are null.
    let status = unsafe {
        SetSecurityInfo(
            file.as_raw_handle() as HANDLE,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            acl.as_ptr(),
            std::ptr::null(),
        )
    };
    win32(status)
}

/// Makes the file `name`, just moved into the held directory `parent`, take the access that
/// `parent` passes on to new entries. NTFS keeps the inherited entries a file had in its old
/// directory across a rename, so a file staged in an owner-only directory would otherwise stay
/// owner-only after it is installed. Any explicit entries are dropped and the DACL is unprotected,
/// so the system recomputes the inherited entries from `parent`.
pub(crate) fn inherit_access(parent: &File, name: &OsStr) -> io::Result<()> {
    require_component(name)?;
    let entry = open_relative(
        parent,
        &Request {
            access: READ_CONTROL | WRITE_DAC,
            disposition: FILE_OPEN,
            options: FILE_NON_DIRECTORY_FILE,
            attributes: 0,
            security: std::ptr::null(),
            name,
        },
    )?;
    let acl = OwnerOnlyAcl::empty()?;
    // SAFETY: `entry` owns a live handle opened with WRITE_DAC; `acl` is an initialized empty ACL
    // that outlives the call; unused descriptor parts are null.
    let status = unsafe {
        SetSecurityInfo(
            entry.as_raw_handle() as HANDLE,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | UNPROTECTED_DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            acl.as_ptr(),
            std::ptr::null(),
        )
    };
    win32(status)
}

/// The rights the owner-only entry grants for `mode`. As on Unix, removing an entry depends on
/// write access to its directory (`FILE_DELETE_CHILD`); `DELETE` on the entry itself comes only
/// with its own write bit. The owner can always read and change the DACL and attributes.
fn owner_rights(mode: AccessMode, directory: bool) -> u32 {
    let mut rights =
        READ_CONTROL | WRITE_DAC | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES | SYNCHRONIZE;
    if mode.0 & 0o400 != 0 {
        rights |= FILE_GENERIC_READ;
    }
    if mode.0 & 0o200 != 0 {
        rights |= FILE_GENERIC_WRITE | DELETE;
        if directory {
            rights |= FILE_DELETE_CHILD;
        }
    }
    if mode.0 & 0o100 != 0 {
        rights |= FILE_GENERIC_EXECUTE;
    }
    rights
}

#[cfg(test)]
/// The owner permission bits an owner-only entry's rights represent (inverse of
/// [`owner_rights`] for the data rights).
pub(in crate::platform::windows) fn owner_bits(rights: u32) -> u32 {
    use windows_sys::Win32::Storage::FileSystem::{FILE_EXECUTE, FILE_READ_DATA, FILE_WRITE_DATA};
    let mut bits = 0;
    if rights & FILE_READ_DATA != 0 {
        bits |= 0o400;
    }
    if rights & FILE_WRITE_DATA != 0 {
        bits |= 0o200;
    }
    if rights & FILE_EXECUTE != 0 {
        bits |= 0o100;
    }
    bits
}

/// The current process user's SID, copied from its token.
pub(in crate::platform::windows) struct UserSid(Vec<u64>);

impl UserSid {
    pub(in crate::platform::windows) fn sid(&self) -> PSID {
        // SAFETY: the buffer holds a TOKEN_USER whose SID pointer refers into the same buffer.
        unsafe { (*self.0.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    }
}

pub(in crate::platform::windows) fn current_user() -> io::Result<UserSid> {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: GetCurrentProcess returns a pseudo-handle; on success `token` is a fresh handle.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the token handle is fresh and owned only here.
    let token = unsafe { OwnedHandle::from_raw_handle(token as _) };
    let mut length = 0u32;
    // SAFETY: a size query with a null buffer only writes the required length.
    unsafe {
        GetTokenInformation(
            token.as_raw_handle() as HANDLE,
            TokenUser,
            std::ptr::null_mut(),
            0,
            &mut length,
        )
    };
    let mut buffer = vec![0u64; (length as usize).div_ceil(8)];
    // SAFETY: `buffer` is 8-byte aligned and at least `length` bytes long.
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle() as HANDLE,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            length,
            &mut length,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(UserSid(buffer))
}

/// An ACL in an owned, aligned buffer: one allow entry for the current user, or none.
pub(in crate::platform::windows) struct OwnerOnlyAcl {
    buffer: Vec<u64>,
    _user: Option<UserSid>,
}

impl OwnerOnlyAcl {
    pub(in crate::platform::windows) fn new(mode: AccessMode, directory: bool) -> io::Result<Self> {
        let user = current_user()?;
        // SAFETY: `user.sid()` is a valid SID inside `user`'s buffer.
        let sid_length = unsafe { GetLengthSid(user.sid()) } as usize;
        let length = std::mem::size_of::<ACL>() + std::mem::size_of::<ACCESS_ALLOWED_ACE>()
            - std::mem::size_of::<u32>()
            + sid_length;
        let mut acl = Self {
            buffer: vec![0u64; length.div_ceil(8)],
            _user: None,
        };
        acl.initialize(length)?;
        let inheritance = if directory {
            OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE
        } else {
            0
        };
        // SAFETY: the ACL was initialized with room for exactly this one entry and the SID is
        // valid; both buffers outlive the call.
        if unsafe {
            AddAccessAllowedAceEx(
                acl.buffer.as_mut_ptr().cast(),
                ACL_REVISION,
                inheritance,
                owner_rights(mode, directory),
                user.sid(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        acl._user = Some(user);
        Ok(acl)
    }

    /// An ACL without entries, for removing protection so only inherited entries remain.
    fn empty() -> io::Result<Self> {
        let length = std::mem::size_of::<ACL>();
        let mut acl = Self {
            buffer: vec![0u64; length.div_ceil(8)],
            _user: None,
        };
        acl.initialize(length)?;
        Ok(acl)
    }

    fn initialize(&mut self, length: usize) -> io::Result<()> {
        // SAFETY: the buffer is 8-byte aligned and at least `length` bytes long.
        if unsafe { InitializeAcl(self.buffer.as_mut_ptr().cast(), length as u32, ACL_REVISION) }
            == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(in crate::platform::windows) fn as_ptr(&self) -> *const ACL {
        self.buffer.as_ptr().cast()
    }
}

/// An absolute security descriptor with a protected owner-only DACL, for entries created with
/// `NtCreateFile` or `CreateFileW`. It must outlive the create call that references it.
pub(in crate::platform::windows) struct OwnerOnlyDescriptor {
    descriptor: Box<SECURITY_DESCRIPTOR>,
    _acl: OwnerOnlyAcl,
}

impl OwnerOnlyDescriptor {
    /// The descriptor for an owner-only `mode`, or `None` when the entry should inherit.
    pub(in crate::platform::windows) fn for_mode(
        mode: AccessMode,
        directory: bool,
    ) -> io::Result<Option<Self>> {
        if !mode.is_owner_only() {
            return Ok(None);
        }
        let acl = OwnerOnlyAcl::new(mode, directory)?;
        // SAFETY: SECURITY_DESCRIPTOR is plain data; InitializeSecurityDescriptor sets it up.
        let mut descriptor: Box<SECURITY_DESCRIPTOR> = Box::new(unsafe { std::mem::zeroed() });
        let pointer: PSECURITY_DESCRIPTOR = (&mut *descriptor as *mut SECURITY_DESCRIPTOR).cast();
        // SAFETY: `pointer` refers to the boxed descriptor, whose address is stable; the ACL
        // buffer is kept alive alongside it in the returned value.
        let ok = unsafe {
            InitializeSecurityDescriptor(pointer, SECURITY_DESCRIPTOR_REVISION) != 0
                && SetSecurityDescriptorDacl(pointer, 1, acl.as_ptr(), 0) != 0
                && SetSecurityDescriptorControl(pointer, SE_DACL_PROTECTED, SE_DACL_PROTECTED) != 0
        };
        if !ok {
            return Err(io::Error::last_os_error());
        }
        Ok(Some(Self {
            descriptor,
            _acl: acl,
        }))
    }

    pub(in crate::platform::windows) fn as_ptr(&self) -> *const core::ffi::c_void {
        (&*self.descriptor as *const SECURITY_DESCRIPTOR).cast()
    }
}

/// A security descriptor read by path; freed with `LocalFree`.
pub(in crate::platform::windows) struct NamedDescriptor {
    descriptor: PSECURITY_DESCRIPTOR,
    dacl: *mut ACL,
}

impl NamedDescriptor {
    pub(in crate::platform::windows) fn read(path: &Path) -> io::Result<Self> {
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: `wide` is NUL-terminated; on success the descriptor is allocated by the system
        // and freed exactly once in Drop; `dacl` points into it.
        let status = unsafe {
            GetNamedSecurityInfoW(
                wide.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut dacl,
                std::ptr::null_mut(),
                &mut descriptor,
            )
        };
        win32(status)?;
        Ok(Self { descriptor, dacl })
    }

    /// The DACL, or `None` when the entry has a null DACL (everyone has full access).
    pub(in crate::platform::windows) fn dacl(&self) -> Option<*const ACL> {
        (!self.dacl.is_null()).then_some(self.dacl.cast_const())
    }

    /// Whether the DACL is protected from inheritance.
    #[cfg(test)]
    pub(in crate::platform::windows) fn is_protected(&self) -> io::Result<bool> {
        use windows_sys::Win32::Security::GetSecurityDescriptorControl;
        let mut control = 0u16;
        let mut revision = 0u32;
        // SAFETY: the descriptor is live until Drop; both outputs are writable locals.
        if unsafe { GetSecurityDescriptorControl(self.descriptor, &mut control, &mut revision) }
            == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(control & SE_DACL_PROTECTED != 0)
    }
}

impl Drop for NamedDescriptor {
    fn drop(&mut self) {
        // SAFETY: the descriptor was allocated by GetNamedSecurityInfoW and is freed once.
        unsafe { LocalFree(self.descriptor) };
    }
}

/// One allow entry of a DACL: its rights and SID (valid while the ACL's buffer lives).
pub(in crate::platform::windows) struct AllowEntry {
    #[cfg(test)]
    pub rights: u32,
    pub sid: PSID,
}

/// The access-allowed entries of `acl`; other entry types are skipped.
pub(in crate::platform::windows) fn allow_entries(acl: *const ACL) -> io::Result<Vec<AllowEntry>> {
    // SAFETY: `acl` points to a valid ACL owned by the caller for this call's duration.
    let count = unsafe { (*acl).AceCount };
    let mut entries = Vec::new();
    for index in 0..u32::from(count) {
        let mut entry: *mut core::ffi::c_void = std::ptr::null_mut();
        // SAFETY: `index` is below the ACL's entry count; GetAce returns a pointer into the ACL.
        if unsafe { GetAce(acl, index, &mut entry) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: every ACE starts with an ACE_HEADER.
        let header = unsafe { *entry.cast::<ACE_HEADER>() };
        if u32::from(header.AceType) != ACCESS_ALLOWED_ACE_TYPE {
            continue;
        }
        let allowed = entry.cast::<ACCESS_ALLOWED_ACE>();
        entries.push(AllowEntry {
            // SAFETY: the header identified an ACCESS_ALLOWED_ACE inside the live ACL.
            #[cfg(test)]
            rights: unsafe { (*allowed).Mask },
            // SAFETY: the header identified an ACCESS_ALLOWED_ACE inside the live ACL, whose SID
            // starts at SidStart; only its address is taken.
            sid: unsafe { std::ptr::addr_of_mut!((*allowed).SidStart) }.cast(),
        });
    }
    Ok(entries)
}

fn win32(status: u32) -> io::Result<()> {
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    Ok(())
}
