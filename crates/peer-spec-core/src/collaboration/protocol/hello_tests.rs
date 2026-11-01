//! Hello golden bytes, tolerance of unknown optional fields and negotiation outcomes.
use super::*;
use crate::collaboration::protocol::frame::{Frame, FrameLimits};

const LOCAL_HELLO: &str = concat!(
    r#"{"major":1,"min_minor":1,"max_minor":1,"#,
    r#""required":["durable-review","verified-objects","role-enforcement"],"#,
    r#""optional":["presence","presence-activity","agent-requests","attachments","design"],"#,
    r#""limits":{"control_frame_bytes":262144,"event_batch_events":128,"object_credits":8,"#,
    r#""presence_frame_bytes":8192}}"#
);

fn decode(json: &str) -> Result<Hello, DecodeError> {
    Hello::decode_payload(json.as_bytes())
}

fn capability(name: &str) -> Capability {
    Capability::new(name).unwrap()
}

#[test]
fn local_hello_matches_the_golden_frame_and_round_trips() {
    let mut out = Vec::new();
    Hello::local()
        .encode(&FrameLimits::handshake(), &mut out)
        .unwrap();
    let mut golden = (LOCAL_HELLO.len() as u32 + 1).to_be_bytes().to_vec();
    golden.push(0x01);
    golden.extend_from_slice(LOCAL_HELLO.as_bytes());
    assert_eq!(out, golden);
    let frame = Frame {
        kind: FrameKind::Hello,
        payload: LOCAL_HELLO.as_bytes(),
    };
    assert_eq!(Hello::decode(frame), Ok(Hello::local()));
}

#[test]
fn ignores_unknown_optional_fields_and_capabilities() {
    let later = LOCAL_HELLO
        .replacen('{', r#"{"future_field":{"nested":[1,2]},"#, 1)
        .replace(
            r#""presence_frame_bytes":8192"#,
            r#""presence_frame_bytes":8192,"future_limit":9"#,
        )
        .replace(
            r#"["presence","presence-activity","agent-requests","attachments","design"]"#,
            r#"["presence","presence-activity","agent-requests","attachments","design","future-thing"]"#,
        );
    let peer = decode(&later).unwrap();
    let negotiated = negotiate(&Hello::local(), &peer).unwrap();
    assert!(negotiated.has(PRESENCE));
    assert!(negotiated.has(PRESENCE_ACTIVITY));
    assert!(negotiated.has(AGENT_REQUESTS));
    assert!(!negotiated.has("future-thing"));
    assert_eq!(negotiated.capabilities.len(), 8);
}

#[test]
fn reports_another_major_even_when_the_rest_of_its_hello_differs() {
    assert_eq!(
        decode(r#"{"major":2,"anything":"else"}"#),
        Err(DecodeError::UnsupportedMajor { major: 2 })
    );
    assert_eq!(
        DecodeError::UnsupportedMajor { major: 2 }.category(),
        super::super::control::ErrorCategory::IncompatibleProtocol
    );
    assert_eq!(decode(r#"{"min_minor":0}"#), Err(DecodeError::Schema));
}

#[test]
fn refuses_malformed_hellos() {
    // Duplicate keys are refused even though unknown fields are tolerated.
    assert_eq!(
        decode(&LOCAL_HELLO.replacen('{', r#"{"major":1,"#, 1)),
        Err(DecodeError::DuplicateKey)
    );
    assert_eq!(
        decode(&LOCAL_HELLO.replace(r#""min_minor":1"#, r#""min_minor":2"#)),
        Err(DecodeError::Inconsistent)
    );
    assert_eq!(
        decode(&LOCAL_HELLO.replace(
            r#"["presence","presence-activity","agent-requests","attachments","design"]"#,
            r#"["presence","presence-activity","agent-requests","attachments","design","durable-review"]"#
        )),
        Err(DecodeError::Inconsistent)
    );
    assert_eq!(
        decode(&LOCAL_HELLO.replace(
            r#"["presence","presence-activity","agent-requests","attachments","design"]"#,
            r#"["Presence","presence-activity","agent-requests","attachments","design"]"#
        )),
        Err(DecodeError::Schema)
    );
    assert_eq!(
        decode(&LOCAL_HELLO.replace(r#""max_minor":1"#, r#""max_minor":65536"#)),
        Err(DecodeError::Schema)
    );
    // Limits must be an object, not a positional array.
    assert_eq!(
        decode(&LOCAL_HELLO.replace(
            r#"{"control_frame_bytes":262144,"event_batch_events":128,"object_credits":8,"presence_frame_bytes":8192}"#,
            "[262144,128,8,8192]"
        )),
        Err(DecodeError::Schema)
    );
    let names: Vec<String> = (0..=MAX_CAPABILITIES - 3)
        .map(|index| format!("\"extra-{index}\""))
        .collect();
    assert_eq!(
        decode(&LOCAL_HELLO.replace(
            r#"["presence","presence-activity","agent-requests","attachments","design"]"#,
            &format!("[{}]", names.join(","))
        )),
        Err(DecodeError::TooManyItems {
            limit: MAX_CAPABILITIES
        })
    );
}

/// SPEC-033 D19: a peer of an older build (minor 0) has no common minor in either direction, so
/// the join is refused in Hello; the joining person is told to update.
#[test]
fn excerpt_share_a_minor_zero_peer_is_refused_in_hello() {
    let older = decode(
        &LOCAL_HELLO
            .replace(r#""min_minor":1"#, r#""min_minor":0"#)
            .replace(r#""max_minor":1"#, r#""max_minor":0"#),
    )
    .unwrap();
    assert_eq!(
        negotiate(&Hello::local(), &older),
        Err(Incompatible::NoCommonMinor)
    );
    assert_eq!(
        negotiate(&older, &Hello::local()),
        Err(Incompatible::NoCommonMinor)
    );
    assert_eq!(
        negotiate(&Hello::local(), &Hello::local()).unwrap().minor,
        1
    );
}

#[test]
fn selects_the_highest_common_minor_and_the_smaller_limits() {
    let local = Hello {
        min_minor: 0,
        max_minor: 3,
        ..Hello::local()
    };
    let peer = Hello {
        min_minor: 2,
        max_minor: 5,
        optional: Vec::new(),
        limits: ReceiveLimits {
            control_frame_bytes: 100 * 1024,
            object_credits: 2,
            ..ReceiveLimits::PROTOCOL
        },
        ..Hello::local()
    };
    let negotiated = negotiate(&local, &peer).unwrap();
    assert_eq!(negotiated.minor, 3);
    assert!(!negotiated.has(PRESENCE));
    assert_eq!(
        negotiated.limits,
        ReceiveLimits {
            control_frame_bytes: 100 * 1024,
            object_credits: 2,
            ..ReceiveLimits::PROTOCOL
        }
    );
    // Negotiation is symmetric apart from capability order.
    assert_eq!(negotiate(&peer, &local).unwrap().limits, negotiated.limits);
    assert_eq!(negotiate(&peer, &local).unwrap().minor, 3);
}

#[test]
fn reports_each_incompatibility() {
    let local = Hello::local();
    assert_eq!(
        negotiate(
            &local,
            &Hello {
                major: 2,
                ..Hello::local()
            }
        ),
        Err(Incompatible::Major { peer: 2 })
    );
    assert_eq!(
        negotiate(
            &local,
            &Hello {
                min_minor: 2,
                max_minor: 4,
                ..Hello::local()
            }
        ),
        Err(Incompatible::NoCommonMinor)
    );
    let mut requires_more = Hello::local();
    requires_more.required.push(capability("future-thing"));
    assert_eq!(
        negotiate(&local, &requires_more),
        Err(Incompatible::PeerRequires(capability("future-thing")))
    );
    let mut lacks = Hello::local();
    lacks
        .required
        .retain(|name| name.as_str() != ROLE_ENFORCEMENT);
    assert_eq!(
        negotiate(&local, &lacks),
        Err(Incompatible::PeerLacks(capability(ROLE_ENFORCEMENT)))
    );
    // An optional capability on one side satisfies the other side's requirement.
    let mut optional_only = Hello::local();
    let review = optional_only.required.remove(0);
    optional_only.optional.push(review);
    assert!(negotiate(&local, &optional_only).is_ok());
}

#[test]
fn refuses_limits_below_the_minimum_and_accepts_them_at_it() {
    let at_minimum = Hello {
        limits: ReceiveLimits::MINIMUM,
        ..Hello::local()
    };
    assert_eq!(
        negotiate(&Hello::local(), &at_minimum).unwrap().limits,
        ReceiveLimits::MINIMUM
    );
    let below = Hello {
        limits: ReceiveLimits {
            object_credits: 0,
            ..ReceiveLimits::MINIMUM
        },
        ..Hello::local()
    };
    assert_eq!(
        negotiate(&Hello::local(), &below),
        Err(Incompatible::LimitBelowMinimum("object_credits"))
    );
}

#[test]
fn durable_messages_accept_only_version_1() {
    assert_eq!(serde_json::to_string(&ProtocolVersion).unwrap(), "1");
    assert!(serde_json::from_str::<ProtocolVersion>("1").is_ok());
    assert!(serde_json::from_str::<ProtocolVersion>("2").is_err());
    assert!(serde_json::from_str::<ProtocolVersion>("\"1\"").is_err());
}

#[test]
fn presence_activity_is_used_only_when_both_sides_offer_it() {
    // SCN-358: an older peer without the capability still forms a session.
    let older = Hello {
        optional: vec![capability(PRESENCE)],
        ..Hello::local()
    };
    let negotiated = negotiate(&Hello::local(), &older).unwrap();
    assert!(negotiated.has(PRESENCE));
    assert!(!negotiated.has(PRESENCE_ACTIVITY));
    let both = negotiate(&Hello::local(), &Hello::local()).unwrap();
    assert!(both.has(PRESENCE_ACTIVITY));
}

#[test]
fn attachments_are_used_only_when_both_sides_offer_them() {
    // An older peer without the capability still forms a session and is sent text only.
    let older = Hello {
        optional: vec![
            capability(PRESENCE),
            capability(PRESENCE_ACTIVITY),
            capability(AGENT_REQUESTS),
        ],
        ..Hello::local()
    };
    let negotiated = negotiate(&Hello::local(), &older).unwrap();
    assert!(negotiated.has(AGENT_REQUESTS));
    assert!(!negotiated.has(ATTACHMENTS));
    assert!(!negotiate(&older, &Hello::local()).unwrap().has(ATTACHMENTS));
    let both = negotiate(&Hello::local(), &Hello::local()).unwrap();
    assert!(both.has(ATTACHMENTS));
}

#[test]
fn design_is_used_only_when_both_sides_offer_it() {
    // A peer without `design` still forms a session; design messages reach it as plain messages.
    let older = Hello {
        optional: vec![
            capability(PRESENCE),
            capability(PRESENCE_ACTIVITY),
            capability(AGENT_REQUESTS),
            capability(ATTACHMENTS),
        ],
        ..Hello::local()
    };
    assert!(!negotiate(&Hello::local(), &older).unwrap().has(DESIGN));
    assert!(!negotiate(&older, &Hello::local()).unwrap().has(DESIGN));
    assert!(
        negotiate(&Hello::local(), &Hello::local())
            .unwrap()
            .has(DESIGN)
    );
}
