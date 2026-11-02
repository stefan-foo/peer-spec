//! Context usage and limit events in Claude Code's stream (SPEC-012 D6, SPEC-010 REQ-068.4).
//!
//! Only what Claude Code reports in the user's own runs is read: an `assistant` message's `usage`,
//! the `result` line's `modelUsage[<model>].contextWindow` and `total_cost_usd`, and
//! `rate_limit_event`s. No credential,
//! account endpoint, side process or transcript estimate is involved.
//!
//! Field names, casing and units are not verified for 2.1.293 (U4): each field is read in
//! snake_case or camelCase, a reset time in seconds or milliseconds, and anything else is
//! unavailable, never zero. The footprint is the reported prompt size of the last request
//! (`input_tokens + cache_read_input_tokens + cache_creation_input_tokens`), flagged approximate
//! (U5). `utilization` is kept exactly as reported because its scale is unverified (U8).
use crate::agent::limits::{
    LimitBucket, LimitStatus, LimitWindow, LimitWindowSlot, identifier, utc, utc_from_unix_seconds,
};
use crate::agent::usage::{SessionCost, TokenCounts, UsageReport};
use serde_json::Value;
use std::time::SystemTime;

/// Reset times above this are milliseconds: 10^11 seconds is in the year 5138, 10^11
/// milliseconds in 1973.
const MILLISECONDS_ABOVE: i64 = 100_000_000_000;
/// The currency of `total_cost_usd`.
pub(super) const CURRENCY: &str = "USD";

/// The usage of one main-conversation request, decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RequestUsage {
    footprint: u64,
    counts: TokenCounts,
}

/// The value of the first of `names` that `object` has (not null); `Err` when it is not a
/// non-negative integer.
fn count(object: &Value, names: &[&str]) -> Result<Option<u64>, ()> {
    match names
        .iter()
        .map(|name| &object[*name])
        .find(|value| !value.is_null())
    {
        None => Ok(None),
        Some(value) => value.as_u64().map(Some).ok_or(()),
    }
}

/// Decodes an `assistant` message's `usage`; `None` when an input counter is missing or invalid.
pub(super) fn request_usage(usage: &Value) -> Option<RequestUsage> {
    if !usage.is_object() {
        return None;
    }
    let input = count(usage, &["input_tokens", "inputTokens"]).ok()??;
    let cache_read = count(usage, &["cache_read_input_tokens", "cacheReadInputTokens"]).ok()??;
    let cache_write = count(
        usage,
        &["cache_creation_input_tokens", "cacheCreationInputTokens"],
    )
    .ok()??;
    let output = count(usage, &["output_tokens", "outputTokens"]).ok()?;
    let footprint = input.checked_add(cache_read)?.checked_add(cache_write)?;
    Some(RequestUsage {
        footprint,
        counts: TokenCounts {
            input: Some(footprint),
            cached_input: Some(cache_read),
            cache_write_input: Some(cache_write),
            output,
            reasoning_output: None,
            total: None,
        },
    })
}

/// The context window `modelUsage` reports for `model`: its exact key, else the single key whose
/// name before `[` is the model (`claude-opus-5-5[1m]`). `None` when absent, ambiguous or not a
/// positive integer.
pub(super) fn context_window(model_usage: &Value, model: &str) -> Option<u64> {
    let models = model_usage.as_object()?;
    let entry = match models.get(model) {
        Some(entry) => entry,
        None => {
            let mut matching = models
                .iter()
                .filter(|(key, _)| key.split('[').next() == Some(model));
            let (_, entry) = matching.next()?;
            if matching.next().is_some() {
                return None;
            }
            entry
        }
    };
    count(entry, &["contextWindow", "context_window"])
        .ok()
        .flatten()
        .filter(|window| *window > 0)
}

/// The session's cost the `result` line reports in `total_cost_usd` (or `totalCostUsd`), in US
/// dollars. A probe of Claude Code 2.1.296 showed it cumulative for the whole session: it grows
/// across the turns of one process and continues across `--resume`, like OpenCode's session cost.
/// `None` when absent or not a non-negative finite number, never zero.
pub(super) fn session_cost(result: &Value) -> Option<SessionCost> {
    let amount = ["total_cost_usd", "totalCostUsd"]
        .iter()
        .map(|name| &result[*name])
        .find(|value| !value.is_null())?
        .as_number()?;
    amount
        .as_f64()
        .is_some_and(|value| value.is_finite() && value >= 0.0)
        .then(|| SessionCost {
            amount: amount.to_string(),
            currency: CURRENCY.into(),
        })
}

/// The approximate report of the last request against the reported window (U5), with the
/// session's reported cost.
pub(super) fn report(
    request: RequestUsage,
    window: Option<u64>,
    cost: Option<SessionCost>,
) -> UsageReport {
    let mut report = UsageReport::new(request.footprint, window, true, request.counts, None);
    report.session_cost = cost;
    report
}

/// A reset time as reported: integer or decimal seconds or milliseconds, or digits in a string.
fn reset_time(value: &Value) -> Option<String> {
    let number = match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().filter(|f| f.is_finite()).map(|f| f as i64))?,
        Value::String(text) => text.parse::<i64>().ok()?,
        _ => return None,
    };
    let seconds = if number > MILLISECONDS_ABOVE {
        number / 1000
    } else {
        number
    };
    utc_from_unix_seconds(seconds)
}

/// Decodes a `rate_limit_event` into the bucket it reports; `None` for a shape with none of the
/// known fields.
pub(super) fn rate_limit(event: &Value) -> Option<LimitBucket> {
    let info = ["rate_limit_info", "rateLimitInfo"]
        .iter()
        .map(|name| &event[*name])
        .find(|value| value.is_object())
        .unwrap_or(event);
    let field = |names: &[&str]| {
        names
            .iter()
            .map(|name| &info[*name])
            .find(|value| !value.is_null())
            .cloned()
            .unwrap_or(Value::Null)
    };
    let id = identifier(&field(&["rateLimitType", "rate_limit_type"]));
    let status = match field(&["status"]).as_str() {
        Some("allowed") => Some(LimitStatus::Allowed),
        Some("allowed_warning") => Some(LimitStatus::Warning),
        Some("rejected") => Some(LimitStatus::Reached { reason: None }),
        _ => None,
    };
    let resets_at = reset_time(&field(&["resetsAt", "resets_at"]));
    let utilization = field(&["utilization"])
        .as_f64()
        .filter(|value| value.is_finite() && *value >= 0.0);
    if id.is_none() && status.is_none() && resets_at.is_none() && utilization.is_none() {
        return None;
    }
    let windows = if resets_at.is_some() || utilization.is_some() {
        vec![LimitWindow {
            slot: LimitWindowSlot::Reported,
            used_percent: None,
            duration_minutes: None,
            resets_at,
            reported_utilization: utilization,
        }]
    } else {
        Vec::new()
    };
    Some(LimitBucket {
        id,
        label: None,
        plan_type: None,
        status,
        observed_at: utc(SystemTime::now()),
        windows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn request_usage_sums_the_reported_input_counters_in_either_casing() {
        let snake = request_usage(
            &json!({"input_tokens": 1200, "cache_read_input_tokens": 30000,
            "cache_creation_input_tokens": 800, "output_tokens": 300}),
        )
        .unwrap();
        let camel = request_usage(&json!({"inputTokens": 1200, "cacheReadInputTokens": 30000,
            "cacheCreationInputTokens": 800, "outputTokens": 300}))
        .unwrap();
        assert_eq!(snake, camel);
        let report = report(snake, Some(200_000), None);
        assert_eq!(report.footprint_tokens, 32_000);
        assert!(report.approximate);
        assert_eq!(report.last.input, Some(32_000));
        assert_eq!(report.last.cached_input, Some(30_000));
        assert_eq!(report.last.total, None, "Claude Code reports no total");
        assert_eq!(report.cumulative, None);
        let no_output = request_usage(&json!({"input_tokens": 1, "cache_read_input_tokens": 0,
            "cache_creation_input_tokens": 0}))
        .unwrap();
        assert_eq!(no_output.counts.output, None);
        for unknown in [
            json!({"input_tokens": 1}),
            json!({"input_tokens": -1, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0}),
            json!({"input_tokens": "1", "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0}),
            json!(null),
            json!([1, 2]),
        ] {
            assert_eq!(request_usage(&unknown), None, "{unknown}");
        }
    }

    #[test]
    fn the_session_cost_is_read_exactly_in_dollars_and_otherwise_unavailable() {
        let cost = session_cost(&json!({"type": "result", "total_cost_usd": 0.08762579999999999}))
            .unwrap();
        assert_eq!(cost.amount, "0.08762579999999999");
        assert_eq!(cost.currency, "USD");
        assert_eq!(
            session_cost(&json!({"totalCostUsd": 0})).unwrap().amount,
            "0"
        );
        for unknown in [
            json!({"type": "result"}),
            json!({"total_cost_usd": -0.5}),
            json!({"total_cost_usd": "0.5"}),
            json!({"total_cost_usd": null}),
        ] {
            assert_eq!(session_cost(&unknown), None, "{unknown}");
        }
    }

    #[test]
    fn the_window_comes_from_the_effective_model_only() {
        let usage = json!({"claude-haiku-5-5": {"contextWindow": 200000},
            "claude-opus-5-5[1m]": {"context_window": 1000000},
            "claude-sonnet-5-5": {"contextWindow": 0}});
        assert_eq!(context_window(&usage, "claude-haiku-5-5"), Some(200_000));
        assert_eq!(context_window(&usage, "claude-opus-5-5"), Some(1_000_000));
        assert_eq!(context_window(&usage, "claude-sonnet-5-5"), None);
        assert_eq!(context_window(&usage, "claude-other"), None);
        let ambiguous = json!({"m[a]": {"contextWindow": 1}, "m[b]": {"contextWindow": 2}});
        assert_eq!(context_window(&ambiguous, "m"), None);
        assert_eq!(context_window(&json!(null), "m"), None);
    }

    #[test]
    fn rate_limit_events_are_read_tolerantly_and_unknown_shapes_are_unavailable() {
        let nested = rate_limit(&json!({"type": "rate_limit_event", "rate_limit_info": {
            "status": "allowed_warning", "resetsAt": 1_760_000_000, "rateLimitType": "five_hour",
            "utilization": 0.82, "overageStatus": "allowed"}}))
        .unwrap();
        assert_eq!(nested.id.as_deref(), Some("five_hour"));
        assert_eq!(nested.status, Some(LimitStatus::Warning));
        let window = &nested.windows[0];
        assert_eq!(window.slot, LimitWindowSlot::Reported);
        assert_eq!(window.resets_at.as_deref(), Some("2025-10-09T08:53:20Z"));
        assert_eq!(window.reported_utilization, Some(0.82));
        assert_eq!(
            window.used_percent, None,
            "the utilization scale is unverified"
        );
        let snake_milliseconds = rate_limit(&json!({"type": "rate_limit_event", "rateLimitInfo": {
            "status": "rejected", "resets_at": 1_760_000_000_000_i64, "rate_limit_type": "seven_day"}}))
        .unwrap();
        assert_eq!(
            snake_milliseconds.windows[0].resets_at, window.resets_at,
            "milliseconds and seconds name the same time"
        );
        assert_eq!(
            snake_milliseconds.status,
            Some(LimitStatus::Reached { reason: None })
        );
        let flat = rate_limit(&json!({"type": "rate_limit_event", "status": "allowed",
            "resetsAt": "1760000000"}))
        .unwrap();
        assert_eq!(flat.id, None);
        assert_eq!(flat.windows[0].resets_at, window.resets_at);
        let status_only =
            rate_limit(&json!({"rate_limit_info": {"status": "allowed", "rateLimitType": "x"}}))
                .unwrap();
        assert!(status_only.windows.is_empty());
        for unknown in [
            json!({"type": "rate_limit_event", "session_id": "s1"}),
            json!({"type": "rate_limit_event", "rate_limit_info": {"status": "paused", "utilization": -1}}),
        ] {
            assert_eq!(rate_limit(&unknown), None, "{unknown}");
        }
    }
}
