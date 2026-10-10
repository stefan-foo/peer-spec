//! Keychain items for secrets the core keeps outside its data directory (SPEC-009 ADR-002).
//!
//! Not implemented yet: the macOS Keychain route (SPEC-009 P0, proof matrix rows 2 to 4) needs
//! its own decision on `security-framework` or hand-written Security framework calls and on
//! sharing one item between the native app and the Tauri app (REQ-074.5). Until then every call
//! reports [`CredentialStoreError::Unavailable`], so hosting and joining show a visible reason
//! instead of keeping a key anywhere else.
use crate::platform::CredentialStoreError;

const REASON: &str = "The macOS Keychain device identity is not implemented yet.";

pub(crate) fn credential_write(_target: &str, _secret: &[u8]) -> Result<(), CredentialStoreError> {
    Err(CredentialStoreError::Unavailable(REASON))
}

pub(crate) fn credential_read(_target: &str) -> Result<Option<Vec<u8>>, CredentialStoreError> {
    Err(CredentialStoreError::Unavailable(REASON))
}

pub(crate) fn credential_delete(_target: &str) -> Result<bool, CredentialStoreError> {
    Err(CredentialStoreError::Unavailable(REASON))
}
