//! Command envelope and receipt golden bytes, the command-input digest vector (computed
//! independently from the documented encoding with Python's hashlib) and refused inputs.
use super::*;
use crate::collaboration::protocol::EncodeError;
use crate::collaboration::protocol::control::{ErrorMessage, Heartbeat, Retry};
use crate::collaboration::protocol::frame::{ConnectionPath, Frame, FrameLimits};
use crate::collaboration::protocol::hello::{Hello, negotiate};
use crate::collaboration::protocol::scalar::Text;

const SESSION: &str = "00000000-0000-4000-8000-000000000001";
const EPOCH: &str = "00000000-0000-4000-8000-000000000002";
const OP: &str = "00000000-0000-4000-8000-000000000003";
const DISCUSSION: &str = "00000000-0000-4000-8000-000000000004";

/// The canonical encoding of the golden command.
const GOLDEN_COMMAND: &str = concat!(
    r#"{"v":1,"session":"00000000-0000-4000-8000-000000000001","#,
    r#""epoch":"00000000-0000-4000-8000-000000000002","#,
    r#""op":"00000000-0000-4000-8000-000000000003","kind":"PostMessage","#,
    r#""membership_version":"3","expected_version":"7","input":{"#,
    r#""body":"Clarify the retry condition","#,
    r#""discussion":"00000000-0000-4000-8000-000000000004","#,
    r#""meta":{"a":false,"z":1},"tags":["a",true,null,5]}}"#
);

/// The same command with other key order and whitespace.
const REORDERED_COMMAND: &str = r#"{
    "input": {"tags": ["a", true, null, 5], "meta": {"z": 1, "a": false},
              "discussion": "00000000-0000-4000-8000-000000000004",
              "body": "Clarify the retry condition"},
    "kind": "PostMessage", "op": "00000000-0000-4000-8000-000000000003", "v": 1,
    "epoch": "00000000-0000-4000-8000-000000000002",
    "session": "00000000-0000-4000-8000-000000000001",
    "membership_version": "3", "expected_version": "7"
}"#;

const GOLDEN_INPUT_DIGEST: &str =
    "bccee2ab8b6916acbe535227993875e8e8736b967e6c83fc1529525cb365c71d";

fn control_limits() -> FrameLimits {
    let negotiated = negotiate(&Hello::local(), &Hello::local()).unwrap();
    FrameLimits::negotiated(ConnectionPath::Control, &negotiated)
}

fn uuid(text: &str) -> WireUuid {
    WireUuid::parse(text).unwrap()
}

fn decode(json: &str) -> Result<CommandEnvelope, DecodeError> {
    CommandEnvelope::decode_payload(json.as_bytes())
}

#[test]
fn golden_command_encodes_decodes_and_digests_identically() {
    let command = decode(REORDERED_COMMAND).unwrap();
    assert_eq!(command.session, uuid(SESSION));
    assert_eq!(command.epoch, uuid(EPOCH));
    assert_eq!(command.op, uuid(OP));
    assert_eq!(command.input["discussion"], DISCUSSION);
    assert_eq!(command.kind, CommandKind::PostMessage);
    assert_eq!(command.expected_digest, None);

    let mut out = Vec::new();
    command.encode(&control_limits(), &mut out).unwrap();
    // Length 0x16e = 365 payload bytes + 1 kind byte.
    assert_eq!(&out[..5], &[0, 0, 0x01, 0x6e, FrameKind::Command.byte()]);
    assert_eq!(std::str::from_utf8(&out[5..]).unwrap(), GOLDEN_COMMAND);
    assert_eq!(decode(GOLDEN_COMMAND).unwrap(), command);

    assert_eq!(
        command_input_digest(&command).to_string(),
        GOLDEN_INPUT_DIGEST
    );
    assert_eq!(
        command_input_digest(&decode(GOLDEN_COMMAND).unwrap()).to_string(),
        GOLDEN_INPUT_DIGEST
    );
}

#[test]
fn every_input_field_changes_the_digest() {
    let base = decode(GOLDEN_COMMAND).unwrap();
    let digest = command_input_digest(&base);
    let variants = [
        CommandEnvelope {
            kind: CommandKind::CorrectOwnMessage,
            ..base.clone()
        },
        CommandEnvelope {
            op: uuid(DISCUSSION),
            ..base.clone()
        },
        CommandEnvelope {
            membership_version: Sequence(4),
            ..base.clone()
        },
        CommandEnvelope {
            expected_version: None,
            ..base.clone()
        },
        CommandEnvelope {
            expected_digest: Some(Sha256Digest::ZERO),
            ..base.clone()
        },
        decode(&GOLDEN_COMMAND.replace("retry condition", "retry  condition")).unwrap(),
        decode(&GOLDEN_COMMAND.replace(r#""a":false"#, r#""a":null"#)).unwrap(),
        decode(&GOLDEN_COMMAND.replace(r#"["a",true,null,5]"#, r#"[true,"a",null,5]"#)).unwrap(),
        decode(&GOLDEN_COMMAND.replace(r#""z":1"#, r#""z":"1""#)).unwrap(),
        // Absent differs from null.
        decode(&GOLDEN_COMMAND.replace(r#""meta":{"a":false,"z":1},"#, "")).unwrap(),
        decode(&GOLDEN_COMMAND.replace(r#""meta":{"a":false,"z":1}"#, r#""meta":null"#)).unwrap(),
    ];
    for (index, variant) in variants.iter().enumerate() {
        assert_ne!(command_input_digest(variant), digest, "variant {index}");
    }
}

#[test]
fn refuses_malformed_commands() {
    for (from, to) in [
        // Unknown command kind and unknown field.
        (r#""PostMessage""#, r#""RunAgent""#),
        (r#""v":1,"#, r#""v":1,"actor":"x","#),
        // Optional fields are omitted, never null.
        (r#""expected_version":"7""#, r#""expected_version":null"#),
        // Sequences are canonical decimal strings, never numbers.
        (r#""membership_version":"3""#, r#""membership_version":3"#),
        (
            r#""membership_version":"3""#,
            r#""membership_version":"03""#,
        ),
        (
            r#""membership_version":"3""#,
            r#""membership_version":"18446744073709551616""#,
        ),
        // Identifiers are canonical lowercase UUIDs.
        (OP, "00000000-0000-4000-8000-00000000000A"),
        // Only protocol major 1; the input must be an object.
        (r#""v":1"#, r#""v":2"#),
        (r#""input":{"#, r#""input":[{"#),
    ] {
        let mut payload = GOLDEN_COMMAND.replacen(from, to, 1);
        if to.ends_with("[{") {
            payload.insert(payload.len() - 1, ']');
        }
        assert_eq!(decode(&payload), Err(DecodeError::Schema), "{to}");
    }
    assert!(
        decode(&GOLDEN_COMMAND.replace(
            r#""membership_version":"3""#,
            r#""membership_version":"18446744073709551615""#
        ))
        .is_ok()
    );
    assert_eq!(
        decode(&GOLDEN_COMMAND.replace(r#""z":1"#, r#""z":1,"z":2"#)),
        Err(DecodeError::DuplicateKey)
    );
    assert_eq!(
        decode(&GOLDEN_COMMAND.replace(r#""z":1"#, r#""z":9007199254740992"#)),
        Err(DecodeError::NumberOutOfRange)
    );
    assert_eq!(
        CommandEnvelope::decode(Frame {
            kind: FrameKind::Receipt,
            payload: GOLDEN_COMMAND.as_bytes(),
        }),
        Err(DecodeError::WrongKind {
            expected: FrameKind::Command,
            actual: FrameKind::Receipt,
        })
    );
}

#[test]
fn receipts_round_trip_and_enforce_their_state_rules() {
    let committed = r#"{"op":"00000000-0000-4000-8000-000000000003","state":"Committed","through_seq":"1042","result":{"message":"00000000-0000-4000-8000-000000000005","version":"1"}}"#;
    let receipt = Receipt::decode_payload(committed.as_bytes()).unwrap();
    assert_eq!(receipt.through_seq, Some(Sequence(1042)));
    let mut out = Vec::new();
    receipt.encode(&control_limits(), &mut out).unwrap();
    assert_eq!(&out[5..], committed.as_bytes());

    let pending = r#"{"op":"00000000-0000-4000-8000-000000000003","state":"PendingSource"}"#;
    assert!(Receipt::decode_payload(pending.as_bytes()).is_ok());
    let failed = r#"{"op":"00000000-0000-4000-8000-000000000003","state":"Failed","failure":"OperationConflict"}"#;
    assert_eq!(
        Receipt::decode_payload(failed.as_bytes()).unwrap().failure,
        Some(ErrorCategory::OperationConflict)
    );
    for inconsistent in [
        r#"{"op":"00000000-0000-4000-8000-000000000003","state":"Committed"}"#,
        r#"{"op":"00000000-0000-4000-8000-000000000003","state":"Failed"}"#,
        r#"{"op":"00000000-0000-4000-8000-000000000003","state":"Failed","failure":"RoleDenied","through_seq":"1"}"#,
        r#"{"op":"00000000-0000-4000-8000-000000000003","state":"PendingSource","failure":"RoleDenied"}"#,
    ] {
        assert_eq!(
            Receipt::decode_payload(inconsistent.as_bytes()),
            Err(DecodeError::Inconsistent),
            "{inconsistent}"
        );
    }
    assert_eq!(
        Receipt::decode_payload(
            failed
                .replace("OperationConflict", "SomethingNew")
                .as_bytes()
        ),
        Err(DecodeError::Schema)
    );
    // This build never sends what it would refuse.
    let invalid = Receipt {
        through_seq: None,
        ..receipt
    };
    assert_eq!(
        invalid.encode(&control_limits(), &mut Vec::new()),
        Err(EncodeError::Invalid(DecodeError::Inconsistent))
    );
}

#[test]
fn errors_and_heartbeats_have_fixed_shapes() {
    let error = ErrorMessage {
        category: ErrorCategory::RoleDenied,
        retry: Retry::Reconcile,
        op: Some(uuid(OP)),
        detail: Some(Text::new("acceptance is host-local").unwrap()),
    };
    let mut out = Vec::new();
    error.encode(&control_limits(), &mut out).unwrap();
    let golden = r#"{"category":"RoleDenied","retry":"Reconcile","op":"00000000-0000-4000-8000-000000000003","detail":"acceptance is host-local"}"#;
    assert_eq!(&out[5..], golden.as_bytes());
    assert_eq!(ErrorMessage::decode_payload(golden.as_bytes()), Ok(error));
    let long = format!(
        r#"{{"category":"RoleDenied","retry":"Safe","detail":"{}"}}"#,
        "x".repeat(513)
    );
    assert_eq!(
        ErrorMessage::decode_payload(long.as_bytes()),
        Err(DecodeError::Schema)
    );
    for category in ErrorCategory::ALL {
        assert_eq!(ErrorCategory::from_name(category.as_str()), Some(*category));
    }
    assert_eq!(ErrorCategory::ALL.len(), 19);

    let mut out = Vec::new();
    Heartbeat {}.encode(&control_limits(), &mut out).unwrap();
    assert_eq!(out, b"\x00\x00\x00\x03\x07{}");
    assert!(Heartbeat::decode_payload(b"{}").is_ok());
    assert_eq!(Heartbeat::decode_payload(b"[]"), Err(DecodeError::Schema));
    assert_eq!(
        Heartbeat::decode_payload(br#"{"t":1}"#),
        Err(DecodeError::Schema)
    );
}
