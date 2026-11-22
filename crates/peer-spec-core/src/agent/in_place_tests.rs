//! In-place turns (SPEC-035 D5): the snapshot's bounds, the comparison after the turn, one turn
//! at a time per specification, and with the in-process fake provider a whole turn's change, its
//! Undo per file and for the rest, and the Keep mine / Restore question.
use super::*;
use crate::agent::providers::fake::{MODEL, QUESTION};
use crate::agent::{
    AgentActionIntent, AgentAnswer, AgentRun, ModelRef, ProviderKind, workspace::ExcludedReason,
};
use crate::preferences::InlineChatDefaults;
use crate::review::test_support::ProposalFixture;
use crate::review::{ProposalStatus, TurnUndo, UndoChoices};
use crate::{Workbench, files};
use serde_json::json;
use std::path::Path;
use std::time::{Duration, Instant};

fn root_of(path: &Path) -> SpecificationRoot {
    let folder = files::open_root(path, None).unwrap();
    SpecificationRoot {
        specification_id: "specification".into(),
        path: path.to_owned(),
        identity: files::identity(&folder).unwrap(),
    }
}

fn write(path: &Path, bytes: impl AsRef<[u8]>) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn git_checkpoints_include_binary_unknown_extensions_and_crowded_folders() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let folder = fixture.root.join("work");
    write(&folder.join("a.md"), "a\n");
    write(&folder.join("b.md"), "b\n");
    write(&folder.join("image.png"), [0_u8, 1, 2]);
    write(
        &folder.join("big.md"),
        vec![b'x'; SNAPSHOT_FILE_LIMIT as usize + 1],
    );
    for index in 0..CROWDED_FOLDER_FILES {
        write(&folder.join(format!("deps/{index}.md")), "dependency\n");
    }
    let root = root_of(&folder);

    let snapshot = take_snapshot(&root, app.core.objects(), &Cancellation::new()).unwrap();
    assert_eq!(
        snapshot.start.skipped,
        vec![SkippedPath {
            relative_path: "big.md".into(),
            reason: SnapshotSkip::TooLarge,
        },]
    );
    let paths: Vec<_> = snapshot
        .files
        .iter()
        .map(|file| file.relative_path.as_str())
        .collect();
    assert_eq!(paths.len(), CROWDED_FOLDER_FILES + 3);
    assert!(paths.contains(&"deps/0.md"));
    assert!(paths.contains(&"image.png"));

    // The turn (or a command it ran) changes text, a binary file and skipped paths.
    write(&folder.join("a.md"), "a changed\n");
    std::fs::remove_file(folder.join("b.md")).unwrap();
    write(&folder.join("new/c.md"), "c\n");
    write(&folder.join("image.png"), [3_u8]);
    write(&folder.join("deps/0.md"), "changed dependency\n");
    write(&folder.join("big.md"), "now small\n");

    let diff = compare(&root, &snapshot, app.core.objects()).unwrap();
    let entries: Vec<_> = diff
        .entries
        .iter()
        .map(|entry| (entry.relative_path.as_str(), entry.kind))
        .collect();
    assert_eq!(
        entries,
        [
            ("a.md", EntryKind::Modified),
            ("b.md", EntryKind::Deleted),
            ("deps/0.md", EntryKind::Modified),
            ("image.png", EntryKind::Modified),
            ("new/c.md", EntryKind::Added),
        ]
    );
    for entry in &diff.entries {
        for digest in entry.before_digest.iter().chain(&entry.after_digest) {
            assert!(
                crate::review::captured_object(app.core.objects().directory(), digest).is_ok(),
                "{digest} retained"
            );
        }
    }
    assert_eq!(
        diff.excluded,
        [ExcludedFile {
            relative_path: "big.md".into(),
            reason: ExcludedReason::TooLarge
        }]
    );
    let inventory: Vec<_> = diff
        .inventory
        .iter()
        .map(|file| file.relative_path.as_str())
        .collect();
    assert_eq!(inventory, ["a.md", "b.md", "deps/0.md", "image.png"]);
    assert!(!diff.too_large);
}

#[test]
fn in_place_turns_of_one_specification_run_one_at_a_time() {
    let turns = InPlaceTurns::default();
    let held = turns.hold_now("one").unwrap();
    assert!(matches!(
        turns.hold_now("one"),
        Err(WorkbenchError::Conflict(_))
    ));
    let other = turns.hold_now("two").unwrap();
    // A Git switch of a held specification's checkout waits for the turn.
    assert!(matches!(
        turns.require_free("one"),
        Err(WorkbenchError::Conflict(_))
    ));
    turns.require_free("three").unwrap();
    // A waiting turn that is stopped stops waiting with its stop.
    let stopped = turns.acquire("one", &|| Err(WorkbenchError::Cancelled("stopped".into())));
    assert!(matches!(stopped, Err(WorkbenchError::Cancelled(_))));
    drop(held);
    drop(other);
    let again = turns.acquire("one", &|| Ok(())).unwrap();
    drop(again);
}

/// A fixture whose default model is the fake's and whose new discussions edit in place.
fn in_place_setup() -> (ProposalFixture, Workbench) {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    app.configure_agent(InlineChatDefaults {
        model: ModelRef {
            provider: ProviderKind::Fake,
            model_id: MODEL.into(),
        },
        reasoning_effort: "standard".into(),
    })
    .unwrap();
    app.save_default_access(crate::agent::Access::ASK).unwrap();
    (fixture, app)
}

fn await_run(app: &Workbench, run_id: &str, ready: impl Fn(&AgentRun) -> bool) -> AgentRun {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let run = app.agent_run(run_id).unwrap();
        if ready(&run) {
            return run;
        }
        assert!(Instant::now() < deadline, "run state not reached: {run:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Runs one Request edit turn of the person's latest message whose fake agent writes `writes`
/// (path, text) in its working folder, and waits for its end.
fn edit_turn(app: &Workbench, fixture: &ProposalFixture, writes: &[(&str, &str)]) -> AgentRun {
    let run = start_turn(app, fixture, AgentActionIntent::RequestEdit);
    finish_turn(app, run, writes)
}

/// Waits until the fake agent asks its question, after the in-place snapshot has been captured.
fn start_turn(app: &Workbench, fixture: &ProposalFixture, intent: AgentActionIntent) -> AgentRun {
    let conversation = &fixture.conversation_id;
    let trigger = app.latest_human_message(conversation).unwrap().unwrap();
    let run = app
        .begin_agent_action(
            conversation,
            &uuid::Uuid::new_v4().to_string(),
            app.read_conversation(conversation).unwrap().message_version,
            &trigger.id,
            intent,
            None,
        )
        .unwrap();
    await_run(app, &run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    })
}

/// Answers the held turn with a fake write script (used only for edits) and waits for settlement.
fn finish_turn(app: &Workbench, run: AgentRun, writes: &[(&str, &str)]) -> AgentRun {
    let request = run.question_request.unwrap();
    let draft = app
        .read_agent_question_draft(&run.run_id, &request.request_id)
        .unwrap();
    let write: Vec<_> = writes
        .iter()
        .map(|(path, text)| json!({"path": path, "text": text}))
        .collect();
    let draft = app
        .save_agent_question_draft(
            &run.run_id,
            &request.request_id,
            draft.revision,
            vec![AgentAnswer {
                question_id: QUESTION.into(),
                answers: vec![json!({"write": write}).to_string()],
            }],
        )
        .unwrap();
    app.answer_agent_questions(&run.run_id, &request.request_id, draft.revision)
        .unwrap();
    await_run(app, &run.run_id, |run| !run.status.is_active());
    // The turn change is recorded after the run ended, before its worker settles.
    let deadline = Instant::now() + Duration::from_secs(10);
    while crate::execution::recover_lock(&app.agents.active)
        .get(&run.run_id)
        .is_some_and(|active| !active.worker.is_finished())
    {
        assert!(Instant::now() < deadline, "the worker did not settle");
        std::thread::sleep(Duration::from_millis(5));
    }
    app.agent_run(&run.run_id).unwrap()
}

fn read(fixture: &ProposalFixture, path: &str) -> String {
    std::fs::read_to_string(fixture.root.join("spec").join(path)).unwrap()
}

#[test]
fn answer_and_worker_handoff_do_not_claim_external_edits_live_or_on_recovery() {
    for intent in [
        AgentActionIntent::Answer,
        AgentActionIntent::PrepareWorkerRequest,
    ] {
        let (fixture, app) = in_place_setup();
        let run = start_turn(&app, &fixture, intent);
        let path = fixture.root.join("spec/README.md");
        write(&path, "Edited in another application during the turn.\n");
        let run = finish_turn(&app, run, &[]);
        assert_eq!(run.status, AgentRunStatus::Completed, "{intent:?}: {run:?}");
        assert!(
            app.agent_run_proposal(&run.run_id).unwrap().is_none(),
            "{intent:?}"
        );
        assert!(run.excluded_files.is_empty());
        assert_eq!(
            read(&fixture, "README.md"),
            "Edited in another application during the turn.\n"
        );

        // Resume from the old snapshot, as after exiting between the provider's answer and
        // recording its change. The committed answer receipt must survive recovery unmodified.
        let receipt = || -> (String, Option<String>) {
            app.core
                .reads()
                .unwrap()
                .query_row(
                    "SELECT digest,proposal_id FROM agent_result_receipts WHERE run_id=?1",
                    [&run.run_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap()
        };
        let before = receipt();
        assert!(before.1.is_none());
        app.writer().unwrap().store.connection.execute(
            &format!("UPDATE agent_runs SET snapshot=json_remove(snapshot,'{SETTLED_KEY}') WHERE id=?1"),
            [&run.run_id],
        ).unwrap();
        write(&path, "Further changes while the app was closed.\n");
        record_unsettled(&app.core);
        assert!(app.agent_run_proposal(&run.run_id).unwrap().is_none());
        assert_eq!(receipt(), before);
        assert_eq!(
            read(&fixture, "README.md"),
            "Further changes while the app was closed.\n"
        );
        assert!(
            app.version_history(&fixture.specification_id, "README.md")
                .unwrap()
                .entries
                .iter()
                .all(|entry| entry.proposal_id.is_none())
        );
        assert!(
            unsettled_runs(&app.core.reads().unwrap())
                .unwrap()
                .iter()
                .all(|(id, _)| id != &run.run_id)
        );
    }
}

#[test]
fn git_binary_changes_survive_restart_and_undo_preserves_exact_bytes() {
    let (fixture, app) = in_place_setup();
    let image = fixture.root.join("spec/assets/logo.png");
    let font = fixture.root.join("spec/assets/font.woff2");
    let added = fixture.root.join("spec/assets/new.woff2");
    let contact = fixture.root.join("spec/assets/contact.vcf");
    let original_image = [0, 255, 13, 10, 42];
    let original_font = [0, 1, 254, 2];
    write(&image, original_image);
    write(&font, original_font);

    let run = start_turn(&app, &fixture, AgentActionIntent::RequestEdit);
    write(&image, [0, 3, 255, 4]);
    std::fs::remove_file(&font).unwrap();
    write(&added, [0, 5, 252]);
    write(&contact, "BEGIN:VCARD\r\nFN:Contact\r\nEND:VCARD\r\n");
    let run = finish_turn(&app, run, &[]);
    assert_eq!(run.status, AgentRunStatus::Completed, "{run:?}");
    assert!(run.excluded_files.is_empty(), "{run:?}");
    let change = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
    assert_eq!(change.affected_paths.len(), 4);
    let id = change.proposal_id.clone();
    assert!(
        !crate::storage::object_path(app.core.directory(), &files::digest(&original_image))
            .unwrap()
            .exists()
    );
    assert!(
        crate::repository::checkpoints::exists(
            app.core.directory(),
            &files::digest(&original_image)
        )
        .unwrap()
    );
    drop(app);

    let app = fixture.app();
    let detail = app.preview_proposal(&id).unwrap();
    assert_eq!(detail.files.len(), 4);
    for file in &detail.files {
        if file.relative_path.ends_with(".vcf") {
            assert!(file.text_diff_available);
            assert!(
                file.after_source
                    .as_deref()
                    .unwrap()
                    .contains("BEGIN:VCARD\r\n")
            );
        } else {
            assert!(!file.text_diff_available);
            assert!(file.before_source.is_none() && file.after_source.is_none());
        }
    }

    write(&image, [0, 77, 255]);
    let paths = vec!["assets/logo.png".to_owned()];
    match app
        .undo_turn_change(&id, &paths, &UndoChoices::default())
        .unwrap()
    {
        TurnUndo::Changed { files } => assert_eq!(files, paths),
        other => panic!("expected a question about the newer bytes: {other:?}"),
    }
    assert_eq!(std::fs::read(&image).unwrap(), [0, 77, 255]);
    app.undo_turn_change(
        &id,
        &paths,
        &UndoChoices {
            keep_mine: vec![],
            restore: paths.clone(),
        },
    )
    .unwrap();
    assert_eq!(std::fs::read(&image).unwrap(), original_image);
    app.undo_turn_change(&id, &[], &UndoChoices::default())
        .unwrap();
    assert_eq!(std::fs::read(&font).unwrap(), original_font);
    assert!(!added.exists());
    assert!(!contact.exists());
}

#[test]
fn git_snapshots_are_independent_of_the_project_index() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let folder = fixture.root.join("snapshot-project");
    write(
        &folder.join(".git/index"),
        b"a project index the snapshot must never open",
    );
    write(&folder.join("assets/contact.vcf"), b"original\r\n");
    let index = std::fs::read(folder.join(".git/index")).unwrap();
    let root = root_of(&folder);
    let before = take_snapshot(&root, app.core.objects(), &Cancellation::new()).unwrap();
    write(&folder.join("assets/contact.vcf"), b"changed\r\n");
    let diff = compare(&root, &before, app.core.objects()).unwrap();
    assert_eq!(diff.entries.len(), 1);
    assert_eq!(diff.entries[0].relative_path, "assets/contact.vcf");
    assert_eq!(std::fs::read(folder.join(".git/index")).unwrap(), index);
}

#[test]
fn a_large_incidental_file_does_not_refuse_an_agent_turn() {
    let (fixture, app) = in_place_setup();
    let large_size = 201 * 1024 * 1024;
    std::fs::File::create(fixture.root.join("spec/large.bin"))
        .unwrap()
        .set_len(large_size)
        .unwrap();
    let run = edit_turn(&app, &fixture, &[("README.md", "# Agent\n")]);
    assert_eq!(run.status, AgentRunStatus::Completed);
    assert_eq!(read(&fixture, "README.md"), "# Agent\n");
    assert_eq!(
        std::fs::metadata(fixture.root.join("spec/large.bin"))
            .unwrap()
            .len(),
        large_size
    );
    let change = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
    assert_eq!(change.affected_paths, ["README.md"]);
}

#[test]
fn an_in_place_turn_writes_the_folder_and_undo_restores_it_file_by_file() {
    let (fixture, app) = in_place_setup();
    let readme = read(&fixture, "README.md");
    let run = edit_turn(
        &app,
        &fixture,
        &[
            ("README.md", "# Agent\n"),
            ("rules.yaml", "enabled: true\n"),
        ],
    );
    assert_eq!(run.status, AgentRunStatus::Completed, "{run:?}");
    // No private copy and no pending suggestion: the folder holds the change.
    assert_eq!(read(&fixture, "README.md"), "# Agent\n");
    assert_eq!(read(&fixture, "rules.yaml"), "enabled: true\n");
    let change = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
    assert!(change.applied_in_place);
    assert_eq!(change.status, ProposalStatus::Accepted);
    assert_eq!(change.affected_paths.len(), 2);

    // Undo one file.
    let undone = app
        .undo_turn_change(
            &change.proposal_id,
            &["rules.yaml".to_owned()],
            &UndoChoices::default(),
        )
        .unwrap();
    assert!(matches!(undone, TurnUndo::Undone { .. }));
    assert_eq!(read(&fixture, "rules.yaml"), "enabled: false\n");
    assert_eq!(read(&fixture, "README.md"), "# Agent\n");
    let change = app.preview_proposal(&change.proposal_id).unwrap().summary;
    assert_eq!(change.undone_paths, ["rules.yaml"]);
    assert_eq!(change.reverted_by, None);

    // The person changes the other file; Undo asks before it overwrites their edit.
    std::fs::write(fixture.root.join("spec/README.md"), "# Mine\n").unwrap();
    let asked = app
        .undo_turn_change(&change.proposal_id, &[], &UndoChoices::default())
        .unwrap();
    match asked {
        TurnUndo::Changed { files } => assert_eq!(files, ["README.md"]),
        other => panic!("expected a question, got {other:?}"),
    }
    assert_eq!(read(&fixture, "README.md"), "# Mine\n");

    // Restore puts the text from before the turn back.
    let restored = app
        .undo_turn_change(
            &change.proposal_id,
            &[],
            &UndoChoices {
                keep_mine: Vec::new(),
                restore: vec!["README.md".into()],
            },
        )
        .unwrap();
    assert!(matches!(restored, TurnUndo::Undone { .. }));
    assert_eq!(read(&fixture, "README.md"), readme);
    let change = app.preview_proposal(&change.proposal_id).unwrap().summary;
    assert!(change.reverted_by.is_some());
    assert!(
        app.undo_turn_change(&change.proposal_id, &[], &UndoChoices::default())
            .is_err(),
        "nothing is left to undo"
    );
}

#[test]
fn keep_mine_leaves_the_persons_edit_and_undoes_the_rest() {
    let (fixture, app) = in_place_setup();
    let run = edit_turn(
        &app,
        &fixture,
        &[
            ("README.md", "# Agent\n"),
            ("rules.yaml", "enabled: true\n"),
        ],
    );
    let change = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
    std::fs::write(fixture.root.join("spec/README.md"), "# Mine\n").unwrap();
    let kept = app
        .undo_turn_change(
            &change.proposal_id,
            &[],
            &UndoChoices {
                keep_mine: vec!["README.md".into()],
                restore: Vec::new(),
            },
        )
        .unwrap();
    assert!(matches!(kept, TurnUndo::Undone { .. }));
    assert_eq!(read(&fixture, "README.md"), "# Mine\n");
    assert_eq!(read(&fixture, "rules.yaml"), "enabled: false\n");
}

/// The turn change is recorded after the turn's end was announced; its discussion is announced
/// again afterwards, so a reader of the ended turn (a viewer's ask state) also reads its change.
#[test]
fn recording_a_turn_change_announces_its_discussion_again() {
    let (fixture, app) = in_place_setup();
    let run = edit_turn(&app, &fixture, &[("README.md", "# Agent\n")]);
    assert!(app.agent_run_proposal(&run.run_id).unwrap().is_some());
    let notices = app.core.changes().notices_after(0);
    let last = |matches: &dyn Fn(&crate::ChangeKind) -> bool| {
        notices.iter().rposition(|notice| matches(&notice.kind))
    };
    let document = last(&|kind| matches!(kind, crate::ChangeKind::DocumentChanged { .. }))
        .expect("the turn's document is announced");
    let discussion = last(&|kind| {
        matches!(kind, crate::ChangeKind::ConversationChanged { conversation_id, .. }
            if *conversation_id == run.conversation_id)
    })
    .expect("the discussion is announced");
    assert!(
        discussion > document,
        "the discussion was last announced before its turn change was recorded: {notices:?}"
    );
}

#[test]
fn a_turn_that_changes_nothing_records_no_change() {
    let (fixture, app) = in_place_setup();
    let run = edit_turn(&app, &fixture, &[("rules.yaml", "enabled: false\n")]);
    assert_eq!(run.status, AgentRunStatus::Completed, "{run:?}");
    assert!(app.agent_run_proposal(&run.run_id).unwrap().is_none());
}

#[test]
fn a_turn_whose_change_cannot_be_recorded_says_so_on_its_run() {
    let (fixture, app) = in_place_setup();
    let run = edit_turn(&app, &fixture, &[("rules.yaml", "enabled: true\n")]);
    assert_eq!(run.status, AgentRunStatus::Completed, "{run:?}");
    assert_eq!(run.error, None);

    // The snapshot belongs to another folder than the one compared: the folder's identity changed.
    let other = fixture.root.join("other");
    write(&other.join("a.md"), "a\n");
    let snapshot =
        take_snapshot(&root_of(&other), app.core.objects(), &Cancellation::new()).unwrap();
    let baseline = TurnBaseline {
        root: root_of(&fixture.root.join("spec")),
        snapshot: Mutex::new(snapshot),
        generation: AtomicU64::new(0),
        incomplete: AtomicBool::new(false),
        outside: Outside::Nothing,
    };
    assert!(record(&app.core, &run.run_id, &baseline).is_err());
    record_or_flag(&app.core, &run.run_id, &baseline);

    let run = app.agent_run(&run.run_id).unwrap();
    assert_eq!(run.status, AgentRunStatus::Completed);
    assert_eq!(run.error.as_deref(), Some(UNRECORDED));
}

#[test]
fn restoring_a_file_that_grew_too_large_to_read_asks_again_instead_of_failing() {
    let (fixture, app) = in_place_setup();
    let run = edit_turn(&app, &fixture, &[("README.md", "# Agent\n")]);
    let change = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
    let big = vec![b'x'; files::ASSET_LIMIT as usize + 1];
    std::fs::write(fixture.root.join("spec/README.md"), &big).unwrap();
    let restore = UndoChoices {
        keep_mine: Vec::new(),
        restore: vec!["README.md".into()],
    };
    match app
        .undo_turn_change(&change.proposal_id, &[], &restore)
        .unwrap()
    {
        TurnUndo::Changed { files } => assert_eq!(files, ["README.md"]),
        other => panic!("expected the question, got {other:?}"),
    }
    assert_eq!(
        std::fs::read(fixture.root.join("spec/README.md")).unwrap(),
        big
    );
}

/// The `DocumentChanged` notices published after `after`, as (path, revision).
fn document_notices(app: &Workbench, after: u64) -> Vec<(String, String)> {
    app.core
        .changes()
        .notices_after(after)
        .into_iter()
        .filter_map(|notice| match notice.kind {
            crate::ChangeKind::DocumentChanged {
                relative_path,
                revision,
                ..
            } => Some((relative_path, revision)),
            _ => None,
        })
        .collect()
}

/// Peer Spec's own writes while an in-place turn runs (the person's own change and an accepted
/// suggestion) are not the agent's: its turn change holds only what the agent wrote, its Undo
/// keeps them, and the turn's end announces the agent's documents at once.
#[test]
fn writes_beside_an_in_place_turn_stay_out_of_its_change_and_its_undo() {
    let (fixture, app) = in_place_setup();
    let run = start_turn(&app, &fixture, AgentActionIntent::RequestEdit);

    // The person edits README.md and accepts a suggestion for rules.yaml meanwhile.
    let readme = read(&fixture, "README.md");
    crate::own_changes::write_own_change(
        &app.core,
        &fixture.specification_id,
        "README.md",
        &files::digest(readme.as_bytes()),
        b"# Mine\n",
        crate::own_changes::OwnChangeRecord {
            kind: crate::own_changes::OwnChangeKind::OwnChange,
            summary: "Mine".into(),
            undoes: None,
        },
    )
    .unwrap();
    let suggestion = crate::review::test_support::publish_edits(
        &app,
        &fixture.run_id,
        &uuid::Uuid::new_v4().to_string(),
        None,
        "Enable the rules",
        vec![crate::review::test_support::ProposedEdit {
            relative_path: "rules.yaml".into(),
            expected_revision: files::digest(b"enabled: false\n"),
            after_source: "enabled: true\n".into(),
        }],
    )
    .unwrap();
    fixture.accept(&app, &suggestion).unwrap();
    assert_eq!(read(&fixture, "rules.yaml"), "enabled: true\n");

    let before_end = app
        .core
        .changes()
        .notices_after(0)
        .last()
        .map_or(0, |notice| notice.sequence);
    let run = finish_turn(&app, run, &[("notes.md", "# Agent notes\n")]);
    assert_eq!(run.status, AgentRunStatus::Completed, "{run:?}");
    let change = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
    assert!(change.applied_in_place);
    assert_eq!(change.affected_paths, ["notes.md"]);
    assert!(
        document_notices(&app, before_end)
            .contains(&("notes.md".into(), files::digest(b"# Agent notes\n"))),
        "the turn's end announces the agent's document"
    );

    let undone = app
        .undo_turn_change(&change.proposal_id, &[], &UndoChoices::default())
        .unwrap();
    assert!(matches!(undone, TurnUndo::Undone { .. }));
    assert!(!fixture.root.join("spec/notes.md").exists());
    assert_eq!(read(&fixture, "README.md"), "# Mine\n");
    assert_eq!(read(&fixture, "rules.yaml"), "enabled: true\n");
}

/// SPEC-035 D5 never applies to a joined specification: at Edit automatically its turn works in
/// a private copy, the folder is not written, and the copy's change is applied when the turn ends,
/// which sends it to the host as the guest's edit.
#[test]
fn a_joined_specifications_turn_works_in_a_copy_and_sends_its_change_to_the_host() {
    let (fixture, app) = in_place_setup();
    let session = crate::collaboration::replica::tests::bind_editor_replica(&fixture, &app);
    // An agent edit of a joined specification needs a discussion shared with everyone.
    fixture
        .database()
        .execute(
            "UPDATE conversations SET visibility='everyone' WHERE id=?1",
            [&fixture.conversation_id],
        )
        .unwrap();
    let readme = read(&fixture, "README.md");
    let run = edit_turn(&app, &fixture, &[("README.md", "# Agent\n")]);
    assert_eq!(run.status, AgentRunStatus::Completed, "{run:?}");
    assert_eq!(
        read(&fixture, "README.md"),
        readme,
        "the host's folder is not written"
    );
    let change = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
    assert!(!change.applied_in_place);
    assert_eq!(change.status, ProposalStatus::Pending);
    let input = crate::collaboration::replica::tests::queued_input(&fixture, session);
    assert_eq!(input["proposal"], change.proposal_id.as_str());
    assert_eq!(input["edits"][0]["after_source"], "# Agent\n");
}

/// A write beside the turn while its snapshot is read waits for the snapshot and is then kept
/// apart: once the specification names the turn's baseline, every write goes through it.
#[test]
fn a_write_while_the_snapshot_is_read_waits_for_it_and_stays_out_of_the_change() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let folder = fixture.root.join("work");
    for index in 0..300 {
        write(&folder.join(format!("{}/{index}.md", index % 3)), "text\n");
    }
    write(&folder.join("z.md"), "before\n");
    let root = root_of(&folder);
    let turns = InPlaceTurns::default();
    let objects = app.core.objects();
    std::thread::scope(|scope| {
        let hold = turns.acquire("specification", &|| Ok(())).unwrap();
        let taking = scope.spawn(|| {
            let (baseline, _) = hold
                .snapshot_and_track(
                    root.clone(),
                    Outside::Nothing,
                    objects,
                    &Cancellation::new(),
                )
                .unwrap();
            (hold, baseline)
        });
        while crate::execution::recover_lock(&turns.held)
            .get("specification")
            .is_none_or(Option::is_none)
        {
            std::thread::yield_now();
        }
        let after = files::digest(b"peer\n");
        objects.install(&after, b"peer\n").unwrap();
        let before = files::digest(b"before\n");
        turns
            .write_beside_turn(
                "specification",
                &[WrittenFile {
                    relative_path: "z.md",
                    replaces: vec![Some(&before)],
                    after: Some(&after),
                }],
                objects,
                || {
                    write(&folder.join("z.md"), "peer\n");
                    Ok(())
                },
                Result::is_ok,
            )
            .unwrap();
        let (_hold, baseline) = taking.join().unwrap();
        assert_eq!(baseline.generation.load(Ordering::SeqCst), 1);
        let snapshot = crate::execution::recover_lock(&baseline.snapshot);
        assert_eq!(
            compare(&root, &snapshot, objects).unwrap(),
            TurnDiff::default()
        );
    });
}

/// After Peer Spec's write the snapshot takes the written text, not what the agent wrote over it
/// right after: the agent's rewrite is the turn's change. A failed write leaves the snapshot.
#[test]
fn a_write_beside_the_turn_keeps_what_peer_spec_wrote_when_the_agent_writes_over_it() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let folder = fixture.root.join("work");
    write(&folder.join("a.md"), "before\n");
    write(&folder.join("b.md"), "before\n");
    let root = root_of(&folder);
    let turns = InPlaceTurns::default();
    let objects = app.core.objects();
    let hold = turns.acquire("specification", &|| Ok(())).unwrap();
    let (baseline, _) = hold
        .snapshot_and_track(
            root.clone(),
            Outside::Nothing,
            objects,
            &Cancellation::new(),
        )
        .unwrap();
    let before = files::digest(b"before\n");
    let peer = files::digest(b"peer\n");
    objects.install(&peer, b"peer\n").unwrap();
    let written = |path| WrittenFile {
        relative_path: path,
        replaces: vec![Some(&before)],
        after: Some(&peer),
    };
    turns
        .write_beside_turn(
            "specification",
            &[written("a.md")],
            objects,
            || {
                write(&folder.join("a.md"), "peer\n");
                // The agent writes over it at once.
                write(&folder.join("a.md"), "agent\n");
                Ok(())
            },
            Result::is_ok,
        )
        .unwrap();
    // A refused write returns its own error; the agent's edit of b.md stays the agent's.
    let refused = turns.write_beside_turn(
        "specification",
        &[written("b.md")],
        objects,
        || -> Result<(), WorkbenchError> {
            write(&folder.join("b.md"), "agent\n");
            Err(WorkbenchError::Conflict("refused".into()))
        },
        Result::is_ok,
    );
    assert!(matches!(refused, Err(WorkbenchError::Conflict(_))));
    let snapshot = crate::execution::recover_lock(&baseline.snapshot);
    let diff = compare(&root, &snapshot, objects).unwrap();
    let agent = files::digest(b"agent\n");
    let changes: Vec<(&str, Option<&str>, Option<&str>)> = diff
        .entries
        .iter()
        .map(|entry| {
            (
                entry.relative_path.as_str(),
                entry.before_digest.as_deref(),
                entry.after_digest.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        changes,
        [
            ("a.md", Some(peer.as_str()), Some(agent.as_str())),
            ("b.md", Some(before.as_str()), Some(agent.as_str())),
        ]
    );
    drop(snapshot);
    drop(hold);
}

/// A run that ended before its turn change was recorded (the app stopped while the turn ran, or
/// right after its end) gets it from the snapshot its capture froze, with Undo, once its
/// specification no longer waits for a source recovery decision; it is recorded only once.
#[test]
fn an_unsettled_in_place_turn_gets_its_turn_change_from_its_capture() {
    let (fixture, app) = in_place_setup();
    // A turn that changed nothing, then left as the app leaves it when it stops between the
    // run's end and its turn change: no settled change, no receipt, the agent's edit in the folder.
    let mut run = edit_turn(&app, &fixture, &[]);
    let unsettle = |status| {
        let state = app.writer().unwrap();
        let db = &state.store.connection;
        let mut stored = persistence::load(db, &run.run_id).unwrap().unwrap();
        stored.status = status;
        persistence::save(db, &stored).unwrap();
        db.execute(
            &format!(
                "UPDATE agent_runs SET snapshot=json_remove(snapshot,'{SETTLED_KEY}') WHERE id=?1"
            ),
            [&run.run_id],
        )
        .unwrap();
        db.execute(
            "DELETE FROM agent_result_receipts WHERE run_id=?1",
            [&run.run_id],
        )
        .unwrap();
    };
    unsettle(AgentRunStatus::Completed);
    write(&fixture.root.join("spec/notes.md"), "# Agent notes\n");

    // A source operation waiting for a decision holds the specification: the turn waits for it.
    {
        let state = app.writer().unwrap();
        let db = &state.store.connection;
        db.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
        db.execute(
            "INSERT INTO source_reservations(specification_id,operation_id) VALUES(?1,'pending')",
            [&fixture.specification_id],
        )
        .unwrap();
    }
    record_unsettled(&app.core);
    assert!(app.agent_run_proposal(&run.run_id).unwrap().is_none());
    {
        let state = app.writer().unwrap();
        let db = &state.store.connection;
        db.execute("DELETE FROM source_reservations", []).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON").unwrap();
    }

    record_unsettled(&app.core);
    let change = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
    assert!(change.applied_in_place);
    assert_eq!(change.affected_paths, ["notes.md"]);
    // Settled: a later edit of the folder is never credited to that run.
    write(&fixture.root.join("spec/later.md"), "# Later\n");
    record_unsettled(&app.core);
    let again = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
    assert_eq!(again.proposal_id, change.proposal_id);
    assert_eq!(again.affected_paths, ["notes.md"]);
    let undone = app
        .undo_turn_change(&change.proposal_id, &[], &UndoChoices::default())
        .unwrap();
    assert!(matches!(undone, TurnUndo::Undone { .. }));
    assert!(!fixture.root.join("spec/notes.md").exists());
    run = app.agent_run(&run.run_id).unwrap();
    assert_eq!(run.status, AgentRunStatus::Completed);
}

/// The baseline of the specification folder now, with `outside` stamped as before a turn.
fn baseline_now(app: &Workbench, fixture: &ProposalFixture, outside: Outside) -> TurnBaseline {
    let root = SpecificationRoot {
        specification_id: fixture.specification_id.clone(),
        ..root_of(&fixture.root.join("spec"))
    };
    let snapshot = take_snapshot(&root, app.core.objects(), &Cancellation::new()).unwrap();
    TurnBaseline {
        root,
        snapshot: Mutex::new(snapshot),
        generation: AtomicU64::new(0),
        incomplete: AtomicBool::new(false),
        outside,
    }
}

fn canonical(path: &Path) -> std::path::PathBuf {
    crate::platform::canonicalize(path).unwrap()
}

/// Files of the project outside the specification that changed during an in-place turn are
/// listed on the run without Undo; crowded folders and Peer Spec's data folder (here inside the
/// project) are left out, and the turn change still covers the specification only.
#[test]
fn files_changed_outside_the_specification_are_listed_on_the_run() {
    let (fixture, app) = in_place_setup();
    let run = edit_turn(&app, &fixture, &[]);
    write(&fixture.root.join("src/main.rs"), "fn main() {}\n");
    write(&fixture.root.join("src/old.rs"), "// old\n");
    for index in 0..CROWDED_FOLDER_FILES {
        write(
            &fixture.root.join(format!("deps/{index}.js")),
            "dependency\n",
        );
    }
    let scope = OutsideScope::of(
        &canonical(&fixture.root),
        &canonical(&fixture.root.join("spec")),
    );
    let outside = Outside::before_turn(scope, app.core.directory(), &Cancellation::new()).unwrap();
    assert!(matches!(outside, Outside::Stamped { .. }));
    let baseline = baseline_now(&app, &fixture, outside);

    // The turn (or a command it ran) changes the project around the specification too.
    write(&fixture.root.join("src/main.rs"), "fn main() { run(); }\n");
    std::fs::remove_file(fixture.root.join("src/old.rs")).unwrap();
    write(&fixture.root.join("src/new.rs"), "// new\n");
    write(&fixture.root.join("deps/0.js"), "changed dependency\n");
    write(&fixture.root.join("spec/notes.md"), "# Notes\n");

    let change = record(&app.core, &run.run_id, &baseline).unwrap().unwrap();
    let recorded = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
    assert_eq!(recorded.proposal_id, change);
    assert_eq!(recorded.affected_paths, ["notes.md"]);
    let run = app.agent_run(&run.run_id).unwrap();
    let outside: Vec<_> = run
        .excluded_files
        .iter()
        .filter_map(|file| match file.reason {
            ExcludedReason::OutsideSpecification(change) => {
                Some((file.relative_path.as_str(), change))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        outside,
        [
            ("src/main.rs", OutsideChange::Modified),
            ("src/new.rs", OutsideChange::Added),
            ("src/old.rs", OutsideChange::Deleted),
        ]
    );
    // The turn change's presentation hands the same files to its card and the review.
    let presentation = app.proposal_presentation(&change).unwrap();
    assert_eq!(
        presentation
            .outside_files
            .iter()
            .map(|file| (file.relative_path.as_str(), file.change))
            .collect::<Vec<_>>(),
        outside
    );
    assert_eq!(run.error, None);
}

/// A turn that changed only files outside the specification still records a turn change, with no
/// entries: its card and review list those files, and there is nothing to undo.
#[test]
fn a_turn_that_changed_only_files_outside_the_specification_records_a_card() {
    let (fixture, app) = in_place_setup();
    let run = edit_turn(&app, &fixture, &[]);
    write(&fixture.root.join("src/old.rs"), "// old\n");
    let scope = OutsideScope::of(
        &canonical(&fixture.root),
        &canonical(&fixture.root.join("spec")),
    );
    let outside = Outside::before_turn(scope, app.core.directory(), &Cancellation::new()).unwrap();
    let baseline = baseline_now(&app, &fixture, outside);
    write(&fixture.root.join("src/new.rs"), "// new\n");
    std::fs::remove_file(fixture.root.join("src/old.rs")).unwrap();

    let change = record(&app.core, &run.run_id, &baseline).unwrap().unwrap();
    let presentation = app.proposal_presentation(&change).unwrap();
    assert!(presentation.detail.summary.applied_in_place);
    assert!(presentation.detail.summary.affected_paths.is_empty());
    assert!(presentation.transcript.shows_card);
    assert!(presentation.overview.is_none());
    assert_eq!(
        presentation
            .outside_files
            .iter()
            .map(|file| (file.relative_path.as_str(), file.change))
            .collect::<Vec<_>>(),
        [
            ("src/new.rs", OutsideChange::Added),
            ("src/old.rs", OutsideChange::Deleted),
        ]
    );
}

/// Outside changes that could not be checked (past the bound, or after a restart) are named on
/// the run, also when the turn changed nothing in the specification.
#[test]
fn unchecked_changes_outside_the_specification_are_named_on_the_run() {
    let (fixture, app) = in_place_setup();
    let run = edit_turn(&app, &fixture, &[]);
    let baseline = baseline_now(&app, &fixture, Outside::Unchecked);
    assert_eq!(record(&app.core, &run.run_id, &baseline).unwrap(), None);
    let run = app.agent_run(&run.run_id).unwrap();
    assert_eq!(run.error.as_deref(), Some(OUTSIDE_UNCHECKED));
}

/// A Git project is stamped from its working tree without ignored files.
#[test]
fn a_git_project_is_stamped_without_its_ignored_files() {
    let (fixture, app) = in_place_setup();
    let project = fixture.root.join("repository");
    write(&project.join("spec/README.md"), "# Specification\n");
    write(&project.join(".gitignore"), "ignored/\n");
    write(&project.join("tracked.md"), "tracked\n");
    write(&project.join("ignored/output.log"), "log\n");
    let git = |args: &[&str]| {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(&project)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "tracked.md", ".gitignore"]);
    let scope = OutsideScope::of(&canonical(&project), &canonical(&project.join("spec")));
    let outside = Outside::before_turn(scope, app.core.directory(), &Cancellation::new()).unwrap();
    let Outside::Stamped { files, .. } = &outside else {
        panic!("a Git project is stamped");
    };
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        [".gitignore", "tracked.md"]
    );

    write(&project.join("tracked.md"), "tracked and changed\n");
    write(&project.join("untracked.md"), "new\n");
    write(&project.join("ignored/output.log"), "more log\n");
    write(&project.join("spec/README.md"), "# Changed specification\n");
    assert_eq!(
        outside.changed(app.core.directory()).unwrap(),
        [
            ("tracked.md".to_owned(), OutsideChange::Modified),
            ("untracked.md".to_owned(), OutsideChange::Added),
        ]
    );
}
