//! In-place turns (SPEC-035 D5): the snapshot's bounds, the comparison after the turn, turns of one
//! specification at the same time and whose change each file is, and with the in-process fake
//! provider a whole turn's change, its Undo per file and for the rest, and the keep / restore
//! question.
use super::*;
use crate::agent::providers::fake::{MODEL, QUESTION};
use crate::agent::work_steps::{self, RunWorkStepKind, StepUpdate};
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

fn claim<'a>(specification_id: &'a str, run_id: &'a str) -> TurnClaim<'a> {
    TurnClaim {
        specification_id,
        run_id,
        edits: true,
    }
}

fn acquire<'a>(turns: &'a InPlaceTurns, specification: &str, run: &str) -> InPlaceHold<'a> {
    turns
        .acquire(claim(specification, run), &|| Ok(()), &|_| Ok(false))
        .unwrap()
}

#[test]
fn turns_share_a_specification_that_an_undo_holds_alone() {
    let turns = InPlaceTurns::default();
    let stop = || Err(WorkbenchError::Cancelled("stopped".into()));
    let refused = |result: Result<InPlaceHold<'_>, WorkbenchError>| {
        assert!(matches!(result, Err(WorkbenchError::Conflict(_))));
    };
    let first = acquire(&turns, "one", "first");
    let second = acquire(&turns, "one", "second");
    refused(turns.hold_now("one"));
    // An ended turn still records its change: a new edit turn waits for it, an answer does not.
    let ended = |run_id: &str| Ok(run_id == "first");
    let waited = turns.acquire(claim("one", "third"), &stop, &ended);
    assert!(matches!(waited, Err(WorkbenchError::Cancelled(_))));
    let answer = TurnClaim {
        edits: false,
        ..claim("one", "answer")
    };
    drop(turns.acquire(answer, &stop, &ended).unwrap());
    // Releasing one turn leaves the other.
    drop(first);
    refused(turns.hold_now("one"));
    assert!(matches!(
        turns.require_free("one"),
        Err(WorkbenchError::Conflict(_))
    ));
    turns.require_free("two").unwrap();
    drop(second);
    turns.require_free("one").unwrap();

    let undo = turns.hold_now("one").unwrap();
    refused(turns.hold_now("one"));
    let waited = turns.acquire(claim("one", "first"), &stop, &|_| Ok(false));
    assert!(matches!(waited, Err(WorkbenchError::Cancelled(_))));
    drop(undo);
    drop(acquire(&turns, "one", "first"));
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
    start_turn_in(app, &fixture.conversation_id, intent)
}

fn start_turn_in(app: &Workbench, conversation: &str, intent: AgentActionIntent) -> AgentRun {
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
    let write: Vec<_> = writes
        .iter()
        .map(|(path, text)| json!({"path": path, "text": text}))
        .collect();
    finish_turn_with(app, run, json!({"write": write}))
}

/// Answers the held turn with the fake provider's edit `script` and waits for settlement.
fn finish_turn_with(app: &Workbench, run: AgentRun, script: serde_json::Value) -> AgentRun {
    let request = run.question_request.unwrap();
    let draft = app
        .read_agent_question_draft(&run.run_id, &request.request_id)
        .unwrap();
    let draft = app
        .save_agent_question_draft(
            &run.run_id,
            &request.request_id,
            draft.revision,
            vec![AgentAnswer {
                question_id: QUESTION.into(),
                answers: vec![script.to_string()],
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
        TurnUndo::Changed { files, .. } => assert_eq!(files, paths),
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
        TurnUndo::Changed { files, .. } => assert_eq!(files, ["README.md"]),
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
    let baseline = TurnBaseline::new(
        root_of(&fixture.root.join("spec")),
        snapshot,
        Outside::Nothing,
        Evidence::default(),
    );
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
        TurnUndo::Changed { files, .. } => assert_eq!(files, ["README.md"]),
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

/// PeerSpec's own writes while an in-place turn runs (the person's own change and an accepted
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
        let hold = acquire(&turns, "specification", "run");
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
        while turns.tracked("specification").is_empty() {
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
        let diff = compare(&root, &snapshot, objects).unwrap();
        assert!(diff.entries.is_empty() && diff.excluded.is_empty());
    });
}

/// After PeerSpec's write the snapshot takes the written text, not what the agent wrote over it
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
    let hold = acquire(&turns, "specification", "run");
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
        .undo_turn_change(&change.proposal_id, &[], &restore("notes.md"))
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
    TurnBaseline::new(root, snapshot, outside, Evidence::default())
}

fn canonical(path: &Path) -> std::path::PathBuf {
    crate::platform::canonicalize(path).unwrap()
}

/// Files of the project outside the specification that changed during an in-place turn are
/// listed on the run without Undo; crowded folders and PeerSpec's data folder (here inside the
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

fn discussion(app: &Workbench, fixture: &ProposalFixture) -> String {
    let owner = crate::conversations::DiscussionOwner::specification(&fixture.specification_id);
    let draft = app
        .start_chat_draft(&owner, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Second", "Change something else")
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap()
        .conversation_id
}

fn paths_of(app: &Workbench, run: &AgentRun) -> Vec<String> {
    app.agent_run_proposal(&run.run_id)
        .unwrap()
        .map(|change| change.affected_paths)
        .unwrap_or_default()
}

fn undo_with(
    app: &Workbench,
    run: &AgentRun,
    paths: &[&str],
    choices: &UndoChoices,
) -> Result<TurnUndo, WorkbenchError> {
    let change = app.agent_run_proposal(&run.run_id)?.unwrap();
    let paths: Vec<String> = paths.iter().map(|path| (*path).to_owned()).collect();
    app.undo_turn_change(&change.proposal_id, &paths, choices)
}

/// Undoes the whole change of `run` without a choice: the files it asks about, none when undone.
fn undo(app: &Workbench, run: &AgentRun) -> Vec<String> {
    asked(undo_with(app, run, &[], &UndoChoices::default()))
}

fn asked(outcome: Result<TurnUndo, WorkbenchError>) -> Vec<String> {
    match outcome.unwrap() {
        TurnUndo::Changed { files, .. } => files,
        TurnUndo::Undone { .. } | TurnUndo::Unchanged => Vec::new(),
    }
}

fn restore(path: &str) -> UndoChoices {
    UndoChoices {
        keep_mine: Vec::new(),
        restore: vec![path.into()],
    }
}

fn keep(path: &str) -> UndoChoices {
    UndoChoices {
        keep_mine: vec![path.into()],
        restore: Vec::new(),
    }
}

fn reports(app: &Workbench, run: &AgentRun, path: &str) {
    report(&app.core, &run.run_id, path, &FileEdits::paths([path])).unwrap();
}

/// The provider of the held `run` reports an edit of `path` and makes it, while the turn goes on.
fn edit_meanwhile(
    app: &Workbench,
    fixture: &ProposalFixture,
    run: &AgentRun,
    path: &str,
    text: &str,
) {
    reports(app, run, path);
    write(&fixture.root.join("spec").join(path), text);
}

/// Two running edit turns, of two discussions.
fn two_turns(app: &Workbench, fixture: &ProposalFixture) -> (AgentRun, AgentRun) {
    let other = discussion(app, fixture);
    let first = start_turn(app, fixture, AgentActionIntent::RequestEdit);
    let second = start_turn_in(app, &other, AgentActionIntent::RequestEdit);
    (first, second)
}

/// Whose a changed file is, by who reported it and what the turns that ended beside it recorded.
#[test]
fn a_verdict_is_certain_only_when_no_other_turn_can_have_changed_the_file() {
    use Verdict::{Certain, Leave, Uncertain};
    let entry = Entry {
        relative_path: "a.md".into(),
        kind: EntryKind::Modified,
        before_digest: Some("before".into()),
        after_digest: Some("now".into()),
    };
    let set = |paths: &[&str]| -> BTreeSet<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    };
    let running = |paths: &[&str]| OtherTurn {
        edits: true,
        reported: set(paths),
        recorded: None,
    };
    let ended = |paths: &[&str], recorded: Option<&str>| OtherTurn {
        edits: true,
        reported: set(paths),
        recorded: Some(
            recorded
                .map(|after| ("a.md".to_owned(), Some(after.to_owned())))
                .into_iter()
                .collect(),
        ),
    };
    let answer = |paths: &[&str]| OtherTurn {
        edits: false,
        ..ended(paths, None)
    };
    let (mine, none): (&[&str], &[&str]) = (&["/spec/a.md"], &[]);
    let other_file = &["/spec/b.md"];
    for (own, others, expected) in [
        (none, vec![], Certain),
        (mine, vec![], Certain),
        (
            mine,
            vec![running(other_file), ended(other_file, None)],
            Certain,
        ),
        (mine, vec![running(mine)], Uncertain),
        (mine, vec![ended(mine, Some("then"))], Uncertain),
        (mine, vec![ended(mine, None)], Uncertain),
        // Recorded though never reported: a command of the other turn wrote it.
        (mine, vec![ended(none, Some("then"))], Uncertain),
        (none, vec![running(none)], Uncertain),
        (none, vec![ended(none, None)], Uncertain),
        (none, vec![running(mine)], Leave),
        (none, vec![running(&["/spec"])], Leave),
        (none, vec![ended(mine, Some("then"))], Leave),
        (none, vec![ended(none, Some("now"))], Leave),
        (none, vec![ended(none, Some("then"))], Uncertain),
        // The other turn did not record what it reported.
        (none, vec![ended(mine, None)], Uncertain),
        (none, vec![ended(mine, None), running(mine)], Leave),
        // An answer turn's edit is in no change, also of a file a third turn recorded.
        (
            none,
            vec![ended(mine, Some("then")), answer(mine)],
            Uncertain,
        ),
        (
            none,
            vec![ended(mine, Some("then")), answer(other_file)],
            Leave,
        ),
    ] {
        let found = verdict(&set(own), &others, "/spec/a.md", &entry);
        assert_eq!(found, expected, "{own:?} beside {}", others.len());
    }
}

/// Separate sessions: both discussions' agents work before either ends, each change holds only its
/// own files, and Undo waits for every turn and then keeps the other's change.
#[test]
fn two_discussions_of_one_specification_edit_at_the_same_time() {
    let (fixture, app) = in_place_setup();
    let (first, second) = two_turns(&app, &fixture);
    edit_meanwhile(&app, &fixture, &second, "rules.yaml", "enabled: true\n");
    let first = finish_turn(&app, first, &[("README.md", "# First\n")]);
    assert_eq!(paths_of(&app, &first), ["README.md"]);
    assert_eq!(first.error, None);
    let refused = undo_with(&app, &first, &[], &UndoChoices::default());
    assert!(matches!(refused, Err(WorkbenchError::Conflict(_))));

    let second = finish_turn(&app, second, &[("notes.md", "# Second\n")]);
    assert_eq!(paths_of(&app, &second), ["notes.md", "rules.yaml"]);
    assert_eq!(second.error, None);

    assert!(undo(&app, &first).is_empty());
    assert!(read(&fixture, "README.md").starts_with("# Original"));
    assert_eq!(read(&fixture, "rules.yaml"), "enabled: true\n");
    assert_eq!(read(&fixture, "notes.md"), "# Second\n");
}

/// A file both agents edited is in both changes, and Undo of either asks before it removes the
/// other's text; the files that are certainly the turn's own need no question.
#[test]
fn undo_asks_about_a_file_two_turns_edited() {
    let (fixture, app) = in_place_setup();
    let original = read(&fixture, "README.md");
    let (first, second) = two_turns(&app, &fixture);
    edit_meanwhile(&app, &fixture, &second, "README.md", "# Second\n");
    let first = finish_turn(
        &app,
        first,
        &[
            ("README.md", "# Both\n"),
            ("rules.yaml", "enabled: true\n"),
            ("notes.md", "n\n"),
        ],
    );
    let second = finish_turn(&app, second, &[]);
    assert_eq!(
        paths_of(&app, &first),
        ["README.md", "notes.md", "rules.yaml"]
    );
    assert_eq!(paths_of(&app, &second), ["README.md"]);

    assert_eq!(undo(&app, &first), ["README.md"]);
    let one = |paths: &[&str]| undo_with(&app, &first, paths, &UndoChoices::default());
    assert_eq!(asked(one(&["README.md"])), ["README.md"]);
    assert_eq!(read(&fixture, "README.md"), "# Both\n");
    assert_eq!(read(&fixture, "rules.yaml"), "enabled: true\n");
    assert!(asked(one(&["notes.md"])).is_empty());

    assert!(asked(undo_with(&app, &first, &[], &keep("README.md"))).is_empty());
    assert_eq!(read(&fixture, "README.md"), "# Both\n");
    assert_eq!(read(&fixture, "rules.yaml"), "enabled: false\n");
    // Kept, so not undone: Undo again asks again.
    assert_eq!(undo(&app, &first), ["README.md"]);
    assert!(asked(undo_with(&app, &first, &[], &restore("README.md"))).is_empty());
    assert_eq!(read(&fixture, "README.md"), original);
}

/// The person's edit in another program between two turns' starts: the later turn's change starts
/// from its own snapshot, so its Undo brings that edit back.
#[test]
fn a_hand_edit_between_two_snapshots_survives_undo_of_the_later_turn() {
    let (fixture, app) = in_place_setup();
    let other = discussion(&app, &fixture);
    let first = start_turn(&app, &fixture, AgentActionIntent::RequestEdit);
    write(&fixture.root.join("spec/README.md"), "# Mine\n");
    let second = start_turn_in(&app, &other, AgentActionIntent::RequestEdit);
    let second = finish_turn(&app, second, &[("README.md", "# Second\n")]);
    finish_turn(&app, first, &[]);
    assert!(undo(&app, &second).is_empty());
    assert_eq!(read(&fixture, "README.md"), "# Mine\n");
}

/// A command's write is reported by nobody: the turn that ends first records it as uncertain. It
/// is not the other's too, unless that turn then edits it, whose Undo must not remove it unasked.
#[test]
fn an_unreported_write_is_uncertain_and_recorded_once() {
    let (fixture, app) = in_place_setup();
    let (first, second) = two_turns(&app, &fixture);
    let script = json!({
        "write": [{"path": "README.md", "text": "# First\n"}],
        "unreported": [
            {"path": "generated.md", "text": "generated\n"},
            {"path": "rules.yaml", "text": "enabled: true\n"},
        ],
    });
    let first = finish_turn_with(&app, first, script);
    let second = finish_turn(&app, second, &[("rules.yaml", "enabled: maybe\n")]);
    assert_eq!(
        paths_of(&app, &first),
        ["README.md", "generated.md", "rules.yaml"]
    );
    assert_eq!(paths_of(&app, &second), ["rules.yaml"]);
    assert_eq!(undo(&app, &first), ["generated.md", "rules.yaml"]);
    assert_eq!(undo(&app, &second), ["rules.yaml"]);

    // An answer that reported no edit takes no part, so nothing is uncertain beside it.
    let answering = start_turn(&app, &fixture, AgentActionIntent::Answer);
    let other = discussion(&app, &fixture);
    let editing = start_turn_in(&app, &other, AgentActionIntent::RequestEdit);
    let script = json!({"unreported": [{"path": "generated.md", "text": "again\n"}]});
    let editing = finish_turn_with(&app, editing, script);
    finish_turn(&app, answering, &[]);
    assert!(undo(&app, &editing).is_empty());
    assert_eq!(read(&fixture, "generated.md"), "generated\n");
}

/// An answer-only turn that edits all the same records nothing: its file is in the edit turn's
/// change, as uncertain, whether the answer still runs or has ended, also when a third turn
/// recorded the file.
#[test]
fn a_file_an_answer_turn_edited_is_uncertain_in_the_edit_turn() {
    for answer_ends_first in [false, true] {
        let (fixture, app) = in_place_setup();
        let other = discussion(&app, &fixture);
        let editing = start_turn(&app, &fixture, AgentActionIntent::RequestEdit);
        let answering = start_turn_in(&app, &other, AgentActionIntent::Answer);
        edit_meanwhile(&app, &fixture, &answering, "notes.md", "# Answer\n");
        edit_meanwhile(&app, &fixture, &answering, "rules.yaml", "enabled: true\n");
        reports(&app, &answering, "shared.md");
        let third = discussion(&app, &fixture);
        let third = start_turn_in(&app, &third, AgentActionIntent::RequestEdit);
        finish_turn(&app, third, &[("shared.md", "# Shared\n")]);
        let writes = [
            ("README.md", "# Edit\n"),
            ("rules.yaml", "enabled: maybe\n"),
        ];
        let editing = if answer_ends_first {
            finish_turn(&app, answering, &[]);
            finish_turn(&app, editing, &writes)
        } else {
            let editing = finish_turn(&app, editing, &writes);
            finish_turn(&app, answering, &[]);
            editing
        };
        assert_eq!(
            paths_of(&app, &editing),
            ["README.md", "notes.md", "rules.yaml", "shared.md"]
        );
        let asked = undo_with(&app, &editing, &[], &UndoChoices::default()).unwrap();
        let TurnUndo::Changed { files, added } = asked else {
            panic!("Undo asks about the answer's files")
        };
        assert_eq!(files, ["notes.md", "rules.yaml", "shared.md"]);
        assert_eq!(added, ["notes.md", "shared.md"]);
        assert_eq!(read(&fixture, "notes.md"), "# Answer\n");
    }
}

/// A file left to the turn that reported it is in that turn's change, as uncertain, also when its
/// edit was then declined.
#[test]
fn an_edit_declined_after_the_other_turn_ended_leaves_its_file_uncertain() {
    let (fixture, app) = in_place_setup();
    let (first, second) = two_turns(&app, &fixture);
    reports(&app, &second, "README.md");
    let script = json!({"unreported": [{"path": "README.md", "text": "# By a command\n"}]});
    let first = finish_turn_with(&app, first, script);
    assert!(app.agent_run_proposal(&first.run_id).unwrap().is_none());
    report(
        &app.core,
        &second.run_id,
        "README.md",
        &FileEdits::NotWritten,
    )
    .unwrap();
    let second = finish_turn(&app, second, &[]);
    assert_eq!(paths_of(&app, &second), ["README.md"]);
    assert_eq!(undo(&app, &second), ["README.md"]);
}

#[test]
fn an_edit_reverted_before_the_end_does_not_make_the_file_another_turns() {
    let (fixture, app) = in_place_setup();
    let original = read(&fixture, "README.md");
    let (first, second) = two_turns(&app, &fixture);
    edit_meanwhile(&app, &fixture, &second, "README.md", "# Tried\n");
    write(&fixture.root.join("spec/README.md"), &original);
    let second = finish_turn(&app, second, &[]);
    assert!(app.agent_run_proposal(&second.run_id).unwrap().is_none());
    let script = json!({"unreported": [{"path": "README.md", "text": "# By a command\n"}]});
    let first = finish_turn_with(&app, first, script);
    assert_eq!(undo(&app, &first), ["README.md"]);
}

/// What a turn could not record (a change too large, a failed recording) is not taken for
/// recorded: the turn beside it has the file, as uncertain.
#[test]
fn a_file_the_other_turn_could_not_record_is_uncertain() {
    let (fixture, app) = in_place_setup();
    let (first, second) = two_turns(&app, &fixture);
    let many = fixture.root.join("spec/many");
    edit_meanwhile(&app, &fixture, &second, "README.md", "# Second\n");
    for index in 0..=PROPOSAL_ENTRY_LIMIT {
        write(&many.join(format!("{index}.txt")), "x");
    }
    let second = finish_turn(&app, second, &[]);
    assert!(second.error.unwrap().contains("too large to record"));
    std::fs::remove_dir_all(&many).unwrap();
    let first = finish_turn(&app, first, &[]);
    assert_eq!(paths_of(&app, &first), ["README.md"]);
    assert_eq!(undo(&app, &first), ["README.md"]);

    let (first, second) = two_turns(&app, &fixture);
    edit_meanwhile(&app, &fixture, &second, "rules.yaml", "enabled: true\n");
    // As the turn's hold does when its recording failed.
    let turns = app.core.in_place_turns();
    turns.finish(&fixture.specification_id, &second.run_id, Recorded::new());
    let first = finish_turn(&app, first, &[]);
    assert_eq!(undo(&app, &first), ["rules.yaml"]);
}

/// A turn stopped while its snapshot was read has no part of the files as "absent" before.
#[test]
fn a_cancelled_snapshot_does_not_change_the_other_turns_change() {
    let (fixture, app) = in_place_setup();
    let original = read(&fixture, "README.md");
    let first = start_turn(&app, &fixture, AgentActionIntent::RequestEdit);
    let turns = app.core.in_place_turns();
    let stopped = acquire(turns, &fixture.specification_id, "stopped");
    let cancelled = Cancellation::new();
    cancelled.cancel();
    let root = root_of(&fixture.root.join("spec"));
    assert!(
        stopped
            .snapshot_and_track(root, Outside::Nothing, app.core.objects(), &cancelled)
            .is_err()
    );
    let first = finish_turn(&app, first, &[("README.md", "# First\n")]);
    drop(stopped);
    assert!(undo(&app, &first).is_empty());
    assert_eq!(read(&fixture, "README.md"), original);
}

/// A command moves the file the other agent edited: its new name holds the text of both, so
/// nothing removes it unasked.
#[test]
fn a_shell_move_of_a_file_the_other_turn_edited_keeps_its_text() {
    let (fixture, app) = in_place_setup();
    let original = read(&fixture, "README.md");
    let (first, second) = two_turns(&app, &fixture);
    edit_meanwhile(&app, &fixture, &first, "README.md", "# First\n");
    let spec = fixture.root.join("spec");
    std::fs::rename(spec.join("README.md"), spec.join("moved.md")).unwrap();
    let second = finish_turn(&app, second, &[]);
    let first = finish_turn(&app, first, &[]);
    assert_eq!(paths_of(&app, &second), ["moved.md"]);
    assert_eq!(paths_of(&app, &first), ["README.md"]);
    assert!(undo(&app, &first).is_empty());
    assert_eq!(read(&fixture, "README.md"), original);
    assert_eq!(undo(&app, &second), ["moved.md"]);
    assert_eq!(read(&fixture, "moved.md"), "# First\n");
}

/// The same with the new file written by a reported edit, whichever turn ends first: it holds the
/// only copy of the other's text.
#[test]
fn a_reported_copy_of_a_file_deleted_by_a_command_is_uncertain() {
    for other_ends_first in [false, true] {
        let (fixture, app) = in_place_setup();
        let (first, second) = two_turns(&app, &fixture);
        edit_meanwhile(&app, &fixture, &first, "README.md", "# First\n");
        std::fs::remove_file(fixture.root.join("spec/README.md")).unwrap();
        let copy = [("moved.md", "# First\n")];
        let second = if other_ends_first {
            edit_meanwhile(&app, &fixture, &second, copy[0].0, copy[0].1);
            finish_turn(&app, first, &[]);
            finish_turn(&app, second, &copy)
        } else {
            let second = finish_turn(&app, second, &copy);
            finish_turn(&app, first, &[]);
            second
        };
        assert_eq!(paths_of(&app, &second), ["moved.md"]);
        let asked = undo_with(&app, &second, &[], &UndoChoices::default()).unwrap();
        let TurnUndo::Changed { files, added } = asked else {
            panic!("Undo asks about the copy")
        };
        assert_eq!((&files, &added), (&vec!["moved.md".to_owned()], &files));
    }
}

/// The same for a file the other turn created after this turn's snapshot, reported or recorded: no
/// entry of this turn's change names it.
#[test]
fn a_moved_file_the_other_turn_created_meanwhile_is_uncertain() {
    for recorded in [false, true] {
        let (fixture, app) = in_place_setup();
        let (first, second) = two_turns(&app, &fixture);
        let first = if recorded {
            let script = json!({"unreported": [{"path": "draft.md", "text": "# First\n"}]});
            let first = finish_turn_with(&app, first, script);
            assert_eq!(paths_of(&app, &first), ["draft.md"]);
            None
        } else {
            edit_meanwhile(&app, &fixture, &first, "draft.md", "# First\n");
            Some(first)
        };
        let spec = fixture.root.join("spec");
        std::fs::rename(spec.join("draft.md"), spec.join("design.md")).unwrap();
        reports(&app, &second, "draft.md");
        reports(&app, &second, "design.md");
        let second = finish_turn(&app, second, &[("README.md", "# Second\n")]);
        if let Some(first) = first {
            finish_turn(&app, first, &[]);
        }
        assert_eq!(paths_of(&app, &second), ["README.md", "design.md"]);
        assert_eq!(undo(&app, &second), ["design.md"]);
        assert_eq!(read(&fixture, "design.md"), "# First\n");
    }
}

/// A write that waited for its turn's end is still seen by a turn that starts before it runs.
#[test]
fn a_waiting_write_and_a_new_turn_share_the_gate() {
    let turns = InPlaceTurns::default();
    let hold = acquire(&turns, "specification", "first");
    let waited_for = turns.gate("specification");
    drop(hold);
    let _hold = acquire(&turns, "specification", "second");
    assert!(Arc::ptr_eq(&waited_for, &turns.gate("specification")));
}

/// Puts the ended `run` back among the running turns, with `outside` stamped now.
fn rejoin<'a>(
    app: &'a Workbench,
    fixture: &ProposalFixture,
    run: &AgentRun,
    outside: Outside,
) -> (InPlaceHold<'a>, Arc<TurnBaseline>) {
    let hold = acquire(
        app.core.in_place_turns(),
        &fixture.specification_id,
        &run.run_id,
    );
    let root = SpecificationRoot {
        specification_id: fixture.specification_id.clone(),
        ..root_of(&fixture.root.join("spec"))
    };
    let (baseline, _) = hold
        .snapshot_and_track(root, outside, app.core.objects(), &Cancellation::new())
        .unwrap();
    (hold, baseline)
}

/// A file outside the specification that only the other turn reported is not listed as this
/// turn's, whether that turn still runs or has ended.
#[test]
fn outside_files_of_a_concurrent_turn_are_not_listed() {
    let (fixture, app) = in_place_setup();
    let other = discussion(&app, &fixture);
    let first = edit_turn(&app, &fixture, &[]);
    let second = start_turn_in(&app, &other, AgentActionIntent::RequestEdit);
    let second = finish_turn(&app, second, &[]);
    write(&fixture.root.join("src/shared.rs"), "// before\n");
    let stamped = || {
        let scope = OutsideScope::of(
            &canonical(&fixture.root),
            &canonical(&fixture.root.join("spec")),
        );
        Outside::before_turn(scope, app.core.directory(), &Cancellation::new()).unwrap()
    };
    let (_first_hold, first_baseline) = rejoin(&app, &fixture, &first, stamped());
    let (_second_hold, second_baseline) = rejoin(&app, &fixture, &second, stamped());
    for (run, path) in [(&first, "first.rs"), (&second, "second.rs")] {
        let file = fixture.root.join("src").join(path);
        let edits = FileEdits::paths([file.to_str().unwrap()]);
        report(&app.core, &run.run_id, path, &edits).unwrap();
        write(&file, "// new\n");
    }
    write(&fixture.root.join("src/shared.rs"), "// by a command\n");
    record(&app.core, &first.run_id, &first_baseline).unwrap();
    record(&app.core, &second.run_id, &second_baseline).unwrap();
    for (run, own) in [(&first, "src/first.rs"), (&second, "src/second.rs")] {
        let run = app.agent_run(&run.run_id).unwrap();
        let listed: Vec<_> = run
            .excluded_files
            .iter()
            .map(|file| file.relative_path.as_str())
            .collect();
        assert_eq!(listed, [own, "src/shared.rs"]);
    }
}

/// Leaves `run` as the app leaves it when it stops while the turn runs.
fn interrupt(app: &Workbench, run: &AgentRun) {
    let state = app.writer().unwrap();
    let db = &state.store.connection;
    let mut stored = persistence::load(db, &run.run_id).unwrap().unwrap();
    stored.status = AgentRunStatus::Interrupted;
    persistence::save(db, &stored).unwrap();
}

/// One agent moves the file the other edited: the new file holds the other's text too, so Undo asks
/// about it like about the old one.
#[test]
fn a_reported_move_of_a_file_the_other_turn_edited_is_uncertain_at_both_names() {
    let (fixture, app) = in_place_setup();
    let (first, second) = two_turns(&app, &fixture);
    edit_meanwhile(&app, &fixture, &first, "README.md", "# First\n");
    let script = json!({"rename": [["README.md", "moved.md"]]});
    let second = finish_turn_with(&app, second, script);
    finish_turn(&app, first, &[]);
    assert_eq!(undo(&app, &second), ["README.md", "moved.md"]);
    assert_eq!(read(&fixture, "moved.md"), "# First\n");
}

/// Choices that leave nothing to change end the Undo quietly; without a choice it stays refused.
#[test]
fn an_undo_whose_choices_leave_nothing_to_change_succeeds() {
    let (fixture, app) = in_place_setup();
    let original = read(&fixture, "README.md");
    let run = edit_turn(&app, &fixture, &[("README.md", "# Agent\n")]);
    let spec = fixture.root.join("spec");
    write(&spec.join("README.md"), "# Mine\n");
    let kept = undo_with(&app, &run, &[], &keep("README.md")).unwrap();
    assert!(matches!(kept, TurnUndo::Unchanged));
    assert_eq!(read(&fixture, "README.md"), "# Mine\n");
    write(&spec.join("README.md"), &original);
    let restored = undo_with(&app, &run, &[], &restore("README.md")).unwrap();
    assert!(matches!(restored, TurnUndo::Unchanged));

    write(&spec.join("README.md"), "# Agent\n");
    assert!(undo(&app, &run).is_empty());
    let again = undo_with(&app, &run, &[], &UndoChoices::default());
    assert!(matches!(again, Err(WorkbenchError::Conflict(_))));
}

/// The app stopped during a turn in which the person saved a file in it: the capture does not hold
/// that save, so Undo of the recovered change asks about it. What the turn reported is certain. A
/// turn that settled after it was listed is not recorded again.
#[test]
fn a_recovered_turn_is_certain_only_of_what_it_reported() {
    let (fixture, app) = in_place_setup();
    let run = start_turn(&app, &fixture, AgentActionIntent::RequestEdit);
    let rules = b"enabled: false\n";
    crate::own_changes::write_own_change(
        &app.core,
        &fixture.specification_id,
        "rules.yaml",
        &files::digest(rules),
        b"enabled: mine\n",
        crate::own_changes::OwnChangeRecord {
            kind: crate::own_changes::OwnChangeKind::OwnChange,
            summary: "Mine".into(),
            undoes: None,
        },
    )
    .unwrap();
    edit_meanwhile(&app, &fixture, &run, "notes.md", "# Agent\n");
    // The held turn's own worker must not record: the app stopped with it.
    crate::execution::recover_lock(&app.core.in_place_turns().held).clear();
    interrupt(&app, &run);
    assert!(interrupted_turn(&app.core, &run.run_id).unwrap().is_some());
    record_unsettled(&app.core);
    assert!(interrupted_turn(&app.core, &run.run_id).unwrap().is_none());
    assert_eq!(paths_of(&app, &run), ["notes.md", "rules.yaml"]);
    assert_eq!(undo(&app, &run), ["rules.yaml"]);
    assert!(asked(undo_with(&app, &run, &[], &keep("rules.yaml"))).is_empty());
    assert_eq!(read(&fixture, "rules.yaml"), "enabled: mine\n");
    assert!(!fixture.root.join("spec/notes.md").exists());
}

/// The app stopped while two turns ran, after a third had recorded its change beside them. Their
/// steps are labelled as Codex (a moved file by its old name), OpenCode (the tool and its path)
/// and ACP (a title) label them, so only the kept reports say whose a file is.
#[test]
fn overlapping_interrupted_turns_are_recovered_by_their_kept_reports() {
    let (fixture, app) = in_place_setup();
    let conversations = [
        fixture.conversation_id.clone(),
        discussion(&app, &fixture),
        discussion(&app, &fixture),
    ];
    let [first, second, ended] =
        conversations.map(|id| start_turn_in(&app, &id, AgentActionIntent::RequestEdit));
    let step = |run: &AgentRun, id: &str, label: &str, edits| {
        let update = StepUpdate {
            kind: RunWorkStepKind::FileEdit,
            subagents: None,
            edits,
            ..StepUpdate::subagent(id, label, None, true)
        };
        let mut steps = work_steps::begin(&app.core, &run.run_id).unwrap();
        steps.record(&app.core, &run.run_id, vec![update]).unwrap();
    };
    let spec = fixture.root.join("spec");
    let paths = |paths: &[&str]| FileEdits::paths(paths.iter().copied());
    step(
        &first,
        "patch:0",
        "rules.yaml",
        paths(&["rules.yaml", "moved.yaml"]),
    );
    std::fs::rename(spec.join("rules.yaml"), spec.join("moved.yaml")).unwrap();
    step(&first, "declined", "README.md", paths(&["README.md"]));
    step(&first, "declined", "README.md", FileEdits::NotWritten);
    step(&second, "call", "edit second.md", paths(&["second.md"]));
    write(&spec.join("second.md"), "second\n");
    step(&second, "acp", "Edit the notes", paths(&["notes.md"]));
    write(&spec.join("notes.md"), "notes\n");
    write(&spec.join("generated.md"), "generated\n");
    let ended = finish_turn(&app, ended, &[("README.md", "# Ended\n")]);
    // What a command wrote went into the change of the turn that ended.
    assert_eq!(paths_of(&app, &ended), ["README.md", "generated.md"]);
    write(&spec.join("later.md"), "later\n");

    // The held turns' own workers must not record: the app stopped with them.
    let turns = app.core.in_place_turns();
    crate::execution::recover_lock(&turns.held).clear();
    interrupt(&app, &first);
    interrupt(&app, &second);
    record_unsettled(&app.core);
    assert_eq!(
        paths_of(&app, &first),
        ["later.md", "moved.yaml", "rules.yaml"]
    );
    assert_eq!(paths_of(&app, &second), ["notes.md", "second.md"]);
    turns.require_free(&fixture.specification_id).unwrap();
    assert_eq!(undo(&app, &first), ["later.md"]);
    // The kept reports do not say that the first turn moved `rules.yaml`, only that it touched it.
    assert_eq!(undo(&app, &second), ["notes.md", "second.md"]);
    assert_eq!(read(&fixture, "README.md"), "# Ended\n");
}

/// Turns that end at once and PeerSpec's own writes beside them take the same locks.
#[test]
fn simultaneous_recordings_and_own_writes_do_not_deadlock() {
    let (fixture, app) = in_place_setup();
    let mut runs = vec![edit_turn(&app, &fixture, &[])];
    for _ in 0..3 {
        let other = discussion(&app, &fixture);
        let run = start_turn_in(&app, &other, AgentActionIntent::RequestEdit);
        runs.push(finish_turn(&app, run, &[]));
    }
    let app = Arc::new(app);
    let (done, finished) = std::sync::mpsc::channel();
    let turns: Vec<_> = runs
        .iter()
        .enumerate()
        .map(|(index, run)| {
            let (hold, baseline) = rejoin(&app, &fixture, run, Outside::Nothing);
            // The recording releases the turn; the hold cannot follow it to its thread.
            std::mem::forget(hold);
            let path = format!("turn-{index}.md");
            edit_meanwhile(&app, &fixture, run, &path, "text\n");
            (run.run_id.clone(), baseline)
        })
        .collect();
    for (run_id, baseline) in turns {
        let (app, done) = (app.clone(), done.clone());
        std::thread::spawn(move || {
            record(&app.core, &run_id, &baseline).unwrap();
            done.send(()).unwrap();
        });
    }
    let (writer, specification) = (app.clone(), fixture.specification_id.clone());
    std::thread::spawn(move || {
        let mut text = b"enabled: false\n".to_vec();
        for index in 0..5 {
            let next = format!("count: {index}\n").into_bytes();
            crate::own_changes::write_own_change(
                &writer.core,
                &specification,
                "rules.yaml",
                &files::digest(&text),
                &next,
                crate::own_changes::OwnChangeRecord {
                    kind: crate::own_changes::OwnChangeKind::OwnChange,
                    summary: "Mine".into(),
                    undoes: None,
                },
            )
            .unwrap();
            text = next;
        }
        done.send(()).unwrap();
    });
    for _ in 0..runs.len() + 1 {
        finished
            .recv_timeout(Duration::from_secs(60))
            .expect("a recording or a write is stuck");
    }
    for (index, run) in runs.iter().enumerate() {
        assert_eq!(paths_of(&app, run), [format!("turn-{index}.md")]);
        assert!(undo(&app, run).is_empty());
    }
}

/// Edits in order: the queue, not this module, keeps the second edit waiting until the first
/// turn's change is recorded.
#[test]
fn ordered_sessions_still_edit_one_after_another() {
    use crate::agent::scheduling::EditingMode;
    let (fixture, app) = in_place_setup();
    let other = discussion(&app, &fixture);
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    app.select_editing_mode(
        &fixture.specification_id,
        EditingMode::SequentialSessions,
        activity.revision,
    )
    .unwrap();
    let enqueue = |conversation: &str| {
        let message = app.latest_human_message(conversation).unwrap().unwrap();
        app.enqueue_editing_action(
            conversation,
            &uuid::Uuid::new_v4().to_string(),
            app.read_conversation(conversation).unwrap().message_version,
            &message.id,
            None,
            None,
        )
        .unwrap()
    };
    let waits = |run: &AgentRun| run.status == AgentRunStatus::WaitingForAnswers;
    let first = enqueue(&fixture.conversation_id);
    let second = enqueue(&other);
    let first = await_run(&app, &first.run_id, waits);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        app.agent_run(&second.run_id).unwrap().status,
        AgentRunStatus::Queued
    );
    let script = json!({
        "write": [{"path": "README.md", "text": "# First\n"}],
        "unreported": [{"path": "generated.md", "text": "generated\n"}],
    });
    let first = finish_turn_with(&app, first, script);
    let second = await_run(&app, &second.run_id, waits);
    let second = finish_turn(&app, second, &[("README.md", "# Second\n")]);
    assert_eq!(paths_of(&app, &first), ["README.md", "generated.md"]);
    assert_eq!(paths_of(&app, &second), ["README.md"]);
    assert_eq!((first.error, second.error), (None, None));
}

/// Reported paths are whole and comparable: past the retained steps and the label's bound, in any
/// spelling of the folder, for a folder's files, and not once the edit is known to have failed.
#[test]
fn reported_edits_are_exact() {
    let (fixture, app) = in_place_setup();
    let run = start_turn(&app, &fixture, AgentActionIntent::RequestEdit);
    let long = format!("{}/{}.md", "folder".repeat(20), "name".repeat(50));
    let edit = |id: String, edits| StepUpdate {
        kind: RunWorkStepKind::FileEdit,
        subagents: None,
        edits,
        ..StepUpdate::subagent(&id, "edit", None, true)
    };
    let mut steps = work_steps::begin(&app.core, &run.run_id).unwrap();
    let mut updates: Vec<_> = (0..work_steps::STEP_LIMIT + 10)
        .map(|index| edit(index.to_string(), FileEdits::None))
        .collect();
    updates.push(edit("long".into(), FileEdits::paths([long.as_str()])));
    let inside = fixture.root.join("spec/./moved/../moved");
    let folder = edit(
        "folder".into(),
        FileEdits::paths([inside.to_str().unwrap()]),
    );
    updates.push(folder.of("an unannounced subagent"));
    updates.push(edit("failed".into(), FileEdits::paths(["README.md"])));
    updates.push(edit("failed".into(), FileEdits::ended(true)));
    steps.record(&app.core, &run.run_id, updates).unwrap();

    let (_, baseline) = app
        .core
        .in_place_turns()
        .tracked(&fixture.specification_id)
        .remove(0);
    let reported = baseline.reported();
    let root = canonical(&fixture.root.join("spec"));
    let reports = |path: &str| names(&reported, &path_key(&root, Path::new(path)));
    assert!(reports(&long));
    assert!(reports("Moved/File.md"));
    assert!(!reports("moved.md"));
    assert!(!reports("README.md"));
    finish_turn(&app, run, &[]);
}

/// Another agent writes while the snapshot is read: the file is read again, not left out.
#[test]
fn a_file_that_changes_while_it_is_read_stays_in_the_snapshot() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let folder = fixture.root.join("work");
    let file = folder.join("busy.md");
    write(&file, vec![b'x'; 16 * 1024 * 1024]);
    let root = root_of(&folder);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            use std::io::Write;
            let mut open = std::fs::OpenOptions::new()
                .append(true)
                .open(&file)
                .unwrap();
            for _ in 0..20 {
                open.write_all(b"y").unwrap();
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        let snapshot = take_snapshot(&root, app.core.objects(), &Cancellation::new()).unwrap();
        assert_eq!(snapshot.start.skipped, []);
        assert_eq!(snapshot.files.len(), 1);
    });
}
