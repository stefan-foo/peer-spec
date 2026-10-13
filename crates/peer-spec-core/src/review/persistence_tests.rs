//! Retained evidence in both shapes (SPEC-016 A2): rows recorded before schema 28 keep their
//! `replacements` and their group digests byte for byte; new rows record `entries`; a revert
//! origin is stored and verified through its own columns.
use super::*;
use crate::review::test_support::ProposalFixture as Fixture;

/// Evidence as builds before schema 28 wrote it, with the group digests those builds computed
/// (recorded from the unchanged encoder before the entries shape existed).
fn retained_evidence(origin: &str, proposal_id: &str, predecessor: &str) -> String {
    let (a, b) = ("a".repeat(64), "b".repeat(64));
    format!(
        r#"{{"summary":{{"ordinal":0,"proposal_id":"{proposal_id}","predecessor_id":{predecessor},"conversation_id":"d1","specification_id":"s1",{origin},"rationale":"Tighten the design.","group_digest":"","base_revision":"","affected_paths":["design.md"],"status":"Pending","operation_status":null,"diagnostic":null}},"root_identity":"windows-v1:root","inventory":[{{"relative_path":"design.md","digest":"{a}","identity":"windows-v1:file","size":12}}],"replacements":[{{"relative_path":"design.md","before_digest":"{a}","after_digest":"{b}"}}]}}"#
    )
}

#[test]
fn retained_replacements_read_as_modified_entries_with_unchanged_group_digests() {
    let local = retained_evidence(
        r#""run_id":"00000000-0000-4000-8000-000000000002""#,
        "00000000-0000-4000-8000-000000000001",
        "null",
    );
    let peer = retained_evidence(
        r#""publication":{"person_id":"ana","person_label":"Ana","agent_provider":"codex","agent_model":"gpt-5","session":"00000000-0000-4000-8000-000000000004","operation":"00000000-0000-4000-8000-000000000005"}"#,
        "00000000-0000-4000-8000-000000000003",
        r#""00000000-0000-4000-8000-000000000001""#,
    );
    for (evidence, retained) in [
        (
            local,
            "b37e8d37a9b9df4879ae5ad77fe8118288e1696fe102c2e9d0e5a766b741317c",
        ),
        (
            peer,
            "71d134d27240e427922353770d6e1eb0890ac8ec3d6ccc6993edf7017fb8a369",
        ),
    ] {
        let proposal: Proposal = serde_json::from_str(&evidence).unwrap();
        assert_eq!(proposal.shape, EvidenceShape::Replacements);
        assert_eq!(
            proposal.entries,
            [Entry::modified(
                "design.md".into(),
                "a".repeat(64),
                "b".repeat(64)
            )]
        );
        assert_eq!(group_digest(&proposal).unwrap(), retained);
        assert_eq!(
            base_revision(&proposal.inventory),
            "267de162ed8dc3f1b297153f09023b696b9a67acbb7bafa2ac74181b7e2182d7"
        );
        // The same files under the entries shape belong to another domain.
        let mut entries = proposal.clone();
        entries.shape = EvidenceShape::Entries;
        assert_ne!(group_digest(&entries).unwrap(), retained);
        // Written back, the evidence keeps its own shape.
        let written = serde_json::to_value(&proposal).unwrap();
        let stored = serde_json::from_str::<serde_json::Value>(&evidence).unwrap();
        assert_eq!(written["replacements"], stored["replacements"]);
        assert!(written.get("entries").is_none());
    }
}

/// A store row with retained `replacements` evidence loads, verifies, previews and is accepted
/// as `Modified` entries; its row is never rewritten.
#[test]
fn a_retained_replacements_row_loads_and_is_accepted() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let detail = fixture.propose(&app);
    let id = detail.summary.proposal_id.clone();
    let db = fixture.database();
    let mut retained = load(&db, &id).unwrap();
    retained.shape = EvidenceShape::Replacements;
    retained.summary.ordinal = 0;
    retained.summary.group_digest = group_digest(&retained).unwrap();
    let evidence = serde_json::to_string(&retained).unwrap();
    let stored: serde_json::Value = serde_json::from_str(&evidence).unwrap();
    assert!(stored.get("entries").is_none());
    assert!(stored["replacements"][0].get("kind").is_none());
    db.execute(
        "UPDATE proposals SET evidence=?2 WHERE id=?1",
        params![id, evidence],
    )
    .unwrap();
    let loaded = load(&db, &id).unwrap();
    assert_eq!(loaded.shape, EvidenceShape::Replacements);
    assert!(
        loaded
            .entries
            .iter()
            .all(|entry| entry.kind == EntryKind::Modified)
    );
    let reviewed = app.proposal_detail(&id).unwrap();
    assert_eq!(reviewed.summary.group_digest, retained.summary.group_digest);
    assert_eq!(reviewed.files.len(), 2);
    let accepted = fixture.accept(&app, &reviewed).unwrap();
    assert_eq!(accepted.summary.status, ProposalStatus::Accepted);
    let row: String = db
        .query_row("SELECT evidence FROM proposals WHERE id=?1", [&id], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(row, evidence);
}

#[test]
fn evidence_with_neither_or_both_shapes_is_refused() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let id = fixture.propose(&app).summary.proposal_id;
    let db = fixture.database();
    let evidence: serde_json::Value = serde_json::from_str(
        &db.query_row("SELECT evidence FROM proposals WHERE id=?1", [&id], |row| {
            row.get::<_, String>(0)
        })
        .unwrap(),
    )
    .unwrap();
    let mut neither = evidence.clone();
    neither.as_object_mut().unwrap().remove("entries");
    let mut both = evidence.clone();
    both["replacements"] = serde_json::json!([]);
    let mut malformed = evidence;
    malformed["entries"][0]["kind"] = serde_json::json!("Added");
    for invalid in [neither, both, malformed] {
        db.execute(
            "UPDATE proposals SET evidence=?2 WHERE id=?1",
            params![id, invalid.to_string()],
        )
        .unwrap();
        assert!(matches!(
            load(&db, &id),
            Err(WorkbenchError::RecoveryRequired(_))
        ));
    }
}

/// Operation journals recorded before schema 28 hold `replacements` in their application and
/// remaining evidence; both read as `Modified` entries.
#[test]
fn retained_operation_evidence_reads_as_modified_entries() {
    let (a, b, c) = ("a".repeat(64), "b".repeat(64), "c".repeat(64));
    let journal = format!(
        r#"{{"id":"o1","proposal_id":"p1","specification_id":"s1","exchanges":[],"status":"Applied","diagnostic":null,"application":{{"inventory":[],"replacements":[{{"relative_path":"design.md","before_digest":"{a}","after_digest":"{b}"}}]}},"remaining":[{{"relative_path":"design.md","before_digest":"{b}","after_digest":"{c}"}}],"accepted_block_count":1}}"#
    );
    let operation: SourceOperation = serde_json::from_str(&journal).unwrap();
    assert_eq!(
        operation.application.entries,
        [Entry::modified("design.md".into(), a, b.clone())]
    );
    assert_eq!(
        operation.remaining,
        Some(vec![Entry::modified("design.md".into(), b, c)])
    );
    let written = serde_json::to_value(&operation).unwrap();
    assert_eq!(written["application"]["entries"][0]["kind"], "Modified");
    let reread: SourceOperation = serde_json::from_value(written).unwrap();
    assert_eq!(reread.remaining, operation.remaining);

    // An entry of a kind this build does not know is refused, not read as a replacement.
    let mut unknown: serde_json::Value = serde_json::from_str(&journal).unwrap();
    unknown["remaining"][0]["kind"] = serde_json::json!("Renamed");
    assert!(serde_json::from_value::<SourceOperation>(unknown).is_err());
}

/// A revert proposal (SPEC-016 DD-05) stores its reverted proposal and actor in their columns and
/// verifies under `proposal-entries-group`; the store refuses a revert without either.
#[test]
fn a_revert_origin_is_stored_and_verified_through_its_columns() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let accepted = fixture.propose(&app).summary.proposal_id;
    let db = fixture.database();
    let mut revert = load(&db, &accepted).unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    revert.summary.proposal_id = id.clone();
    revert.summary.origin = ProposalOrigin::Revert {
        reverted_proposal_id: accepted.clone(),
        actor_person_id: "self".into(),
    };
    revert.summary.group_digest = group_digest(&revert).unwrap();
    insert(&db, &revert).unwrap();
    let columns: (String, Option<String>, Option<String>, Option<String>) = db
        .query_row(
            "SELECT origin,run_id,person_id,reverted_proposal_id FROM proposals WHERE id=?1",
            [&id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        columns,
        (
            "revert".into(),
            None,
            Some("self".into()),
            Some(accepted.clone())
        )
    );
    let loaded = load(&db, &id).unwrap();
    assert_eq!(loaded.summary.origin, revert.summary.origin);
    let summary = serde_json::to_value(&loaded.summary).unwrap();
    assert_eq!(summary["reverted_proposal_id"], accepted.as_str());
    assert!(summary.get("run_id").is_none());
    // A column that no longer states the evidence's origin is refused.
    db.execute(
        "UPDATE proposals SET reverted_proposal_id=?2 WHERE id=?1",
        params![id, id],
    )
    .unwrap();
    assert!(matches!(
        load(&db, &id),
        Err(WorkbenchError::RecoveryRequired(_))
    ));
    // A revert is only recorded with entries evidence.
    let mut retained_shape = revert.clone();
    retained_shape.shape = EvidenceShape::Replacements;
    assert!(group_digest(&retained_shape).is_err());
    let refused = |reverted: Option<&str>, person: Option<&str>| {
        db.execute(
            "INSERT INTO proposals(id,conversation_id,specification_id,origin,person_id,
                 reverted_proposal_id,evidence,status,digest_version)
             VALUES(?1,?2,?3,'revert',?4,?5,'{}','\"Pending\"',2)",
            params![
                uuid::Uuid::new_v4().to_string(),
                fixture.conversation_id,
                fixture.specification_id,
                person,
                reverted
            ],
        )
        .is_err()
    };
    assert!(refused(None, Some("self")));
    assert!(refused(Some(&accepted), None));
    assert!(!refused(Some(&accepted), Some("self")));
}
