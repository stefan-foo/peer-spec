//! The reported cost ledger: the money providers report their sessions cost, kept so totals per
//! session, per discussion and per provider survive the runs and discussions that reported them.
//!
//! Both providers that report cost report a cumulative figure for the whole provider session
//! (OpenCode's ACP `usage_update.cost`; Claude Code's `result.total_cost_usd`, which a probe of
//! 2.1.296 showed growing across the turns of one process and across `--resume`). One agent
//! context is one provider session. Each run that reported keeps one row per currency
//! (`reported_costs`): the session's cumulative figure before the run (`baseline`) and the latest
//! one the run reported (`amount`); the run's share is `amount - baseline`. So repeated reports
//! within a run replace each other, and a later run adds only what the session grew by: a
//! cumulative figure is never counted twice. A figure lower than the session's previous one means
//! the provider started counting again (a resumed session whose cost it did not restore); that
//! run's baseline is zero, so the earlier runs keep their share.
//!
//! Amounts are exact decimal strings and are summed exactly ([`Decimal`]); a total is per
//! currency and currencies are never mixed. The table has no foreign keys and no maintenance
//! sweep prunes it: deleting a discussion or a run keeps what it cost in every total. The rows
//! are local; they are not shared with collaborators.
//!
//! Dependency direction: written by `usage` when a run's context observation is flushed; read by
//! `usage` (the discussion's reading) and the provider settings read.
use super::{ProviderKind, UsageSupport};
use crate::{Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::cmp::Ordering;
use std::collections::BTreeMap;

const SCHEMA: &str = "
CREATE TABLE reported_costs (
    run_id TEXT NOT NULL,
    currency TEXT NOT NULL,
    provider TEXT NOT NULL,
    context_id TEXT NOT NULL,
    conversation_id TEXT NOT NULL,
    sequence INTEGER NOT NULL UNIQUE,
    baseline TEXT NOT NULL,
    amount TEXT NOT NULL,
    recorded_at TEXT NOT NULL,
    PRIMARY KEY(run_id, currency)
);
CREATE INDEX reported_costs_context ON reported_costs(context_id, currency, sequence);
CREATE INDEX reported_costs_conversation ON reported_costs(conversation_id);
CREATE INDEX reported_costs_provider ON reported_costs(provider);";

/// Schema 37 → 38 (reported cost ledger): [`SCHEMA`], then the session costs the runs' stored
/// context observations already hold, in run order, inside the caller's upgrade transaction. A
/// stored cost that is not a non-negative decimal is not counted. A schema 37 build refuses the
/// upgraded store.
pub(crate) fn upgrade_to_38(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(SCHEMA)?;
    let mut statement = connection.prepare(
        "SELECT id,conversation_id,json_extract(snapshot,'$.context_id'),
                json_extract(snapshot,'$.context_usage.model.provider'),
                json_extract(snapshot,'$.context_usage.session_cost.amount'),
                json_extract(snapshot,'$.context_usage.session_cost.currency'),
                json_extract(snapshot,'$.context_usage.observed_at')
         FROM agent_runs WHERE json_type(snapshot,'$.context_usage.session_cost')='object'
         ORDER BY ordinal",
    )?;
    let stored = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (run, conversation, context, provider, amount, currency, observed) in stored {
        let (Some(context), Some(provider), Some(amount), Some(currency), Some(observed)) =
            (context, provider, amount, currency, observed)
        else {
            continue;
        };
        let Ok(provider) = serde_json::from_value(serde_json::Value::String(provider)) else {
            continue;
        };
        let Some(amount) = Decimal::parse(&amount) else {
            continue;
        };
        let entry = Entry {
            run_id: &run,
            conversation_id: &conversation,
            context_id: &context,
            provider,
            currency: &currency,
        };
        record_entry(connection, &entry, amount, &observed)?;
    }
    Ok(())
}

/// A non-negative decimal number, exact: `mantissa / 10^scale`, normalized (no trailing zero
/// digit in the fraction). Costs are summed and subtracted with it, never as binary floats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Decimal {
    mantissa: u128,
    scale: u32,
}

/// The most fraction digits a cost keeps; a figure that needs more is not a readable cost.
const MAX_SCALE: u32 = 30;

impl Decimal {
    pub(super) const ZERO: Self = Self {
        mantissa: 0,
        scale: 0,
    };

    /// Parses a provider's decimal figure: digits with an optional fraction and an optional
    /// exponent (`0.01234`, `12`, `1.5e-7`, as JSON numbers print). `None` for a sign, anything
    /// else, or a value outside what is kept exactly.
    pub(super) fn parse(text: &str) -> Option<Self> {
        let (number, exponent) = match text.find(['e', 'E']) {
            Some(at) => (&text[..at], text[at + 1..].parse::<i32>().ok()?),
            None => (text, 0),
        };
        let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
        if whole.is_empty()
            || !whole.bytes().all(|b| b.is_ascii_digit())
            || !fraction.bytes().all(|b| b.is_ascii_digit())
            || (number.contains('.') && fraction.is_empty())
        {
            return None;
        }
        let mut mantissa: u128 = 0;
        for digit in whole.bytes().chain(fraction.bytes()) {
            mantissa = mantissa
                .checked_mul(10)?
                .checked_add(u128::from(digit - b'0'))?;
        }
        let scale = i64::try_from(fraction.len()).ok()? - i64::from(exponent);
        let (mantissa, scale) = if scale < 0 {
            let shift = u32::try_from(-scale).ok()?;
            (mantissa.checked_mul(10u128.checked_pow(shift)?)?, 0)
        } else {
            (mantissa, u32::try_from(scale).ok()?)
        };
        Self { mantissa, scale }.normalized()
    }

    /// Strips trailing fraction zeros; `None` when more than [`MAX_SCALE`] digits remain.
    fn normalized(mut self) -> Option<Self> {
        while self.scale > 0 && self.mantissa % 10 == 0 {
            self.mantissa /= 10;
            self.scale -= 1;
        }
        if self.mantissa == 0 {
            self.scale = 0;
        }
        (self.scale <= MAX_SCALE).then_some(self)
    }

    /// Both mantissas at the larger scale.
    fn aligned(self, other: Self) -> Option<(u128, u128, u32)> {
        let scale = self.scale.max(other.scale);
        let lift = |value: Self| {
            value
                .mantissa
                .checked_mul(10u128.checked_pow(scale - value.scale)?)
        };
        Some((lift(self)?, lift(other)?, scale))
    }

    pub(super) fn checked_add(self, other: Self) -> Option<Self> {
        let (a, b, scale) = self.aligned(other)?;
        Self {
            mantissa: a.checked_add(b)?,
            scale,
        }
        .normalized()
    }

    /// `self - other`; `None` when it would be negative.
    pub(super) fn checked_sub(self, other: Self) -> Option<Self> {
        let (a, b, scale) = self.aligned(other)?;
        Self {
            mantissa: a.checked_sub(b)?,
            scale,
        }
        .normalized()
    }

    fn compare(self, other: Self) -> Option<Ordering> {
        let (a, b, _) = self.aligned(other)?;
        Some(a.cmp(&b))
    }
}

impl std::fmt::Display for Decimal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let digits = self.mantissa.to_string();
        let scale = self.scale as usize;
        if scale == 0 {
            return formatter.write_str(&digits);
        }
        let padded = format!("{digits:0>width$}", width = scale + 1);
        let (whole, fraction) = padded.split_at(padded.len() - scale);
        write!(formatter, "{whole}.{fraction}")
    }
}

/// A summed cost in one currency: an exact decimal string (`"1.2734"`) and the ISO 4217 code the
/// provider reported (`"USD"`). Never a balance, a bill or an estimate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CostTotal {
    pub currency: String,
    pub amount: String,
}

/// What a discussion's agent context cost, as its provider reported it. Each list holds one total
/// per currency, by currency code; an empty list is nothing reported yet, never zero.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ContextCost {
    /// The context the discussion continues now (its provider session).
    pub session: Vec<CostTotal>,
    /// Every session the discussion's runs reported, including earlier and deleted contexts; in
    /// One session, the share its own runs added to the shared session.
    pub discussion: Vec<CostTotal>,
    /// Every session of the provider ever reported, including deleted discussions.
    pub provider: Vec<CostTotal>,
}

/// One provider's reported cost across all its sessions (provider settings).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProviderCost {
    pub provider: ProviderKind,
    /// How the provider reports cost (`UsageCapabilities::cost`); `NotReported` has no totals.
    pub support: UsageSupport,
    /// One total per currency, by currency code; empty until a session reports.
    pub totals: Vec<CostTotal>,
}

/// Whose run a recorded figure belongs to.
pub(super) struct Entry<'a> {
    pub run_id: &'a str,
    pub conversation_id: &'a str,
    pub context_id: &'a str,
    pub provider: ProviderKind,
    pub currency: &'a str,
}

/// Records `amount`, the cumulative cost of the entry's provider session as its run last
/// reported it, inside the caller's transaction. A figure that is not a readable non-negative
/// decimal is not recorded (the provider adapters already refuse other shapes). Returns whether
/// it was recorded.
pub(super) fn record(
    connection: &Connection,
    entry: &Entry<'_>,
    amount: &str,
    observed_at: &str,
) -> Result<bool, WorkbenchError> {
    let Some(amount) = Decimal::parse(amount) else {
        return Ok(false);
    };
    record_entry(connection, entry, amount, observed_at)?;
    Ok(true)
}

/// Records, inside the caller's transaction, the latest figure of the provider session
/// `parent_thread_id` as the baseline of the entry's run, the first of a context that forks that
/// session: Claude Code restores the parent's spend in a fork's `total_cost_usd` (2.1.277 and
/// later), which would otherwise count again. A fork that starts from zero is caught by
/// [`record`]'s lower-figure rule. For a copy cut after the answer of `after_run` the baseline is
/// that run's figure. Nothing is recorded when the parent reported nothing.
pub(super) fn seed_fork(
    connection: &Connection,
    entry: &Entry<'_>,
    parent_thread_id: &str,
    after_run: Option<&str>,
    observed_at: &str,
) -> Result<(), WorkbenchError> {
    let parent: Option<String> = connection
        .query_row(
            "SELECT r.amount FROM reported_costs r JOIN agent_continuity c ON c.context_id=r.context_id
             WHERE c.provider_thread_id=?1 AND r.currency=?2 AND (?3 IS NULL OR r.run_id=?3)
             ORDER BY r.sequence DESC LIMIT 1",
            params![parent_thread_id, entry.currency, after_run],
            |row| row.get(0),
        )
        .optional()?;
    let Some(parent) = parent else {
        return Ok(());
    };
    let parent = stored(&parent)?;
    upsert(connection, entry, parent, parent, observed_at)
}

fn record_entry(
    connection: &Connection,
    entry: &Entry<'_>,
    amount: Decimal,
    observed_at: &str,
) -> Result<(), WorkbenchError> {
    let own: Option<String> = connection
        .query_row(
            "SELECT baseline FROM reported_costs WHERE run_id=?1 AND currency=?2",
            params![entry.run_id, entry.currency],
            |row| row.get(0),
        )
        .optional()?;
    let baseline = match own {
        Some(baseline) => stored(&baseline)?,
        None => connection
            .query_row(
                "SELECT amount FROM reported_costs WHERE context_id=?1 AND currency=?2
                 ORDER BY sequence DESC LIMIT 1",
                params![entry.context_id, entry.currency],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .map_or(Ok(Decimal::ZERO), |amount| stored(&amount))?,
    };
    // A lower figure than the session's previous one: the provider counts from zero again.
    let baseline = match amount.compare(baseline) {
        Some(Ordering::Less) | None => Decimal::ZERO,
        Some(_) => baseline,
    };
    upsert(connection, entry, baseline, amount, observed_at)
}

/// Writes the run's row of the entry's currency: its session `baseline` and latest `amount`.
fn upsert(
    connection: &Connection,
    entry: &Entry<'_>,
    baseline: Decimal,
    amount: Decimal,
    observed_at: &str,
) -> Result<(), WorkbenchError> {
    connection.execute(
        "INSERT INTO reported_costs(run_id,currency,provider,context_id,conversation_id,sequence,baseline,amount,recorded_at)
         VALUES(?1,?2,?3,?4,?5,(SELECT COALESCE(MAX(sequence),0)+1 FROM reported_costs),?6,?7,?8)
         ON CONFLICT(run_id,currency) DO UPDATE SET baseline=excluded.baseline,amount=excluded.amount,recorded_at=excluded.recorded_at",
        params![
            entry.run_id,
            entry.currency,
            provider_key(entry.provider)?,
            entry.context_id,
            entry.conversation_id,
            baseline.to_string(),
            amount.to_string(),
            observed_at,
        ],
    )?;
    Ok(())
}

/// The provider's stored name, as its serde form writes it.
fn provider_key(provider: ProviderKind) -> Result<String, WorkbenchError> {
    match serde_json::to_value(provider)? {
        serde_json::Value::String(name) => Ok(name),
        _ => Err(super::unavailable("The provider has no stored name.")),
    }
}

/// A decimal this ledger wrote; anything else is a damaged row, reported, never read as zero.
fn stored(text: &str) -> Result<Decimal, WorkbenchError> {
    Decimal::parse(text)
        .ok_or_else(|| WorkbenchError::RecoveryRequired("A recorded cost cannot be read.".into()))
}

/// Which rows a total sums.
enum Scope<'a> {
    Context(&'a str),
    Conversation(&'a str),
    Provider(ProviderKind),
}

/// The summed shares of the rows in `scope`, one total per currency, by currency code.
fn totals(connection: &Connection, scope: Scope<'_>) -> Result<Vec<CostTotal>, WorkbenchError> {
    let (filter, key) = match scope {
        Scope::Context(id) => ("context_id=?1", id.to_owned()),
        Scope::Conversation(id) => ("conversation_id=?1", id.to_owned()),
        Scope::Provider(provider) => ("provider=?1", provider_key(provider)?),
    };
    let mut statement = connection.prepare(&format!(
        "SELECT currency,baseline,amount FROM reported_costs WHERE {filter}"
    ))?;
    let rows = statement
        .query_map([key], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let overflow = || WorkbenchError::RecoveryRequired("A cost total is too large.".into());
    let mut sums = BTreeMap::<String, Decimal>::new();
    for (currency, baseline, amount) in rows {
        let share = stored(&amount)?
            .checked_sub(stored(&baseline)?)
            .ok_or_else(|| {
                WorkbenchError::RecoveryRequired("A recorded cost cannot be read.".into())
            })?;
        let sum = sums.entry(currency).or_insert(Decimal::ZERO);
        *sum = sum.checked_add(share).ok_or_else(overflow)?;
    }
    Ok(sums
        .into_iter()
        .map(|(currency, amount)| CostTotal {
            currency,
            amount: amount.to_string(),
        })
        .collect())
}

/// The cost of `context_id`'s session, `conversation_id`'s runs and `provider`'s sessions.
pub(super) fn context_cost(
    connection: &Connection,
    context_id: &str,
    conversation_id: &str,
    provider: ProviderKind,
) -> Result<ContextCost, WorkbenchError> {
    Ok(ContextCost {
        session: totals(connection, Scope::Context(context_id))?,
        discussion: totals(connection, Scope::Conversation(conversation_id))?,
        provider: totals(connection, Scope::Provider(provider))?,
    })
}

impl Workbench {
    /// What `provider` reported its sessions cost, all of them ever, per currency (provider
    /// settings). Reads the ledger only: starts nothing and writes nothing. A provider that does
    /// not report cost has no totals.
    pub fn provider_cost(&self, provider: ProviderKind) -> Result<ProviderCost, WorkbenchError> {
        let support = provider.usage().cost;
        let totals = if support == UsageSupport::NotReported {
            Vec::new()
        } else {
            let reads = self.core.reads()?;
            totals(&reads, Scope::Provider(provider))?
        };
        Ok(ProviderCost {
            provider,
            support,
            totals,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::AgentRun;
    use crate::review::test_support::ProposalFixture;

    fn decimal(text: &str) -> Decimal {
        Decimal::parse(text).unwrap()
    }

    #[test]
    fn decimals_parse_exactly_and_refuse_other_shapes() {
        for (text, shown) in [
            ("0", "0"),
            ("0.000", "0"),
            ("12", "12"),
            ("0.01234", "0.01234"),
            ("1.50", "1.5"),
            ("1e-7", "0.0000001"),
            ("1.5E+3", "1500"),
            ("0.08762579999999999", "0.08762579999999999"),
        ] {
            assert_eq!(decimal(text).to_string(), shown, "{text}");
        }
        for invalid in [
            "", "-1", "+1", "1.", ".5", "1,5", "abc", "1e", "NaN", "1e-40",
        ] {
            assert_eq!(Decimal::parse(invalid), None, "{invalid}");
        }
        // 0.1 + 0.2 is exact, unlike binary floats.
        assert_eq!(
            decimal("0.1").checked_add(decimal("0.2")).unwrap(),
            decimal("0.3")
        );
        assert_eq!(
            decimal("0.0824451")
                .checked_sub(decimal("0.075357"))
                .unwrap()
                .to_string(),
            "0.0070881"
        );
        assert_eq!(decimal("1").checked_sub(decimal("1.01")), None);
    }

    struct Ledger {
        fixture: ProposalFixture,
        base: AgentRun,
    }

    impl Ledger {
        fn new() -> Self {
            let fixture = ProposalFixture::new();
            let base = fixture.app().agent_run(&fixture.run_id).unwrap();
            Self { fixture, base }
        }

        /// A run of `context` in `conversation` (the fixture's discussion when `None`).
        fn run(&self, context: &str, conversation: Option<&str>) -> AgentRun {
            let mut run = self.base.clone();
            run.run_id = uuid::Uuid::new_v4().to_string();
            run.context_id = context.into();
            if let Some(conversation) = conversation {
                run.conversation_id = conversation.into();
            }
            run
        }

        fn report(&self, run: &AgentRun, provider: ProviderKind, amount: &str, currency: &str) {
            assert!(
                record(
                    &self.fixture.database(),
                    &entry(run, provider, currency),
                    amount,
                    "2026-10-23T10:00:00Z"
                )
                .unwrap()
            );
        }

        fn totals(&self, scope: Scope<'_>) -> Vec<(String, String)> {
            totals(&self.fixture.database(), scope)
                .unwrap()
                .into_iter()
                .map(|total| (total.currency, total.amount))
                .collect()
        }
    }

    fn entry<'a>(run: &'a AgentRun, provider: ProviderKind, currency: &'a str) -> Entry<'a> {
        Entry {
            run_id: &run.run_id,
            conversation_id: &run.conversation_id,
            context_id: &run.context_id,
            provider,
            currency,
        }
    }

    fn usd(amount: &str) -> Vec<(String, String)> {
        vec![("USD".into(), amount.into())]
    }

    /// Cumulative session figures: repeated reports within a run replace each other, a later run
    /// adds only the growth, and a restarted count keeps the earlier runs' shares.
    #[test]
    fn cumulative_session_figures_are_never_counted_twice() {
        let ledger = Ledger::new();
        let claude = ProviderKind::ClaudeCode;
        let first = ledger.run("session-a", None);
        ledger.report(&first, claude, "0.05", "USD");
        ledger.report(&first, claude, "0.075357", "USD");
        assert_eq!(ledger.totals(Scope::Context("session-a")), usd("0.075357"));
        let second = ledger.run("session-a", None);
        ledger.report(&second, claude, "0.0824451", "USD");
        // A resumed process reports the session's figure again, grown by its own turn.
        let resumed = ledger.run("session-a", None);
        ledger.report(&resumed, claude, "0.08762579999999999", "USD");
        assert_eq!(
            ledger.totals(Scope::Context("session-a")),
            usd("0.08762579999999999")
        );
        // A provider that counts from zero again: its new figure adds to what was spent.
        let restarted = ledger.run("session-a", None);
        ledger.report(&restarted, claude, "0.01", "USD");
        assert_eq!(
            ledger.totals(Scope::Context("session-a")),
            usd("0.09762579999999999")
        );
        // Another session of the same discussion adds its own figure.
        let other = ledger.run("session-b", None);
        ledger.report(&other, claude, "1.2", "USD");
        assert_eq!(
            ledger.totals(Scope::Conversation(&ledger.base.conversation_id)),
            usd("1.29762579999999999")
        );
        assert_eq!(
            ledger.totals(Scope::Provider(claude)),
            usd("1.29762579999999999")
        );
        assert_eq!(ledger.totals(Scope::Provider(ProviderKind::OpenCode)), []);
    }

    /// Totals are per currency and per provider; a shared session's growth is the share of the
    /// discussion whose run reported it.
    #[test]
    fn totals_never_mix_currencies_providers_or_discussions() {
        let ledger = Ledger::new();
        let opencode = ProviderKind::OpenCode;
        let mine = ledger.run("shared", None);
        ledger.report(&mine, opencode, "0.5", "USD");
        ledger.report(&mine, opencode, "2", "EUR");
        let theirs = ledger.run("shared", Some("another-discussion"));
        ledger.report(&theirs, opencode, "0.75", "USD");
        ledger.report(
            &ledger.run("claude", None),
            ProviderKind::ClaudeCode,
            "3",
            "USD",
        );
        assert_eq!(
            ledger.totals(Scope::Context("shared")),
            vec![("EUR".into(), "2".into()), ("USD".into(), "0.75".into())]
        );
        assert_eq!(
            ledger.totals(Scope::Conversation("another-discussion")),
            usd("0.25")
        );
        assert_eq!(
            ledger.totals(Scope::Conversation(&ledger.base.conversation_id)),
            vec![("EUR".into(), "2".into()), ("USD".into(), "3.5".into())]
        );
        assert_eq!(
            ledger.totals(Scope::Provider(opencode)),
            vec![("EUR".into(), "2".into()), ("USD".into(), "0.75".into())]
        );
    }

    /// Deleting the runs and the discussion that reported keeps every total; Codex reports no
    /// cost, so its provider total is empty rather than zero.
    #[test]
    fn totals_survive_deleting_runs_and_discussions() {
        let ledger = Ledger::new();
        let app = ledger.fixture.app();
        let run = app.agent_run(&ledger.fixture.run_id).unwrap();
        ledger.report(&run, ProviderKind::OpenCode, "0.01234", "USD");
        let database = ledger.fixture.database();
        database
            .execute_batch("PRAGMA foreign_keys=OFF; DELETE FROM agent_runs; DELETE FROM conversations; PRAGMA foreign_keys=ON;")
            .unwrap();
        let cost = app.provider_cost(ProviderKind::OpenCode).unwrap();
        assert_eq!(cost.support, UsageSupport::Partial);
        assert_eq!(
            cost.totals,
            vec![CostTotal {
                currency: "USD".into(),
                amount: "0.01234".into()
            }]
        );
        assert_eq!(
            ledger.totals(Scope::Conversation(&run.conversation_id)),
            usd("0.01234")
        );
        let codex = app.provider_cost(ProviderKind::Codex).unwrap();
        assert_eq!(codex.support, UsageSupport::NotReported);
        assert!(codex.totals.is_empty());
    }

    #[test]
    fn unreadable_figures_are_not_recorded_and_damaged_rows_are_errors() {
        let ledger = Ledger::new();
        let run = ledger.run("session", None);
        let database = ledger.fixture.database();
        let opencode = entry(&run, ProviderKind::OpenCode, "USD");
        assert!(!record(&database, &opencode, "-1", "now").unwrap());
        assert_eq!(ledger.totals(Scope::Context("session")), []);
        ledger.report(&run, ProviderKind::OpenCode, "1", "USD");
        database
            .execute("UPDATE reported_costs SET amount='lots'", [])
            .unwrap();
        assert!(totals(&database, Scope::Context("session")).is_err());
    }
}
