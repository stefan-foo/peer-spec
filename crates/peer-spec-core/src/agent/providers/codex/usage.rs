//! Decodes Codex's `thread/tokenUsage/updated` notification into a context usage report
//! (SPEC-012 D5). The turn session has already matched the notification's `threadId` and
//! `turnId` to the run, so the report belongs to the run's context.
//!
//! The footprint is `tokenUsage.last.totalTokens`, the last request's total (an interpretation of
//! the schema pending the user's real runs, U8); `tokenUsage.total` is the thread's cumulative
//! count and never the numerator (R2.1). A null or zero `modelContextWindow` is unknown. A count
//! or window that is present but not a non-negative integer rejects the whole report, which never
//! fails the turn: the previous observation stays.
use crate::agent::usage::{TokenCounts, UsageReport};
use serde_json::Value;

/// The report a `thread/tokenUsage/updated` notification carries, or `None` when it is invalid.
pub(super) fn report(params: &Value) -> Option<UsageReport> {
    let usage = &params["tokenUsage"];
    let last = counts(&usage["last"])?;
    let footprint = last.total?;
    let cumulative = match &usage["total"] {
        Value::Null => None,
        total => Some(counts(total)?),
    };
    let window = match &usage["modelContextWindow"] {
        Value::Null => None,
        window => Some(window.as_u64()?),
    };
    Some(UsageReport::new(footprint, window, false, last, cumulative))
}

/// One `TokenUsageBreakdown`; `None` when it is not an object or a present count is invalid.
fn counts(value: &Value) -> Option<TokenCounts> {
    if !value.is_object() {
        return None;
    }
    let field = |key: &str| -> Result<Option<u64>, ()> {
        match &value[key] {
            Value::Null => Ok(None),
            count => count.as_u64().map(Some).ok_or(()),
        }
    };
    Some(TokenCounts {
        input: field("inputTokens").ok()?,
        cached_input: field("cachedInputTokens").ok()?,
        cache_write_input: field("cacheWriteInputTokens").ok()?,
        output: field("outputTokens").ok()?,
        reasoning_output: field("reasoningOutputTokens").ok()?,
        total: field("totalTokens").ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::limits::{
        LimitBucket, LimitWindow, LimitWindowSlot, LimitsRead, LimitsReadOutcome,
    };
    use crate::agent::stop::StopCheckpoint;
    use crate::agent::{
        AgentCaptureState, AgentConfiguration, AgentRunStatus, ContextState, LimitsState,
        ProviderKind, UsageGap, capture,
    };
    use crate::review::test_support::ProposalFixture;
    use crate::{Cancellation, Workbench};
    use serde_json::json;
    use std::sync::mpsc;

    const THREAD: &str = "fixture-thread";
    const TURN: &str = "fixture-turn";

    fn breakdown(total: i64) -> Value {
        json!({"cachedInputTokens": 1000, "inputTokens": total - 200, "outputTokens": 200,
            "reasoningOutputTokens": 50, "totalTokens": total})
    }

    fn token_usage(thread: &str, total: i64, window: Value) -> Value {
        json!({"method": "thread/tokenUsage/updated", "params": {"threadId": thread, "turnId": TURN,
            "tokenUsage": {"last": breakdown(total), "total": breakdown(total * 4), "modelContextWindow": window}}})
    }

    #[test]
    fn reports_follow_the_schema_and_invalid_counts_are_rejected() {
        let report = report(&token_usage(THREAD, 155_000, json!(250_000))["params"]).unwrap();
        assert_eq!(report.footprint_tokens, 155_000);
        assert_eq!(report.window_tokens, Some(250_000));
        assert!(!report.approximate);
        assert_eq!(report.last.cached_input, Some(1000));
        assert_eq!(
            report.last.cache_write_input, None,
            "absent is unavailable, not zero"
        );
        assert_eq!(report.cumulative.unwrap().total, Some(620_000));
        let unknown = super::report(&token_usage(THREAD, 1000, json!(null))["params"]).unwrap();
        assert_eq!(unknown.window_tokens, None);
        let zero = super::report(&token_usage(THREAD, 1000, json!(0))["params"]).unwrap();
        assert_eq!(zero.window_tokens, None);
        for invalid in [
            token_usage(THREAD, -5, json!(100)),
            token_usage(THREAD, 10, json!(-1)),
            token_usage(THREAD, 10, json!("big")),
            json!({"params": {"tokenUsage": {"last": {"inputTokens": 5}}}}),
            json!({"params": {"tokenUsage": {"last": breakdown(10), "total": "x"}}}),
            json!({"params": {}}),
        ] {
            assert_eq!(super::report(&invalid["params"]), None, "{invalid}");
        }
    }

    /// Runs one fixture turn whose provider emits `events` after acknowledging `turn/start`, then
    /// settles the run like the runner does.
    fn run_turn(fixture: &ProposalFixture, app: &Workbench, events: Vec<Value>) {
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        let configuration = AgentConfiguration {
            executable_path: "/fixture".into(),
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let capture = {
            let guard = app.writer().unwrap();
            capture::prepare(
                &guard,
                &run.conversation_id,
                run.captured_message_version,
                &run.run_id,
                &configuration,
            )
            .unwrap()
        };
        run.capture = AgentCaptureState::Ready {
            digest: capture.digest.clone(),
        };
        // As a turn does before `turn/start`; the acknowledgement records what it delivered.
        capture
            .write_turn_context(
                &crate::agent::continuity::Continuation::new_context(),
                false,
                true,
                &[],
                crate::agent::InputSupport::Supported,
            )
            .unwrap();
        run.status = AgentRunStatus::Running;
        let item = json!({"id": "final", "type": "agentMessage", "phase": "final_answer",
            "text": "Done"});
        let mut steps = vec![json!({"respond": {"turn": {"id": TURN}}})];
        steps.extend(events.into_iter().map(|event| json!({"emit": event})));
        steps.push(json!({"emit": {"method": "item/completed", "params": {
            "threadId": THREAD, "turnId": TURN, "item": item}}}));
        steps.push(json!({"emit": {"method": "turn/completed", "params": {
            "threadId": THREAD, "turn": {"id": TURN, "status": "completed"}}}}));
        let executable = crate::test_support::fake_provider::install(
            &fixture.root,
            &format!("usage-provider-{}", uuid::Uuid::new_v4()),
            &json!({"rules": [
                {"method": "initialize", "steps": [{"respond": {}}]},
                {"method": "turn/start", "steps": steps}
            ], "default": []}),
        );
        let stop = StopCheckpoint::from(&Cancellation::new());
        let mut transport = super::super::transport::Transport::spawn(
            &executable,
            &fixture.root,
            &capture.scratch,
            &[],
            &stop,
            false,
        )
        .unwrap();
        crate::agent::continuity::pending(&app.writer().unwrap().store.connection, &run).unwrap();
        let start_id = transport.begin_request("turn/start", json!({})).unwrap();
        let (_commands, receiver) = mpsc::sync_channel(1);
        let output = super::super::session::drive_turn(
            &app.core,
            &mut run,
            &capture,
            &stop,
            &receiver,
            transport,
            THREAD.into(),
            start_id,
            json!({}),
        )
        .unwrap();
        crate::agent::runner::finish(&app.core, &run, &output).unwrap();
        assert_eq!(
            app.agent_run(&fixture.run_id).unwrap().status,
            AgentRunStatus::Completed
        );
    }

    fn bind(fixture: &ProposalFixture, app: &Workbench) {
        let run = app.agent_run(&fixture.run_id).unwrap();
        fixture
            .database()
            .execute(
                "INSERT INTO agent_contexts(conversation_id,context_id) VALUES(?1,?2)",
                rusqlite::params![fixture.conversation_id, run.context_id],
            )
            .unwrap();
    }

    /// D5: the latest valid report of the turn's own thread and turn is kept through the terminal
    /// save; a report of another thread and an invalid report change nothing and fail nothing.
    #[test]
    fn a_turn_records_its_latest_valid_usage_and_the_terminal_save_keeps_it() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        bind(&fixture, &app);
        run_turn(
            &fixture,
            &app,
            vec![
                token_usage(THREAD, 100_000, json!(250_000)),
                token_usage(THREAD, 155_000, json!(250_000)),
                token_usage("other-thread", 240_000, json!(250_000)),
                token_usage(THREAD, -1, json!(250_000)),
            ],
        );
        let usage = app.context_usage(&fixture.conversation_id).unwrap();
        assert_eq!(usage.provider, Some(ProviderKind::Codex));
        assert_eq!(usage.percent_used, Some(62));
        let ContextState::Reported(observation) = usage.state else {
            panic!("the turn's usage is reported");
        };
        assert_eq!(observation.footprint_tokens, 155_000);
        assert_eq!(observation.run_id, fixture.run_id);
        assert_eq!(observation.cumulative.unwrap().total, Some(620_000));
    }

    #[test]
    fn a_null_window_is_unknown() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        bind(&fixture, &app);
        run_turn(
            &fixture,
            &app,
            vec![token_usage(THREAD, 300_000, json!(null))],
        );
        let usage = app.context_usage(&fixture.conversation_id).unwrap();
        assert_eq!(usage.percent_used, None);
        assert_eq!(usage.gap, Some(UsageGap::WindowUnknown));
        let ContextState::Reported(observation) = usage.state else {
            panic!("the footprint is reported without a window");
        };
        assert_eq!(observation.footprint_tokens, 300_000);
    }

    /// U3: a sparse `account/rateLimits/updated` without a thread merges into the held account read
    /// during a turn (reported fields replace, unreported ones stay) and never fails the turn.
    #[test]
    fn account_updates_during_a_turn_merge_into_the_held_limits() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        bind(&fixture, &app);
        let store = app.core.provider_limits();
        let update = json!({"method": "account/rateLimits/updated", "params": {"rateLimits": {
            "limitId": "codex", "primary": {"usedPercent": 55, "windowDurationMins": null, "resetsAt": null}}}});
        let held = LimitBucket {
            id: Some("codex".into()),
            label: Some("Codex".into()),
            plan_type: Some("plus".into()),
            status: None,
            observed_at: "2026-10-12T10:00:00Z".into(),
            windows: vec![LimitWindow {
                slot: LimitWindowSlot::Primary,
                used_percent: Some(20),
                duration_minutes: Some(300),
                resets_at: Some("2026-10-12T15:00:00Z".into()),
                reported_utilization: None,
            }],
        };
        store.settle(
            ProviderKind::Codex,
            LimitsReadOutcome {
                account: None,
                result: Ok(LimitsRead::Read {
                    ordinary_usage_allowed: Some(true),
                    buckets: vec![held],
                }),
            },
        );
        let before = app.latest_change_sequence();
        run_turn(&fixture, &app, vec![update]);
        assert!(
            app.core
                .changes()
                .notices_after(before)
                .iter()
                .any(|notice| notice.kind
                    == crate::ChangeKind::ProviderLimitsChanged {
                        provider: ProviderKind::Codex
                    })
        );
        let LimitsState::Read(snapshot) = app.provider_limits(ProviderKind::Codex).state else {
            panic!("the held read stays");
        };
        let window = &snapshot.buckets[0].windows[0];
        assert_eq!(window.used_percent, Some(55));
        assert_eq!(
            window.duration_minutes,
            Some(300),
            "null keeps the previous value"
        );
        assert_eq!(window.resets_at.as_deref(), Some("2026-10-12T15:00:00Z"));
        assert_eq!(snapshot.buckets[0].label.as_deref(), Some("Codex"));
        assert_eq!(snapshot.ordinary_usage_allowed, Some(true));
    }
}
