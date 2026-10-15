//! Token codec round trips, per-reader labels (SCN-368) and the composer's encode and locate.
use super::*;
use crate::review::test_support::ProposalFixture;

fn pin(byte: u8) -> KeyPin {
    KeyPin::from([byte; 32])
}

fn person(id: &str, label: &str, pin: Option<KeyPin>) -> PersonRef {
    PersonRef {
        id: id.into(),
        label: label.into(),
        is_self: pin.is_none(),
        pin: pin.map(|pin| pin.to_string()),
    }
}

/// The references of a discussion without a specification (these bodies hold none).
fn no_references() -> crate::spec_references::MessageReferences {
    crate::spec_references::MessageReferences::without_specification()
}

/// Alex reads on this device (pin 1); Jana (pin 2) is known; pin 3 is nobody this device knows.
fn alexs_reader() -> PeerTokenReader {
    PeerTokenReader {
        own: Some(pin(1)),
        people: HashMap::from([
            (pin(1), person("self", "", None)),
            (pin(2), person("jana-id", "Jana", Some(pin(2)))),
        ]),
    }
}

#[test]
fn tokens_round_trip_with_their_pins_and_ranges_outside_code_and_quotes() {
    let agent = encode(PeerTokenKind::Agent, &pin(1), "@agent");
    let jana = encode(PeerTokenKind::Person, &pin(2), "@Jana [x]_*");
    assert_eq!(agent, format!("[@agent](peer-agent:{})", pin(1)));
    assert_eq!(jana, format!("[@Jana x](peer-person:{})", pin(2)));
    let body = format!(
        "Café 🚀 {agent}, ask {jana}\n\n`{agent}`\n\n```\n{jana}\n```\n\n> {agent}\n\n\
         [@x](peer-agent:not-a-pin) [@y](peer-person:{})",
        "A".repeat(64)
    );
    let tokens = decode(&body);
    assert_eq!(tokens.len(), 2, "{tokens:?}");
    assert_eq!(
        (tokens[0].kind, tokens[0].pin, tokens[0].words.as_str()),
        (PeerTokenKind::Agent, pin(1), "@agent")
    );
    assert_eq!(
        (tokens[1].kind, tokens[1].pin, tokens[1].words.as_str()),
        (PeerTokenKind::Person, pin(2), "@Jana x")
    );
    assert_eq!(&body[tokens[0].range.clone()], agent);
    assert_eq!(&body[tokens[1].range.clone()], jana);
}

/// An older build, or any rendering without a reader, shows the link's words as plain text.
#[test]
fn without_a_reader_a_token_reads_as_its_plain_words() {
    let html = crate::reader::render_message(&format!(
        "Hi {}",
        encode(PeerTokenKind::Person, &pin(2), "@Jana")
    ));
    assert_eq!(html, "<p>Hi <span>@Jana</span></p>\n");
}

/// SCN-368: each reader sees "@agent" for their own agent, "@‹Name›'s agent" for another
/// person's, "@‹Name›" for a person, and their own name highlighted.
#[test]
fn tokens_are_labelled_for_each_reader() {
    let body = format!(
        "{} {} {} {} {}",
        encode(PeerTokenKind::Agent, &pin(1), "@agent"),
        encode(PeerTokenKind::Agent, &pin(2), "@agent"),
        encode(PeerTokenKind::Person, &pin(2), "@Jana"),
        encode(PeerTokenKind::Person, &pin(1), "@Alex"),
        encode(PeerTokenKind::Agent, &pin(3), "@agent"),
    );
    let span = |kind: &str, pin: KeyPin, class: &str, label: &str| {
        format!(
            "<span class=\"{class}\" data-ps-peer=\"{kind}\" data-ps-peer-pin=\"{pin}\">{label}</span>"
        )
    };
    let alex =
        crate::reader::render_discussion_message(&body, &alexs_reader(), &no_references());
    for expected in [
        span("agent", pin(1), "peer-token", "@agent"),
        span("agent", pin(2), "peer-token", "@Jana&#39;s agent"),
        span("person", pin(2), "peer-token", "@Jana"),
        span("person", pin(1), "peer-token is-reader", "@Alex"),
        span("agent", pin(3), "peer-token", "@another person&#39;s agent"),
    ] {
        assert!(alex.contains(&expected), "{expected} in {alex}");
    }
    // Jana reads the same text on her device (pin 2), where Alex is a known person.
    let jana = PeerTokenReader {
        own: Some(pin(2)),
        people: HashMap::from([
            (pin(2), person("self", "", None)),
            (pin(1), person("alex-id", "Alex", Some(pin(1)))),
        ]),
    };
    let jana = crate::reader::render_discussion_message(&body, &jana, &no_references());
    for expected in [
        span("agent", pin(1), "peer-token", "@Alex&#39;s agent"),
        span("agent", pin(2), "peer-token", "@agent"),
        span("person", pin(2), "peer-token is-reader", "@Jana"),
        span("person", pin(1), "peer-token", "@Alex"),
    ] {
        assert!(jana.contains(&expected), "{expected} in {jana}");
    }
}

#[test]
fn the_composer_encodes_pins_and_locates_tokens_with_their_people() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    assert_eq!(app.own_key_pin().unwrap(), None);
    // Your own agent's token creates the device key and carries its pin, never `self`.
    let agent = app.encode_peer_token(PeerTokenKind::Agent, "self").unwrap();
    let own = app.own_key_pin().unwrap().expect("the key was created");
    assert_eq!(
        agent,
        EncodedPeerToken {
            source: format!("[@agent](peer-agent:{own})"),
            label: "@agent".into(),
            kind: PeerTokenKind::Agent,
            pin: own.clone(),
        }
    );
    assert!(matches!(
        app.encode_peer_token(PeerTokenKind::Person, "self"),
        Err(WorkbenchError::InvalidInput(_))
    ));
    let jana = {
        let state = app.writer().unwrap();
        crate::people::upsert_remote(&state.store.connection, &pin(2), "Jana").unwrap()
    };
    let person = app
        .encode_peer_token(PeerTokenKind::Person, jana.as_str())
        .unwrap();
    assert_eq!(person.source, format!("[@Jana](peer-person:{})", pin(2)));
    assert!(matches!(
        app.encode_peer_token(PeerTokenKind::Person, "unknown"),
        Err(WorkbenchError::NotFound(_))
    ));

    assert!(app.locate_peer_tokens("no tokens").unwrap().is_empty());
    let body = format!("é {} {}", agent.source, person.source);
    let located = app.locate_peer_tokens(&body).unwrap();
    assert_eq!(located.len(), 2);
    assert_eq!(located[0].kind, PeerTokenKind::Agent);
    assert_eq!(located[0].pin, own);
    assert_eq!(located[0].label, "@agent");
    assert!(located[0].person.as_ref().is_some_and(|p| p.is_self));
    assert_eq!(located[1].label, "@Jana");
    assert_eq!(
        located[1].person.as_ref().map(|p| p.id.as_str()),
        Some(jana.as_str())
    );
    assert!(!located[1].names_reader);
    let units: Vec<u16> = body.encode_utf16().collect();
    let range = located[1].start_utf16 as usize..located[1].end_utf16 as usize;
    assert_eq!(String::from_utf16(&units[range]).unwrap(), person.source);
    assert_eq!(located[0].start_utf8, "é ".len() as u64);
}
