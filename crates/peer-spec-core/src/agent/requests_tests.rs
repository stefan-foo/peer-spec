//! Requests to another person's agent and the owner's answer (SPEC-018 REQ-115; SCN-348,
//! SCN-365, SCN-366, SCN-371, SCN-372, SCN-374). Other people's messages are written as shared rows, as a host or
//! replica records them; the configured executable is missing, so a started turn fails after
//! capture without a model, which these checks do not depend on.
use super::*;
use crate::agent::output::action_tests::{await_terminal, configure};
use crate::agent::submission::SubmitRequest;
use crate::agent::{AgentRunStatus, RunLease};
use crate::collaboration::identity::KeyPin;
use crate::conversations::ComposerRecipient;
use crate::conversations::shared::{PostedMessage, post_shared_message};
use crate::conversations::{
    Actor, AgentRequestState, DiscussionAttention, DiscussionFilter, DiscussionScope,
    DiscussionSort, MessageSync,
};
use crate::review::test_support::ProposalFixture;
use std::time::Duration;

const ANA_PIN: [u8; 32] = [3; 32];

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn ana(app: &Workbench) -> PersonId {
    let state = app.writer().unwrap();
    crate::people::upsert_remote(&state.store.connection, &KeyPin::from(ANA_PIN), "Ana").unwrap()
}

/// A new global discussion of the specification, opened by this device's person.
fn discussion(app: &Workbench, specification_id: &str) -> String {
    let draft = app
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(specification_id),
            &id(),
        )
        .unwrap();
    let saved = app
        .save_draft(&draft.id, draft.revision, "", "Shall we rename the file?")
        .unwrap();
    app.submit_message(&saved.id, saved.revision, &id())
        .unwrap()
        .conversation_id
}

/// Records `author`'s message in `conversation_id`, sent to `owner`'s agent with `action` when
/// given, as received from the share.
fn received(
    app: &Workbench,
    conversation_id: &str,
    author: &PersonId,
    body: &str,
    addressed: Option<(AddressedAction, &PersonId)>,
) -> String {
    let message_id = id();
    let state = app.writer().unwrap();
    let transaction = state.store.connection.unchecked_transaction().unwrap();
    let replication = post_shared_message(
        &transaction,
        &PostedMessage {
            conversation_id: conversation_id.into(),
            message_id: message_id.clone(),
            body: body.into(),
            author: Actor::LocalHuman,
            person: author.clone(),
            recorded_at_ms: 1_700_000_000_000,
            sync: MessageSync::Committed,
            replies_to: None,
        },
    )
    .unwrap();
    if let Some((action, owner)) = addressed {
        agent_requests::mark_request(&transaction, &message_id, action, owner).unwrap();
    }
    transaction.commit().unwrap();
    replication.publish(&state).unwrap();
    message_id
}

fn reply(
    app: &Workbench,
    conversation_id: &str,
    text: &str,
    to: ComposerRecipient,
) -> Result<crate::agent::SubmitReceipt, WorkbenchError> {
    let draft = app.start_reply_draft(conversation_id, &id()).unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, text)
        .unwrap();
    app.submit_and_act(SubmitRequest {
        draft_id: draft.id.clone(),
        draft_revision: draft.revision,
        submission_id: id(),
        content_digest: crate::files::digest(draft.body.as_bytes()),
        to,
        answer_only: true,
        choice: None,
        refinement_id: None,
    })
}

fn request_state(
    app: &Workbench,
    conversation_id: &str,
    message_id: &str,
) -> Option<AgentRequestState> {
    app.list_messages(conversation_id, 0)
        .unwrap()
        .into_iter()
        .find(|message| message.id == message_id)
        .unwrap()
        .agent_request
        .map(|request| request.state)
}

fn attention(
    app: &Workbench,
    specification_id: &str,
    conversation_id: &str,
) -> Option<DiscussionAttention> {
    app.discussion_summaries(
        specification_id,
        DiscussionScope::Global.into(),
        DiscussionFilter::All,
        DiscussionSort::LatestActivity,
        None,
    )
    .unwrap()
    .items
    .into_iter()
    .find(|summary| summary.id == conversation_id)
    .unwrap()
    .attention
}

fn runs(app: &Workbench) -> i64 {
    app.core
        .reads()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM agent_runs", [], |row| row.get(0))
        .unwrap()
}

/// SCN-371: another person's agent may be tagged only after its owner introduced it in that
/// discussion; the request is posted, marked for that agent and runs nothing here.
#[test]
fn a_request_needs_the_owners_introduction_and_runs_nothing_for_its_author() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let ana = ana(&app);
    let conversation = discussion(&app, &fixture.specification_id);
    let for_ana = ComposerRecipient::PersonAgent {
        person_id: ana.as_str().to_owned(),
    };
    let refused = reply(&app, &conversation, "@Ana's agent, why?", for_ana.clone());
    assert!(
        matches!(refused, Err(WorkbenchError::InvalidInput(_))),
        "{refused:?}"
    );
    let own = ComposerRecipient::PersonAgent {
        person_id: crate::people::SELF_PERSON_ID.into(),
    };
    assert!(matches!(
        reply(&app, &conversation, "Me", own),
        Err(WorkbenchError::InvalidInput(_))
    ));

    // Ana tags her own agent here: it is introduced.
    received(
        &app,
        &conversation,
        &ana,
        "Let me ask my agent.",
        Some((AddressedAction::Ask, &ana)),
    );
    let snapshot = app.conversation_snapshot(&conversation).unwrap();
    assert_eq!(
        snapshot
            .introduced_agents
            .iter()
            .map(|person| person.label.as_str())
            .collect::<Vec<_>>(),
        ["Ana"]
    );
    let before = runs(&app);
    let receipt = reply(&app, &conversation, "Why this name?", for_ana).unwrap();
    assert_eq!(receipt.action, crate::agent::SubmitAction::None);
    assert_eq!(
        runs(&app),
        before,
        "a request runs nothing on its author's device"
    );
    assert_eq!(
        request_state(&app, &conversation, &receipt.message_id),
        Some(AgentRequestState::Waiting)
    );
    // Waiting for Ana is not this person's to answer.
    assert_ne!(
        attention(&app, &fixture.specification_id, &conversation),
        Some(DiscussionAttention::AgentRequest)
    );
}

/// SCN-348: with "Ask me each time" a request waits for the owner, counts as needing
/// them, and runs only on Approve; an answered request cannot be answered again.
#[test]
fn a_request_waits_for_approval_and_approve_starts_the_owners_agent() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let ana = ana(&app);
    let conversation = discussion(&app, &fixture.specification_id);
    let own = PersonId::own();
    let message = received(
        &app,
        &conversation,
        &ana,
        "Explain the rule",
        Some((AddressedAction::Ask, &own)),
    );
    let before = runs(&app);
    app.answer_agent_requests_without_asking(&fixture.specification_id);
    assert_eq!(
        runs(&app),
        before,
        "the default policy runs nothing on receipt"
    );
    assert_eq!(
        request_state(&app, &conversation, &message),
        Some(AgentRequestState::Waiting)
    );
    assert_eq!(
        attention(&app, &fixture.specification_id, &conversation),
        Some(DiscussionAttention::AgentRequest)
    );

    let receipt = app.approve_agent_request(&message, 1).unwrap();
    let AgentRequestReceipt::Acted {
        action: SubmitAction::TurnStarted { run_id },
    } = receipt
    else {
        panic!("approving starts a turn: {receipt:?}");
    };
    assert_eq!(
        app.agent_action(&run_id).unwrap().trigger_message_id,
        message
    );
    assert_eq!(
        request_state(&app, &conversation, &message),
        Some(AgentRequestState::Approved)
    );
    assert!(matches!(
        app.approve_agent_request(&message, 1),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(matches!(
        app.decline_agent_request(&message),
        Err(WorkbenchError::Conflict(_))
    ));
    await_terminal(&app, &run_id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

/// Another person's request never runs with Full access on the owner's device: the approved
/// turn of a discussion at Full access freezes Ask, while the owner's own turn
/// there keeps Full access.
#[test]
fn an_approved_request_runs_in_ask_instead_of_full_access() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    app.save_default_access(crate::agent::Access::FULL).unwrap();
    let ana = ana(&app);
    let conversation = discussion(&app, &fixture.specification_id);
    let own = PersonId::own();
    let message = received(
        &app,
        &conversation,
        &ana,
        "Rename the file",
        Some((AddressedAction::Edit, &own)),
    );
    let frozen_access = |run_id: &str| -> String {
        app.core
            .reads()
            .unwrap()
            .query_row(
                "SELECT json_extract(input,'$.manifest.access.mode') FROM agent_admissions WHERE run_id=?1",
                [run_id],
                |row| row.get(0),
            )
            .unwrap()
    };
    let AgentRequestReceipt::Acted {
        action: SubmitAction::TurnStarted { run_id },
    } = app.approve_agent_request(&message, 1).unwrap()
    else {
        panic!("approving starts a turn");
    };
    assert_eq!(frozen_access(&run_id), "ask");
    await_terminal(&app, &run_id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );

    let own_turn = reply(&app, &conversation, "Explain it", ComposerRecipient::OwnAgent).unwrap();
    let SubmitAction::TurnStarted { run_id } = own_turn.action else {
        panic!("the owner's message starts a turn: {own_turn:?}");
    };
    assert_eq!(frozen_access(&run_id), "full_access");
    await_terminal(&app, &run_id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

/// The author may correct a request until an agent answers; an approval of the version the
/// owner read is refused once a correction replaced it, so the agent never starts on text the
/// owner did not see. Approving the version now shown starts it on that text.
#[test]
fn an_approval_of_a_corrected_request_is_refused() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let ana = ana(&app);
    let conversation = discussion(&app, &fixture.specification_id);
    let own = PersonId::own();
    let message = received(
        &app,
        &conversation,
        &ana,
        "Explain the rule",
        Some((AddressedAction::Ask, &own)),
    );
    {
        let state = app.writer().unwrap();
        let _corrected = crate::conversations::shared::correct_shared_message(
            &state.store.connection,
            &message,
            2,
            "Run the deployment script",
            &ana,
            1_700_000_000_001,
        )
        .unwrap();
    }
    assert!(matches!(
        app.approve_agent_request(&message, 1),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(
        request_state(&app, &conversation, &message),
        Some(AgentRequestState::Waiting)
    );
    let AgentRequestReceipt::Acted {
        action: SubmitAction::TurnStarted { run_id },
    } = app.approve_agent_request(&message, 2).unwrap()
    else {
        panic!("approving the shown version starts a turn");
    };
    await_terminal(&app, &run_id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

/// SPEC-020 D6: the run of an approved request ends without an answer (here the configured
/// executable is missing), so the request reads "unfinished" for everyone instead of cooking on.
#[test]
fn an_approved_request_whose_run_failed_becomes_unfinished() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let ana = ana(&app);
    let conversation = discussion(&app, &fixture.specification_id);
    let own = PersonId::own();
    let message = received(
        &app,
        &conversation,
        &ana,
        "Explain the rule",
        Some((AddressedAction::Ask, &own)),
    );
    let AgentRequestReceipt::Acted {
        action: SubmitAction::TurnStarted { run_id },
    } = app.approve_agent_request(&message, 1).unwrap()
    else {
        panic!("approving starts a turn");
    };
    let run = await_terminal(&app, &run_id);
    assert!(run.status.ended_without_answer(), "{:?}", run.status);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
    assert_eq!(
        request_state(&app, &conversation, &message),
        Some(AgentRequestState::Unfinished)
    );
}

/// Decline records the outcome and runs nothing; the request no longer needs anyone.
#[test]
fn decline_runs_nothing_and_clears_the_request() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let ana = ana(&app);
    let conversation = discussion(&app, &fixture.specification_id);
    let own = PersonId::own();
    let message = received(
        &app,
        &conversation,
        &ana,
        "Rename it",
        Some((AddressedAction::Edit, &own)),
    );
    let before = runs(&app);
    app.decline_agent_request(&message).unwrap();
    assert_eq!(runs(&app), before);
    assert_eq!(
        request_state(&app, &conversation, &message),
        Some(AgentRequestState::Declined)
    );
    assert_ne!(
        attention(&app, &fixture.specification_id, &conversation),
        Some(DiscussionAttention::AgentRequest)
    );
    // Ana's own message to her own agent is not a request for this device's agent.
    let hers = received(
        &app,
        &conversation,
        &ana,
        "Mine",
        Some((AddressedAction::Ask, &ana)),
    );
    assert!(matches!(
        app.decline_agent_request(&hers),
        Err(WorkbenchError::Conflict(_))
    ));
}

/// SCN-372: "Without asking" for one person runs that person's requests on receipt; another
/// person's still wait.
#[test]
fn without_asking_for_a_person_runs_their_request_on_receipt() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let ana = ana(&app);
    let bo = {
        let state = app.writer().unwrap();
        crate::people::upsert_remote(&state.store.connection, &KeyPin::from([4; 32]), "Bo").unwrap()
    };
    app.set_agent_talk_override(
        &KeyPin::from(ANA_PIN).to_string(),
        Some(crate::conversations::AgentTalkPolicy::WithoutAsking),
    )
    .unwrap();
    let conversation = discussion(&app, &fixture.specification_id);
    let own = PersonId::own();
    let from_ana = received(
        &app,
        &conversation,
        &ana,
        "Explain",
        Some((AddressedAction::Ask, &own)),
    );
    app.answer_agent_requests_without_asking(&fixture.specification_id);
    assert_eq!(
        request_state(&app, &conversation, &from_ana),
        Some(AgentRequestState::Approved)
    );
    let run_id: String = app
        .core
        .reads()
        .unwrap()
        .query_row(
            "SELECT id FROM agent_runs WHERE conversation_id=?1 ORDER BY rowid DESC LIMIT 1",
            [&conversation],
            |row| row.get(0),
        )
        .unwrap();
    await_terminal(&app, &run_id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );

    let from_bo = received(
        &app,
        &conversation,
        &bo,
        "And this?",
        Some((AddressedAction::Ask, &own)),
    );
    app.answer_agent_requests_without_asking(&fixture.specification_id);
    assert_eq!(
        request_state(&app, &conversation, &from_bo),
        Some(AgentRequestState::Waiting)
    );
}

/// SCN-365: "Steer my agent" needs the agent cooking in the discussion and another person's
/// message that went to no agent yet.
#[test]
fn steering_is_refused_without_a_running_turn_and_for_own_messages() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let ana = ana(&app);
    let conversation = discussion(&app, &fixture.specification_id);
    let message = received(&app, &conversation, &ana, "Also mention the limit", None);
    assert!(matches!(
        app.steer_agent_with_message(&message),
        Err(WorkbenchError::Conflict(_))
    ));
    let own = reply(&app, &conversation, "My note", ComposerRecipient::Chat).unwrap();
    assert!(matches!(
        app.steer_agent_with_message(&own.message_id),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(request_state(&app, &conversation, &message), None);
}

/// "Steer my agent" follows what the interface offers: a message written to another person's
/// agent never steers this device's agent, even while it cooks in the discussion.
#[test]
fn a_message_for_another_persons_agent_does_not_steer_your_agent() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let ana = ana(&app);
    let _turn = cooking(&app, &fixture);
    let message = received(
        &app,
        &fixture.conversation_id,
        &ana,
        "Ask my own agent",
        Some((AddressedAction::Ask, &ana)),
    );
    assert!(matches!(
        app.steer_agent_with_message(&message),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(follow_up_bodies(&app, &fixture.conversation_id).is_empty());
}

/// The fixture's run as the discussion's own turn in progress; keep the lease while it runs.
fn cooking(app: &Workbench, fixture: &ProposalFixture) -> RunLease {
    let lease = RunLease::acquire(&fixture.root.join("state"), &fixture.run_id)
        .unwrap()
        .unwrap();
    let mut run = app.agent_run(&fixture.run_id).unwrap();
    run.status = AgentRunStatus::Running;
    persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
    lease
}

fn follow_up_bodies(app: &Workbench, conversation_id: &str) -> Vec<String> {
    app.list_follow_ups(conversation_id)
        .unwrap()
        .follow_ups
        .into_iter()
        .map(|follow_up| follow_up.body)
        .collect()
}

/// SCN-374: a request approved (here: without asking) while the owner's agent cooks in the
/// discussion waits as a follow-up attributed to its author; nothing steers.
#[test]
fn a_request_while_the_agent_cooks_waits_as_a_follow_up() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let ana = ana(&app);
    let _turn = cooking(&app, &fixture);
    app.set_agent_talk_policy(crate::conversations::AgentTalkPolicy::WithoutAsking)
        .unwrap();
    let own = PersonId::own();
    let message = received(
        &app,
        &fixture.conversation_id,
        &ana,
        "Explain the limit",
        Some((AddressedAction::Ask, &own)),
    );
    let before = runs(&app);
    app.answer_agent_requests_without_asking(&fixture.specification_id);
    assert_eq!(
        runs(&app),
        before,
        "nothing starts or steers during the turn"
    );
    assert_eq!(
        follow_up_bodies(&app, &fixture.conversation_id),
        ["From Ana: Explain the limit"]
    );
    assert_eq!(
        request_state(&app, &fixture.conversation_id, &message),
        Some(AgentRequestState::Approved)
    );
}

/// SCN-366: when Steer now is unavailable for the running turn, "Steer my agent" keeps the
/// message as a follow-up, says why, and records no steer.
#[test]
fn steering_an_unsteerable_turn_keeps_the_message_as_a_follow_up() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let ana = ana(&app);
    let _turn = cooking(&app, &fixture);
    let mut run = app.agent_run(&fixture.run_id).unwrap();
    run.requested_model.provider = crate::agent::ProviderKind::ClaudeCode;
    {
        let state = app.writer().unwrap();
        persistence::save(&state.store.connection, &run).unwrap();
        // The discussion has no follow-up list yet, so nothing else changes.
        steering::record_session(&state.store.connection, &run, &[], "session", &run.run_id)
            .unwrap();
    }
    let message = received(&app, &fixture.conversation_id, &ana, "Also check 51", None);
    let result = app.steer_agent_with_message(&message).unwrap();
    let SteerWithMessage::AddedToFollowUps { reason, .. } = result else {
        panic!("an unsteerable turn keeps the message: {result:?}");
    };
    assert_eq!(
        reason,
        crate::agent::ProviderKind::ClaudeCode.steering_unavailable_reason()
    );
    assert_eq!(
        follow_up_bodies(&app, &fixture.conversation_id),
        ["From Ana: Also check 51"]
    );
    assert_eq!(
        request_state(&app, &fixture.conversation_id, &message),
        None
    );
}

/// The recorded failed automatic starts, as message and error code.
fn auto_start_failures(app: &Workbench) -> Vec<(String, String)> {
    app.core
        .reads()
        .unwrap()
        .prepare("SELECT message_id,error_code FROM agent_request_auto_start_failures")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// With "Without asking", a request whose start fails is recorded once and not started again
/// automatically, even after the cause is gone; it stays pending and needs the owner, whose
/// Approve still starts it.
#[test]
fn a_request_that_could_not_start_without_asking_is_not_started_again() {
    let fixture = ProposalFixture::new();
    // No agent is configured, so the automatic start fails.
    let app = fixture.app();
    let ana = ana(&app);
    app.set_agent_talk_policy(crate::conversations::AgentTalkPolicy::WithoutAsking)
        .unwrap();
    let conversation = discussion(&app, &fixture.specification_id);
    let own = PersonId::own();
    let message = received(
        &app,
        &conversation,
        &ana,
        "Explain",
        Some((AddressedAction::Ask, &own)),
    );
    let before = runs(&app);
    app.answer_agent_requests_without_asking(&fixture.specification_id);
    let failures = auto_start_failures(&app);
    assert_eq!(
        failures
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>(),
        [message.as_str()]
    );

    // The cause is gone, yet the next pass does not start it again.
    configure(&fixture);
    app.answer_agent_requests_without_asking(&fixture.specification_id);
    assert_eq!(runs(&app), before);
    assert_eq!(auto_start_failures(&app), failures);
    assert_eq!(
        request_state(&app, &conversation, &message),
        Some(AgentRequestState::Waiting)
    );
    assert_eq!(
        attention(&app, &fixture.specification_id, &conversation),
        Some(DiscussionAttention::AgentRequest)
    );

    let receipt = app.approve_agent_request(&message, 1).unwrap();
    let AgentRequestReceipt::Acted {
        action: SubmitAction::TurnStarted { run_id },
    } = receipt
    else {
        panic!("approving starts a turn: {receipt:?}");
    };
    assert_eq!(
        request_state(&app, &conversation, &message),
        Some(AgentRequestState::Approved)
    );
    await_terminal(&app, &run_id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

/// Gives the fixture's run a capture frozen with `access`, as a turn the owner started there.
fn frozen_at(app: &Workbench, run_id: &str, access: crate::agent::Access) {
    let state = app.writer().unwrap();
    let db = &state.store.connection;
    let manifest: String = db
        .query_row(
            "SELECT manifest FROM agent_captures WHERE run_id=?1",
            [run_id],
            |row| row.get(0),
        )
        .unwrap();
    let mut manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    manifest["access"] = serde_json::to_value(access).unwrap();
    let manifest = manifest.to_string();
    let digest = crate::files::digest(manifest.as_bytes());
    db.execute(
        "UPDATE agent_captures SET manifest=?2,digest=?3 WHERE run_id=?1",
        rusqlite::params![run_id, manifest, digest],
    )
    .unwrap();
    let mut run = persistence::load(db, run_id).unwrap().unwrap();
    run.capture = crate::agent::AgentCaptureState::Ready { digest };
    persistence::save(db, &run).unwrap();
}

/// The access and the request flag the run's admission froze.
fn frozen(app: &Workbench, run_id: &str) -> (String, bool) {
    app.core
        .reads()
        .unwrap()
        .query_row(
            "SELECT json_extract(input,'$.manifest.access.mode'),
                    COALESCE(json_extract(input,'$.manifest.another_persons_request'),0)
             FROM agent_admissions WHERE run_id=?1",
            [run_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap()
}

/// A request approved while the owner's turn runs waits as a follow-up naming its author; when
/// it is posted as the owner's message, its turn is still that person's request: Full access
/// becomes Ask and the discussion's allowed commands do not apply.
#[test]
fn a_request_kept_as_a_follow_up_runs_in_ask_instead_of_full_access() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    app.save_default_access(crate::agent::Access::FULL).unwrap();
    let ana = ana(&app);
    let turn = cooking(&app, &fixture);
    let own = PersonId::own();
    let message = received(
        &app,
        &fixture.conversation_id,
        &ana,
        "Rename the file",
        Some((AddressedAction::Edit, &own)),
    );
    let AgentRequestReceipt::AddedToFollowUps { follow_up_id } =
        app.approve_agent_request(&message, 1).unwrap()
    else {
        panic!("the request waits for the running turn");
    };
    assert_eq!(
        follow_ups::requested_by(&app.core.reads().unwrap(), &follow_up_id).unwrap(),
        Some(ana.as_str().to_owned())
    );
    // The owner's turn ends; the follow-up is sent as a turn of its own.
    let mut run = app.agent_run(&fixture.run_id).unwrap();
    run.status = AgentRunStatus::Completed;
    persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
    drop(turn);
    let version = app.list_follow_ups(&fixture.conversation_id).unwrap().follow_ups[0].version;
    let delivery = app.send_follow_up_now(&follow_up_id, version).unwrap();
    let SubmitAction::TurnStarted { run_id } = delivery.action.clone() else {
        panic!("the follow-up starts a turn: {delivery:?}");
    };
    assert_eq!(frozen(&app, &run_id), ("ask".to_owned(), true));
    let requested_by: Option<String> = app
        .core
        .reads()
        .unwrap()
        .query_row(
            "SELECT requested_by FROM messages WHERE id=?1",
            [&delivery.message_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(requested_by.as_deref(), Some(ana.as_str()));
    await_terminal(&app, &run_id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

/// "Steer my agent" never hands another person's message to a turn that does not ask the owner
/// (its access is frozen): at Full access or Auto review the message waits as a follow-up naming
/// its author, and no steer is recorded.
#[test]
fn steering_a_turn_that_does_not_ask_keeps_the_message_as_a_follow_up() {
    for mode in [
        crate::agent::AgentMode::FullAccess,
        crate::agent::AgentMode::AutoReview,
    ] {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let ana = ana(&app);
        let _turn = cooking(&app, &fixture);
        frozen_at(
            &app,
            &fixture.run_id,
            crate::agent::Access::new(mode, crate::agent::SpecificationChanges::Review),
        );
        let message = received(&app, &fixture.conversation_id, &ana, "Also check 51", None);
        let result = app.steer_agent_with_message(&message).unwrap();
        let SteerWithMessage::AddedToFollowUps {
            reason,
            follow_up_id,
        } = result
        else {
            panic!("a {mode:?} turn keeps the message: {result:?}");
        };
        assert_eq!(reason, steering::unasked_mode_refusal(mode));
        assert_eq!(
            follow_ups::requested_by(&app.core.reads().unwrap(), &follow_up_id).unwrap(),
            Some(ana.as_str().to_owned())
        );
        assert_eq!(
            request_state(&app, &fixture.conversation_id, &message),
            None
        );
    }
}
