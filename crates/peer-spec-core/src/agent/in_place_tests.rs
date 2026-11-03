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
fn the_comparison_records_text_changes_and_names_what_it_cannot() {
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
        vec![
            SkippedPath {
                relative_path: "big.md".into(),
                reason: SnapshotSkip::TooLarge,
            },
            SkippedPath {
                relative_path: "deps".into(),
                reason: SnapshotSkip::CrowdedFolder,
            },
        ]
    );
    let paths: Vec<_> = snapshot
        .files
        .iter()
        .map(|file| file.relative_path.as_str())
        .collect();
    assert_eq!(paths, ["a.md", "b.md", "image.png"]);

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
        vec![ExcludedFile {
            relative_path: "image.png".into(),
            reason: ExcludedReason::NotText,
        }]
    );
    let inventory: Vec<_> = diff
        .inventory
        .iter()
        .map(|file| file.relative_path.as_str())
        .collect();
    assert_eq!(inventory, ["a.md", "b.md"]);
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
    app.save_access_seed(crate::agent::Access::EditAutomatically)
        .unwrap();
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
    let run = start_edit_turn(app, fixture);
    finish_edit_turn(app, run, writes)
}

/// Starts a Request edit turn of the person's latest message and waits until its fake agent asks
/// what to write: the turn holds its specification and its snapshot is taken.
fn start_edit_turn(app: &Workbench, fixture: &ProposalFixture) -> AgentRun {
    let conversation = &fixture.conversation_id;
    let trigger = app.latest_human_message(conversation).unwrap().unwrap();
    let run = app
        .begin_agent_action(
            conversation,
            &uuid::Uuid::new_v4().to_string(),
            app.read_conversation(conversation).unwrap().message_version,
            &trigger.id,
            AgentActionIntent::RequestEdit,
            None,
        )
        .unwrap();
    await_run(app, &run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    })
}

/// Answers the turn `run` started by [`start_edit_turn`] with `writes` and waits for its end.
fn finish_edit_turn(app: &Workbench, run: AgentRun, writes: &[(&str, &str)]) -> AgentRun {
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
fn an_in_place_turn_writes_the_folder_and_undo_restores_it_file_by_file() {
    let (fixture, app) = in_place_setup();
    let readme = read(&fixture, "README.md");
    let run = edit_turn(
        &app,
        &fixture,
        &[("README.md", "# Agent\n"), ("rules.yaml", "enabled: true\n")],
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
        &[("README.md", "# Agent\n"), ("rules.yaml", "enabled: true\n")],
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
    let big = vec![b'x'; files::TEXT_LIMIT as usize + 1];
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
    assert_eq!(std::fs::read(fixture.root.join("spec/README.md")).unwrap(), big);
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
    let run = start_edit_turn(&app, &fixture);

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

    let before_end = app.core.changes().notices_after(0).last().map_or(0, |notice| notice.sequence);
    let run = finish_edit_turn(&app, run, &[("notes.md", "# Agent notes\n")]);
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
    assert_eq!(read(&fixture, "README.md"), readme, "the host's folder is not written");
    let change = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
    assert!(!change.applied_in_place);
    assert_eq!(change.status, ProposalStatus::Pending);
    let input = crate::collaboration::replica::tests::queued_input(&fixture, session);
    assert_eq!(input["proposal"], change.proposal_id.as_str());
    assert_eq!(input["edits"][0]["after_source"], "# Agent\n");
}
