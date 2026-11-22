//! Provider account limits (SPEC-012 D3 to D6): the normalized types, the in-memory store and the
//! "refresh limits" operation a usage view calls when it opens (U2).
//!
//! Ownership: [`ProviderLimitsStore`] is held by `CoreState` beside the provider cache, as a leaf
//! lock that is never held across provider work or while publishing. It keeps one entry per
//! provider: the latest state, the last failure, a private account identity (never exported or
//! logged, never an e-mail), the time of the last completed refresh and the in-flight refresh's
//! cancellation. Nothing is persisted: after a restart every provider reads `Unread` until a usage
//! view opens (U1, U2).
//!
//! Writers: a Codex refresh (`providers::codex::limits`), sparse Codex `account/rateLimits/updated`
//! notifications during a turn (merged, U3), Claude Code `rate_limit_event`s of the user's runs
//! (U4), and settings saves (marked stale). Every change publishes
//! [`ChangeKind::ProviderLimitsChanged`]. No poll, listener or timer starts a read.
//!
//! Coalescing (D5): one refresh at a time per provider. A refresh requested while another runs
//! returns the held limits at once with `refreshing: true` (no lane thread waits); the running
//! refresh's settlement notice tells the interface to re-read. A usage view that opens within
//! [`LIMITS_FRESH_FOR`] of the last completed refresh reuses its result without starting a process.
//!
//! Dependency direction: uses the provider capability table and the Codex reader; used by the
//! provider adapters, the workbench's settings saves and close, and the interfaces.
use super::{ProviderKind, UsageActionSupport, UsageSupport, persistence, providers};
use crate::execution::recover_lock;
use crate::{Cancellation, ChangeKind, CoreState, Workbench, WorkbenchError};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// How long a completed refresh stays fresh: a usage view that opens within it reuses the result,
/// and a snapshot's `fresh_until` is its read time plus this (SPEC-012 D3, U2).
pub const LIMITS_FRESH_FOR: Duration = Duration::from_secs(60);
/// Bound of a failure's detail, in bytes.
const DETAIL_LIMIT: usize = 512;
/// Bound of a provider identifier, label or plan type, in bytes; longer identifiers are dropped,
/// longer labels shortened.
pub(super) const TEXT_LIMIT: usize = 256;
/// Most buckets kept per provider.
pub(super) const BUCKET_LIMIT: usize = 32;

/// Why a refresh was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum LimitsRefresh {
    /// A usage view opened: reuses a refresh completed within [`LIMITS_FRESH_FOR`].
    Opened,
    /// The explicit Refresh: reads again unless a refresh is running.
    Requested,
}

/// Account limits are shared by every client of the account, not owned by one discussion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum LimitsScope {
    AccountWide,
}

/// A signed-in authentication that has no subscription allowance to show (R5.3, U3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum NonSubscriptionAuth {
    ApiKey,
    AmazonBedrock,
    /// The configured model provider needs no OpenAI authentication.
    NoOpenAiAuth,
}

/// What is known about a provider's account limits.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum LimitsState {
    /// Nothing was read or reported in this session.
    Unread,
    /// The provider reports no account limits.
    Unsupported,
    NotSignedIn,
    /// Signed in without a subscription: no allowance is shown.
    NotSubscription(NonSubscriptionAuth),
    Read(LimitsSnapshot),
}

/// Where a snapshot came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum LimitsSource {
    /// A model-free account read (Codex `account/rateLimits/read`), with later merged updates.
    AccountRead,
    /// Events the provider reported during the user's own runs (Claude Code).
    ReportedInRuns,
}

/// The latest limits of one provider's account.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LimitsSnapshot {
    pub source: LimitsSource,
    /// UTC time of the read, or of the latest event reported in a run.
    pub read_at: String,
    /// `read_at` plus [`LIMITS_FRESH_FOR`]; afterwards the interface labels it "Last reported".
    pub fresh_until: String,
    pub stale: Option<StaleReason>,
    /// The provider's own statement whether ordinary included usage is allowed; never inferred.
    pub ordinary_usage_allowed: Option<bool>,
    pub buckets: Vec<LimitBucket>,
}

/// One metered bucket. Percentages of different buckets or windows are never added (R5.2).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LimitBucket {
    /// The provider's bucket identifier, verbatim (`codex`, `five_hour`, ...).
    pub id: Option<String>,
    pub label: Option<String>,
    pub plan_type: Option<String>,
    pub status: Option<LimitStatus>,
    /// UTC time this bucket was last read or updated.
    pub observed_at: String,
    pub windows: Vec<LimitWindow>,
}

/// The provider-reported state of a bucket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum LimitStatus {
    Allowed,
    /// Allowed, with a warning that the limit is near.
    Warning,
    /// The limit is reached; `reason` is the provider's own value, verbatim.
    Reached {
        reason: Option<String>,
    },
}

/// Which of a bucket's windows this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum LimitWindowSlot {
    Primary,
    Secondary,
    /// The one window a run event reports (Claude Code).
    Reported,
}

/// One usage window of a bucket; every figure is unavailable unless reported.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LimitWindow {
    pub slot: LimitWindowSlot,
    /// Percent used, 0 to 100.
    pub used_percent: Option<u32>,
    pub duration_minutes: Option<u64>,
    /// UTC time the window resets.
    pub resets_at: Option<String>,
    /// Claude Code's `utilization` exactly as reported. Its scale is unverified (pending the
    /// user's real runs, U8), so it never fills `used_percent`.
    pub reported_utilization: Option<f64>,
}

/// Why a snapshot is no longer current.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum StaleReason {
    /// The latest refresh failed; this is the last successful read.
    RefreshFailed,
    /// The provider's settings were saved after this read (executable or switch changed).
    ProviderSettingsChanged,
}

/// What kind of failure the latest refresh had.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum LimitsFailureKind {
    /// The provider is turned off in Settings.
    Disabled,
    NotInstalled,
    /// The provider could not start, rejected a request or did not answer in time.
    ProviderFailed,
    /// The provider answered in a shape Peer Spec does not read.
    Malformed,
}

/// The latest refresh's failure. `detail` is bounded and redacted and is built from Peer Spec's
/// own messages, never from a response body, so it holds no credential, token or e-mail.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LimitsFailure {
    pub kind: LimitsFailureKind,
    pub detail: String,
    /// UTC time of the failure.
    pub at: String,
}

impl LimitsFailure {
    pub(super) fn new(kind: LimitsFailureKind, detail: &str) -> Self {
        let detail = crate::diagnostics_log::Redactor::current_user().text(detail);
        Self {
            kind,
            detail: super::work_steps::bounded(&detail, DETAIL_LIMIT),
            at: utc(SystemTime::now()),
        }
    }
}

/// One provider's account limits as the interface shows them (SPEC-012 D3).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProviderLimits {
    pub provider: ProviderKind,
    pub scope: LimitsScope,
    pub state: LimitsState,
    /// The latest refresh's failure; the state keeps the last successful data (R5.4).
    pub last_failure: Option<LimitsFailure>,
    /// Whether the interface may offer Refresh limits.
    pub refresh: UsageActionSupport,
    /// A refresh is running; its settlement publishes `ProviderLimitsChanged`.
    pub refreshing: bool,
}

/// What a completed provider read established.
#[derive(Debug, PartialEq)]
pub(super) enum LimitsRead {
    NotSignedIn,
    NotSubscription(NonSubscriptionAuth),
    Read {
        ordinary_usage_allowed: Option<bool>,
        buckets: Vec<LimitBucket>,
    },
}

/// The outcome of one provider read, with the account identity it saw (never exported).
#[derive(Debug)]
pub(super) struct LimitsReadOutcome {
    pub account: Option<String>,
    pub result: Result<LimitsRead, LimitsFailure>,
}

/// UTC time as `2026-10-12T10:08:03Z`.
pub(super) fn utc(time: SystemTime) -> String {
    crate::diagnostics_log::utc_timestamp(time)
}

/// Unix seconds as a UTC time; `None` when out of range.
pub(super) fn utc_from_unix_seconds(seconds: i64) -> Option<String> {
    let seconds = u64::try_from(seconds).ok()?;
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .map(utc)
}

/// A reported identifier within bounds, else `None`.
pub(super) fn identifier(value: &serde_json::Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty() && text.len() <= TEXT_LIMIT)
        .map(str::to_owned)
}

/// A reported label, shortened to its bound.
pub(super) fn label(value: &serde_json::Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(|text| super::work_steps::bounded(text, TEXT_LIMIT))
}

/// Merges the reported fields of `update` into `held`: reported values replace, unreported ones
/// keep the previous value (the sparse-update rule of Codex's schema, U3).
fn merge_bucket(held: &mut LimitBucket, update: LimitBucket) {
    held.label = update.label.or(held.label.take());
    held.plan_type = update.plan_type.or(held.plan_type.take());
    held.status = update.status.or(held.status.take());
    held.observed_at = update.observed_at;
    for window in update.windows {
        match held
            .windows
            .iter_mut()
            .find(|held| held.slot == window.slot)
        {
            Some(held) => {
                held.used_percent = window.used_percent.or(held.used_percent);
                held.duration_minutes = window.duration_minutes.or(held.duration_minutes);
                held.resets_at = window.resets_at.or(held.resets_at.take());
                held.reported_utilization =
                    window.reported_utilization.or(held.reported_utilization);
            }
            None => held.windows.push(window),
        }
    }
}

/// Merges `update` into the bucket of `buckets` with the same identifier, or adds it while fewer
/// than [`BUCKET_LIMIT`] are held. `false` when it was dropped at the bound.
fn merge_into(buckets: &mut Vec<LimitBucket>, update: LimitBucket) -> bool {
    match buckets.iter().position(|bucket| bucket.id == update.id) {
        Some(index) => merge_bucket(&mut buckets[index], update),
        None if buckets.len() < BUCKET_LIMIT => buckets.push(update),
        None => return false,
    }
    true
}

/// The store's view of one provider.
#[derive(Default)]
struct Entry {
    /// `None` is `Unread`.
    state: Option<LimitsState>,
    last_failure: Option<LimitsFailure>,
    /// The account the held state belongs to, when the provider named one. Private.
    account: Option<String>,
    /// When the last refresh completed (not cancelled).
    last_attempt: Option<Instant>,
    /// The running refresh's cancellation.
    refreshing: Option<Cancellation>,
}

/// What [`ProviderLimitsStore::begin_refresh`] decided.
enum Begin {
    /// Return these limits without reading (a refresh runs, or the last one is fresh).
    Reuse(ProviderLimits),
    /// The caller reads and settles.
    Read,
}

/// In-memory account limits of every provider; see the module documentation.
#[derive(Default)]
pub(crate) struct ProviderLimitsStore {
    entries: Mutex<HashMap<ProviderKind, Entry>>,
    /// Set under the entries lock when the workbench closes; no refresh starts afterwards.
    closed: AtomicBool,
    /// Signalled under the entries lock whenever a running refresh ends.
    refresh_ended: Condvar,
}

impl ProviderLimitsStore {
    /// The provider's limits as the interface shows them. Starts nothing.
    pub(crate) fn view(&self, provider: ProviderKind) -> ProviderLimits {
        let entries = recover_lock(&self.entries);
        Self::view_of(provider, entries.get(&provider))
    }

    fn view_of(provider: ProviderKind, entry: Option<&Entry>) -> ProviderLimits {
        let capabilities = provider.usage();
        let state = if capabilities.account_limits == UsageSupport::NotReported {
            LimitsState::Unsupported
        } else {
            entry
                .and_then(|entry| entry.state.clone())
                .unwrap_or(LimitsState::Unread)
        };
        ProviderLimits {
            provider,
            scope: LimitsScope::AccountWide,
            state,
            last_failure: entry.and_then(|entry| entry.last_failure.clone()),
            refresh: capabilities.refresh_limits,
            refreshing: entry.is_some_and(|entry| entry.refreshing.is_some()),
        }
    }

    /// Decides whether the caller reads (and then marks the refresh running under
    /// `cancellation`) or reuses the held limits. `Closed` once the workbench is closing, so no
    /// refresh starts after [`Self::close_refreshes`].
    fn begin_refresh(
        &self,
        provider: ProviderKind,
        trigger: LimitsRefresh,
        cancellation: &Cancellation,
    ) -> Result<Begin, WorkbenchError> {
        let mut entries = recover_lock(&self.entries);
        if self.closed.load(Ordering::Relaxed) {
            return Err(WorkbenchError::Closed(
                "Peer Spec is closing; account limits were not refreshed.".into(),
            ));
        }
        let entry = entries.entry(provider).or_default();
        let fresh = entry
            .last_attempt
            .is_some_and(|attempt| attempt.elapsed() < LIMITS_FRESH_FOR);
        if entry.refreshing.is_some() || (trigger == LimitsRefresh::Opened && fresh) {
            return Ok(Begin::Reuse(Self::view_of(provider, Some(entry))));
        }
        entry.refreshing = Some(cancellation.clone());
        Ok(Begin::Read)
    }

    /// Records a completed read. A read of another account replaces the previous account's data;
    /// a failure keeps the last successful snapshot, marked stale, unless the account changed.
    pub(super) fn settle(&self, provider: ProviderKind, outcome: LimitsReadOutcome) {
        let mut entries = recover_lock(&self.entries);
        let entry = entries.entry(provider).or_default();
        entry.refreshing = None;
        self.refresh_ended.notify_all();
        entry.last_attempt = Some(Instant::now());
        let account_changed = outcome.account.is_some()
            && entry.account.is_some()
            && outcome.account != entry.account;
        match outcome.result {
            Ok(read) => {
                entry.last_failure = None;
                entry.state = Some(match read {
                    LimitsRead::NotSignedIn => LimitsState::NotSignedIn,
                    LimitsRead::NotSubscription(auth) => LimitsState::NotSubscription(auth),
                    LimitsRead::Read {
                        ordinary_usage_allowed,
                        buckets,
                    } => {
                        let now = SystemTime::now();
                        LimitsState::Read(LimitsSnapshot {
                            source: LimitsSource::AccountRead,
                            read_at: utc(now),
                            fresh_until: utc(now + LIMITS_FRESH_FOR),
                            stale: None,
                            ordinary_usage_allowed,
                            buckets,
                        })
                    }
                });
                entry.account = outcome.account;
            }
            Err(failure) => {
                entry.last_failure = Some(failure);
                if account_changed {
                    entry.state = None;
                    entry.account = outcome.account;
                } else if let Some(LimitsState::Read(snapshot)) = &mut entry.state {
                    snapshot.stale = Some(StaleReason::RefreshFailed);
                }
            }
        }
    }

    /// Ends a refresh that read nothing (cancelled or failed before the provider was asked); the
    /// held state and the throttle are unchanged.
    fn abandon(&self, provider: ProviderKind) {
        if let Some(entry) = recover_lock(&self.entries).get_mut(&provider) {
            entry.refreshing = None;
            self.refresh_ended.notify_all();
        }
    }

    /// Refuses every later refresh and cancels the running ones (workbench close); their provider
    /// processes end through their transports.
    pub(crate) fn close_refreshes(&self) {
        let entries = recover_lock(&self.entries);
        self.closed.store(true, Ordering::Relaxed);
        for entry in entries.values() {
            if let Some(cancellation) = &entry.refreshing {
                cancellation.cancel();
            }
        }
    }

    /// Waits until no refresh runs, at most until `deadline`; `false` when one is still ending.
    pub(crate) fn wait_until_refreshes_end(&self, deadline: Instant) -> bool {
        let mut entries = recover_lock(&self.entries);
        while entries.values().any(|entry| entry.refreshing.is_some()) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return false;
            }
            entries = self
                .refresh_ended
                .wait_timeout(entries, remaining)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        true
    }

    /// Records that the provider's settings were saved: a held snapshot is marked stale, and the
    /// next opened usage view reads again instead of reusing a result of the previous settings
    /// (for example "turned off"). `true` when the visible limits changed.
    pub(crate) fn settings_changed(&self, provider: ProviderKind) -> bool {
        let mut entries = recover_lock(&self.entries);
        let Some(entry) = entries.get_mut(&provider) else {
            return false;
        };
        entry.last_attempt = None;
        match entry.state.as_mut() {
            Some(LimitsState::Read(snapshot)) if snapshot.stale.is_none() => {
                snapshot.stale = Some(StaleReason::ProviderSettingsChanged);
                true
            }
            _ => false,
        }
    }

    /// Merges a sparse account update into the held account read (U3): the bucket it names, or
    /// the only bucket when it names none; an unknown bucket is added. Nothing is merged without a
    /// held read, or when the update names no bucket and several are held. `true` when merged.
    pub(super) fn merge_account_update(&self, provider: ProviderKind, update: LimitBucket) -> bool {
        let mut entries = recover_lock(&self.entries);
        let Some(LimitsState::Read(snapshot)) = entries
            .get_mut(&provider)
            .and_then(|entry| entry.state.as_mut())
        else {
            return false;
        };
        if snapshot.source != LimitsSource::AccountRead {
            return false;
        }
        match (&update.id, snapshot.buckets.as_mut_slice()) {
            (None, [only]) => {
                merge_bucket(only, update);
                true
            }
            (None, _) => false,
            (Some(_), _) => merge_into(&mut snapshot.buckets, update),
        }
    }

    /// Records a limit event reported during the user's run (Claude Code, U4): merged into the
    /// bucket it names, with its own observation time. Always changes the held state.
    pub(super) fn record_reported(&self, provider: ProviderKind, update: LimitBucket) {
        let mut entries = recover_lock(&self.entries);
        let entry = entries.entry(provider).or_default();
        let now = SystemTime::now();
        if !matches!(&entry.state, Some(LimitsState::Read(snapshot)) if snapshot.source == LimitsSource::ReportedInRuns)
        {
            entry.state = Some(LimitsState::Read(LimitsSnapshot {
                source: LimitsSource::ReportedInRuns,
                read_at: utc(now),
                fresh_until: utc(now + LIMITS_FRESH_FOR),
                stale: None,
                ordinary_usage_allowed: None,
                buckets: Vec::new(),
            }));
        }
        let Some(LimitsState::Read(snapshot)) = &mut entry.state else {
            return;
        };
        snapshot.read_at = utc(now);
        snapshot.fresh_until = utc(now + LIMITS_FRESH_FOR);
        snapshot.stale = None;
        merge_into(&mut snapshot.buckets, update);
    }
}

/// Publishes that `provider`'s limits changed. Takes only the feed lock.
pub(super) fn publish(core: &CoreState, provider: ProviderKind) {
    core.changes()
        .publish(ChangeKind::ProviderLimitsChanged { provider });
}

/// Ends a refresh that did not settle (an error or an unwind) so no later refresh is blocked.
struct RunningRefresh<'a> {
    core: &'a CoreState,
    provider: ProviderKind,
    settled: bool,
}

impl Drop for RunningRefresh<'_> {
    fn drop(&mut self) {
        if !self.settled {
            self.core.provider_limits().abandon(self.provider);
            publish(self.core, self.provider);
        }
    }
}

impl Workbench {
    /// The provider's held account limits. Reads memory only; starts nothing (R6.1).
    pub fn provider_limits(&self, provider: ProviderKind) -> ProviderLimits {
        self.core.provider_limits().view(provider)
    }

    /// Refreshes the provider's account limits; the interface calls it when a usage view opens
    /// (`Opened`) and on its explicit Refresh (`Requested`) (U2, SPEC-012 D5).
    ///
    /// A refresh already running for the provider, or an `Opened` refresh within
    /// [`LIMITS_FRESH_FOR`] of the last completed one, returns the held limits at once without
    /// starting a process. Otherwise it starts the provider program once for a model-free account
    /// read (Codex: `account/read`, then `account/rateLimits/read`; never a thread or turn),
    /// bounded by a 15 s deadline per request, and terminates it. Provider failures are recorded
    /// in `last_failure` and keep the last successful data. Publishes `ProviderLimitsChanged` when
    /// the refresh starts and when it settles.
    ///
    /// Errors: `InvalidInput` for a provider that offers no refresh (Claude Code, REQ-068.4),
    /// before anything starts; `Cancelled` when `cancellation` (or closing the workbench) stops
    /// it, which keeps the previous state and records no failure.
    pub fn refresh_provider_limits(
        &self,
        provider: ProviderKind,
        trigger: LimitsRefresh,
        cancellation: &Cancellation,
    ) -> Result<ProviderLimits, WorkbenchError> {
        cancellation.check()?;
        if provider.usage().refresh_limits != UsageActionSupport::Available {
            return Err(WorkbenchError::InvalidInput(format!(
                "{} limits are reported only during your own runs; Peer Spec does not read them separately.",
                provider.display_name()
            )));
        }
        let store = self.core.provider_limits();
        if let Begin::Reuse(limits) = store.begin_refresh(provider, trigger, cancellation)? {
            return Ok(limits);
        }
        let mut running = RunningRefresh {
            core: &self.core,
            provider,
            settled: false,
        };
        publish(&self.core, provider);
        let outcome = self.read_limits(provider, cancellation)?;
        if cancellation.is_cancelled() {
            return Err(Cancellation::cancelled());
        }
        store.settle(provider, outcome);
        running.settled = true;
        publish(&self.core, provider);
        Ok(store.view(provider))
    }

    /// One provider read for [`Self::refresh_provider_limits`]. Settings and storage errors are
    /// errors; everything the provider does is an outcome.
    fn read_limits(
        &self,
        provider: ProviderKind,
        cancellation: &Cancellation,
    ) -> Result<LimitsReadOutcome, WorkbenchError> {
        let failure = |kind, detail: &str| LimitsReadOutcome {
            account: None,
            result: Err(LimitsFailure::new(kind, detail)),
        };
        match provider {
            ProviderKind::Codex => {
                let _temporary_files = self.temporary_files_lease()?;
                let settings = persistence::settings_at(self.core.directory())?;
                if !settings.codex.enabled {
                    return Ok(failure(
                        LimitsFailureKind::Disabled,
                        "Codex is turned off in Settings.",
                    ));
                }
                let executable = match persistence::codex_executable(&settings.codex) {
                    Ok(executable) if executable.is_file() => executable,
                    Ok(_) => {
                        return Ok(failure(
                            LimitsFailureKind::NotInstalled,
                            "The codex program was not found.",
                        ));
                    }
                    Err(error) => {
                        return Ok(failure(LimitsFailureKind::NotInstalled, &error.to_string()));
                    }
                };
                let directory = self.core.directory().join("agent-setup");
                std::fs::create_dir_all(&directory)?;
                let directory = crate::platform::canonicalize(&directory)?;
                Ok(providers::codex::limits::read(
                    &executable,
                    &directory,
                    &settings.session_switches(),
                    &cancellation.into(),
                ))
            }
            ProviderKind::ClaudeCode => Err(WorkbenchError::InvalidInput(
                "Claude Code limits are not read separately.".into(),
            )),
            ProviderKind::OpenCode | ProviderKind::Antigravity => {
                Err(WorkbenchError::InvalidInput(format!(
                    "{} does not offer a separate account limits read.",
                    provider.display_name()
                )))
            }
            #[cfg(test)]
            ProviderKind::Fake => Err(WorkbenchError::InvalidInput(
                "The fake provider has no limits.".into(),
            )),
        }
    }
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;
