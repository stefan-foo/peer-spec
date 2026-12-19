//! Codex account limits (SPEC-012 D5, U3): the model-free read behind Refresh limits and the
//! decoding of its `account/rateLimits/*` shapes (verified against codex-cli 0.160.0's generated
//! schema; see the specification's protocol evidence).
//!
//! The read spawns the app-server once, calls `account/read` as an authentication gate and then
//! `account/rateLimits/read`, and terminates the process; it never calls `thread/*` or `turn/*`.
//! The account's e-mail is never deserialized; only the authentication type and an opaque account
//! identifier (`workspaceRouting.chatgptAccountId` or the limits' `accountId`) are kept, and the
//! identifier stays inside the core. `account/usage/read` estimates are not used.
//!
//! Dependency direction: uses the transport and the neutral limit types of `agent::limits`; used
//! by `Workbench::refresh_provider_limits` and the turn session (sparse updates).
use super::policy::spawn_overrides;
use super::transport::Transport;
use crate::agent::limits::{
    BUCKET_LIMIT, LimitBucket, LimitStatus, LimitWindow, LimitWindowSlot, LimitsFailure,
    LimitsFailureKind, LimitsRead, LimitsReadOutcome, NonSubscriptionAuth, identifier, label, utc,
    utc_from_unix_seconds,
};
use crate::agent::{SessionSwitches, stop::StopCheckpoint};
use serde_json::{Value, json};
use std::path::Path;
use std::time::SystemTime;

/// Reads the account limits with the executable at `executable`, in `directory`. Every provider
/// failure is an outcome; a stop makes the provider failure the caller discards.
pub(in crate::agent) fn read(
    executable: &Path,
    directory: &Path,
    switches: &SessionSwitches,
    stop: &StopCheckpoint,
) -> LimitsReadOutcome {
    let provider_failed = |error: crate::WorkbenchError| LimitsReadOutcome {
        account: None,
        result: Err(LimitsFailure::new(
            LimitsFailureKind::ProviderFailed,
            &error.to_string(),
        )),
    };
    let mut transport = match Transport::spawn(
        executable,
        directory,
        directory,
        &spawn_overrides(switches),
        stop,
        switches.debug_diagnostics,
    ) {
        Ok(transport) => transport,
        Err(error) => return provider_failed(error),
    };
    let outcome = (|| {
        let account = transport.request("account/read", json!({"refreshToken": false}))?;
        let (identity, gate) = match account_gate(&account) {
            Ok(gate) => gate,
            Err(failure) => {
                return Ok(LimitsReadOutcome {
                    account: None,
                    result: Err(failure),
                });
            }
        };
        if let Some(read) = gate {
            return Ok(LimitsReadOutcome {
                account: identity,
                result: Ok(read),
            });
        }
        let limits = transport.request("account/rateLimits/read", Value::Null)?;
        let observed_at = utc(SystemTime::now());
        Ok(match snapshot(&limits, &observed_at) {
            Ok((account_id, read)) => LimitsReadOutcome {
                account: identity.or(account_id),
                result: Ok(read),
            },
            Err(failure) => LimitsReadOutcome {
                account: identity,
                result: Err(failure),
            },
        })
    })();
    transport.terminate();
    outcome.unwrap_or_else(provider_failed)
}

fn malformed(what: &str) -> LimitsFailure {
    LimitsFailure::new(
        LimitsFailureKind::Malformed,
        &format!("ChatGPT answered {what} in a form PeerSpec does not read."),
    )
}

/// The authentication gate of `account/read` (U3): `Some` ends the refresh (signed out or no
/// subscription), `None` continues with the limits read. Returns the account identifier too.
/// Reads only `requiresOpenaiAuth`, the account's `type` and the routing account identifier.
fn account_gate(response: &Value) -> Result<(Option<String>, Option<LimitsRead>), LimitsFailure> {
    let identity = identifier(&response["workspaceRouting"]["chatgptAccountId"]);
    let account = &response["account"];
    if account.is_null() {
        let requires = response["requiresOpenaiAuth"]
            .as_bool()
            .ok_or_else(|| malformed("account/read"))?;
        return Ok((
            None,
            Some(if requires {
                LimitsRead::NotSignedIn
            } else {
                LimitsRead::NotSubscription(NonSubscriptionAuth::NoOpenAiAuth)
            }),
        ));
    }
    match account["type"].as_str() {
        Some("chatgpt") => Ok((identity, None)),
        Some("apiKey") => Ok((
            None,
            Some(LimitsRead::NotSubscription(NonSubscriptionAuth::ApiKey)),
        )),
        Some("amazonBedrock") => Ok((
            None,
            Some(LimitsRead::NotSubscription(
                NonSubscriptionAuth::AmazonBedrock,
            )),
        )),
        _ => Err(malformed("account/read")),
    }
}

/// Decodes `account/rateLimits/read` (D5): the keyed buckets when the map is present (an empty map
/// stays empty), else the legacy single bucket, so the mirror is never shown twice. Returns the
/// response's account identifier too.
fn snapshot(
    response: &Value,
    observed_at: &str,
) -> Result<(Option<String>, LimitsRead), LimitsFailure> {
    let buckets = match &response["rateLimitsByLimitId"] {
        Value::Object(map) => map
            .iter()
            .filter_map(|(id, snapshot)| {
                let id = identifier(&Value::String(id.clone()))?;
                bucket(snapshot, Some(id), observed_at)
            })
            .take(BUCKET_LIMIT)
            .collect(),
        Value::Null => {
            let legacy = &response["rateLimits"];
            let bucket = bucket(legacy, identifier(&legacy["limitId"]), observed_at)
                .ok_or_else(|| malformed("account/rateLimits/read"))?;
            vec![bucket]
        }
        _ => return Err(malformed("account/rateLimits/read")),
    };
    Ok((
        identifier(&response["accountId"]),
        LimitsRead::Read {
            ordinary_usage_allowed: response["ordinaryUsageAllowed"].as_bool(),
            buckets,
        },
    ))
}

/// One `RateLimitSnapshot`; `None` when it is not an object. Every null or out-of-range field is
/// unavailable.
fn bucket(snapshot: &Value, id: Option<String>, observed_at: &str) -> Option<LimitBucket> {
    if !snapshot.is_object() {
        return None;
    }
    let windows = [
        (LimitWindowSlot::Primary, "primary"),
        (LimitWindowSlot::Secondary, "secondary"),
    ]
    .into_iter()
    .filter(|(_, key)| snapshot[*key].is_object())
    .map(|(slot, key)| {
        let window = &snapshot[key];
        LimitWindow {
            slot,
            used_percent: window["usedPercent"]
                .as_u64()
                .filter(|percent| *percent <= 100)
                .and_then(|percent| u32::try_from(percent).ok()),
            duration_minutes: window["windowDurationMins"].as_u64(),
            resets_at: window["resetsAt"].as_i64().and_then(utc_from_unix_seconds),
            reported_utilization: None,
        }
    })
    .collect();
    Some(LimitBucket {
        id,
        label: label(&snapshot["limitName"]),
        plan_type: label(&snapshot["planType"]),
        status: snapshot["rateLimitReachedType"]
            .as_str()
            .map(|reason| LimitStatus::Reached {
                reason: label(&Value::String(reason.to_owned())),
            }),
        observed_at: observed_at.to_owned(),
        windows,
    })
}

/// Decodes a sparse `account/rateLimits/updated` notification into the bucket update it carries;
/// `None` when it carries none (U3).
pub(in crate::agent) fn update(params: &Value) -> Option<LimitBucket> {
    let snapshot = &params["rateLimits"];
    bucket(
        snapshot,
        identifier(&snapshot["limitId"]),
        &utc(SystemTime::now()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: &str = "2026-10-12T10:00:00Z";

    fn snapshot_of(limit_id: Option<&str>, name: &str, used: i64) -> Value {
        json!({"limitId": limit_id, "limitName": name, "planType": "plus",
            "primary": {"usedPercent": used, "windowDurationMins": 300, "resetsAt": 1_760_000_000},
            "secondary": {"usedPercent": 7, "windowDurationMins": null, "resetsAt": null},
            "rateLimitReachedType": null, "credits": null})
    }

    #[test]
    fn keyed_buckets_win_over_the_legacy_mirror_and_keep_identity() {
        let response = json!({
            "rateLimits": snapshot_of(Some("codex"), "Codex", 40),
            "rateLimitsByLimitId": {"codex": snapshot_of(Some("codex"), "Codex", 40),
                "codex_other": snapshot_of(None, "Other", 90)},
            "ordinaryUsageAllowed": true, "accountId": "acct-1"});
        let (account, read) = snapshot(&response, AT).unwrap();
        assert_eq!(account.as_deref(), Some("acct-1"));
        let LimitsRead::Read {
            ordinary_usage_allowed,
            buckets,
        } = read
        else {
            panic!("limits were read");
        };
        assert_eq!(ordinary_usage_allowed, Some(true));
        assert_eq!(buckets.len(), 2, "the legacy mirror is not shown twice");
        assert_eq!(buckets[0].id.as_deref(), Some("codex"));
        // The map key names the bucket even when its snapshot omits `limitId`.
        assert_eq!(buckets[1].id.as_deref(), Some("codex_other"));
        assert_eq!(buckets[1].label.as_deref(), Some("Other"));
        let primary = &buckets[0].windows[0];
        assert_eq!(primary.slot, LimitWindowSlot::Primary);
        assert_eq!(primary.used_percent, Some(40));
        assert_eq!(primary.duration_minutes, Some(300));
        assert_eq!(primary.resets_at.as_deref(), Some("2025-10-09T08:53:20Z"));
        let secondary = &buckets[0].windows[1];
        assert_eq!(secondary.duration_minutes, None);
        assert_eq!(secondary.resets_at, None);
        assert_eq!(
            buckets[0].status, None,
            "a null reached type is unavailable"
        );
    }

    #[test]
    fn the_legacy_bucket_is_used_only_without_a_map_and_an_empty_map_stays_empty() {
        let legacy = json!({"rateLimits": snapshot_of(None, "Codex", 12), "rateLimitsByLimitId": null,
            "ordinaryUsageAllowed": null});
        let (
            _,
            LimitsRead::Read {
                buckets,
                ordinary_usage_allowed,
            },
        ) = snapshot(&legacy, AT).unwrap()
        else {
            panic!("limits were read");
        };
        assert_eq!(buckets.len(), 1);
        assert_eq!(buckets[0].id, None);
        assert_eq!(ordinary_usage_allowed, None);
        let absent = json!({"rateLimits": snapshot_of(Some("codex"), "Codex", 12)});
        let (_, LimitsRead::Read { buckets, .. }) = snapshot(&absent, AT).unwrap() else {
            panic!("limits were read");
        };
        assert_eq!(buckets[0].id.as_deref(), Some("codex"));
        let empty =
            json!({"rateLimits": snapshot_of(None, "Codex", 12), "rateLimitsByLimitId": {}});
        let (_, LimitsRead::Read { buckets, .. }) = snapshot(&empty, AT).unwrap() else {
            panic!("limits were read");
        };
        assert!(buckets.is_empty());
        assert_eq!(
            snapshot(&json!({"rateLimitsByLimitId": null}), AT)
                .unwrap_err()
                .kind,
            LimitsFailureKind::Malformed
        );
        assert_eq!(
            snapshot(&json!({"rateLimitsByLimitId": []}), AT)
                .unwrap_err()
                .kind,
            LimitsFailureKind::Malformed
        );
    }

    #[test]
    fn malformed_fields_are_unavailable_and_reached_limits_keep_their_reason() {
        let response = json!({"rateLimitsByLimitId": {"codex": {
            "limitId": "codex", "limitName": 7, "planType": null,
            "primary": {"usedPercent": 140, "windowDurationMins": -5, "resetsAt": -1},
            "secondary": "soon",
            "rateLimitReachedType": "rate_limit_reached"}}});
        let (_, LimitsRead::Read { buckets, .. }) = snapshot(&response, AT).unwrap() else {
            panic!("limits were read");
        };
        let bucket = &buckets[0];
        assert_eq!(bucket.label, None);
        assert_eq!(bucket.plan_type, None);
        assert_eq!(
            bucket.windows.len(),
            1,
            "a non-object window is unavailable"
        );
        assert_eq!(bucket.windows[0].used_percent, None);
        assert_eq!(bucket.windows[0].duration_minutes, None);
        assert_eq!(bucket.windows[0].resets_at, None);
        assert_eq!(
            bucket.status,
            Some(LimitStatus::Reached {
                reason: Some("rate_limit_reached".into())
            })
        );
    }

    /// U3: API key and Bedrock show no allowance; signed out is explicit; the e-mail is never read.
    #[test]
    fn the_auth_gate_reads_only_the_authentication_type() {
        let chatgpt = json!({"account": {"type": "chatgpt", "email": "person@example.com", "planType": "plus"},
            "requiresOpenaiAuth": true,
            "workspaceRouting": {"chatgptAccountId": "workspace-1", "backendOrigin": "x", "accountRoutingOverride": "us"}});
        assert_eq!(
            account_gate(&chatgpt).unwrap(),
            (Some("workspace-1".into()), None)
        );
        for (account, expected) in [
            (json!({"type": "apiKey"}), NonSubscriptionAuth::ApiKey),
            (
                json!({"type": "amazonBedrock", "usesCodexManagedCredentials": false}),
                NonSubscriptionAuth::AmazonBedrock,
            ),
        ] {
            let response = json!({"account": account, "requiresOpenaiAuth": true});
            assert_eq!(
                account_gate(&response).unwrap(),
                (None, Some(LimitsRead::NotSubscription(expected)))
            );
        }
        assert_eq!(
            account_gate(&json!({"account": null, "requiresOpenaiAuth": true})).unwrap(),
            (None, Some(LimitsRead::NotSignedIn))
        );
        assert_eq!(
            account_gate(&json!({"requiresOpenaiAuth": false})).unwrap(),
            (
                None,
                Some(LimitsRead::NotSubscription(
                    NonSubscriptionAuth::NoOpenAiAuth
                ))
            )
        );
        for malformed in [
            json!({"account": {"type": "other"}, "requiresOpenaiAuth": true}),
            json!({"account": null}),
        ] {
            assert_eq!(
                account_gate(&malformed).unwrap_err().kind,
                LimitsFailureKind::Malformed
            );
        }
    }

    #[test]
    fn sparse_updates_decode_to_bucket_updates() {
        let params = json!({"rateLimits": {"limitId": "codex", "primary": {"usedPercent": 55}}});
        let update = update(&params).unwrap();
        assert_eq!(update.id.as_deref(), Some("codex"));
        assert_eq!(update.label, None);
        assert_eq!(update.windows[0].used_percent, Some(55));
        assert_eq!(update.windows[0].duration_minutes, None);
        assert!(super::update(&json!({})).is_none());
    }
}
