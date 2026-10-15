//! Presence messages: exact bytes and the entry, path, code-context and activity bounds that keep
//! a full state within the presence frame, and stripping for a peer without `presence-activity`.
use super::*;
use crate::collaboration::protocol::frame::{ConnectionPath, FrameLimits};
use crate::collaboration::protocol::hello::{Hello, ReceiveLimits, negotiate};
use crate::collaboration::protocol::scalar::WireUuid;
use crate::collaboration::share::{MAX_ELAPSED_MS, PresenceActivity, PresenceTyping};

fn presence_limits() -> FrameLimits {
    FrameLimits::negotiated(
        ConnectionPath::Presence,
        &negotiate(&Hello::local(), &Hello::local()).unwrap(),
    )
}

fn discussion() -> WireUuid {
    WireUuid(uuid::Uuid::from_bytes([0xab; 16]))
}

fn full_activity() -> Option<PresenceActivity> {
    Some(PresenceActivity {
        discussion: discussion(),
        elapsed_ms: MAX_ELAPSED_MS,
        waiting_for_owner: true,
    })
}

fn typing() -> Option<PresenceTyping> {
    Some(PresenceTyping {
        discussion: discussion(),
    })
}

fn full_repository() -> RepositoryState {
    RepositoryState {
        branch: Some("b".repeat(MAX_PRESENCE_BRANCH_BYTES)),
        head: Some("f".repeat(64)),
        outside_spec_changes: true,
    }
}

#[test]
fn a_full_presence_state_with_activity_and_typing_fits_the_presence_frame() {
    let entry = |member: Option<WireUuid>| PresenceEntry {
        member,
        file: Some("x".repeat(MAX_PRESENCE_FILE_BYTES)),
        repository: Some(full_repository()),
        activity: full_activity(),
        typing: typing(),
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
fn the_largest_update_fits_the_minimum_presence_frame() {
    let update = PresenceUpdate {
        file: Some("x".repeat(MAX_PRESENCE_FILE_BYTES)),
        repository: Some(full_repository()),
        activity: full_activity(),
        typing: typing(),
    };
    let bytes = serde_json::to_vec(&update).unwrap();
    assert!(bytes.len() <= ReceiveLimits::MINIMUM.presence_frame_bytes as usize);
}

#[test]
fn updates_carry_a_bounded_file_or_none() {
    let mut out = Vec::new();
    PresenceUpdate {
        file: None,
        repository: None,
        activity: None,
        typing: None,
    }
    .encode(&presence_limits(), &mut out)
    .unwrap();
    assert_eq!(&out[5..], b"{}");
    let long = "y".repeat(MAX_PRESENCE_FILE_BYTES + 1);
    assert_eq!(presence_file(Some(long.clone())), None);
    assert_eq!(presence_file(Some("a.md".into())), Some("a.md".into()));
    let update = PresenceUpdate {
        file: Some(long),
        repository: None,
        activity: None,
        typing: None,
    };
    assert!(update.encode(&presence_limits(), &mut Vec::new()).is_err());
}

#[test]
fn updates_carry_a_bounded_code_context() {
    let head = "0123456789abcdef0123456789abcdef01234567".to_owned();
    let update = PresenceUpdate {
        file: None,
        repository: Some(RepositoryState {
            branch: Some("main".into()),
            head: Some(head.clone()),
            outside_spec_changes: false,
        }),
        activity: None,
        typing: None,
    };
    let mut out = Vec::new();
    update.encode(&presence_limits(), &mut out).unwrap();
    assert_eq!(
        &out[5..],
        format!(
            r#"{{"repository":{{"branch":"main","head":"{head}","outside_spec_changes":false}}}}"#
        )
        .as_bytes()
    );
    assert_eq!(PresenceUpdate::decode_payload(&out[5..]), Ok(update));

    // A long branch is shortened at a character boundary; an invalid HEAD is no code context.
    let long = format!("{}é", "a".repeat(MAX_PRESENCE_BRANCH_BYTES - 1));
    let shortened = presence_repository(Some(RepositoryState {
        branch: Some(long),
        head: None,
        outside_spec_changes: false,
    }))
    .unwrap();
    assert_eq!(
        shortened.branch.as_deref(),
        Some("a".repeat(MAX_PRESENCE_BRANCH_BYTES - 1).as_str())
    );
    assert_eq!(
        presence_repository(Some(RepositoryState {
            branch: None,
            head: Some("HEAD".into()),
            outside_spec_changes: false,
        })),
        None
    );
    let invalid = PresenceUpdate {
        file: None,
        repository: Some(RepositoryState {
            branch: None,
            head: Some(head.to_uppercase()),
            outside_spec_changes: false,
        }),
        activity: None,
        typing: None,
    };
    assert!(invalid.encode(&presence_limits(), &mut Vec::new()).is_err());
}

#[test]
fn activity_and_typing_have_exact_bytes_and_are_stripped_for_an_older_peer() {
    let update = PresenceUpdate {
        file: None,
        repository: None,
        activity: Some(PresenceActivity {
            discussion: discussion(),
            elapsed_ms: 12_000,
            waiting_for_owner: false,
        }),
        typing: typing(),
    };
    let id = discussion().to_string();
    let mut out = Vec::new();
    update
        .clone()
        .for_peer(true)
        .encode(&presence_limits(), &mut out)
        .unwrap();
    assert_eq!(
        &out[5..],
        format!(
            r#"{{"activity":{{"discussion":"{id}","elapsed_ms":12000,"waiting_for_owner":false}},"typing":{{"discussion":"{id}"}}}}"#
        )
        .as_bytes()
    );
    assert_eq!(
        PresenceUpdate::decode_payload(&out[5..]),
        Ok(update.clone())
    );
    // SCN-358: a peer without the capability gets neither field, so its strict decoder accepts it.
    let mut stripped = Vec::new();
    update
        .for_peer(false)
        .encode(&presence_limits(), &mut stripped)
        .unwrap();
    assert_eq!(&stripped[5..], b"{}");

    let state = PresenceState {
        entries: vec![PresenceEntry {
            member: None,
            file: Some("a.md".into()),
            repository: None,
            activity: full_activity(),
            typing: typing(),
        }],
    }
    .for_peer(false);
    assert_eq!(state.entries[0].activity, None);
    assert_eq!(state.entries[0].typing, None);
    assert_eq!(state.entries[0].file.as_deref(), Some("a.md"));
}

#[test]
fn an_age_beyond_the_integer_bound_is_refused() {
    let update = PresenceUpdate {
        file: None,
        repository: None,
        activity: Some(PresenceActivity {
            discussion: discussion(),
            elapsed_ms: MAX_ELAPSED_MS + 1,
            waiting_for_owner: false,
        }),
        typing: None,
    };
    assert!(update.encode(&presence_limits(), &mut Vec::new()).is_err());
}
