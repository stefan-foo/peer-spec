//! Durable macOS object identities, read through held descriptors rather than mount-local device numbers.
use crate::WorkbenchError;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;

/// A versioned persistent object key or legacy evidence that only the one-time migration may verify.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum RecordedIdentity {
    Stable { volume: uuid::Uuid, file_id: u64 },
    Legacy { device: u64, inode: u64 },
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
            [device, inode] => {
                if let (Some(device), Some(inode)) = (number(device), number(inode)) {
                    return Ok(Self::Legacy { device, inode });
                }
            }
            _ => {}
        }
        Err(WorkbenchError::RecoveryRequired(
            "A retained filesystem identity has an unsupported or malformed format.".into(),
        ))
    }

    /// Legacy numbers never grant runtime source access, even when a current path happens to match.
    pub(crate) fn require_stable(value: &str) -> Result<Self, WorkbenchError> {
        match Self::parse(value)? {
            value @ Self::Stable { .. } => Ok(value),
            Self::Legacy { .. } => Err(WorkbenchError::Unavailable(
                "The legacy folder identity could not be verified against a persistent volume identity. Saved history is retained; the current folder can be added separately.".into(),
            )),
        }
    }

    /// Preserves only the full old authority check; paths and inode-only matches are insufficient.
    pub(crate) fn verify_for_migration(
        &self,
        file: &File,
    ) -> Result<Option<String>, WorkbenchError> {
        match self {
            Self::Legacy { device, inode } => {
                let metadata = file.metadata()?;
                if metadata.dev() != *device || metadata.ino() != *inode {
                    return Ok(None);
                }
            }
            Self::Stable { .. } => {}
        }
        let current = read(file)?;
        if matches!(self, Self::Stable { .. }) && self.to_string() != current {
            return Ok(None);
        }
        Ok(Some(current))
    }
}

impl std::fmt::Display for RecordedIdentity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stable { volume, file_id } => {
                write!(formatter, "macos-v1:{}:{file_id}", volume.simple())
            }
            Self::Legacy { device, inode } => write!(formatter, "{device}:{inode}"),
        }
    }
}

/// Exact Darwin attribute layout for RETURNED_ATTRS followed by FILEID (four-byte attribute packing).
#[repr(C)]
struct ObjectAttributes {
    length: u32,
    returned: libc::attribute_set_t,
    file_id: u64,
}

/// Exact Darwin attribute layout for RETURNED_ATTRS, volume capabilities and volume UUID.
#[repr(C)]
struct VolumeAttributes {
    length: u32,
    returned: libc::attribute_set_t,
    capabilities: libc::vol_capabilities_attr_t,
    uuid: [u8; 16],
}

fn empty_attributes() -> libc::attribute_set_t {
    libc::attribute_set_t {
        commonattr: 0,
        volattr: 0,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    }
}

fn request(commonattr: u32, volattr: u32) -> libc::attrlist {
    libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr,
        volattr,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    }
}

pub(crate) fn read(file: &File) -> Result<String, WorkbenchError> {
    let mut object = ObjectAttributes {
        length: 0,
        returned: empty_attributes(),
        file_id: 0,
    };
    let mut object_request = request(libc::ATTR_CMN_RETURNED_ATTRS | libc::ATTR_CMN_FILEID, 0);
    // SAFETY: file owns the live FD. Both outputs are initialized, correctly aligned C-layout
    // buffers for the exact requested Darwin attributes; lengths and returned masks are checked below.
    let status = unsafe {
        libc::fgetattrlist(
            file.as_raw_fd(),
            (&mut object_request as *mut libc::attrlist).cast(),
            (&mut object as *mut ObjectAttributes).cast(),
            std::mem::size_of::<ObjectAttributes>(),
            libc::FSOPT_REPORT_FULLSIZE,
        )
    };
    if status != 0 {
        return Err(attribute_error());
    }
    let mut volume = VolumeAttributes {
        length: 0,
        returned: empty_attributes(),
        capabilities: libc::vol_capabilities_attr_t {
            capabilities: [0; 4],
            valid: [0; 4],
        },
        uuid: [0; 16],
    };
    let mut volume_request = request(
        libc::ATTR_CMN_RETURNED_ATTRS,
        libc::ATTR_VOL_INFO | libc::ATTR_VOL_CAPABILITIES | libc::ATTR_VOL_UUID,
    );
    // SAFETY: the same held FD anchors the volume query; the initialized output matches the
    // fixed attribute order. No returned pointer, offset or kernel-provided size is dereferenced.
    let status = unsafe {
        libc::fgetattrlist(
            file.as_raw_fd(),
            (&mut volume_request as *mut libc::attrlist).cast(),
            (&mut volume as *mut VolumeAttributes).cast(),
            std::mem::size_of::<VolumeAttributes>(),
            libc::FSOPT_REPORT_FULLSIZE,
        )
    };
    if status != 0 {
        return Err(attribute_error());
    }
    validated(&object, &volume).map(|identity| identity.to_string())
}

fn attribute_error() -> WorkbenchError {
    WorkbenchError::Unavailable(format!(
        "The filesystem could not provide a persistent volume/object identity: {}.",
        std::io::Error::last_os_error()
    ))
}

fn validated(
    object: &ObjectAttributes,
    volume: &VolumeAttributes,
) -> Result<RecordedIdentity, WorkbenchError> {
    let required = libc::VOL_CAP_FMT_PERSISTENTOBJECTIDS | libc::VOL_CAP_FMT_64BIT_OBJECT_IDS;
    let format = libc::VOL_CAPABILITIES_FORMAT;
    if object.length as usize != std::mem::size_of::<ObjectAttributes>()
        || volume.length as usize != std::mem::size_of::<VolumeAttributes>()
        || object.returned.commonattr & libc::ATTR_CMN_FILEID == 0
        || volume.returned.volattr & (libc::ATTR_VOL_CAPABILITIES | libc::ATTR_VOL_UUID)
            != libc::ATTR_VOL_CAPABILITIES | libc::ATTR_VOL_UUID
        || volume.capabilities.valid[format] & required != required
        || volume.capabilities.capabilities[format] & required != required
        || object.file_id == 0
        || volume.uuid == [0; 16]
    {
        return Err(WorkbenchError::Unavailable(
            "This filesystem did not return a valid volume UUID and persistent 64-bit object identity.".into(),
        ));
    }
    Ok(RecordedIdentity::Stable {
        volume: uuid::Uuid::from_bytes(volume.uuid),
        file_id: object.file_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_or_unsupported_attribute_evidence_cannot_become_a_durable_identity() {
        let mut object = ObjectAttributes {
            length: 32,
            returned: empty_attributes(),
            file_id: 17,
        };
        object.returned.commonattr = libc::ATTR_CMN_RETURNED_ATTRS | libc::ATTR_CMN_FILEID;
        let mut volume = VolumeAttributes {
            length: 72,
            returned: empty_attributes(),
            capabilities: libc::vol_capabilities_attr_t {
                capabilities: [0; 4],
                valid: [0; 4],
            },
            uuid: [1; 16],
        };
        volume.returned.volattr = libc::ATTR_VOL_CAPABILITIES | libc::ATTR_VOL_UUID;
        let capabilities =
            libc::VOL_CAP_FMT_PERSISTENTOBJECTIDS | libc::VOL_CAP_FMT_64BIT_OBJECT_IDS;
        volume.capabilities.valid[0] = capabilities;
        volume.capabilities.capabilities[0] = capabilities;
        assert_eq!(
            validated(&object, &volume).unwrap().to_string(),
            "macos-v1:01010101010101010101010101010101:17"
        );
        volume.capabilities.valid[0] = 0;
        assert!(validated(&object, &volume).is_err());
        volume.capabilities.valid[0] = capabilities;
        volume.uuid = [0; 16];
        assert!(validated(&object, &volume).is_err());
        volume.uuid = [1; 16];
        object.length = 24;
        assert!(validated(&object, &volume).is_err());
        assert!(RecordedIdentity::parse("macos-v1:bad:17").is_err());
        assert!(RecordedIdentity::parse("12:+17").is_err());
        assert!(RecordedIdentity::parse("012:17").is_err());
        assert!(RecordedIdentity::parse("macos-v1:01010101010101010101010101010101:017").is_err());
        assert!(RecordedIdentity::require_stable("12:17").is_err());
    }
}
