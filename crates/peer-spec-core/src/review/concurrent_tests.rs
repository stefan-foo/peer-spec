//! Behavioral coverage for target-scoped acceptance, safe relocation and discussion continuation.
use super::{test_support::ProposalFixture as Fixture, *};

fn accept_preview(
    app: &Workbench,
    preview: &ProposalDetail,
) -> Result<ProposalDetail, WorkbenchError> {
    app.accept_reviewed_proposal(
        &preview.summary.proposal_id,
        &preview.summary.group_digest,
        &preview.summary.base_revision,
        preview.acceptance_digest.as_deref().unwrap(),
    )
}

#[test]
fn different_documents_accept_independently_without_warnings_even_after_preview() {
    for reverse in [false, true] {
        let fixture = Fixture::new();
        let app = fixture.app();
        let mut proposals = Vec::new();
        let parallel = parallel_run(&fixture, &app);
        for (edit, run_id) in fixture
            .edits()
            .into_iter()
            .zip([fixture.run_id.clone(), parallel])
        {
            let proposal = app
                .publish_run_proposal(
                    &run_id,
                    &uuid::Uuid::new_v4().to_string(),
                    None,
                    "Independent document",
                    vec![edit],
                )
                .unwrap();
            proposals.push(app.preview_proposal(&proposal.summary.proposal_id).unwrap());
        }
        if reverse {
            proposals.reverse();
        }
        accept_preview(&app, &proposals[0]).unwrap();
        let refreshed = app
            .preview_proposal(&proposals[1].summary.proposal_id)
            .unwrap();
        assert!(refreshed.changed_paths.is_empty());
        assert_eq!(refreshed.acceptance_digest, proposals[1].acceptance_digest);
        accept_preview(&app, &proposals[1]).unwrap();
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
            "# Revised\r\nCafé 🚀\r\n"
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
            "enabled: true\n"
        );
    }
}

#[test]
fn unrelated_edits_additions_and_removals_leave_the_reviewed_preview_valid() {
    for change in ["edit", "add", "remove"] {
        let fixture = Fixture::new();
        let app = fixture.app();
        let proposal = app
            .publish_run_proposal(
                &fixture.run_id,
                &uuid::Uuid::new_v4().to_string(),
                None,
                "Only the README",
                vec![fixture.edits().remove(0)],
            )
            .unwrap();
        let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
        match change {
            "edit" => {
                std::fs::write(fixture.root.join("spec/rules.yaml"), "external: true\n").unwrap()
            }
            "add" => std::fs::write(fixture.root.join("spec/new.md"), "New document\n").unwrap(),
            "remove" => std::fs::remove_file(fixture.root.join("spec/rules.yaml")).unwrap(),
            _ => unreachable!(),
        }
        let refreshed = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
        assert!(refreshed.changed_paths.is_empty());
        assert_eq!(refreshed.acceptance_digest, preview.acceptance_digest);
        accept_preview(&app, &preview).unwrap();
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
            "# Revised\r\nCafé 🚀\r\n"
        );
    }
}

#[test]
fn same_file_suggestions_relocate_after_acceptance_and_retain_original_evidence() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let edit = fixture.edits().remove(0);
    let first = app
        .publish_run_proposal(
            &fixture.run_id,
            &uuid::Uuid::new_v4().to_string(),
            None,
            "Header",
            vec![edit.clone()],
        )
        .unwrap();
    let second = app
        .publish_run_proposal(
            &fixture.run_id,
            &uuid::Uuid::new_v4().to_string(),
            None,
            "Body",
            vec![ProposedEdit {
                after_source: "# Original\r\nNew body 🚀\r\n".into(),
                ..edit
            }],
        )
        .unwrap();
    fixture.accept(&app, &first).unwrap();
    let preview = app.preview_proposal(&second.summary.proposal_id).unwrap();
    assert_eq!(preview.changed_paths, ["README.md"]);
    assert_eq!(preview.files[0].before_source, "# Revised\r\nCafé 🚀\r\n");
    assert_eq!(
        preview.files[0].after_source,
        "# Revised\r\nNew body 🚀\r\n"
    );
    accept_preview(&app, &preview).unwrap();
    drop(app);
    let app = fixture.app();
    assert_eq!(
        app.read_proposal(&second.summary.proposal_id)
            .unwrap()
            .files[0]
            .before_source,
        "# Original\r\nCafé 🚀\r\n"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
        preview.files[0].after_source
    );
    assert!(
        std::fs::read_dir(fixture.root.join("spec/.peer-spec"))
            .unwrap()
            .next()
            .is_none()
    );
}

#[test]
fn changed_target_requires_review_and_rechecks_preview_before_any_group_write() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let path = fixture.root.join("spec/README.md");
    std::fs::write(&path, "prefix\n# Original\r\nCafé 🚀\r\n").unwrap();
    assert!(fixture.accept(&app, &proposal).is_err());
    let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    assert_eq!(preview.changed_paths, ["README.md"]);
    assert_eq!(
        preview.files[0].after_source,
        "prefix\n# Revised\r\nCafé 🚀\r\n"
    );
    std::fs::write(&path, "another prefix\n# Original\r\nCafé 🚀\r\n").unwrap();
    assert!(matches!(
        accept_preview(&app, &preview),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
        "enabled: false\n"
    );
    let updated = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    accept_preview(&app, &updated).unwrap();
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        "another prefix\n# Revised\r\nCafé 🚀\r\n"
    );
}

#[test]
fn overlap_missing_binary_and_linked_targets_never_write_any_file() {
    for kind in ["overlap", "missing", "binary", "symlink", "hardlink"] {
        let fixture = Fixture::new();
        let app = fixture.app();
        let proposal = fixture.propose(&app);
        let path = fixture.root.join("spec/README.md");
        match kind {
            "overlap" => std::fs::write(&path, "# External\r\nCafé 🚀\r\n").unwrap(),
            "missing" => std::fs::remove_file(&path).unwrap(),
            "binary" => std::fs::write(&path, [0xff]).unwrap(),
            "symlink" => {
                std::fs::remove_file(&path).unwrap();
                std::os::unix::fs::symlink("rules.yaml", &path).unwrap();
            }
            "hardlink" => std::fs::hard_link(&path, fixture.root.join("other.md")).unwrap(),
            _ => unreachable!(),
        }
        let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
        assert!(preview.acceptance_digest.is_none(), "{kind}");
        assert!(preview.acceptance_diagnostic.is_some());
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
            "enabled: false\n"
        );
    }
}

#[test]
fn relocated_application_recovers_exact_current_bytes_after_finalization_failure() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    std::fs::write(
        fixture.root.join("spec/README.md"),
        "prefix\n# Original\r\nCafé 🚀\r\n",
    )
    .unwrap();
    let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    let database = fixture.database();
    database.execute_batch("CREATE TRIGGER fail_finalization BEFORE UPDATE ON proposals WHEN NEW.status='\"Accepted\"' BEGIN SELECT RAISE(ABORT,'injected finalization failure'); END;").unwrap();
    assert!(matches!(
        accept_preview(&app, &preview),
        Err(WorkbenchError::Storage(_))
    ));
    std::fs::write(fixture.root.join("spec/unrelated.md"), "unrelated").unwrap();
    database
        .execute_batch("DROP TRIGGER fail_finalization")
        .unwrap();
    let draft = app.read_draft(&fixture.draft_id).unwrap();
    let draft = app
        .save_draft(
            &draft.id,
            draft.revision,
            &draft.title,
            "Continue during recovery",
        )
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let retained = app.read_proposal(&proposal.summary.proposal_id).unwrap();
    assert_eq!(retained.summary.status, ProposalStatus::Pending);
    assert_eq!(
        retained.summary.operation_status,
        Some(SourceOperationStatus::Preparing)
    );
    drop(app);
    let app = fixture.app();
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Accepted
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
        "prefix\n# Revised\r\nCafé 🚀\r\n"
    );
    assert!(
        std::fs::read_dir(fixture.root.join("spec/.peer-spec"))
            .unwrap()
            .next()
            .is_none()
    );
}

#[test]
fn legacy_journals_keep_full_inventory_recovery_checks() {
    for unrelated_change in [false, true] {
        let fixture = Fixture::new();
        let app = fixture.app();
        let proposal = app
            .publish_run_proposal(
                &fixture.run_id,
                &uuid::Uuid::new_v4().to_string(),
                None,
                "Only the README",
                vec![fixture.edits().remove(0)],
            )
            .unwrap();
        let database = fixture.database();
        database.execute_batch("CREATE TRIGGER fail_finalization BEFORE UPDATE ON proposals WHEN NEW.status='\"Accepted\"' BEGIN SELECT RAISE(ABORT,'injected finalization failure'); END;").unwrap();
        assert!(matches!(
            fixture.accept(&app, &proposal),
            Err(WorkbenchError::Storage(_))
        ));
        database.execute_batch("DROP TRIGGER fail_finalization; UPDATE source_operations SET journal=json_remove(journal,'$.application');").unwrap();
        if unrelated_change {
            std::fs::write(fixture.root.join("spec/unrelated.md"), "External content").unwrap();
        }
        drop(app);
        let app = fixture.app();
        let retained = app.read_proposal(&proposal.summary.proposal_id).unwrap();
        if unrelated_change {
            assert_ne!(retained.summary.status, ProposalStatus::Accepted);
            assert_eq!(
                retained.summary.operation_status,
                Some(SourceOperationStatus::RecoveryRequired)
            );
        } else {
            assert_eq!(retained.summary.status, ProposalStatus::Accepted);
        }
    }
}

#[test]
fn continuation_during_acceptance_preparation_revokes_source_authority() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let prepared = {
        let state = app.writer().unwrap();
        let retained =
            persistence::load(&state.store.connection, &proposal.summary.proposal_id).unwrap();
        preview::prepare(
            persistence::operation(&state.store.connection, &proposal.summary.proposal_id).unwrap(),
            state.store.objects(),
            &retained,
            fixture.root.join("spec").to_str().unwrap(),
        )
        .unwrap()
    };
    // Continue the discussion while the acceptance is prepared.
    let draft = app.read_draft(&fixture.draft_id).unwrap();
    let draft = app
        .save_draft(
            &draft.id,
            draft.revision,
            &draft.title,
            "Try another approach",
        )
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();

    assert!(matches!(
        source_changes::apply(
            &app.core,
            &prepared,
            fixture.root.join("spec").to_str().unwrap()
        ),
        Err(WorkbenchError::Conflict(_))
    ));
    let state = app.writer().unwrap();
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
        "# Original\r\nCafé 🚀\r\n"
    );
    assert_eq!(
        state
            .store
            .connection
            .query_row("SELECT COUNT(*) FROM source_operations", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn committed_agent_answer_owns_suggestion_placement_and_draft_edits_keep_it_pending() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    {
        let state = app.writer().unwrap();
        let transaction = state.store.connection.unchecked_transaction().unwrap();
        crate::conversations::append_agent_message(
            &transaction,
            &fixture.conversation_id,
            &fixture.run_id,
            "Suggested changes are ready.",
            "codex:fixture",
        )
        .unwrap();
        transaction.commit().unwrap();
    }
    let draft = app.read_draft(&fixture.draft_id).unwrap();
    app.save_draft(&draft.id, draft.revision, &draft.title, "Unsent guidance")
        .unwrap();
    let retained = app.read_proposal(&proposal.summary.proposal_id).unwrap();
    assert_eq!(
        retained.summary.after_message_id.as_deref(),
        Some(fixture.run_id.as_str())
    );
    assert_eq!(retained.summary.status, ProposalStatus::Pending);
}

#[test]
fn posting_rejects_pending_suggestions_atomically_and_preserves_their_transcript_anchor() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let parallel = parallel_run(&fixture, &app);
    let other = app
        .publish_run_proposal(
            &parallel,
            &uuid::Uuid::new_v4().to_string(),
            None,
            "Another discussion",
            fixture.edits(),
        )
        .unwrap();
    let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    let original_message = app.list_messages(&fixture.conversation_id, 0).unwrap()[0]
        .id
        .clone();
    assert_eq!(
        proposal.summary.after_message_id.as_deref(),
        Some(original_message.as_str())
    );
    let draft = app.read_draft(&fixture.draft_id).unwrap();
    let draft = app
        .save_draft(
            &draft.id,
            draft.revision,
            &draft.title,
            "Continue with a different approach",
        )
        .unwrap();
    let database = fixture.database();
    database.execute_batch("CREATE TRIGGER fail_post BEFORE INSERT ON submissions BEGIN SELECT RAISE(ABORT,'failed post'); END;").unwrap();
    assert!(
        app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
            .is_err()
    );
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Pending
    );
    database.execute_batch("DROP TRIGGER fail_post").unwrap();
    let submission = uuid::Uuid::new_v4().to_string();
    app.submit_message(&draft.id, draft.revision, &submission)
        .unwrap();
    assert_eq!(
        app.read_proposal(&other.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Pending
    );
    let rejected = app.read_proposal(&proposal.summary.proposal_id).unwrap();
    assert_eq!(rejected.summary.status, ProposalStatus::Rejected);
    assert_eq!(
        rejected.summary.after_message_id,
        proposal.summary.after_message_id
    );
    assert!(accept_preview(&app, &preview).is_err());
    let later = fixture.propose(&app);
    app.submit_message(&draft.id, draft.revision, &submission)
        .unwrap();
    assert_eq!(
        app.read_proposal(&later.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Pending
    );
    drop(app);
    let app = fixture.app();
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Rejected
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
        "# Original\r\nCafé 🚀\r\n"
    );
}

/// Captures another discussion against the same exact files, as two parallel agent sessions would.
fn parallel_run(fixture: &Fixture, app: &Workbench) -> String {
    let draft = app
        .start_chat_draft(&fixture.specification_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(
            &draft.id,
            draft.revision,
            "Parallel",
            "Independent proposal",
        )
        .unwrap();
    let receipt = app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let run_id = uuid::Uuid::new_v4().to_string();
    let state = app.writer().unwrap();
    let (manifest, snapshot): (String, String) = state.store.connection.query_row(
        "SELECT c.manifest,r.snapshot FROM agent_captures c JOIN agent_runs r ON r.id=c.run_id WHERE r.id=?1",
        [&fixture.run_id], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    manifest["conversation_id"] = receipt.conversation_id.clone().into();
    manifest["action"]["trigger_message_id"] = receipt.message_id.into();
    let manifest = serde_json::to_string(&manifest).unwrap();
    let digest = files::digest(manifest.as_bytes());
    let mut run: crate::agent::AgentRun = serde_json::from_str(&snapshot).unwrap();
    run.run_id = run_id.clone();
    run.conversation_id = receipt.conversation_id;
    run.context_id = uuid::Uuid::new_v4().to_string();
    run.capture = crate::agent::AgentCaptureState::Ready {
        digest: digest.clone(),
    };
    let source = fixture
        .root
        .join("state/agent-runs")
        .join(&fixture.run_id)
        .join("capture/specification");
    let target = fixture
        .root
        .join("state/agent-runs")
        .join(&run_id)
        .join("capture/specification");
    std::fs::create_dir_all(&target).unwrap();
    for path in ["README.md", "rules.yaml"] {
        std::fs::copy(source.join(path), target.join(path)).unwrap();
    }
    state
        .store
        .connection
        .execute(
            "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
            params![
                run_id,
                run.conversation_id,
                serde_json::to_string(&run).unwrap()
            ],
        )
        .unwrap();
    state
        .store
        .connection
        .execute(
            "INSERT INTO agent_captures(run_id,manifest,digest) VALUES(?1,?2,?3)",
            params![run_id, manifest, digest],
        )
        .unwrap();
    run_id
}
