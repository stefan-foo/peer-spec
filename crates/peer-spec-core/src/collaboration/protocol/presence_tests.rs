//! Presence messages: exact bytes and the entry and path bounds that keep a full state within
//! the presence frame.
use super::*;
use crate::collaboration::protocol::frame::{ConnectionPath, FrameLimits};
use crate::collaboration::protocol::hello::{Hello, negotiate};
use crate::collaboration::protocol::scalar::WireUuid;

fn presence_limits() -> FrameLimits {
    FrameLimits::negotiated(
        ConnectionPath::Presence,
        &negotiate(&Hello::local(), &Hello::local()).unwrap(),
    )
}

#[test]
fn a_full_presence_state_fits_the_presence_frame() {
    let entry = |member: Option<WireUuid>| PresenceEntry {
        member,
        file: Some("x".repeat(MAX_PRESENCE_FILE_BYTES)),
    };
    let mut entries = vec![entry(None)];
    entries.extend((1..MAX_PRESENCE_ENTRIES).map(|_| entry(Some(WireUuid(uuid::Uuid::new_v4())))));
    let state = PresenceState { entries };
    let mut out = Vec::new();
    state.encode(&presence_limits(), &mut out).unwrap();
    assert_eq!(PresenceState::decode_payload(&out[5..]), Ok(state.clone()));

    let mut crowded = state;
    crowded.entries.push(entry(None));
    assert!(crowded.encode(&presence_limits(), &mut Vec::new()).is_err());
}

#[test]
fn updates_carry_a_bounded_file_or_none() {
    let mut out = Vec::new();
    PresenceUpdate { file: None }
        .encode(&presence_limits(), &mut out)
        .unwrap();
    assert_eq!(&out[5..], b"{}");
    let long = "y".repeat(MAX_PRESENCE_FILE_BYTES + 1);
    assert_eq!(presence_file(Some(long.clone())), None);
    assert_eq!(presence_file(Some("a.md".into())), Some("a.md".into()));
    let update = PresenceUpdate { file: Some(long) };
    assert!(update.encode(&presence_limits(), &mut Vec::new()).is_err());
}
