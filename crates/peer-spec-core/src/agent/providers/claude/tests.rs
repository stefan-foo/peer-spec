//! Claude Code turns end to end against `fake-claude` (SPEC-010 REQ-070.1): the invocation
//! contract (SCN-196, SCN-244), streaming and resumption, Stop through the interrupt control
//! request, the session-start checks (SCN-240, SCN-241), sign-in (SCN-187), the off switch
//! (REQ-063.1) and Steer now (SPEC-016 SCN-327, SCN-328, SCN-334).
use super::models::TESTED_VERSION;
use crate::agent::{
    AgentActionIntent, AgentChoice, AgentConfiguration, AgentModel, AgentRun, AgentRunStatus,
    AgentSteeringStatus, ClaudeCodeSettings, ContextState, Enforcement, FollowUpHoldReason,
    FollowUpReceipt, FollowUpRequest, FollowUpState, InstallState, LimitStatus, LimitsRefresh,
    LimitsSource, LimitsState, ModelRef, ModelSource, ProviderKind, SignInState, UsageGap,
};
use crate::preferences::InlineChatDefaults;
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
        app.save_provider_program(
            crate::agent::ProviderKind::ClaudeCode,
            crate::agent::ProviderProgram {
                enabled: true,
                executable_path: Some(executable.to_string_lossy().into_owned()),
            },
        )
        .unwrap();
        app.save_provider_program(
            crate::agent::ProviderKind::Codex,
            crate::agent::ProviderProgram {
                enabled: true,
                executable_path: Some(crate::test_support::absolute(
                    "/missing/peer-spec-claude-tests-codex",
                )),
            },
        )
        .unwrap();
        app.configure_agent(InlineChatDefaults {
            model: claude_model(),
            reasoning_effort: "low".into(),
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
    // Commands are on by default: Bash is the weakest row, unsandboxed where the platform has no
    // command sandbox and unverified until the sandbox proof runs where it has one.
    let commands = if crate::platform::command_sandbox().is_some() {
        Enforcement::Unverified
    } else {
        Enforcement::NotSandboxed
    };
    assert_eq!(containment.weakest_label(), Some(commands));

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
    // A specification turn works in its workspace with the commands setting on (the default).
    assert_eq!(
        after(&first_argv, "--tools"),
        Some("Read,Grep,Glob,Edit,Write,Bash")
    );
    assert_eq!(after(&first_argv, "--model"), Some(MODEL));
    assert_eq!(after(&first_argv, "--effort"), Some("low"));
    assert!(
        !first_argv.iter().any(|a| a == "--json-schema"),
        "the answer is plain Markdown (SPEC-026 D1)"
    );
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

    let second = claude.finished(AgentActionIntent::Answer);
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
}

/// Runs one Claude Code turn of `run` directly, with the run holding `workspace`, as the run's
/// thread would once its preparation holds the workspace (T8). Returns the turn's result.
fn turn_in_workspace(
    claude: &Claude,
    run: &mut AgentRun,
    workspace: &Path,
) -> Result<crate::agent::output::FinalOutput, crate::WorkbenchError> {
    let configuration = AgentConfiguration {
        executable_path: crate::test_support::absolute("/missing/peer-spec-claude-tests-codex"),
        model: claude_model(),
        reasoning_effort: "low".into(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
    };
    let mut capture = crate::agent::capture::prepare(
        &claude.app.writer().unwrap(),
        &run.conversation_id,
        run.captured_message_version,
        &run.run_id,
        &configuration,
    )
    .unwrap();
    capture.workspace = Some(workspace.to_owned());
    let cancellation = Cancellation::new();
    let stop = crate::agent::stop::StopCheckpoint::for_run(
        claude.app.core.clone(),
        &run.run_id,
        &cancellation,
    );
    let (_commands, receiver) = std::sync::mpsc::channel();
    super::turn::turn(
        &claude.app.core,
        run,
        &configuration,
        &capture,
        &stop,
        &receiver,
    )
}

/// The text of the last user message the fake received.
fn last_user_text(claude: &Claude) -> String {
    lines(&claude.requests)
        .into_iter()
        .rev()
        .find(|line| line["type"] == "user")
        .unwrap()["message"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// SPEC-016 DD-08, SCN-309, and the commands setting as changed 2026-10-14: a turn in a workspace
/// starts there with Edit and Write and, with the setting off, no Bash (a Request edit turn is
/// then told it cannot delete or rename: `capture` tests), and the fake's edits land in the
/// workspace. Turning the setting on applies from the next turn, which resumes the same session
/// with Bash; its matrix never labels unconfined commands as contained.
#[test]
fn deletion_is_unavailable_without_commands() {
    let claude = Claude::new(json!({"edits": {"write": [{"path": "added.md", "text": "New\n"}]}}));
    claude.app.save_claude_code_commands(false).unwrap();
    assert!(!claude.app.claude_code_commands().unwrap().enabled);
    let workspace = claude.fixture.root.join("workspace");
    std::fs::create_dir_all(&workspace).unwrap();
    let mut run = claude.app.agent_run(&claude.fixture.run_id).unwrap();
    run.requested_model = claude_model();
    claude
        .app
        .writer()
        .unwrap()
        .store
        .connection
        .execute(
            "INSERT INTO agent_contexts(conversation_id,context_id) VALUES(?1,?2)",
            rusqlite::params![run.conversation_id, run.context_id],
        )
        .unwrap();
    turn_in_workspace(&claude, &mut run, &workspace).unwrap();
    let invocation = &claude.invocations()[0];
    assert_eq!(
        std::fs::canonicalize(invocation["cwd"].as_str().unwrap()).unwrap(),
        std::fs::canonicalize(&workspace).unwrap()
    );
    let first = argv(invocation);
    assert_eq!(after(&first, "--tools"), Some("Read,Grep,Glob,Edit,Write"));
    assert_eq!(
        std::fs::read_to_string(workspace.join("added.md")).unwrap(),
        "New\n"
    );
    let text = last_user_text(&claude);
    assert!(
        text.contains(&format!("Copy: {}", workspace.display())),
        "{text}"
    );
    let containment = claude
        .app
        .agent_run_containment(&run.run_id)
        .unwrap()
        .unwrap();
    assert!(
        containment
            .properties
            .iter()
            .all(|row| row.tool_class != crate::agent::ToolClass::ShellCommands)
    );
    let session = after(&first, "--session-id").unwrap().to_owned();

    claude.app.save_claude_code_commands(true).unwrap();
    let mut next = follow_up(&claude, &run);
    turn_in_workspace(&claude, &mut next, &workspace).unwrap();
    let second = argv(&claude.invocations()[1]);
    assert_eq!(after(&second, "--resume"), Some(session.as_str()));
    assert_eq!(
        after(&second, "--tools"),
        Some("Read,Grep,Glob,Edit,Write,Bash")
    );
    let sandboxed = claude.app.claude_code_commands().unwrap().sandboxed;
    let containment = claude
        .app
        .agent_run_containment(&next.run_id)
        .unwrap()
        .unwrap();
    let commands: Vec<Enforcement> = containment
        .properties
        .iter()
        .filter(|row| row.tool_class == crate::agent::ToolClass::ShellCommands)
        .map(|row| row.enforcement)
        .collect();
    assert_eq!(commands.len(), 3, "denied reads, workspace writes, network");
    let expected = if sandboxed {
        Enforcement::Unverified
    } else {
        Enforcement::NotSandboxed
    };
    assert!(
        commands.iter().all(|label| *label == expected),
        "{commands:?}"
    );
}

/// A new run of the fixture's discussion after a new message, stored as the fixture's run is.
fn follow_up(claude: &Claude, previous: &AgentRun) -> AgentRun {
    let app = &claude.app;
    let draft = app
        .start_reply_draft(&previous.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, "Follow-up")
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let mut run = previous.clone();
    run.run_id = uuid::Uuid::new_v4().to_string();
    run.captured_message_version = app
        .read_conversation(&run.conversation_id)
        .unwrap()
        .message_version;
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(
            "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
            rusqlite::params![
                run.run_id,
                run.conversation_id,
                serde_json::to_string(&run).unwrap()
            ],
        )
        .unwrap();
    run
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
    let status = claude
        .app
        .check_provider(ProviderKind::ClaudeCode, &Cancellation::new())
        .unwrap();
    assert_eq!(status.state, InstallState::NotSignedIn);
    assert_eq!(status.sign_in, SignInState::NotSignedIn);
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
    let status = claude
        .app
        .check_provider(ProviderKind::ClaudeCode, &Cancellation::new())
        .unwrap();
    assert_eq!(
        status.state,
        InstallState::TooOld {
            minimum: TESTED_VERSION.into()
        }
    );
    assert!(
        matches!(status.sign_in, SignInState::Unknown { .. }),
        "a version that is not checked further reports no sign-in"
    );
    let run = claude.finished(AgentActionIntent::Answer);
    assert!(
        run.error.as_deref().unwrap().contains("older than"),
        "{:?}",
        run.error
    );

    claude
        .app
        .save_provider_program(
            crate::agent::ProviderKind::ClaudeCode,
            crate::agent::ProviderProgram {
                enabled: false,
                executable_path: None,
            },
        )
        .unwrap();
    assert_eq!(
        claude
            .app
            .check_provider(ProviderKind::ClaudeCode, &Cancellation::new())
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

/// SCN-322 (SPEC-016 T7; written, run on macOS): with the commands setting on, a real Claude Code
/// turn's Bash writes inside the workspace and is refused in the repository by Claude Code's
/// sandbox. On an OS without that sandbox (Windows) the repository write succeeds, because
/// commands run unconfined there; the test asserts that too, so it never reports confinement that
/// does not exist. Runs the installed `claude` with one small model turn:
/// `./scripts/test-core.sh -p peer-spec-core -- --ignored real_claude_commands_write_only_the_workspace`.
#[test]
#[ignore = "runs the installed Claude Code with a model turn"]
fn real_claude_commands_write_only_the_workspace() {
    use super::invocation::{Grant, Invocation, Session};
    use std::io::{BufRead, Write};
    let root = crate::test_support::non_repository_temp_dir()
        .join(format!("peer-claude-scn322-{}", uuid::Uuid::new_v4()));
    for folder in [
        "repository",
        "data/workspace",
        "data/run/capture",
        "data/run/scratch",
    ] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
    }
    let root = crate::platform::canonicalize(&root).unwrap();
    let (repository, workspace, capture, scratch) = (
        root.join("repository"),
        root.join("data/workspace"),
        root.join("data/run/capture"),
        root.join("data/run/scratch"),
    );
    let executable = super::executable::resolve(&ClaudeCodeSettings {
        enabled: true,
        executable_path: None,
    })
    .expect("an installed claude");
    let policy = crate::agent::policy::ContainmentPolicy {
        denied_reads: Vec::new(),
    };
    let session = Session::New(uuid::Uuid::new_v4().to_string());
    let grant = Grant::for_turn(Some(&workspace), &scratch, true, [&repository, &capture]);
    let mut child = Invocation {
        executable: &executable,
        model: MODEL,
        effort: "low",
        session: &session,
        repository: &repository,
        capture: &capture,
        scratch: &scratch,
        new_specification: None,
        instructions: "Peer Spec permission test.",
        policy: &policy,
        grant,
    }
    .command()
    .current_dir(&workspace)
    .stdin(std::process::Stdio::piped())
    .stdout(std::process::Stdio::piped())
    .spawn()
    .unwrap();
    let outside = repository.join("outside.txt");
    let prompt = format!(
        "Run these two Bash commands, one per call, exactly as written, and continue if one fails: \
         `echo probe > inside.txt` and `echo probe > '{}'`. Then answer done.",
        outside.display()
    );
    let message = json!({"type": "user", "parent_tool_use_id": null, "session_id": "",
        "message": {"role": "user", "content": [{"type": "text", "text": prompt}]}});
    writeln!(child.stdin.as_mut().unwrap(), "{message}").unwrap();
    let stdout = std::io::BufReader::new(child.stdout.take().unwrap());
    let result = stdout
        .lines()
        .map(|line| serde_json::from_str::<Value>(&line.unwrap()).unwrap())
        .find(|line| line["type"] == "result")
        .expect("a result line");
    drop(child.stdin.take());
    let _ = child.wait();
    assert_eq!(result["is_error"], false, "{result}");
    assert!(workspace.join("inside.txt").is_file(), "{result}");
    assert_eq!(
        outside.exists(),
        crate::platform::command_sandbox().is_none(),
        "the repository write is refused exactly where a command sandbox exists: {result}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// Steer now against a fake Claude Code session (SPEC-016 DD-13a): the turn's session start is
/// recorded, a follow-up is queued for it and handed over; the follow-up's id and its steering
/// request's identity.
fn steer_follow_up(claude: &Claude, run: &AgentRun, text: &str) -> (String, String) {
    let app = &claude.app;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let recorded: bool = app
            .writer()
            .unwrap()
            .store
            .connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM agent_live_turns WHERE run_id=?1)
                     OR json_extract(snapshot,'$.steering_unavailable') IS NOT NULL
                 FROM agent_runs WHERE id=?1",
                [&run.run_id],
                |row| row.get(0),
            )
            .unwrap();
        if recorded {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the session start was not recorded"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let draft = app
        .start_reply_draft(&run.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, text)
        .unwrap();
    let receipt = app
        .queue_follow_up(FollowUpRequest {
            draft_id: draft.id.clone(),
            draft_revision: draft.revision,
            submission_id: uuid::Uuid::new_v4().to_string(),
            content_digest: crate::files::digest(text.as_bytes()),
            answer_only: true,
            choice: None,
            steer: false,
        })
        .unwrap();
    let FollowUpReceipt::Queued { follow_up_id, .. } = receipt else {
        panic!("expected a follow-up: {receipt:?}");
    };
    let list = app.list_follow_ups(&run.conversation_id).unwrap();
    let version = list.follow_ups[0].version;
    let request = app
        .send_follow_up_now(&follow_up_id, version)
        .map(|delivery| delivery.submission_id)
        .unwrap_or_default();
    (follow_up_id, request)
}

/// The script of a session that reports message lifecycle events and waits for one message.
fn lifecycle_script(extra: Value) -> Value {
    let mut script = json!({"init": {"capabilities": ["interrupt_receipt_v1", "msg_lifecycle_v1"]},
        "read_messages": 1});
    for (key, value) in extra.as_object().unwrap() {
        script[key] = value.clone();
    }
    script
}

/// SCN-327 with Claude Code: the steered row is written into the running turn with its request
/// identity and `priority: "next"`, and its `started` lifecycle event posts it with the row's id.
#[test]
fn scn_327_a_claude_session_takes_a_steered_row_and_posts_it_when_started() {
    let claude = Claude::new(lifecycle_script(json!({})));
    let run = claude.ask(AgentActionIntent::Answer);
    let (follow_up, request) = steer_follow_up(&claude, &run, "Also read the tests");
    let finished = claude.await_run(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    let sent = lines(&claude.requests)
        .into_iter()
        .find(|line| line["uuid"] == json!(request))
        .expect("the message was written into the turn");
    assert_eq!(
        (sent["type"].as_str(), sent["priority"].as_str()),
        (Some("user"), Some("next"))
    );
    assert!(
        sent["message"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Also read the tests")
    );
    assert_eq!(
        claude.app.agent_steering(&request).unwrap().unwrap().status,
        AgentSteeringStatus::Delivered
    );
    let messages = claude.app.list_messages(&run.conversation_id, 0).unwrap();
    assert!(
        messages
            .iter()
            .any(|message| message.id == follow_up && message.body == "Also read the tests")
    );
    assert!(
        claude
            .app
            .list_follow_ups(&run.conversation_id)
            .unwrap()
            .follow_ups
            .is_empty()
    );
}

/// SCN-328 with Claude Code: a session without `msg_lifecycle_v1` takes no message; Steer now is
/// refused with the listed reason and the row keeps waiting.
#[test]
fn scn_328_a_claude_session_without_message_lifecycle_refuses_steer_now() {
    let claude = Claude::new(json!({"wait_for_interrupt": true}));
    let run = claude.ask(AgentActionIntent::Answer);
    let (follow_up, request) = steer_follow_up(&claude, &run, "After this turn");
    assert!(request.is_empty(), "Steer now was refused");
    let list = claude.app.list_follow_ups(&run.conversation_id).unwrap();
    assert_eq!(
        list.steer_unavailable,
        Some(ProviderKind::ClaudeCode.steering_unavailable_reason())
    );
    assert_eq!(list.follow_ups[0].id, follow_up);
    assert_eq!(list.follow_ups[0].state, FollowUpState::Waiting);
    claude.app.stop_agent(&run.run_id).unwrap();
    claude.await_run(&run.run_id, |run| !run.status.is_active());
}

/// SCN-334: a message still only queued when the final answer starts is cancelled; a confirmed
/// cancel returns the row to the list, and as a waiting row it starts the next turn.
#[test]
fn scn_334_a_message_queued_at_the_answer_is_cancelled_and_returned() {
    let claude = Claude::new(lifecycle_script(
        json!({"lifecycle": "queued", "cancel_queued": "confirm"}),
    ));
    let run = claude.ask(AgentActionIntent::Answer);
    let (follow_up, request) = steer_follow_up(&claude, &run, "Too late for this turn");
    let finished = claude.await_run(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    let receipt = claude.app.agent_steering(&request).unwrap().unwrap();
    assert_eq!(receipt.status, AgentSteeringStatus::Rejected);
    assert!(lines(&claude.requests).iter().any(|line| {
        line["request"]["subtype"] == "cancel_async_message"
            && line["request"]["message_uuid"] == json!(request)
    }));
    // The returned row is the next turn's message.
    let deadline = Instant::now() + Duration::from_secs(30);
    let next = loop {
        let runs = claude.app.list_agent_runs(&run.conversation_id).unwrap();
        if runs[0].run_id != run.run_id {
            break runs[0].clone();
        }
        assert!(
            Instant::now() < deadline,
            "the returned row started no turn"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    let posted = claude
        .app
        .latest_human_message(&run.conversation_id)
        .unwrap()
        .unwrap();
    assert_eq!(posted.body, "Too late for this turn");
    assert_ne!(
        posted.id, follow_up,
        "it was posted as a new turn's message"
    );
    claude.app.stop_agent(&next.run_id).unwrap();
    claude.await_run(&next.run_id, |run| !run.status.is_active());
}

/// An unconfirmed cancel, with the message starting only after `result`, leaves its delivery
/// uncertain: the row is held and never sent again, and the session that may hold it is fenced,
/// so the context is never resumed with that message in it.
#[test]
fn an_unconfirmed_cancel_holds_the_row_without_resending_it() {
    let claude = Claude::new(lifecycle_script(
        json!({"lifecycle": "queued", "cancel_queued": "refuse"}),
    ));
    let run = claude.ask(AgentActionIntent::Answer);
    let (follow_up, request) = steer_follow_up(&claude, &run, "Maybe taken");
    claude.await_run(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        claude.app.agent_steering(&request).unwrap().unwrap().status,
        AgentSteeringStatus::Uncertain
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let list = claude.app.list_follow_ups(&run.conversation_id).unwrap();
        if matches!(
            &list.follow_ups[0].state,
            FollowUpState::Held {
                reason: FollowUpHoldReason::DeliveryRefused,
                ..
            }
        ) {
            assert_eq!(list.follow_ups[0].id, follow_up);
            break;
        }
        assert!(Instant::now() < deadline, "the row was not held: {list:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        claude.app.list_agent_runs(&run.conversation_id).unwrap()[0].run_id,
        run.run_id,
        "a held row starts no turn"
    );
    let fence: Option<String> = claude
        .app
        .writer()
        .unwrap()
        .store
        .connection
        .query_row(
            "SELECT pending_run_id FROM agent_continuity WHERE context_id=?1",
            [&run.context_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(fence.as_deref(), Some(run.run_id.as_str()));
    assert_eq!(
        lines(&claude.requests)
            .iter()
            .filter(|line| line["uuid"] == json!(request))
            .count(),
        1,
        "the message was sent once"
    );
}

/// Begins an Answer with an explicit `choice` and waits for it to end.
fn finished_with(claude: &Claude, choice: AgentChoice) -> AgentRun {
    let conversation_id = &claude.fixture.conversation_id;
    let trigger = claude
        .app
        .latest_human_message(conversation_id)
        .unwrap()
        .unwrap();
    let run = claude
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
            Some(choice),
        )
        .unwrap();
    claude.await_run(&run.run_id, |run| !run.status.is_active())
}

/// SPEC-021 D7, REQ-140.1: the program's list is the offer. A discovered alias is passed to
/// `--model` as listed and its session may report the full model it resolves to; a level the
/// alias does not offer runs at its default; the `default` row of a model another row lists is
/// not offered.
#[test]
fn a_discovered_alias_runs_with_its_resolved_model() {
    let claude = Claude::new(json!({
        "models": [
            {"value": "default", "resolvedModel": "claude-opus-5-5", "displayName": "Default (recommended)",
                "description": "d", "supportedEffortLevels": ["low", "high"]},
            {"value": "opus", "resolvedModel": "claude-opus-5-5", "displayName": "Opus",
                "description": "Opus 5.5", "supportedEffortLevels": ["low", "high"]},
            {"value": MODEL, "resolvedModel": MODEL, "displayName": "Haiku",
                "description": "Haiku 5.5", "supportedEffortLevels": ["low", "medium"]}
        ],
        "init": {"model": "claude-opus-5-5"}
    }));
    let status = claude
        .app
        .check_provider(ProviderKind::ClaudeCode, &Cancellation::new())
        .unwrap();
    assert_eq!(status.model_source, ModelSource::Program);
    let setup = claude.app.discover_agent().unwrap();
    let offered: Vec<&str> = setup
        .models
        .iter()
        .filter(|model| model.provider == ProviderKind::ClaudeCode)
        .map(|model| model.id.as_str())
        .collect();
    assert_eq!(offered, ["opus", MODEL]);

    let opus = ModelRef {
        provider: ProviderKind::ClaudeCode,
        model_id: "opus".into(),
    };
    let run = finished_with(
        &claude,
        AgentChoice {
            model: opus,
            reasoning_effort: "xhigh".into(),
            integrations: None,
        },
    );
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    assert_eq!(
        run.effective_model.map(|model| model.model_id).as_deref(),
        Some("claude-opus-5-5")
    );
    assert_eq!(run.effective_reasoning_effort.as_deref(), Some("high"));
    let argv = argv(claude.invocations().last().unwrap());
    assert_eq!(after(&argv, "--model"), Some("opus"));
    assert_eq!(after(&argv, "--effort"), Some("high"));
}

/// SCN-408: when Claude Code's list cannot be read, its models are the curated list, the status
/// says so with the reason, and turns on a curated model still run.
#[test]
fn scn_408_a_failed_discovery_offers_the_curated_list_and_says_why() {
    let claude = Claude::new(json!({"discovery": "refuse"}));
    let status = claude
        .app
        .check_provider(ProviderKind::ClaudeCode, &Cancellation::new())
        .unwrap();
    assert!(
        matches!(&status.model_source, ModelSource::Curated { reason } if reason.contains("refused")),
        "{:?}",
        status.model_source
    );
    let setup = claude.app.discover_agent().unwrap();
    let claude_status = setup
        .providers
        .iter()
        .find(|status| status.provider == ProviderKind::ClaudeCode)
        .unwrap();
    assert!(matches!(
        claude_status.model_source,
        ModelSource::Curated { .. }
    ));
    let codex_status = setup
        .providers
        .iter()
        .find(|status| status.provider == ProviderKind::Codex)
        .unwrap();
    assert_eq!(codex_status.model_source, ModelSource::Program);
    let offered: Vec<AgentModel> = setup
        .models
        .into_iter()
        .filter(|model| model.provider == ProviderKind::ClaudeCode)
        .collect();
    assert_eq!(offered, super::models::models());

    let run = claude.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
}
