//! Known-person direct admission, name-with-another-key refusal, first-time routes, store bounds
//! and the known-host expectation.
use super::*;

fn pin(byte: u8) -> KeyPin {
    KeyPin::from([byte; 32])
}

fn session(last: u8) -> WireUuid {
    WireUuid::parse(&format!("00000000-0000-4000-8000-0000000000{last:02x}")).unwrap()
}

#[test]
fn a_remembered_key_is_admitted_directly_with_its_last_role() {
    let mut people = KnownPeople::new();
    people
        .remember(pin(1), "Bob", MemberRole::Viewer, 10)
        .unwrap();
    people
        .remember(pin(1), "Bob", MemberRole::Contributor, 20)
        .unwrap();
    for mode in [JoinMode::Secured, JoinMode::Open] {
        assert_eq!(
            people.route(&pin(1), "anything", mode),
            Ok(AdmissionRoute::KnownPerson {
                label: "Bob".into(),
                role: MemberRole::Contributor
            })
        );
    }
    let person = people.get(&pin(1)).unwrap();
    assert_eq!(
        (person.first_admitted_ms, person.last_admitted_ms),
        (10, 20)
    );
}

#[test]
fn a_known_name_on_another_key_is_refused_with_the_known_label() {
    let mut people = KnownPeople::new();
    people
        .remember(pin(1), "Bob", MemberRole::Viewer, 10)
        .unwrap();
    for presented in ["Bob", "bob", "BOB"] {
        assert_eq!(
            people.route(&pin(2), presented, JoinMode::Open),
            Err(AdmissionRefusal::NameConflict {
                known_label: "Bob".into(),
                known_pin: pin(1)
            })
        );
    }
    assert!(people.get(&pin(2)).is_none());
}

#[test]
fn first_time_devices_follow_the_session_mode() {
    let people = KnownPeople::new();
    assert_eq!(
        people.route(&pin(3), "Ana", JoinMode::Secured),
        Ok(AdmissionRoute::CompareCodeThenAdmit)
    );
    assert_eq!(
        people.route(&pin(3), "Ana", JoinMode::Open),
        Ok(AdmissionRoute::Admit)
    );
}

#[test]
fn forget_removes_direct_admission_and_stores_are_bounded() {
    let mut people = KnownPeople::new();
    people
        .remember(pin(1), "Bob", MemberRole::Viewer, 1)
        .unwrap();
    assert!(people.forget(&pin(1)));
    assert!(!people.forget(&pin(1)));
    assert_eq!(
        people.route(&pin(1), "Bob", JoinMode::Secured),
        Ok(AdmissionRoute::CompareCodeThenAdmit)
    );
    assert_eq!(
        people.remember(pin(1), " ", MemberRole::Viewer, 1),
        Err(TrustStoreError::Label)
    );
    assert_eq!(
        people.remember(
            pin(1),
            &"x".repeat(MAX_LABEL_BYTES + 1),
            MemberRole::Viewer,
            1
        ),
        Err(TrustStoreError::Label)
    );

    for index in 0..MAX_KNOWN_ENTRIES {
        let mut bytes = [0; 32];
        bytes[..8].copy_from_slice(&(index as u64).to_be_bytes());
        people
            .remember(
                KeyPin::from(bytes),
                &format!("p{index}"),
                MemberRole::Viewer,
                1,
            )
            .unwrap();
    }
    assert_eq!(
        people.remember(pin(0xff), "late", MemberRole::Viewer, 1),
        Err(TrustStoreError::Full)
    );
}

#[test]
fn known_hosts_pin_the_session_and_refuse_a_changed_invitation_key() {
    let mut hosts = KnownHosts::new();
    assert_eq!(
        hosts.expectation(session(1), None),
        Ok(HostKeyExpectation::FirstSeen)
    );
    assert_eq!(
        hosts.expectation(session(1), Some(pin(9))),
        Ok(HostKeyExpectation::Pinned(pin(9)))
    );
    hosts.remember(pin(9), "Host", session(1)).unwrap();
    assert_eq!(
        hosts.expectation(session(1), None),
        Ok(HostKeyExpectation::Pinned(pin(9)))
    );
    assert_eq!(
        hosts.expectation(session(1), Some(pin(8))),
        Err(PinRefusal::HostKeyChanged {
            expected: pin(9),
            presented: pin(8)
        })
    );
    assert_eq!(
        hosts.expectation(session(2), None),
        Ok(HostKeyExpectation::FirstSeen)
    );
    assert!(hosts.forget(&pin(9)));
    assert_eq!(
        hosts.expectation(session(1), Some(pin(8))),
        Ok(HostKeyExpectation::Pinned(pin(8)))
    );
}
