//! Claude Code turns end to end against `fake-claude` (SPEC-010 REQ-070.1): the invocation
//! contract (SCN-196, SCN-244), streaming and resumption, Stop through the interrupt control
//! request, the session-start checks (SCN-240, SCN-241), sign-in (SCN-187), the off switch
//! (REQ-063.1), Steer now (SPEC-016 SCN-327, SCN-328, SCN-334), questions through the question
//! form and web access (SPEC-026 D5, D6, SCN-421, SCN-422).
use super::models::TESTED_VERSION;
use crate::agent::{
    AgentActionIntent, AgentChoice, AgentModel, AgentRun, AgentRunStatus, AgentSteeringStatus,
    ClaudeCodeSettings, ContextState, Enforcement, FollowUpHoldReason, FollowUpReceipt,
    FollowUpRequest, FollowUpState, InstallState, LimitStatus, LimitsRefresh, LimitsSource,
    LimitsState, ModelRef, ModelSource, ProviderKind, RunWorkStepKind, SignInState, UsageGap,
};
use crate::preferences::InlineChatDefaults;
use crate::review::test_support::ProposalFixture;
use crate::test_support::fake_provider;
use crate::{Cancellation, Workbench};
use rusqlite::OptionalExtension;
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

    /// Replaces the fake's script for the processes started from now on, keeping its log files.
    fn rescript(&self, mut script: Value) {
        script["log"] = json!(self.log);
        script["requests"] = json!(self.requests);
        let executable = self
            .folder
            .join(format!("claude{}", std::env::consts::EXE_SUFFIX));
        fake_provider::write_script(&executable, &script);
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
/// contract. SCN-427 (first part, SPEC-026 D10): the next turn runs in the same process and
/// session, with the question hook registered once and each message under its own `uuid`.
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
    // A Bash command may run without a sandbox, either directly or as an approved retry.
    assert_eq!(containment.weakest_label(), Some(Enforcement::NotSandboxed));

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
    assert_eq!(after(&first_argv, "--permission-mode"), Some("default"));
    assert_eq!(after(&first_argv, "--input-format"), Some("stream-json"));
    assert_eq!(after(&first_argv, "--output-format"), Some("stream-json"));
    // A specification turn works in its workspace with the commands setting on; the question
    // tool and, with web access on (the default), the web tools are always named.
    assert_eq!(
        after(&first_argv, "--tools"),
        Some("Read,Grep,Glob,Edit,Write,Bash,AskUserQuestion,Task,WebSearch,WebFetch")
    );
    assert_eq!(
        after(&first_argv, "--permission-prompt-tool"),
        Some("stdio")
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
    for credential in ["ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN"] {
        assert_eq!(
            env[credential].as_bool(),
            Some(std::env::var_os(credential).is_some()),
            "{credential}"
        );
    }
    for unchanged in ["CLAUDE_CONFIG_DIR", "CLAUDE_CODE_SIMPLE"] {
        assert_eq!(
            env[unchanged],
            json!(std::env::var(unchanged).ok()),
            "{unchanged}"
        );
    }
    // The question hook is registered first; the prompt and its context arrive as one user
    // message.
    let requests = lines(&claude.requests);
    assert_eq!(
        requests[0],
        json!({"type": "control_request", "request_id": "peer-spec-hooks", "request": {
            "subtype": "initialize", "hooks": {"PreToolUse": [{"matcher": "AskUserQuestion",
                "hookCallbackIds": ["ask_hook"], "timeout": 3600},
                {"matcher":"Task|Agent","hookCallbackIds":["subagent_hook"]},
                {"matcher":"Edit|Write","hookCallbackIds":["project_write_hook"], "timeout":3600}]}}})
    );
    assert_eq!(requests[1]["type"], "user");
    assert!(
        requests[1]["message"]["content"][0]["text"]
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
    assert_eq!(
        claude.invocations().len(),
        1,
        "one process served both turns"
    );
    let requests = lines(&claude.requests);
    let messages: Vec<&Value> = requests
        .iter()
        .filter(|line| line["type"] == "user")
        .collect();
    assert_eq!(messages.len(), 2);
    assert_ne!(messages[0]["uuid"], messages[1]["uuid"]);
    assert_eq!(
        requests
            .iter()
            .filter(|line| line["request"]["subtype"] == "initialize")
            .count(),
        1,
        "the question hook is registered once per process"
    );
    assert_eq!(second.context_id, first.context_id);
    assert_eq!(
        bound_session(&claude, &second).as_deref(),
        Some(session.as_str())
    );
}

/// The session the run's context is bound to, and whether its fence is clear.
fn bound_session(claude: &Claude, run: &AgentRun) -> Option<String> {
    claude
        .app
        .writer()
        .unwrap()
        .store
        .connection
        .query_row(
            "SELECT provider_thread_id FROM agent_continuity WHERE context_id=?1 AND pending_run_id IS NULL",
            [&run.context_id],
            |row| row.get(0),
        )
        .optional()
        .unwrap()
        .flatten()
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

/// A message that starts with a slash reaches Claude Code as the person's words, never as the
/// start of the prompt, where Claude Code would take it for one of its own commands.
#[test]
fn a_slash_message_reaches_claude_as_the_persons_words() {
    let claude = Claude::new(json!({}));
    let app = &claude.app;
    let draft = app
        .start_reply_draft(
            &claude.fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, "/ask why x")
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let run = claude.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let text = last_user_text(&claude);
    assert!(!text.trim_start().starts_with('/'), "{text}");
    assert!(text.contains("/ask why x"), "{text}");
}

/// Claude Code's skills are the packages of its skill folders, listed without Codex (turned off
/// here). A typed `$name` of one is pinned at send, and the turn's user message carries the
/// captured instructions and package folder, as OpenCode's prompt does.
#[test]
fn a_claude_turn_receives_the_captured_instructions_of_a_selected_skill() {
    let claude = Claude::new(json!({}));
    let app = &claude.app;
    app.save_provider_program(
        ProviderKind::Codex,
        crate::agent::ProviderProgram {
            enabled: false,
            executable_path: None,
        },
    )
    .unwrap();
    let package = claude
        .fixture
        .root
        .join("spec/.claude/skills/claude-inline-test");
    std::fs::create_dir_all(package.join("references")).unwrap();
    std::fs::write(
        package.join("SKILL.md"),
        "---\nname: claude-inline-test\ndescription: Inline test\n---\nAsk the hard questions in references/rules.md.\n",
    )
    .unwrap();
    std::fs::write(package.join("references/rules.md"), "Hard questions").unwrap();
    let owner =
        crate::conversations::DiscussionOwner::specification(&claude.fixture.specification_id);
    let catalog = app
        .discover_skills(&owner, None, &Cancellation::new())
        .unwrap();
    let skill = catalog
        .skills
        .iter()
        .find(|skill| skill.name == "claude-inline-test")
        .unwrap_or_else(|| panic!("{:?}", catalog.diagnostics));
    assert!(skill.is_project);
    let body = app
        .prepare_skill_mentions(
            &owner,
            None,
            "Grill me: $claude-inline-test",
            &Cancellation::new(),
        )
        .unwrap();
    assert_eq!(body, format!("Grill me: {}", skill.mention));
    let draft = app
        .start_reply_draft(
            &claude.fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, &body)
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();

    let run = claude.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let text = last_user_text(&claude);
    assert!(text.contains("Grill me: $claude-inline-test"), "{text}");
    assert!(text.contains("Ask the hard questions in references/rules.md."));
    let selected = text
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
        "Hard questions"
    );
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
    assert_eq!(stopped.error, None, "a stop is not an error");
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
    let grant = Grant::for_turn(
        Some(&workspace),
        &scratch,
        [&repository, &capture],
        crate::agent::Access::ASK,
    );
    let mut child = Invocation {
        executable: &executable,
        model: MODEL,
        effort: "low",
        session: &session,
        repository: &repository,
        context: &capture,
        scratch: &scratch,
        new_specification: None,
        project_directory: None,
        instructions: "PeerSpec permission test.",
        policy: &policy,
        grant,
        web: false,
        // Without a person to answer, nothing the rules do not allow may be asked.
        permission_mode: super::invocation::PermissionMode::DontAsk,
        mcp_servers: &[],
        parent_workspace: None,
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
    steer_follow_up_with_files(claude, run, text, &[])
}

fn steer_follow_up_with_files(
    claude: &Claude,
    run: &AgentRun,
    text: &str,
    files: &[(&str, &[u8])],
) -> (String, String) {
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
    let mut draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, text)
        .unwrap();
    for (name, bytes) in files {
        draft = app
            .add_draft_attachment(&draft.id, draft.revision, name, bytes)
            .unwrap();
    }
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
    let shot = crate::agent::capture::attachments::tests::png(64, 64);
    let claude = Claude::new(lifecycle_script(json!({})));
    let run = claude.ask(AgentActionIntent::Answer);
    let (follow_up, request) = steer_follow_up_with_files(
        &claude,
        &run,
        "Also read the tests",
        &[("shot.png", &shot), ("notes.md", b"# Notes")],
    );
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
        sent["message"]["content"][1]["text"]
            .as_str()
            .unwrap()
            .contains("Also read the tests")
    );
    assert_eq!(
        sent["message"]["content"][0],
        json!({"type":"image","source":{"type":"base64","media_type":"image/png","data":crate::agent::providers::base64::encode(&shot)}})
    );
    let folder = super::turn_folder::folder(super::turn_folder::Provider::Claude, claude.app.core.directory(), &run.context_id).unwrap();
    let copy = folder
        .context
        .join("steering")
        .join(&request)
        .join("attachments")
        .join("2-notes.md");
    assert_eq!(std::fs::read(&copy).unwrap(), b"# Notes");
    assert!(
        sent["message"]["content"][1]["text"]
            .as_str()
            .unwrap()
            .contains(serde_json::to_string(&copy).unwrap().trim_matches('"'))
    );
    assert_eq!(
        claude.app.agent_steering(&request).unwrap().unwrap().status,
        AgentSteeringStatus::Delivered
    );
    let messages = claude.app.list_messages(&run.conversation_id, 0).unwrap();
    assert!(messages.iter().any(|message| message.id == follow_up
        && message.body == "Also read the tests"
        && message.attachments.len() == 2));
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

/// A steered message selecting a skill is refused before it is written into the turn, and the
/// turn keeps taking the messages queued after it.
#[test]
fn a_steer_with_a_skill_selection_is_refused_and_the_next_is_delivered() {
    let claude = Claude::new(lifecycle_script(json!({})));
    let run = claude.ask(AgentActionIntent::Answer);
    let skill = uuid::Uuid::new_v4().to_string();
    let body = format!(
        "Use {} too.",
        crate::skill_mentions::encode(
            "review",
            &crate::test_support::absolute("/fixture/SKILL.md"),
            &"a".repeat(64),
        )
        .unwrap()
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    // Admission waits for the session start to register the live turn.
    while claude.app.steer_text(&run.run_id, &skill, &body).is_err() {
        assert!(
            Instant::now() < deadline,
            "the live turn was not registered"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let request = uuid::Uuid::new_v4().to_string();
    claude
        .app
        .steer_text(&run.run_id, &request, "Also read the tests")
        .unwrap();
    let finished = claude.await_run(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    let rejected = claude.app.agent_steering(&skill).unwrap().unwrap();
    assert_eq!(rejected.status, AgentSteeringStatus::Rejected);
    assert_eq!(
        rejected.detail.as_deref(),
        Some(
            "Claude Code can't take skill selections during a turn. The message will be sent after the turn."
        )
    );
    assert_eq!(
        claude.app.agent_steering(&request).unwrap().unwrap().status,
        AgentSteeringStatus::Delivered
    );
    assert!(
        !lines(&claude.requests)
            .iter()
            .any(|line| line["uuid"] == json!(skill)),
        "the skill steer was not written"
    );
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

/// The question tool input the fake asks with: one single choice, one with several choices.
fn question_input() -> Value {
    json!({"questions": [
        {"question": "Which colour do you prefer?", "header": "Colour", "multiSelect": false,
            "options": [{"label": "Red", "description": "Warm"},
                {"label": "Blue", "description": "Cool"}]},
        {"question": "Which rules should stay?", "header": "Rules", "multiSelect": true,
            "options": [{"label": "Retries", "description": "Retry rules"},
                {"label": "Timeouts", "description": "Timeout rules"}]}
    ]})
}

/// The control responses the fake received.
fn control_responses(claude: &Claude) -> Vec<Value> {
    lines(&claude.requests)
        .into_iter()
        .filter(|line| line["type"] == "control_response")
        .collect()
}

/// SPEC-026 D5, SCN-421 (probe 3): Claude Code's question arrives through the hook as the run's
/// question request, in the same form as Codex's; the turn waits; the answer returns as the
/// hook's `allow` with the answers keyed by question text (several labels joined with ", "), is
/// delivered when the tool result arrives, and the turn continues to its answer.
#[test]
fn scn_421_a_claude_question_is_answered_through_the_question_form() {
    let claude = Claude::new(json!({"ask": question_input()}));
    let run = claude.ask(AgentActionIntent::Answer);
    let waiting = claude.await_run(&run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let request = waiting.question_request.clone().unwrap();
    assert_eq!(request.request_id, "ask-1");
    assert!(request.is_blocking && !request.is_async_message);
    let asked: Vec<(&str, &str, bool, Vec<&str>)> = request
        .questions
        .iter()
        .map(|question| {
            (
                question.header.as_str(),
                question.question.as_str(),
                question.is_other,
                question
                    .options
                    .iter()
                    .map(|option| option.label.as_str())
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        asked,
        [
            (
                "Colour",
                "Which colour do you prefer?",
                true,
                vec!["Red", "Blue"]
            ),
            (
                "Rules",
                "Which rules should stay?",
                true,
                vec!["Retries", "Timeouts"]
            ),
        ]
    );
    assert!(control_responses(&claude).is_empty(), "the turn waits");

    let answers = vec![
        crate::agent::AgentAnswer {
            question_id: request.questions[0].id.clone(),
            answers: vec!["Blue".into()],
        },
        crate::agent::AgentAnswer {
            question_id: request.questions[1].id.clone(),
            answers: vec!["Retries".into(), "Timeouts".into()],
        },
    ];
    let draft = claude
        .app
        .save_agent_question_draft(&run.run_id, &request.request_id, 0, answers)
        .unwrap();
    claude
        .app
        .answer_agent_questions(&run.run_id, &request.request_id, draft.revision)
        .unwrap();
    let finished = claude.await_run(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    let mut input = question_input();
    input["answers"] = json!({"Which colour do you prefer?": "Blue",
        "Which rules should stay?": "Retries, Timeouts"});
    assert_eq!(
        control_responses(&claude),
        [
            json!({"type": "control_response", "response": {"subtype": "success",
            "request_id": "ask-1", "response": {"hookSpecificOutput": {
                "hookEventName": "PreToolUse", "permissionDecision": "allow",
                "permissionDecisionReason": "PeerSpec answered", "updatedInput": input}}}})
        ]
    );
    let drafts = claude.app.list_agent_question_drafts(&run.run_id).unwrap();
    assert_eq!(
        drafts[0].delivery,
        Some(crate::agent::AgentAnswerDelivery::Delivered)
    );
}

/// SPEC-026 D5: Stop while a question is open denies it, then interrupts; the run stops.
#[test]
fn stop_while_a_claude_question_is_open_denies_it_and_interrupts() {
    let claude = Claude::new(json!({"ask": question_input()}));
    let run = claude.ask(AgentActionIntent::Answer);
    claude.await_run(&run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    claude.app.stop_agent(&run.run_id).unwrap();
    let stopped = claude.await_run(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        stopped.status,
        AgentRunStatus::Stopped,
        "{:?}",
        stopped.error
    );
    let sent = lines(&claude.requests);
    let denial = sent
        .iter()
        .position(|line| line["type"] == "control_response")
        .unwrap();
    assert_eq!(
        sent[denial],
        json!({"type": "control_response", "response": {"subtype": "success",
            "request_id": "ask-1", "response": {"hookSpecificOutput": {
                "hookEventName": "PreToolUse", "permissionDecision": "deny",
                "permissionDecisionReason": "The person stopped the turn."}}}})
    );
    let interrupt = sent
        .iter()
        .position(|line| line["request"]["subtype"] == "interrupt")
        .unwrap();
    assert!(denial < interrupt);
    assert!(!claude.app.list_agent_question_drafts(&run.run_id).unwrap()[0].is_live);
}

/// An unsandboxed Bash retry waits for the person and explains the access it will use. Allow
/// returns the native input unchanged; Deny refuses the retry. Other control requests are denied.
#[test]
fn claude_permission_requests_wait_for_the_person_and_other_requests_are_denied() {
    for (label, expected) in [
        (
            crate::agent::approvals::ALLOW,
            json!({"behavior": "allow", "updatedInput": {"command": "glab mr view 7",
                "dangerouslyDisableSandbox": true}}),
        ),
        (
            crate::agent::approvals::DENY,
            json!({"behavior": "deny", "message": "The person denied this."}),
        ),
    ] {
        let claude = Claude::new(json!({"requests_before_ask": [
            {"subtype": "can_use_tool", "tool_name": "Bash",
                "input": {"command": "glab mr view 7", "dangerouslyDisableSandbox": true},
                "tool_use_id": "toolu_bash",
                "decision_reason": "Network access"},
            {"subtype": "hook_callback", "callback_id": "other_hook",
                "input": {"tool_name": "Bash", "tool_input": {}}},
            {"subtype": "mcp_message", "server_name": "x", "message": {}}
        ]}));
        let run = claude.ask(AgentActionIntent::Answer);
        let waiting = claude.await_run(&run.run_id, |run| {
            run.status == AgentRunStatus::WaitingForAnswers
        });
        let request = waiting.question_request.unwrap();
        let approval = request.approval.clone().unwrap();
        assert_eq!(approval.kind, crate::agent::AgentApprovalKind::Command);
        assert_eq!(approval.command.as_deref(), Some("glab mr view 7"));
        assert_eq!(approval.tool.as_deref(), Some("Bash"));
        assert_eq!(
            approval.reason.as_deref(),
            Some(
                "This command runs outside the sandbox and can access files and the network with your account's permissions. Network access"
            )
        );
        assert!(
            request.questions[0]
                .options
                .iter()
                .all(|option| option.label != crate::agent::approvals::ALLOW_FOR_DISCUSSION)
        );
        assert!(control_responses(&claude).is_empty(), "the turn waits");
        let draft = claude
            .app
            .save_agent_question_draft(
                &run.run_id,
                &request.request_id,
                0,
                vec![crate::agent::AgentAnswer {
                    question_id: crate::agent::approvals::QUESTION_ID.into(),
                    answers: vec![label.into()],
                }],
            )
            .unwrap();
        claude
            .app
            .answer_agent_questions(&run.run_id, &request.request_id, draft.revision)
            .unwrap();
        let finished = claude.await_run(&run.run_id, |run| !run.status.is_active());
        assert_eq!(
            finished.status,
            AgentRunStatus::Completed,
            "{:?}",
            finished.error
        );
        let reason = "PeerSpec does not allow this request in a discussion turn.";
        assert_eq!(
            control_responses(&claude),
            [
                json!({"type": "control_response", "response": {"subtype": "success",
                    "request_id": "other-0", "response": expected}}),
                json!({"type": "control_response", "response": {"subtype": "success",
                    "request_id": "other-1", "response": {"hookSpecificOutput": {
                        "hookEventName": "PreToolUse", "permissionDecision": "deny",
                        "permissionDecisionReason": reason}}}}),
                json!({"type": "control_response", "response": {"subtype": "error",
                    "request_id": "other-2", "error": reason}}),
            ]
        );
    }
}

/// Full access launches in native bypass mode and records the lack of command and file
/// containment. If the provider still requests permission for a file or command, PeerSpec
/// accepts valid requests without an approval card; unsupported callbacks remain denied.
#[test]
fn claude_full_access_allows_permission_requests_without_holding_them() {
    let claude = Claude::new(json!({}));
    let outside = claude.app.data_directory().join("outside.md");
    claude.rescript(json!({"requests_before_ask": [
        {"subtype": "can_use_tool", "tool_name": "Bash",
            "input": {"command": "glab mr view 7"}, "tool_use_id": "toolu_bash"},
        {"subtype": "mcp_message", "server_name": "x", "message": {}},
        {"subtype": "can_use_tool", "tool_name": "Write",
            "input": {"file_path": outside, "content": "x"}, "tool_use_id": "toolu_write"}
    ]}));
    claude
        .app
        .save_default_access(crate::agent::Access::FULL)
        .unwrap();
    let run = claude.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    assert!(run.question_request.is_none());
    assert!(
        claude
            .app
            .list_agent_question_drafts(&run.run_id)
            .unwrap()
            .is_empty()
    );
    let reason = "PeerSpec does not allow this request in a discussion turn.";
    let responses = control_responses(&claude);
    assert_eq!(
        responses[..2],
        [
            json!({"type": "control_response", "response": {"subtype": "success",
                "request_id": "other-0", "response": {"behavior": "allow",
                    "updatedInput": {"command": "glab mr view 7"}}}}),
            json!({"type": "control_response", "response": {"subtype": "error",
                "request_id": "other-1", "error": reason}}),
        ]
    );
    assert_eq!(responses[2]["response"]["request_id"], "other-2");
    assert_eq!(responses[2]["response"]["response"]["behavior"], "allow");
    assert_eq!(
        responses[2]["response"]["response"]["updatedInput"]["file_path"],
        json!(outside)
    );
    let invocations = claude.invocations();
    let arguments = argv(&invocations[0]);
    assert_eq!(
        after(&arguments, "--permission-mode"),
        Some("bypassPermissions")
    );
    let containment = claude
        .app
        .agent_run_containment(&run.run_id)
        .unwrap()
        .unwrap();
    for tool_class in [
        crate::agent::policy::ToolClass::ShellCommands,
        crate::agent::policy::ToolClass::FileTools,
    ] {
        assert!(containment.properties.iter().any(|row| {
            row.tool_class == tool_class
                && row.enforcement == Enforcement::NotSandboxed
                && !row.probed
        }));
    }
}

/// A legacy Full access binding cannot silently resume with native bypass. The new session
/// starts with the discussion replayed, and returning to Ask replaces it again.
#[test]
fn a_legacy_claude_full_access_session_is_replaced() {
    let claude = Claude::new(json!({}));
    claude
        .app
        .save_default_access(crate::agent::Access::FULL)
        .unwrap();
    let initial = claude.finished(AgentActionIntent::Answer);
    assert_eq!(
        initial.status,
        AgentRunStatus::Completed,
        "{:?}",
        initial.error
    );
    let legacy_session = bound_session(&claude, &initial).unwrap();
    claude
        .app
        .writer()
        .unwrap()
        .store
        .connection
        .execute(
            "UPDATE agent_continuity SET boundary=json_remove(boundary,'$.native_execution') WHERE context_id=?1",
            [&initial.context_id],
        )
        .unwrap();

    let native = claude.finished(AgentActionIntent::Answer);
    assert_eq!(
        native.status,
        AgentRunStatus::Completed,
        "{:?}",
        native.error
    );
    let native_session = bound_session(&claude, &native).unwrap();
    assert_ne!(legacy_session, native_session);
    assert!(last_user_text(&claude).contains("Fake Claude answer"));

    claude
        .app
        .save_default_access(crate::agent::Access::ASK)
        .unwrap();
    let ask = claude.finished(AgentActionIntent::Answer);
    assert_eq!(ask.status, AgentRunStatus::Completed, "{:?}", ask.error);
    assert_ne!(bound_session(&claude, &ask).unwrap(), native_session);
    let invocations = claude.invocations();
    let native_args = argv(&invocations[1]);
    let ask_args = argv(&invocations[2]);
    assert_eq!(
        after(&native_args, "--session-id"),
        Some(native_session.as_str())
    );
    assert_eq!(
        after(&native_args, "--permission-mode"),
        Some("bypassPermissions")
    );
    assert_eq!(after(&ask_args, "--permission-mode"), Some("default"));
    assert!(ask_args.iter().any(|arg| arg == "--restricted"));
}

/// Stop while an approval is open denies it, then interrupts; the run stops.
#[test]
fn stop_while_a_claude_approval_is_open_denies_it() {
    let claude = Claude::new(json!({"requests_before_ask": [
        {"subtype": "can_use_tool", "tool_name": "WebFetch",
            "input": {"url": "https://gitlab.com/group/project"}, "tool_use_id": "toolu_fetch"}
    ]}));
    let run = claude.ask(AgentActionIntent::Answer);
    let waiting = claude.await_run(&run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let approval = waiting.question_request.unwrap().approval.unwrap();
    assert_eq!(
        approval.kind,
        crate::agent::AgentApprovalKind::NetworkAccess
    );
    assert_eq!(approval.network_host.as_deref(), Some("gitlab.com"));
    claude.app.stop_agent(&run.run_id).unwrap();
    let stopped = claude.await_run(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        stopped.status,
        AgentRunStatus::Stopped,
        "{:?}",
        stopped.error
    );
    assert_eq!(
        control_responses(&claude)[0],
        json!({"type": "control_response", "response": {"subtype": "success",
            "request_id": "other-0", "response": {"behavior": "deny",
                "message": "The person stopped the turn."}}})
    );
}

/// SPEC-026 D5: a refused hook registration does not stop the turn. The run's details say the
/// agent could not ask questions, and a hook callback that still arrives is denied with the
/// reason, so no question is published.
#[test]
fn a_refused_question_hook_continues_the_turn_with_a_notice() {
    let claude = Claude::new(json!({"hooks": "refuse", "ask": question_input()}));
    // Full access has no scoped file-write hook. Only the optional question hook was refused.
    claude
        .app
        .save_default_access(crate::agent::Access::FULL)
        .unwrap();
    let run = claude.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    assert!(run.question_request.is_none());
    let notice = "Claude Code did not accept PeerSpec's question hook, so the agent could not ask questions in this turn.";
    let steps = claude.app.run_work_steps(&run.run_id).unwrap().unwrap();
    let notices: Vec<&str> = steps
        .iter()
        .filter(|step| step.kind == RunWorkStepKind::Notice)
        .map(|step| step.label.as_str())
        .collect();
    assert_eq!(notices, [notice]);
    assert_eq!(
        control_responses(&claude),
        [
            json!({"type": "control_response", "response": {"subtype": "success",
            "request_id": "ask-1", "response": {"hookSpecificOutput": {
                "hookEventName": "PreToolUse", "permissionDecision": "deny",
                "permissionDecisionReason": notice}}}})
        ]
    );
}

/// Scoped in-place access needs the file-write boundary even when the message asks for an answer.
#[test]
fn a_refused_scoped_write_hook_fails_the_turn() {
    let claude = Claude::new(json!({"hooks": "refuse"}));
    let run = claude.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Failed);
    assert!(
        run.error
            .as_deref()
            .is_some_and(|message| message.contains("refused the selected-project file boundary"))
    );
    assert!(run.question_request.is_none());
}

/// SPEC-026 D6, SCN-422 (probe 4): with web access on (the default) the turn names the web tools,
/// records web search as enabled, says so in the turn context and lists every query and URL in
/// the run's details; turned off, the next turn names no web tool and says the web is off.
#[test]
fn scn_422_claude_web_access_follows_the_switch_and_lists_queries_and_urls() {
    let claude = Claude::new(json!({"web": {"query": "Rust 1.0 release date",
        "url": "https://blog.rust-lang.org/2015/05/15/Rust-1.0.html"}}));
    assert!(
        claude
            .app
            .provider_web_access(ProviderKind::ClaudeCode)
            .unwrap()
    );
    let first = claude.finished(AgentActionIntent::Answer);
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    let steps = claude.app.run_work_steps(&first.run_id).unwrap().unwrap();
    let web: Vec<(RunWorkStepKind, Option<&str>)> = steps
        .iter()
        .filter(|step| {
            matches!(
                step.kind,
                RunWorkStepKind::WebSearch | RunWorkStepKind::WebFetch
            )
        })
        .map(|step| (step.kind, step.detail.as_deref()))
        .collect();
    assert_eq!(
        web,
        [
            (RunWorkStepKind::WebSearch, Some("Rust 1.0 release date")),
            (
                RunWorkStepKind::WebFetch,
                Some("https://blog.rust-lang.org/2015/05/15/Rust-1.0.html")
            ),
        ]
    );
    let web_search = |run_id: &str| {
        claude
            .app
            .agent_run_containment(run_id)
            .unwrap()
            .unwrap()
            .integrations
            .iter()
            .find(|record| record.integration == crate::agent::Integration::WebSearch)
            .unwrap()
            .state
    };
    assert_eq!(
        web_search(&first.run_id),
        crate::agent::IntegrationState::Enabled
    );
    assert!(last_user_text(&claude).contains("Web: on"));

    claude
        .app
        .save_provider_web_access(ProviderKind::ClaudeCode, false)
        .unwrap();
    assert!(
        !claude
            .app
            .provider_web_access(ProviderKind::ClaudeCode)
            .unwrap()
    );
    let second = claude.finished(AgentActionIntent::Answer);
    assert_eq!(
        second.status,
        AgentRunStatus::Completed,
        "{:?}",
        second.error
    );
    let second_argv = argv(&claude.invocations()[1]);
    assert!(!after(&second_argv, "--tools").unwrap().contains("Web"));
    assert!(!after(&second_argv, "--settings").unwrap().contains("Web"));
    assert!(last_user_text(&claude).contains("Web: off —"));
    assert_eq!(
        web_search(&second.run_id),
        crate::agent::IntegrationState::Disabled
    );
}

/// SPEC-026 D14, REQ-154.2 (SCN-430, core part): a Claude Code turn in a discussion whose agent
/// context is bound to Codex opens a new context and runs a new session; the Codex binding
/// refused it before.
#[test]
fn scn_430_a_claude_turn_after_a_codex_context_opens_a_new_context() {
    let claude = Claude::new(json!({}));
    let first = claude.finished(AgentActionIntent::Answer);
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    // Make the context a Codex one: bound to Codex, its latest run asked a Codex model.
    {
        let writer = claude.app.writer().unwrap();
        let connection = &writer.store.connection;
        assert_eq!(
            connection
                .execute(
                    "UPDATE agent_continuity SET provider='codex' WHERE context_id=?1",
                    [&first.context_id],
                )
                .unwrap(),
            1
        );
        connection
            .execute(
                "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.requested_model',json(?2))
                 WHERE id=?1",
                rusqlite::params![
                    first.run_id,
                    serde_json::to_string(&ModelRef::codex("gpt-test")).unwrap()
                ],
            )
            .unwrap();
    }
    let second = claude.finished(AgentActionIntent::Answer);
    assert_eq!(
        second.status,
        AgentRunStatus::Completed,
        "{:?}",
        second.error
    );
    assert_ne!(second.context_id, first.context_id);
    let second_argv = argv(&claude.invocations()[1]);
    assert_eq!(after(&second_argv, "--resume"), None);
    assert!(second_argv.iter().any(|a| a == "--session-id"));
}

/// SPEC-026 D4, D7, SCN-419, SCN-420 with Claude Code: a rewording reaches the resumed session
/// once, as a marked application section of the next user message, and the run records it as
/// updated; a later turn carries neither the instructions nor the constant paths. After Claude
/// Code reports a compaction the next turn states them again.
#[test]
fn scn_419_changed_instructions_reach_a_claude_session_once_and_compaction_resends_them() {
    use crate::agent::instructions::AgentInstructionsDelivery;
    // The fourth turn of the one process reports a compaction.
    let claude = Claude::new(json!({"turns": [{}, {}, {}, {"compact": true}]}));
    let delivery = |run: &AgentRun| {
        claude
            .app
            .agent_run_input(&run.run_id)
            .unwrap()
            .unwrap()
            .instructions_delivery
    };
    let update = "<peerspec_instructions kind=\"application\">\nPeerSpec's instructions for this discussion are now:\n";
    let first = claude.finished(AgentActionIntent::Answer);
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    let text = last_user_text(&claude);
    assert!(text.contains("Repository (read-only):"), "{text}");
    assert!(!text.contains(update), "{text}");
    assert_eq!(delivery(&first), AgentInstructionsDelivery::Initial);

    // A PeerSpec update reworded the instructions the session received.
    claude
        .app
        .writer()
        .unwrap()
        .store
        .connection
        .execute(
            "UPDATE agent_continuity SET delivered=json_set(delivered,'$.instructions_digest','sha256:earlier')",
            [],
        )
        .unwrap();
    let reworded = claude.finished(AgentActionIntent::Answer);
    assert_eq!(
        reworded.status,
        AgentRunStatus::Completed,
        "{:?}",
        reworded.error
    );
    let text = last_user_text(&claude);
    assert!(text.contains(update), "{text}");
    assert!(!text.contains("Repository (read-only):"), "{text}");
    assert_eq!(delivery(&reworded), AgentInstructionsDelivery::Updated);

    let unchanged = claude.finished(AgentActionIntent::Answer);
    assert_eq!(
        unchanged.status,
        AgentRunStatus::Completed,
        "{:?}",
        unchanged.error
    );
    let text = last_user_text(&claude);
    assert!(!text.contains(update), "{text}");
    assert_eq!(delivery(&unchanged), AgentInstructionsDelivery::Unchanged);
    assert_eq!(
        claude
            .app
            .agent_run_input(&unchanged.run_id)
            .unwrap()
            .unwrap()
            .instructions,
        None
    );

    let compacting = claude.finished(AgentActionIntent::Answer);
    assert_eq!(
        compacting.status,
        AgentRunStatus::Completed,
        "{:?}",
        compacting.error
    );
    let after = claude.finished(AgentActionIntent::Answer);
    assert_eq!(after.status, AgentRunStatus::Completed, "{:?}", after.error);
    let text = last_user_text(&claude);
    assert!(text.contains(update), "{text}");
    assert!(text.contains("Repository (read-only):"), "{text}");
    assert_eq!(delivery(&after), AgentInstructionsDelivery::Updated);
    assert_eq!(
        claude.invocations().len(),
        1,
        "one process served every turn"
    );
}

/// The fence of the run's context: the run it waits for, if any.
fn pending_run(claude: &Claude, run: &AgentRun) -> Option<String> {
    claude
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
        .optional()
        .unwrap()
        .flatten()
}

/// Waits until `condition` holds, at most 10 s.
fn eventually(mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

/// SPEC-026 D10, REQ-152, SCN-427: turning web access off changes the turn's tools, so the next
/// turn restarts the process with `--resume` for the same session; a changed model is switched
/// in place with `set_model` and confirmed by that turn's `system/init`, without a restart.
#[test]
fn scn_427_a_grant_change_restarts_with_resume_and_a_model_change_switches_in_place() {
    let claude = Claude::new(json!({}));
    let first = claude.finished(AgentActionIntent::Answer);
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    let session = after(&argv(&claude.invocations()[0]), "--session-id")
        .unwrap()
        .to_owned();

    claude
        .app
        .save_provider_web_access(ProviderKind::ClaudeCode, false)
        .unwrap();
    let second = claude.finished(AgentActionIntent::Answer);
    assert_eq!(
        second.status,
        AgentRunStatus::Completed,
        "{:?}",
        second.error
    );
    let invocations = claude.invocations();
    assert_eq!(
        invocations.len(),
        2,
        "the tools change restarted the process"
    );
    let restarted = argv(&invocations[1]);
    assert_eq!(after(&restarted, "--resume"), Some(session.as_str()));
    assert!(!after(&restarted, "--tools").unwrap().contains("WebFetch"));
    assert!(crate::platform::fixtures::process_is_gone(
        invocations[0]["pid"].as_u64().unwrap() as u32
    ));

    let sonnet = ModelRef {
        provider: ProviderKind::ClaudeCode,
        model_id: "claude-sonnet-5-5".into(),
    };
    let third = finished_with(
        &claude,
        AgentChoice {
            model: sonnet.clone(),
            reasoning_effort: "low".into(),
            integrations: None,
        },
    );
    assert_eq!(third.status, AgentRunStatus::Completed, "{:?}", third.error);
    assert_eq!(third.effective_model, Some(sonnet));
    assert_eq!(claude.invocations().len(), 2, "the model changed in place");
    let switched: Vec<Value> = lines(&claude.requests)
        .into_iter()
        .filter(|line| line["request"]["subtype"] == "set_model")
        .collect();
    assert_eq!(switched.len(), 1);
    assert_eq!(switched[0]["request"]["model"], "claude-sonnet-5-5");
    assert_eq!(
        bound_session(&claude, &third).as_deref(),
        Some(session.as_str())
    );
}

/// SCN-427 (last part): an idle process stops after the idle limit, and the next turn resumes
/// the session in a new process.
#[test]
fn scn_427_an_idle_process_stops_and_the_next_turn_resumes_the_session() {
    let claude = Claude::new(json!({}));
    claude
        .app
        .core
        .claude_processes()
        .set_idle_limit(Duration::from_millis(300));
    let first = claude.finished(AgentActionIntent::Answer);
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    let pid = claude.invocations()[0]["pid"].as_u64().unwrap() as u32;
    assert!(eventually(|| claude
        .app
        .core
        .claude_processes()
        .live_count()
        == 0));
    assert!(eventually(|| crate::platform::fixtures::process_is_gone(
        pid
    )));
    let session = after(&argv(&claude.invocations()[0]), "--session-id")
        .unwrap()
        .to_owned();

    let second = claude.finished(AgentActionIntent::Answer);
    assert_eq!(
        second.status,
        AgentRunStatus::Completed,
        "{:?}",
        second.error
    );
    let invocations = claude.invocations();
    assert_eq!(invocations.len(), 2);
    assert_eq!(
        after(&argv(&invocations[1]), "--resume"),
        Some(session.as_str())
    );
}

/// REQ-152, D10: Stop interrupts the turn and keeps the process; the next turn runs in it.
#[test]
fn stop_keeps_the_process_and_the_next_turn_runs_in_it() {
    let claude = Claude::new(json!({"turns": [{"wait_for_interrupt": true}, {}]}));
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
    // The interrupted message had started, so the session holds it and resumes.
    assert_eq!(pending_run(&claude, &stopped), None);

    let next = claude.finished(AgentActionIntent::Answer);
    assert_eq!(next.status, AgentRunStatus::Completed, "{:?}", next.error);
    assert_eq!(
        claude.invocations().len(),
        1,
        "the interrupted process served the next turn"
    );
}

/// D10 (probe 6): the fence clears on the message's `started` lifecycle event, not at process
/// start or `system/init`. A message only `queued` when the process dies leaves the fence set,
/// so the context is not resumed: the next turn ends it and starts a new Claude Code session in a
/// new context, without a notice (SPEC-026 D14).
#[test]
fn the_fence_clears_only_when_the_message_started() {
    let claude = Claude::new(json!({"turns": [{"own_lifecycle": "queued", "die": true}]}));
    let run = claude.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Failed);
    assert!(
        run.error
            .as_deref()
            .unwrap()
            .contains("ended without a result"),
        "{:?}",
        run.error
    );
    assert_eq!(
        pending_run(&claude, &run).as_deref(),
        Some(run.run_id.as_str())
    );
    // The interrupted turn showed nothing, so it is retried once on its own.
    claude.rescript(json!({}));
    let next = crate::agent::retries::await_automatic_retry(&claude.app, &run.run_id);
    assert_eq!(next.status, AgentRunStatus::Completed, "{:?}", next.error);
    assert_ne!(next.context_id, run.context_id);
    let invocations = claude.invocations();
    assert_eq!(invocations.len(), 2);
    let (died, started) = (argv(&invocations[0]), argv(&invocations[1]));
    assert_eq!(after(&started, "--resume"), None);
    assert!(after(&started, "--session-id").is_some());
    assert_ne!(
        after(&started, "--session-id"),
        after(&died, "--session-id")
    );
    let steps = claude.app.run_work_steps(&next.run_id).unwrap().unwrap();
    let notices: Vec<&str> = steps
        .iter()
        .filter(|step| step.kind == RunWorkStepKind::Notice)
        .map(|step| step.label.as_str())
        .collect();
    assert!(notices.is_empty(), "{notices:?}");
}

/// D10: a process that dies after its message started fails the turn; the context holds the
/// message, so the next turn (its automatic retry) restarts the process with `--resume`.
#[test]
fn a_process_that_dies_mid_turn_fails_it_and_the_next_turn_restarts() {
    let claude = Claude::new(json!({"turns": [{}, {"die": true}]}));
    let first = claude.finished(AgentActionIntent::Answer);
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    let session = after(&argv(&claude.invocations()[0]), "--session-id")
        .unwrap()
        .to_owned();
    let died = claude.finished(AgentActionIntent::Answer);
    assert_eq!(died.status, AgentRunStatus::Failed);
    assert_eq!(pending_run(&claude, &died), None);

    let next = crate::agent::retries::await_automatic_retry(&claude.app, &died.run_id);
    assert_eq!(next.status, AgentRunStatus::Completed, "{:?}", next.error);
    let invocations = claude.invocations();
    assert_eq!(invocations.len(), 2);
    assert_eq!(
        after(&argv(&invocations[1]), "--resume"),
        Some(session.as_str())
    );
}

/// Probe 3 in a long-lived process: the hook registered with the process's first turn still
/// answers a question asked in a later turn, and is not registered again.
#[test]
fn the_question_hook_registered_once_answers_in_a_later_turn() {
    let one = json!({"questions": [question_input()["questions"][0].clone()]});
    let claude = Claude::new(json!({"turns": [{}, {"ask": one}]}));
    let first = claude.finished(AgentActionIntent::Answer);
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    let run = claude.ask(AgentActionIntent::Answer);
    let waiting = claude.await_run(&run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let request = waiting.question_request.clone().unwrap();
    let answers = vec![crate::agent::AgentAnswer {
        question_id: request.questions[0].id.clone(),
        answers: vec!["Blue".into()],
    }];
    let draft = claude
        .app
        .save_agent_question_draft(&run.run_id, &request.request_id, 0, answers)
        .unwrap();
    claude
        .app
        .answer_agent_questions(&run.run_id, &request.request_id, draft.revision)
        .unwrap();
    let finished = claude.await_run(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    let responses = control_responses(&claude);
    assert_eq!(responses.len(), 1);
    assert_eq!(
        responses[0]["response"]["response"]["hookSpecificOutput"]["updatedInput"]["answers"],
        json!({"Which colour do you prefer?": "Blue"})
    );
    assert_eq!(claude.invocations().len(), 1);
    assert_eq!(
        lines(&claude.requests)
            .iter()
            .filter(|line| line["request"]["subtype"] == "initialize")
            .count(),
        1
    );
}

/// SCN-327 in a long-lived process: a message steered into the second turn is told apart from
/// that turn's own message by its `uuid` and posted when it started.
#[test]
fn steering_into_a_later_turn_of_the_process_is_delivered() {
    let claude = Claude::new(json!({"turns": [{}, lifecycle_script(json!({}))]}));
    let first = claude.finished(AgentActionIntent::Answer);
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    let run = claude.ask(AgentActionIntent::Answer);
    let (_, request) = steer_follow_up(&claude, &run, "Also read the tests");
    let finished = claude.await_run(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    assert_eq!(
        claude.app.agent_steering(&request).unwrap().unwrap().status,
        AgentSteeringStatus::Delivered
    );
    assert_eq!(claude.invocations().len(), 1);
}

/// D10, D3: the process works with the context's stable folder, not a run's own: its scratch
/// (`TMPDIR`, an added folder with an `Edit` rule) and its turn context folder are the same for
/// every turn, the turn context names them, and no run's capture is an added folder.
#[test]
fn turns_use_the_context_stable_scratch_and_turn_context() {
    let claude = Claude::new(json!({}));
    let first = claude.finished(AgentActionIntent::Answer);
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    let invocation = &claude.invocations()[0];
    let arguments = argv(invocation);
    let folder =
        crate::agent::workspace::context_directory(claude.app.core.directory(), &first.context_id)
            .unwrap()
            .join("claude-turn");
    let scratch = crate::platform::canonicalize(&folder.join("scratch")).unwrap();
    let context = crate::platform::canonicalize(&folder.join("context")).unwrap();
    let added: Vec<&str> = arguments
        .iter()
        .enumerate()
        .filter(|(_, argument)| *argument == "--add-dir")
        .map(|(index, _)| arguments[index + 1].as_str())
        .collect();
    assert!(added.contains(&scratch.to_str().unwrap()), "{added:?}");
    assert!(added.contains(&context.to_str().unwrap()), "{added:?}");
    assert!(
        !added.iter().any(|folder| folder.contains("agent-runs")),
        "{added:?}"
    );
    assert_eq!(invocation["env"]["TMPDIR"], json!(scratch));
    let text = last_user_text(&claude);
    assert!(
        text.contains(&format!("Scratch: {}", scratch.display())),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "Turn context: {}",
            context.join("turn-context.json").display()
        )),
        "{text}"
    );
    assert!(context.join("turn-context.json").is_file());

    let second = claude.finished(AgentActionIntent::Answer);
    assert_eq!(
        second.status,
        AgentRunStatus::Completed,
        "{:?}",
        second.error
    );
    assert!(last_user_text(&claude).contains(&format!("Scratch: {}", scratch.display())));
    assert_eq!(claude.invocations().len(), 1);
}

/// Attachments: a message of only attachments reaches Claude Code with each image as a base64
/// image block before the text; a file that is not an image is listed in the text by a path inside
/// the context's folder, which Claude Code reads (the folder is added for reading), and the copy is
/// kept there for later turns.
#[test]
fn images_are_base64_blocks_before_the_text_and_files_are_listed_in_the_readable_folder() {
    use crate::agent::capture::attachments::tests::{png, post};
    let claude = Claude::new(json!({}));
    let shot = png(64, 64);
    post(
        &claude.app,
        &claude.fixture,
        "",
        &[("shot.png", &shot), ("notes.md", b"# Notes")],
    );
    let run = claude.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let user = lines(&claude.requests)
        .into_iter()
        .rev()
        .find(|line| line["type"] == "user")
        .unwrap();
    let content = user["message"]["content"].as_array().unwrap();
    assert_eq!(content.len(), 2, "{content:?}");
    assert_eq!(
        content[0],
        json!({"type":"image","source":{"type":"base64","media_type":"image/png",
            "data":crate::agent::providers::base64::encode(&shot)}})
    );
    assert_eq!(content[1]["type"], "text");
    let context = crate::platform::canonicalize(
        &crate::agent::workspace::context_directory(claude.app.core.directory(), &run.context_id)
            .unwrap()
            .join("claude-turn")
            .join("context"),
    )
    .unwrap();
    let copy = context
        .join("attachments")
        .join(&run.run_id)
        .join("2-notes.md");
    assert_eq!(std::fs::read(&copy).unwrap(), b"# Notes");
    let text = content[1]["text"].as_str().unwrap();
    let escaped = serde_json::to_string(&copy).unwrap();
    assert!(
        text.contains(escaped.trim_matches('"')),
        "{escaped} not in {text}"
    );
}

/// Compact now (`/compact`) on a Claude Code context: the command goes as a user message into the
/// process that serves the context's turns, a `compact_boundary` before its `result` is the
/// compaction and clears what the context is on record as having received, and a `result`
/// without one is nothing to compact. Nothing is posted to the discussion, and the process stays
/// for the next turn.
#[test]
fn compact_now_sends_the_command_in_the_contexts_process_and_posts_nothing() {
    let claude = Claude::new(json!({"turns": [{}, {"compact": true}, {}]}));
    let conversation_id = &claude.fixture.conversation_id;
    let first = claude.finished(AgentActionIntent::Answer);
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    let messages = claude.app.list_messages(conversation_id, 0).unwrap().len();
    let delivered = || -> Option<String> {
        claude
            .fixture
            .database()
            .query_row(
                "SELECT delivered FROM agent_continuity WHERE context_id=?1",
                [&first.context_id],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert!(delivered().is_some());

    let compact = || {
        claude
            .app
            .compact_agent_context(conversation_id, &Cancellation::new())
            .unwrap()
    };
    assert_eq!(compact(), crate::agent::CompactionOutcome::Compacted);
    assert_eq!(delivered(), None);
    assert_eq!(compact(), crate::agent::CompactionOutcome::NothingToCompact);
    assert_eq!(
        claude.app.list_messages(conversation_id, 0).unwrap().len(),
        messages
    );
    assert_eq!(
        claude.invocations().len(),
        1,
        "one process served everything"
    );
    let commands = lines(&claude.requests)
        .into_iter()
        .filter(|line| {
            line["type"] == "user" && line["message"]["content"][0]["text"] == "/compact"
        })
        .count();
    assert_eq!(commands, 2);
}

/// Compaction resumes a Full access session without commands, edit tools or web access. The
/// next discussion turn resumes the same session with its native Full access restored.
#[test]
fn compact_now_uses_a_read_only_process_for_full_access() {
    let claude = Claude::new(json!({}));
    claude
        .app
        .save_default_access(crate::agent::Access::FULL)
        .unwrap();
    let first = claude.finished(AgentActionIntent::Answer);
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    let session = bound_session(&claude, &first).unwrap();

    claude.rescript(json!({"compact": true}));
    assert_eq!(
        claude
            .app
            .compact_agent_context(&claude.fixture.conversation_id, &Cancellation::new())
            .unwrap(),
        crate::agent::CompactionOutcome::Compacted
    );
    let compact = argv(&claude.invocations()[1]);
    assert_eq!(after(&compact, "--resume"), Some(session.as_str()));
    assert_eq!(after(&compact, "--permission-mode"), Some("dontAsk"));
    assert_eq!(
        after(&compact, "--tools"),
        Some("Read,Grep,Glob,AskUserQuestion")
    );
    assert!(!compact.iter().any(|arg| arg == "--mcp-config"));

    claude.rescript(json!({}));
    let second = claude.finished(AgentActionIntent::Answer);
    assert_eq!(
        second.status,
        AgentRunStatus::Completed,
        "{:?}",
        second.error
    );
    let next = argv(&claude.invocations()[2]);
    assert_eq!(after(&next, "--resume"), Some(session.as_str()));
    assert_eq!(after(&next, "--permission-mode"), Some("bypassPermissions"));
    assert!(
        after(&next, "--tools")
            .unwrap()
            .split(',')
            .any(|tool| tool == "Bash")
    );
}

/// Claude Code receives explicit image attachments while generated design pictures remain
/// optional files. The next turn does not repeat their request entry.
#[test]
fn a_design_picture_is_optional_while_an_attachment_is_an_image_block() {
    use crate::agent::capture::attachments::tests::{design_entry, png, post, post_design_request};
    let claude = Claude::new(json!({}));
    let picture = png(393, 852);
    let own = png(320, 200);
    post_design_request(&claude.app, &claude.fixture, &[("own.png", &own)], &picture);
    let run = claude.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let user = |requests: &Path| {
        lines(requests)
            .into_iter()
            .rev()
            .find(|line| line["type"] == "user")
            .unwrap()["message"]["content"]
            .as_array()
            .unwrap()
            .clone()
    };
    let content = user(&claude.requests);
    assert_eq!(content.len(), 2, "{content:?}");
    assert_eq!(
        content[0],
        json!({"type":"image","source":{"type":"base64","media_type":"image/png",
            "data":crate::agent::providers::base64::encode(&own)}})
    );
    let entry = design_entry(content[1]["text"].as_str().unwrap()).unwrap();
    assert_eq!(entry["images"][0]["given_as_image"], false);
    assert!(
        entry["images"][0]["path"]
            .as_str()
            .unwrap()
            .ends_with("2-screen-1.png")
    );

    post(&claude.app, &claude.fixture, "Now smaller", &[]);
    let next = claude.finished(AgentActionIntent::Answer);
    assert_eq!(next.status, AgentRunStatus::Completed, "{:?}", next.error);
    let content = user(&claude.requests);
    assert_eq!(content.len(), 1, "{content:?}");
    assert!(design_entry(content[0]["text"].as_str().unwrap()).is_none());
}

/// A restricted project turn writes its selected project directly, while a callback for a
/// protected file (PeerSpec's data folder) is denied without asking.
#[test]
fn direct_project_file_hook_enforces_the_boundary_in_ask() {
    let claude = Claude::new(json!({}));
    let project = claude.fixture.root.join("project");
    std::fs::create_dir(&project).unwrap();
    let project = crate::platform::canonicalize(&project).unwrap();
    let outside = claude.app.data_directory().join("outside.md");
    std::fs::write(&outside, "Keep outside unchanged").unwrap();
    let id = claude
        .app
        .add_project(
            project.to_str().unwrap(),
            "Direct project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap()
        .project_id;
    let callback = |path: &Path| {
        json!({"subtype":"hook_callback","callback_id":"project_write_hook",
        "input":{"tool_name":"Write","tool_input":{"file_path":path}}})
    };
    claude.rescript(json!({
        "requests_before_ask":[callback(&project.join("created.md")),callback(&outside),
            {"subtype":"hook_callback","callback_id":"subagent_hook","input":{"tool_name":"Agent",
                "tool_input":{"description":"Read","run_in_background":true}}}],
        "edits":{"write":[{"path":"created.md","text":"Direct project bytes\n"}]},
        "output":"Updated the project directly.",
    }));
    let draft = claude
        .app
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::project(&id),
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let draft = claude
        .app
        .save_draft(&draft.id, draft.revision, "", "Write the project file")
        .unwrap();
    let receipt = claude
        .app
        .submit_and_act(crate::agent::SubmitRequest {
            draft_id: draft.id,
            draft_revision: draft.revision,
            submission_id: uuid::Uuid::new_v4().to_string(),
            content_digest: "direct-project-hook".into(),
            to: crate::conversations::ComposerRecipient::OwnAgent,
            answer_only: false,
            choice: None,
            refinement_id: None,
        })
        .unwrap();
    let crate::agent::SubmitAction::TurnStarted { run_id } = receipt.action else {
        panic!("expected a project turn")
    };
    let completed = claude.await_run(&run_id, |run| !run.status.is_active());
    assert_eq!(
        completed.status,
        AgentRunStatus::Completed,
        "{:?}",
        completed.error
    );
    assert_eq!(
        std::fs::read_to_string(project.join("created.md")).unwrap(),
        "Direct project bytes\n"
    );
    assert_eq!(
        std::fs::read_to_string(outside).unwrap(),
        "Keep outside unchanged"
    );
    assert!(
        claude
            .app
            .list_creation_proposals(&receipt.conversation_id)
            .unwrap()
            .is_empty()
    );
    let requests = lines(&claude.requests);
    let response = |id: &str| {
        requests
            .iter()
            .find(|line| line["response"]["request_id"] == id)
            .unwrap()["response"]["response"]["hookSpecificOutput"]
            .clone()
    };
    assert_eq!(response("other-0")["permissionDecision"], "allow");
    assert_eq!(response("other-1")["permissionDecision"], "deny");
    // A subagent runs in the foreground and is not allowed past the permission checks by it.
    assert_eq!(
        response("other-2"),
        json!({"hookEventName":"PreToolUse",
            "updatedInput":{"description":"Read","run_in_background":false}})
    );
    let initialization = requests
        .iter()
        .find(|line| line["request"]["subtype"] == "initialize")
        .unwrap();
    assert_eq!(
        initialization["request"]["hooks"]["PreToolUse"][2]["matcher"],
        "Edit|Write"
    );
}

/// The second agent's reading and its answer to the person run in one process and session of its
/// own, started with one set of read tools; the second message carries only what is new.
#[test]
fn the_second_agent_reads_and_answers_in_one_session_beside_the_main_one() {
    let claude = Claude::new(json!({}));
    let conversation_id = claude.fixture.conversation_id.clone();
    claude
        .app
        .set_companion(
            &conversation_id,
            InlineChatDefaults {
                model: claude_model(),
                reasoning_effort: "low".into(),
            },
        )
        .unwrap();
    let main = claude.finished(AgentActionIntent::Answer);
    let newest = |kind: &str| -> AgentRun {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let run: Option<String> = claude
                .app
                .writer()
                .unwrap()
                .store
                .connection
                .query_row(
                    "SELECT run_id FROM companion_runs WHERE kind=?1",
                    [kind],
                    |row| row.get(0),
                )
                .optional()
                .unwrap();
            if let Some(run) = run {
                return claude.await_run(&run, |run| !run.status.is_active());
            }
            assert!(Instant::now() < deadline, "no {kind}");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let reading = newest("reading");
    assert_eq!(reading.status, AgentRunStatus::Completed, "{:?}", reading.error);
    assert_ne!(reading.context_id, main.context_id);
    let folder = |run: &AgentRun| {
        crate::agent::workspace::context_directory(claude.app.core.directory(), &run.context_id)
            .unwrap()
    };
    claude
        .app
        .clear_storage(&Cancellation::new(), Duration::ZERO)
        .unwrap();
    assert!(folder(&reading).is_dir(), "cleanup leaves its folder");

    let app = &claude.app;
    let draft = app
        .start_reply_draft(&conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "", "And what do you think?")
        .unwrap();
    app.submit_and_act(crate::agent::SubmitRequest {
        submission_id: uuid::Uuid::new_v4().to_string(),
        draft_id: draft.id,
        draft_revision: draft.revision,
        content_digest: "digest".into(),
        to: crate::conversations::ComposerRecipient::SecondAgent,
        answer_only: true,
        choice: None,
        refinement_id: None,
    })
    .unwrap();
    let reply = newest("reply");
    assert_eq!(reply.status, AgentRunStatus::Completed, "{:?}", reply.error);
    assert_eq!(reply.context_id, reading.context_id);

    let invocations = claude.invocations();
    assert_eq!(invocations.len(), 2, "one process for each agent");
    let second = argv(&invocations[1]);
    assert_eq!(
        after(&second, "--tools"),
        Some("Read,Grep,Glob,WebSearch,WebFetch")
    );
    assert_eq!(after(&second, "--permission-mode"), Some("dontAsk"));
    assert_eq!(
        bound_session(&claude, &reply).as_deref(),
        after(&second, "--session-id")
    );
    assert_ne!(
        bound_session(&claude, &main),
        bound_session(&claude, &reply)
    );
    let texts: Vec<String> = lines(&claude.requests)
        .iter()
        .filter(|line| line["type"] == "user")
        .map(|line| line["message"]["content"][0]["text"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(texts.len(), 3);
    assert!(texts[1].contains("peerspec_companion"), "{}", texts[1]);
    assert_eq!(texts[1].matches("Fake Claude answer").count(), 1);
    assert!(texts[2].contains("And what do you think?"));
    for held in ["Fake Claude answer", "peerspec_companion"] {
        assert!(!texts[2].contains(held), "{held}: {}", texts[2]);
    }

    app.remove_companion(&conversation_id).unwrap();
    assert!(!folder(&reading).exists(), "its folder goes with it");
}

/// Brings a scripted second agent into the discussion of `claude`, which contributes once and is then
/// silent.
fn bring_in_second_agent(claude: &Claude) {
    use crate::agent::providers::fake::{self, Line, rehearse};
    // An answer that still settles would be read too.
    assert!(eventually(|| {
        crate::execution::recover_lock(&claude.app.agents.active)
            .values()
            .all(|run| run.worker.is_finished())
    }));
    let discussion = &claude.fixture.conversation_id;
    rehearse(discussion, [], [Line::Say("No.".into()), Line::Silence]);
    claude
        .app
        .set_companion(
            discussion,
            InlineChatDefaults {
                model: ModelRef {
                    provider: ProviderKind::Fake,
                    model_id: fake::MODEL.into(),
                },
                reasoning_effort: "standard".into(),
            },
        )
        .unwrap();
}

/// The main agent's automatic answer to the second agent, once it ended.
fn automatic_turn(claude: &Claude) -> AgentRun {
    let deadline = Instant::now() + Duration::from_secs(30);
    let run_id = loop {
        let found: Option<String> = claude
            .app
            .core
            .reads()
            .unwrap()
            .query_row("SELECT run_id FROM exchange_turns", [], |row| row.get(0))
            .optional()
            .unwrap();
        if let Some(run_id) = found {
            break run_id;
        }
        assert!(Instant::now() < deadline, "the main agent did not answer");
        std::thread::sleep(Duration::from_millis(10));
    };
    claude.await_run(&run_id, |run| !run.status.is_active())
}

/// The main agent's automatic turn is the ordinary turn of its discussion in the same process: the
/// same arguments, tools, settings and hooks. Only what the hook answers differs: it refuses
/// everything but reading there, and decides nothing in the person's turns.
#[test]
fn an_automatic_turn_is_launched_like_the_ordinary_one_and_changes_nothing() {
    for mode in [
        crate::agent::AgentMode::Ask,
        crate::agent::AgentMode::AutoReview,
        crate::agent::AgentMode::FullAccess,
    ] {
        let hook = |tool: &str| {
            json!({"subtype": "hook_callback", "callback_id": "reading_hook",
                "input": {"tool_name": tool, "tool_input": {}}})
        };
        let refused = [
            hook("Edit"),
            hook("Write"),
            hook("Bash"),
            hook("Agent"),
            hook("AskUserQuestion"),
            hook("mcp__peerspec-flow__save"),
            hook("mcp__peerspecs__save"),
            json!({"subtype": "hook_callback", "callback_id": "ask_hook",
                "input": {"tool_name": "AskUserQuestion", "tool_input": question_input()}}),
            json!({"subtype": "hook_callback", "callback_id": "subagent_hook",
                "input": {"tool_name": "Agent", "tool_input": {}}}),
            json!({"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "ls"},
                "tool_use_id": "t"}),
        ];
        let mut asked = refused.to_vec();
        asked.push(hook("mcp__peerspec__look_at_design"));
        let claude = Claude::new(json!({"turns": [
            {"requests_before_ask": [hook("Edit")]}, {"requests_before_ask": asked}]}));
        claude
            .app
            .save_default_access(crate::agent::Access::new(mode))
            .unwrap();
        bring_in_second_agent(&claude);
        let ordinary = claude.finished(AgentActionIntent::Answer);
        let automatic = automatic_turn(&claude);
        assert_eq!(
            automatic.status,
            AgentRunStatus::Completed,
            "{:?}",
            automatic.error
        );
        assert_eq!(automatic.context_id, ordinary.context_id);
        assert_eq!(claude.invocations().len(), 1, "one process served both");

        let responses = control_responses(&claude);
        let answer = |response: &Value| response["response"]["response"].clone();
        assert_eq!(answer(&responses[0]), json!({}), "the person's turn");
        for (request, response) in refused.iter().zip(&responses[1..]) {
            let answer = answer(response);
            assert!(
                answer["behavior"] == "deny"
                    || answer["hookSpecificOutput"]["permissionDecision"] == "deny",
                "{request}: {answer}"
            );
        }
        assert_eq!(answer(responses.last().unwrap()), json!({}));
        assert_eq!(responses.len(), 1 + refused.len() + 1);
    }
}

/// Bringing in a second agent starts the process again once, with the same command line and one more
/// hook; without one the registration is what it was.
#[test]
fn a_second_agent_adds_one_hook_and_nothing_to_the_command_line() {
    let claude = Claude::new(json!({}));
    claude.finished(AgentActionIntent::Answer);
    bring_in_second_agent(&claude);
    claude.finished(AgentActionIntent::Answer);
    automatic_turn(&claude);
    let invocations = claude.invocations();
    assert_eq!(invocations.len(), 2);
    let arguments = |index: usize| {
        let mut arguments = argv(&invocations[index]);
        let session = arguments
            .iter()
            .position(|argument| argument == "--session-id" || argument == "--resume")
            .unwrap();
        arguments.drain(session..session + 2);
        arguments
    };
    assert_eq!(arguments(0), arguments(1));
    let hooks: Vec<Value> = lines(&claude.requests)
        .into_iter()
        .filter(|line| line["request"]["subtype"] == "initialize")
        .map(|line| line["request"]["hooks"]["PreToolUse"].clone())
        .collect();
    let alone = super::turn::hook_registration(true)["request"]["hooks"]["PreToolUse"].clone();
    assert_eq!(hooks[0], alone);
    let mut both = alone.as_array().unwrap().clone();
    both.push(json!({"matcher": "^(?!(Read|Grep|Glob|WebSearch|WebFetch)$)",
        "hookCallbackIds": ["reading_hook"], "onFailure": "block"}));
    assert_eq!(hooks[1], json!(both));
}

/// A Claude Code that would run a tool when the hook fails gets no automatic turn. The person's own
/// turns go on.
#[test]
fn an_automatic_turn_needs_a_confirmed_hook() {
    let claude = Claude::new(json!({"hooks": "old"}));
    bring_in_second_agent(&claude);
    let ordinary = claude.finished(AgentActionIntent::Answer);
    assert_eq!(ordinary.status, AgentRunStatus::Completed);
    let automatic = automatic_turn(&claude);
    assert_eq!(automatic.status, AgentRunStatus::Failed);
    let sent = lines(&claude.requests)
        .iter()
        .filter(|line| line["type"] == "user")
        .count();
    assert_eq!(sent, 1, "nothing was sent");
    let again = claude.finished(AgentActionIntent::Answer);
    assert_eq!(again.status, AgentRunStatus::Completed, "{:?}", again.error);
}

/// With a second agent, a refused hook registration costs the person's own turn no more than without
/// one; only the automatic turn is refused.
#[test]
fn a_refused_registration_leaves_the_persons_turn_alone() {
    let claude = Claude::new(json!({"hooks": "refuse"}));
    claude
        .app
        .save_default_access(crate::agent::Access::FULL)
        .unwrap();
    bring_in_second_agent(&claude);
    let ordinary = claude.finished(AgentActionIntent::Answer);
    assert_eq!(
        ordinary.status,
        AgentRunStatus::Completed,
        "{:?}",
        ordinary.error
    );
    let steps = claude
        .app
        .run_work_steps(&ordinary.run_id)
        .unwrap()
        .unwrap();
    assert!(
        steps
            .iter()
            .any(|step| step.kind == RunWorkStepKind::Notice)
    );
    assert_eq!(automatic_turn(&claude).status, AgentRunStatus::Failed);
}
