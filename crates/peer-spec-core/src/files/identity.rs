//! Durable object identities, read through held descriptors or handles rather than mount-local
//! device numbers (SPEC-008 design §4.2).
//!
//! Recorded formats: `macos-v1:<volume-uuid>:<file-id>` (unchanged) and
//! `windows-v1:<volume-serial-hex16>:<file-id-hex32>`. Every format parses on every target, and
//! values of different formats never compare equal.
use crate::WorkbenchError;
use crate::platform::{self, IdentityUnavailable, ObjectIdentity};
use std::fs::File;

/// A persistent volume and file identity used to verify source ownership.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum RecordedIdentity {
    /// `macos-v1`: volume UUID and persistent 64-bit object ID.
    Stable { volume: uuid::Uuid, file_id: u64 },
    /// `windows-v1`: volume serial number and 128-bit file ID of the opened handle.
    Windows { volume_serial: u64, file_id: u128 },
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
        let lower_hex = |value: &str, length: usize| {
            value.len() == length
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        };
        match parts.as_slice() {
            ["macos-v1", volume, file_id] if lower_hex(volume, 32) => {
                if let (Ok(volume), Some(file_id)) =
                    (uuid::Uuid::parse_str(volume), number(file_id))
                    && !volume.is_nil()
                    && file_id != 0
                {
                    return Ok(Self::Stable { volume, file_id });
                }
            }
            ["windows-v1", volume, file_id] if lower_hex(volume, 16) && lower_hex(file_id, 32) => {
                if let (Ok(volume_serial), Ok(file_id)) = (
                    u64::from_str_radix(volume, 16),
                    u128::from_str_radix(file_id, 16),
                ) && volume_serial != 0
                    && file_id != 0
                {
                    return Ok(Self::Windows {
                        volume_serial,
                        file_id,
                    });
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

    /// The recorded form of an identity the platform read.
    fn from_platform(identity: ObjectIdentity) -> Self {
        match identity {
            ObjectIdentity::Macos { volume, file_id } => Self::Stable {
                volume: uuid::Uuid::from_bytes(volume),
                file_id,
            },
            ObjectIdentity::Windows {
                volume_serial,
                file_id,
            } => Self::Windows {
                volume_serial,
                file_id,
            },
        }
    }
}

impl std::fmt::Display for RecordedIdentity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stable { volume, file_id } => {
                write!(formatter, "macos-v1:{}:{file_id}", volume.simple())
            }
            Self::Windows {
                volume_serial,
                file_id,
            } => write!(formatter, "windows-v1:{volume_serial:016x}:{file_id:032x}"),
        }
    }
}

/// Reads the durable identity of an open file or directory in its recorded format.
pub(crate) fn read(file: &File) -> Result<String, WorkbenchError> {
    match platform::object_identity(file) {
        Ok(identity) => Ok(RecordedIdentity::from_platform(identity).to_string()),
        Err(IdentityUnavailable::Query(error)) => Err(WorkbenchError::Unavailable(format!(
            "The filesystem could not provide a persistent volume/object identity: {error}."
        ))),
        Err(IdentityUnavailable::Unsupported(reason)) => {
            Err(WorkbenchError::Unavailable(reason.into()))
        }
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

    #[test]
    fn platform_identities_are_recorded_in_their_own_versioned_format() {
        let macos = RecordedIdentity::from_platform(ObjectIdentity::Macos {
            volume: [
                0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0, 0, 1, 2, 3, 4, 5, 6, 7,
            ],
            file_id: 42,
        });
        assert_eq!(
            macos.to_string(),
            "macos-v1:123456789abcdef00001020304050607:42"
        );
        let windows = RecordedIdentity::from_platform(ObjectIdentity::Windows {
            volume_serial: 0x1234_abcd,
            file_id: 0x0102_0304_0506_0708_090a_0b0c_0d0e_0f10,
        });
        assert_eq!(
            windows.to_string(),
            "windows-v1:000000001234abcd:0102030405060708090a0b0c0d0e0f10"
        );
        assert_eq!(
            RecordedIdentity::parse(&windows.to_string()).unwrap(),
            windows
        );
        assert_ne!(macos.to_string(), windows.to_string());
        for malformed in [
            "windows-v1:1234abcd:0102030405060708090a0b0c0d0e0f10",
            "windows-v1:000000001234ABCD:0102030405060708090a0b0c0d0e0f10",
            "windows-v1:0000000000000000:0102030405060708090a0b0c0d0e0f10",
            "windows-v1:000000001234abcd:00000000000000000000000000000000",
            "windows-v1:000000001234abcd:42",
        ] {
            assert!(RecordedIdentity::parse(malformed).is_err(), "{malformed}");
        }
    }
}
