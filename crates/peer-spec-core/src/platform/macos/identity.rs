//! Durable object identities from `fgetattrlist`: the volume UUID and persistent 64-bit object ID.
use crate::platform::{IdentityUnavailable, ObjectIdentity};
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;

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

/// Reads the volume UUID and persistent 64-bit object ID of an open file through its held
/// descriptor rather than mount-local device numbers. A volume that does not advertise
/// persistent 64-bit object IDs is [`IdentityUnavailable::Unsupported`]. This is the `macos-v1`
/// identity source.
pub(crate) fn object_identity(file: &File) -> Result<ObjectIdentity, IdentityUnavailable> {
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
        return Err(IdentityUnavailable::Query(io::Error::last_os_error()));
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
        return Err(IdentityUnavailable::Query(io::Error::last_os_error()));
    }
    validated(&object, &volume)
}

fn validated(
    object: &ObjectAttributes,
    volume: &VolumeAttributes,
) -> Result<ObjectIdentity, IdentityUnavailable> {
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
        return Err(IdentityUnavailable::Unsupported(
            "This filesystem did not return a valid volume UUID and persistent 64-bit object identity.",
        ));
    }
    Ok(ObjectIdentity::Macos {
        volume: volume.uuid,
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
            validated(&object, &volume).unwrap(),
            ObjectIdentity::Macos {
                volume: [1; 16],
                file_id: 17
            }
        );
        volume.capabilities.valid[0] = 0;
        assert!(validated(&object, &volume).is_err());
        volume.capabilities.valid[0] = capabilities;
        volume.uuid = [0; 16];
        assert!(validated(&object, &volume).is_err());
        volume.uuid = [1; 16];
        object.length = 24;
        assert!(validated(&object, &volume).is_err());
    }
}
