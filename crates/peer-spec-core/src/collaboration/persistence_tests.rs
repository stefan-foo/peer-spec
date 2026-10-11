use super::super::tls::{HostKeyExpectation, PinRefusal};
use super::super::trust::MAX_KNOWN_ENTRIES;
use super::*;

fn database() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    let tx = db.unchecked_transaction().unwrap();
    upgrade_to_17(&tx).unwrap();
    upgrade_to_19(&tx).unwrap();
    tx.commit().unwrap();
    db
}

#[test]
fn schema_19_keeps_remembered_people_and_turns_contributors_into_editors() {
    let db = Connection::open_in_memory().unwrap();
    let tx = db.unchecked_transaction().unwrap();
    upgrade_to_17(&tx).unwrap();
    tx.execute(
        "INSERT INTO known_people VALUES(?1,'Bob',5,7,'Contributor'),(?2,'Ann',1,1,'Viewer')",
        [pin(1).to_string(), pin(2).to_string()],
    )
    .unwrap();
    upgrade_to_19(&tx).unwrap();
    let people = SqliteTrustStore::new(&tx).people().unwrap();
    assert_eq!(people.get(&pin(1)).unwrap().last_role, MemberRole::Editor);
    assert_eq!(people.get(&pin(1)).unwrap().first_admitted_ms, 5);
    assert_eq!(people.get(&pin(2)).unwrap().last_role, MemberRole::Viewer);
    SqliteTrustStore::new(&tx)
        .remember_person(pin(3), "Cy", MemberRole::Commenter, 9)
        .unwrap();
    let bound: i64 = tx
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='trigger' AND name='known_people_bound'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(bound, 1);
}

fn pin(index: usize) -> KeyPin {
    let mut bytes = [0; 32];
    bytes[..8].copy_from_slice(&(index as u64).to_be_bytes());
    KeyPin::from(bytes)
}

#[test]
fn trust_writes_commit_with_admission_and_forget_and_roll_back_with_revocation() {
    let db = database();
    db.execute_batch("CREATE TABLE security_receipts(id INTEGER PRIMARY KEY);")
        .unwrap();
    let guest = pin(1);
    let host = pin(2);
    let session = WireUuid(uuid::Uuid::new_v4());
    let tx = db.unchecked_transaction().unwrap();
    tx.execute("INSERT INTO security_receipts VALUES(1)", [])
        .unwrap();
    let trust = SqliteTrustStore::new(&tx);
    trust
        .remember_person(guest, "Bob", MemberRole::Editor, 10)
        .unwrap();
    trust.remember_host(host, "Host", session).unwrap();
    tx.rollback().unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM known_people", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM known_hosts", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM security_receipts", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );

    let tx = db.unchecked_transaction().unwrap();
    tx.execute("INSERT INTO security_receipts VALUES(1)", [])
        .unwrap();
    let trust = SqliteTrustStore::new(&tx);
    trust
        .remember_person(guest, "Bob", MemberRole::Editor, 10)
        .unwrap();
    trust
        .remember_person(guest, "Robert", MemberRole::Viewer, 20)
        .unwrap();
    trust.remember_host(host, "Host", session).unwrap();
    tx.commit().unwrap();

    let tx = db.unchecked_transaction().unwrap();
    let trust = SqliteTrustStore::new(&tx);
    let people = trust.people().unwrap();
    let person = people.get(&guest).unwrap();
    assert_eq!(
        (
            person.first_admitted_ms,
            person.last_admitted_ms,
            person.last_role
        ),
        (10, 20, MemberRole::Viewer)
    );
    assert_eq!(person.label, "Robert");
    assert_eq!(
        trust.remember_person(guest, "Robert", MemberRole::Viewer, 19),
        Err(TrustStoreError::InvalidAdmissionTime)
    );
    let hosts = trust.hosts().unwrap();
    assert_eq!(
        hosts.expectation(session, None),
        Ok(HostKeyExpectation::Pinned(host))
    );
    assert!(matches!(
        hosts.expectation(session, Some(pin(3))),
        Err(PinRefusal::HostKeyChanged { .. })
    ));
    assert!(trust.forget_person(&guest).unwrap());
    assert!(trust.forget_host(&host).unwrap());
    tx.execute("DELETE FROM security_receipts WHERE id=1", [])
        .unwrap();
    tx.rollback().unwrap();
    let tx = db.unchecked_transaction().unwrap();
    let trust = SqliteTrustStore::new(&tx);
    assert!(trust.people().unwrap().get(&guest).is_some());
    assert!(trust.forget_person(&guest).unwrap());
    assert!(trust.forget_host(&host).unwrap());
    tx.execute("DELETE FROM security_receipts WHERE id=1", [])
        .unwrap();
    tx.commit().unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM known_people", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM known_hosts", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn both_trust_stores_are_bounded_without_evicting_authority_and_allow_existing_updates() {
    let db = database();
    let tx = db.unchecked_transaction().unwrap();
    let session = WireUuid(uuid::Uuid::new_v4());
    // Fill directly to exercise the database bounds as well as the adapter bounds.
    for index in 0..MAX_KNOWN_ENTRIES {
        tx.execute(
            "INSERT INTO known_people VALUES(?1,'Person',1,1,'Viewer')",
            [pin(index).to_string()],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO known_hosts VALUES(?1,'Host',?2)",
            params![pin(index).to_string(), session.to_string()],
        )
        .unwrap();
    }
    let trust = SqliteTrustStore::new(&tx);
    assert_eq!(
        trust.remember_person(pin(1000), "New", MemberRole::Viewer, 2),
        Err(TrustStoreError::Full)
    );
    assert_eq!(
        trust.remember_host(pin(1000), "New", session),
        Err(TrustStoreError::Full)
    );
    assert!(
        tx.execute(
            "INSERT INTO known_people VALUES(?1,'New',1,1,'Viewer')",
            [pin(1000).to_string()]
        )
        .is_err()
    );
    assert!(
        tx.execute(
            "INSERT INTO known_hosts VALUES(?1,'New',?2)",
            params![pin(1000).to_string(), session.to_string()]
        )
        .is_err()
    );
    trust
        .remember_person(pin(0), "Updated", MemberRole::Editor, 2)
        .unwrap();
    trust.remember_host(pin(0), "Updated", session).unwrap();
    trust.forget_person(&pin(1)).unwrap();
    trust.forget_host(&pin(1)).unwrap();
    trust
        .remember_person(pin(1000), "New", MemberRole::Viewer, 2)
        .unwrap();
    trust.remember_host(pin(1000), "New", session).unwrap();
    tx.commit().unwrap();
}

#[test]
fn corrupt_trust_records_and_invalid_labels_do_not_supply_authority_defaults() {
    let db = database();
    let tx = db.unchecked_transaction().unwrap();
    let trust = SqliteTrustStore::new(&tx);
    assert_eq!(
        trust.remember_person(pin(0), " ", MemberRole::Viewer, 1),
        Err(TrustStoreError::Label)
    );
    assert_eq!(
        trust.remember_host(pin(0), &"é".repeat(65), WireUuid(uuid::Uuid::new_v4())),
        Err(TrustStoreError::Label)
    );
    tx.execute_batch("PRAGMA ignore_check_constraints=ON; INSERT INTO known_people VALUES('bad','Bob',1,1,'Viewer'); INSERT INTO known_hosts VALUES('bad','Host','bad');").unwrap();
    assert!(matches!(
        trust.people(),
        Err(TrustStoreError::InvalidStoredState)
    ));
    assert!(matches!(
        trust.hosts(),
        Err(TrustStoreError::InvalidStoredState)
    ));
}
