//! Claude Code turns end to end against `fake-claude` (SPEC-010 REQ-070.1): the invocation
//! contract (SCN-196, SCN-244), streaming and resumption, Stop through the interrupt control
//! request, the session-start checks (SCN-240, SCN-241), sign-in (SCN-187) and the off switch
//! (REQ-063.1).
use super::models::TESTED_VERSION;
use crate::agent::{
    AgentActionIntent, AgentChoice, AgentConfiguration, AgentRun, AgentRunStatus,
    ClaudeCodeSettings, ContextState, Enforcement, InstallState, LimitStatus, LimitsRefresh,
    LimitsSource, LimitsState, ModelRef, ProviderKind, UsageGap,
};
use crate::review::test_support::ProposalFixture;
use crate::test_support::fake_provider;
use crate::{Cancellation, Workbench};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MODEL: &str = "claude-haiku-5-5";

fn claude_model() -> ModelRef {
    ModelRef {
        provider: ProviderKind::ClaudeCode,
        model_id: MODEL.into(),
    }
}

/// A fixture whose default model is a Claude model run by `fake-claude` with `script`, plus the
/// fake's log files.
struct Claude {
    // Dropped first: the workbench releases the fixture's data directory before it is removed.
    app: Workbench,
    fixture: ProposalFixture,
    folder: PathBuf,
    log: PathBuf,
    requests: PathBuf,
}

impl Drop for Claude {
    fn drop(&mut self) {
        // Windows can refuse to delete an image for a moment after its process ended; the
        // folder is outside the fixture so a late removal never fails the test.
        for _ in 0..50 {
            if std::fs::remove_dir_all(&self.folder).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Claude {
    fn new(script: Value) -> Self {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let folder = std::env::temp_dir().join(format!("peer-claude-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let log = folder.join("log.jsonl");
        let requests = folder.join("requests.jsonl");
        let mut script = script;
        script["log"] = json!(log);
        script["requests"] = json!(requests);
        let executable = fake_provider::install_claude(&folder, &script);
        app.save_claude_code_settings(ClaudeCodeSettings {
            enabled: true,
            executable_path: Some(executable.to_string_lossy().into_owned()),
        })
        .unwrap();
        app.configure_agent(AgentConfiguration {
            executable_path: crate::test_support::absolute("/missing/peer-spec-claude-tests-codex"),
            model: claude_model(),
            reasoning_effort: "low".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        })
        .unwrap();
        Self {
            app,
            fixture,
            folder,
            log,
            requests,
        }
    }

    fn ask(&self, intent: AgentActionIntent) -> AgentRun {
        let conversation_id = &self.fixture.conversation_id;
        let trigger = self
            .app
            .latest_human_message(conversation_id)
            .unwrap()
            .unwrap();
        self.app
            .begin_agent_action(
                conversation_id,
                &uuid::Uuid::new_v4().to_string(),
                self.app
                    .read_conversation(conversation_id)
                    .unwrap()
                    .message_version,
                &trigger.id,
                intent,
                None,
            )
            .unwrap()
    }

    fn await_run(&self, run_id: &str, ready: impl Fn(&AgentRun) -> bool) -> AgentRun {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let run = self.app.agent_run(run_id).unwrap();
            if ready(&run) {
                return run;
            }
            assert!(Instant::now() < deadline, "run state not reached: {run:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn finished(&self, intent: AgentActionIntent) -> AgentRun {
        let run = self.ask(intent);
        self.await_run(&run.run_id, |run| !run.status.is_active())
    }

    /// The turns the fake recorded: argv and the variables it saw.
    fn invocations(&self) -> Vec<Value> {
        lines(&self.log)
    }
}

fn lines(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn argv(invocation: &Value) -> Vec<String> {
    serde_json::from_value(invocation["argv"].clone()).unwrap()
}

fn after<'a>(argv: &'a [String], flag: &str) -> Option<&'a str> {
    let index = argv.iter().position(|argument| argument == flag)?;
    argv.get(index + 1).map(String::as_str)
}

/// SCN-196, SCN-244 and REQ-067.7: a Claude Code Ask streams through the neutral run, posts an
/// answer attributed to `claude:<model>`, records its containment, and follows the invocation
/// contract; the next turn resumes the same session.
#[test]
fn a_claude_turn_follows_the_contract_and_the_next_turn_resumes_its_session() {
    let claude = Claude::new(json!({}));
    let composer = claude
        .app
        .composer_state(&claude.fixture.conversation_id)
        .unwrap();
    assert_eq!(composer.selection.unwrap().model, claude_model());
    assert_eq!(composer.send_unavailable, None);
    let setup = claude.app.discover_agent().unwrap();
    assert!(setup.models.iter().any(|model| model.is(&claude_model())));

    let first = claude.finished(AgentActionIntent::Answer);
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    assert_eq!(first.effective_model, Some(claude_model()));
    let message = claude
        .app
        .list_messages(&claude.fixture.conversation_id, 0)
        .unwrap()
        .into_iter()
        .last()
        .unwrap();
    assert_eq!(message.body, "Fake Claude answer");
    assert_eq!(message.actor, format!("claude:{MODEL}"));
    let containment = claude
        .app
        .agent_run_containment(&first.run_id)
        .unwrap()
        .unwrap();
    assert_eq!(containment.provider, ProviderKind::ClaudeCode);
    assert_eq!(
        containment.weakest_label(),
        Some(Enforcement::ProviderEnforced)
    );

    let invocations = claude.invocations();
    assert_eq!(invocations.len(), 1);
    let first_argv = argv(&invocations[0]);
    for expected in [
        "-p",
        "--restricted",
        "--strict-mcp-config",
        "--include-partial-messages",
        "--verbose",
    ] {
        assert!(first_argv.iter().any(|a| a == expected), "{expected}");
    }
    assert_eq!(after(&first_argv, "--permission-mode"), Some("dontAsk"));
    assert_eq!(after(&first_argv, "--input-format"), Some("stream-json"));
    assert_eq!(after(&first_argv, "--output-format"), Some("stream-json"));
    assert_eq!(after(&first_argv, "--tools"), Some("Read,Grep,Glob"));
    assert_eq!(after(&first_argv, "--model"), Some(MODEL));
    assert_eq!(after(&first_argv, "--effort"), Some("low"));
    assert!(after(&first_argv, "--json-schema").is_some());
    let session = after(&first_argv, "--session-id").unwrap().to_owned();
    for forbidden in [
        "--bare",
        "--dangerously-skip-permissions",
        "--no-session-persistence",
        "--fallback-model",
        "--resume",
    ] {
        assert!(!first_argv.iter().any(|a| a == forbidden), "{forbidden}");
    }
    let env = &invocations[0]["env"];
    assert_eq!(env["DISABLE_TELEMETRY"], "1");
    assert_eq!(env["DISABLE_ERROR_REPORTING"], "1");
    for unchanged in [
        "ANTHROPIC_API_KEY",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "CLAUDE_CONFIG_DIR",
        "CLAUDE_CODE_SIMPLE",
    ] {
        assert_eq!(
            env[unchanged],
            json!(std::env::var(unchanged).ok()),
            "{unchanged}"
        );
    }
    // The prompt and its context arrive as one user message.
    let requests = lines(&claude.requests);
    assert_eq!(requests[0]["type"], "user");
    assert!(
        requests[0]["message"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("<peerspec_action kind=\"application\">")
    );

    let second = claude.finished(AgentActionIntent::RequestEdit);
    assert_eq!(
        second.status,
        AgentRunStatus::Completed,
        "{:?}",
        second.error
    );
    let invocations = claude.invocations();
    let second_argv = argv(&invocations[1]);
    assert_eq!(after(&second_argv, "--resume"), Some(session.as_str()));
    assert!(!second_argv.iter().any(|a| a == "--session-id"));
    // Request edit asks for inline replacements: Claude Code has no tool that writes files.
    let text = lines(&claude.requests)
        .into_iter()
        .rev()
        .find(|line| line["type"] == "user")
        .unwrap()["message"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(text.contains("never staged_file"), "{text}");
    assert!(!text.contains("compute its SHA-256"));
}

/// SCN-240, SCN-241: a session start outside the invocation contract (another model, a managed
/// MCP server) refuses the turn, naming what was found; nothing is posted.
#[test]
fn a_session_start_outside_the_contract_refuses_the_turn() {
    for (init, named) in [
        (json!({"model": "claude-opus-5-5"}), "instead of the chosen"),
        (
            json!({"mcp_servers": [{"name": "managed", "status": "connected"}]}),
            "MCP server",
        ),
    ] {
        let claude = Claude::new(json!({"init": init}));
        let before = claude
            .app
            .list_messages(&claude.fixture.conversation_id, 0)
            .unwrap()
            .len();
        let run = claude.finished(AgentActionIntent::Answer);
        assert_eq!(run.status, AgentRunStatus::Failed);
        assert!(
            run.error.as_deref().unwrap().contains(named),
            "{:?}",
            run.error
        );
        assert_eq!(
            claude
                .app
                .list_messages(&claude.fixture.conversation_id, 0)
                .unwrap()
                .len(),
            before
        );
    }
}

/// A malformed output line fails the turn instead of being skipped.
#[test]
fn malformed_output_fails_the_turn() {
    let claude = Claude::new(json!({"malformed": true}));
    let run = claude.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Failed);
    assert!(
        run.error.as_deref().unwrap().contains("could not read"),
        "{:?}",
        run.error
    );
}

/// REQ-067.2: Stop sends Claude Code's interrupt control request; the turn settles as Stopped
/// with its streamed preview and posts no answer.
#[test]
fn stop_interrupts_a_streaming_turn() {
    let claude = Claude::new(json!({"wait_for_interrupt": true}));
    let run = claude.ask(AgentActionIntent::Answer);
    claude.await_run(&run.run_id, |run| {
        run.provisional_text == "Fake Claude answer"
    });
    claude.app.stop_agent(&run.run_id).unwrap();
    let stopped = claude.await_run(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        stopped.status,
        AgentRunStatus::Stopped,
        "{:?}",
        stopped.error
    );
    assert!(lines(&claude.requests).iter().any(|line| {
        line["type"] == "control_request" && line["request"]["subtype"] == "interrupt"
    }));
}

/// SCN-187: signed out, the turn is refused with sign-in guidance before a turn process starts.
/// The status read reports the state without the account.
#[test]
fn a_signed_out_claude_code_starts_no_turn() {
    let claude = Claude::new(json!({"auth": {"loggedIn": false, "authMethod": "none"}}));
    let status = claude.app.claude_code_status(&Cancellation::new()).unwrap();
    assert_eq!(status.state, InstallState::NotSignedIn);
    assert_eq!(status.version.as_deref(), Some(TESTED_VERSION));
    let run = claude.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Failed);
    assert!(
        run.error.as_deref().unwrap().contains("not signed in"),
        "{:?}",
        run.error
    );
    assert!(claude.invocations().is_empty());
}

/// REQ-063.1, REQ-069.2: turned off, Claude Code lists no model, refuses its turns at admission
/// and starts nothing; an older version is refused by name.
#[test]
fn turned_off_or_too_old_claude_code_starts_nothing() {
    let claude = Claude::new(json!({"version": "2.0.1 (Claude Code)"}));
    let status = claude.app.claude_code_status(&Cancellation::new()).unwrap();
    assert_eq!(
        status.state,
        InstallState::TooOld {
            minimum: TESTED_VERSION.into()
        }
    );
    let run = claude.finished(AgentActionIntent::Answer);
    assert!(
        run.error.as_deref().unwrap().contains("older than"),
        "{:?}",
        run.error
    );

    claude
        .app
        .save_claude_code_settings(ClaudeCodeSettings {
            enabled: false,
            executable_path: None,
        })
        .unwrap();
    assert_eq!(
        claude
            .app
            .claude_code_status(&Cancellation::new())
            .unwrap()
            .state,
        InstallState::Disabled
    );
    let setup = claude.app.discover_agent().unwrap();
    assert!(
        !setup
            .models
            .iter()
            .any(|m| m.provider == ProviderKind::ClaudeCode)
    );
    let conversation_id = &claude.fixture.conversation_id;
    let trigger = claude
        .app
        .latest_human_message(conversation_id)
        .unwrap()
        .unwrap();
    let refused = claude
        .app
        .begin_agent_action_with_choice(
            conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            claude
                .app
                .read_conversation(conversation_id)
                .unwrap()
                .message_version,
            &trigger.id,
            AgentActionIntent::Answer,
            None,
            Some(AgentChoice {
                model: claude_model(),
                reasoning_effort: "low".into(),
                integrations: None,
            }),
        )
        .unwrap_err();
    assert!(refused.to_string().contains("turned off"), "{refused}");
    assert_eq!(claude.invocations().len(), 0);
}

/// SPEC-012 D6, U4, U5: a Claude Code turn records the approximate footprint of its last
/// main-conversation request against the window the result reported for its model, and the run's
/// limit event; a sub-agent's usage and the result's aggregate are not the footprint. Claude Code
/// limits cannot be refreshed, and refusing starts no process (REQ-068.4).
#[test]
fn a_claude_turn_reports_approximate_usage_and_its_limit_event() {
    let claude = Claude::new(json!({
        "usage": {"input_tokens": 1200, "cache_read_input_tokens": 30000,
            "cache_creation_input_tokens": 800, "output_tokens": 300},
        "subagent_usage": {"input_tokens": 900000, "cache_read_input_tokens": 0,
            "cache_creation_input_tokens": 0},
        "rate_limit_info": {"status": "allowed_warning", "resetsAt": 1_760_000_000,
            "rateLimitType": "five_hour", "utilization": 0.82},
        "result": {"usage": {"input_tokens": 5_000_000},
            "modelUsage": {MODEL: {"contextWindow": 200000}, "claude-other": {"contextWindow": 1}}},
    }));
    assert_eq!(
        claude.app.provider_limits(ProviderKind::ClaudeCode).state,
        LimitsState::Unread
    );
    let run = claude.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let usage = claude
        .app
        .context_usage(&claude.fixture.conversation_id)
        .unwrap();
    assert_eq!(usage.provider, Some(ProviderKind::ClaudeCode));
    assert_eq!(usage.percent_used, Some(16));
    let ContextState::Reported(observation) = usage.state else {
        panic!("the turn reported its usage: {usage:?}");
    };
    assert!(observation.approximate);
    assert_eq!(observation.footprint_tokens, 32_000);
    assert_eq!(observation.window_tokens, Some(200_000));
    assert_eq!(observation.model, claude_model());
    assert_eq!(observation.last.total, None);

    let limits = claude.app.provider_limits(ProviderKind::ClaudeCode);
    let LimitsState::Read(snapshot) = &limits.state else {
        panic!("the limit event was recorded: {limits:?}");
    };
    assert_eq!(snapshot.source, LimitsSource::ReportedInRuns);
    let bucket = &snapshot.buckets[0];
    assert_eq!(bucket.id.as_deref(), Some("five_hour"));
    assert_eq!(bucket.status, Some(LimitStatus::Warning));
    assert_eq!(bucket.windows[0].reported_utilization, Some(0.82));
    assert_eq!(bucket.windows[0].used_percent, None);
    assert_ne!(limits.refresh, crate::agent::UsageActionSupport::Available);
    let refused = claude
        .app
        .refresh_provider_limits(
            ProviderKind::ClaudeCode,
            LimitsRefresh::Requested,
            &Cancellation::new(),
        )
        .unwrap_err();
    assert!(matches!(refused, crate::WorkbenchError::InvalidInput(_)));
    assert_eq!(claude.invocations().len(), 1, "refusing started no process");
}

/// U4: a result without the model's window leaves the percentage unknown, and unreadable usage
/// records nothing without failing the turn.
#[test]
fn claude_usage_without_a_window_or_with_unknown_shapes_stays_unavailable() {
    let claude = Claude::new(json!({
        "usage": {"input_tokens": 10, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0},
        "rate_limit_info": {"unknown": true},
    }));
    let run = claude.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let usage = claude
        .app
        .context_usage(&claude.fixture.conversation_id)
        .unwrap();
    assert_eq!(usage.percent_used, None);
    assert_eq!(usage.gap, Some(UsageGap::WindowUnknown));
    assert_eq!(
        claude.app.provider_limits(ProviderKind::ClaudeCode).state,
        LimitsState::Unread,
        "an unknown limit event is unavailable, not an empty bucket"
    );

    let malformed = Claude::new(json!({"usage": {"input_tokens": "many"}}));
    let run = malformed.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    assert_eq!(
        malformed
            .app
            .context_usage(&malformed.fixture.conversation_id)
            .unwrap()
            .state,
        ContextState::NotReportedYet
    );
}
