//! Commitment and comparison-code golden vectors (computed independently with Python's `hmac`
//! and `hashlib`), reveal checks and code formatting.
use super::*;
use crate::collaboration::protocol::scalar::WireUuid;

fn transcript() -> PairingTranscript {
    PairingTranscript {
        session_id: WireUuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
        authority_epoch: WireUuid::parse("00000000-0000-4000-8000-000000000002").unwrap(),
        mode: JoinMode::Secured,
        host: KeyPin::from([0x11; 32]),
        guest: KeyPin::from([0x22; 32]),
        guest_nonce: Nonce([0x33; NONCE_BYTES]),
        host_nonce: Nonce([0x44; NONCE_BYTES]),
    }
}

fn exporter() -> PairingExporter {
    let mut bytes = [0; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = index as u8;
    }
    PairingExporter(bytes)
}

#[test]
fn comparison_code_matches_the_golden_vector() {
    let code = transcript().comparison_code(&exporter());
    assert_eq!(code, ComparisonCode(189_091));
    assert_eq!(code.to_string(), "189 091");
}

#[test]
fn every_transcript_part_changes_the_code() {
    let base = transcript().comparison_code(&exporter());
    let mut open = transcript();
    open.mode = JoinMode::Open;
    let mut swapped = transcript();
    std::mem::swap(&mut swapped.host, &mut swapped.guest);
    let mut nonce = transcript();
    nonce.host_nonce = Nonce([0x45; NONCE_BYTES]);
    for changed in [open, swapped, nonce] {
        assert_ne!(changed.comparison_code(&exporter()), base);
    }
    let mut other_exporter = exporter();
    other_exporter.0[31] ^= 1;
    assert_ne!(transcript().comparison_code(&other_exporter), base);
}

#[test]
fn commitment_matches_the_golden_vector_and_checks_the_reveal() {
    let nonce = Nonce([0x33; NONCE_BYTES]);
    let commitment = NonceCommitment::of(&nonce);
    assert_eq!(
        crate::collaboration::protocol::scalar::Sha256Digest(commitment.0).to_string(),
        "23b8c105b8097195dcca47bb3966f3af43f1cfb16ced3a924c3f741e4745fb03"
    );
    assert_eq!(commitment.verify_reveal(&nonce), Ok(()));
    assert_eq!(
        commitment.verify_reveal(&Nonce([0x34; NONCE_BYTES])),
        Err(PairingError::RevealMismatch)
    );
}

#[test]
fn codes_are_six_digits_with_leading_zeros_and_redacted_in_debug() {
    assert_eq!(ComparisonCode(5).to_string(), "000 005");
    assert_eq!(ComparisonCode(12_345).to_string(), "012 345");
    assert_eq!(
        format!("{:?}", ComparisonCode(12_345)),
        "ComparisonCode(..)"
    );
    assert_eq!(format!("{:?}", exporter()), "PairingExporter(..)");
    assert_eq!(format!("{:?}", Nonce([1; NONCE_BYTES])), "Nonce(..)");
}

#[test]
fn random_nonces_differ_and_modes_have_exact_names() {
    assert_ne!(Nonce::random().unwrap(), Nonce::random().unwrap());
    for mode in [JoinMode::Secured, JoinMode::Open] {
        assert_eq!(JoinMode::from_name(mode.as_str()), Some(mode));
    }
    assert_eq!(JoinMode::from_name("Secured"), None);
    assert_eq!(JoinMode::default(), JoinMode::Secured);
}
