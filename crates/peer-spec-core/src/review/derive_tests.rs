//! Derived proposals (SPEC-016 T3, DD-03): a completed Request edit turn publishes what its
//! workspace holds, the core decides the predecessor (D17), and the workspace's settled state
//! follows what was published. Turns are committed with synthetic final output; the workspace is
//! prepared as a turn start does (T8 wires that into run preparation).
use super::test_support::ProposalFixture;
use super::*;
use crate::agent::workspace::{self, SettledState, WorkspaceRecord};
use crate::agent::{AgentRunStatus, WorkspaceNote};
use std::path::PathBuf;

const ORIGINAL_README: &str = "# Original\r\nCafé 🚀\r\n";
const ORIGINAL_RULES: &str = "enabled: false\n";

/// A new turn of `intent` in the fixture's discussion and agent context `context_id`, running.
fn turn(fixture: &ProposalFixture, app: &Workbench, context_id: &str, intent: &str) -> AgentRun {
    fixture.turn(app, context_id, intent)
}

/// The fixture's own Request edit run, running in a fresh context.
fn first_turn(fixture: &ProposalFixture, app: &Workbench) -> AgentRun {
    let context_id = app.agent_run(&fixture.run_id).unwrap().context_id;
    turn(fixture, app, &context_id, "RequestEdit")
}

/// Prepares `run`'s workspace as its turn start does.
fn hold(app: &Workbench, run: &AgentRun) -> PathBuf {
    workspace::prepare_held_for_test(&app.core, run)
}

fn write(workspace: &std::path::Path, path: &str, text: &str) {
    let path = workspace.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn complete(app: &Workbench, run: &AgentRun, text: &str) {
    crate::agent::output::FinalOutput::parse(text, false)
        .unwrap()
        .commit(&app.core, run)
        .unwrap();
}

fn propose(app: &Workbench, run: &AgentRun) -> Option<ProposalSummary> {
    complete(
        app,
        run,
        "Revised the documents. The changes are in review.",
    );
    app.agent_run_proposal(&run.run_id).unwrap()
}

fn record(fixture: &ProposalFixture, context_id: &str) -> WorkspaceRecord {
    workspace::load(&fixture.database(), context_id)
        .unwrap()
        .unwrap()
}

fn reject(app: &Workbench, proposal: &ProposalSummary) {
    app.reject_proposal(
        &proposal.proposal_id,
        &proposal.group_digest,
        &proposal.base_revision,
    )
    .unwrap();
}

/// REQ-172: a design (`.html`) is text like the rest: a changed and a new one are published from the
/// workspace's bytes, and one holding null bytes is excluded as not text.
#[test]
fn designs_are_published_from_workspace_bytes() {
    let fixture = ProposalFixture::new();
    std::fs::write(fixture.root.join("spec/page.html"), "<p>Original</p>\n").unwrap();
    let app = fixture.app();
    let run = first_turn(&fixture, &app);
    let workspace = hold(&app, &run);
    write(&workspace, "page.html", "<p>Revised</p>\n");
    write(&workspace, "screens/new.htm", "<p>New</p>\n");
    std::fs::write(workspace.join("binary.html"), b"<p>\0</p>").unwrap();

    let summary = propose(&app, &run).unwrap();
    let detail = app.read_proposal(&summary.proposal_id).unwrap();
    let files: Vec<_> = detail
        .files
        .iter()
        .map(|file| (file.relative_path.as_str(), file.kind))
        .collect();
    assert_eq!(
        files,
        [
            ("page.html", EntryKind::Modified),
            ("screens/new.htm", EntryKind::Added),
        ]
    );
    assert_eq!(
        detail.files[0].before_source.as_deref(),
        Some("<p>Original</p>\n")
    );
    assert_eq!(
        detail.files[0].after_source.as_deref(),
        Some("<p>Revised</p>\n")
    );
    assert_eq!(
        app.agent_run(&run.run_id).unwrap().excluded_files,
        [crate::agent::ExcludedFile {
            relative_path: "binary.html".into(),
            reason: crate::agent::ExcludedReason::NotText,
        }]
    );
}

/// SCN-307: the agent's own edits become one proposal with a `Modified`, an `Added` and a rename
/// (a `Deleted` and an `Added` with the same bytes), read from the workspace's bytes; files that
/// are not text are excluded and listed on the run; the live specification is unchanged.
#[test]
fn each_kind_is_published_from_workspace_bytes() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = first_turn(&fixture, &app);
    let workspace = hold(&app, &run);
    write(&workspace, "README.md", "# Revised\r\nCafé 🚀\r\n");
    write(&workspace, "adrs/004-x.md", "# ADR 4\n");
    std::fs::rename(workspace.join("rules.yaml"), workspace.join("config.yaml")).unwrap();
    std::fs::write(workspace.join("diagram.png"), [0x89, b'P', b'N', b'G']).unwrap();

    let summary = propose(&app, &run).unwrap();
    assert_eq!(summary.predecessor_id, None);
    assert_eq!(
        summary.rationale,
        "Revised the documents. The changes are in review."
    );
    let detail = app.read_proposal(&summary.proposal_id).unwrap();
    let files: Vec<_> = detail
        .files
        .iter()
        .map(|file| (file.relative_path.as_str(), file.kind))
        .collect();
    assert_eq!(
        files,
        [
            ("README.md", EntryKind::Modified),
            ("adrs/004-x.md", EntryKind::Added),
            ("config.yaml", EntryKind::Added),
            ("rules.yaml", EntryKind::Deleted),
        ]
    );
    let added = &detail.files[1];
    assert_eq!(added.before_source, None);
    assert_eq!(added.before_revision, None);
    assert_eq!(added.after_source.as_deref(), Some("# ADR 4\n"));
    assert!(added.after_html.as_deref().unwrap().contains("ADR 4"));
    assert_eq!(added.renamed_from, None);
    assert_eq!(detail.files[2].renamed_from.as_deref(), Some("rules.yaml"));
    let deleted = &detail.files[3];
    assert_eq!(deleted.before_source.as_deref(), Some(ORIGINAL_RULES));
    assert_eq!(deleted.after_source, None);
    assert_eq!(deleted.after_revision, None);
    // A rename is one block, shown on both halves.
    assert_eq!(deleted.blocks.len(), 1);
    assert_eq!(deleted.blocks[0].id, detail.files[2].blocks[0].id);
    assert_eq!(
        detail.files[0].after_source.as_deref(),
        Some("# Revised\r\nCafé 🚀\r\n")
    );

    let completed = app.agent_run(&run.run_id).unwrap();
    assert_eq!(completed.status, AgentRunStatus::Completed);
    assert_eq!(
        completed.excluded_files,
        [crate::agent::ExcludedFile {
            relative_path: "diagram.png".into(),
            reason: crate::agent::ExcludedReason::NotText,
        }]
    );
    let record = record(&fixture, &run.context_id);
    assert_eq!(record.settled, SettledState::Collected);
    assert_eq!(record.proposal_id.as_ref(), Some(&summary.proposal_id));
    assert_eq!(record.running_run_id, None);
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
        ORIGINAL_README
    );
    assert!(fixture.root.join("spec/rules.yaml").exists());
    assert!(!fixture.root.join("spec/adrs").exists());

    // Every kind is accepted as reviewed (SPEC-016 T4).
    let preview = app.preview_proposal(&summary.proposal_id).unwrap();
    assert_eq!(preview.acceptance_diagnostic, None);
    app.accept_reviewed_proposal(
        &summary.proposal_id,
        &summary.group_digest,
        &summary.base_revision,
        preview.acceptance_digest.as_deref().unwrap(),
    )
    .unwrap();
    let spec = fixture.root.join("spec");
    assert_eq!(
        std::fs::read_to_string(spec.join("README.md")).unwrap(),
        "# Revised\r\nCafé 🚀\r\n"
    );
    assert_eq!(
        std::fs::read_to_string(spec.join("adrs/004-x.md")).unwrap(),
        "# ADR 4\n"
    );
    assert_eq!(
        std::fs::read_to_string(spec.join("config.yaml")).unwrap(),
        ORIGINAL_RULES
    );
    assert!(!spec.join("rules.yaml").exists());
}

/// D17: a turn whose workspace carried the pending proposal revises it; a turn whose workspace
/// could not carry it (a changed target) publishes beside it, and both stay reviewable.
#[test]
fn predecessor_is_set_only_when_carried() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let first = first_turn(&fixture, &app);
    let workspace = hold(&app, &first);
    write(&workspace, "README.md", "# Revised\r\nCafé 🚀\r\n");
    let first_proposal = propose(&app, &first).unwrap();

    let second = turn(&fixture, &app, &first.context_id, "RequestEdit");
    let workspace = hold(&app, &second);
    assert_eq!(
        std::fs::read_to_string(workspace.join("README.md")).unwrap(),
        "# Revised\r\nCafé 🚀\r\n"
    );
    write(&workspace, "rules.yaml", "enabled: true\n");
    let second_proposal = propose(&app, &second).unwrap();
    assert_eq!(
        second_proposal.predecessor_id.as_deref(),
        Some(first_proposal.proposal_id.as_str())
    );
    assert_eq!(second_proposal.affected_paths, ["README.md", "rules.yaml"]);

    // The live README changes, so the pending entries cannot be carried into the next turn.
    std::fs::write(fixture.root.join("spec/README.md"), "# Human\r\n").unwrap();
    let third = turn(&fixture, &app, &first.context_id, "RequestEdit");
    let workspace = hold(&app, &third);
    assert!(!record(&fixture, &third.context_id).carried);
    write(&workspace, "notes.md", "# Notes\n");
    let third_proposal = propose(&app, &third).unwrap();
    assert_eq!(third_proposal.predecessor_id, None);
    let outstanding = app
        .outstanding_proposals(&fixture.specification_id)
        .unwrap()
        .proposals
        .into_iter()
        .map(|proposal| proposal.proposal_id)
        .collect::<Vec<_>>();
    assert!(outstanding.contains(&second_proposal.proposal_id));
    assert!(outstanding.contains(&third_proposal.proposal_id));
    assert!(!outstanding.contains(&first_proposal.proposal_id));
}

/// REQ-102.6: a carried proposal rejected while the turn ran is not named as predecessor, and the
/// new proposal says it may still contain the rejected edits.
#[test]
fn a_predecessor_rejected_during_the_turn_is_not_named_and_leaves_a_note() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let first = first_turn(&fixture, &app);
    write(&hold(&app, &first), "README.md", "# Revised\r\nCafé 🚀\r\n");
    let rejected = propose(&app, &first).unwrap();

    let second = turn(&fixture, &app, &first.context_id, "RequestEdit");
    let workspace = hold(&app, &second);
    reject(&app, &rejected);
    write(&workspace, "rules.yaml", "enabled: true\n");
    let published = propose(&app, &second).unwrap();
    assert_eq!(published.predecessor_id, None);
    assert_eq!(published.affected_paths, ["README.md", "rules.yaml"]);
    assert_eq!(
        app.agent_run(&second.run_id).unwrap().workspace_notes,
        [WorkspaceNote::MayContainRejected {
            proposal_id: rejected.proposal_id.clone(),
        }]
    );
    assert_eq!(
        app.proposal_presentation(&published.proposal_id)
            .unwrap()
            .may_contain_rejected,
        Some(rejected.proposal_id)
    );
    let record = record(&fixture, &first.context_id);
    assert_eq!(record.settled, SettledState::Collected);
    assert_eq!(record.proposal_id, Some(published.proposal_id));
}

/// REQ-102.6: when the turn publishes nothing after its carried proposal was rejected, the
/// workspace needs synchronization before the next turn.
#[test]
fn nothing_published_after_a_rejected_predecessor_leaves_needs_sync() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let first = first_turn(&fixture, &app);
    write(&hold(&app, &first), "README.md", "# Revised\r\nCafé 🚀\r\n");
    let rejected = propose(&app, &first).unwrap();

    let second = turn(&fixture, &app, &first.context_id, "RequestEdit");
    let workspace = hold(&app, &second);
    reject(&app, &rejected);
    // The agent undoes the carried change: nothing differs from the base any more.
    write(&workspace, "README.md", ORIGINAL_README);
    assert!(propose(&app, &second).is_none());
    let record = record(&fixture, &first.context_id);
    assert_eq!(record.settled, SettledState::NeedsSync);
    assert_eq!(record.running_run_id, None);
}

/// REQ-102.4: a turn whose derived entries equal the pending proposal's publishes no duplicate.
#[test]
fn unchanged_entries_publish_no_duplicate() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let first = first_turn(&fixture, &app);
    write(&hold(&app, &first), "README.md", "# Revised\r\nCafé 🚀\r\n");
    let pending = propose(&app, &first).unwrap();

    let second = turn(&fixture, &app, &first.context_id, "RequestEdit");
    hold(&app, &second);
    assert!(propose(&app, &second).is_none());
    assert_eq!(
        app.list_proposals(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        1
    );
    let record = record(&fixture, &first.context_id);
    assert_eq!(record.settled, SettledState::Collected);
    assert_eq!(record.proposal_id, Some(pending.proposal_id));
}

/// REQ-101.4: a turn that changed nothing publishes no proposal, even with a rationale.
#[test]
fn no_entries_publish_no_proposal() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = first_turn(&fixture, &app);
    hold(&app, &run);
    assert!(propose(&app, &run).is_none());
    assert_eq!(
        app.agent_run(&run.run_id).unwrap().status,
        AgentRunStatus::Completed
    );
    assert!(
        app.list_proposals(&fixture.conversation_id, 0)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        record(&fixture, &run.context_id).settled,
        SettledState::Synced
    );
}

/// SCN-326, D16: an Ask turn that edited its workspace publishes nothing and leaves the settled
/// state; the next turn's synchronization discards the edit and says so.
#[test]
fn an_ask_turn_that_edited_publishes_nothing() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let context_id = app.agent_run(&fixture.run_id).unwrap().context_id;
    let ask = turn(&fixture, &app, &context_id, "Answer");
    write(&hold(&app, &ask), "README.md", "# Edited by Ask\r\n");
    complete(&app, &ask, "An answer only.");
    assert!(app.agent_run_proposal(&ask.run_id).unwrap().is_none());
    assert!(
        app.agent_run(&ask.run_id)
            .unwrap()
            .excluded_files
            .is_empty()
    );
    let after_ask = record(&fixture, &context_id);
    assert_eq!(after_ask.settled, SettledState::Synced);
    assert_eq!(after_ask.running_run_id, None);

    let next = turn(&fixture, &app, &context_id, "RequestEdit");
    let workspace = hold(&app, &next);
    assert_eq!(
        std::fs::read_to_string(workspace.join("README.md")).unwrap(),
        ORIGINAL_README
    );
    assert!(propose(&app, &next).is_none());
}
