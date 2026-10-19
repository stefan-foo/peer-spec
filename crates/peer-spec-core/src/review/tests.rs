//! Real SQLite and disposable source files exercise the public proposal decision boundary.
//! Completed run captures are fixtures; these tests do not claim live provider acceptance.
use super::*;

use super::test_support::{ProposalFixture as Fixture, ProposedEdit};

#[test]
fn accepted_atomic_replacement_preserves_unedited_discussion_after_restart() {
    use crate::anchors::{AnchorResolution, Utf16Range};
    use crate::discussions::DiscussionAttachment;
    let fixture = Fixture::new();
    let app = fixture.app();
    let document = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let draft = app
        .start_discussion_draft(
            &fixture.specification_id,
            &uuid::Uuid::new_v4().to_string(),
            "README.md",
            &document.revision,
            Utf16Range::new(12, 19),
        )
        .unwrap();
    let draft = app
        .save_draft(
            &draft.id,
            draft.revision,
            "Retain passage",
            "Discuss this passage",
        )
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let before = app
        .read_discussion_anchor(&draft.id, None)
        .unwrap()
        .unwrap();
    assert_eq!(before.original.selected_source(), "Café 🚀");
    let proposal = fixture.propose(&app);
    fixture.accept(&app, &proposal).unwrap();
    drop(app);
    let app = fixture.app();
    let after = app
        .read_discussion_anchor(&draft.id, None)
        .unwrap()
        .unwrap();
    assert_eq!(before.original, after.original);
    assert_eq!(after.attachment_version, 1);
    assert!(
        matches!(after.current, DiscussionAttachment::Located(AnchorResolution::Attached(attachment)) if attachment.range().start() == 11 && attachment.range().end() == 21)
    );
}

#[test]
fn coherent_acceptance_preserves_exact_bytes_origin_history_and_idempotency() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    assert_eq!(proposal.summary.conversation_id, fixture.conversation_id);
    assert_eq!(
        proposal.files[0].before_source.as_deref(),
        Some("# Original\r\nCafé 🚀\r\n")
    );
    assert!(matches!(
        app.accept_proposal(
            &proposal.summary.proposal_id,
            "unseen",
            &proposal.summary.base_revision
        ),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(
        fixture.accept(&app, &proposal).unwrap().summary.status,
        ProposalStatus::Accepted
    );
    assert_eq!(
        std::fs::read(fixture.root.join("spec/README.md")).unwrap(),
        b"# Revised\r\nCaf\xc3\xa9 \xf0\x9f\x9a\x80\r\n"
    );
    assert_eq!(
        std::fs::read(fixture.root.join("spec/rules.yaml")).unwrap(),
        b"enabled: true\n"
    );
    assert_eq!(
        app.list_documents(&fixture.specification_id).unwrap().len(),
        2
    );
    std::fs::write(fixture.root.join("spec/README.md"), "Later external edit").unwrap();
    drop(app);
    let app = fixture.app();
    assert_eq!(
        fixture.accept(&app, &proposal).unwrap().summary.status,
        ProposalStatus::Accepted
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
        "Later external edit"
    );
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .files[0]
            .before_source,
        proposal.files[0].before_source
    );
    assert_eq!(
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn rejection_and_revised_versions_never_rewrite_earlier_evidence_or_source() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let original = fixture.propose(&app);
    let revised = crate::review::test_support::publish_edits(
        &app,
        &fixture.run_id,
        &uuid::Uuid::new_v4().to_string(),
        Some(original.summary.proposal_id.clone()),
        "Revised explanation",
        fixture.edits(),
    )
    .unwrap();
    app.reject_proposal(
        &original.summary.proposal_id,
        &original.summary.group_digest,
        &original.summary.base_revision,
    )
    .unwrap();
    assert_eq!(
        app.list_proposals(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        app.read_proposal(&original.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Rejected
    );
    assert_eq!(
        app.read_proposal(&revised.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Pending
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
        "enabled: false\n"
    );
    assert!(matches!(
        crate::review::test_support::publish_edits(
            &app,
            &fixture.run_id,
            &original.summary.proposal_id,
            None,
            "Changed same immutable identity",
            fixture.edits()
        ),
        Err(WorkbenchError::Conflict(_))
    ));
}

#[test]
fn unrelated_new_files_and_same_bytes_atomic_saves_allow_acceptance() {
    for replace_identity in [false, true] {
        let fixture = Fixture::new();
        let app = fixture.app();
        let proposal = fixture.propose(&app);
        if replace_identity {
            std::fs::rename(
                fixture.root.join("spec/README.md"),
                fixture.root.join("moved.md"),
            )
            .unwrap();
            std::fs::write(
                fixture.root.join("spec/README.md"),
                "# Original\r\nCafé 🚀\r\n",
            )
            .unwrap();
        } else {
            std::fs::write(fixture.root.join("spec/new.json"), "{}\n").unwrap();
        }
        let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
        assert!(preview.changed_paths.is_empty());
        assert!(preview.acceptance_digest.is_some());
        fixture.accept(&app, &proposal).unwrap();
        assert_eq!(
            app.read_proposal(&proposal.summary.proposal_id)
                .unwrap()
                .summary
                .status,
            ProposalStatus::Accepted
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
            "enabled: true\n"
        );
    }
}

#[test]
fn failed_prepare_commit_does_not_change_source_and_all_after_restart_finalizes_once() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let database = fixture.database();
    database.execute_batch("CREATE TRIGGER fail_preparation BEFORE INSERT ON source_reservations BEGIN SELECT RAISE(ABORT,'injected preparation failure'); END;").unwrap();
    assert!(matches!(
        fixture.accept(&app, &proposal),
        Err(WorkbenchError::Storage(_))
    ));
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
        "enabled: false\n"
    );
    database.execute_batch("DROP TRIGGER fail_preparation; CREATE TRIGGER fail_finalization BEFORE UPDATE ON proposals WHEN NEW.status='\"Accepted\"' BEGIN SELECT RAISE(ABORT,'injected finalization failure'); END;").unwrap();
    assert!(matches!(
        fixture.accept(&app, &proposal),
        Err(WorkbenchError::Storage(_))
    ));
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
        "enabled: true\n"
    );
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .operation_status,
        Some(SourceOperationStatus::Preparing)
    );
    database
        .execute_batch("DROP TRIGGER fail_finalization;")
        .unwrap();
    drop(app);
    let app = fixture.app();
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Accepted
    );
    app.recover_source_review(&fixture.specification_id)
        .unwrap();
    assert_eq!(
        database
            .query_row("SELECT count(*) FROM source_operations", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        database
            .query_row("SELECT count(*) FROM source_reservations", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn external_edit_between_file_exchanges_keeps_partial_result_reserved_across_restart() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let path = fixture.root.join("spec/rules.yaml");
    // After the first file (README.md) was exchanged, an editor changes the second target.
    let edited = crate::journal::faults::arm_action(
        app.data_directory(),
        super::test_support::installed_completion(),
        crate::journal::Phase::BeforeRecord,
        1,
        move || std::fs::write(path, "external: retained\n").unwrap(),
    );
    assert!(matches!(
        fixture.accept(&app, &proposal),
        Err(WorkbenchError::RecoveryRequired(_))
    ));
    assert!(edited.fired());
    drop(app);
    let app = fixture.app();
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .operation_status,
        Some(SourceOperationStatus::RecoveryRequired)
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
        "external: retained\n"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
        "# Revised\r\nCafé 🚀\r\n"
    );
    let fresh = super::test_support::publish_edits(
        &app,
        &fixture.run_id,
        &uuid::Uuid::new_v4().to_string(),
        None,
        "Revise the retained text",
        vec![ProposedEdit {
            relative_path: "rules.yaml".into(),
            expected_revision: crate::files::digest(b"external: retained\n"),
            after_source: "enabled: true\n".into(),
        }],
    )
    .unwrap();
    assert!(matches!(
        fixture.accept(&app, &fresh),
        Err(WorkbenchError::RecoveryRequired(_))
    ));
    assert!(
        app.reject_proposal(
            &proposal.summary.proposal_id,
            &proposal.summary.group_digest,
            &proposal.summary.base_revision
        )
        .is_err()
    );
}

#[test]
fn edit_racing_the_atomic_exchange_is_preserved_in_displaced_file_and_never_accepted() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let path = fixture.root.join("spec/README.md");
    // After the replacement of README.md is journaled and before it happens, an editor saves it.
    let raced = crate::journal::faults::arm_action(
        app.data_directory(),
        super::test_support::replacement_intent(),
        crate::journal::Phase::AfterRecord,
        1,
        move || std::fs::write(path, "Racing editor bytes\n").unwrap(),
    );
    assert!(matches!(
        fixture.accept(&app, &proposal),
        Err(WorkbenchError::RecoveryRequired(_))
    ));
    assert!(raced.fired());
    let displaced = std::fs::read_dir(fixture.root.join("spec/.peer-spec"))
        .unwrap()
        .flat_map(|entry| std::fs::read_dir(entry.unwrap().path()).unwrap())
        .map(Result::unwrap)
        .map(|entry| std::fs::read_to_string(entry.path()).unwrap())
        .collect::<Vec<_>>();
    assert!(
        displaced
            .iter()
            .any(|bytes| bytes == "Racing editor bytes\n")
    );
    drop(app);
    let app = fixture.app();
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .operation_status,
        Some(SourceOperationStatus::RecoveryRequired)
    );
}

#[test]
fn conflict_comparison_keeps_first_external_bytes_after_further_edits_and_restart() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    std::fs::write(
        fixture.root.join("spec/README.md"),
        b"External \xff bytes\r\n",
    )
    .unwrap();
    assert!(matches!(
        fixture.accept(&app, &proposal),
        Err(WorkbenchError::Conflict(_))
    ));
    std::fs::write(fixture.root.join("spec/README.md"), b"Later edit\n").unwrap();
    drop(app);
    let app = fixture.app();
    let conflict = app.read_proposal(&proposal.summary.proposal_id).unwrap();
    assert_eq!(
        conflict.current_files[0].bytes.as_deref(),
        Some(b"External \xff bytes\r\n".as_slice())
    );
    assert_eq!(
        conflict.files[0].before_source,
        proposal.files[0].before_source
    );
    assert_eq!(
        conflict.files[0].after_source,
        proposal.files[0].after_source
    );
}

#[test]
#[ignore = "Explicit disposable native proposal fixture; retains its printed UUID temporary directory"]
fn seed_native_proposal_fixture() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    assert_eq!(proposal.summary.status, ProposalStatus::Pending);
    assert_eq!(
        app.agent_run(&fixture.run_id).unwrap().requested_model,
        crate::agent::ModelRef::codex("fixture")
    );
    drop(app);
    let root = fixture.root.clone();
    // This fixture owns only strings/path values; forgetting it suppresses its test cleanup.
    // No provider, open database, worker or source outside this new directory is retained.
    std::mem::forget(fixture);
    println!("NATIVE_PROPOSAL_FIXTURE={}", root.display());
}

#[test]
#[ignore = "Explicit disposable native history fixture; retains its printed UUID temporary directory"]
fn seed_native_proposal_history_fixture() {
    let fixture = Fixture::new();
    let app = fixture.app();
    for _ in 0..52 {
        fixture.propose(&app);
    }
    {
        let state = app.writer().unwrap();
        let transaction = state.store.connection.unchecked_transaction().unwrap();
        crate::conversations::append_agent_message(
            &transaction,
            &fixture.conversation_id,
            &fixture.run_id,
            "Suggested changes are ready.",
            "codex:fixture",
            &crate::conversations::newest_message_id(&transaction, &fixture.conversation_id),
            &[],
        )
        .unwrap();
        transaction.commit().unwrap();
    }
    drop(app);
    let root = fixture.root.clone();
    std::mem::forget(fixture);
    println!("NATIVE_PROPOSAL_FIXTURE={}", root.display());
}

/// Seeds an owned anchored discussion for the native inline-review walkthrough.
/// The completed run is fixture evidence only; it does not represent a provider result or source decision.
#[test]
#[ignore = "Explicit disposable native inline proposal fixture; retains its printed UUID temporary directory"]
fn seed_native_inline_proposal_fixture() {
    let fixture = Fixture::new_inline();
    let app = fixture.app();
    let anchor = app
        .read_discussion_anchor(&fixture.draft_id, None)
        .unwrap()
        .expect("inline fixture must retain its verified anchor");
    assert_eq!(anchor.original.selected_source(), "Café 🚀");
    let proposal = fixture.propose(&app);
    assert_eq!(proposal.summary.status, ProposalStatus::Pending);
    assert_eq!(proposal.summary.conversation_id, fixture.conversation_id);
    assert_eq!(
        app.agent_run(&fixture.run_id).unwrap().requested_model,
        crate::agent::ModelRef::codex("fixture")
    );
    drop(app);
    let root = fixture.root.clone();
    // This fixture owns only strings/path values; forgetting it suppresses its test cleanup.
    // No provider, open database, worker or source outside this new directory is retained.
    std::mem::forget(fixture);
    println!("NATIVE_INLINE_PROPOSAL_FIXTURE={}", root.display());
}

/// A local run's summary still serializes the original `run_id` field (retained evidence and
/// admission inputs read it back). From schema 28 its evidence records `entries` with kinds and
/// its group digest is the `proposal-entries-group` encoding (SPEC-016 A2), distinct from a peer
/// publication of the same content.
#[test]
fn a_local_run_proposal_records_entries_under_the_entries_digest_domain() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let detail = fixture.propose(&app);
    let summary = serde_json::to_value(&detail.summary).unwrap();
    assert_eq!(summary["run_id"].as_str(), detail.summary.origin.run_id());
    assert!(summary.get("publication").is_none());
    let evidence: serde_json::Value = serde_json::from_str(
        &fixture
            .database()
            .query_row(
                "SELECT evidence FROM proposals WHERE id=?1",
                [&detail.summary.proposal_id],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(evidence.get("replacements").is_none());
    assert_eq!(evidence["entries"][0]["kind"], "Modified");
    let proposal = persistence::load(&fixture.database(), &detail.summary.proposal_id).unwrap();
    assert_eq!(proposal.shape, EvidenceShape::Entries);
    let mut encoder = crate::digest::DigestEncoder::new("proposal-entries-group");
    encoder
        .text(&proposal.summary.proposal_id)
        .optional_text(proposal.summary.predecessor_id.as_deref())
        .text("local_run")
        .text(proposal.summary.origin.run_id().unwrap())
        .text(&proposal.summary.conversation_id)
        .text(&proposal.summary.specification_id)
        .text(&proposal.summary.rationale)
        .text(&proposal.root_identity);
    encode_inventory(&mut encoder, &proposal.inventory);
    encode_entries(&mut encoder, &proposal.entries);
    assert_eq!(encoder.finish(), proposal.summary.group_digest);
    let mut peer = proposal.clone();
    peer.summary.origin = ProposalOrigin::PeerPublication {
        publication: PeerPublication {
            person_id: "person".into(),
            person_label: "Ana".into(),
            agent_provider: "codex".into(),
            agent_model: "gpt-5".into(),
            session: uuid::Uuid::nil().to_string(),
            operation: uuid::Uuid::nil().to_string(),
        },
    };
    assert_ne!(group_digest(&peer).unwrap(), proposal.summary.group_digest);
    let decoded: ProposalSummary =
        serde_json::from_value(serde_json::to_value(&peer.summary).unwrap()).unwrap();
    assert_eq!(decoded.origin, peer.summary.origin);
}

/// A peer's agent edit addresses each file once by its canonical path: two spellings of one file
/// (`./README.md`, `README.md`) are refused as overlapping, and a redundant spelling is recorded
/// as the canonical path.
#[test]
fn a_peer_edit_addresses_each_file_once_by_its_canonical_path() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let base = files::digest(&std::fs::read(fixture.root.join("spec/README.md")).unwrap());
    let edit = |relative_path: &str, text: &str| RemoteEdit {
        relative_path: relative_path.into(),
        kind: RemoteEditKind::Modified,
        base_digest: Some(base.clone()),
        after_source: Some(text.into()),
    };
    let twice = prepare_peer_publication(
        &app.core,
        &fixture.specification_id,
        "Edit the README",
        &[edit("./README.md", "# A\n"), edit("README.md", "# B\n")],
    );
    assert!(matches!(twice, Err(WorkbenchError::InvalidInput(_))));
    let Ok(PeerPreparation::Ready(prepared)) = prepare_peer_publication(
        &app.core,
        &fixture.specification_id,
        "Edit the README",
        &[edit("./README.md", "# A\n")],
    ) else {
        panic!("the edit was not prepared");
    };
    assert_eq!(prepared.entries[0].relative_path, "README.md");
    assert_eq!(prepared.inventory[0].relative_path, "README.md");
}
