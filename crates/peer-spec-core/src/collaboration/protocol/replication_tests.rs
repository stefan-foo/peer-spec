//! Resume and object messages: exact bytes, cross-field rules, bounds and the paths that carry
//! them, including the command bound above the negotiated control bound.
use super::*;
use crate::collaboration::protocol::frame::{
    COMMAND_MAX_PAYLOAD, ConnectionPath, FrameLimits, encode_frame,
};
use crate::collaboration::protocol::hello::{Hello, negotiate};

fn limits(path: ConnectionPath) -> FrameLimits {
    FrameLimits::negotiated(path, &negotiate(&Hello::local(), &Hello::local()).unwrap())
}

#[test]
fn resume_names_both_position_fields_or_neither() {
    let hash = Sha256Digest([0xab; 32]);
    let resume = Resume::from_applied(Some((Sequence(7), hash)));
    let mut out = Vec::new();
    resume
        .encode(&limits(ConnectionPath::Control), &mut out)
        .unwrap();
    let expected = format!(r#"{{"last_seq":"7","last_hash":"{}"}}"#, "ab".repeat(32));
    assert_eq!(&out[5..], expected.as_bytes());
    assert_eq!(Resume::decode_payload(expected.as_bytes()), Ok(resume));
    assert_eq!(resume.applied(), Some((Sequence(7), hash)));
    assert_eq!(Resume::decode_payload(b"{}").unwrap().applied(), None);
    assert_eq!(
        Resume::decode_payload(br#"{"last_seq":"7"}"#),
        Err(DecodeError::Inconsistent)
    );
    // Resume belongs to the control path only.
    assert!(
        resume
            .encode(&limits(ConnectionPath::Objects), &mut Vec::new())
            .is_err()
    );
}

#[test]
fn object_requests_and_replies_are_bounded() {
    let digest = Sha256Digest([1; 32]);
    let objects = limits(ConnectionPath::Objects);
    ObjectRequest {
        digests: vec![digest; MAX_OBJECT_REQUEST_DIGESTS],
    }
    .encode(&objects, &mut Vec::new())
    .unwrap();
    let over = ObjectRequest {
        digests: vec![digest; MAX_OBJECT_REQUEST_DIGESTS + 1],
    };
    assert!(over.encode(&objects, &mut Vec::new()).is_err());
    let empty = ObjectRequest { digests: vec![] };
    assert!(empty.encode(&objects, &mut Vec::new()).is_err());

    let unavailable = ObjectReply {
        object: digest,
        size: None,
    };
    let mut out = Vec::new();
    unavailable.encode(&objects, &mut out).unwrap();
    assert_eq!(
        &out[5..],
        format!(r#"{{"object":"{}"}}"#, "01".repeat(32)).as_bytes()
    );
    let too_large = format!(
        r#"{{"object":"{}","size":{}}}"#,
        "01".repeat(32),
        MAX_ATTACHMENT_OBJECT_BYTES + 1
    );
    assert_eq!(
        ObjectReply::decode_payload(too_large.as_bytes()),
        Err(DecodeError::NumberOutOfRange)
    );
}

#[test]
fn commands_get_their_own_bound_and_other_control_kinds_keep_the_negotiated_one() {
    let control = limits(ConnectionPath::Control);
    assert_eq!(
        control.max_payload(FrameKind::Command),
        Some(COMMAND_MAX_PAYLOAD)
    );
    let negotiated = control.max_payload(FrameKind::EventBatch).unwrap();
    assert!(negotiated < COMMAND_MAX_PAYLOAD);
    let mut out = Vec::new();
    let command = vec![b' '; COMMAND_MAX_PAYLOAD as usize];
    encode_frame(&mut out, FrameKind::Command, &command, &control).unwrap();
    let receipt = vec![b' '; negotiated as usize + 1];
    assert!(encode_frame(&mut out, FrameKind::Receipt, &receipt, &control).is_err());
}
