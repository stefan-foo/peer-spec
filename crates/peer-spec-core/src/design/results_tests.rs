//! Results in place (SPEC-024 T5.6, REQ-229): results listed per screen, other files and files changed since, own changes refused while a result is on screen,
//! Try again, the requests' states, and variation results with Keep this (SPEC-024 T5.7,
//! REQ-230). Runs use the test-only fake provider, whose answer is a JSON edit script of the
//! agent's copy.
use super::*;
use crate::ProjectTrust;
use crate::agent::{
    AgentActionIntent, AgentAnswer, AgentRun, AgentRunStatus, ModelRef, ProviderKind,
};
use crate::conversations::{
    ComposerPreferences, ComposerRecipient, DiscussionFilter, DiscussionSort, DiscussionVisibility,
};
use crate::design::edit::{DesignEdit, DesignEditElement};
use crate::design::requests::{
    DesignDraftInput, DesignPlaceBox, DesignPlaceDetails, DesignPlaceInput, DesignSubmitRequest,
    DesignViewport,
};
use crate::design::variations::CHOOSE_ONE_ALTERNATIVE;
use crate::design::views::{DesignViewRequest, DesignViewSource};
use crate::preferences::InlineChatDefaults;
use crate::{KeptVariation, OwnChangeRefusal, ResultVariation, WorkbenchError};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const WINDOW: &str = "main";
const ORIGIN: &str = "http://peerspec-design.localhost";
const DESIGN: &str = "designs/checkout.html";
const OTHER: &str = "designs/receipt.html";
const SOURCE: &str = "<!doctype html>
<html>
<head><title>Checkout</title></head>
<body>
<main class=\"page\">
<button class=\"pay\">Pay now</button>
</main>
</body>
</html>
";

/// A trusted project with the specification `specs/checkout` and two designs, whose default
/// model is the fake provider's.
struct Fixture {
    root: PathBuf,
    app: Workbench,
    specification_id: String,
}

impl Fixture {
    fn new() -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-results-{}", uuid::Uuid::new_v4()));
        let project = root.join("project");
        for (path, contents) in [
            ("specs/checkout/README.md", "# Checkout\n"),
            ("specs/checkout/designs/checkout.html", SOURCE),
            ("specs/checkout/designs/receipt.html", SOURCE),
        ] {
            let path = project.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let added = app
            .add_project(project.to_str().unwrap(), "Shop", ProjectTrust::Trusted)
            .unwrap();
        let specification_id = added
            .catalog
            .projects
            .iter()
            .find(|candidate| candidate.id == added.project_id)
            .unwrap()
            .specifications
            .iter()
            .find(|specification| specification.relative_path.ends_with("checkout"))
            .unwrap()
            .id
            .clone();
        app.save_provider_program(
            ProviderKind::Codex,
            crate::agent::ProviderProgram {
                enabled: true,
                executable_path: Some(crate::test_support::absolute(
                    "/missing/peer-spec-fake-provider-codex",
                )),
            },
        )
        .unwrap();
        app.configure_agent(InlineChatDefaults {
            model: ModelRef {
                provider: ProviderKind::Fake,
                model_id: "fake-model".into(),
            },
            reasoning_effort: "standard".into(),
        })
        .unwrap();
        Self {
            root,
            app,
            specification_id,
        }
    }

    /// Sends a design request with one place on the design's button; no agent runs yet.
    /// Returns the discussion and the request message.
    fn send_request(&self) -> (String, String) {
        self.send_request_as(DesignAction::Describe)
    }

    /// [`Self::send_request`] as `action`.
    fn send_request_as(&self, action: DesignAction) -> (String, String) {
        self.send_request_with(action, None)
    }

    /// [`Self::send_request_as`] with the composer's auto-accept choice.
    fn send_request_with(
        &self,
        action: DesignAction,
        access: Option<crate::agent::Access>,
    ) -> (String, String) {
        let place = DesignPlaceInput {
            target: DesignPlaceTarget::Element {
                offset: SOURCE.find("<button").unwrap() as u64,
                stand_in: None,
            },
            specification_id: self.specification_id.clone(),
            screen_path: DESIGN.into(),
            screen_node: None,
            source_revision: files::digest(SOURCE.as_bytes()),
            words: "Make it blue".into(),
            details: DesignPlaceDetails {
                bounds: Some(DesignPlaceBox {
                    x: 22.0,
                    y: 410.0,
                    width: 108.0,
                    height: 64.0,
                }),
                viewport: viewport(),
                styles: BTreeMap::new(),
                role: "button".into(),
                name: "Pay now".into(),
                component: None,
            },
        };
        let expected = self
            .app
            .open_design_draft(&self.specification_id, DESIGN)
            .unwrap()
            .map(|draft| draft.revision);
        let draft = self
            .app
            .save_design_draft(
                &self.specification_id,
                DESIGN,
                expected,
                DesignDraftInput {
                    body: String::new(),
                    preferences: ComposerPreferences {
                        mode: access.map(|access| access.mode()),
                        ..ComposerPreferences::default()
                    },
                    visibility: DiscussionVisibility::Everyone,
                    viewport: viewport(),
                    places: vec![place],
                },
            )
            .unwrap();
        let receipt = self
            .app
            .submit_design_request(
                WINDOW,
                DesignSubmitRequest {
                    draft_id: draft.id.clone(),
                    draft_revision: draft.revision,
                    discussion_draft: None,
                    current_place: None,
                    action,
                    action_detail: None,
                    view_ids: Vec::new(),
                    submission_id: id(),
                    content_digest: format!("design-{}-{}", draft.id, draft.revision),
                    to: ComposerRecipient::Chat,
                    answer_only: false,
                    choice: None,
                    refinement_id: None,
                },
                Vec::new(),
            )
            .unwrap();
        (receipt.conversation_id, receipt.message_id)
    }

    /// An ordinary pending result retained from a private-copy design turn. A current no-op
    /// request provides the actual recorded origin; publish its before/after evidence through
    /// the same review path used for stored proposals. The saved files remain unchanged.
    fn retained_result(&self, changed: &[(&str, &str)]) -> (String, String, AgentRun) {
        use crate::review::test_support::{ProposedEdit, publish_edits};
        let result = self.requested_turn_as(DesignAction::Describe, json!({"write": []}));
        let specification = self.root.join("project/specs/checkout");
        let edits = changed
            .iter()
            .map(|&(path, text)| ProposedEdit {
                relative_path: path.into(),
                expected_revision: files::digest(&std::fs::read(specification.join(path)).unwrap()),
                after_source: text.into(),
            })
            .collect();
        publish_edits(
            &self.app,
            &result.2.run_id,
            &id(),
            None,
            "Updated the design.",
            edits,
        )
        .unwrap();
        result
    }

    /// A real design request and provider turn under today's access rules.
    fn requested_turn_as(&self, action: DesignAction, script: Value) -> (String, String, AgentRun) {
        self.requested_turn_with(action, None, script)
    }

    /// [`Self::requested_turn_as`] with the composer's auto-accept choice.
    fn requested_turn_with(
        &self,
        action: DesignAction,
        access: Option<crate::agent::Access>,
        script: Value,
    ) -> (String, String, AgentRun) {
        let (conversation_id, message_id) = self.send_request_with(action, access);
        let run = self
            .app
            .begin_agent_action(
                &conversation_id,
                &id(),
                self.app
                    .read_conversation(&conversation_id)
                    .unwrap()
                    .message_version,
                &message_id,
                AgentActionIntent::RequestEdit,
                None,
            )
            .unwrap();
        let run = await_question(&self.app, &run.run_id);
        (conversation_id, message_id, answer(&self.app, run, script))
    }

    fn results(&self, path: &str) -> DesignResults {
        self.app
            .design_results(&self.specification_id, path, &Cancellation::new())
            .unwrap()
    }

    fn state(&self, conversation_id: &str) -> Option<DesignRequestState> {
        self.app
            .discussion_summaries(
                &self.specification_id,
                None,
                DiscussionFilter::All,
                DiscussionSort::LatestActivity,
                None,
            )
            .unwrap()
            .items
            .into_iter()
            .find(|item| item.id == conversation_id)
            .unwrap()
            .design_request
            .unwrap()
            .state
    }

    fn show_after(&self, proposal_id: &str) -> String {
        self.show_variant(proposal_id, None).unwrap().view_id
    }

    /// Registers the after view of `proposal_id` showing `variant`.
    fn show_variant(
        &self,
        proposal_id: &str,
        variant: Option<u8>,
    ) -> Result<crate::DesignView, WorkbenchError> {
        self.app.register_design_view(
            WINDOW,
            ORIGIN,
            DesignViewRequest {
                specification_id: self.specification_id.clone(),
                relative_path: DESIGN.into(),
                source: DesignViewSource::ProposalAfter {
                    proposal_id: proposal_id.into(),
                    variant,
                },
                replaces: None,
            },
            &Cancellation::new(),
        )
    }

    /// The served copy of the registered view `view`.
    fn served(&self, view: &crate::DesignView) -> String {
        match self
            .app
            .design_resource(
                WINDOW,
                view.url.strip_prefix(ORIGIN).unwrap(),
                None,
                &Cancellation::new(),
            )
            .unwrap()
            .body
        {
            crate::DesignBody::Document(text) => text,
            body => panic!("the design is served as a document, not {body:?}"),
        }
    }

    /// A direct edit of the button's text on the saved design.
    fn edit_text(&self) -> Result<crate::OwnChangeReceipt, WorkbenchError> {
        let saved = std::fs::read(self.design_file()).unwrap();
        let text = String::from_utf8(saved.clone()).unwrap();
        self.app.apply_design_edit(
            &self.specification_id,
            DESIGN,
            &files::digest(&saved),
            &DesignEdit::Text {
                element: DesignEditElement {
                    offset: text.find("<button").unwrap() as u64,
                    stand_in: None,
                },
                text: "Pay".into(),
            },
        )
    }

    fn design_file(&self) -> PathBuf {
        self.root.join("project/specs/checkout").join(DESIGN)
    }

    fn message_count(&self, conversation_id: &str) -> usize {
        self.app.list_messages(conversation_id, 0).unwrap().len()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.app.close();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn viewport() -> DesignViewport {
    DesignViewport {
        width: 393,
        height: 852,
        name: Some("iPhone 16".into()),
    }
}

fn blue() -> String {
    SOURCE.replace("class=\"pay\"", "class=\"pay\" style=\"background:blue\"")
}

/// The fake's edit script that makes the design's button blue, with more files when given.
fn edit(more: &[(&str, &str)]) -> Value {
    let mut writes = vec![json!({"path": DESIGN, "text": blue()})];
    writes.extend(
        more.iter()
            .map(|(path, text)| json!({"path": path, "text": text})),
    );
    json!({ "write": writes })
}

fn await_run(app: &Workbench, run_id: &str, ready: impl Fn(&AgentRun) -> bool) -> AgentRun {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let run = app.agent_run(run_id).unwrap();
        if ready(&run) {
            return run;
        }
        assert!(Instant::now() < deadline, "run state not reached: {run:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn await_question(app: &Workbench, run_id: &str) -> AgentRun {
    await_run(app, run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    })
}

/// Answers the fake's question of the waiting `run` with `reply` and waits for its end and for
/// every worker to finish.
fn answer(app: &Workbench, run: AgentRun, reply: Value) -> AgentRun {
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
                question_id: request.questions[0].id.clone(),
                answers: vec![reply.to_string()],
            }],
        )
        .unwrap();
    app.answer_agent_questions(&run.run_id, &request.request_id, draft.revision)
        .unwrap();
    let ended = await_run(app, &run.run_id, |run| !run.status.is_active());
    assert_eq!(ended.status, AgentRunStatus::Completed, "{:?}", ended.error);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(20))
            .unwrap()
    );
    ended
}

#[test]
fn cooking_places_use_current_source_even_when_it_has_no_retained_object() {
    let fixture = Fixture::new();
    let (conversation_id, message_id) = fixture.send_request();
    let run = fixture
        .app
        .begin_agent_action(
            &conversation_id,
            &id(),
            fixture
                .app
                .read_conversation(&conversation_id)
                .unwrap()
                .message_version,
            &message_id,
            AgentActionIntent::RequestEdit,
            None,
        )
        .unwrap();
    let run = await_question(&fixture.app, &run.run_id);
    let saved = SOURCE.replace("<main", "<!-- changed outside Peer Spec -->\n<main");
    std::fs::write(
        fixture.root.join("project/specs/checkout").join(DESIGN),
        &saved,
    )
    .unwrap();
    let digest = files::digest(saved.as_bytes());
    assert!(
        !crate::storage::object_path(fixture.app.core.directory(), &digest)
            .unwrap()
            .exists()
    );

    let shown = fixture.results(DESIGN);
    assert_eq!(shown.cooking.len(), 1);
    assert_eq!(shown.cooking[0].conversation_id, conversation_id);
    assert_eq!(
        shown.cooking[0].place,
        ResultPlace::Element {
            offset: saved.find("<button").unwrap() as u32,
        }
    );
    assert!(
        !crate::storage::object_path(fixture.app.core.directory(), &digest)
            .unwrap()
            .exists()
    );
    answer(&fixture.app, run, edit(&[]));
}

#[test]
fn a_pending_result_is_listed_on_the_screen_it_changes_with_its_other_files() {
    let fixture = Fixture::new();
    let (conversation_id, message_id, _) =
        fixture.retained_result(&[(DESIGN, &blue()), ("README.md", "# Checkout\nRevised\n")]);

    let shown = fixture.results(DESIGN);
    assert_eq!(shown.results.len(), 1);
    let result = &shown.results[0];
    assert_eq!(result.request_message_id, message_id);
    assert_eq!(result.summary.conversation_id, conversation_id);
    assert_eq!(result.other_files, vec!["README.md".to_owned()]);
    assert!(!result.changed_since);
    assert_eq!(result.variation, ResultVariation::Ordinary);
    // Place 1 is the button in the agent's version, which is also the changed element.
    let button = blue().find("<button").unwrap() as u32;
    assert_eq!(result.place, ResultPlace::Element { offset: button });
    assert_eq!(result.changed_elements, vec![button]);
    assert!(shown.applied.is_none());
    assert!(shown.cooking.is_empty());
    assert_eq!(
        fixture.state(&conversation_id),
        Some(DesignRequestState::Ready)
    );

    // The other screen shows no result, and only designs show results.
    assert!(fixture.results(OTHER).results.is_empty());
    assert!(matches!(
        fixture
            .app
            .design_results(&fixture.specification_id, "README.md", &Cancellation::new()),
        Err(WorkbenchError::InvalidInput(_))
    ));
}

#[test]
fn an_own_change_is_refused_while_the_result_is_on_screen() {
    let fixture = Fixture::new();
    fixture.retained_result(&[(DESIGN, &blue())]);
    let result = fixture.results(DESIGN).results.remove(0);

    let view = fixture.show_after(&result.summary.proposal_id);
    assert!(matches!(
        fixture.edit_text(),
        Err(WorkbenchError::OwnChangeRefused {
            refusal: OwnChangeRefusal::ResultShown,
            ..
        })
    ));
    // Another screen is not held.
    fixture.app.end_design_view(WINDOW, &view);
    fixture.edit_text().unwrap();
    let changed = fixture.results(DESIGN).results.remove(0);
    assert!(changed.changed_since, "Keep reviews the refreshed preview");
}

#[test]
fn a_place_can_be_kept_on_a_shown_result() {
    let fixture = Fixture::new();
    fixture.retained_result(&[(DESIGN, &blue())]);
    let after = files::digest(blue().as_bytes());
    let snapshot = fixture
        .app
        .design_snapshot_at(
            &fixture.specification_id,
            DESIGN,
            &after,
            &Cancellation::new(),
        )
        .unwrap();
    snapshot.require_revision(&after).unwrap();
    // Any other revision is the saved design's, which the caller checks.
    let saved = fixture
        .app
        .design_snapshot_at(
            &fixture.specification_id,
            DESIGN,
            &"0".repeat(64),
            &Cancellation::new(),
        )
        .unwrap();
    saved
        .require_revision(&files::digest(SOURCE.as_bytes()))
        .unwrap();
}

#[test]
fn try_again_rejects_the_result_and_starts_one_turn_on_the_same_request() {
    let fixture = Fixture::new();
    let (conversation_id, message_id, first) = fixture.retained_result(&[(DESIGN, &blue())]);
    let result = fixture.results(DESIGN).results.remove(0);
    let messages = fixture.message_count(&conversation_id);

    fixture.app.retry_design_request(&message_id).unwrap();

    let rejected = fixture
        .app
        .read_proposal(&result.summary.proposal_id)
        .unwrap();
    assert_eq!(rejected.summary.status, ProposalStatus::Rejected);
    let runs = fixture.app.list_agent_runs(&conversation_id).unwrap();
    assert_eq!(runs.len(), 2, "exactly one more turn");
    let again = runs
        .into_iter()
        .find(|run| run.run_id != first.run_id)
        .unwrap();
    assert_eq!(again.context_id, first.context_id, "the same agent context");
    assert_eq!(
        fixture
            .app
            .agent_action(&again.run_id)
            .unwrap()
            .trigger_message_id,
        message_id
    );
    assert_eq!(
        fixture.message_count(&conversation_id),
        messages,
        "no new message"
    );
    assert_eq!(
        fixture.state(&conversation_id),
        Some(DesignRequestState::Cooking)
    );
    assert!(fixture.results(DESIGN).results.is_empty());

    // Refused while the turn runs.
    let again = await_question(&fixture.app, &again.run_id);
    assert!(matches!(
        fixture.app.retry_design_request(&message_id),
        Err(WorkbenchError::Conflict(_))
    ));

    answer(
        &fixture.app,
        again,
        json!({"write": [{"path": DESIGN, "text": SOURCE.replace("Pay now", "Pay")}]}),
    );
    let next = fixture.results(DESIGN);
    assert!(next.results.is_empty());
    let applied = next
        .applied
        .expect("the fresh turn's edit is applied in place");
    assert!(applied.summary.applied_in_place);
    assert_ne!(applied.summary.proposal_id, result.summary.proposal_id);
    assert_eq!(
        fixture.state(&conversation_id),
        Some(DesignRequestState::Kept)
    );
}

/// A Try again whose turn the admission refuses (here: the project is no longer trusted) leaves
/// the result shown: the rejection is rolled back with the refused admission.
#[test]
fn a_refused_try_again_keeps_the_result() {
    let fixture = Fixture::new();
    let (conversation_id, message_id, _) = fixture.retained_result(&[(DESIGN, &blue())]);
    let result = fixture.results(DESIGN).results.remove(0);
    let project_id = crate::specification(&fixture.app.core.catalog(), &fixture.specification_id)
        .unwrap()
        .project_id
        .unwrap();
    fixture
        .app
        .set_project_trust(&project_id, ProjectTrust::Untrusted)
        .unwrap();

    let refused = fixture.app.retry_design_request(&message_id);
    assert!(refused.is_err(), "{refused:?}");

    assert_eq!(
        fixture
            .app
            .read_proposal(&result.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Pending
    );
    assert_eq!(
        fixture.app.list_agent_runs(&conversation_id).unwrap().len(),
        1
    );
    assert_eq!(fixture.results(DESIGN).results.len(), 1);
}

#[test]
fn try_again_is_refused_while_a_turn_runs() {
    let fixture = Fixture::new();
    let (conversation_id, message_id, _) = fixture.retained_result(&[(DESIGN, &blue())]);

    // A follow-up turn of the discussion running.
    let follow_up = fixture
        .app
        .begin_agent_action(
            &conversation_id,
            &id(),
            fixture
                .app
                .read_conversation(&conversation_id)
                .unwrap()
                .message_version,
            &message_id,
            AgentActionIntent::RequestEdit,
            None,
        )
        .unwrap();
    let follow_up = await_question(&fixture.app, &follow_up.run_id);
    assert!(matches!(
        fixture.app.retry_design_request(&message_id),
        Err(WorkbenchError::Conflict(_))
    ));
    answer(&fixture.app, follow_up, json!({"write": []}));

    // A request without a result has nothing to try again.
    let (_, other_message) = fixture.send_request();
    assert!(matches!(
        fixture.app.retry_design_request(&other_message),
        Err(WorkbenchError::NotFound(_))
    ));
}

#[test]
fn a_decided_result_leaves_the_screen_with_its_state() {
    let fixture = Fixture::new();
    let (conversation_id, _, _) = fixture.retained_result(&[(DESIGN, &blue())]);
    let result = fixture.results(DESIGN).results.remove(0);
    fixture
        .app
        .reject_proposal(
            &result.summary.proposal_id,
            &result.summary.group_digest,
            &result.summary.base_revision,
        )
        .unwrap();
    assert!(fixture.results(DESIGN).results.is_empty());
    assert_eq!(
        fixture.state(&conversation_id),
        Some(DesignRequestState::Discarded)
    );
}

/// The agent's three alternatives of the button (REQ-230.2).
fn varied() -> String {
    SOURCE.replace(
        "<button class=\"pay\">Pay now</button>",
        "<div data-ps-variants>\n<button class=\"pay\" data-ps-variant=\"1\">Pay</button>\n<button class=\"pay\" data-ps-variant=\"2\">Pay securely</button>\n<button class=\"pay\" data-ps-variant=\"3\">Buy now</button>\n</div>",
    )
}

fn write_design(text: &str, more: &[(&str, &str)]) -> Value {
    let mut writes = vec![json!({"path": DESIGN, "text": text})];
    writes.extend(
        more.iter()
            .map(|(path, text)| json!({"path": path, "text": text})),
    );
    json!({ "write": writes })
}

/// SCN-554: a variation result shows one alternative per view; Keep this on 2 accepts a re-derived
/// proposal holding only alternative 2 without markup, and no agent turn runs.
#[test]
fn keep_this_accepts_only_the_chosen_alternative_without_another_turn() {
    let fixture = Fixture::new();
    let (conversation_id, _, first) =
        fixture.requested_turn_as(DesignAction::Variations, write_design(&varied(), &[]));
    let result = fixture.results(DESIGN).results.remove(0);
    assert_eq!(result.variation, ResultVariation::Variations);

    let view = fixture
        .show_variant(&result.summary.proposal_id, Some(2))
        .unwrap();
    let served = fixture.served(&view);
    assert!(served.contains(">Pay securely</button>"));
    assert!(!served.contains(">Buy now<") && !served.contains(">Pay</button>"));
    assert!(!served.contains("data-ps-variant"));
    fixture.app.end_design_view(WINDOW, &view.view_id);
    let messages = fixture.message_count(&conversation_id);

    let kept = fixture
        .app
        .keep_design_variation(&result.summary.proposal_id, &result.summary.group_digest, 2)
        .unwrap();
    let KeptVariation::Kept { proposal_id } = kept else {
        panic!("a one-file result is kept at once: {kept:?}");
    };
    let expected = SOURCE.replace(">Pay now<", ">Pay securely<");
    assert_eq!(
        std::fs::read_to_string(fixture.design_file()).unwrap(),
        expected
    );
    let accepted = fixture.app.read_proposal(&proposal_id).unwrap();
    assert_eq!(accepted.summary.status, ProposalStatus::Accepted);
    assert_eq!(
        accepted.summary.predecessor_id.as_deref(),
        Some(result.summary.proposal_id.as_str())
    );
    assert_eq!(
        fixture.app.list_agent_runs(&conversation_id).unwrap().len(),
        1,
        "no agent turn"
    );
    assert_eq!(
        fixture.message_count(&conversation_id),
        messages,
        "no message"
    );
    assert_eq!(
        fixture.app.agent_run(&first.run_id).unwrap().status,
        AgentRunStatus::Completed
    );
    assert!(fixture.results(DESIGN).results.is_empty());
    assert_eq!(
        fixture.state(&conversation_id),
        Some(DesignRequestState::Kept)
    );
}

/// Keep this is refused while a turn of the discussion runs, for a stale version and for a
/// variant other than 1–3; a refusal changes nothing.
#[test]
fn keep_this_is_refused_while_the_agent_cooks() {
    let fixture = Fixture::new();
    let (conversation_id, message_id, _) =
        fixture.requested_turn_as(DesignAction::Variations, write_design(&varied(), &[]));
    let result = fixture.results(DESIGN).results.remove(0);
    let keep = |digest: &str, variant| {
        fixture
            .app
            .keep_design_variation(&result.summary.proposal_id, digest, variant)
    };
    assert!(matches!(
        keep(&result.summary.group_digest, 4),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(matches!(
        keep(&"0".repeat(64), 1),
        Err(WorkbenchError::Conflict(_))
    ));

    let follow_up = fixture
        .app
        .begin_agent_action(
            &conversation_id,
            &id(),
            fixture
                .app
                .read_conversation(&conversation_id)
                .unwrap()
                .message_version,
            &message_id,
            AgentActionIntent::RequestEdit,
            None,
        )
        .unwrap();
    let follow_up = await_question(&fixture.app, &follow_up.run_id);
    assert!(matches!(
        keep(&result.summary.group_digest, 1),
        Err(WorkbenchError::Conflict(_))
    ));
    answer(&fixture.app, follow_up, json!({"write": []}));

    assert_eq!(
        std::fs::read_to_string(fixture.design_file()).unwrap(),
        SOURCE
    );
    let still = fixture
        .app
        .read_proposal(&result.summary.proposal_id)
        .unwrap();
    assert_eq!(still.summary.status, ProposalStatus::Pending);
    // Once the turn ended the same result can be kept.
    assert!(matches!(
        keep(&result.summary.group_digest, 1).unwrap(),
        KeptVariation::Kept { .. }
    ));
}

/// Keep this on a result that also changes another file publishes the re-derived proposal and
/// leaves it to the change card (D35); that version is an ordinary result.
#[test]
fn keep_this_with_other_files_leaves_the_revision_for_review() {
    let fixture = Fixture::new();
    fixture.requested_turn_as(
        DesignAction::Variations,
        write_design(&varied(), &[("README.md", "# Checkout\nRevised\n")]),
    );
    let result = fixture.results(DESIGN).results.remove(0);
    let kept = fixture
        .app
        .keep_design_variation(&result.summary.proposal_id, &result.summary.group_digest, 3)
        .unwrap();
    let KeptVariation::Review { proposal_id } = kept else {
        panic!("a result with other files is reviewed first: {kept:?}");
    };
    assert_eq!(
        std::fs::read_to_string(fixture.design_file()).unwrap(),
        SOURCE
    );
    let shown = fixture.results(DESIGN).results.remove(0);
    assert_eq!(shown.summary.proposal_id, proposal_id);
    assert_eq!(shown.variation, ResultVariation::Ordinary);
    assert_eq!(shown.other_files, vec!["README.md".to_owned()]);
    let view = fixture.show_variant(&proposal_id, None).unwrap();
    let served = fixture.served(&view);
    assert!(served.contains(">Buy now</button>") && !served.contains("data-ps-variant"));
}

/// The change card cannot accept a variation result whole (REQ-230.4): all three alternatives
/// would land in the design. The version Keep this re-derives holds no markup and accepts.
#[test]
fn a_variation_result_is_not_accepted_whole() {
    let fixture = Fixture::new();
    fixture.requested_turn_as(
        DesignAction::Variations,
        write_design(
            &varied(),
            &[(
                "README.md",
                "# Checkout
Revised
",
            )],
        ),
    );
    let result = fixture.results(DESIGN).results.remove(0);
    let summary = &result.summary;
    let refused = fixture.app.accept_proposal(
        &summary.proposal_id,
        &summary.group_digest,
        &summary.base_revision,
    );
    assert!(
        matches!(&refused, Err(WorkbenchError::Conflict(message)) if message.starts_with(CHOOSE_ONE_ALTERNATIVE)),
        "{refused:?}"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.design_file()).unwrap(),
        SOURCE
    );
    assert_eq!(
        fixture
            .app
            .read_proposal(&summary.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Pending
    );

    let KeptVariation::Review { proposal_id } = fixture
        .app
        .keep_design_variation(&summary.proposal_id, &summary.group_digest, 3)
        .unwrap()
    else {
        panic!("a result with other files is reviewed first");
    };
    let revision = fixture.app.read_proposal(&proposal_id).unwrap().summary;
    fixture
        .app
        .accept_proposal(
            &proposal_id,
            &revision.group_digest,
            &revision.base_revision,
        )
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(fixture.design_file()).unwrap(),
        SOURCE.replace(">Pay now<", ">Buy now<")
    );
}

/// The mounted design's Applied chip shows the current saved change and can undo its exact bytes.
#[test]
fn an_in_place_design_result_shows_its_changed_elements_until_undone() {
    let fixture = Fixture::new();
    let (conversation, _, _) = fixture.requested_turn_as(DesignAction::Describe, edit(&[]));
    let shown = fixture.results(DESIGN);
    assert!(shown.results.is_empty() && shown.cooking.is_empty());
    let applied = shown
        .applied
        .expect("the current saved design has an Applied chip");
    assert!(applied.summary.applied_in_place);
    assert_eq!(applied.summary.conversation_id, conversation);
    assert_eq!(
        applied.changed_elements,
        [blue().find("<button").unwrap() as u32]
    );
    assert!(fixture.results(OTHER).applied.is_none());
    let ended = fixture
        .app
        .undo_turn_change(
            &applied.summary.proposal_id,
            &[],
            &crate::review::UndoChoices::default(),
        )
        .unwrap();
    assert!(matches!(ended, crate::review::TurnUndo::Undone { .. }));
    assert_eq!(
        std::fs::read_to_string(fixture.design_file()).unwrap(),
        SOURCE
    );
    assert!(fixture.results(DESIGN).applied.is_none());
}

/// Auto-accept applies an ordinary result, but never a Variations one: applied as written, all
/// three alternatives would land in the design. It waits for Keep this.
#[test]
fn auto_accept_leaves_variations_for_keep_this() {
    let fixture = Fixture::new();
    fixture.requested_turn_with(
        DesignAction::Describe,
        Some(crate::agent::Access::ASK),
        edit(&[]),
    );
    assert_eq!(
        std::fs::read_to_string(fixture.design_file()).unwrap(),
        blue()
    );

    let fixture = Fixture::new();
    let (conversation_id, _, run) = fixture.requested_turn_with(
        DesignAction::Variations,
        Some(crate::agent::Access::ASK),
        write_design(&varied(), &[]),
    );
    assert_eq!(
        fixture.app.agent_run(&run.run_id).unwrap().status,
        AgentRunStatus::Completed
    );
    assert_eq!(
        std::fs::read_to_string(fixture.design_file()).unwrap(),
        SOURCE
    );
    let result = fixture.results(DESIGN).results.remove(0);
    assert_eq!(result.variation, ResultVariation::Variations);
    assert_eq!(result.summary.status, ProposalStatus::Pending);
    assert_eq!(
        fixture.state(&conversation_id),
        Some(DesignRequestState::Ready)
    );
}

/// SCN-555: a Variations request whose result has no variation markup is an ordinary result that
/// says "No variations found"; no alternative can be shown or kept.
#[test]
fn a_variations_result_without_markup_is_ordinary() {
    let fixture = Fixture::new();
    fixture.requested_turn_as(DesignAction::Variations, edit(&[]));
    let result = fixture.results(DESIGN).results.remove(0);
    assert_eq!(result.variation, ResultVariation::NoVariationsFound);
    assert!(matches!(
        fixture.show_variant(&result.summary.proposal_id, Some(1)),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(matches!(
        fixture.app.keep_design_variation(
            &result.summary.proposal_id,
            &result.summary.group_digest,
            1
        ),
        Err(WorkbenchError::InvalidInput(_))
    ));
}

const CANVAS: &str = "app.canvas";

/// A canvas of file nodes `(id, file, x)` at 393 × 852, as written.
fn canvas_of(nodes: &[(&str, &str, i64)]) -> String {
    let nodes: Vec<Value> = nodes
        .iter()
        .map(|(id, file, x)| {
            json!({"id": id, "type": "file", "file": file, "x": x, "y": 0, "width": 393, "height": 852})
        })
        .collect();
    format!(
        "{}\n",
        serde_json::to_string_pretty(&json!({ "nodes": nodes })).unwrap()
    )
}

#[test]
fn a_canvas_lists_results_that_change_its_screens_or_the_canvas_with_its_after_side() {
    const PAUSED: &str = "designs/paused.html";
    let fixture = Fixture::new();
    let saved = canvas_of(&[("checkout", DESIGN, 0)]);
    std::fs::write(
        fixture.root.join("project/specs/checkout").join(CANVAS),
        &saved,
    )
    .unwrap();
    let after = canvas_of(&[("checkout", DESIGN, 0), ("paused", PAUSED, 473)]);
    let paused = SOURCE.replace("Checkout", "Paused");
    let (_, message_id, _) = fixture.requested_turn_as(
        DesignAction::Variations,
        edit(&[
            (PAUSED, &paused),
            (CANVAS, &after),
            ("README.md", "# Checkout\nRevised\n"),
        ]),
    );

    let shown = fixture.results(CANVAS);
    assert_eq!(shown.results.len(), 1);
    let result = &shown.results[0];
    assert_eq!(result.request_message_id, message_id);
    assert_eq!(result.place, ResultPlace::Screen);
    assert!(result.changed_elements.is_empty());
    assert_eq!(result.other_files, vec!["README.md".to_owned()]);
    let on_canvas = result.canvas.as_ref().expect("a canvas result");
    let mut screens = on_canvas.screens.clone();
    screens.sort_by(|a, b| a.file.cmp(&b.file));
    assert_eq!(
        screens,
        vec![
            CanvasResultScreen {
                file: DESIGN.into(),
                added: false,
                revision: Some(files::digest(blue().as_bytes())),
            },
            CanvasResultScreen {
                file: PAUSED.into(),
                added: true,
                revision: Some(files::digest(paused.as_bytes())),
            },
        ]
    );
    // The after side holds the new node, its screen resolved to the proposal's bytes, and the
    // changed screen to its after side.
    let Some(CanvasContent::Arranged(layout)) = &on_canvas.after else {
        panic!("the after side is not arranged: {:?}", on_canvas.after);
    };
    let revision_of = |id: &str| match &layout.nodes.iter().find(|node| node.id == id).unwrap().kind
    {
        crate::CanvasNodeKind::Screen {
            resolution: crate::ScreenResolution::Design { revision, .. },
            ..
        } => revision.clone(),
        kind => panic!("{id} is not a design screen: {kind:?}"),
    };
    assert_eq!(revision_of("paused"), files::digest(paused.as_bytes()));
    assert_eq!(revision_of("checkout"), files::digest(blue().as_bytes()));
    // The design shows it as a design result.
    assert!(fixture.results(DESIGN).results[0].canvas.is_none());
}

#[test]
fn a_canvas_result_of_its_screens_alone_has_no_after_canvas() {
    let fixture = Fixture::new();
    std::fs::write(
        fixture.root.join("project/specs/checkout").join(CANVAS),
        canvas_of(&[("receipt", OTHER, 0)]),
    )
    .unwrap();
    // A result that changes only checkout.html, which this canvas does not show.
    let (conversation_id, _, _) = fixture.retained_result(&[(DESIGN, &blue())]);
    assert!(fixture.results(CANVAS).results.is_empty());
    let summary = fixture.results(DESIGN).results[0].summary.clone();
    fixture
        .app
        .reject_proposal(
            &summary.proposal_id,
            &summary.group_digest,
            &summary.base_revision,
        )
        .unwrap();
    assert_eq!(
        fixture.state(&conversation_id),
        Some(DesignRequestState::Discarded)
    );

    fixture.retained_result(&[(OTHER, &blue())]);
    let shown = fixture.results(CANVAS);
    assert_eq!(shown.results.len(), 1);
    let on_canvas = shown.results[0].canvas.as_ref().unwrap();
    assert!(on_canvas.after.is_none());
    assert_eq!(
        on_canvas.screens,
        vec![CanvasResultScreen {
            file: OTHER.into(),
            added: false,
            revision: Some(files::digest(blue().as_bytes())),
        }]
    );
}

/// An agent's change to a stylesheet the canvas's screens load reaches review and shows on the
/// canvas: the screen linking it is "Changed" at its saved revision, and the stylesheet is one of
/// the result's other files.
#[test]
fn a_canvas_result_of_a_shared_stylesheet_marks_the_screens_loading_it() {
    let fixture = Fixture::new();
    let specification = fixture.root.join("project/specs/checkout");
    let screen = "<!doctype html><html><head><link rel=\"stylesheet\" href=\"tokens.css\"></head><body><p>Receipt</p></body></html>";
    std::fs::write(specification.join(OTHER), screen).unwrap();
    std::fs::write(
        specification.join("designs/tokens.css"),
        ":root { --accent: red; }
",
    )
    .unwrap();
    std::fs::write(
        specification.join(CANVAS),
        canvas_of(&[("receipt", OTHER, 0)]),
    )
    .unwrap();
    fixture.retained_result(&[("designs/tokens.css", ":root { --accent: blue; }\n")]);
    let shown = fixture.results(CANVAS);
    assert_eq!(shown.results.len(), 1);
    let result = &shown.results[0];
    assert_eq!(result.other_files, vec!["designs/tokens.css".to_owned()]);
    let on_canvas = result.canvas.as_ref().unwrap();
    assert!(on_canvas.after.is_none());
    assert_eq!(
        on_canvas.screens,
        vec![CanvasResultScreen {
            file: OTHER.into(),
            added: false,
            revision: Some(files::digest(screen.as_bytes())),
        }]
    );
}

/// An agent's canvas that does not parse shows its problem on After, and Keep reviews it first:
/// the canvas file is among the result's other files.
#[test]
fn an_agent_canvas_that_does_not_parse_is_reviewed_first() {
    let fixture = Fixture::new();
    std::fs::write(
        fixture.root.join("project/specs/checkout").join(CANVAS),
        canvas_of(&[("checkout", DESIGN, 0)]),
    )
    .unwrap();
    fixture.retained_result(&[(DESIGN, &blue()), (CANVAS, "{ \"nodes\": [\n")]);

    let result = fixture.results(CANVAS).results.remove(0);
    let on_canvas = result.canvas.as_ref().unwrap();
    assert!(
        matches!(on_canvas.after, Some(CanvasContent::Invalid(_))),
        "{:?}",
        on_canvas.after
    );
    assert_eq!(result.other_files, vec![CANVAS.to_owned()]);
}
