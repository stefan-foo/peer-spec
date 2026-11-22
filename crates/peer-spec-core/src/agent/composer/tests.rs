//! Composer send gating, ported from `ConversationSession` (`queuesEditingSession`,
//! `blocksNewEditingSubmission`, `isWorkerSubmission`, `composerModeLabel`,
//! `composerSendUnavailableReason`) and `AgentSettings.sendUnavailableReason`.
use super::*;
use crate::agent::output::action_tests;
use crate::preferences::InlineChatDefaults;
use crate::review::test_support::ProposalFixture;

fn model(id: &str, efforts: &[&str]) -> AgentModel {
    AgentModel {
        provider: ProviderKind::Codex,
        id: id.into(),
        display_name: id.into(),
        description: String::new(),
        reasoning_efforts: efforts.iter().map(|effort| (*effort).to_owned()).collect(),
        default_reasoning_effort: efforts[0].into(),
        image_input: InputSupport::Unknown,
        resolved_id: None,
    }
}

fn discovered() -> Provider {
    Provider::Configured {
        readiness: vec![(
            ProviderKind::Codex,
            Readiness::Discovered(vec![
                model("default-model", &["medium", "high"]),
                model("saved-model", &["low"]),
                model("worker-model", &["xhigh"]),
            ]),
        )],
    }
}

fn facts(to: ComposerRecipient, effective: EditingMode) -> ComposerFacts {
    ComposerFacts {
        preferences: ComposerPreferences {
            to,
            model: None,
            mode: None,
            commands_allowed: false,
            app_screenshots_allowed: false,
        },
        selected_mode: effective,
        effective_mode: effective,
        worker_override: None,
        waiting_job_id: None,
        turn_run_id: None,
        stop_requested: false,
        ask: None,
        turn_answers_only: false,
        provider: discovered(),
        agent_mode_unavailable: None,
        attachments_unavailable: None,
        offers_visibility_choice: false,
        audience: crate::conversations::DiscussionAudience::Solo,
        draft_empty: false,
        agents: Vec::new(),
        to_unavailable: None,
        unsandboxed_claude_commands: false,
        settings: persistence::ProviderSettings {
            default_model: saved("default-model", "medium"),
            ..Default::default()
        },
        discovered: Vec::new(),
        compact_command: CompactCommand::CompactsNow,
    }
}

fn saved(model: &str, effort: &str) -> Option<InlineChatDefaults> {
    Some(InlineChatDefaults {
        model: ModelRef::codex(model),
        reasoning_effort: effort.into(),
    })
}

use ComposerRecipient::{Chat, OwnAgent};

#[test]
fn antigravity_composer_offers_personal_answers_and_refuses_worker_jobs() {
    let mut facts = facts(OwnAgent, EditingMode::ParallelSessions);
    let provider = ProviderKind::Antigravity;
    facts
        .settings
        .default_model
        .as_mut()
        .unwrap()
        .model
        .provider = provider;
    facts.provider = Provider::Configured {
        readiness: vec![(provider, Readiness::Undiscovered)],
    };
    let ready = compose(&facts);
    assert_eq!(ready.send_unavailable, None);
    assert_eq!(
        ready.agent_mode_unavailable,
        Some(AgentModeUnavailableReason::ProviderAnswersOnly)
    );
    facts.effective_mode = EditingMode::SingleWorker;
    assert!(matches!(
        compose(&facts).send_unavailable,
        Some(SendUnavailableReason::ModeUnavailable { .. })
    ));
    assert!(
        provider
            .require_action(crate::agent::AgentActionIntent::RequestEdit, false)
            .is_err()
    );
    assert!(
        provider
            .require_action(crate::agent::AgentActionIntent::Answer, true)
            .is_err()
    );
    assert!(
        provider
            .require_action(crate::agent::AgentActionIntent::Answer, false)
            .is_ok()
    );
}

fn anna() -> ComposerRecipient {
    ComposerRecipient::PersonAgent {
        person_id: "anna".into(),
    }
}
use EditingMode::{ParallelSessions, SequentialSessions, SingleWorker};

/// D10 and REQ-128.5: an empty composer whose To is an agent out of reach answers with your
/// agent and says why; a written message keeps To and is refused with the reason.
#[test]
fn an_agent_out_of_reach_moves_an_empty_composer_to_your_agent() {
    let offline = RecipientUnavailable::Offline {
        person: crate::people::PersonRef {
            id: "anna".into(),
            label: "Anna".into(),
            is_self: false,
            pin: Some("a".repeat(64)),
        },
    };
    let mut facts = facts(anna(), ParallelSessions);
    facts.to_unavailable = Some(offline.clone());
    let written = compose(&facts);
    assert_eq!(
        (written.to, written.to_notice, written.to_unavailable),
        (anna(), None, Some(offline.clone()))
    );
    facts.draft_empty = true;
    let empty = compose(&facts);
    assert_eq!(
        (empty.to, empty.to_notice, empty.to_unavailable),
        (OwnAgent, Some(offline), None)
    );
}

/// SPEC-026 D9: the composer says commands are not sandboxed only when the next submission goes to
/// your agent and runs Claude Code with commands on and no command sandbox on this OS.
#[test]
fn unsandboxed_commands_are_named_only_for_claude_code() {
    let mut facts = facts(OwnAgent, ParallelSessions);
    facts.unsandboxed_claude_commands = true;
    assert!(!compose(&facts).unsandboxed_commands, "a Codex model");
    facts.preferences.model = Some(InlineChatDefaults {
        model: ModelRef {
            provider: ProviderKind::ClaudeCode,
            model_id: "claude-opus-5-5".into(),
        },
        reasoning_effort: "high".into(),
    });
    assert!(compose(&facts).unsandboxed_commands);
    facts.preferences.to = Chat;
    assert!(
        !compose(&facts).unsandboxed_commands,
        "a Chat message runs no agent"
    );
    facts.preferences.to = OwnAgent;
    facts.unsandboxed_claude_commands = false;
    assert!(!compose(&facts).unsandboxed_commands, "sandboxed or off");
    facts.unsandboxed_claude_commands = true;
    facts.provider = Provider::NotConfigured;
    assert!(!compose(&facts).unsandboxed_commands, "no selection");
}

/// Chat and another person's agent run nothing here (REQ-128.2), so no provider matters.
#[test]
fn chat_and_another_persons_agent_need_no_provider() {
    for provider in [
        Provider::NotConfigured,
        Provider::Configured {
            readiness: vec![(
                ProviderKind::Codex,
                Readiness::Unavailable("missing".into()),
            )],
        },
    ] {
        for to in [Chat, anna()] {
            let mut facts = facts(to.clone(), SequentialSessions);
            facts.provider = provider.clone();
            facts.selected_mode = SingleWorker;
            let state = compose(&facts);
            assert_eq!(state.send_unavailable, None, "{to:?}");
            assert!(!state.next_submission_queued, "{to:?}");
            assert_eq!(state.to, to);
        }
    }
}

#[test]
fn editing_action_is_named_by_the_selected_mode_not_the_effective_one() {
    let mut facts = facts(OwnAgent, ParallelSessions);
    assert_eq!(compose(&facts).editing_action, EditingAction::Agent);
    facts.selected_mode = SingleWorker;
    assert_eq!(compose(&facts).editing_action, EditingAction::SubmitWork);
    facts.selected_mode = SequentialSessions;
    facts.effective_mode = SingleWorker;
    assert_eq!(compose(&facts).editing_action, EditingAction::Agent);
}

#[test]
fn ordered_editing_modes_queue_the_next_message_to_your_agent() {
    for (mode, effective, queued) in [
        (Chat, SequentialSessions, false),
        (OwnAgent, ParallelSessions, false),
        (OwnAgent, SequentialSessions, true),
        (OwnAgent, SingleWorker, true),
    ] {
        assert_eq!(
            compose(&facts(mode.clone(), effective)).next_submission_queued,
            queued,
            "{mode:?} {effective:?}"
        );
    }
}

#[test]
fn a_pending_mode_change_blocks_a_new_message_to_your_agent_but_not_chat() {
    let mut facts = facts(OwnAgent, ParallelSessions);
    facts.selected_mode = SequentialSessions;
    assert_eq!(
        compose(&facts).send_unavailable,
        Some(SendUnavailableReason::ModeChangePending {
            selected_mode: SequentialSessions
        })
    );
    // A waiting request of this discussion can still be updated in place.
    facts.waiting_job_id = Some("waiting".into());
    assert_eq!(compose(&facts).send_unavailable, None);
    assert_eq!(compose(&facts).waiting_job_id.as_deref(), Some("waiting"));
    // Chat runs nothing, so it ignores the pending change.
    facts.waiting_job_id = None;
    facts.preferences.to = Chat;
    assert_eq!(compose(&facts).send_unavailable, None);
}

#[test]
fn the_mode_change_reason_wins_over_a_provider_reason() {
    let mut facts = facts(OwnAgent, ParallelSessions);
    facts.selected_mode = SingleWorker;
    facts.provider = Provider::NotConfigured;
    assert_eq!(
        compose(&facts).send_unavailable,
        Some(SendUnavailableReason::ModeChangePending {
            selected_mode: SingleWorker
        })
    );
}

/// SPEC-016 D22, DD-13a: while the discussion's turn runs, a message to your agent is its
/// follow-up in every editing mode, so no new admission is judged now.
#[test]
fn a_message_for_a_turn_in_progress_is_a_follow_up_in_every_mode() {
    for (mode, effective, selected) in [
        (OwnAgent, ParallelSessions, ParallelSessions),
        (OwnAgent, SequentialSessions, SequentialSessions),
        (OwnAgent, SingleWorker, SingleWorker),
        // Even a pending change to Single worker: the message waits for the turn.
        (OwnAgent, ParallelSessions, SingleWorker),
    ] {
        let mut facts = facts(mode.clone(), effective);
        facts.selected_mode = selected;
        facts.turn_run_id = Some("run".into());
        facts.provider = Provider::NotConfigured;
        assert_eq!(
            compose(&facts).send_unavailable,
            None,
            "{mode:?} {effective:?} {selected:?}"
        );
        facts.turn_run_id = None;
        assert!(compose(&facts).send_unavailable.is_some());
    }
}

/// A saved executable that cannot be resolved (the installed Codex app packages cannot be listed)
/// is Codex being unavailable, with the core's reason, not a failed composer state; any other
/// failure is still an error.
#[test]
fn an_unresolvable_saved_executable_is_a_provider_reason_not_an_error() {
    let saved = std::path::PathBuf::from("/saved/codex");
    let (judged, unresolved) = choice::resolved_path(saved.clone(), || {
        Err(WorkbenchError::Unavailable(
            "The installed Codex app packages could not be listed: denied".into(),
        ))
    })
    .unwrap();
    assert_eq!(judged, saved);
    let detail = unresolved.unwrap();
    let mut facts = facts(OwnAgent, ParallelSessions);
    facts.provider = Provider::Configured {
        readiness: vec![(ProviderKind::Codex, Readiness::Unavailable(detail.clone()))],
    };
    assert_eq!(
        compose(&facts).send_unavailable,
        Some(SendUnavailableReason::ProviderUnavailable { detail })
    );
    let moved = std::path::PathBuf::from("/resolved/codex");
    assert_eq!(
        choice::resolved_path(saved.clone(), || Ok(moved.clone())).unwrap(),
        (moved, None)
    );
    assert!(choice::resolved_path(saved, || Err(WorkbenchError::Closed("closed".into()))).is_err());
}

#[test]
fn provider_reasons_follow_the_native_order() {
    let reason = |provider, saved_selection| {
        let mut facts = facts(OwnAgent, ParallelSessions);
        facts.provider = provider;
        facts.preferences.model = saved_selection;
        compose(&facts).send_unavailable
    };
    assert_eq!(
        reason(Provider::NotConfigured, None),
        Some(SendUnavailableReason::ProviderNotConfigured)
    );
    assert_eq!(
        reason(
            Provider::Configured {
                readiness: vec![(
                    ProviderKind::Codex,
                    Readiness::Unavailable("Choose an installed Codex.".into())
                )]
            },
            None
        ),
        Some(SendUnavailableReason::ProviderUnavailable {
            detail: "Choose an installed Codex.".into()
        })
    );
    assert_eq!(
        reason(
            Provider::Configured {
                readiness: vec![(ProviderKind::Codex, Readiness::Undiscovered)]
            },
            None
        ),
        None,
        "without a cached discovery the admission decides"
    );
    assert_eq!(reason(discovered(), None), None);
    assert_eq!(reason(discovered(), saved("saved-model", "low")), None);
    assert_eq!(
        reason(discovered(), saved("retired-model", "low")),
        Some(SendUnavailableReason::ModelNotAdvertised {
            model: "retired-model".into()
        })
    );
    // SPEC-021 SCN-405: a saved level the model no longer offers becomes the model's default,
    // which the composer shows and the admission uses.
    assert_eq!(reason(discovered(), saved("saved-model", "high")), None);
    let mut facts = facts(OwnAgent, ParallelSessions);
    facts.preferences.model = saved("saved-model", "high");
    assert_eq!(
        compose(&facts).selection,
        Some(ComposerSelection {
            model: ModelRef::codex("saved-model"),
            reasoning_effort: "low".into()
        })
    );
}

#[test]
fn an_empty_default_model_is_reported_before_the_model_list_is_consulted() {
    let mut facts = facts(OwnAgent, ParallelSessions);
    facts
        .settings
        .default_model
        .as_mut()
        .unwrap()
        .model
        .model_id
        .clear();
    facts.provider = Provider::Configured {
        readiness: vec![(
            ProviderKind::Codex,
            Readiness::Discovered(vec![model("default-model", &["medium"])]),
        )],
    };
    assert_eq!(
        compose(&facts).send_unavailable,
        Some(SendUnavailableReason::ModelMissing)
    );
}

#[test]
fn the_selection_prefers_the_saved_choice_then_the_worker_override_for_worker_submissions() {
    let selection = |facts: &ComposerFacts| compose(facts).selection.unwrap();
    let mut facts = facts(OwnAgent, SingleWorker);
    facts.worker_override = Some((ModelRef::codex("worker-model"), "xhigh".into()));
    // A worker submission with no saved choice uses the worker override.
    assert_eq!(
        selection(&facts),
        ComposerSelection {
            model: crate::agent::ModelRef::codex("worker-model"),
            reasoning_effort: "xhigh".into()
        }
    );
    assert_eq!(compose(&facts).send_unavailable, None);
    // The discussion's explicit choice wins over the override.
    facts.preferences.model = saved("saved-model", "low");
    assert_eq!(selection(&facts).model, ModelRef::codex("saved-model"));
    facts.preferences.model = None;
    facts.effective_mode = SequentialSessions;
    facts.selected_mode = SequentialSessions;
    assert_eq!(selection(&facts).model, ModelRef::codex("default-model"));
}

#[test]
fn without_a_provider_there_is_no_selection() {
    let mut facts = facts(OwnAgent, ParallelSessions);
    facts.provider = Provider::NotConfigured;
    assert_eq!(compose(&facts).selection, None);
}

fn set_composer_preferences(fixture: &ProposalFixture, json: &str) {
    fixture
        .database()
        .execute("UPDATE conversations SET composer_preferences=?1", [json])
        .unwrap();
}

#[test]
fn a_discussion_model_can_send_before_a_global_default_is_chosen() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let program = crate::agent::ProviderProgram {
        enabled: true,
        executable_path: None,
    };
    app.save_provider_program(ProviderKind::OpenCode, program)
        .unwrap();
    let model = ModelRef {
        provider: ProviderKind::OpenCode,
        model_id: "google/gemini-2.5-flash".into(),
    };
    let selected = InlineChatDefaults {
        model: model.clone(),
        reasoning_effort: "default".into(),
    };
    assert!(app.agent_configuration().unwrap().is_none());
    let inputs = choice::PreparedChoice::prepare(&app.core, None, None).unwrap();
    assert!(matches!(
        inputs.resolve(None, None),
        Err(WorkbenchError::Unavailable(_))
    ));
    let preferences = serde_json::json!({"to": {"kind": "own_agent"}, "model": selected});
    set_composer_preferences(&fixture, &preferences.to_string());
    let state = app.composer_state(&fixture.conversation_id).unwrap();
    assert_eq!(state.send_unavailable, None);
    assert_eq!(state.selection.unwrap().model, model);
    assert_eq!(inputs.resolve(Some(&selected), None).unwrap().model, model);
    assert_eq!(
        inputs
            .resolve(None, Some((&model, "default")))
            .unwrap()
            .model,
        model
    );
    let explicit = super::super::AgentChoice {
        model: model.clone(),
        reasoning_effort: "default".into(),
        integrations: None,
    };
    let inputs = choice::PreparedChoice::prepare(&app.core, Some(explicit), None).unwrap();
    assert_eq!(inputs.resolve(None, None).unwrap().model, model);
    assert!(app.agent_configuration().unwrap().is_none());
}

#[test]
fn composer_state_reads_the_provider_from_settings_and_the_discovery_cache_only() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let conversation = &fixture.conversation_id;

    // Chat: nothing about the provider matters. (The fixture's discussion started with the
    // unshared default, your agent.)
    set_composer_preferences(&fixture, r#"{"to":{"kind":"chat"},"model":null}"#);
    let state = app.composer_state(conversation).unwrap();
    assert_eq!(state.to, Chat);
    assert_eq!(state.send_unavailable, None);
    assert_eq!(state.editing_action, EditingAction::Agent);
    assert!(!state.next_submission_queued);
    assert_eq!(state.waiting_job_id, None);

    set_composer_preferences(&fixture, r#"{"to":{"kind":"own_agent"},"model":null}"#);
    let state = app.composer_state(conversation).unwrap();
    assert_eq!(state.to, OwnAgent);
    assert_eq!(
        state.send_unavailable,
        Some(SendUnavailableReason::ProviderNotConfigured)
    );
    assert_eq!(state.selection, None);

    // A missing executable is unavailable, with the core's own explanation.
    action_tests::configure(&fixture);
    let state = app.composer_state(conversation).unwrap();
    assert!(matches!(
        state.send_unavailable,
        Some(SendUnavailableReason::ProviderUnavailable { ref detail }) if !detail.is_empty()
    ));
    assert_eq!(
        state.selection,
        Some(ComposerSelection {
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into()
        })
    );

    // A usable executable without a cached discovery gives no provider-model reason and starts
    // nothing: the admission validates against a discovery it runs itself.
    let executable = crate::test_support::fake_provider::install(
        &fixture.root,
        "composer-provider",
        &serde_json::json!({"start": [{"exit": 1}]}),
    );
    app.save_provider_program(
        crate::agent::ProviderKind::Codex,
        crate::agent::ProviderProgram {
            enabled: true,
            executable_path: Some(executable.to_string_lossy().into_owned()),
        },
    )
    .unwrap();
    let state = app.composer_state(conversation).unwrap();
    assert_eq!(state.send_unavailable, None);
    assert_eq!(
        state.selection,
        Some(ComposerSelection {
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into()
        })
    );

    // A discovery cached from Settings (the agent-setup directory, not the specification's
    // working directory) decides the model and the effort.
    let configuration = app.agent_configuration().unwrap().unwrap();
    let settings_directory = app.core.directory().join("agent-setup");
    app.core
        .provider_cache()
        .record_discovery(
            app.agents.latest_discovery.next_read(),
            &configuration,
            &settings_directory,
            vec![model("fixture", &["high"]), model("other", &["low"])],
        )
        .unwrap();
    assert_eq!(
        app.composer_state(conversation).unwrap().send_unavailable,
        None
    );

    set_composer_preferences(
        &fixture,
        r#"{"to":{"kind":"own_agent"},"model":{"model":{"provider":"codex","model_id":"retired"},"reasoning_effort":"high"}}"#,
    );
    assert_eq!(
        app.composer_state(conversation).unwrap().send_unavailable,
        Some(SendUnavailableReason::ModelNotAdvertised {
            model: "retired".into()
        })
    );
    set_composer_preferences(
        &fixture,
        r#"{"to":{"kind":"own_agent"},"model":{"model":{"provider":"codex","model_id":"other"},"reasoning_effort":"high"}}"#,
    );
    let state = app.composer_state(conversation).unwrap();
    assert_eq!(state.send_unavailable, None);
    assert_eq!(
        state.selection.map(|selection| selection.reasoning_effort),
        Some("low".into()),
        "a level the model does not offer is replaced by its default"
    );

    // A discovery from the specification's working directory, which its admission validates
    // against, answers before any other discovery, including one whose directory sorts first.
    let working_directory = RepositoryContext::resolve_owner(
        &app.core,
        &DiscussionOwner::specification(&fixture.specification_id),
    )
    .unwrap()
    .working_directory;
    app.core
        .provider_cache()
        .record_discovery(
            app.agents.latest_discovery.next_read(),
            &configuration,
            std::path::Path::new(&crate::test_support::absolute("/")),
            vec![model("fixture", &["high"])],
        )
        .unwrap();
    app.core
        .provider_cache()
        .record_discovery(
            app.agents.latest_discovery.next_read(),
            &configuration,
            &working_directory,
            vec![model("project-only", &["high"])],
        )
        .unwrap();
    set_composer_preferences(
        &fixture,
        r#"{"to":{"kind":"own_agent"},"model":{"model":{"provider":"codex","model_id":"project-only"},"reasoning_effort":"high"}}"#,
    );
    assert_eq!(
        app.composer_state(conversation).unwrap().send_unavailable,
        None
    );
}

/// A scheduled launch may start its provider after another window already checked it. The
/// composer and the full catalog must both retain the newer inventory for the same program.
#[test]
fn a_late_settings_discovery_keeps_the_checked_model_sendable() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    action_tests::configure(&fixture);
    let inventory = |id: &str| {
        serde_json::json!({"rules": [
            {"method":"model/list", "steps":[{"respond":{"data":[{
                "model":id, "displayName":id, "description":"", "hidden":false,
                "supportedReasoningEfforts":[{"reasoningEffort":"high"}],"defaultReasoningEffort":"high"
            }],"nextCursor":null}}]},
            {"method":"account/read", "steps":[{"respond":{"account":{"type":"apiKey"},"requiresOpenaiAuth":true}}]}
        ]})
    };
    let program = crate::test_support::fake_provider::install(
        &fixture.root,
        "catalog",
        &inventory("fixture"),
    );
    app.save_provider_program(
        ProviderKind::Codex,
        crate::agent::ProviderProgram {
            enabled: true,
            executable_path: Some(program.to_string_lossy().into_owned()),
        },
    )
    .unwrap();
    set_composer_preferences(&fixture, r#"{"to":{"kind":"own_agent"},"model":null}"#);
    let launch = app.discover_agent_at_launch();
    app.check_provider(ProviderKind::Codex, &crate::Cancellation::new())
        .unwrap();
    crate::test_support::fake_provider::write_script(&program, &inventory("retired"));
    crate::execution::tests::block_on(launch).unwrap();
    let catalog = crate::execution::tests::block_on(app.latest_agent_setup()).unwrap();
    assert!(
        catalog
            .models
            .iter()
            .any(|model| model.is(&ModelRef::codex("fixture")))
    );
    let composer = app.composer_state(&fixture.conversation_id).unwrap();
    assert_eq!(
        composer.selection.unwrap().model,
        ModelRef::codex("fixture")
    );
    assert_eq!(composer.send_unavailable, None);
}

#[test]
fn composer_state_names_the_worker_action_and_queues_agent_submissions() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    app.select_editing_mode(&fixture.specification_id, SingleWorker, activity.revision)
        .unwrap();
    set_composer_preferences(&fixture, r#"{"to":{"kind":"own_agent"},"model":null}"#);
    let state = app.composer_state(&fixture.conversation_id).unwrap();
    assert_eq!(state.to, OwnAgent);
    assert_eq!(state.editing_action, EditingAction::SubmitWork);
    assert!(state.next_submission_queued);
    assert_eq!(state.waiting_job_id, None);
    assert!(app.composer_state("missing").is_err());
}

#[test]
fn composer_state_for_an_unposted_chat_applies_the_same_rules_before_the_first_post() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let draft_id = uuid::Uuid::new_v4().to_string();
    app.start_chat_draft(
        &crate::conversations::DiscussionOwner::specification(&fixture.specification_id),
        &draft_id,
    )
    .unwrap();

    // A new chat of an unshared specification goes to your agent (SPEC-020 D3); as Chat
    // nothing about the provider matters.
    assert_eq!(
        app.composer_state_for_draft(&draft_id).unwrap().to,
        OwnAgent
    );
    app.save_composer_preferences(&draft_id, ComposerPreferences::default())
        .unwrap();
    let state = app.composer_state_for_draft(&draft_id).unwrap();
    assert_eq!(state.to, Chat);
    assert_eq!(state.send_unavailable, None);
    assert_eq!(state.waiting_job_id, None);

    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    app.select_editing_mode(&fixture.specification_id, SingleWorker, activity.revision)
        .unwrap();
    app.save_composer_preferences(
        &draft_id,
        ComposerPreferences {
            to: OwnAgent,
            model: None,
            mode: None,
            commands_allowed: false,
            app_screenshots_allowed: false,
        },
    )
    .unwrap();
    let state = app.composer_state_for_draft(&draft_id).unwrap();
    assert_eq!(state.to, OwnAgent);
    assert_eq!(state.editing_action, EditingAction::SubmitWork);
    assert!(state.next_submission_queued);
    assert_eq!(state.waiting_job_id, None);
    // The provider notice is available before the first post.
    assert_eq!(
        state.send_unavailable,
        Some(SendUnavailableReason::ProviderNotConfigured)
    );

    assert!(
        app.composer_state_for_draft(&uuid::Uuid::new_v4().to_string())
            .is_err()
    );
}

#[test]
fn a_reply_draft_answers_as_its_discussion() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    set_composer_preferences(&fixture, r#"{"to":{"kind":"chat"},"model":null}"#);
    let draft_id = uuid::Uuid::new_v4().to_string();
    app.start_reply_draft(&fixture.conversation_id, &draft_id)
        .unwrap();
    assert_eq!(
        app.composer_state_for_draft(&draft_id).unwrap(),
        app.composer_state(&fixture.conversation_id).unwrap()
    );
}

/// REQ-128.3: a stored recipient that cannot be read is an error, never read as some default.
#[test]
fn an_unreadable_stored_recipient_is_an_error_not_a_default() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    set_composer_preferences(&fixture, r#"{"to":{"kind":"anyone"},"model":null}"#);
    assert!(app.composer_state(&fixture.conversation_id).is_err());
    set_composer_preferences(&fixture, r#"{"model":null}"#);
    assert!(app.composer_state(&fixture.conversation_id).is_err());
}

/// Attachments: the composer reports whether the selected model takes images from the cached
/// discovery, and nothing is known without a selection.
#[test]
fn the_composer_reports_whether_the_selected_model_takes_images() {
    let mut facts = facts(OwnAgent, ParallelSessions);
    let mut sees = model("default-model", &["medium"]);
    sees.image_input = InputSupport::Supported;
    let mut blind = model("saved-model", &["low"]);
    blind.image_input = InputSupport::Unsupported;
    let mut unreported = model("unreported", &["low"]);
    unreported.image_input = InputSupport::Unknown;
    facts.provider = Provider::Configured {
        readiness: vec![(
            ProviderKind::Codex,
            Readiness::Discovered(vec![sees, blind, unreported]),
        )],
    };
    let select = |facts: &mut ComposerFacts, id: &str| {
        facts.preferences.model = saved(id, "low");
        compose(facts).image_input
    };
    assert_eq!(select(&mut facts, "default-model"), InputSupport::Supported);
    assert_eq!(select(&mut facts, "saved-model"), InputSupport::Unsupported);
    assert_eq!(select(&mut facts, "unreported"), InputSupport::Unknown);
    facts.provider = Provider::Configured {
        readiness: vec![(ProviderKind::Codex, Readiness::Undiscovered)],
    };
    assert_eq!(select(&mut facts, "default-model"), InputSupport::Unknown);
    // A provider the core caches nothing for is read from the latest settled discovery.
    let mut listed = model("default-model", &["medium"]);
    listed.image_input = InputSupport::Supported;
    facts.discovered = vec![listed];
    assert_eq!(select(&mut facts, "default-model"), InputSupport::Supported);
    facts.provider = Provider::NotConfigured;
    assert_eq!(compose(&facts).image_input, InputSupport::Unknown);
}

/// The composer shows the discussion's turn as stopping from the stop request until the run
/// settles, and the request itself announces the run so an interface reads the composer again.
#[test]
fn a_requested_stop_shows_until_the_turn_settles() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let _lease = crate::agent::RunLease::acquire(&fixture.root.join("state"), &fixture.run_id)
        .unwrap()
        .unwrap();
    let mut run = app.agent_run(&fixture.run_id).unwrap();
    run.status = crate::agent::AgentRunStatus::Running;
    persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
    fixture
        .database()
        .execute(
            "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,'owner')",
            rusqlite::params![
                fixture.run_id,
                fixture.conversation_id,
                fixture.specification_id
            ],
        )
        .unwrap();
    let running = app.composer_state(&fixture.conversation_id).unwrap();
    assert_eq!(
        running.turn_run_id.as_deref(),
        Some(fixture.run_id.as_str())
    );
    assert!(!running.stop_requested);

    let cursor = app.latest_change_sequence();
    app.stop_agent(&fixture.run_id).unwrap();
    let stopping = app.composer_state(&fixture.conversation_id).unwrap();
    assert_eq!(
        stopping.turn_run_id.as_deref(),
        Some(fixture.run_id.as_str())
    );
    assert!(stopping.stop_requested);
    let notices = crate::execution::tests::block_on(
        app.wait_for_changes(cursor, std::time::Duration::from_secs(5)),
    )
    .unwrap();
    assert!(notices.iter().any(|notice| matches!(
        &notice.kind,
        crate::ChangeKind::RunChanged { run_id, .. } if run_id == &fixture.run_id
    )));

    run.status = crate::agent::AgentRunStatus::Stopped;
    persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
    let settled = app.composer_state(&fixture.conversation_id).unwrap();
    assert_eq!(settled.turn_run_id, None);
    assert!(!settled.stop_requested);
}

/// A discussion without its own mode follows the default of its model's provider, and without
/// its own specification changes the default; its own choices are reported as overrides, full
/// access always applies directly, and the commands allowance is shown as it is.
#[test]
fn the_composer_reports_permission_modes_without_a_write_policy() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let state = app.composer_state(&fixture.conversation_id).unwrap();
    assert_eq!(state.mode, AgentMode::Ask);
    assert!(!state.mode_overridden);
}

/// A discussion on OpenCode is not offered auto review, follows OpenCode's own default, and its
/// own auto review refuses the send with the choice to make instead of running in another mode.
#[test]
fn an_auto_review_the_provider_does_not_offer_refuses_the_send() {
    let mut opencode = facts(OwnAgent, ParallelSessions);
    opencode.provider = Provider::Configured {
        readiness: vec![(ProviderKind::OpenCode, Readiness::Undiscovered)],
    };
    opencode.preferences.model = Some(InlineChatDefaults {
        model: ModelRef {
            provider: ProviderKind::OpenCode,
            model_id: "fixture".into(),
        },
        reasoning_effort: "high".into(),
    });
    opencode.settings.codex_mode = AgentMode::AutoReview;
    opencode.settings.opencode_mode = AgentMode::FullAccess;
    let reason = "OpenCode has no automatic reviewer. Choose Ask or Full access.";
    let state = compose(&opencode);
    assert_eq!(state.mode, AgentMode::FullAccess);
    assert_eq!(state.auto_review_unavailable.as_deref(), Some(reason));
    assert_eq!(state.send_unavailable, None);

    opencode.preferences.mode = Some(AgentMode::AutoReview);
    let state = compose(&opencode);
    assert_eq!(
        state.send_unavailable,
        Some(SendUnavailableReason::ModeUnavailable {
            detail: reason.into()
        })
    );
    // A message to someone else runs nothing and is not refused for the mode.
    opencode.preferences.to = Chat;
    assert_eq!(compose(&opencode).send_unavailable, None);
}
