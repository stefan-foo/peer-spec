//! Durable macOS object identities, read through held descriptors rather than mount-local device numbers.
use crate::WorkbenchError;
use crate::platform::{self, IdentityUnavailable};
use std::fs::File;

/// A persistent macOS volume and file identity used to verify source ownership.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum RecordedIdentity {
    Stable { volume: uuid::Uuid, file_id: u64 },
}

impl RecordedIdentity {
    pub(crate) fn parse(value: &str) -> Result<Self, WorkbenchError> {
        let parts: Vec<_> = value.split(':').collect();
        let number = |value: &str| {
            if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            value
                .parse::<u64>()
                .ok()
                .filter(|parsed| parsed.to_string() == value)
        };
        match parts.as_slice() {
            ["macos-v1", volume, file_id]
                if volume.len() == 32
                    && volume
                        .bytes()
                        .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()) =>
            {
                if let (Ok(volume), Some(file_id)) =
                    (uuid::Uuid::parse_str(volume), number(file_id))
                    && !volume.is_nil()
                    && file_id != 0
                {
                    return Ok(Self::Stable { volume, file_id });
                }
            }
            _ => {}
        }
        Err(WorkbenchError::RecoveryRequired(
            "A retained filesystem identity has an unsupported or malformed format.".into(),
        ))
    }

    /// Only persistent volume identities can authorize source access.
    pub(crate) fn require_stable(value: &str) -> Result<Self, WorkbenchError> {
        Self::parse(value)
    }
}

impl std::fmt::Display for RecordedIdentity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stable { volume, file_id } => {
                write!(formatter, "macos-v1:{}:{file_id}", volume.simple())
            }
        }
    }
}

/// Reads the durable identity of an open file or directory in its recorded format.
pub(crate) fn read(file: &File) -> Result<String, WorkbenchError> {
    match platform::object_identity(file) {
        Ok(identity) => Ok(RecordedIdentity::Stable {
            volume: uuid::Uuid::from_bytes(identity.volume),
            file_id: identity.file_id,
        }
        .to_string()),
        Err(IdentityUnavailable::Query(error)) => Err(WorkbenchError::Unavailable(format!(
            "The filesystem could not provide a persistent volume/object identity: {error}."
        ))),
        Err(IdentityUnavailable::Unsupported) => Err(WorkbenchError::Unavailable(
            "This filesystem did not return a valid volume UUID and persistent 64-bit object identity.".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_identities_keep_the_macos_v1_format_and_refuse_malformed_values() {
        let identity = RecordedIdentity::Stable {
            volume: uuid::Uuid::from_bytes([1; 16]),
            file_id: 17,
        };
        assert_eq!(
            identity.to_string(),
            "macos-v1:01010101010101010101010101010101:17"
        );
        assert_eq!(
            RecordedIdentity::parse(&identity.to_string()).unwrap(),
            identity
        );
        assert!(RecordedIdentity::parse("macos-v1:bad:17").is_err());
        assert!(RecordedIdentity::parse("12:+17").is_err());
        assert!(RecordedIdentity::parse("012:17").is_err());
        assert!(RecordedIdentity::parse("macos-v1:01010101010101010101010101010101:017").is_err());
        assert!(RecordedIdentity::require_stable("12:17").is_err());
    }
}
