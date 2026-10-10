//! Windows Credential Manager items for secrets the core keeps outside its data directory
//! (SPEC-009 ADR-002): one generic credential per target name, persisted for the current user on
//! this computer (`CRED_PERSIST_LOCAL_MACHINE`, not roaming) and protected by DPAPI for that user.
//! Any process of the same user can read the item; the core claims nothing stronger.
//!
//! Safety contract of the FFI below: every pointer passed to `CredWriteW`, `CredReadW` and
//! `CredDeleteW` points to memory this function owns for the whole call (a NUL-terminated UTF-16
//! target name and, for writes, the caller's secret slice, which the API only reads). A
//! `CREDENTIALW` that `CredReadW` returns is read only within its blob size, wiped and released
//! with `CredFree` exactly once, on every path, before the function returns.
use crate::platform::CredentialStoreError;
use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Foundation::ERROR_NOT_FOUND;
use windows_sys::Win32::Security::Credentials::{
    CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
    CredDeleteW, CredFree, CredReadW, CredWriteW,
};

/// The UTF-16, NUL-terminated form of `target`; refuses an interior NUL, which would silently
/// name another item.
fn wide_target(target: &str) -> Result<Vec<u16>, CredentialStoreError> {
    if target.is_empty() || target.contains('\0') {
        return Err(CredentialStoreError::InvalidTarget);
    }
    Ok(OsStr::new(target)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect())
}

fn is_not_found(error: &io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_NOT_FOUND as i32)
}

/// Creates or replaces the generic credential `target` with `secret`.
pub(crate) fn credential_write(target: &str, secret: &[u8]) -> Result<(), CredentialStoreError> {
    let limit = CRED_MAX_CREDENTIAL_BLOB_SIZE as usize;
    if secret.len() > limit {
        return Err(CredentialStoreError::TooLarge {
            length: secret.len(),
            limit,
        });
    }
    let mut name = wide_target(target)?;
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: name.as_mut_ptr(),
        // Bounded by CRED_MAX_CREDENTIAL_BLOB_SIZE above, so it fits in u32.
        CredentialBlobSize: secret.len() as u32,
        // CredWriteW only reads the blob; the field is `*mut` in the C declaration.
        CredentialBlob: secret.as_ptr().cast_mut(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..CREDENTIALW::default()
    };
    // SAFETY: `credential` and the target name and blob it points to are alive and unmodified for
    // the whole call; every other pointer field is null, which CredWriteW accepts.
    if unsafe { CredWriteW(&credential, 0) } == 0 {
        return Err(CredentialStoreError::Os(io::Error::last_os_error()));
    }
    Ok(())
}

/// The secret stored under `target`, or `None` when no such item exists.
pub(crate) fn credential_read(target: &str) -> Result<Option<Vec<u8>>, CredentialStoreError> {
    let name = wide_target(target)?;
    let mut credential: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: `name` is NUL-terminated and alive for the call; `credential` is a valid out
    // pointer that CredReadW sets only on success.
    if unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) } == 0 {
        let error = io::Error::last_os_error();
        return if is_not_found(&error) {
            Ok(None)
        } else {
            Err(CredentialStoreError::Os(error))
        };
    }
    if credential.is_null() {
        return Err(CredentialStoreError::Os(io::Error::other(
            "CredReadW reported success without a credential",
        )));
    }
    // SAFETY: CredReadW succeeded, so `credential` points to a CREDENTIALW the system allocated,
    // whose blob holds `CredentialBlobSize` readable and writable bytes (or is null when empty).
    // The blob is copied, then wiped, and the allocation is released once with CredFree; nothing
    // reads it afterwards.
    let secret = unsafe {
        let item = &*credential;
        let length = item.CredentialBlobSize as usize;
        let secret = if item.CredentialBlob.is_null() || length == 0 {
            Vec::new()
        } else {
            let secret = std::slice::from_raw_parts(item.CredentialBlob, length).to_vec();
            std::ptr::write_bytes(item.CredentialBlob, 0, length);
            secret
        };
        CredFree(credential.cast());
        secret
    };
    Ok(Some(secret))
}

/// Deletes the generic credential `target`. Returns whether an item existed.
pub(crate) fn credential_delete(target: &str) -> Result<bool, CredentialStoreError> {
    let name = wide_target(target)?;
    // SAFETY: `name` is NUL-terminated and alive for the call.
    if unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
        let error = io::Error::last_os_error();
        return if is_not_found(&error) {
            Ok(false)
        } else {
            Err(CredentialStoreError::Os(error))
        };
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deletes the test item when the test ends, also on failure.
    struct DeleteOnDrop(String);

    impl Drop for DeleteOnDrop {
        fn drop(&mut self) {
            // A uniquely named test item; a failed delete leaves one item behind and the
            // assertions already reported the cause.
            let _cleanup = credential_delete(&self.0);
        }
    }

    #[test]
    fn a_generic_credential_is_written_read_replaced_and_deleted() {
        let target = format!("PeerSpec/test/{}", uuid::Uuid::new_v4());
        let _cleanup = DeleteOnDrop(target.clone());
        assert!(matches!(credential_read(&target), Ok(None)));
        assert!(matches!(credential_delete(&target), Ok(false)));

        credential_write(&target, b"first secret").unwrap();
        assert_eq!(
            credential_read(&target).unwrap().as_deref(),
            Some(&b"first secret"[..])
        );
        let largest = vec![0x5a; CRED_MAX_CREDENTIAL_BLOB_SIZE as usize];
        credential_write(&target, &largest).unwrap();
        assert_eq!(credential_read(&target).unwrap(), Some(largest));

        assert!(credential_delete(&target).unwrap());
        assert!(matches!(credential_read(&target), Ok(None)));
        assert!(matches!(credential_delete(&target), Ok(false)));
    }

    #[test]
    fn oversize_secrets_and_invalid_targets_are_refused_before_the_call() {
        let target = format!("PeerSpec/test/{}", uuid::Uuid::new_v4());
        let oversize = vec![0; CRED_MAX_CREDENTIAL_BLOB_SIZE as usize + 1];
        assert!(matches!(
            credential_write(&target, &oversize),
            Err(CredentialStoreError::TooLarge { .. })
        ));
        assert!(matches!(credential_read(&target), Ok(None)));
        for invalid in ["", "PeerSpec/test/\0other"] {
            assert!(matches!(
                credential_read(invalid),
                Err(CredentialStoreError::InvalidTarget)
            ));
        }
    }
}
