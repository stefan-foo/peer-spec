//! `windows-v1` durable identities from the opened handle (design §4.2, DR-14) and their
//! admission: only local NTFS and ReFS volumes that support open-by-file-ID qualify.
use crate::platform::windows::metadata::query;
use crate::platform::{IdentityUnavailable, ObjectIdentity};
use std::fs::File;
use std::io;
use std::os::windows::io::AsRawHandle;
use windows_sys::Wdk::Storage::FileSystem::{
    FileFsDeviceInformation, NtQueryVolumeInformationFile,
};
use windows_sys::Wdk::System::SystemServices::{FILE_FS_DEVICE_INFORMATION, FILE_REMOTE_DEVICE};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ID_INFO, FileIdInfo, GetVolumeInformationByHandleW,
};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;
use windows_sys::Win32::System::SystemServices::FILE_SUPPORTS_OPEN_BY_FILE_ID;

/// Reads the volume serial number and 128-bit file ID of an open file or directory from its
/// handle, after checking that its volume is admitted: local (not a network redirector) and NTFS
/// or ReFS with open-by-file-ID. Any other volume is [`IdentityUnavailable::Unsupported`] with a
/// reason, so source access on it is refused rather than tracked by an unstable identity.
pub(crate) fn object_identity(file: &File) -> Result<ObjectIdentity, IdentityUnavailable> {
    if is_remote(file).map_err(IdentityUnavailable::Query)? {
        return Err(IdentityUnavailable::Unsupported(
            "This folder is on a network volume. Peer Spec tracks source files only on local NTFS or ReFS volumes.",
        ));
    }
    let (name, flags) = volume_information(file).map_err(IdentityUnavailable::Query)?;
    admitted(&name, flags)?;
    let info: FILE_ID_INFO = query(file, FileIdInfo).map_err(IdentityUnavailable::Query)?;
    validated(info.VolumeSerialNumber, info.FileId.Identifier)
}

/// Whether the filesystem name and flags admit durable identities.
fn admitted(name: &str, flags: u32) -> Result<(), IdentityUnavailable> {
    if !(name == "NTFS" || name == "ReFS") {
        return Err(IdentityUnavailable::Unsupported(
            "This volume's filesystem (for example FAT or exFAT) has no durable file identities. Peer Spec tracks source files only on local NTFS or ReFS volumes.",
        ));
    }
    if flags & FILE_SUPPORTS_OPEN_BY_FILE_ID == 0 {
        return Err(IdentityUnavailable::Unsupported(
            "This volume does not support opening files by ID, so it has no durable file identities.",
        ));
    }
    Ok(())
}

fn validated(volume_serial: u64, file_id: [u8; 16]) -> Result<ObjectIdentity, IdentityUnavailable> {
    let file_id = u128::from_le_bytes(file_id);
    if volume_serial == 0 || file_id == 0 || file_id == u128::MAX {
        return Err(IdentityUnavailable::Unsupported(
            "This volume did not return a valid volume serial number and file ID.",
        ));
    }
    Ok(ObjectIdentity::Windows {
        volume_serial,
        file_id,
    })
}

/// The volume's filesystem name and flags, from the handle.
fn volume_information(file: &File) -> io::Result<(String, u32)> {
    let mut name = [0u16; 261];
    let mut flags = 0u32;
    // SAFETY: `file` owns a live handle; the name buffer and flags are writable locals whose
    // sizes are passed; the volume-name and serial outputs are not requested.
    let ok = unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle() as HANDLE,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut flags,
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let length = name
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(name.len());
    Ok((String::from_utf16_lossy(&name[..length]), flags))
}

/// Whether the handle's device is a network redirector (`FILE_REMOTE_DEVICE`).
fn is_remote(file: &File) -> io::Result<bool> {
    // SAFETY: both structures are plain data for which zero bytes are valid.
    let mut device: FILE_FS_DEVICE_INFORMATION = unsafe { std::mem::zeroed() };
    let mut status_block: IO_STATUS_BLOCK = unsafe { std::mem::zeroed() };
    // SAFETY: `file` owns a live handle; `device` is writable storage of the passed size for the
    // FileFsDeviceInformation class.
    let status = unsafe {
        NtQueryVolumeInformationFile(
            file.as_raw_handle() as HANDLE,
            &mut status_block,
            (&mut device as *mut FILE_FS_DEVICE_INFORMATION).cast(),
            std::mem::size_of::<FILE_FS_DEVICE_INFORMATION>() as u32,
            FileFsDeviceInformation,
        )
    };
    if status < 0 {
        return Err(crate::platform::windows::nt::status_error(status));
    }
    Ok(device.Characteristics & FILE_REMOTE_DEVICE != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ntfs_and_refs_with_open_by_id_are_admitted() {
        assert!(admitted("NTFS", FILE_SUPPORTS_OPEN_BY_FILE_ID).is_ok());
        assert!(admitted("ReFS", FILE_SUPPORTS_OPEN_BY_FILE_ID).is_ok());
        assert!(admitted("NTFS", 0).is_err());
        for name in ["FAT32", "exFAT", "FAT", "UDF", ""] {
            assert!(
                admitted(name, FILE_SUPPORTS_OPEN_BY_FILE_ID).is_err(),
                "{name}"
            );
        }
    }

    #[test]
    fn zero_or_invalid_identities_are_refused() {
        assert_eq!(
            validated(7, 17u128.to_le_bytes()).unwrap(),
            ObjectIdentity::Windows {
                volume_serial: 7,
                file_id: 17
            }
        );
        assert!(validated(0, 17u128.to_le_bytes()).is_err());
        assert!(validated(7, [0; 16]).is_err());
        assert!(validated(7, [0xff; 16]).is_err());
    }

    #[test]
    fn a_local_ntfs_directory_has_a_stable_identity() {
        let file = crate::platform::open_directory(&std::env::temp_dir()).unwrap();
        let first = object_identity(&file).unwrap();
        let again =
            object_identity(&crate::platform::open_directory(&std::env::temp_dir()).unwrap())
                .unwrap();
        assert_eq!(first, again);
    }
}
