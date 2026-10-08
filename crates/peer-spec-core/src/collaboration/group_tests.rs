//! Attach messages: the token rule per path, exact bytes, redaction and the binding path.
use super::*;
use crate::collaboration::protocol::frame::FrameLimits;

const SESSION: &str = "00000000-0000-4000-8000-000000000002";
const EPOCH: &str = "00000000-0000-4000-8000-000000000003";

fn attach(path: GroupPath, token: Option<GroupToken>) -> GroupAttach {
    GroupAttach {
        session: WireUuid::parse(SESSION).unwrap(),
        epoch: WireUuid::parse(EPOCH).unwrap(),
        path,
        token,
    }
}

#[test]
fn only_object_and_presence_attaches_carry_the_token() {
    let token = GroupToken([0x5a; 32]);
    let objects = attach(GroupPath::Objects, Some(token.clone()));
    let mut out = Vec::new();
    objects.encode(&FrameLimits::binding(), &mut out).unwrap();
    let expected = format!(
        r#"{{"session":"{SESSION}","epoch":"{EPOCH}","path":"Objects","token":"{}"}}"#,
        "5a".repeat(32)
    );
    assert_eq!(&out[5..], expected.as_bytes());
    assert_eq!(
        GroupAttach::decode_payload(expected.as_bytes()),
        Ok(objects)
    );

    for inconsistent in [
        attach(GroupPath::Control, Some(token)),
        attach(GroupPath::Objects, None),
        attach(GroupPath::Presence, None),
    ] {
        let payload = serde_json::to_vec(&inconsistent).unwrap();
        assert_eq!(
            GroupAttach::decode_payload(&payload),
            Err(DecodeError::Inconsistent)
        );
    }
    assert!(
        GroupAttach::decode_payload(
            format!(r#"{{"session":"{SESSION}","epoch":"{EPOCH}","path":"Control"}}"#).as_bytes()
        )
        .is_ok()
    );
}

#[test]
fn the_token_is_redacted_and_random() {
    let first = GroupToken::random().unwrap();
    let second = GroupToken::random().unwrap();
    assert_ne!(first, second);
    assert_eq!(format!("{first:?}"), "GroupToken(..)");
    assert_eq!(
        GroupAccepted::decode_payload(br#"{"member":"x"}"#),
        Err(DecodeError::Schema)
    );
}
