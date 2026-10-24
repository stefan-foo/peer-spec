//! Agent usage (SPEC-012): a discussion's context usage, a provider's account limits and the cost
//! its sessions reported. The core reads the context usage from stored run reports and the cost
//! from its ledger, holds the limits in memory, and runs,
//! coalesces and throttles their refresh; these commands only forward its calls. Reading starts
//! nothing; only `refresh_provider_limits` may start the provider's account read.

use peer_spec_core::agent::{
    ContextUsage, LimitsRefresh, ProviderCost, ProviderKind, ProviderLimits,
};
use peer_spec_core::{Lane, WorkbenchFailure};
use tauri::State;

use super::{run_operation, submit, workbench};
use crate::state::LaunchedWorkbench;

/// The discussion's current agent context usage: its own context, or in One session the
/// specification's shared worker context. Reads stored run reports only.
#[tauri::command(rename_all = "snake_case")]
pub async fn context_usage(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
) -> Result<ContextUsage, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.context_usage(&conversation_id)
    })
    .await
}

/// The provider's limits held in memory; `Unread` after a restart until a refresh. Starts nothing.
#[tauri::command(rename_all = "snake_case")]
pub async fn provider_limits(
    launched: State<'_, LaunchedWorkbench>,
    provider: ProviderKind,
) -> Result<ProviderLimits, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        Ok(workbench.provider_limits(provider))
    })
    .await
}

/// What the provider's sessions reported they cost, all of them ever, per currency. Reads the
/// core's cost ledger only; starts nothing.
#[tauri::command(rename_all = "snake_case")]
pub async fn provider_cost(
    launched: State<'_, LaunchedWorkbench>,
    provider: ProviderKind,
) -> Result<ProviderCost, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.provider_cost(provider)
    })
    .await
}

/// Refreshes the provider's account limits. `Opened` (a usage view opened) reuses a read within
/// the core's interval; `Requested` (the explicit Refresh) reads again. While a refresh runs, the
/// call returns the held limits marked `refreshing` at once and `ProviderLimitsChanged` announces
/// the settlement. Cancellable under `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn refresh_provider_limits(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
    provider: ProviderKind,
    trigger: LimitsRefresh,
) -> Result<ProviderLimits, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| {
            workbench.refresh_provider_limits(provider, trigger, &cancellation)
        },
    )
    .await
}
