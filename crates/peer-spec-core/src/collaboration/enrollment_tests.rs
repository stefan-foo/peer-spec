//! Pairing message tables: golden bytes, strict decoding, cross-field rules and the enrollment
//! path's frame bounds.
use super::*;
use crate::collaboration::protocol::frame::{
    ConnectionPath, FrameDecoder, FrameError, FrameLimits, PAIRING_MAX_PAYLOAD,
};
use crate::collaboration::protocol::hello::{Hello, negotiate};
use crate::collaboration::protocol::scalar::Sha256Digest;
use crate::collaboration::protocol::{EncodeError, frame};

const OP: &str = "00000000-0000-4000-8000-000000000001";
const SESSION: &str = "00000000-0000-4000-8000-000000000002";
const EPOCH: &str = "00000000-0000-4000-8000-000000000003";
const MEMBER: &str = "00000000-0000-4000-8000-000000000004";

fn uuid(text: &str) -> WireUuid {
    WireUuid::parse(text).unwrap()
}

fn request() -> PairRequest {
    PairRequest {
        op: uuid(OP),
        session: uuid(SESSION),
        name: DisplayName::new("Bob").unwrap(),
        invitation: None,
        commitment: NonceCommitment::of(&Nonce([7; 16])),
    }
}

fn payload<M: ControlMessage>(message: &M) -> Vec<u8> {
    let mut out = Vec::new();
    message
        .encode(&FrameLimits::enrollment(), &mut out)
        .unwrap();
    out[5..].to_vec()
}

#[test]
fn pair_request_has_exact_bytes_and_round_trips() {
    let request = request();
    let commitment = Sha256Digest(request.commitment.0).to_string();
    let expected = format!(
        r#"{{"op":"{OP}","session":"{SESSION}","name":"Bob","commitment":"{commitment}"}}"#
    );
    assert_eq!(payload(&request), expected.as_bytes());
    assert_eq!(
        PairRequest::decode_payload(expected.as_bytes()),
        Ok(request)
    );
}

#[test]
fn pairing_messages_refuse_unknown_null_and_blank_fields() {
    let commitment = Sha256Digest([1; 32]).to_string();
    let base = format!(r#""op":"{OP}","session":"{SESSION}","commitment":"{commitment}""#);
    for (payload, error) in [
        (
            format!(r#"{{{base},"name":"Bob","extra":1}}"#),
            DecodeError::Schema,
        ),
        (
            format!(r#"{{{base},"name":"Bob","invitation":null}}"#),
            DecodeError::Schema,
        ),
        (format!(r#"{{{base},"name":"   "}}"#), DecodeError::Schema),
        (
            format!(r#"{{{base},"name":"Bob","name":"Eve"}}"#),
            DecodeError::DuplicateKey,
        ),
        (format!(r#"{{{base}}}"#), DecodeError::Schema),
    ] {
        assert_eq!(
            PairRequest::decode_payload(payload.as_bytes()),
            Err(error),
            "{payload}"
        );
    }
    let nonce = "0123456789abcdef0123456789abcdef";
    assert!(PairReveal::decode_payload(format!(r#"{{"nonce":"{nonce}"}}"#).as_bytes()).is_ok());
    for nonce in [
        "0123456789ABCDEF0123456789abcdef",
        "0123456789abcdef0123456789abcde",
        "0123456789abcdef0123456789abcdef00",
    ] {
        assert_eq!(
            PairReveal::decode_payload(format!(r#"{{"nonce":"{nonce}"}}"#).as_bytes()),
            Err(DecodeError::Schema)
        );
    }
    assert_eq!(
        PairDenied::decode_payload(br#"{"reason":"Unknown"}"#),
        Err(DecodeError::Schema)
    );
    assert_eq!(
        PairCodeShown::decode_payload(br#"{"code":"123456"}"#),
        Err(DecodeError::Schema)
    );
}

#[test]
fn pair_offer_carries_the_mode_epoch_and_nonce() {
    let offer = PairOffer {
        mode: JoinMode::Secured,
        epoch: uuid(EPOCH),
        nonce: Nonce([0xab; 16]),
        host: DisplayName::new("Alice").unwrap(),
        known: false,
    };
    let expected = format!(
        r#"{{"mode":"secured","epoch":"{EPOCH}","nonce":"{}","host":"Alice","known":false}}"#,
        "ab".repeat(16)
    );
    assert_eq!(payload(&offer), expected.as_bytes());
    assert_eq!(PairOffer::decode_payload(expected.as_bytes()), Ok(offer));
}

#[test]
fn admission_result_fields_follow_the_state() {
    let admission = Admission {
        member: uuid(MEMBER),
        role: MemberRole::Contributor,
        session: uuid(SESSION),
        epoch: uuid(EPOCH),
        membership_version: Sequence(3),
        data_port: 47001,
    };
    let admitted = AdmissionResult::admitted(admission);
    let expected = format!(
        r#"{{"state":"Admitted","member":"{MEMBER}","role":"contributor","session":"{SESSION}","epoch":"{EPOCH}","membership_version":"3","data_port":47001}}"#
    );
    assert_eq!(payload(&admitted), expected.as_bytes());
    assert_eq!(
        AdmissionResult::decode_payload(expected.as_bytes()),
        Ok(admitted)
    );
    assert_eq!(admitted.admission(), Some(admission));
    assert_eq!(
        payload(&AdmissionResult::refused(AdmissionState::Declined)),
        br#"{"state":"Declined"}"#
    );

    let mut no_port = admitted;
    no_port.data_port = None;
    let mut zero_port = admitted;
    zero_port.data_port = Some(0);
    let mut declined_with_member = AdmissionResult::refused(AdmissionState::Declined);
    declined_with_member.member = Some(uuid(MEMBER));
    for inconsistent in [no_port, zero_port, declined_with_member] {
        let mut out = Vec::new();
        assert_eq!(
            inconsistent.encode(&FrameLimits::enrollment(), &mut out),
            Err(EncodeError::Invalid(DecodeError::Inconsistent))
        );
    }
    assert_eq!(
        AdmissionResult::decode_payload(br#"{"state":"Expired","role":"viewer"}"#),
        Err(DecodeError::Inconsistent)
    );
    assert_eq!(
        AdmissionResult::decode_payload(br#"{"state":"Admitted","role":"owner"}"#),
        Err(DecodeError::Schema)
    );
}

#[test]
fn pairing_frames_stay_on_the_enrollment_path_within_16_kib() {
    let negotiated = negotiate(&Hello::local(), &Hello::local()).unwrap();
    let mut out = Vec::new();
    assert_eq!(
        request().encode(
            &FrameLimits::negotiated(ConnectionPath::Control, &negotiated),
            &mut out
        ),
        Err(EncodeError::KindNotAllowed(FrameKind::PairRequest))
    );
    for path in [ConnectionPath::Control, ConnectionPath::Objects] {
        assert_eq!(
            FrameLimits::negotiated(path, &negotiated).max_payload(FrameKind::AdmissionResult),
            None
        );
    }
    // No content kind is allowed before admission.
    let enrollment = FrameLimits::enrollment();
    for kind in [
        FrameKind::Command,
        FrameKind::EventBatch,
        FrameKind::Checkpoint,
        FrameKind::ObjectChunk,
        FrameKind::GroupAttach,
    ] {
        assert_eq!(enrollment.max_payload(kind), None, "{kind:?}");
    }

    let mut stream = Vec::new();
    frame::encode_preface(&mut stream);
    stream.extend_from_slice(&(PAIRING_MAX_PAYLOAD + 2).to_be_bytes());
    stream.push(FrameKind::PairRequest.byte());
    let mut decoder = FrameDecoder::new(enrollment);
    decoder.fill(&stream);
    assert_eq!(
        decoder.next_frame(),
        Err(FrameError::TooLarge {
            kind: None,
            payload: PAIRING_MAX_PAYLOAD + 1,
            limit: PAIRING_MAX_PAYLOAD
        })
    );
}
