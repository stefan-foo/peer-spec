//! Key pins, the user key file layout and the key file's round trip.
use super::*;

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

/// A fresh data directory, removed when the test ends (also on failure).
struct ScratchDirectory(std::path::PathBuf);

impl ScratchDirectory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("peer-user-key-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for ScratchDirectory {
    fn drop(&mut self) {
        // Cleanup of a uniquely named test directory; the assertions already reported a cause.
        let _cleanup = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_user_key_round_trips_through_an_owner_only_file_in_the_data_directory() {
    let directory = ScratchDirectory::new();
    assert!(DeviceIdentity::load(&directory.0).unwrap().is_none());
    let created = DeviceIdentity::load_or_create(&directory.0).unwrap();
    let file = directory.0.join(USER_KEY_FILE);
    assert_eq!(
        crate::platform::fixtures::access_mode(&file),
        crate::platform::AccessMode::OWNER_READ_WRITE
    );
    let loaded = DeviceIdentity::load(&directory.0).unwrap().unwrap();
    assert_eq!(loaded.pin(), created.pin());
    assert_eq!(loaded.certificate(), created.certificate());
    assert_eq!(
        DeviceIdentity::load_or_create(&directory.0).unwrap().pin(),
        created.pin()
    );
    assert!(DeviceIdentity::delete(&directory.0).unwrap());
    assert!(DeviceIdentity::load(&directory.0).unwrap().is_none());
    assert!(!DeviceIdentity::delete(&directory.0).unwrap());
}

/// An empty directory a provider sandbox left at the key's name holds no identity: it is removed
/// and the key created in its place. A directory with contents is refused and kept.
#[test]
fn an_empty_directory_at_the_key_name_is_replaced_by_the_key() {
    let directory = ScratchDirectory::new();
    let file = directory.0.join(USER_KEY_FILE);
    std::fs::create_dir(&file).unwrap();
    assert!(DeviceIdentity::load(&directory.0).unwrap().is_none());
    std::fs::create_dir(&file).unwrap();
    let created = DeviceIdentity::load_or_create(&directory.0).unwrap();
    assert!(file.is_file());
    assert_eq!(
        DeviceIdentity::load(&directory.0).unwrap().unwrap().pin(),
        created.pin()
    );

    let occupied = ScratchDirectory::new();
    let file = occupied.0.join(USER_KEY_FILE);
    std::fs::create_dir(&file).unwrap();
    std::fs::write(file.join("kept"), b"kept").unwrap();
    assert!(matches!(
        DeviceIdentity::load_or_create(&occupied.0),
        Err(IdentityError::File(
            crate::WorkbenchError::RecoveryRequired(_)
        ))
    ));
    assert_eq!(std::fs::read(file.join("kept")).unwrap(), b"kept");
}

#[test]
fn a_copied_key_file_is_the_same_identity_elsewhere() {
    let first = ScratchDirectory::new();
    let second = ScratchDirectory::new();
    let created = DeviceIdentity::load_or_create(&first.0).unwrap();
    std::fs::copy(first.0.join(USER_KEY_FILE), second.0.join(USER_KEY_FILE)).unwrap();
    assert_eq!(
        DeviceIdentity::load_or_create(&second.0).unwrap().pin(),
        created.pin()
    );
}

#[test]
fn concurrent_first_use_settles_on_one_key() {
    let directory = ScratchDirectory::new();
    let path = std::sync::Arc::new(directory.0.clone());
    let creators: Vec<_> = (0..4)
        .map(|_| {
            let path = std::sync::Arc::clone(&path);
            std::thread::spawn(move || DeviceIdentity::load_or_create(&path).unwrap().pin())
        })
        .collect();
    let pins: Vec<KeyPin> = creators.into_iter().map(|c| c.join().unwrap()).collect();
    let stored = DeviceIdentity::load(&directory.0).unwrap().unwrap().pin();
    assert!(
        pins.iter().all(|pin| *pin == stored),
        "{pins:?} vs {stored:?}"
    );
    assert_eq!(std::fs::read_dir(&directory.0).unwrap().count(), 1);
}

#[test]
fn a_damaged_or_oversized_key_file_is_refused_and_kept() {
    let directory = ScratchDirectory::new();
    let file = directory.0.join(USER_KEY_FILE);
    for damaged in [
        vec![],
        vec![1, 0, 0],
        vec![0; (USER_KEY_FILE_LIMIT + 1) as usize],
    ] {
        std::fs::write(&file, &damaged).unwrap();
        assert!(matches!(
            DeviceIdentity::load_or_create(&directory.0),
            Err(IdentityError::StoredIdentityCorrupt)
        ));
        assert_eq!(
            std::fs::read(&file).unwrap(),
            damaged,
            "never repaired silently"
        );
    }
}
