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
    let jana = encode(&pin(2), "@Jana [x]_*");
    assert_eq!(jana, format!("[@Jana x](peer-person:{})", pin(2)));
    let body = format!(
        "Café 🚀 ask {jana}\n\n`{jana}`\n\n```\n{jana}\n```\n\n> {jana}\n\n\
         [@x](peer-person:not-a-pin) [@y](peer-agent:{})",
        pin(1)
    );
    let tokens = decode(&body);
    assert_eq!(tokens.len(), 1, "{tokens:?}");
    assert_eq!(
        (tokens[0].pin, tokens[0].words.as_str()),
        (pin(2), "@Jana x")
    );
    assert_eq!(&body[tokens[0].range.clone()], jana);
}

/// An older build, or any rendering without a reader, shows the link's words as plain text.
#[test]
fn without_a_reader_a_token_reads_as_its_plain_words() {
    let html = crate::reader::render_message(&format!("Hi {}", encode(&pin(2), "@Jana")));
    assert_eq!(html, "<p>Hi <span>@Jana</span></p>\n");
}

/// SCN-368: each reader sees "@‹Name›" for a person and their own name highlighted.
#[test]
fn tokens_are_labelled_for_each_reader() {
    let body = format!(
        "{} {}",
        encode(&pin(2), "@Jana"),
        encode(&pin(1), "@Alex")
    );
    let span = |pin: KeyPin, class: &str, label: &str| {
        format!(
            "<span class=\"{class}\" data-ps-peer=\"person\" data-ps-peer-pin=\"{pin}\">{label}</span>"
        )
    };
    let alex = crate::reader::render_discussion_message(
        &body,
        &alexs_reader(),
        &no_references(),
        None,
        None,
    );
    for expected in [
        span(pin(2), "peer-token", "@Jana"),
        span(pin(1), "peer-token is-reader", "@Alex"),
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
    let jana = crate::reader::render_discussion_message(&body, &jana, &no_references(), None, None);
    for expected in [
        span(pin(2), "peer-token is-reader", "@Jana"),
        span(pin(1), "peer-token", "@Alex"),
    ] {
        assert!(jana.contains(&expected), "{expected} in {jana}");
    }
}

#[test]
fn the_composer_encodes_pins_and_locates_tokens_with_their_people() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    assert!(matches!(
        app.encode_peer_token("self"),
        Err(WorkbenchError::InvalidInput(_))
    ));
    let jana = {
        let state = app.writer().unwrap();
        crate::people::upsert_remote(&state.store.connection, &pin(2), "Jana").unwrap()
    };
    let person = app.encode_peer_token(jana.as_str()).unwrap();
    assert_eq!(
        person,
        EncodedPeerToken {
            source: format!("[@Jana](peer-person:{})", pin(2)),
            label: "@Jana".into(),
            pin: pin(2).to_string(),
        }
    );
    assert!(matches!(
        app.encode_peer_token("unknown"),
        Err(WorkbenchError::NotFound(_))
    ));

    assert!(app.locate_peer_tokens("no tokens").unwrap().is_empty());
    let body = format!("é {}", person.source);
    let located = app.locate_peer_tokens(&body).unwrap();
    assert_eq!(located.len(), 1);
    assert_eq!(located[0].label, "@Jana");
    assert_eq!(
        located[0].person.as_ref().map(|p| p.id.as_str()),
        Some(jana.as_str())
    );
    assert!(!located[0].names_reader);
    let units: Vec<u16> = body.encode_utf16().collect();
    let range = located[0].start_utf16 as usize..located[0].end_utf16 as usize;
    assert_eq!(String::from_utf16(&units[range]).unwrap(), person.source);
    assert_eq!(located[0].start_utf8, "é ".len() as u64);
}

/// Reading messages does not depend on collaboration: a key file that cannot be used leaves the
/// reader without its own pin instead of failing the read, and known people still resolve.
#[test]
fn an_unusable_device_key_does_not_fail_reading_tokens() {
    let directory =
        std::env::temp_dir().join(format!("peer-token-reader-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(
        directory.join(crate::collaboration::identity::USER_KEY_FILE),
        b"damaged",
    )
    .unwrap();
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "CREATE TABLE people(id TEXT, label TEXT, is_self INTEGER, pin TEXT);
             INSERT INTO people VALUES ('self','Me',1,NULL),('jana','Jana',0,'{}');",
            pin(2)
        ))
        .unwrap();
    let reader = PeerTokenReader::load(&connection, &directory).unwrap();
    assert!(reader.own.is_none());
    let shown = reader.presentation(&pin(2), "@J");
    assert_eq!(shown.label, "@Jana");
    assert!(!shown.names_reader);
    std::fs::remove_dir_all(directory).unwrap();
}
