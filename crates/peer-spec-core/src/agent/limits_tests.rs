//! Account limits: the store's merge, staleness and account rules, and Refresh limits against the
//! scripted `fake-codex` (coalescing, throttling, the auth gate, failures and cancellation).
use super::*;
use crate::review::test_support::ProposalFixture;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const AT: &str = "2026-10-12T10:00:00Z";

fn window(slot: LimitWindowSlot, used: Option<u32>, minutes: Option<u64>) -> LimitWindow {
    LimitWindow {
        slot,
        used_percent: used,
        duration_minutes: minutes,
        resets_at: None,
        reported_utilization: None,
    }
}

fn bucket(id: Option<&str>, used: u32) -> LimitBucket {
    LimitBucket {
        id: id.map(str::to_owned),
        label: Some("Codex".into()),
        plan_type: Some("plus".into()),
        status: None,
        observed_at: AT.into(),
        windows: vec![window(LimitWindowSlot::Primary, Some(used), Some(300))],
    }
}

fn read(account: Option<&str>, buckets: Vec<LimitBucket>) -> LimitsReadOutcome {
    LimitsReadOutcome {
        account: account.map(str::to_owned),
        result: Ok(LimitsRead::Read {
            ordinary_usage_allowed: Some(true),
            buckets,
        }),
    }
}

fn failed(account: Option<&str>) -> LimitsReadOutcome {
    LimitsReadOutcome {
        account: account.map(str::to_owned),
        result: Err(LimitsFailure::new(
            LimitsFailureKind::ProviderFailed,
            "ChatGPT setup timed out waiting for account/rateLimits/read after 15 seconds.",
        )),
    }
}

fn snapshot(limits: &ProviderLimits) -> &LimitsSnapshot {
    match &limits.state {
        LimitsState::Read(snapshot) => snapshot,
        other => panic!("limits were not read: {other:?}"),
    }
}

#[test]
fn a_fresh_store_is_unread_and_providers_without_limits_are_unsupported() {
    let store = ProviderLimitsStore::default();
    let codex = store.view(ProviderKind::Codex);
    assert_eq!(codex.state, LimitsState::Unread);
    assert_eq!(codex.scope, LimitsScope::AccountWide);
    assert_eq!(codex.refresh, UsageActionSupport::Available);
    assert!(!codex.refreshing);
    assert_eq!(codex.last_failure, None);
    assert_eq!(
        store.view(ProviderKind::ClaudeCode).state,
        LimitsState::Unread
    );
    assert_eq!(
        store.view(ProviderKind::Fake).state,
        LimitsState::Unsupported
    );
}

/// R5.4: a failure keeps the last good read as stale; a read of another account replaces it, and
/// a failure after an account change clears it. The account identifier is never exported.
#[test]
fn failures_keep_the_last_read_stale_and_account_changes_clear_it() {
    let store = ProviderLimitsStore::default();
    store.settle(
        ProviderKind::Codex,
        read(Some("account-a"), vec![bucket(Some("codex"), 40)]),
    );
    let limits = store.view(ProviderKind::Codex);
    assert_eq!(snapshot(&limits).stale, None);
    assert_eq!(snapshot(&limits).source, LimitsSource::AccountRead);
    let serialized = serde_json::to_string(&limits).unwrap();
    assert!(!serialized.contains("account-a"), "{serialized}");
    store.settle(ProviderKind::Codex, failed(None));
    let limits = store.view(ProviderKind::Codex);
    assert_eq!(snapshot(&limits).stale, Some(StaleReason::RefreshFailed));
    assert_eq!(
        snapshot(&limits).buckets[0].windows[0].used_percent,
        Some(40)
    );
    let failure = limits.last_failure.unwrap();
    assert_eq!(failure.kind, LimitsFailureKind::ProviderFailed);
    assert!(failure.detail.contains("account/rateLimits/read"));
    store.settle(
        ProviderKind::Codex,
        read(Some("account-a"), vec![bucket(Some("codex"), 50)]),
    );
    assert_eq!(store.view(ProviderKind::Codex).last_failure, None);
    store.settle(ProviderKind::Codex, failed(Some("account-b")));
    assert_eq!(
        store.view(ProviderKind::Codex).state,
        LimitsState::Unread,
        "another account's data is never shown as this account's"
    );
    store.settle(
        ProviderKind::Codex,
        read(Some("account-b"), vec![bucket(Some("codex"), 5)]),
    );
    store.settle(
        ProviderKind::Codex,
        LimitsReadOutcome {
            account: None,
            result: Ok(LimitsRead::NotSubscription(NonSubscriptionAuth::ApiKey)),
        },
    );
    assert_eq!(
        store.view(ProviderKind::Codex).state,
        LimitsState::NotSubscription(NonSubscriptionAuth::ApiKey)
    );
}

/// U3: sparse updates merge into the held account read; null fields keep previous values.
#[test]
fn sparse_updates_merge_by_bucket_and_never_replace_with_nulls() {
    let store = ProviderLimitsStore::default();
    let update = |id: Option<&str>| LimitBucket {
        id: id.map(str::to_owned),
        label: None,
        plan_type: None,
        status: Some(LimitStatus::Reached {
            reason: Some("rate_limit_reached".into()),
        }),
        observed_at: "2026-10-12T11:00:00Z".into(),
        windows: vec![
            window(LimitWindowSlot::Primary, Some(100), None),
            window(LimitWindowSlot::Secondary, Some(9), Some(10_080)),
        ],
    };
    assert!(
        !store.merge_account_update(ProviderKind::Codex, update(Some("codex"))),
        "nothing to merge into before a read"
    );
    store.settle(
        ProviderKind::Codex,
        read(None, vec![bucket(Some("codex"), 40)]),
    );
    assert!(store.merge_account_update(ProviderKind::Codex, update(None)));
    let limits = store.view(ProviderKind::Codex);
    let merged = &snapshot(&limits).buckets[0];
    assert_eq!(merged.label.as_deref(), Some("Codex"));
    assert_eq!(merged.observed_at, "2026-10-12T11:00:00Z");
    assert_eq!(merged.windows[0].used_percent, Some(100));
    assert_eq!(merged.windows[0].duration_minutes, Some(300));
    assert_eq!(merged.windows[1].duration_minutes, Some(10_080));
    assert!(store.merge_account_update(ProviderKind::Codex, update(Some("codex_other"))));
    assert_eq!(snapshot(&store.view(ProviderKind::Codex)).buckets.len(), 2);
    assert!(
        !store.merge_account_update(ProviderKind::Codex, update(None)),
        "an update naming no bucket is not attributed among several"
    );
    // Run-reported limits are not an account read.
    store.record_reported(ProviderKind::ClaudeCode, bucket(Some("five_hour"), 1));
    assert!(!store.merge_account_update(ProviderKind::ClaudeCode, update(Some("five_hour"))));
}

#[test]
fn run_reported_limits_merge_per_bucket_and_settings_saves_mark_reads_stale() {
    let store = ProviderLimitsStore::default();
    store.record_reported(ProviderKind::ClaudeCode, bucket(Some("five_hour"), 1));
    store.record_reported(ProviderKind::ClaudeCode, bucket(Some("seven_day"), 2));
    store.record_reported(ProviderKind::ClaudeCode, bucket(Some("five_hour"), 3));
    let limits = store.view(ProviderKind::ClaudeCode);
    let snapshot = snapshot(&limits);
    assert_eq!(snapshot.source, LimitsSource::ReportedInRuns);
    assert_eq!(snapshot.buckets.len(), 2);
    assert_eq!(snapshot.buckets[0].windows[0].used_percent, Some(3));
    assert!(store.settings_changed(ProviderKind::ClaudeCode));
    assert!(
        !store.settings_changed(ProviderKind::ClaudeCode),
        "marked once"
    );
    assert!(!store.settings_changed(ProviderKind::Codex), "nothing held");
    assert_eq!(
        snapshot_stale(&store, ProviderKind::ClaudeCode),
        Some(StaleReason::ProviderSettingsChanged)
    );
    // A later event of a run is current again.
    store.record_reported(ProviderKind::ClaudeCode, bucket(Some("five_hour"), 4));
    assert_eq!(snapshot_stale(&store, ProviderKind::ClaudeCode), None);
}

fn snapshot_stale(store: &ProviderLimitsStore, provider: ProviderKind) -> Option<StaleReason> {
    snapshot(&store.view(provider)).stale
}

/// A workbench whose Codex is a scripted `fake-codex` logging its spawns and requests.
struct Codex {
    app: Workbench,
    fixture: ProposalFixture,
    executable: PathBuf,
    log: PathBuf,
}

impl Codex {
    fn new(rules: Value) -> Self {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let log = fixture
            .root
            .join(format!("codex-log-{}", uuid::Uuid::new_v4()));
        let executable = crate::test_support::fake_provider::install(
            &fixture.root,
            &format!("limits-codex-{}", uuid::Uuid::new_v4()),
            &json!({"log": log, "rules": rules}),
        );
        app.save_provider_program(
            crate::agent::ProviderKind::Codex,
            crate::agent::ProviderProgram {
                enabled: true,
                executable_path: Some(executable.to_string_lossy().into_owned()),
            },
        )
        .unwrap();
        Self {
            app,
            fixture,
            executable,
            log,
        }
    }

    fn script(&self, rules: Value) {
        crate::test_support::fake_provider::write_script(
            &self.executable,
            &json!({"log": self.log, "rules": rules}),
        );
    }

    fn refresh(&self, trigger: LimitsRefresh) -> ProviderLimits {
        self.app
            .refresh_provider_limits(ProviderKind::Codex, trigger, &Cancellation::new())
            .unwrap()
    }

    fn log(&self) -> Vec<String> {
        log_lines(&self.log)
    }

    fn spawns(&self) -> usize {
        self.log()
            .iter()
            .filter(|line| line.starts_with("spawn"))
            .count()
    }
}

fn log_lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn chatgpt_account() -> Value {
    json!({"account": {"type": "chatgpt", "email": "person@example.com", "planType": "plus"},
        "requiresOpenaiAuth": true,
        "workspaceRouting": {"chatgptAccountId": "workspace-1", "backendOrigin": "https://example.invalid",
            "accountRoutingOverride": "NO_CONSTRAINT"}})
}

fn rate_limits(used: i64) -> Value {
    let snapshot = |id: &str, name: &str| {
        json!({"limitId": id, "limitName": name, "planType": "plus",
            "primary": {"usedPercent": used, "windowDurationMins": 300, "resetsAt": 1_760_000_000},
            "secondary": {"usedPercent": 3, "windowDurationMins": 10080, "resetsAt": null}})
    };
    json!({"rateLimits": snapshot("codex", "Codex"), "rateLimitsByLimitId": {
        "codex": snapshot("codex", "Codex"), "codex_other": snapshot("codex_other", "Other")},
        "ordinaryUsageAllowed": true, "accountId": "workspace-1"})
}

fn signed_in_rules(used: i64) -> Value {
    json!([
        {"method": "account/read", "when": [{"pointer": "/params/refreshToken", "equals": false}],
            "steps": [{"respond": chatgpt_account()}]},
        {"method": "account/rateLimits/read", "steps": [{"respond": rate_limits(used)}]}
    ])
}

/// D5, U2, U3: one process reads the account and its limits, never a thread or turn; an open
/// within the interval reuses the result; the explicit Refresh reads again. Reading starts nothing.
#[test]
fn refresh_reads_account_limits_once_and_opens_within_the_interval_reuse_them() {
    let codex = Codex::new(signed_in_rules(40));
    let before = codex.app.latest_change_sequence();
    assert_eq!(
        codex.app.provider_limits(ProviderKind::Codex).state,
        LimitsState::Unread
    );
    assert_eq!(codex.spawns(), 0, "reading starts no process");
    let limits = codex.refresh(LimitsRefresh::Opened);
    let snapshot = snapshot(&limits);
    assert_eq!(snapshot.buckets.len(), 2);
    assert_eq!(snapshot.buckets[0].id.as_deref(), Some("codex"));
    assert_eq!(snapshot.buckets[0].windows[0].used_percent, Some(40));
    assert_eq!(
        snapshot.buckets[0].windows[1].duration_minutes,
        Some(10_080)
    );
    assert_eq!(snapshot.ordinary_usage_allowed, Some(true));
    assert!(!limits.refreshing);
    assert!(
        !serde_json::to_string(&limits)
            .unwrap()
            .contains("person@example.com")
    );
    let log = codex.log();
    assert_eq!(codex.spawns(), 1);
    assert!(log.iter().any(|line| line == "request account/read"));
    assert!(
        log.iter()
            .any(|line| line == "request account/rateLimits/read")
    );
    assert!(
        !log.iter()
            .any(|line| line.contains("thread/") || line.contains("turn/")),
        "{log:?}"
    );
    let notices = codex.app.core.changes().notices_after(before);
    assert!(
        notices
            .iter()
            .filter(|notice| notice.kind
                == ChangeKind::ProviderLimitsChanged {
                    provider: ProviderKind::Codex
                })
            .count()
            >= 2,
        "the refresh's start and settlement are published"
    );
    codex.refresh(LimitsRefresh::Opened);
    assert_eq!(
        codex.spawns(),
        1,
        "an open within the interval reuses the read"
    );
    codex.script(signed_in_rules(70));
    let limits = codex.refresh(LimitsRefresh::Requested);
    assert_eq!(codex.spawns(), 2);
    assert_eq!(
        self::snapshot(&limits).buckets[0].windows[0].used_percent,
        Some(70)
    );
}

/// U3: API key and Bedrock show no allowance and never read limits; signed out is explicit.
#[test]
fn non_subscription_and_signed_out_accounts_read_no_limits() {
    for (account, expected) in [
        (
            json!({"account": {"type": "apiKey"}, "requiresOpenaiAuth": true}),
            LimitsState::NotSubscription(NonSubscriptionAuth::ApiKey),
        ),
        (
            json!({"account": {"type": "amazonBedrock"}, "requiresOpenaiAuth": true}),
            LimitsState::NotSubscription(NonSubscriptionAuth::AmazonBedrock),
        ),
        (
            json!({"account": null, "requiresOpenaiAuth": true}),
            LimitsState::NotSignedIn,
        ),
    ] {
        let codex = Codex::new(json!([
            {"method": "account/read", "steps": [{"respond": account}]},
            {"method": "account/rateLimits/read", "steps": [{"respond": rate_limits(1)}]}
        ]));
        assert_eq!(codex.refresh(LimitsRefresh::Opened).state, expected);
        assert!(
            !codex
                .log()
                .iter()
                .any(|line| line == "request account/rateLimits/read")
        );
    }
}

/// R5.4: a rejected or malformed read keeps the previous good snapshot as stale with a visible
/// failure; a turned-off Codex starts nothing.
#[test]
fn failed_refreshes_keep_the_last_good_read_and_a_disabled_codex_starts_nothing() {
    let codex = Codex::new(signed_in_rules(40));
    codex.refresh(LimitsRefresh::Opened);
    codex.script(json!([
        {"method": "account/read", "steps": [{"respond": chatgpt_account()}]},
        {"method": "account/rateLimits/read", "steps": [{"error": {"code": -32603, "message": "backend said person@example.com"}}]}
    ]));
    let limits = codex.refresh(LimitsRefresh::Requested);
    assert_eq!(snapshot(&limits).stale, Some(StaleReason::RefreshFailed));
    assert_eq!(
        snapshot(&limits).buckets[0].windows[0].used_percent,
        Some(40)
    );
    let failure = limits.last_failure.unwrap();
    assert_eq!(failure.kind, LimitsFailureKind::ProviderFailed);
    assert!(
        failure.detail.contains("account/rateLimits/read"),
        "{}",
        failure.detail
    );
    assert!(
        !failure.detail.contains("example.com"),
        "no response text is kept"
    );
    codex.script(json!([
        {"method": "account/read", "steps": [{"respond": chatgpt_account()}]},
        {"method": "account/rateLimits/read", "steps": [{"respond": {"rateLimitsByLimitId": 7}}]}
    ]));
    let limits = codex.refresh(LimitsRefresh::Requested);
    assert_eq!(
        limits.last_failure.unwrap().kind,
        LimitsFailureKind::Malformed
    );
    let spawns = codex.spawns();
    codex
        .app
        .save_provider_program(
            crate::agent::ProviderKind::Codex,
            crate::agent::ProviderProgram {
                enabled: false,
                executable_path: Some(codex.executable.to_string_lossy().into_owned()),
            },
        )
        .unwrap();
    let limits = codex.refresh(LimitsRefresh::Requested);
    assert_eq!(
        limits.last_failure.as_ref().unwrap().kind,
        LimitsFailureKind::Disabled
    );
    assert_eq!(snapshot(&limits).stale, Some(StaleReason::RefreshFailed));
    assert_eq!(codex.spawns(), spawns, "a turned-off Codex starts nothing");
    // Turning Codex on again is not answered with the throttled "turned off" result.
    codex.script(signed_in_rules(55));
    codex
        .app
        .save_provider_program(
            crate::agent::ProviderKind::Codex,
            crate::agent::ProviderProgram {
                enabled: true,
                executable_path: Some(codex.executable.to_string_lossy().into_owned()),
            },
        )
        .unwrap();
    let limits = codex.refresh(LimitsRefresh::Opened);
    assert_eq!(codex.spawns(), spawns + 1);
    assert_eq!(limits.last_failure, None);
    assert_eq!(snapshot(&limits).stale, None);
    assert_eq!(
        snapshot(&limits).buckets[0].windows[0].used_percent,
        Some(55)
    );
}

fn wait_until(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !condition() {
        assert!(
            Instant::now() < deadline,
            "the expected state was not reached"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// D5: an open while a refresh runs returns at once, marked refreshing, without a second process
/// or a waiting lane thread; the running refresh's settlement delivers the result.
#[test]
fn an_open_during_a_refresh_joins_it_without_a_second_process() {
    let release =
        std::env::temp_dir().join(format!("peer-limits-release-{}", uuid::Uuid::new_v4()));
    let codex = Codex::new(json!([
        {"method": "account/read", "steps": [{"wait_file": release}, {"respond": chatgpt_account()}]},
        {"method": "account/rateLimits/read", "steps": [{"respond": rate_limits(25)}]}
    ]));
    let core = std::sync::Arc::clone(&codex.app.core);
    std::thread::scope(|scope| {
        let running = scope.spawn(|| codex.refresh(LimitsRefresh::Requested));
        wait_until(|| core.provider_limits().view(ProviderKind::Codex).refreshing);
        let started = Instant::now();
        let joined = codex.refresh(LimitsRefresh::Opened);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(joined.refreshing);
        assert_eq!(joined.state, LimitsState::Unread);
        let explicit = codex.refresh(LimitsRefresh::Requested);
        assert!(
            explicit.refreshing,
            "an explicit Refresh joins a running one too"
        );
        std::fs::write(&release, []).unwrap();
        let settled = running.join().unwrap();
        assert!(!settled.refreshing);
        assert_eq!(
            snapshot(&settled).buckets[0].windows[0].used_percent,
            Some(25)
        );
    });
    assert_eq!(codex.spawns(), 1);
    let _ = std::fs::remove_file(&release);
}

/// D5: cancelling ends the provider process, keeps the previous state, records no failure and
/// leaves the next open free to read; closing the workbench cancels a running refresh.
#[test]
fn cancelling_or_closing_ends_a_refresh_without_recording_a_failure() {
    let release = std::env::temp_dir().join(format!("peer-limits-never-{}", uuid::Uuid::new_v4()));
    let codex = Codex::new(json!([
        {"method": "account/read", "steps": [{"wait_file": release}, {"respond": chatgpt_account()}]}
    ]));
    let cancellation = Cancellation::new();
    let core = std::sync::Arc::clone(&codex.app.core);
    std::thread::scope(|scope| {
        let running = scope.spawn(|| {
            codex.app.refresh_provider_limits(
                ProviderKind::Codex,
                LimitsRefresh::Opened,
                &cancellation,
            )
        });
        wait_until(|| core.provider_limits().view(ProviderKind::Codex).refreshing);
        let started = Instant::now();
        cancellation.cancel();
        let outcome = running.join().unwrap();
        assert!(
            matches!(outcome, Err(WorkbenchError::Cancelled(_))),
            "{outcome:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(10));
    });
    let limits = codex.app.provider_limits(ProviderKind::Codex);
    assert_eq!(limits.state, LimitsState::Unread);
    assert_eq!(limits.last_failure, None);
    assert!(!limits.refreshing);
    // Not an attempt: the next open reads again; closing the workbench cancels it.
    std::thread::scope(|scope| {
        let running = scope.spawn(|| {
            codex.app.refresh_provider_limits(
                ProviderKind::Codex,
                LimitsRefresh::Opened,
                &Cancellation::new(),
            )
        });
        wait_until(|| core.provider_limits().view(ProviderKind::Codex).refreshing);
        codex.app.close().unwrap();
        assert!(
            !core.provider_limits().view(ProviderKind::Codex).refreshing,
            "closing waits for the cancelled refresh to end"
        );
        assert!(matches!(
            running.join().unwrap(),
            Err(WorkbenchError::Cancelled(_))
        ));
    });
    let spawns = codex.spawns();
    assert!(matches!(
        codex.app.refresh_provider_limits(
            ProviderKind::Codex,
            LimitsRefresh::Requested,
            &Cancellation::new()
        ),
        Err(WorkbenchError::Closed(_))
    ));
    assert_eq!(codex.spawns(), spawns, "a closed workbench starts nothing");
    drop(codex.fixture);
}
