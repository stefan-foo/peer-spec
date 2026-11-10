//! The latest context-usage observation of each agent context, and the read that says how full a
//! discussion's context is (SPEC-012 D3, D4).
//!
//! Provider adapters decode their reports into a [`UsageReport`] (`providers::codex::usage`,
//! `providers::claude::usage`); this module owns the observation time, persistence and the read.
//! The latest observation of a run is stored in its snapshot under `$.context_usage`, like
//! `$.work_steps`, so there is no schema change: `persistence::save` keeps the key when it
//! rewrites the snapshot, and every write raises `RunChanged` through `persistence::publish_run`.
//!
//! The read resolves which context a discussion continues: its own personal context
//! (`agent_contexts`), or in One session the specification's shared worker context
//! (`editing_specs.worker_context_id`, U6). A reset or a worker rotation replaces the context id,
//! so the previous observation stops being returned without any cleanup (R2.4). Reading starts no
//! provider and writes nothing.
//!
//! A reported session cost is also recorded in the cost ledger (`cost`) in the same transaction
//! as the snapshot, and the read adds the ledger's totals for the context's session, the
//! discussion and the provider.
//!
//! Dependency direction: used by the provider adapters and the interfaces; uses `persistence` for
//! change notices and the provider capability table, and `cost` for the ledger.
use super::cost::{self, ContextCost};
use super::{AgentRun, ModelRef, ProviderKind, UsageCapabilities, UsageSupport, persistence};
use super::{unavailable, work_steps::PERSIST_INTERVAL};
use crate::conversations::ComposerPreferences;
use crate::{CoreState, Workbench, WorkbenchError};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::time::{Instant, SystemTime};

/// Token counts as the provider reported them for one scope; `None` is unavailable, never zero.
///
/// `cached_input` and `cache_write_input` are parts of `input`, and `reasoning_output` is part of
/// `output`: none of them is added to a total again (R2.2). Claude Code reports no total, and its
/// `input` is the sum of its three reported input counters (SPEC-012 D6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TokenCounts {
    pub input: Option<u64>,
    pub cached_input: Option<u64>,
    pub cache_write_input: Option<u64>,
    pub output: Option<u64>,
    pub reasoning_output: Option<u64>,
    pub total: Option<u64>,
}

/// One provider report of how full a context was after a request (SPEC-012 D3). Stored in the
/// reporting run's snapshot; immutable once recorded except by a newer report of the same run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ContextObservation {
    pub context_id: String,
    pub run_id: String,
    /// The run's effective model, else its requested model.
    pub model: ModelRef,
    /// UTC time the core received the report (`2026-10-12T10:08:03Z`).
    pub observed_at: String,
    /// The last request's footprint: the numerator of the meter (never a cumulative count).
    pub footprint_tokens: u64,
    /// The reported context window; `None` when the provider did not report a positive one.
    pub window_tokens: Option<u64>,
    /// The footprint is derived from reported counters rather than reported as one figure
    /// (Claude Code, U5).
    pub approximate: bool,
    /// The last request's counts.
    pub last: TokenCounts,
    /// The context's cumulative counts when the provider reports them (Codex thread totals).
    pub cumulative: Option<TokenCounts>,
    /// Cost of the complete provider session, as reported by the provider, never an account
    /// balance or a per-turn charge. Absent on older observations and unsupported providers.
    #[serde(default)]
    pub session_cost: Option<SessionCost>,
}

/// A provider-reported cumulative session cost (OpenCode's `usage_update.cost`, Claude Code's
/// `total_cost_usd`). A decimal string preserves the provider's numeric value without introducing
/// binary-float equality into persisted context readings; the cost ledger sums it exactly.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SessionCost {
    pub amount: String,
    pub currency: String,
}

/// Whose context a discussion's reading describes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ContextScope {
    /// The discussion's own context.
    Personal,
    /// The specification's shared worker context, which every discussion continues in One
    /// session (U6).
    SharedWorker { specification_id: String },
}

/// What is known about the context's fill.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ContextState {
    /// The discussion has no agent context yet (or it was reset).
    NoContext,
    /// The context exists, but no run of it reported usage.
    NotReportedYet,
    Reported(ContextObservation),
    /// A stored observation the core cannot decode; shown as unavailable, never as zero.
    Unreadable,
}

/// Why the meter shows no percentage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum UsageGap {
    /// The context's provider does not report its footprint.
    ProviderDoesNotReport,
    /// The provider reported a footprint but no positive context window.
    WindowUnknown,
    /// No run of this context has reported usage yet.
    NoRunYet,
    /// The stored report cannot be read.
    InvalidReport,
}

/// A discussion's context reading for the meter (SPEC-012 D3, REQ-095).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ContextUsage {
    pub conversation_id: String,
    pub scope: ContextScope,
    /// The context the reading describes; `None` with [`ContextState::NoContext`].
    pub context_id: Option<String>,
    /// The provider of the context's latest run; `None` when no run exists.
    pub provider: Option<ProviderKind>,
    pub capabilities: Option<UsageCapabilities>,
    pub state: ContextState,
    /// Rounded `footprint / window` in percent; may exceed 100 (the interface clamps only the
    /// drawing). `None` explains itself through `gap`.
    pub percent_used: Option<u32>,
    pub gap: Option<UsageGap>,
    /// The discussion saved a model other than the observation's, so the reading is historical.
    pub selected_model_differs: bool,
    /// What the context's session, the discussion and the provider cost, from the cost ledger;
    /// `None` when the provider does not report cost or no run of the context exists.
    pub cost: Option<ContextCost>,
}

/// A decoded provider report, before the core records whose run it is and when it arrived.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct UsageReport {
    pub footprint_tokens: u64,
    pub window_tokens: Option<u64>,
    pub approximate: bool,
    pub last: TokenCounts,
    pub cumulative: Option<TokenCounts>,
    pub session_cost: Option<SessionCost>,
}

impl UsageReport {
    /// A window of zero is no window (R2.3).
    pub(super) fn new(
        footprint_tokens: u64,
        window_tokens: Option<u64>,
        approximate: bool,
        last: TokenCounts,
        cumulative: Option<TokenCounts>,
    ) -> Self {
        Self {
            footprint_tokens,
            window_tokens: window_tokens.filter(|window| *window > 0),
            approximate,
            last,
            cumulative,
            session_cost: None,
        }
    }
}

/// Rounded percentage of `window` that `footprint` fills; may exceed 100.
fn percent_used(footprint: u64, window: u64) -> u32 {
    let percent = (u128::from(footprint) * 100 + u128::from(window) / 2) / u128::from(window);
    u32::try_from(percent).unwrap_or(u32::MAX)
}

/// The latest observation of one active provider turn. Reports stay in memory until the work-step
/// interval passes; the turn's teardown flushes before the caller records a terminal outcome.
pub(super) struct TurnContextUsage {
    pending: Option<ContextObservation>,
    /// The discussion of the run whose observation is pending; the cost ledger attributes the
    /// session's growth to it.
    conversation_id: String,
    last_persisted: Instant,
}

impl TurnContextUsage {
    pub(super) fn new() -> Self {
        Self {
            pending: None,
            conversation_id: String::new(),
            last_persisted: Instant::now(),
        }
    }

    /// Replaces the pending observation with `report` for `run`'s context.
    pub(super) fn record(&mut self, run: &AgentRun, report: UsageReport) {
        run.conversation_id.clone_into(&mut self.conversation_id);
        self.pending = Some(ContextObservation {
            context_id: run.context_id.clone(),
            run_id: run.run_id.clone(),
            model: run
                .effective_model
                .clone()
                .unwrap_or_else(|| run.requested_model.clone()),
            observed_at: crate::diagnostics_log::utc_timestamp(SystemTime::now()),
            footprint_tokens: report.footprint_tokens,
            window_tokens: report.window_tokens,
            approximate: report.approximate,
            last: report.last,
            cumulative: report.cumulative,
            session_cost: report.session_cost,
        });
    }

    pub(super) fn flush_due(&mut self, core: &CoreState, run_id: &str) {
        if self.last_persisted.elapsed() >= PERSIST_INTERVAL {
            self.flush(core, run_id);
        }
    }

    /// Writes the pending observation into the run's snapshot and its reported session cost into
    /// the cost ledger, and publishes the run. The reading is evidence beside the turn, never its
    /// outcome: a failed write is logged by its kind and the turn goes on (an unreadable ledger
    /// row loses only the cost, the meter is still written).
    pub(super) fn flush(&mut self, core: &CoreState, run_id: &str) {
        let Some(observation) = self.pending.take() else {
            return;
        };
        if let Err(error) = self.write(core, run_id, &observation) {
            crate::diagnostics_log::warning(
                "agent.usage",
                format_args!("a turn's context usage was not recorded ({})", error.code()),
            );
        }
        self.last_persisted = Instant::now();
    }

    fn write(
        &self,
        core: &CoreState,
        run_id: &str,
        observation: &ContextObservation,
    ) -> Result<(), WorkbenchError> {
        let state = core.writer()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let changed = transaction.execute(
            "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.context_usage',json(?2)) WHERE id=?1",
            params![run_id, serde_json::to_string(observation)?],
        )?;
        if changed != 1 {
            return Err(unavailable("Agent run is unavailable."));
        }
        if let Some(cost) = &observation.session_cost {
            let entry = cost::Entry {
                run_id,
                conversation_id: &self.conversation_id,
                context_id: &observation.context_id,
                provider: observation.model.provider,
                currency: &cost.currency,
            };
            // A failed statement leaves the transaction open, so the meter is still written.
            if let Err(error) =
                cost::record(&transaction, &entry, &cost.amount, &observation.observed_at)
            {
                crate::diagnostics_log::warning(
                    "agent.usage",
                    format_args!("a turn's session cost was not recorded ({})", error.code()),
                );
            }
        }
        transaction.commit()?;
        persistence::publish_run(&state, run_id)?;
        Ok(())
    }
}

impl Workbench {
    /// The discussion's context reading for the meter (SPEC-012 D4). In One session it describes
    /// the specification's shared worker context; otherwise the discussion's own context. Reads
    /// retained snapshots only: starts no provider, thread or turn and writes nothing (R1.4,
    /// R6.1). Invalid identities and unavailable discussions are errors; an undecodable stored
    /// observation is [`ContextState::Unreadable`].
    pub fn context_usage(&self, conversation_id: &str) -> Result<ContextUsage, WorkbenchError> {
        crate::conversations::valid_id(conversation_id)?;
        let reads = self.core.reads()?;
        crate::conversations::required_conversation(&reads, conversation_id)?;
        let (specification_id, preferences): (Option<String>, ComposerPreferences) = reads
            .query_row(
                "SELECT specification_id,composer_preferences FROM conversations WHERE id=?1",
                [conversation_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
        let worker = match &specification_id {
            Some(id) => reads
                .query_row(
                    "SELECT worker_context_id FROM editing_specs WHERE specification_id=?1 AND effective_mode='SingleWorker'",
                    [id],
                    |row| row.get::<_, Option<String>>(0),
                )
                .optional()?,
            None => None,
        };
        let (scope, context_id) = match (worker, specification_id) {
            (Some(context), Some(specification_id)) => {
                (ContextScope::SharedWorker { specification_id }, context)
            }
            _ => (
                ContextScope::Personal,
                reads
                    .query_row(
                        "SELECT context_id FROM agent_contexts WHERE conversation_id=?1 AND closed_reason IS NULL",
                        [conversation_id],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?,
            ),
        };
        let mut usage = ContextUsage {
            conversation_id: conversation_id.to_owned(),
            scope,
            context_id: context_id.clone(),
            provider: None,
            capabilities: None,
            state: ContextState::NoContext,
            percent_used: None,
            gap: Some(UsageGap::NoRunYet),
            selected_model_differs: false,
            cost: None,
        };
        let Some(context_id) = context_id else {
            return Ok(usage);
        };
        // Runs of the context, newest first: the discussion's own runs, or in One session the
        // runs of every discussion of the specification (`conversations_specification`).
        let (owner_filter, owner) = match &usage.scope {
            ContextScope::Personal => ("r.conversation_id=?1", conversation_id),
            ContextScope::SharedWorker { specification_id } => (
                "r.conversation_id IN(SELECT id FROM conversations WHERE specification_id=?1)",
                specification_id.as_str(),
            ),
        };
        // With the context's provider boundary, which Compact now depends on
        // ([`ProviderKind::compact_now`]).
        let newest = |extra: &str| -> Result<
            Option<(Option<String>, String, Option<String>)>,
            WorkbenchError,
        > {
            Ok(reads
                .query_row(
                    &format!(
                        "SELECT json_extract(r.snapshot,'$.context_usage'),json_extract(r.snapshot,'$.requested_model.provider'),
                             (SELECT boundary FROM agent_continuity WHERE context_id=?2)
                         FROM agent_runs r WHERE {owner_filter} AND json_extract(r.snapshot,'$.context_id')=?2{extra} ORDER BY r.ordinal DESC LIMIT 1"
                    ),
                    params![owner, context_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?)
        };
        let Some((_, provider, boundary)) = newest("")? else {
            // A context id is bound but no run of it exists (for example a rotated worker).
            usage.state = ContextState::NotReportedYet;
            return Ok(usage);
        };
        let provider: ProviderKind = serde_json::from_value(serde_json::Value::String(provider))?;
        let boundary: Option<serde_json::Value> = boundary
            .map(|boundary| serde_json::from_str(&boundary))
            .transpose()?;
        let with_compact_now = |provider: ProviderKind| UsageCapabilities {
            compact_now: provider.compact_now(boundary.as_ref()),
            ..provider.usage()
        };
        let capabilities = with_compact_now(provider);
        usage.provider = Some(provider);
        usage.capabilities = Some(capabilities);
        if capabilities.cost != UsageSupport::NotReported {
            usage.cost = Some(cost::context_cost(
                &reads,
                &context_id,
                conversation_id,
                provider,
            )?);
        }
        let observed = newest(" AND json_type(r.snapshot,'$.context_usage') IS NOT NULL")?
            .and_then(|(observation, _, _)| observation);
        let Some(observation) = observed else {
            usage.state = ContextState::NotReportedYet;
            if capabilities.context_footprint == UsageSupport::NotReported {
                usage.gap = Some(UsageGap::ProviderDoesNotReport);
            }
            return Ok(usage);
        };
        let Ok(observation) = serde_json::from_str::<ContextObservation>(&observation) else {
            usage.state = ContextState::Unreadable;
            usage.gap = Some(UsageGap::InvalidReport);
            return Ok(usage);
        };
        usage.provider = Some(observation.model.provider);
        usage.capabilities = Some(with_compact_now(observation.model.provider));
        usage.selected_model_differs = matches!(usage.scope, ContextScope::Personal)
            && preferences
                .model
                .as_ref()
                .is_some_and(|selected| selected.model != observation.model);
        match observation.window_tokens {
            Some(window) => {
                usage.percent_used = Some(percent_used(observation.footprint_tokens, window));
                usage.gap = None;
            }
            None => usage.gap = Some(UsageGap::WindowUnknown),
        }
        usage.state = ContextState::Reported(observation);
        Ok(usage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::AgentRunStatus;
    use crate::review::test_support::ProposalFixture;

    fn report(footprint: u64, window: Option<u64>) -> UsageReport {
        UsageReport::new(
            footprint,
            window,
            false,
            TokenCounts {
                input: Some(footprint.saturating_sub(10)),
                cached_input: Some(footprint / 2),
                output: Some(10),
                total: Some(footprint),
                ..TokenCounts::default()
            },
            Some(TokenCounts {
                total: Some(footprint * 3),
                ..TokenCounts::default()
            }),
        )
    }

    fn bind_context(fixture: &ProposalFixture, context_id: &str) {
        fixture
            .database()
            .execute(
                "INSERT INTO agent_contexts(conversation_id,context_id) VALUES(?1,?2) ON CONFLICT(conversation_id) DO UPDATE SET context_id=excluded.context_id",
                params![fixture.conversation_id, context_id],
            )
            .unwrap();
    }

    fn record(app: &Workbench, run: &AgentRun, report: UsageReport) {
        let mut capture = TurnContextUsage::new();
        capture.record(run, report);
        capture.flush(&app.core, &run.run_id);
    }

    #[test]
    fn percentages_round_may_exceed_the_window_and_zero_windows_are_unknown() {
        assert_eq!(percent_used(155_000, 250_000), 62);
        assert_eq!(percent_used(1, 3), 33);
        assert_eq!(percent_used(2, 3), 67);
        assert_eq!(percent_used(300, 200), 150);
        assert_eq!(percent_used(u64::MAX, 1), u32::MAX);
        assert_eq!(report(5, Some(0)).window_tokens, None);
        // Subset counts are reported, never added to the total.
        let counts = report(100, Some(1000)).last;
        assert_eq!(counts.total, Some(100));
        assert_eq!(counts.input, Some(90));
        assert_eq!(counts.cached_input, Some(50));
    }

    /// R1.4, R2.4: no context, then a context without reports, then the latest report of the
    /// current context; a reset drops the reading. Reading starts nothing and writes nothing.
    #[test]
    fn the_read_follows_the_current_context_and_reset_invalidates_it() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = app.agent_run(&fixture.run_id).unwrap();
        let usage = app.context_usage(&fixture.conversation_id).unwrap();
        assert_eq!(usage.state, ContextState::NoContext);
        assert_eq!(usage.gap, Some(UsageGap::NoRunYet));
        assert_eq!(usage.provider, None);
        bind_context(&fixture, &run.context_id);
        let usage = app.context_usage(&fixture.conversation_id).unwrap();
        assert_eq!(usage.state, ContextState::NotReportedYet);
        assert_eq!(usage.provider, Some(ProviderKind::Codex));
        assert_eq!(usage.capabilities, Some(ProviderKind::Codex.usage()));
        let before = app.latest_change_sequence();
        record(&app, &run, report(155_000, Some(250_000)));
        assert!(app.core.changes().notices_after(before).iter().any(|notice| matches!(&notice.kind, crate::ChangeKind::RunChanged { run_id, .. } if run_id == &run.run_id)));
        let sequence = app.latest_change_sequence();
        let usage = app.context_usage(&fixture.conversation_id).unwrap();
        assert_eq!(
            app.latest_change_sequence(),
            sequence,
            "reading writes nothing"
        );
        assert_eq!(usage.scope, ContextScope::Personal);
        assert_eq!(usage.percent_used, Some(62));
        assert_eq!(usage.gap, None);
        assert!(!usage.selected_model_differs);
        let ContextState::Reported(observation) = &usage.state else {
            panic!("a recorded observation is reported");
        };
        assert_eq!(observation.context_id, run.context_id);
        assert_eq!(observation.model, run.requested_model);
        assert_eq!(observation.cumulative.unwrap().total, Some(465_000));
        // A report of another context of the same discussion is not this context's reading.
        let other = uuid::Uuid::new_v4().to_string();
        bind_context(&fixture, &other);
        assert_eq!(
            app.context_usage(&fixture.conversation_id).unwrap().state,
            ContextState::NotReportedYet,
            "a replaced context has no reading until its own run reports"
        );
        bind_context(&fixture, &run.context_id);
        app.reset_agent_context(&fixture.conversation_id).unwrap();
        assert_eq!(
            app.context_usage(&fixture.conversation_id).unwrap().state,
            ContextState::NoContext
        );
        assert!(app.context_usage("invalid").is_err());
        assert!(
            app.context_usage(&uuid::Uuid::new_v4().to_string())
                .is_err()
        );
    }

    #[test]
    fn unknown_windows_corrupt_reports_and_model_changes_are_explicit() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = app.agent_run(&fixture.run_id).unwrap();
        bind_context(&fixture, &run.context_id);
        record(&app, &run, report(300_000, None));
        let usage = app.context_usage(&fixture.conversation_id).unwrap();
        assert_eq!(usage.percent_used, None);
        assert_eq!(usage.gap, Some(UsageGap::WindowUnknown));
        let mut preferences = ComposerPreferences {
            to: crate::conversations::ComposerRecipient::Chat,
            model: Some(crate::preferences::InlineChatDefaults {
                model: ModelRef::codex("another-model"),
                reasoning_effort: "high".into(),
            }),
            mode: None,
            specification_changes: None,
            commands_allowed: false,
            app_screenshots_allowed: false,
        };
        let save = |preferences: &ComposerPreferences| {
            fixture
                .database()
                .execute(
                    "UPDATE conversations SET composer_preferences=?2 WHERE id=?1",
                    params![
                        fixture.conversation_id,
                        serde_json::to_string(preferences).unwrap()
                    ],
                )
                .unwrap();
        };
        save(&preferences);
        assert!(
            app.context_usage(&fixture.conversation_id)
                .unwrap()
                .selected_model_differs
        );
        preferences.model.as_mut().unwrap().model = run.requested_model.clone();
        save(&preferences);
        assert!(
            !app.context_usage(&fixture.conversation_id)
                .unwrap()
                .selected_model_differs
        );
        fixture
            .database()
            .execute(
                "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.context_usage',json('{\"footprint_tokens\":-1}')) WHERE id=?1",
                [&fixture.run_id],
            )
            .unwrap();
        let usage = app.context_usage(&fixture.conversation_id).unwrap();
        assert_eq!(usage.state, ContextState::Unreadable);
        assert_eq!(usage.gap, Some(UsageGap::InvalidReport));
        assert_eq!(usage.percent_used, None);
    }

    /// U6: in One session every discussion of the specification reads the shared worker context,
    /// including reports of runs in other discussions; the personal context is not used.
    #[test]
    fn one_session_reads_the_shared_worker_context() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        let personal = run.context_id.clone();
        bind_context(&fixture, &personal);
        record(&app, &run, report(10, Some(100)));
        // A second discussion of the specification ran in the worker context.
        let other = app
            .start_chat_draft(
                &crate::conversations::DiscussionOwner::specification(&fixture.specification_id),
                &uuid::Uuid::new_v4().to_string(),
            )
            .unwrap();
        let other = app
            .save_draft(&other.id, other.revision, "Other", "Other text")
            .unwrap();
        let receipt = app
            .submit_message(&other.id, other.revision, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let worker = uuid::Uuid::new_v4().to_string();
        run.run_id = uuid::Uuid::new_v4().to_string();
        run.conversation_id = receipt.conversation_id.clone();
        run.context_id = worker.clone();
        fixture
            .database()
            .execute(
                "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
                params![
                    run.run_id,
                    run.conversation_id,
                    serde_json::to_string(&run).unwrap()
                ],
            )
            .unwrap();
        record(&app, &run, report(80, Some(100)));
        let set_mode = |mode: &str, context: Option<&str>| {
            fixture
                .database()
                .execute(
                    "UPDATE editing_specs SET effective_mode=?2,selected_mode=?2,worker_context_id=?3 WHERE specification_id=?1",
                    params![fixture.specification_id, mode, context],
                )
                .unwrap();
        };
        assert_eq!(
            app.context_usage(&fixture.conversation_id)
                .unwrap()
                .percent_used,
            Some(10)
        );
        set_mode("SingleWorker", Some(&worker));
        let usage = app.context_usage(&fixture.conversation_id).unwrap();
        assert_eq!(
            usage.scope,
            ContextScope::SharedWorker {
                specification_id: fixture.specification_id.clone()
            }
        );
        assert_eq!(usage.context_id.as_deref(), Some(worker.as_str()));
        assert_eq!(usage.percent_used, Some(80));
        // The worker context was cleared by a mode transition: nothing is claimed.
        set_mode("SingleWorker", None);
        assert_eq!(
            app.context_usage(&fixture.conversation_id).unwrap().state,
            ContextState::NoContext
        );
        set_mode("ParallelSessions", None);
        assert_eq!(
            app.context_usage(&fixture.conversation_id)
                .unwrap()
                .percent_used,
            Some(10)
        );
    }

    /// U1: the observation survives the run's later snapshot saves (stale preview, terminal) and
    /// a restart; an older snapshot without one reads as not reported.
    #[test]
    fn observations_survive_stale_and_terminal_saves_and_restart() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut stale = app.agent_run(&fixture.run_id).unwrap();
        bind_context(&fixture, &stale.context_id);
        stale.status = AgentRunStatus::Running;
        persistence::save(&app.writer().unwrap().store.connection, &stale).unwrap();
        record(&app, &stale, report(1_000, Some(4_000)));
        let expected = app.context_usage(&fixture.conversation_id).unwrap();
        stale.provisional_text = "Latest preview".into();
        persistence::save(&app.writer().unwrap().store.connection, &stale).unwrap();
        stale.status = AgentRunStatus::Completed;
        persistence::save(&app.writer().unwrap().store.connection, &stale).unwrap();
        assert_eq!(
            app.context_usage(&fixture.conversation_id).unwrap(),
            expected
        );
        assert_eq!(expected.percent_used, Some(25));
        drop(app);
        assert_eq!(
            fixture
                .app()
                .context_usage(&fixture.conversation_id)
                .unwrap(),
            expected
        );
    }

    /// A ledger row this build cannot read loses only the new cost: the meter is still written and
    /// the turn that reported it goes on.
    #[test]
    fn an_unreadable_cost_row_still_records_the_meter() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = app.agent_run(&fixture.run_id).unwrap();
        bind_context(&fixture, &run.context_id);
        fixture
            .database()
            .execute(
                "INSERT INTO reported_costs(run_id,currency,provider,context_id,conversation_id,sequence,baseline,amount,recorded_at)
                 VALUES('earlier','USD','claude_code',?1,?2,1,'0','not a figure','2026-01-01T00:00:00Z')",
                params![run.context_id, fixture.conversation_id],
            )
            .unwrap();
        let mut costed = report(155_000, Some(250_000));
        costed.session_cost = Some(SessionCost {
            amount: "0.5".into(),
            currency: "USD".into(),
        });
        record(&app, &run, costed);
        let footprint: Option<i64> = fixture
            .database()
            .query_row(
                "SELECT json_extract(snapshot,'$.context_usage.footprint_tokens') FROM agent_runs WHERE id=?1",
                [&run.run_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(footprint, Some(155_000));
    }

    /// A reported session cost reaches the ledger with the observation, and the read carries the
    /// session's, the discussion's and the provider's totals; Codex reports no cost.
    #[test]
    fn reported_session_costs_reach_the_ledger_and_the_reading() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        bind_context(&fixture, &run.context_id);
        record(&app, &run, report(10, Some(100)));
        assert_eq!(
            app.context_usage(&fixture.conversation_id).unwrap().cost,
            None
        );
        run.requested_model = ModelRef {
            provider: ProviderKind::ClaudeCode,
            model_id: "claude-haiku-4-5".into(),
        };
        persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
        let costed = |amount: &str| {
            let mut report = report(10, Some(100));
            report.session_cost = Some(SessionCost {
                amount: amount.into(),
                currency: "USD".into(),
            });
            report
        };
        record(&app, &run, costed("0.075357"));
        record(&app, &run, costed("0.0824451"));
        let usage = app.context_usage(&fixture.conversation_id).unwrap();
        let total = vec![cost::CostTotal {
            currency: "USD".into(),
            amount: "0.0824451".into(),
        }];
        assert_eq!(
            usage.cost,
            Some(ContextCost {
                session: total.clone(),
                discussion: total.clone(),
                provider: total,
            })
        );
        let ContextState::Reported(observation) = usage.state else {
            panic!("the observation is reported");
        };
        assert_eq!(observation.session_cost.unwrap().amount, "0.0824451");
        // A new context of the discussion has no session cost yet; the discussion keeps its own.
        app.reset_agent_context(&fixture.conversation_id).unwrap();
        let mut next = run.clone();
        next.run_id = uuid::Uuid::new_v4().to_string();
        next.context_id = uuid::Uuid::new_v4().to_string();
        fixture
            .database()
            .execute(
                "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
                params![
                    next.run_id,
                    next.conversation_id,
                    serde_json::to_string(&next).unwrap()
                ],
            )
            .unwrap();
        bind_context(&fixture, &next.context_id);
        let cost = app
            .context_usage(&fixture.conversation_id)
            .unwrap()
            .cost
            .unwrap();
        assert!(cost.session.is_empty());
        assert_eq!(cost.discussion[0].amount, "0.0824451");
        assert_eq!(
            app.provider_cost(ProviderKind::ClaudeCode).unwrap().totals,
            cost.provider
        );
    }

    #[test]
    fn coalesced_reports_write_once_per_flush() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = app.agent_run(&fixture.run_id).unwrap();
        bind_context(&fixture, &run.context_id);
        let mut capture = TurnContextUsage::new();
        let before = app.latest_change_sequence();
        let started = std::time::Instant::now();
        for footprint in 100..200 {
            capture.record(&run, report(footprint, Some(1_000)));
            capture.flush_due(&app.core, &run.run_id);
        }
        // At most one write per persistence interval, plus the first and the final flush.
        let allowed = 2 + started.elapsed().as_millis()
            / super::super::work_steps::PERSIST_INTERVAL.as_millis();
        capture.flush(&app.core, &run.run_id);
        capture.flush(&app.core, &run.run_id);
        let writes = app
            .core
            .changes()
            .notices_after(before)
            .iter()
            .filter(|notice| matches!(notice.kind, crate::ChangeKind::RunChanged { .. }))
            .count();
        assert!(writes >= 1);
        assert!(
            writes as u128 <= allowed,
            "100 reports produced {writes} writes"
        );
        let usage = app.context_usage(&fixture.conversation_id).unwrap();
        let ContextState::Reported(observation) = usage.state else {
            panic!("the latest report is kept");
        };
        assert_eq!(observation.footprint_tokens, 199);
    }
}
