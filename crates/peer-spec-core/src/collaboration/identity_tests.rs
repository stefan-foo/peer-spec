//! Key pins, the credential-store item layout and the device identity's store round trip.
use super::*;
use crate::platform::{HOST_OS, HostOs};

#[test]
fn a_pin_is_the_sha256_of_the_certificate_public_key_in_lowercase_hex() {
    let identity = DeviceIdentity::ephemeral();
    let parsed = ParsedCertificate::try_from(identity.certificate()).unwrap();
    let spki = parsed.subject_public_key_info();
    let expected = ring::digest::digest(&ring::digest::SHA256, spki.as_ref());
    assert_eq!(identity.pin().as_bytes().as_slice(), expected.as_ref());
    assert_eq!(
        KeyPin::of_certificate(identity.certificate()),
        Ok(identity.pin())
    );

    let text = identity.pin().to_string();
    assert_eq!(text.len(), 64);
    assert!(
        text.bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    );
    assert_eq!(KeyPin::parse(&text), Ok(identity.pin()));
    assert!(KeyPin::parse(&text.to_uppercase()).is_err());
}

#[test]
fn a_fingerprint_groups_the_pin_by_four_characters() {
    let pin = KeyPin::from([0xab; 32]);
    let fingerprint = pin.fingerprint();
    assert_eq!(fingerprint.len(), 64 + 15);
    assert!(fingerprint.starts_with("abab abab abab "));
    assert_eq!(fingerprint.replace(' ', ""), pin.to_string());
}

#[test]
fn generated_identities_are_p256_and_distinct() {
    let first = DeviceIdentity::ephemeral();
    let second = DeviceIdentity::ephemeral();
    assert_ne!(first.pin(), second.pin());
    assert!(
        first
            .certified_key()
            .key
            .choose_scheme(&[SignatureScheme::ECDSA_NISTP256_SHA256])
            .is_some()
    );
    assert!(!format!("{first:?}").contains("key"));
}

#[test]
fn a_stored_item_round_trips_and_damaged_items_are_refused() {
    let (identity, item) = DeviceIdentity::generate().unwrap();
    let loaded = DeviceIdentity::from_item(&item).unwrap();
    assert_eq!(loaded.pin(), identity.pin());
    assert_eq!(loaded.certificate(), identity.certificate());

    let mut other_version = item.to_vec();
    other_version[0] = 2;
    let mut trailing = item.to_vec();
    trailing.push(0);
    let truncated = &item[..item.len() - 1];
    for damaged in [
        &other_version[..],
        &trailing[..],
        truncated,
        &[][..],
        &[1, 0, 0][..],
    ] {
        assert!(matches!(
            DeviceIdentity::from_item(damaged),
            Err(IdentityError::StoredIdentityCorrupt)
        ));
    }
}

#[test]
fn a_certificate_that_does_not_carry_the_stored_key_is_refused() {
    let (_, first) = DeviceIdentity::generate().unwrap();
    let (_, second) = DeviceIdentity::generate().unwrap();
    let (first_key, _) = decode_item(&first).unwrap();
    let (_, second_certificate) = decode_item(&second).unwrap();
    let mixed = encode_item(first_key, second_certificate).unwrap();
    assert!(matches!(
        DeviceIdentity::from_item(&mixed),
        Err(IdentityError::StoredIdentityCorrupt)
    ));
}

#[test]
fn namespaces_differ_per_installation_and_name_no_path() {
    let first = IdentityNamespace::for_installation(
        crate::collaboration::protocol::scalar::WireUuid(uuid::Uuid::new_v4()),
    );
    let second = IdentityNamespace::for_installation(
        crate::collaboration::protocol::scalar::WireUuid(uuid::Uuid::new_v4()),
    );
    assert_ne!(first, second);
    let target = first.credential_target();
    assert!(target.starts_with("PeerSpec/lan-device-identity/v1/"));
    assert!(!target.contains("Users"));
    assert_eq!(target.len(), "PeerSpec/lan-device-identity/v1/".len() + 36);
}

/// Deletes the test's credential item when the test ends, also on failure.
struct DeleteOnDrop(IdentityNamespace);

impl Drop for DeleteOnDrop {
    fn drop(&mut self) {
        // Cleanup of a uniquely named test item; a failure here leaves one item behind and the
        // assertions above already reported the cause.
        let _cleanup = DeviceIdentity::delete(&self.0);
    }
}

#[test]
fn the_identity_round_trips_through_the_os_credential_store() {
    let namespace = IdentityNamespace::for_installation(
        crate::collaboration::protocol::scalar::WireUuid(uuid::Uuid::new_v4()),
    );
    let cleanup = DeleteOnDrop(namespace.clone());
    match HOST_OS {
        HostOs::Windows => {
            assert!(DeviceIdentity::load(&namespace).unwrap().is_none());
            let created = DeviceIdentity::load_or_create(&namespace).unwrap();
            let loaded = DeviceIdentity::load(&namespace).unwrap().unwrap();
            assert_eq!(loaded.pin(), created.pin());
            assert_eq!(loaded.certificate(), created.certificate());
            assert_eq!(
                DeviceIdentity::load_or_create(&namespace).unwrap().pin(),
                created.pin()
            );
            assert!(DeviceIdentity::delete(&namespace).unwrap());
            assert!(DeviceIdentity::load(&namespace).unwrap().is_none());
            assert!(!DeviceIdentity::delete(&namespace).unwrap());
        }
        HostOs::Macos | HostOs::Linux => {
            assert!(matches!(
                DeviceIdentity::load_or_create(&namespace),
                Err(IdentityError::CredentialStoreUnavailable { .. })
            ));
        }
    }
    drop(cleanup);
}
