//! Agent usage and account limits for the native app (SPEC-012). Mapping only: the core reads the
//! context usage, holds the limits in memory and runs, coalesces and throttles their refresh.
//!
//! Not yet built or exercised on macOS (SPEC-012 Increment 1 ships no native UI).
use crate::agent::{ModelRef, ProviderKind};
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{Lane, agent as core};

/// Whether a provider reports one usage measure.
#[derive(uniffi::Enum)]
pub enum UsageSupport {
    Reported,
    Partial,
    NotReported,
}

/// Why a usage action cannot run.
#[derive(uniffi::Enum)]
pub enum UsageActionUnavailable {
    NotYetSupported,
    NotOfferedByProvider,
}

/// Whether a usage action (Refresh limits, Compact now) can run.
#[derive(uniffi::Enum)]
pub enum UsageActionSupport {
    Available,
    Unavailable { reason: UsageActionUnavailable },
}

/// What a provider reports about context and limits, from the core's provider table.
#[derive(uniffi::Record)]
pub struct UsageCapabilities {
    pub provider: ProviderKind,
    pub context_footprint: UsageSupport,
    pub context_window: UsageSupport,
    pub account_limits: UsageSupport,
    pub refresh_limits: UsageActionSupport,
    pub compact_now: UsageActionSupport,
}

/// Token counters of one report; `None` is not reported, never zero.
#[derive(uniffi::Record)]
pub struct TokenCounts {
    pub input: Option<u64>,
    pub cached_input: Option<u64>,
    pub cache_write_input: Option<u64>,
    pub output: Option<u64>,
    pub reasoning_output: Option<u64>,
    pub total: Option<u64>,
}

/// The last context usage a run of the context reported.
#[derive(uniffi::Record)]
pub struct ContextObservation {
    pub context_id: String,
    pub run_id: String,
    pub model: ModelRef,
    pub observed_at: String,
    pub footprint_tokens: u64,
    pub window_tokens: Option<u64>,
    /// Claude Code's footprint is the last request's prompt size, not an exact context size.
    pub approximate: bool,
    pub last: TokenCounts,
    pub cumulative: Option<TokenCounts>,
}

/// Whose context a discussion's usage describes.
#[derive(uniffi::Enum)]
pub enum ContextScope {
    Personal,
    /// One session: the specification's shared worker context.
    SharedWorker {
        specification_id: String,
    },
}

/// The state of a context's usage.
#[derive(uniffi::Enum)]
pub enum ContextState {
    NoContext,
    NotReportedYet,
    Reported { observation: ContextObservation },
    Unreadable,
}

/// Why no percentage is shown.
#[derive(uniffi::Enum)]
pub enum UsageGap {
    ProviderDoesNotReport,
    WindowUnknown,
    NoRunYet,
    InvalidReport,
}

/// A discussion's current agent context usage.
#[derive(uniffi::Record)]
pub struct ContextUsage {
    pub conversation_id: String,
    pub scope: ContextScope,
    pub context_id: Option<String>,
    pub provider: Option<ProviderKind>,
    pub capabilities: Option<UsageCapabilities>,
    pub state: ContextState,
    pub percent_used: Option<u32>,
    pub gap: Option<UsageGap>,
    pub selected_model_differs: bool,
}

/// What started a limits refresh: opening a usage view (throttled) or the explicit Refresh.
#[derive(uniffi::Enum)]
pub enum LimitsRefresh {
    Opened,
    Requested,
}

/// What limits describe.
#[derive(uniffi::Enum)]
pub enum LimitsScope {
    AccountWide,
}

/// A sign-in without subscription limits.
#[derive(uniffi::Enum)]
pub enum NonSubscriptionAuth {
    ApiKey,
    AmazonBedrock,
    NoOpenAiAuth,
}

/// Where held limits came from.
#[derive(uniffi::Enum)]
pub enum LimitsSource {
    AccountRead,
    ReportedInRuns,
}

/// Why held limits are no longer current.
#[derive(uniffi::Enum)]
pub enum StaleReason {
    RefreshFailed,
    ProviderSettingsChanged,
}

/// A bucket's reported state.
#[derive(uniffi::Enum)]
pub enum LimitStatus {
    Allowed,
    Warning,
    Reached { reason: Option<String> },
}

/// Which window of a bucket.
#[derive(uniffi::Enum)]
pub enum LimitWindowSlot {
    Primary,
    Secondary,
    Reported,
}

/// One limit window; absent fields are unavailable.
#[derive(uniffi::Record)]
pub struct LimitWindow {
    pub slot: LimitWindowSlot,
    pub used_percent: Option<u32>,
    pub duration_minutes: Option<u64>,
    pub resets_at: Option<String>,
    /// Claude Code's `utilization` exactly as reported; its scale is unverified.
    pub reported_utilization: Option<f64>,
}

/// One limit bucket.
#[derive(uniffi::Record)]
pub struct LimitBucket {
    pub id: Option<String>,
    pub label: Option<String>,
    pub plan_type: Option<String>,
    pub status: Option<LimitStatus>,
    pub observed_at: String,
    pub windows: Vec<LimitWindow>,
}

/// Held limits.
#[derive(uniffi::Record)]
pub struct LimitsSnapshot {
    pub source: LimitsSource,
    pub read_at: String,
    pub fresh_until: String,
    pub stale: Option<StaleReason>,
    pub ordinary_usage_allowed: Option<bool>,
    pub buckets: Vec<LimitBucket>,
}

/// The state of a provider's limits.
#[derive(uniffi::Enum)]
pub enum LimitsState {
    Unread,
    Unsupported,
    NotSignedIn,
    NotSubscription { auth: NonSubscriptionAuth },
    Read { snapshot: LimitsSnapshot },
}

/// Why the last refresh failed.
#[derive(uniffi::Enum)]
pub enum LimitsFailureKind {
    Disabled,
    NotInstalled,
    ProviderFailed,
    Malformed,
}

/// The last refresh failure; `detail` is bounded and redacted by the core.
#[derive(uniffi::Record)]
pub struct LimitsFailure {
    pub kind: LimitsFailureKind,
    pub detail: String,
    pub at: String,
}

/// A provider's held account limits.
#[derive(uniffi::Record)]
pub struct ProviderLimits {
    pub provider: ProviderKind,
    pub scope: LimitsScope,
    pub state: LimitsState,
    pub last_failure: Option<LimitsFailure>,
    pub refresh: UsageActionSupport,
    pub refreshing: bool,
}

impl From<core::UsageSupport> for UsageSupport {
    fn from(value: core::UsageSupport) -> Self {
        match value {
            core::UsageSupport::Reported => Self::Reported,
            core::UsageSupport::Partial => Self::Partial,
            core::UsageSupport::NotReported => Self::NotReported,
        }
    }
}
impl From<core::UsageActionSupport> for UsageActionSupport {
    fn from(value: core::UsageActionSupport) -> Self {
        match value {
            core::UsageActionSupport::Available => Self::Available,
            core::UsageActionSupport::Unavailable { reason } => Self::Unavailable {
                reason: match reason {
                    core::UsageActionUnavailable::NotYetSupported => {
                        UsageActionUnavailable::NotYetSupported
                    }
                    core::UsageActionUnavailable::NotOfferedByProvider => {
                        UsageActionUnavailable::NotOfferedByProvider
                    }
                },
            },
        }
    }
}
impl From<core::UsageCapabilities> for UsageCapabilities {
    fn from(v: core::UsageCapabilities) -> Self {
        Self {
            provider: v.provider.into(),
            context_footprint: v.context_footprint.into(),
            context_window: v.context_window.into(),
            account_limits: v.account_limits.into(),
            refresh_limits: v.refresh_limits.into(),
            compact_now: v.compact_now.into(),
        }
    }
}
impl From<core::TokenCounts> for TokenCounts {
    fn from(v: core::TokenCounts) -> Self {
        Self {
            input: v.input,
            cached_input: v.cached_input,
            cache_write_input: v.cache_write_input,
            output: v.output,
            reasoning_output: v.reasoning_output,
            total: v.total,
        }
    }
}
impl From<core::ContextObservation> for ContextObservation {
    fn from(v: core::ContextObservation) -> Self {
        Self {
            context_id: v.context_id,
            run_id: v.run_id,
            model: v.model.into(),
            observed_at: v.observed_at,
            footprint_tokens: v.footprint_tokens,
            window_tokens: v.window_tokens,
            approximate: v.approximate,
            last: v.last.into(),
            cumulative: v.cumulative.map(Into::into),
        }
    }
}
impl From<core::ContextUsage> for ContextUsage {
    fn from(v: core::ContextUsage) -> Self {
        Self {
            conversation_id: v.conversation_id,
            scope: match v.scope {
                core::ContextScope::Personal => ContextScope::Personal,
                core::ContextScope::SharedWorker { specification_id } => {
                    ContextScope::SharedWorker { specification_id }
                }
            },
            context_id: v.context_id,
            provider: v.provider.map(Into::into),
            capabilities: v.capabilities.map(Into::into),
            state: match v.state {
                core::ContextState::NoContext => ContextState::NoContext,
                core::ContextState::NotReportedYet => ContextState::NotReportedYet,
                core::ContextState::Reported(observation) => ContextState::Reported {
                    observation: observation.into(),
                },
                core::ContextState::Unreadable => ContextState::Unreadable,
            },
            percent_used: v.percent_used,
            gap: v.gap.map(|gap| match gap {
                core::UsageGap::ProviderDoesNotReport => UsageGap::ProviderDoesNotReport,
                core::UsageGap::WindowUnknown => UsageGap::WindowUnknown,
                core::UsageGap::NoRunYet => UsageGap::NoRunYet,
                core::UsageGap::InvalidReport => UsageGap::InvalidReport,
            }),
            selected_model_differs: v.selected_model_differs,
        }
    }
}
impl From<LimitsRefresh> for core::LimitsRefresh {
    fn from(value: LimitsRefresh) -> Self {
        match value {
            LimitsRefresh::Opened => Self::Opened,
            LimitsRefresh::Requested => Self::Requested,
        }
    }
}
impl From<core::LimitWindow> for LimitWindow {
    fn from(v: core::LimitWindow) -> Self {
        Self {
            slot: match v.slot {
                core::LimitWindowSlot::Primary => LimitWindowSlot::Primary,
                core::LimitWindowSlot::Secondary => LimitWindowSlot::Secondary,
                core::LimitWindowSlot::Reported => LimitWindowSlot::Reported,
            },
            used_percent: v.used_percent,
            duration_minutes: v.duration_minutes,
            resets_at: v.resets_at,
            reported_utilization: v.reported_utilization,
        }
    }
}
impl From<core::LimitBucket> for LimitBucket {
    fn from(v: core::LimitBucket) -> Self {
        Self {
            id: v.id,
            label: v.label,
            plan_type: v.plan_type,
            status: v.status.map(|status| match status {
                core::LimitStatus::Allowed => LimitStatus::Allowed,
                core::LimitStatus::Warning => LimitStatus::Warning,
                core::LimitStatus::Reached { reason } => LimitStatus::Reached { reason },
            }),
            observed_at: v.observed_at,
            windows: v.windows.into_iter().map(Into::into).collect(),
        }
    }
}
impl From<core::LimitsSnapshot> for LimitsSnapshot {
    fn from(v: core::LimitsSnapshot) -> Self {
        Self {
            source: match v.source {
                core::LimitsSource::AccountRead => LimitsSource::AccountRead,
                core::LimitsSource::ReportedInRuns => LimitsSource::ReportedInRuns,
            },
            read_at: v.read_at,
            fresh_until: v.fresh_until,
            stale: v.stale.map(|stale| match stale {
                core::StaleReason::RefreshFailed => StaleReason::RefreshFailed,
                core::StaleReason::ProviderSettingsChanged => StaleReason::ProviderSettingsChanged,
            }),
            ordinary_usage_allowed: v.ordinary_usage_allowed,
            buckets: v.buckets.into_iter().map(Into::into).collect(),
        }
    }
}
impl From<core::ProviderLimits> for ProviderLimits {
    fn from(v: core::ProviderLimits) -> Self {
        Self {
            provider: v.provider.into(),
            scope: match v.scope {
                core::LimitsScope::AccountWide => LimitsScope::AccountWide,
            },
            state: match v.state {
                core::LimitsState::Unread => LimitsState::Unread,
                core::LimitsState::Unsupported => LimitsState::Unsupported,
                core::LimitsState::NotSignedIn => LimitsState::NotSignedIn,
                core::LimitsState::NotSubscription(auth) => LimitsState::NotSubscription {
                    auth: match auth {
                        core::NonSubscriptionAuth::ApiKey => NonSubscriptionAuth::ApiKey,
                        core::NonSubscriptionAuth::AmazonBedrock => {
                            NonSubscriptionAuth::AmazonBedrock
                        }
                        core::NonSubscriptionAuth::NoOpenAiAuth => {
                            NonSubscriptionAuth::NoOpenAiAuth
                        }
                    },
                },
                core::LimitsState::Read(snapshot) => LimitsState::Read {
                    snapshot: snapshot.into(),
                },
            },
            last_failure: v.last_failure.map(|failure| LimitsFailure {
                kind: match failure.kind {
                    core::LimitsFailureKind::Disabled => LimitsFailureKind::Disabled,
                    core::LimitsFailureKind::NotInstalled => LimitsFailureKind::NotInstalled,
                    core::LimitsFailureKind::ProviderFailed => LimitsFailureKind::ProviderFailed,
                    core::LimitsFailureKind::Malformed => LimitsFailureKind::Malformed,
                },
                detail: failure.detail,
                at: failure.at,
            }),
            refresh: v.refresh.into(),
            refreshing: v.refreshing,
        }
    }
}

#[uniffi::export]
impl Workbench {
    /// The discussion's current agent context usage from stored run reports. Starts nothing.
    pub async fn context_usage(
        &self,
        conversation_id: String,
    ) -> Result<ContextUsage, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.context_usage(&conversation_id)
        })
        .await?
        .into())
    }

    /// The provider's limits held in memory (empty after a restart). Starts nothing.
    pub async fn provider_limits(
        &self,
        provider: ProviderKind,
    ) -> Result<ProviderLimits, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            Ok(inner.provider_limits(provider.into()))
        })
        .await?
        .into())
    }

    /// Refreshes the provider's account limits: `Opened` reuses a read within the core's interval,
    /// a running refresh is joined (the result is marked refreshing; `ProviderLimitsChanged`
    /// announces its settlement). Cancellable under `operation_id`.
    pub async fn refresh_provider_limits(
        &self,
        operation_id: String,
        provider: ProviderKind,
        trigger: LimitsRefresh,
    ) -> Result<ProviderLimits, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(self
            .run_operation(Lane::External, operation_id, move |cancellation| {
                inner.refresh_provider_limits(provider.into(), trigger.into(), &cancellation)
            })
            .await?
            .into())
    }
}
