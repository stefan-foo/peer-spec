//! Preview of each entry kind (SPEC-016 T4, REQ-104.1, REQ-104.7): absent `Added` targets, unchanged
//! `Deleted` targets, rename blocks and the acceptance digest.
use super::*;
use crate::Workbench;
use crate::agent::scheduling::ConflictPolicy;
use crate::review::AutomaticApplication;
use crate::review::test_support::ProposalFixture as Fixture;

const ORIGINAL_RULES: &str = "enabled: false\n";

fn spec(fixture: &Fixture, path: &str) -> std::path::PathBuf {
    fixture.root.join("spec").join(path)
}

fn operations(fixture: &Fixture) -> i64 {
    fixture
        .database()
        .query_row("SELECT count(*) FROM source_operations", [], |row| {
            row.get(0)
        })
        .unwrap()
}

fn accept_reviewed(
    app: &Workbench,
    detail: &ProposalDetail,
) -> Result<ProposalDetail, WorkbenchError> {
    app.accept_reviewed_proposal(
        &detail.summary.proposal_id,
        &detail.summary.group_digest,
        &detail.summary.base_revision,
        detail.acceptance_digest.as_deref().unwrap(),
    )
}

/// SCN-317 before admission: a file that appears at an `Added` path is never overwritten; the
/// reviewed acceptance is refused before any operation is admitted, and the preview says why.
#[test]
fn an_added_target_that_exists_is_a_conflict() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::write(workspace.join("notes.md"), "# Notes\n").unwrap();
    });
    let reviewed = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    assert!(reviewed.acceptance_digest.is_some());
    std::fs::write(spec(&fixture, "notes.md"), "Written by hand\n").unwrap();
    let error = accept_reviewed(&app, &reviewed).unwrap_err();
    assert!(matches!(error, WorkbenchError::Conflict(_)), "{error}");
    assert_eq!(operations(&fixture), 0);
    assert_eq!(
        std::fs::read_to_string(spec(&fixture, "notes.md")).unwrap(),
        "Written by hand\n"
    );
    let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    assert_eq!(preview.acceptance_digest, None);
    let diagnostic = preview.acceptance_diagnostic.unwrap();
    assert!(
        diagnostic.contains("notes.md: a file now exists"),
        "{diagnostic}"
    );
}

/// Review finding (T4): a proposal that replaces a file by a folder of the same name (`Deleted`
/// `rules.yaml` with `Added` `rules.yaml/x.md`) is refused with a named conflict before any file
/// is touched, not with the I/O error of opening a file as a folder.
#[test]
fn a_file_replaced_by_a_folder_is_a_named_conflict() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::remove_file(workspace.join("rules.yaml")).unwrap();
    });
    let mut stored = persistence::load(&fixture.database(), &proposal.summary.proposal_id).unwrap();
    stored.entries.push(Entry {
        relative_path: "rules.yaml/x.md".into(),
        kind: EntryKind::Added,
        before_digest: None,
        after_digest: Some(files::digest(b"# X\n")),
    });
    let root = files::open_root(&fixture.root.join("spec"), None).unwrap();
    let error = target_inventory(&root, &stored).unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::Conflict(message)
            if message.contains("replaces the file rules.yaml with a folder")),
        "{error:?}"
    );
    assert_eq!(
        std::fs::read_to_string(spec(&fixture, "rules.yaml")).unwrap(),
        ORIGINAL_RULES
    );
}

/// A `Deleted` target is never relocated: any change refuses it, whatever the conflict policy,
/// and is not a reason for agent reconciliation.
#[test]
fn a_changed_deleted_target_is_a_conflict_under_every_policy() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::remove_file(workspace.join("rules.yaml")).unwrap();
    });
    std::fs::write(
        spec(&fixture, "rules.yaml"),
        "enabled: false\nextra: true\n",
    )
    .unwrap();
    let stored = persistence::load(&fixture.database(), &proposal.summary.proposal_id).unwrap();
    let failure = match prepare_checked(
        None,
        app.core.objects(),
        &stored,
        fixture.root.join("spec").to_str().unwrap(),
    ) {
        Err(failure) => failure,
        Ok(_) => panic!("a changed deleted target was previewed"),
    };
    assert!(matches!(failure.error, WorkbenchError::Conflict(_)));
    assert!(!failure.reconciliation_eligible);
    assert!(
        !crate::review::permits_agent_reconciliation(&app.core, &proposal.summary.proposal_id)
            .unwrap()
    );
    for policy in [
        ConflictPolicy::CurrentBehavior,
        ConflictPolicy::CleanMerge,
        ConflictPolicy::ReconcileOverlap,
    ] {
        let applied = crate::review::apply_agent_proposal_with_policy(
            &app.core,
            &proposal.summary.proposal_id,
            None,
            policy,
        );
        assert!(
            matches!(
                applied,
                Ok(AutomaticApplication::LeftForReview(_)) | Err(WorkbenchError::Conflict(_))
            ),
            "{policy:?}: {applied:?}"
        );
        assert!(spec(&fixture, "rules.yaml").exists(), "{policy:?}");
    }
    assert_eq!(operations(&fixture), 0);
}

/// A rename is one block: both halves show the same block, which accepts both; naming one half
/// is refused (REQ-104.7).
#[test]
fn half_a_rename_cannot_be_selected() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::rename(workspace.join("rules.yaml"), workspace.join("config.yaml")).unwrap();
    });
    let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    let file = |path: &str| {
        preview
            .files
            .iter()
            .find(|file| file.relative_path == path)
            .unwrap()
    };
    let (added, deleted) = (file("config.yaml"), file("rules.yaml"));
    assert_eq!(added.renamed_from.as_deref(), Some("rules.yaml"));
    assert_eq!(added.blocks.len(), 1);
    assert_eq!(added.blocks[0].id, deleted.blocks[0].id);
    let half = crate::review::blocks::whole_file_block_id(&[&Entry {
        relative_path: "rules.yaml".into(),
        kind: EntryKind::Deleted,
        before_digest: deleted.before_revision.clone(),
        after_digest: None,
    }]);
    let error = app
        .accept_proposal_block(
            &preview.summary.proposal_id,
            &preview.summary.group_digest,
            &preview.summary.base_revision,
            preview.acceptance_digest.as_deref().unwrap(),
            "rules.yaml",
            &half,
        )
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("A rename is accepted as one block"),
        "{error}"
    );
    assert!(spec(&fixture, "rules.yaml").exists());
    assert!(!spec(&fixture, "config.yaml").exists());
    let accepted = app
        .accept_proposal_block(
            &preview.summary.proposal_id,
            &preview.summary.group_digest,
            &preview.summary.base_revision,
            preview.acceptance_digest.as_deref().unwrap(),
            "rules.yaml",
            &deleted.blocks[0].id,
        )
        .unwrap();
    assert_eq!(accepted.summary.status, ProposalStatus::Accepted);
    assert_eq!(accepted.accepted_block_count, 1);
    assert!(!spec(&fixture, "rules.yaml").exists());
    assert_eq!(
        std::fs::read_to_string(spec(&fixture, "config.yaml")).unwrap(),
        ORIGINAL_RULES
    );
}

/// The acceptance digest binds each entry's kind and the absence of every `Added` target (A2).
#[test]
fn acceptance_digest_covers_kind_and_absence() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::write(workspace.join("notes.md"), "# Notes\n").unwrap();
        std::fs::remove_file(workspace.join("rules.yaml")).unwrap();
    });
    let stored = persistence::load(&fixture.database(), &proposal.summary.proposal_id).unwrap();
    let digest = acceptance_digest("group", None, &stored);
    let encode = |absent: &[&str]| {
        let mut encoder = crate::digest::DigestEncoder::new("acceptance-preview");
        encoder.text("group").optional_text(None);
        crate::review::encode_inventory(&mut encoder, &stored.inventory);
        crate::review::encode_entries(&mut encoder, &stored.entries);
        encoder.list(absent, |encoder, path| {
            encoder.text(path);
        });
        encoder.finish()
    };
    assert_eq!(digest, encode(&["notes.md"]));
    assert_ne!(digest, encode(&[]));
    let mut other_kind = stored.clone();
    other_kind.entries[0].kind = EntryKind::Modified;
    assert_ne!(acceptance_digest("group", None, &other_kind), digest);
    // The preview binds the same digest for the same files.
    let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    assert_eq!(
        preview.acceptance_digest.as_deref(),
        Some(acceptance_digest(&stored.summary.group_digest, None, &stored).as_str())
    );
}
