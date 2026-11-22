//! SCN-235 and SCN-252 with the test-only second provider: the neutral interfaces (run snapshots,
//! questions, answers, proposals, messages, the composer and the editing activity) carry another
//! provider unchanged, and a maintenance action it cannot perform is reported as unavailable.
use super::*;
use crate::agent::{
    AgentActionIntent, AgentAnswer, Capability, ModelRef, ProviderKind, scheduling::EditingOptions,
};
use crate::conversations::Actor;
use crate::preferences::InlineChatDefaults;
use crate::review::test_support::ProposalFixture;
use crate::{ChangeKind, Workbench};
use std::time::Instant;

fn fake_model() -> ModelRef {
    ModelRef {
        provider: ProviderKind::Fake,
        model_id: MODEL.into(),
    }
}

/// Settings whose default model is the fake's; the Codex executable does not exist.
fn configure_fake(app: &Workbench) {
    app.save_provider_program(
        crate::agent::ProviderKind::Codex,
        crate::agent::ProviderProgram {
            enabled: true,
            executable_path: Some(crate::test_support::absolute(
                "/missing/peer-spec-fake-provider-codex",
            )),
        },
    )
    .unwrap();
    app.configure_agent(InlineChatDefaults {
        model: fake_model(),
        reasoning_effort: "standard".into(),
    })
    .unwrap();
}

/// Polls the run snapshot, as an interface does after a `RunChanged` notice, until `ready`.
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

/// SCN-235: a second provider streams an answer, asks a question and proposes a change through
/// the same provider-neutral types and notices, and its models appear in the same selector.
#[test]
fn a_second_provider_streams_asks_and_proposes_through_the_neutral_types() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    configure_fake(&app);

    // One selector: the setup lists the fake's model beside Codex discovery (unavailable here),
    // and the composer selects and accepts it without starting anything.
    let setup = app.discover_agent().unwrap();
    assert!(setup.models.iter().any(|model| model.is(&fake_model())));
    let composer = app.composer_state(&fixture.conversation_id).unwrap();
    assert_eq!(composer.selection.unwrap().model, fake_model());
    assert_eq!(composer.send_unavailable, None);

    let cursor = app.latest_change_sequence();
    let trigger = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let run = app
        .begin_agent_action(
            &fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            app.read_conversation(&fixture.conversation_id)
                .unwrap()
                .message_version,
            &trigger.id,
            AgentActionIntent::RequestEdit,
            None,
        )
        .unwrap();
    assert_eq!(run.requested_model, fake_model());

    // The streamed answer and the question arrive in the run snapshot and its draft.
    let waiting = await_run(&app, &run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    assert!(waiting.provisional_text.starts_with(STREAMED));
    assert_eq!(waiting.effective_model, Some(fake_model()));
    let request = waiting.question_request.clone().unwrap();
    assert_eq!(request.request_id, request_id(&run.run_id));
    assert_eq!(request.questions[0].id, QUESTION);
    let notices =
        crate::execution::tests::block_on(app.wait_for_changes(cursor, Duration::from_secs(5)))
            .unwrap();
    assert!(notices.iter().any(|notice| matches!(
        &notice.kind,
        ChangeKind::RunChanged { run_id, .. } if run_id == &run.run_id
    )));

    // The answer goes through the neutral draft and admission commands.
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
                answers: vec!["README".into()],
            }],
        )
        .unwrap();
    app.answer_agent_questions(&run.run_id, &request.request_id, draft.revision)
        .unwrap();

    let completed = await_run(&app, &run.run_id, |run| !run.status.is_active());
    assert_eq!(
        completed.status,
        AgentRunStatus::Completed,
        "{:?}",
        completed.error
    );
    assert_eq!(completed.provisional_text, "Fake answer for README");
    let answered = app
        .read_agent_question_draft(&run.run_id, &request.request_id)
        .unwrap();
    assert_eq!(answered.delivery, Some(AgentAnswerDelivery::Delivered));

    // The answer is a provider message attributed to the fake, and the proposal is reviewable.
    let message = app
        .list_messages(&fixture.conversation_id, 0)
        .unwrap()
        .into_iter()
        .last()
        .unwrap();
    assert_eq!(message.body, "Fake answer for README");
    assert_eq!(message.actor, "fake:fake-model");
    assert_eq!(
        message.author,
        Actor::Provider {
            provider: "fake".into(),
            model: MODEL.into()
        }
    );
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
    let proposal = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
    assert_eq!(
        proposal.rationale, "Fake answer for README",
        "derived from the answer"
    );
    assert!(proposal.applied_in_place);
    assert_eq!(proposal.affected_paths.len(), 1);
}

/// SCN-252: a Single worker whose provider cannot compact context shows Compact as unavailable
/// and refuses it; Fresh context remains available.
#[test]
fn compact_is_unavailable_for_a_provider_that_cannot_compact_and_fresh_remains() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let specification = fixture.specification_id.as_str();
    // No provider configured yet: availability is unknown, not assumed.
    assert_eq!(
        app.editing_activity(specification).unwrap().compact_context,
        None
    );

    configure_fake(&app);
    let activity = app.editing_activity(specification).unwrap();
    assert_eq!(activity.compact_context, Some(Capability::Unavailable));
    let refused = app
        .next_worker_context(specification, activity.revision, true)
        .unwrap_err();
    assert!(
        matches!(&refused, WorkbenchError::Unavailable(detail) if detail.contains("cannot compact")),
        "{refused:?}"
    );
    let fresh = app
        .next_worker_context(specification, activity.revision, false)
        .unwrap();
    assert_eq!(fresh.next_context_action.as_deref(), Some("Fresh"));

    // A Codex worker override makes Compact available again for this specification.
    let activity = app
        .save_specification_editing_options(
            specification,
            Some(EditingOptions {
                worker_model: Some(ModelRef::codex("worker-model")),
                worker_reasoning: Some("high".into()),
                ..fresh.options.clone()
            }),
            fresh.revision,
        )
        .unwrap();
    assert_eq!(activity.compact_context, Some(Capability::Available));
    let compact = app
        .next_worker_context(specification, activity.revision, true)
        .unwrap();
    assert_eq!(compact.next_context_action.as_deref(), Some("Compact"));
}
