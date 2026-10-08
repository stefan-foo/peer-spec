//! Invitation text round trip and strictness, base64url vectors (RFC 4648 §10), and the host
//! book's single use, idempotent retry, conflict and expiry.
use super::*;

const NOW: u64 = 1_800_000_000_000;

fn uuid(last: u8) -> WireUuid {
    WireUuid::parse(&format!("00000000-0000-4000-8000-0000000000{last:02x}")).unwrap()
}

fn pin(byte: u8) -> KeyPin {
    KeyPin::from([byte; 32])
}

fn endpoint(text: &str) -> EndpointHint {
    EndpointHint::new(text.parse().unwrap()).unwrap()
}

fn sample() -> Invitation {
    Invitation {
        v: INVITATION_VERSION,
        session: uuid(1),
        epoch: uuid(2),
        mode: JoinMode::Secured,
        host: pin(0xab),
        endpoints: vec![
            endpoint("192.168.1.20:47000"),
            endpoint("[fe80::1%12]:47000"),
        ],
        secret: InvitationSecret([7; 32]),
        expires: Sequence(NOW),
    }
}

fn encoded_json(json: &str) -> String {
    let mut text = String::from(INVITATION_PREFIX);
    base64url_encode(json.as_bytes(), &mut text);
    text
}

#[test]
fn base64url_matches_rfc_4648_vectors_without_padding() {
    for (plain, encoded) in [
        ("", ""),
        ("f", "Zg"),
        ("fo", "Zm8"),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg"),
        ("fooba", "Zm9vYmE"),
        ("foobar", "Zm9vYmFy"),
    ] {
        let mut out = String::new();
        base64url_encode(plain.as_bytes(), &mut out);
        assert_eq!(out, encoded);
        assert_eq!(base64url_decode(encoded).unwrap(), plain.as_bytes());
    }
    let mut out = String::new();
    base64url_encode(&[0xfb, 0xff], &mut out);
    assert_eq!(out, "-_8");
    for refused in ["Zg==", "Z", "Zh", "Zm9", "Zm+v", "Zm/v", "Zm9v Yg"] {
        assert_eq!(base64url_decode(refused), None, "{refused}");
    }
}

#[test]
fn an_invitation_round_trips_through_its_exact_json() {
    let invitation = sample();
    let text = invitation.encode();
    let json = concat!(
        r#"{"v":1,"session":"00000000-0000-4000-8000-000000000001","#,
        r#""epoch":"00000000-0000-4000-8000-000000000002","mode":"secured","#,
        r#""host":"abababababababababababababababababababababababababababababababab","#,
        r#""endpoints":["192.168.1.20:47000","[fe80::1%12]:47000"],"#,
        r#""secret":"0707070707070707070707070707070707070707070707070707070707070707","#,
        r#""expires":"1800000000000"}"#
    );
    assert_eq!(text, encoded_json(json));
    assert_eq!(Invitation::decode(&text), Ok(invitation));
}

#[test]
fn malformed_invitations_are_refused() {
    let good = r#"{"v":1,"session":"00000000-0000-4000-8000-000000000001","epoch":"00000000-0000-4000-8000-000000000002","mode":"open","host":"abababababababababababababababababababababababababababababababab","endpoints":["10.0.0.2:1"],"secret":"0707070707070707070707070707070707070707070707070707070707070707","expires":"5"}"#;
    assert!(Invitation::decode(&encoded_json(good)).is_ok());
    let cases = [
        (
            good.replace(r#""v":1"#, r#""v":2"#),
            InvitationError::UnsupportedVersion,
        ),
        (
            good.replace(r#""expires""#, r#""extra":1,"expires""#),
            InvitationError::Malformed,
        ),
        (
            good.replace(r#""mode":"open""#, r#""mode":"Open""#),
            InvitationError::Malformed,
        ),
        (
            good.replace(r#""expires":"5""#, r#""expires":5"#),
            InvitationError::Malformed,
        ),
        (good.replace("abab", "ABAB"), InvitationError::Malformed),
        (
            good.replace(r#""mode":"open""#, r#""mode":"open","mode":"open""#),
            InvitationError::Malformed,
        ),
        (
            good.replace(r#"["10.0.0.2:1"]"#, "[]"),
            InvitationError::Endpoints,
        ),
        (
            good.replace("10.0.0.2:1", "10.0.0.2:0"),
            InvitationError::Malformed,
        ),
        (
            good.replace("10.0.0.2:1", "010.0.0.2:1"),
            InvitationError::Malformed,
        ),
        (
            good.replace("10.0.0.2:1", "0.0.0.0:1"),
            InvitationError::Malformed,
        ),
        (
            good.replace(
                r#"["10.0.0.2:1"]"#,
                &format!(
                    "[{}]",
                    [r#""10.0.0.2:1""#; MAX_ENDPOINT_HINTS + 1].join(",")
                ),
            ),
            InvitationError::Endpoints,
        ),
    ];
    for (json, expected) in cases {
        assert_eq!(
            Invitation::decode(&encoded_json(&json)),
            Err(expected),
            "{json}"
        );
    }
    assert_eq!(
        Invitation::decode(&encoded_json(good).replacen("peerspec-", "peerspek-", 1)),
        Err(InvitationError::Malformed)
    );
    assert_eq!(
        Invitation::decode(&format!(
            "{INVITATION_PREFIX}{}",
            "A".repeat(MAX_INVITATION_TEXT)
        )),
        Err(InvitationError::Malformed)
    );
}

#[test]
fn the_secret_never_appears_in_debug_output() {
    let debug = format!("{:?}", sample());
    assert!(debug.contains("InvitationSecret(..)"));
    assert!(!debug.contains("7, 7"));
}

#[test]
fn an_issued_invitation_binds_once_and_is_consumed_at_admit() {
    let mut book = InvitationBook::new().unwrap();
    let invitation = book
        .issue(
            uuid(1),
            uuid(2),
            JoinMode::Secured,
            pin(1),
            vec![endpoint("10.0.0.2:47000")],
            NOW,
        )
        .unwrap();
    assert_eq!(invitation.expires, Sequence(NOW + 600_000));
    let decoded = Invitation::decode(&invitation.encode()).unwrap();
    assert_eq!(decoded.check_unexpired(NOW), Ok(()));

    let ticket = book
        .bind(&decoded.secret, uuid(10), pin(2), NOW + 1)
        .unwrap();
    // A retry of the same operation by the same key gets the same ticket.
    assert_eq!(
        book.bind(&decoded.secret, uuid(10), pin(2), NOW + 2),
        Ok(ticket)
    );
    // Another operation or another key cannot use the bound invitation.
    assert_eq!(
        book.bind(&decoded.secret, uuid(11), pin(2), NOW + 3),
        Err(InvitationRefusal::BoundToAnother)
    );
    assert_eq!(
        book.bind(&decoded.secret, uuid(10), pin(3), NOW + 3),
        Err(InvitationRefusal::BoundToAnother)
    );
    book.consume(ticket);
    assert_eq!(
        book.bind(&decoded.secret, uuid(10), pin(2), NOW + 4),
        Err(InvitationRefusal::Consumed)
    );
    assert_eq!(
        book.bind(&InvitationSecret([7; 32]), uuid(10), pin(2), NOW + 4),
        Err(InvitationRefusal::Unknown)
    );
}

#[test]
fn an_expired_invitation_is_refused_by_the_book_and_the_guest() {
    let mut book = InvitationBook::new().unwrap();
    let invitation = book
        .issue(
            uuid(1),
            uuid(2),
            JoinMode::Open,
            pin(1),
            vec![endpoint("10.0.0.2:47000")],
            NOW,
        )
        .unwrap();
    let expiry = NOW + INVITATION_LIFETIME.as_millis() as u64;
    assert_eq!(
        invitation.check_unexpired(expiry),
        Err(InvitationError::Expired)
    );
    assert_eq!(
        book.bind(&invitation.secret, uuid(10), pin(2), expiry),
        Err(InvitationRefusal::Expired)
    );
    // A bound invitation also stops admitting at its expiry.
    let bound = book
        .issue(
            uuid(1),
            uuid(2),
            JoinMode::Open,
            pin(1),
            vec![endpoint("10.0.0.2:47000")],
            NOW,
        )
        .unwrap();
    book.bind(&bound.secret, uuid(11), pin(2), NOW).unwrap();
    assert_eq!(
        book.bind(&bound.secret, uuid(11), pin(2), expiry),
        Err(InvitationRefusal::Expired)
    );
}

#[test]
fn the_book_bounds_open_invitations_and_frees_expired_ones() {
    let mut book = InvitationBook::new().unwrap();
    let issue = |book: &mut InvitationBook, now| {
        book.issue(
            uuid(1),
            uuid(2),
            JoinMode::Open,
            pin(1),
            vec![endpoint("10.0.0.2:1")],
            now,
        )
    };
    for _ in 0..MAX_OPEN_INVITATIONS {
        issue(&mut book, NOW).unwrap();
    }
    assert_eq!(issue(&mut book, NOW), Err(InvitationError::TooMany));
    assert!(issue(&mut book, NOW + INVITATION_LIFETIME.as_millis() as u64).is_ok());
    assert_eq!(
        book.issue(uuid(1), uuid(2), JoinMode::Open, pin(1), Vec::new(), NOW),
        Err(InvitationError::Endpoints)
    );
}
