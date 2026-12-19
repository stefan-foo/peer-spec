//! ACP turn fixtures against the scripted agent ([`super::fixture`]). They protect session
//! continuity, streaming, permissions and approvals, Stop, source review and steering.
use super::client;
use super::fixture::{FakeAgent, catalog, chunk, completed, script, with_efforts};
use crate::Cancellation;
use crate::agent::{
    Access, AgentActionIntent, AgentAnswer, AgentRunStatus, AgentSteeringStatus, ContextState,
    ProviderKind, ProviderProgram, steering,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[test]
fn streams_attributes_usage_and_resumes_without_reposting_history() {
    let provider = FakeAgent::new(script(completed("OpenCode answer.")));
    let first = provider.ask(AgentActionIntent::Answer);
    let first = provider.wait(&first.run_id, |run| !run.status.is_active());
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    let messages = provider
        .app
        .list_messages(&provider.fixture.conversation_id, 0)
        .unwrap();
    assert!(messages.iter().any(
        |message| message.actor == "opencode:anthropic/claude-sonnet-4-6"
            && message.body == "OpenCode answer."
    ));
    let usage = provider
        .app
        .context_usage(&provider.fixture.conversation_id)
        .unwrap();
    let ContextState::Reported(observation) = usage.state else {
        panic!("usage not reported");
    };
    assert_eq!(observation.footprint_tokens, 42);
    assert_eq!(observation.session_cost.unwrap().amount, "0.01234");
    let initialized = params_of(&provider, "initialize").len();
    let draft = provider
        .app
        .start_reply_draft(
            &provider.fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let draft = provider
        .app
        .save_draft(
            &draft.id,
            draft.revision,
            &draft.title,
            "Continue the discussion.",
        )
        .unwrap();
    provider
        .app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let second = provider.ask(AgentActionIntent::Answer);
    let second = provider.wait(&second.run_id, |run| !run.status.is_active());
    assert_eq!(
        second.status,
        AgentRunStatus::Completed,
        "{:?}",
        second.error
    );
    assert_eq!(params_of(&provider, "initialize").len(), initialized);
    assert!(params_of(&provider, "session/load").is_empty());
    assert_eq!(params_of(&provider, "session/prompt").len(), 2);
    provider
        .app
        .core
        .opencode_processes()
        .stop(&second.context_id);
    follow_up(&provider, "Resume after the process has ended.");
    assert_eq!(answered(&provider).status, AgentRunStatus::Completed);
    assert_eq!(params_of(&provider, "initialize").len(), initialized + 1);
    assert!(
        provider
            .frames()
            .iter()
            .any(|frame| frame["method"] == "session/load"
                && frame["params"]["sessionId"] == "oc-session")
    );
    assert!(
        !provider
            .app
            .list_messages(&provider.fixture.conversation_id, 0)
            .unwrap()
            .iter()
            .any(|m| m.body.contains("Old history") || m.body.contains("Wrong session"))
    );
}

#[test]
fn refuses_unconfirmed_effort_before_sending_a_prompt() {
    let mut script = with_efforts(script(completed("Must not be sent.")));
    script["rules"].as_array_mut().unwrap().insert(
        0,
        json!({
            "method":"session/set_config_option",
            "when":[{"pointer":"/params/configId","equals":"effort"}],
            "steps":[{"respond":{"configOptions":[{"id":"effort","currentValue":"low"}]}}]
        }),
    );
    let provider = FakeAgent::new(script);
    let run = provider.ask(AgentActionIntent::Answer);
    let run = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(run.status, AgentRunStatus::Failed);
    assert!(
        !provider
            .frames()
            .iter()
            .any(|frame| frame["method"] == "session/prompt")
    );
}

#[test]
fn retains_reported_thinking_separately_from_the_answer() {
    let mut prompt = completed("The answer.");
    let steps = prompt.as_array_mut().unwrap();
    for text in ["Inspect the source. ", "Check the result."]
        .into_iter()
        .rev()
    {
        steps.insert(0, json!({"emit":{"method":"session/update","params":{
            "sessionId":"oc-session","update":{"sessionUpdate":"agent_thought_chunk","messageId":"part-1","content":{"type":"text","text":text}}
        }}}));
    }
    let provider = FakeAgent::new(script(prompt));
    let run = provider.ask(AgentActionIntent::Answer);
    let run = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let steps = provider.app.run_work_steps(&run.run_id).unwrap().unwrap();
    let thought = steps
        .iter()
        .find(|step| step.kind == crate::agent::work_steps::RunWorkStepKind::ReasoningSummary)
        .unwrap();
    assert_eq!(
        thought.detail.as_deref(),
        Some("Inspect the source. Check the result.")
    );
    assert!(
        thought.ended_at.is_some(),
        "the answer that followed ended the thought"
    );
    let messages = provider
        .app
        .list_messages(&provider.fixture.conversation_id, 0)
        .unwrap();
    assert!(messages.iter().any(|message| message.body == "The answer."));
    assert!(
        !messages
            .iter()
            .any(|message| message.body.contains("Inspect the source"))
    );
}

#[test]
fn sends_explicit_selected_skill_instructions_and_captured_resource_paths() {
    let provider = FakeAgent::new(script(completed("Skill request completed.")));
    let package = provider
        .fixture
        .root
        .join("spec/.agents/skills/open-code-test");
    std::fs::create_dir_all(package.join("references")).unwrap();
    std::fs::write(package.join("SKILL.md"), "---\nname: open-code-test\ndescription: Test selected instructions\n---\nFollow the selected rule and read references/rules.md.\n").unwrap();
    std::fs::write(package.join("references/rules.md"), "Selected reference").unwrap();
    // OpenCode's catalog is its skill folders; Codex is not involved.
    provider
        .app
        .save_provider_program(
            ProviderKind::Codex,
            ProviderProgram {
                enabled: false,
                executable_path: None,
            },
        )
        .unwrap();
    let owner =
        crate::conversations::DiscussionOwner::specification(&provider.fixture.specification_id);
    let catalog = provider
        .app
        .discover_skills(&owner, Some(ProviderKind::OpenCode), &Cancellation::new())
        .unwrap();
    let skill = catalog
        .skills
        .iter()
        .find(|skill| skill.name == "open-code-test")
        .unwrap();
    // The typed name becomes the same pinned selection the list inserts; an unknown one stays.
    let body = provider
        .app
        .prepare_skill_mentions(
            &owner,
            Some(ProviderKind::OpenCode),
            "Use $open-code-test for this request, not $unknown-skill.",
            &Cancellation::new(),
        )
        .unwrap();
    assert_eq!(
        body,
        format!(
            "Use {} for this request, not $unknown-skill.",
            skill.mention
        )
    );
    let draft = provider
        .app
        .start_reply_draft(
            &provider.fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let draft = provider
        .app
        .save_draft(&draft.id, draft.revision, &draft.title, &body)
        .unwrap();
    provider
        .app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let run = provider.ask(AgentActionIntent::Answer);
    let run = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let frames = provider.frames();
    let prompt = frames
        .iter()
        .find(|frame| frame["method"] == "session/prompt")
        .unwrap()["params"]["prompt"][0]["text"]
        .as_str()
        .unwrap();
    assert!(prompt.contains("Follow the selected rule and read references/rules.md."));
    let selected = prompt
        .split_once("Commands follow PeerSpec's approval settings.\n")
        .unwrap()
        .1;
    let selected: Value = serde_json::Deserializer::from_str(selected)
        .into_iter()
        .next()
        .unwrap()
        .unwrap();
    let captured = PathBuf::from(selected[0]["package_directory"].as_str().unwrap());
    assert_ne!(captured, package);
    assert_eq!(
        std::fs::read_to_string(captured.join("references/rules.md")).unwrap(),
        "Selected reference"
    );
}

#[test]
fn waits_for_command_approval_and_only_allows_once() {
    for label in ["Allow", "Deny"] {
        let marker =
            std::env::temp_dir().join(format!("peer-opencode-approved-{}", uuid::Uuid::new_v4()));
        let mut script = script(json!([
            {"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Command considered."}}}}},
            {"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"tool_call","toolCallId":"shell","kind":"execute","status":"in_progress","title":"git status","rawInput":{"command":"git status","cwd":"/workspace"}}}}},
            {"emit":{"id":"foreign","method":"session/request_permission","params":{"sessionId":"other-session", "toolCall":{"toolCallId":"shell","kind":"edit"}}}},
            {"emit":{"id":"directory","method":"session/request_permission","params":{"sessionId":"oc-session", "toolCall":{"toolCallId":"shell","kind":"other","locations":[{"path":"${cwd}"}],"rawInput":{"directories":["${cwd}"]}},"options":[{"optionId":"directory-once","kind":"allow_once"},{"optionId":"directory-always","kind":"allow_always"}]}}}
        ]));
        script["rules"].as_array_mut().unwrap().extend([
            json!({"reply":true,"id":"foreign","when":[{"pointer":"/result/outcome/outcome","equals":"cancelled"}],"steps":[]}),
            json!({"reply":true,"id":"directory","when":[{"pointer":"/result/outcome/optionId","equals":"directory-once"}],"steps":[
                {"emit":{"id":"permission","method":"session/request_permission","params":{"sessionId":"oc-session", "toolCall":{"toolCallId":"shell","kind":"execute","rawInput":{}},"options":[{"optionId":"once","kind":"allow_once"},{"optionId":"always","kind":"allow_always"},{"optionId":"reject","kind":"reject_once"}]}}}
            ]}),
            json!({"reply":true,"id":"permission","when":[{"pointer":"/result/outcome/optionId","equals":"once"}],"steps":[{"touch":marker},{"emit":{"id":5,"result":{"stopReason":"end_turn"}}}]}),
            json!({"reply":true,"id":"permission","steps":[{"emit":{"id":5,"result":{"stopReason":"end_turn"}}}]})
        ]);
        let provider = FakeAgent::new(script);
        let run = provider.ask(AgentActionIntent::Answer);
        let waiting = provider.wait(&run.run_id, |run| {
            run.status == AgentRunStatus::WaitingForAnswers
        });
        assert!(!marker.exists(), "no command before consent");
        let request = waiting.question_request.unwrap();
        assert!(
            request
                .approval
                .unwrap()
                .reason
                .unwrap()
                .contains("without an OS sandbox")
        );
        let draft = provider
            .app
            .save_agent_question_draft(
                &run.run_id,
                &request.request_id,
                0,
                vec![AgentAnswer {
                    question_id: "approval".into(),
                    answers: vec![label.into()],
                }],
            )
            .unwrap();
        provider
            .app
            .answer_agent_questions(&run.run_id, &request.request_id, draft.revision)
            .unwrap();
        let finished = provider.wait(&run.run_id, |run| !run.status.is_active());
        assert_eq!(
            finished.status,
            AgentRunStatus::Completed,
            "{:?}",
            finished.error
        );
        assert_eq!(marker.exists(), label == "Allow");
        let reply = provider
            .frames()
            .into_iter()
            .find(|frame| frame["id"] == "permission" && frame.get("result").is_some())
            .unwrap();
        assert_eq!(
            reply["result"]["outcome"]["optionId"],
            if label == "Allow" { "once" } else { "reject" }
        );
        if marker.exists() {
            std::fs::remove_file(marker).unwrap();
        }
    }
}

#[test]
fn full_access_allows_commands_without_asking() {
    let marker = std::env::temp_dir().join(format!(
        "peer-opencode-full-access-{}",
        uuid::Uuid::new_v4()
    ));
    let mut script = script(json!([
        {"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"tool_call","toolCallId":"shell","kind":"execute","status":"in_progress","title":"git status","rawInput":{"command":"git status"}}}}},
        {"emit":{"id":"permission","method":"session/request_permission","params":{"sessionId":"oc-session", "toolCall":{"toolCallId":"shell","kind":"execute","rawInput":{}},"options":[{"optionId":"once","kind":"allow_once"},{"optionId":"reject","kind":"reject_once"}]}}}
    ]));
    script["rules"].as_array_mut().unwrap().push(
        json!({"reply":true,"id":"permission","when":[{"pointer":"/result/outcome/optionId","equals":"once"}],"steps":[{"touch":marker},{"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Status read."}}}}},{"emit":{"id":5,"result":{"stopReason":"end_turn"}}}]}),
    );
    let provider = FakeAgent::new(script);
    provider.app.save_default_access(Access::FULL).unwrap();
    let run = provider.ask(AgentActionIntent::Answer);
    let finished = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    assert!(
        marker.exists(),
        "the command was allowed without a question"
    );
    assert!(
        provider
            .app
            .list_agent_question_drafts(&run.run_id)
            .unwrap()
            .is_empty()
    );
    std::fs::remove_file(marker).unwrap();
}

/// SPEC-035 D3: "Allow for this discussion" allows the command and sets the discussion's
/// allowance, which the turn's next command reads when it arrives.
#[test]
fn allow_for_this_discussion_allows_the_rest_of_the_discussions_commands() {
    let permission = |id: &str| json!({"emit":{"id":id,"method":"session/request_permission","params":{"sessionId":"oc-session", "toolCall":{"toolCallId":id,"kind":"execute","rawInput":{"command":"git status"}},"options":[{"optionId":"once","kind":"allow_once"},{"optionId":"reject","kind":"reject_once"}]}}});
    let mut script = script(json!([permission("first")]));
    script["rules"].as_array_mut().unwrap().extend([
        json!({"reply":true,"id":"first","when":[{"pointer":"/result/outcome/optionId","equals":"once"}],"steps":[permission("second")]}),
        json!({"reply":true,"id":"second","when":[{"pointer":"/result/outcome/optionId","equals":"once"}],"steps":[{"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Both ran."}}}}},{"emit":{"id":5,"result":{"stopReason":"end_turn"}}}]}),
    ]);
    let provider = FakeAgent::new(script);
    let run = provider.ask(AgentActionIntent::Answer);
    let waiting = provider.wait(&run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let request = waiting.question_request.unwrap();
    let draft = provider
        .app
        .save_agent_question_draft(
            &run.run_id,
            &request.request_id,
            0,
            vec![AgentAnswer {
                question_id: "approval".into(),
                answers: vec!["Allow for this discussion".into()],
            }],
        )
        .unwrap();
    provider
        .app
        .answer_agent_questions(&run.run_id, &request.request_id, draft.revision)
        .unwrap();
    let finished = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    assert!(
        crate::conversations::preferences::for_conversation(
            &provider.app.writer().unwrap().store.connection,
            &run.conversation_id
        )
        .unwrap()
        .commands_allowed
    );
    assert_eq!(
        provider
            .app
            .list_agent_question_drafts(&run.run_id)
            .unwrap()
            .len(),
        1,
        "the second command was allowed without a question"
    );
}

/// Correlate a permission request with its tool's reported locations. In-place edits to the
/// specification are authorized. A protected path or a write without a target is refused.
#[test]
fn permissions_use_correlated_tool_paths_and_refuse_protected_or_unknown_writes() {
    let provider = FakeAgent::new(script(json!([])));
    let canonical = provider.fixture.root.join("spec/README.md");
    let before = std::fs::read(&canonical).unwrap();
    let mut prompt = completed("Permissions checked.")
        .as_array()
        .unwrap()
        .clone();
    let mut checks = Vec::new();
    for (id, kind, locations) in [
        ("read", "read", json!([{"path":"${cwd}/README.md"}])),
        ("write", "edit", json!([{"path":canonical}])),
        (
            "protected",
            "edit",
            json!([{"path":provider.app.core.directory().join("protected.md")}]),
        ),
        ("unknown", "edit", json!([])),
    ] {
        checks.extend([
            json!({"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"tool_call","toolCallId":id,"kind":kind,"status":"in_progress","title":"file tool","locations":locations,"rawInput":{}}}}}),
            json!({"emit":{"id":id,"method":"session/request_permission","params":{"sessionId":"oc-session","toolCall":{"toolCallId":id,"kind":kind,"locations":[],"rawInput":{}},"options":[{"optionId":"once","kind":"allow_once"}]}}}),
            json!({"read":true}),
        ]);
    }
    checks.append(&mut prompt);
    let mut checked = script(json!(checks));
    checked["requests"] = json!(provider.requests);
    crate::test_support::fake_provider::write_script(&provider.executable, &checked);
    let run = provider.ask(AgentActionIntent::Answer);
    let finished = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    let frames = provider.frames();
    let outcome = |id: &str| {
        &frames
            .iter()
            .find(|frame| frame["id"] == id && frame.get("result").is_some())
            .unwrap()["result"]["outcome"]
    };
    for id in ["read", "write"] {
        assert_eq!(outcome(id)["optionId"], "once", "{id}");
    }
    for id in ["protected", "unknown"] {
        assert_eq!(outcome(id)["outcome"], "cancelled", "{id}");
    }
    assert_eq!(std::fs::read(&canonical).unwrap(), before);
}

#[test]
fn stop_cancels_and_incomplete_prompt_cannot_resume() {
    // Every turn launches a fresh fake process, even when it reuses the same working directory.
    let mut stalling = script(json!([{"stall":true}]));
    stalling["rules"][1]["steps"][0]["respond"]["sessionId"] = json!("oc-session ${pid}");
    let provider = FakeAgent::new(stalling);
    let run = provider.ask(AgentActionIntent::Answer);
    provider.wait(&run.run_id, |run| {
        run.status == AgentRunStatus::Running
            && provider
                .frames()
                .iter()
                .any(|frame| frame["method"] == "session/prompt")
    });
    provider.app.stop_agent(&run.run_id).unwrap();
    let stopped = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(stopped.status, AgentRunStatus::Stopped);
    assert!(
        provider
            .frames()
            .iter()
            .any(|frame| frame["method"] == "session/prompt")
    );
    // The uncertain prompt is never acknowledged: the next request replaces the fenced context
    // on its own, without a notice, instead of being refused.
    let next = provider.ask(AgentActionIntent::Answer);
    let next = provider.wait(&next.run_id, |run| {
        !run.status.is_active()
            || (run.status == AgentRunStatus::Running
                && provider
                    .frames()
                    .iter()
                    .filter(|frame| frame["method"] == "session/prompt")
                    .count()
                    >= 2)
    });
    assert_eq!(next.status, AgentRunStatus::Running, "{:?}", next.error);
    assert_ne!(next.context_id, run.context_id);
    assert!(!next.context_refused);
    let notices: Vec<String> = provider
        .app
        .run_work_steps(&next.run_id)
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .filter(|step| step.kind == crate::agent::RunWorkStepKind::Notice)
        .map(|step| step.label)
        .collect();
    assert!(notices.is_empty(), "{notices:?}");
    provider.app.stop_agent(&next.run_id).unwrap();
    provider.wait(&next.run_id, |run| !run.status.is_active());
}

#[test]
fn edits_to_the_specification_are_recorded_as_undoable_in_place_changes() {
    let mut prompt = completed("Updated the specification.");
    let after = "# Updated\nRecorded in place.\n";
    prompt.as_array_mut().unwrap().insert(
        0,
        json!({"write":{"path":"${cwd}/README.md","contents":after}}),
    );
    let provider = FakeAgent::new(script(prompt));
    let path = provider.fixture.root.join("spec/README.md");
    let before = std::fs::read(&path).unwrap();
    let run = provider.ask(AgentActionIntent::RequestEdit);
    let finished = settled(&provider, &run.run_id);
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    assert_eq!(std::fs::read(&path).unwrap(), after.as_bytes());
    let proposal = provider
        .app
        .agent_run_proposal(&run.run_id)
        .unwrap()
        .unwrap();
    assert!(proposal.applied_in_place);
    assert_eq!(proposal.affected_paths, ["README.md"]);
    let (_, entries) = provider
        .app
        .proposal_entries(&proposal.proposal_id)
        .unwrap();
    let entry = &entries[0];
    assert_eq!(
        entry.before_digest.as_deref(),
        Some(crate::files::digest(&before).as_str())
    );
    assert_eq!(
        entry.after_digest.as_deref(),
        Some(crate::files::digest(after.as_bytes()).as_str())
    );
}

/// A backend that is not signed in fails the turn as provider setup, never as a passing failure:
/// an agent that lists no model fails before any prompt, and a prompt refused with ACP's
/// `auth_required` fails with it.
#[test]
fn a_signed_out_backend_fails_the_turn_as_provider_setup() {
    let mut signed_out = script(completed("Must not be sent."));
    signed_out["rules"].as_array_mut().unwrap().insert(
        0,
        json!({"method":"session/new","steps":[{"respond":{"sessionId":"oc-session",
            "configOptions":[{"id":"model","type":"select","currentValue":"","options":[]}]}}]}),
    );
    let refused = script(json!([{"error":{"code":-32000,"message":"Authentication required"}}]));
    for (agent, prompted) in [(signed_out, false), (refused, true)] {
        let provider = FakeAgent::new(agent);
        let run = provider.ask(AgentActionIntent::Answer);
        let run = provider.wait(&run.run_id, |run| !run.status.is_active());
        assert_eq!(run.status, AgentRunStatus::Failed);
        assert_eq!(
            run.failure_kind,
            Some(crate::agent::RunFailureKind::ProviderSetup),
            "{:?}",
            run.error
        );
        assert!(run.error.unwrap().contains("Settings → Providers"));
        assert_eq!(
            provider
                .frames()
                .iter()
                .any(|frame| frame["method"] == "session/prompt"),
            prompted
        );
    }
}

#[test]
fn model_catalog_rejects_missing_and_duplicate_models() {
    let provider = ProviderKind::OpenCode;
    assert!(client::model_options(provider, &json!({})).is_err());
    let mut duplicate = catalog();
    duplicate["configOptions"][0]["options"]
        .as_array_mut()
        .unwrap()
        .push(json!({"value":"anthropic/claude-sonnet-4-6","name":"Duplicate"}));
    assert!(client::model_options(provider, &duplicate).is_err());
}

/// A scripted agent whose first prompt runs `steps`; once `marker` exists (the first prompt's
/// steps touch it), a later turn's prompt completes at once.
fn steering_script(marker: &Path, steps: Value) -> Value {
    let mut steps = steps.as_array().unwrap().clone();
    steps.insert(0, json!({"touch":marker}));
    let mut script = script(json!(steps));
    script["rules"].as_array_mut().unwrap().insert(
        0,
        json!({"method":"session/prompt","when":[{"exists":marker}],"steps":completed("Next turn.")}),
    );
    script
}

/// Starts an Answer turn and waits until its prompt reached the agent while it runs.
fn running_turn(provider: &FakeAgent) -> String {
    let run = provider.ask(AgentActionIntent::Answer);
    provider.wait(&run.run_id, |run| {
        run.status == AgentRunStatus::Running
            && provider
                .frames()
                .iter()
                .any(|frame| frame["method"] == "session/prompt")
    });
    run.run_id
}

fn prompts(provider: &FakeAgent) -> Vec<Value> {
    provider
        .frames()
        .into_iter()
        .filter(|frame| frame["method"] == "session/prompt")
        .collect()
}

fn wait_for_steering(
    provider: &FakeAgent,
    request: &str,
    status: AgentSteeringStatus,
) -> crate::agent::AgentSteering {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let receipt = provider.app.agent_steering(request).unwrap().unwrap();
        if receipt.status == status {
            return receipt;
        }
        assert!(
            Instant::now() < deadline,
            "steering not reached: {receipt:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A steer sent mid-turn is a second `session/prompt` on the session. The turn waits for both
/// responses (the primary answers first here), combines their chunks, and the steer's own
/// `end_turn` response delivers it: the follow-up is posted into the discussion.
#[test]
fn steer_mid_turn_is_delivered_by_its_end_turn_response() {
    let shot = crate::agent::capture::attachments::tests::png(64, 64);
    let marker = std::env::temp_dir().join(format!("peer-acp-steer-{}", uuid::Uuid::new_v4()));
    let provider = FakeAgent::new(with_image_prompts(
        steering_script(
            &marker,
            json!([
                chunk("First. "),
                {"read":"frame"},
                chunk("Steered."),
                {"emit":{"id":5,"result":{"stopReason":"end_turn"}}},
                {"respond":{"stopReason":"end_turn"}}
            ]),
        ),
        true,
    ));
    let run_id = running_turn(&provider);
    let request = uuid::Uuid::new_v4().to_string();
    let receipt = provider
        .app
        .steer_attached_text(
            &run_id,
            &request,
            "Also check the README.",
            &[("shot.png", &shot), ("notes.md", b"# Notes")],
        )
        .unwrap();
    let finished = provider.wait(&run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    let delivered = provider.app.agent_steering(&request).unwrap().unwrap();
    assert_eq!(delivered.status, AgentSteeringStatus::Delivered);
    let prompts = prompts(&provider);
    assert_eq!(
        prompts[1]["params"]["prompt"][1],
        json!({"type":"image","mimeType":"image/png","data":crate::agent::providers::base64::encode(&shot)})
    );
    assert!(
        prompts[1]["params"]["prompt"][0]["text"]
            .as_str()
            .unwrap()
            .contains("2-notes.md")
    );
    assert_eq!(prompts[1]["params"]["sessionId"], "oc-session");
    assert!(
        prompts[1]["params"]["prompt"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Also check the README.")
    );
    let messages = provider
        .app
        .list_messages(&provider.fixture.conversation_id, 0)
        .unwrap();
    assert!(
        messages
            .iter()
            .any(|message| message.id == receipt.message_id
                && message.body == "Also check the README."
                && message.attachments.len() == 2)
    );
    assert!(
        messages
            .iter()
            .any(|message| message.body == "First. Steered.")
    );
    // The turn's acknowledgement at its end keeps the steered message on record, so the next
    // turn does not state it again.
    follow_up(&provider, "Anything else?");
    let next = answered(&provider);
    assert_eq!(next.status, AgentRunStatus::Completed, "{:?}", next.error);
    let text = prompt_texts(&provider).pop().unwrap();
    assert!(text.contains("Anything else?"), "{text}");
    assert!(!text.contains("Also check the README."), "{text}");
    drop(provider);
    std::fs::remove_file(marker).unwrap();
}

/// An ACP session has no instructions of its own: a context's first prompt starts with Peer
/// Spec's stable instructions and a continuing turn does not repeat them.
#[test]
fn the_first_prompt_of_a_context_carries_the_stable_instructions() {
    let provider = FakeAgent::new(script(completed("Answered.")));
    for body in ["First question", "Second question"] {
        follow_up(&provider, body);
        let run = answered(&provider);
        assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    }
    let texts = prompt_texts(&provider);
    assert_eq!(texts.len(), 2);
    assert!(
        texts[0].starts_with("<peerspec_instructions"),
        "{}",
        texts[0]
    );
    assert!(texts[0].contains(crate::agent::continuity::DEVELOPER_INSTRUCTIONS));
    assert!(!texts[1].contains("peerspec_instructions"), "{}", texts[1]);
}

#[test]
fn steering_an_image_to_a_session_without_image_support_is_definitely_unsent() {
    let provider = FakeAgent::new(script(
        json!([chunk("Working."), {"read":"frame"}, {"stall":true}]),
    ));
    let run_id = running_turn(&provider);
    let request = uuid::Uuid::new_v4().to_string();
    let shot = crate::agent::capture::attachments::tests::png(64, 64);
    let receipt = provider
        .app
        .steer_attached_text(&run_id, &request, "Look", &[("shot.png", &shot)])
        .unwrap();
    let rejected = wait_for_steering(&provider, &request, AgentSteeringStatus::Rejected);
    assert!(
        rejected
            .detail
            .as_deref()
            .unwrap()
            .contains("can't read images")
    );
    assert_eq!(
        prompts(&provider).len(),
        1,
        "only the original prompt reached the provider"
    );
    let messages = provider
        .app
        .list_messages(&provider.fixture.conversation_id, 0)
        .unwrap();
    assert!(
        !messages
            .iter()
            .any(|message| message.id == receipt.message_id)
    );
    let follow_ups = provider
        .app
        .list_follow_ups(&provider.fixture.conversation_id)
        .unwrap();
    assert_eq!(
        follow_ups.follow_ups[0].state,
        crate::agent::FollowUpState::Waiting
    );
    assert_eq!(follow_ups.follow_ups[0].attachments.len(), 1);
    provider.app.stop_agent(&run_id).unwrap();
    let stopped = provider.wait(&run_id, |run| !run.status.is_active());
    assert_eq!(stopped.status, AgentRunStatus::Stopped);
}

/// An error response to the steer prompt means the agent did not take it: the request is
/// `Rejected` (its follow-up waits again) and the turn completes with the primary answer.
#[test]
fn steer_refused_by_an_error_response_is_rejected() {
    let marker = std::env::temp_dir().join(format!("peer-acp-steer-{}", uuid::Uuid::new_v4()));
    let provider = FakeAgent::new(steering_script(
        &marker,
        json!([
            chunk("First."),
            {"read":"frame"},
            {"error":{"code":-32603,"message":"busy"}},
            {"emit":{"id":5,"result":{"stopReason":"end_turn"}}}
        ]),
    ));
    let run_id = running_turn(&provider);
    let request = uuid::Uuid::new_v4().to_string();
    provider
        .app
        .steer_text(&run_id, &request, "Try this instead.")
        .unwrap();
    let finished = provider.wait(&run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    let rejected = provider.app.agent_steering(&request).unwrap().unwrap();
    assert_eq!(rejected.status, AgentSteeringStatus::Rejected);
    assert_eq!(rejected.detail.as_deref(), Some(steering::RETURNED));
    assert!(
        provider
            .app
            .list_messages(&provider.fixture.conversation_id, 0)
            .unwrap()
            .iter()
            .any(|message| message.body == "First.")
    );
    drop(provider);
    std::fs::remove_file(marker).unwrap();
}

/// A turn that writes `text`, starts an `execute` tool call and asks to run it. After the allow
/// reply it behaves as OpenCode with a steer merged into its running loop: it touches `tool`,
/// reads the steer prompt, finishes the tool and answers both prompts only when the loop ends.
fn command_turn(text: &str, tool: &Path) -> Value {
    let mut script = script(json!([
        chunk(text),
        {"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"tool_call","toolCallId":"shell","kind":"execute","status":"in_progress","title":"sleep 8","rawInput":{"command":"sleep 8"}}}}},
        {"emit":{"id":"permission","method":"session/request_permission","params":{"sessionId":"oc-session","toolCall":{"toolCallId":"shell","kind":"execute","rawInput":{}},"options":[{"optionId":"once","kind":"allow_once"},{"optionId":"reject","kind":"reject_once"}]}}}
    ]));
    script["rules"].as_array_mut().unwrap().insert(
        0,
        json!({"reply":true,"id":"permission","when":[{"pointer":"/result/outcome/optionId","equals":"once"}],"steps":[
            {"touch":tool},
            {"read":"frame"},
            {"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"tool_call_update","toolCallId":"shell","status":"completed"}}}},
            chunk("Steered."),
            {"emit":{"id":5,"result":{"stopReason":"end_turn"}}},
            {"respond":{"stopReason":"end_turn"}}
        ]}),
    );
    script
}

/// Asserts the steered message `message_id` was posted and the answer is `text`.
fn posted(provider: &FakeAgent, message_id: &str, text: &str) {
    let messages = provider
        .app
        .list_messages(&provider.fixture.conversation_id, 0)
        .unwrap();
    assert!(messages.iter().any(|message| message.id == message_id));
    assert!(messages.iter().any(|message| message.body == text));
}

/// A steer sent while a command runs under Full access goes to the running loop, stays `Sending`
/// while the tool runs (OpenCode answers it only when its loop ends) and is `Delivered` with the
/// turn's completion: it does not stay sending after the turn.
#[test]
fn steer_while_a_tool_call_runs_settles_with_the_turn() {
    let tool = std::env::temp_dir().join(format!("peer-acp-tool-{}", uuid::Uuid::new_v4()));
    let provider = FakeAgent::new(command_turn("Running. ", &tool));
    provider.app.save_default_access(Access::FULL).unwrap();
    let run_id = running_turn(&provider);
    let deadline = Instant::now() + Duration::from_secs(30);
    while !tool.exists() {
        assert!(Instant::now() < deadline, "the command never started");
        std::thread::sleep(Duration::from_millis(10));
    }
    let request = uuid::Uuid::new_v4().to_string();
    let receipt = provider
        .app
        .steer_text(&run_id, &request, "Stop after the command.")
        .unwrap();
    let finished = provider.wait(&run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    let delivered = provider.app.agent_steering(&request).unwrap().unwrap();
    assert_eq!(delivered.status, AgentSteeringStatus::Delivered);
    // The text before the command is commentary; the answer is the last message (SPEC-034 D5).
    posted(&provider, &receipt.message_id, "Steered.");
    drop(provider);
    std::fs::remove_file(tool).unwrap();
}

/// A steer that reaches OpenCode just as its loop finishes: the original prompt answers first and
/// OpenCode runs the steer as a loop of its own, answering it later. The turn waits for that
/// answer, so the steer is `Delivered` and its reply is part of the turn's answer.
#[test]
fn steer_as_the_turn_ends_is_answered_by_its_own_loop() {
    let marker = std::env::temp_dir().join(format!("peer-acp-steer-{}", uuid::Uuid::new_v4()));
    let provider = FakeAgent::new(steering_script(
        &marker,
        json!([
            chunk("Done. "),
            {"read":"frame"},
            {"emit":{"id":5,"result":{"stopReason":"end_turn"}}},
            {"sleep_ms":500},
            chunk("Own loop."),
            {"respond":{"stopReason":"end_turn"}}
        ]),
    ));
    let run_id = running_turn(&provider);
    let request = uuid::Uuid::new_v4().to_string();
    let receipt = provider
        .app
        .steer_text(&run_id, &request, "One more thing.")
        .unwrap();
    let finished = provider.wait(&run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    let delivered = provider.app.agent_steering(&request).unwrap().unwrap();
    assert_eq!(delivered.status, AgentSteeringStatus::Delivered);
    posted(&provider, &receipt.message_id, "Done. Own loop.");
    drop(provider);
    std::fs::remove_file(marker).unwrap();
}

/// A steer written to the agent stays `Sending` until its response; a Stop before that cancels
/// the session and the terminal save makes it `Uncertain`, never delivered or re-sent.
#[test]
fn stop_with_a_steer_outstanding_leaves_it_uncertain() {
    let marker = std::env::temp_dir().join(format!("peer-acp-steer-{}", uuid::Uuid::new_v4()));
    let received = marker.with_extension("received");
    let provider = FakeAgent::new(steering_script(
        &marker,
        json!([
            chunk("Working."),
            {"read":"frame"},
            {"touch":received},
            {"read":true},
            {"stall":true}
        ]),
    ));
    let run_id = running_turn(&provider);
    let request = uuid::Uuid::new_v4().to_string();
    provider
        .app
        .steer_text(&run_id, &request, "Stop after this.")
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !received.exists() {
        assert!(
            Instant::now() < deadline,
            "the steer never reached the agent"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        provider
            .app
            .agent_steering(&request)
            .unwrap()
            .unwrap()
            .status,
        AgentSteeringStatus::Sending,
        "a written steer is not delivered without its response"
    );
    assert_eq!(
        provider
            .app
            .list_follow_ups(&provider.fixture.conversation_id)
            .unwrap()
            .follow_ups[0]
            .state,
        crate::agent::FollowUpState::Sent,
        "the follow-up shows it was sent and waits for the agent"
    );
    provider.app.stop_agent(&run_id).unwrap();
    let stopped = provider.wait(&run_id, |run| !run.status.is_active());
    assert_eq!(stopped.status, AgentRunStatus::Stopped);
    let uncertain = provider.app.agent_steering(&request).unwrap().unwrap();
    assert_eq!(uncertain.status, AgentSteeringStatus::Uncertain);
    assert_eq!(
        uncertain.detail.as_deref(),
        Some(steering::ENDED_UNCONFIRMED)
    );
    assert!(
        provider
            .frames()
            .iter()
            .any(|frame| frame["method"] == "session/cancel")
    );
    assert_eq!(prompts(&provider).len(), 2);
    drop(provider);
    std::fs::remove_file(marker).unwrap();
    std::fs::remove_file(received).unwrap();
}

/// OpenCode takes another prompt while an approval card waits for the person: a steer sent then
/// is delivered by its own `end_turn` response while the turn still waits for the approval, and
/// the turn completes once the approval is answered.
#[test]
fn steer_while_an_approval_waits_is_delivered() {
    let marker = std::env::temp_dir().join(format!("peer-acp-steer-{}", uuid::Uuid::new_v4()));
    let mut script = steering_script(
        &marker,
        json!([
            chunk("Checking. "),
            {"emit":{"id":"permission","method":"session/request_permission","params":{"sessionId":"oc-session","toolCall":{"toolCallId":"shell","kind":"execute","rawInput":{"command":"git status"}},"options":[{"optionId":"once","kind":"allow_once"},{"optionId":"reject","kind":"reject_once"}]}}}
        ]),
    );
    script["rules"].as_array_mut().unwrap().push(json!({
        "reply":true,"id":"permission","steps":[{"emit":{"id":5,"result":{"stopReason":"end_turn"}}}]
    }));
    let provider = FakeAgent::new(script);
    let run = provider.ask(AgentActionIntent::Answer);
    let waiting = provider.wait(&run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let request = uuid::Uuid::new_v4().to_string();
    provider
        .app
        .steer_text(&run.run_id, &request, "Also check the README.")
        .unwrap();
    wait_for_steering(&provider, &request, AgentSteeringStatus::Delivered);
    assert_eq!(
        provider.app.agent_run(&run.run_id).unwrap().status,
        AgentRunStatus::WaitingForAnswers,
        "the approval still waits for the person"
    );
    assert!(
        prompts(&provider)[1]["params"]["prompt"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Also check the README.")
    );
    let approval = waiting.question_request.unwrap();
    let draft = provider
        .app
        .save_agent_question_draft(
            &run.run_id,
            &approval.request_id,
            0,
            vec![AgentAnswer {
                question_id: "approval".into(),
                answers: vec!["Allow".into()],
            }],
        )
        .unwrap();
    provider
        .app
        .answer_agent_questions(&run.run_id, &approval.request_id, draft.revision)
        .unwrap();
    let finished = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    drop(provider);
    std::fs::remove_file(marker).unwrap();
}

/// A steer selecting a skill is refused explicitly instead of sending it without the skill:
/// nothing is sent to the agent and the follow-up waits for the next turn.
#[test]
fn steer_with_a_skill_selection_is_refused_before_sending() {
    let marker = std::env::temp_dir().join(format!("peer-acp-steer-{}", uuid::Uuid::new_v4()));
    let release = marker.with_extension("release");
    let provider = FakeAgent::new(steering_script(
        &marker,
        json!([
            chunk("First."),
            {"wait_file":release},
            {"respond":{"stopReason":"end_turn"}}
        ]),
    ));
    let run_id = running_turn(&provider);
    let request = uuid::Uuid::new_v4().to_string();
    let body = format!(
        "Use {} too.",
        crate::skill_mentions::encode(
            "review",
            &crate::test_support::absolute("/fixture/SKILL.md"),
            &"a".repeat(64),
        )
        .unwrap()
    );
    provider.app.steer_text(&run_id, &request, &body).unwrap();
    let rejected = wait_for_steering(&provider, &request, AgentSteeringStatus::Rejected);
    assert_eq!(
        rejected.detail.as_deref(),
        Some(
            "OpenCode can't take skill selections during a turn. The message will be sent after the turn."
        )
    );
    assert_eq!(prompts(&provider).len(), 1, "nothing was sent");
    std::fs::write(&release, b"").unwrap();
    let finished = provider.wait(&run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    drop(provider);
    std::fs::remove_file(marker).unwrap();
    std::fs::remove_file(release).unwrap();
}

/// `script` whose agent reports `image` as its `promptCapabilities.image`.
fn with_image_prompts(mut script: Value, image: bool) -> Value {
    let initialize = script["rules"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|rule| rule["method"] == "initialize")
        .unwrap();
    initialize["steps"][0]["respond"]["agentCapabilities"]["promptCapabilities"] =
        json!({"image": image});
    script
}

/// Attachments: `initialize`'s `promptCapabilities.image` decides the models' image support
/// (absent: ACP's default, `false`; unreadable: unknown), the composer reports it for the
/// selected model, and files are usable either way.
#[test]
fn the_agents_image_capability_becomes_the_models_attachment_support() {
    use crate::agent::InputSupport;
    for (script, images) in [
        (
            with_image_prompts(script(completed("Seen.")), true),
            InputSupport::Supported,
        ),
        (
            with_image_prompts(script(completed("Seen.")), false),
            InputSupport::Unsupported,
        ),
        (script(completed("Seen.")), InputSupport::Unsupported),
        (
            {
                let mut unreadable = script(completed("Seen."));
                unreadable["rules"][0]["steps"][0]["respond"]["agentCapabilities"]["promptCapabilities"] =
                    json!({"image": "yes"});
                unreadable
            },
            InputSupport::Unknown,
        ),
    ] {
        let provider = FakeAgent::new(script);
        // Before any discovery the composer only knows that files work.
        let before = provider
            .app
            .composer_state(&provider.fixture.conversation_id)
            .unwrap();
        assert_eq!(before.image_input, InputSupport::Unknown);
        let setup = provider.app.discover_agent().unwrap();
        let model = setup
            .models
            .iter()
            .find(|model| model.provider == ProviderKind::OpenCode)
            .unwrap();
        assert_eq!(model.image_input, images);
        let after = provider
            .app
            .composer_state(&provider.fixture.conversation_id)
            .unwrap();
        assert_eq!(after.image_input, images);
    }
}

/// A message of only attachments reaches an agent that takes images as an image block after the
/// text; a file that is not an image is only listed, by path, in the text.
#[test]
fn an_image_is_sent_as_a_block_and_a_file_is_listed_by_path() {
    use crate::agent::capture::attachments::tests::{png, post};
    let provider = FakeAgent::new(with_image_prompts(script(completed("Seen.")), true));
    let shot = png(640, 480);
    post(
        &provider.app,
        &provider.fixture,
        "",
        &[("shot.png", &shot), ("notes.md", b"# Notes")],
    );
    let run = provider.ask(AgentActionIntent::Answer);
    let run = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let prompt = prompts(&provider).remove(0)["params"]["prompt"].clone();
    let blocks = prompt.as_array().unwrap();
    assert_eq!(blocks.len(), 2, "{prompt}");
    assert_eq!(blocks[0]["type"], "text");
    let text = blocks[0]["text"].as_str().unwrap();
    assert!(text.contains("peerspec_attachments"), "{text}");
    assert!(text.contains("notes.md"), "{text}");
    assert!(text.contains("2-notes.md"), "{text}");
    assert_eq!(
        blocks[1],
        json!({"type":"image","mimeType":"image/png",
            "data":crate::agent::providers::base64::encode(&shot)})
    );
}

/// An agent that does not take images refuses the turn before any prompt, so no image is lost
/// silently.
#[test]
fn an_agent_without_image_prompts_refuses_a_turn_with_an_image() {
    use crate::agent::capture::attachments::tests::{png, post};
    let provider = FakeAgent::new(script(completed("Must not be sent.")));
    post(
        &provider.app,
        &provider.fixture,
        "What is this?",
        &[("shot.png", &png(64, 64))],
    );
    let run = provider.ask(AgentActionIntent::Answer);
    let run = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(run.status, AgentRunStatus::Failed);
    assert!(
        run.error
            .as_deref()
            .unwrap_or_default()
            .contains("can't read images"),
        "{:?}",
        run.error
    );
    assert!(prompts(&provider).is_empty());
}

/// An image-capable agent receives only explicitly attached images as image blocks. Generated
/// design pictures are optional files, and the next turn does not repeat their request entry.
#[test]
fn a_design_picture_is_optional_for_an_agent_that_takes_images() {
    use crate::agent::capture::attachments::tests::{design_entry, png, post, post_design_request};
    let provider = FakeAgent::new(with_image_prompts(script(completed("Seen.")), true));
    let picture = png(393, 852);
    let own = png(320, 200);
    post_design_request(
        &provider.app,
        &provider.fixture,
        &[("own.png", &own)],
        &picture,
    );
    let run = provider.ask(AgentActionIntent::Answer);
    let run = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let prompt = prompts(&provider).remove(0)["params"]["prompt"].clone();
    let blocks = prompt.as_array().unwrap();
    assert_eq!(blocks.len(), 2, "{prompt}");
    assert_eq!(
        blocks[1],
        json!({"type":"image","mimeType":"image/png",
            "data":crate::agent::providers::base64::encode(&own)})
    );
    let entry = design_entry(blocks[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(entry["images"][0]["given_as_image"], false);
    assert!(
        entry["images"][0]["path"]
            .as_str()
            .unwrap()
            .ends_with("2-screen-1.png")
    );

    post(&provider.app, &provider.fixture, "Now smaller", &[]);
    let next = provider.ask(AgentActionIntent::Answer);
    let next = provider.wait(&next.run_id, |run| !run.status.is_active());
    assert_eq!(next.status, AgentRunStatus::Completed, "{:?}", next.error);
    let prompt = prompts(&provider).remove(1)["params"]["prompt"].clone();
    let blocks = prompt.as_array().unwrap();
    assert_eq!(blocks.len(), 1, "{prompt}");
    assert!(design_entry(blocks[0]["text"].as_str().unwrap()).is_none());
}

/// SPEC-024 REQ-184.2, SCN-478: an agent without the image capability still runs a design
/// request: the picture is named by path in the request's entry, with the screens whose picture
/// is missing, and no image block is sent. The person's own image still refuses the turn.
#[test]
fn a_design_picture_is_named_by_path_for_an_agent_without_images() {
    use crate::agent::capture::attachments::tests::{
        NO_PICTURE, PICTURED_SCREEN, design_entry, png, post_design_request,
    };
    let provider = FakeAgent::new(with_image_prompts(script(completed("Read.")), false));
    post_design_request(&provider.app, &provider.fixture, &[], &png(393, 852));
    let run = provider.ask(AgentActionIntent::Answer);
    let run = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let prompt = prompts(&provider).remove(0)["params"]["prompt"].clone();
    let blocks = prompt.as_array().unwrap();
    assert_eq!(blocks.len(), 1, "{prompt}");
    let entry = design_entry(blocks[0]["text"].as_str().unwrap()).unwrap();
    let image = &entry["images"][0];
    assert_eq!(image["given_as_image"], false);
    assert_eq!(image["screen"], PICTURED_SCREEN);
    let path = PathBuf::from(image["path"].as_str().unwrap());
    assert!(path.ends_with("1-screen-1.png"), "{path:?}");
    assert_eq!(entry["missing_pictures"], json!([NO_PICTURE]));

    let mixed = FakeAgent::new(with_image_prompts(
        script(completed("Must not be sent.")),
        false,
    ));
    post_design_request(
        &mixed.app,
        &mixed.fixture,
        &[("own.png", &png(64, 64))],
        &png(393, 852),
    );
    let run = mixed.ask(AgentActionIntent::Answer);
    let run = mixed.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(run.status, AgentRunStatus::Failed);
    assert!(
        run.error
            .as_deref()
            .unwrap_or_default()
            .contains("can't read images"),
        "{:?}",
        run.error
    );
    assert!(prompts(&mixed).is_empty());
}

/// Posts a follow-up so that the next Ask is a new turn of the same context.
fn follow_up(provider: &FakeAgent, text: &str) {
    let draft = provider
        .app
        .start_reply_draft(
            &provider.fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let draft = provider
        .app
        .save_draft(&draft.id, draft.revision, &draft.title, text)
        .unwrap();
    provider
        .app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
}

/// Runs one Ask and waits for its worker to finish recording any in-place change.
fn answered(provider: &FakeAgent) -> crate::agent::AgentRun {
    let run = provider.ask(AgentActionIntent::Answer);
    settled(provider, &run.run_id)
}

fn settled(provider: &FakeAgent, run_id: &str) -> crate::agent::AgentRun {
    provider.wait(run_id, |run| {
        !run.status.is_active()
            && crate::execution::recover_lock(&provider.app.agents.active)
                .get(&run.run_id)
                .is_none_or(|active| active.worker.is_finished())
    })
}

/// The params of every frame of `method` the agent received.
fn params_of(provider: &FakeAgent, method: &str) -> Vec<Value> {
    provider
        .frames()
        .into_iter()
        .filter(|frame| frame["method"] == method)
        .map(|frame| frame["params"].clone())
        .collect()
}

/// The `session/new` params of this fixture's in-place specification turns, after checking every
/// other one (a model discovery, in a scratch folder) carries no MCP server.
fn turn_sessions(provider: &FakeAgent) -> Vec<Value> {
    let specification = crate::platform::canonicalize(&provider.fixture.root.join("spec")).unwrap();
    let (turns, discovery): (Vec<Value>, Vec<Value>) = params_of(provider, "session/new")
        .into_iter()
        .partition(|params| Path::new(params["cwd"].as_str().unwrap()) == specification);
    for params in discovery {
        assert_eq!(params["mcpServers"], json!([]), "{params}");
    }
    turns
}

/// The text of each prompt the agent received.
fn prompt_texts(provider: &FakeAgent) -> Vec<String> {
    params_of(provider, "session/prompt")
        .iter()
        .map(|params| params["prompt"][0]["text"].as_str().unwrap().to_owned())
        .collect()
}

/// The boundary the context recorded when it bound its session.
fn recorded_boundary(provider: &FakeAgent) -> Value {
    let boundary: String = provider
        .fixture
        .database()
        .query_row(
            "SELECT boundary FROM agent_continuity WHERE provider_thread_id='oc-session'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    serde_json::from_str(&boundary).unwrap()
}

/// PeerSpec's own tool server of a specification turn's context (SPEC-035 D7) as an ACP session
/// lists it: streamable HTTP on loopback with the context's bearer token.
fn assert_peer_spec_server(server: &Value) {
    assert_eq!(server["type"], "http", "{server}");
    assert_eq!(server["name"], "peerspec", "{server}");
    let url = server["url"].as_str().unwrap();
    assert!(
        url.starts_with("http://127.0.0.1:") && url.ends_with("/mcp"),
        "{url}"
    );
    assert_eq!(server["headers"][0]["name"], "Authorization", "{server}");
    assert_eq!(server["headers"][0]["value"], "Bearer [redacted]");
}

/// SPEC-031 no-extension invariant (ACP), with SPEC-035 D7: without an extension, `session/new`
/// and `session/load` carry only PeerSpec's own server, the same for the context's turns, the
/// boundary records only its name and no turn states extension notes.
#[test]
fn without_extensions_acp_sessions_carry_only_peer_specs_server() {
    let provider = FakeAgent::new(script(completed("OpenCode answer.")));
    let first = answered(&provider);
    assert_eq!(first.status, AgentRunStatus::Completed);
    provider
        .app
        .core
        .opencode_processes()
        .stop(&first.context_id);
    follow_up(&provider, "Continue.");
    assert_eq!(answered(&provider).status, AgentRunStatus::Completed);
    let new = turn_sessions(&provider);
    assert_eq!(new.len(), 1);
    let cwd = new[0]["cwd"].clone();
    let servers = new[0]["mcpServers"].clone();
    assert_eq!(servers.as_array().map(Vec::len), Some(1), "{servers}");
    assert_peer_spec_server(&servers[0]);
    assert_eq!(new[0], json!({"cwd": cwd, "mcpServers": servers}));
    assert_eq!(
        params_of(&provider, "session/load"),
        [json!({"sessionId": "oc-session", "cwd": cwd, "mcpServers": servers})]
    );
    let boundary = recorded_boundary(&provider);
    assert_eq!(
        boundary
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        [
            "contract",
            "denied_reads",
            "mcp_servers",
            "policy_version",
            "project_write_directory",
            "provider",
            "repository_root",
            "working_directory"
        ]
    );
    assert_eq!(boundary["mcp_servers"], json!(["peerspec"]));
    assert!(
        prompt_texts(&provider)
            .iter()
            .all(|text| !text.contains("peerspec_extensions"))
    );
}

/// Explicit command activation gives the context its extension's MCP server and instructions;
/// a follow-up retains those tools without repeating unchanged notes.
#[test]
fn an_extension_gives_acp_sessions_its_server_and_note_once() {
    let provider = FakeAgent::new(script(completed("OpenCode answer.")));
    let program = crate::plugins::test_support::install_program(
        &provider.app,
        &provider.folder,
        "flow",
        "Flow",
        ".demo.yaml",
    );
    follow_up(&provider, "/flow:design Create a model.");
    let first = answered(&provider);
    assert_eq!(first.status, AgentRunStatus::Completed);
    provider
        .app
        .core
        .opencode_processes()
        .stop(&first.context_id);
    follow_up(&provider, "Continue.");
    assert_eq!(answered(&provider).status, AgentRunStatus::Completed);
    let new = turn_sessions(&provider);
    let cwd = new[0]["cwd"].clone();
    // PeerSpec's own server comes first, then the extension's.
    let own = new[0]["mcpServers"][0].clone();
    assert_peer_spec_server(&own);
    let servers = json!([own, {"name": "peerspec-flow", "command": program, "args": ["mcp", "--root", cwd],
        "env": []}]);
    assert_eq!(new, [json!({"cwd": cwd, "mcpServers": servers})]);
    assert_eq!(
        params_of(&provider, "session/load")[0]["mcpServers"],
        servers
    );
    assert_eq!(
        recorded_boundary(&provider)["mcp_servers"],
        json!(["peerspec", "peerspec-flow"])
    );
    let prompts = prompt_texts(&provider);
    assert!(
        prompts[0].contains(
            "<peerspec_extensions kind=\"application\">\nExtensions active for this work:\nFlow: Flow note."
        ),
        "{}",
        prompts[0]
    );
    assert!(
        prompts[0].contains("<peerspec_extension_commands kind=\"application\">\nCommands invoked in the current human message:\n/flow:design:"),
        "{}",
        prompts[0]
    );
    assert!(
        !prompts[1].contains("peerspec_extensions")
            && !prompts[1].contains("peerspec_extension_commands"),
        "{}",
        prompts[1]
    );
}

/// Activating extension tools midway opens a replacement session with the local discussion,
/// then follow-ups resume that replacement.
#[test]
fn an_extension_command_restarts_the_acp_session_with_the_transcript() {
    let provider = FakeAgent::new(script(completed("OpenCode answer.")));
    assert_eq!(answered(&provider).status, AgentRunStatus::Completed);
    crate::plugins::test_support::install_program(
        &provider.app,
        &provider.folder,
        "flow",
        "Flow",
        ".demo.yaml",
    );
    follow_up(&provider, "/flow:design Design a model.");
    let activated = answered(&provider);
    assert_eq!(
        activated.status,
        AgentRunStatus::Completed,
        "{:?}",
        activated.error
    );
    assert!(params_of(&provider, "session/load").is_empty());
    assert_eq!(turn_sessions(&provider).len(), 2);
    let prompts = prompt_texts(&provider);
    assert!(prompts[1].contains("OpenCode answer."), "{}", prompts[1]);
    assert!(prompts[1].contains("Design a model."), "{}", prompts[1]);
    follow_up(&provider, "Continue with the model.");
    assert_eq!(answered(&provider).status, AgentRunStatus::Completed);
    assert!(params_of(&provider, "session/load").is_empty());
    assert_eq!(turn_sessions(&provider).len(), 2);
}

/// A message that begins with PeerSpec's `/design` or `/ask` reaches the agent with a lead-in
/// first, so OpenCode never reads it as one of its own commands, and with the person's words.
/// Both messages use one agent process without a separate discovery session.
#[test]
fn slash_messages_reach_the_model_through_one_agent_process() {
    let provider = FakeAgent::new(script(completed("Designed.")));
    let before = params_of(&provider, "initialize").len();
    for body in [
        "/design propose the look of the app",
        "/ask why is it slow?",
    ] {
        follow_up(&provider, body);
        let run = answered(&provider);
        assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
        assert_eq!(
            params_of(&provider, "initialize").len(),
            before + 1,
            "{body}"
        );
        let text = prompt_texts(&provider).pop().unwrap();
        assert!(!text.trim_start().starts_with('/'), "{text}");
        assert!(text.contains(body), "{text}");
    }
}

/// A prompt the agent answers `end_turn` without any text, work or usage (OpenCode ending a
/// prompt it read as one of its commands) fails the turn as no answer and is not counted as
/// received; the one automatic retry then sends the person's words again.
#[test]
fn a_turn_that_ends_without_output_is_not_acknowledged_and_is_retried_once() {
    // The retry opens a new context, so a real agent's second session has a new identity.
    let opened = std::env::temp_dir().join(format!("peer-acp-no-output-{}", uuid::Uuid::new_v4()));
    let mut agent = script(json!([{"respond":{"stopReason":"end_turn"}}]));
    let rules = agent["rules"].as_array_mut().unwrap();
    for rule in rules.iter_mut() {
        if rule["method"] == "session/new" {
            rule["steps"] = json!([{"touch":opened}, {"respond":catalog()}]);
        }
    }
    let mut second = catalog();
    second["sessionId"] = json!("oc-session-2");
    rules.insert(
        0,
        json!({"method":"session/new","when":[{"exists":opened}],"steps":[{"respond":second}]}),
    );
    let provider = FakeAgent::new(agent);
    follow_up(&provider, "Propose the look of the app");
    let first = answered(&provider);
    assert_eq!(first.status, AgentRunStatus::Failed);
    assert_eq!(
        first.failure_kind,
        Some(crate::agent::RunFailureKind::NoOutput)
    );
    assert!(
        first
            .error
            .as_deref()
            .unwrap()
            .contains("without answering"),
        "{:?}",
        first.error
    );
    let fenced: Option<String> = provider
        .fixture
        .database()
        .query_row(
            "SELECT pending_run_id FROM agent_continuity WHERE context_id=?1",
            [&first.context_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        fenced.as_deref(),
        Some(first.run_id.as_str()),
        "not acknowledged"
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    let retry = loop {
        let runs = provider
            .app
            .list_agent_runs(&provider.fixture.conversation_id)
            .unwrap();
        if let Some(retry) = runs
            .into_iter()
            .find(|run| run.run_id != first.run_id && run.run_id != provider.fixture.run_id)
            && !retry.status.is_active()
        {
            break retry;
        }
        assert!(Instant::now() < deadline, "no automatic retry ended");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(retry.status, AgentRunStatus::Failed);
    let prompts = prompt_texts(&provider);
    assert_eq!(prompts.len(), 2, "one automatic retry: {:?}", retry.error);
    let retried = prompts[1]
        .strip_prefix(&crate::agent::instructions::instructions_message())
        .expect("the retry's new context starts with the stable instructions");
    assert!(
        retried.starts_with("Propose the look of the app"),
        "{retried}"
    );
    let _ = std::fs::remove_file(opened);
}

/// A thinking chunk of reasoning part `part`.
fn thought(part: &str, text: &str) -> Value {
    json!({"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{
        "sessionUpdate":"agent_thought_chunk","messageId":part,"content":{"type":"text","text":text}}}}})
}

/// Each reasoning step of the run by its detail, with whether it has ended.
fn reasoning_steps(provider: &FakeAgent, run_id: &str) -> BTreeMap<String, bool> {
    provider
        .app
        .run_work_steps(run_id)
        .unwrap()
        .unwrap()
        .into_iter()
        .filter(|step| step.kind == crate::agent::work_steps::RunWorkStepKind::ReasoningSummary)
        .map(|step| (step.detail.unwrap_or_default(), step.ended_at.is_some()))
        .collect()
}

/// Asserts which reasoning steps have ended after `steps`, read while a command approval holds
/// the turn, so only the stream's order (not the turn's end) can have ended them. An ended step
/// is persisted at once; a still-open one only at the next periodic flush, so it is not read.
fn assert_ended_while_held(mut steps: Vec<Value>, ended: &[&str]) {
    steps.push(json!({"emit":{"id":"permission","method":"session/request_permission","params":{"sessionId":"oc-session","toolCall":{"toolCallId":"held","kind":"execute","rawInput":{"command":"git status"}},"options":[{"optionId":"once","kind":"allow_once"},{"optionId":"reject","kind":"reject_once"}]}}}));
    let provider = FakeAgent::new(script(json!(steps)));
    let run = provider.ask(AgentActionIntent::Answer);
    provider.wait(&run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let actual: Vec<String> = reasoning_steps(&provider, &run.run_id)
        .into_iter()
        .filter_map(|(detail, ended)| ended.then_some(detail))
        .collect();
    assert_eq!(actual, ended);
}

#[test]
fn a_thought_ends_when_the_answer_or_a_tool_call_follows() {
    assert_ended_while_held(
        vec![thought("part-1", "Plan."), chunk("Answering.")],
        &["Plan."],
    );
    assert_ended_while_held(
        vec![
            thought("part-1", "Plan."),
            json!({"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"tool_call","toolCallId":"shell","kind":"execute","status":"in_progress","title":"git status","rawInput":{"command":"git status"}}}}}),
        ],
        &["Plan."],
    );
}

/// SPEC-035 D7 (probe `mcp-probes.md`): OpenCode reports PeerSpec's look as the tool
/// `peerspec_look_at_design`, with the screen only in a later update; it is a "Viewed an image" step
/// labelled with that screen.
#[test]
fn peer_spec_looks_are_viewed_image_steps_named_by_their_screen() {
    let update = |update: Value| json!({"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":update}}});
    let mut prompt = completed("Looked.");
    let steps = prompt.as_array_mut().unwrap();
    for step in [
        update(json!({"sessionUpdate":"tool_call","toolCallId":"look","kind":"other","status":"pending",
            "title":"peerspec_look_at_design","rawInput":{}})),
        update(json!({"sessionUpdate":"tool_call_update","toolCallId":"look","status":"in_progress",
            "rawInput":{"screen":"designs/home.html"}})),
        update(json!({"sessionUpdate":"tool_call_update","toolCallId":"look","status":"completed"})),
    ]
    .into_iter()
    .rev()
    {
        steps.insert(0, step);
    }
    let provider = FakeAgent::new(script(prompt));
    let run = provider.ask(AgentActionIntent::Answer);
    let run = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let looks: Vec<_> = provider
        .app
        .run_work_steps(&run.run_id)
        .unwrap()
        .unwrap()
        .into_iter()
        .filter(|step| step.kind == crate::agent::work_steps::RunWorkStepKind::ViewedImage)
        .map(|step| (step.label, step.ended_at.is_some()))
        .collect();
    assert_eq!(looks, [("designs/home.html".to_owned(), true)]);
}

#[test]
fn a_thought_of_another_part_ends_the_previous_one() {
    // The open second part is not ended; the turn's end does that.
    assert_ended_while_held(
        vec![
            thought("part-1", "First. "),
            thought("part-1", "Still first."),
            thought("part-2", "Second."),
        ],
        &["First. Still first."],
    );
}

#[test]
fn the_end_of_the_turn_ends_the_open_thought_whatever_its_outcome() {
    for (stop_reason, status) in [
        ("end_turn", AgentRunStatus::Completed),
        ("cancelled", AgentRunStatus::Failed),
    ] {
        let provider = FakeAgent::new(script(json!([
            chunk("The answer."),
            thought("part-1", "Afterthought."),
            {"respond":{"stopReason":stop_reason}}
        ])));
        let run = provider.ask(AgentActionIntent::Answer);
        let finished = provider.wait(&run.run_id, |run| !run.status.is_active());
        assert_eq!(finished.status, status, "{:?}", finished.error);
        assert_eq!(
            reasoning_steps(&provider, &run.run_id),
            BTreeMap::from([("Afterthought.".into(), true)])
        );
    }
}

/// Runs one turn with `access`, with `denied` added to the denied reads, whose agent asks in order
/// for each `(id, kind, path)` file permission and then answers; returns each response's outcome.
fn file_permissions(
    access: Access,
    denied: &[&Path],
    requests: &[(&str, &str, &Path)],
) -> BTreeMap<String, Value> {
    let mut steps = Vec::new();
    for (id, kind, path) in requests {
        steps.extend([
            json!({"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"tool_call","toolCallId":id,"kind":kind,"status":"pending","title":"file tool","locations":[{"path":path}],"rawInput":{}}}}}),
            json!({"emit":{"id":id,"method":"session/request_permission","params":{"sessionId":"oc-session","toolCall":{"toolCallId":id,"kind":kind,"locations":[],"rawInput":{}},"options":[{"optionId":"once","kind":"allow_once"},{"optionId":"reject","kind":"reject_once"}]}}}),
            json!({"read":true}),
        ]);
    }
    steps.extend(completed("Files checked.").as_array().unwrap().clone());
    let provider = FakeAgent::new(script(json!(steps)));
    std::fs::write(
        provider.app.data_directory().join("containment.json"),
        serde_json::to_vec(&json!({"version":1,"denied_reads":denied})).unwrap(),
    )
    .unwrap();
    provider.app.save_default_access(access).unwrap();
    let run = provider.ask(AgentActionIntent::Answer);
    let finished = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    provider
        .frames()
        .into_iter()
        .filter(|frame| frame.get("result").is_some())
        .filter_map(|frame| {
            let id = frame["id"].as_str()?.to_owned();
            requests
                .iter()
                .any(|(request, ..)| *request == id)
                .then(|| (id, frame["result"]["outcome"].clone()))
        })
        .collect()
}

fn selected(option: &str) -> Value {
    json!({"outcome":"selected","optionId":option})
}

/// Full access authorizes native file tools even where a restricted turn would refuse.
#[test]
fn full_access_reads_and_writes_paths_restricted_in_ask() {
    let outside = std::env::temp_dir().join(format!("peer-outside-{}", uuid::Uuid::new_v4()));
    let secret = std::env::temp_dir().join(format!("peer-secret-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::create_dir_all(&secret).unwrap();
    std::fs::write(outside.join("plan.md"), "Plan").unwrap();
    std::fs::write(secret.join("key"), "secret").unwrap();
    let outcomes = file_permissions(
        Access::FULL,
        &[&secret],
        &[
            ("read", "read", &outside.join("plan.md")),
            ("search", "search", &outside),
            ("credential", "read", &secret.join("key")),
            ("write", "edit", &outside.join("new.md")),
        ],
    );
    assert_eq!(
        outcomes,
        BTreeMap::from([
            ("read".into(), selected("once")),
            ("search".into(), selected("once")),
            ("credential".into(), selected("once")),
            ("write".into(), selected("once")),
        ])
    );
    std::fs::remove_dir_all(outside).unwrap();
    std::fs::remove_dir_all(secret).unwrap();
}

/// Reads go anywhere but the denied paths in Ask.
#[test]
fn a_read_outside_the_turn_is_allowed_when_reviewing_changes() {
    let outside = std::env::temp_dir().join(format!("peer-outside-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("plan.md"), "Plan").unwrap();
    let outcomes = file_permissions(
        Access::ASK,
        &[],
        &[("read", "read", &outside.join("plan.md"))],
    );
    assert_eq!(
        outcomes,
        BTreeMap::from([("read".into(), selected("once"))])
    );
    std::fs::remove_dir_all(outside).unwrap();
}

/// A message chunk of message `id`, as OpenCode names it.
fn message_chunk(id: &str, text: &str) -> Value {
    json!({"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{
        "sessionUpdate":"agent_message_chunk","messageId":id,"content":{"type":"text","text":text}}}}})
}

/// Runs `steps` as one answered turn; returns the run, its work steps in order (commentary rows
/// by their text, other steps by their label) and the posted answers with their suggested
/// replies.
fn commentary_turn(
    mut steps: Vec<Value>,
) -> (
    crate::agent::AgentRun,
    Vec<String>,
    Vec<(String, Vec<String>)>,
) {
    steps.push(json!({"respond":{"stopReason":"end_turn"}}));
    let provider = FakeAgent::new(script(json!(steps)));
    let run = answered(&provider);
    let work = provider
        .app
        .run_work_steps(&run.run_id)
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|step| {
            if step.kind == crate::agent::work_steps::RunWorkStepKind::Commentary {
                assert!(step.started_at.is_some() && step.ended_at.is_some());
                step.detail.unwrap_or_default()
            } else {
                step.label
            }
        })
        .collect();
    let answers = provider
        .app
        .list_messages(&provider.fixture.conversation_id, 0)
        .unwrap()
        .into_iter()
        .filter(|message| matches!(message.author, crate::conversations::Actor::Provider { .. }))
        .map(|message| (message.body, message.suggested_replies))
        .collect();
    (run, work, answers)
}

/// SPEC-034 D5 (T2): text before a tool call is commentary, not glued to the answer; only the
/// last message is posted, and comments are ordinary text rather than app metadata.
#[test]
fn text_split_by_a_tool_call_posts_only_the_last_message() {
    let (run, work, answers) = commentary_turn(vec![
        chunk("Now check "),
        chunk("the variant.\n<!-- peer-spec\nreply: Ignored\n-->"),
        json!({"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"tool_call","toolCallId":"read","kind":"read","status":"completed","title":"Read plan.md"}}}}),
        chunk("   "),
        json!({"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"plan","entries":[]}}}}),
        chunk("I refined the stock shelf.\n<!-- peer-spec\nreply: Yes, make this change\n-->"),
    ]);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    // The commentary row stays before the read that followed it.
    assert_eq!(
        work,
        [
            "Now check the variant.\n<!-- peer-spec\nreply: Ignored\n-->",
            "Read plan.md"
        ]
    );
    assert_eq!(
        answers,
        [(
            "I refined the stock shelf.\n<!-- peer-spec\nreply: Yes, make this change\n-->"
                .to_owned(),
            Vec::<String>::new()
        )]
    );
}

#[test]
fn a_different_message_id_starts_a_new_message() {
    let (run, work, answers) = commentary_turn(vec![
        message_chunk("m1", "Reading the plan."),
        message_chunk("m1", " Then the room."),
        message_chunk("m2", "Done."),
    ]);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    assert_eq!(work, ["Reading the plan. Then the room."]);
    assert_eq!(answers, [("Done.".to_owned(), Vec::new())]);
}

#[test]
fn a_single_message_has_no_commentary() {
    let (run, work, answers) = commentary_turn(vec![
        chunk("All "),
        chunk("done."),
        json!({"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"tool_call","toolCallId":"read","kind":"read","status":"completed","title":"Read plan.md"}}}}),
    ]);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    assert_eq!(work, ["Read plan.md"]);
    assert_eq!(answers, [("All done.".to_owned(), Vec::new())]);
}
