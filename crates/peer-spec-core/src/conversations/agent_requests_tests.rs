//! Stored rules of talking to another person's agent (SPEC-018 REQ-115.1, .3): introduction,
//! who may record which outcome, and the policy with its per-person override.
use super::*;
use crate::collaboration::identity::KeyPin;
use crate::conversations::shared::{PostedMessage, post_shared_message};
use crate::conversations::{Actor, MessageSync};
use crate::review::test_support::ProposalFixture;

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Whether the request `message_id` is recorded as unfinished.
fn is_unfinished(connection: &Connection, message_id: &str) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM message_agent_outcomes WHERE message_id=?1 AND outcome='unfinished')",
        [message_id],
        |row| row.get(0),
    )?)
}

fn person(app: &Workbench, pin: u8, label: &str) -> PersonId {
    let state = app.writer().unwrap();
    crate::people::upsert_remote(&state.store.connection, &KeyPin::from([pin; 32]), label).unwrap()
}

fn post(
    app: &Workbench,
    conversation_id: &str,
    author: &PersonId,
    addressed: Option<&PersonId>,
) -> String {
    let message_id = id();
    let state = app.writer().unwrap();
    let _applied = post_shared_message(
        &state.store.connection,
        &PostedMessage {
            conversation_id: conversation_id.into(),
            message_id: message_id.clone(),
            body: "A message".into(),
            author: Actor::LocalHuman,
            person: author.clone(),
            recorded_at_ms: 1_700_000_000_000,
            sync: MessageSync::Committed,
            replies_to: None,
        },
    )
    .unwrap();
    if let Some(owner) = addressed {
        assert!(
            mark_request(
                &state.store.connection,
                &message_id,
                AddressedAction::Ask,
                owner
            )
            .unwrap()
        );
        assert!(
            !mark_request(
                &state.store.connection,
                &message_id,
                AddressedAction::Ask,
                owner
            )
            .unwrap(),
            "the same mark changes nothing"
        );
    }
    message_id
}

#[test]
fn an_agent_is_introduced_by_its_owners_own_tag_only() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let (ana, bo) = (person(&app, 3, "Ana"), person(&app, 4, "Bo"));
    let conversation = fixture.conversation_id.as_str();
    // Bo asking Ana's agent does not introduce it.
    post(&app, conversation, &bo, Some(&ana));
    let reads = app.core.reads().unwrap();
    assert!(!is_introduced(&reads, conversation, &ana).unwrap());
    drop(reads);
    post(&app, conversation, &ana, Some(&ana));
    post(&app, conversation, &bo, Some(&bo));
    let reads = app.core.reads().unwrap();
    assert!(is_introduced(&reads, conversation, &ana).unwrap());
    let introduced: Vec<String> = introduced_agents(&reads, conversation)
        .unwrap()
        .into_iter()
        .map(|person| person.label)
        .collect();
    assert_eq!(introduced, ["Ana", "Bo"], "in order of introduction");
    drop(reads);
    // A discussion only you can read never has another person's agent (T7).
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(
            "UPDATE conversations SET visibility='only_me' WHERE id=?1",
            [conversation],
        )
        .unwrap();
    let reads = app.core.reads().unwrap();
    assert!(!is_introduced(&reads, conversation, &ana).unwrap());
    assert!(introduced_agents(&reads, conversation).unwrap().is_empty());
}

#[test]
fn only_the_agents_owner_may_approve_or_decline_and_anyone_else_may_steer() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let (ana, bo) = (person(&app, 3, "Ana"), person(&app, 4, "Bo"));
    let conversation = fixture.conversation_id.as_str();
    let for_ana = post(&app, conversation, &bo, Some(&ana));
    let state = app.writer().unwrap();
    let db = &state.store.connection;
    let approved = AgentRequestOutcome::Approved;
    assert!(may_record_outcome(db, &for_ana, &ana, approved).unwrap());
    assert!(!may_record_outcome(db, &for_ana, &PersonId::own(), approved).unwrap());
    assert!(
        !may_record_outcome(db, &for_ana, &bo, AgentRequestOutcome::Steered).unwrap(),
        "not your own message"
    );
    assert!(
        may_record_outcome(db, &for_ana, &PersonId::own(), AgentRequestOutcome::Steered).unwrap()
    );
    assert!(record_outcome(db, &for_ana, &ana, AgentRequestOutcome::Declined).unwrap());
    assert!(!record_outcome(db, &for_ana, &ana, AgentRequestOutcome::Declined).unwrap());
    assert!(
        !may_record_outcome(db, &for_ana, &PersonId::own(), AgentRequestOutcome::Steered).unwrap(),
        "another owner's outcome stays"
    );
    assert!(!may_record_outcome(db, &id(), &ana, approved).unwrap());
}

/// SPEC-020 D6: only this device's approved request becomes unfinished when its run ends without an
/// answer; a decline or another owner's outcome stays, and only the addressed owner may report an
/// unfinished run.
#[test]
fn only_an_approved_request_of_this_agent_becomes_unfinished() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let (ana, bo) = (person(&app, 3, "Ana"), person(&app, 4, "Bo"));
    let conversation = fixture.conversation_id.as_str();
    let own = PersonId::own();
    let (approved, declined, theirs, answered) = (
        post(&app, conversation, &bo, Some(&own)),
        post(&app, conversation, &bo, Some(&own)),
        post(&app, conversation, &bo, Some(&ana)),
        post(&app, conversation, &bo, Some(&own)),
    );
    let state = app.writer().unwrap();
    let db = &state.store.connection;
    assert!(record_outcome(db, &approved, &own, AgentRequestOutcome::Approved).unwrap());
    assert!(record_outcome(db, &declined, &own, AgentRequestOutcome::Declined).unwrap());
    assert!(record_outcome(db, &theirs, &ana, AgentRequestOutcome::Approved).unwrap());

    assert!(!record_unfinished(db, &declined).unwrap());
    assert!(!record_unfinished(db, &theirs).unwrap());
    assert!(!is_unfinished(db, &approved).unwrap());
    assert!(record_unfinished(db, &approved).unwrap());
    assert!(is_unfinished(db, &approved).unwrap());
    assert!(!record_unfinished(db, &approved).unwrap(), "recorded once");
    assert!(!is_unfinished(db, &declined).unwrap() && !is_unfinished(db, &theirs).unwrap());

    // A run that failed while applying its change still answered: nothing is unfinished.
    assert!(record_outcome(db, &answered, &own, AgentRequestOutcome::Approved).unwrap());
    crate::conversations::append_agent_message(
        db,
        conversation,
        &id(),
        "The answer",
        "codex:fixture",
        &answered,
        &[],
    )
    .unwrap();
    assert!(!record_unfinished(db, &answered).unwrap());
    assert!(!is_unfinished(db, &answered).unwrap());

    let unfinished = AgentRequestOutcome::Unfinished;
    assert!(may_record_outcome(db, &theirs, &ana, unfinished).unwrap());
    assert!(!may_record_outcome(db, &theirs, &bo, unfinished).unwrap());
    assert!(
        record_outcome(db, &theirs, &ana, unfinished).unwrap(),
        "a replica records the owner's report like any outcome"
    );
}

#[test]
fn the_policy_defaults_to_ask_each_time_and_a_person_override_applies_everywhere() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let ana = person(&app, 3, "Ana");
    let settings = app.agent_talk_settings().unwrap();
    assert_eq!(settings.policy, AgentTalkPolicy::AskEachTime);
    assert!(settings.overrides.is_empty());
    let message = post(&app, &fixture.conversation_id, &ana, Some(&PersonId::own()));
    let pending = |app: &Workbench| {
        pending_without_asking(&app.core.reads().unwrap(), &fixture.specification_id).unwrap()
    };
    assert!(pending(&app).is_empty());

    let pin = KeyPin::from([3; 32]).to_string();
    let settings = app
        .set_agent_talk_override(&pin, Some(AgentTalkPolicy::WithoutAsking))
        .unwrap();
    assert_eq!(
        settings.overrides,
        [AgentTalkOverride {
            pin: pin.clone(),
            policy: AgentTalkPolicy::WithoutAsking
        }]
    );
    assert_eq!(pending(&app), [message.clone()]);
    app.set_agent_talk_override(&pin, Some(AgentTalkPolicy::AskEachTime))
        .unwrap();
    app.set_agent_talk_policy(AgentTalkPolicy::WithoutAsking)
        .unwrap();
    assert!(pending(&app).is_empty(), "the person's own choice wins");
    app.set_agent_talk_override(&pin, None).unwrap();
    assert_eq!(pending(&app), [message]);
    assert!(matches!(
        app.set_agent_talk_override(&KeyPin::from([9; 32]).to_string(), None),
        Err(WorkbenchError::NotFound(_))
    ));
}

/// SPEC-020 D6, REQ-130.1: the owner decides a request; everyone else sees that it waits, that the
/// owner's agent cooks until the answer arrives, that it was declined or did not finish. The owner
/// sees their own agent's line instead of a card once approved, and a steer or an agent's message
/// has no card.
#[test]
fn each_reader_sees_the_card_of_a_request() {
    let person = |id: &str, is_self: bool| PersonRef {
        id: id.into(),
        label: if is_self { String::new() } else { id.into() },
        is_self,
        pin: (!is_self).then(|| "b".repeat(64)),
    };
    let (me, jana, mina) = (
        person("self", true),
        person("jana", false),
        person("mina", false),
    );
    let card = |owner: &PersonRef, state, author: &PersonRef, answered| {
        MessageAgentRequest::new(owner.clone(), state, author, answered).card
    };
    use AgentRequestCard as Card;
    use AgentRequestState as State;
    assert_eq!(card(&me, State::Waiting, &mina, false), Some(Card::Decide));
    assert_eq!(card(&jana, State::Waiting, &me, false), Some(Card::Waiting));
    assert_eq!(
        card(&mina, State::Waiting, &jana, false),
        Some(Card::Waiting)
    );
    assert_eq!(
        card(&jana, State::Approved, &me, false),
        Some(Card::Cooking)
    );
    assert_eq!(card(&jana, State::Approved, &me, true), None, "answered");
    assert_eq!(
        card(&me, State::Approved, &mina, false),
        None,
        "own agent's line"
    );
    assert_eq!(
        card(&jana, State::Unfinished, &mina, false),
        Some(Card::Unfinished)
    );
    assert_eq!(card(&me, State::Unfinished, &mina, false), None);
    assert_eq!(
        card(&me, State::Declined, &mina, false),
        Some(Card::Declined)
    );
    assert_eq!(card(&me, State::Steered, &jana, false), None);
}
