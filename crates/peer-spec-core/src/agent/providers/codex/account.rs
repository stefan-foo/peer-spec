//! Codex's sign-in (SPEC-021 D3, REQ-139.3): the `account/read` answer as the neutral
//! [`SignInState`], read at discovery through the discovery's own app-server process.
//!
//! Only the account's `type`, its `planType` and `requiresOpenaiAuth` are read. The e-mail and
//! every routing or account identifier are never decoded, held or logged; no credential passes
//! through Peer Spec. Signing in and out through the app-server's own login methods (REQ-135.2)
//! belongs here too.
//!
//! Dependency direction: uses the transport and the neutral sign-in types of `agent`; used by
//! discovery (`policy::discover_with_sign_in`).
use super::transport::Transport;
use crate::WorkbenchError;
use crate::agent::stop::StopCheckpoint;
use crate::agent::{SignInMethod, SignInState};
use serde_json::{Value, json};

/// Reads Codex's sign-in with `account/read` on the open `transport`. A failed or unrecognised
/// answer is [`SignInState::Unknown`] (never signed in); a stop is the error.
pub(in crate::agent) fn read(
    transport: &mut Transport,
    stop: &StopCheckpoint,
) -> Result<SignInState, WorkbenchError> {
    match transport.request("account/read", json!({"refreshToken": false})) {
        Ok(response) => Ok(sign_in(&response)),
        Err(error) => {
            stop.check()?;
            Ok(SignInState::Unknown {
                reason: format!("Codex did not report its sign-in: {error}"),
            })
        }
    }
}

/// Maps an `account/read` response (codex-cli 0.160.0: `{account: null | {type, ...},
/// requiresOpenaiAuth}`) to the neutral sign-in state. A known account type maps to its method;
/// any other type is shown verbatim as [`SignInMethod::Other`].
pub(in crate::agent) fn sign_in(response: &Value) -> SignInState {
    let unrecognised = || SignInState::Unknown {
        reason: "Codex reported its sign-in in a form Peer Spec does not read.".into(),
    };
    let account = &response["account"];
    if account.is_null() {
        return match response["requiresOpenaiAuth"].as_bool() {
            Some(true) => SignInState::NotSignedIn,
            Some(false) => SignInState::NotRequired,
            None => unrecognised(),
        };
    }
    let Some(kind) = account["type"].as_str().filter(|kind| !kind.is_empty()) else {
        return unrecognised();
    };
    let method = match kind {
        "chatgpt" => SignInMethod::Subscription {
            plan: account["planType"]
                .as_str()
                .filter(|plan| !plan.is_empty())
                .map(str::to_owned),
        },
        "apiKey" => SignInMethod::ApiKey,
        "amazonBedrock" => SignInMethod::CloudProvider {
            name: "Amazon Bedrock".into(),
        },
        other => SignInMethod::Other {
            label: other.to_owned(),
        },
    };
    SignInState::SignedIn {
        method,
        account: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each sign-in outcome Codex reports maps to its method; the e-mail is never kept, an
    /// unknown type is shown verbatim and an unreadable answer is unknown, never signed in.
    #[test]
    fn account_read_maps_every_sign_in_outcome() {
        let chatgpt = json!({"account": {"type": "chatgpt", "email": "person@example.com", "planType": "plus"},
            "requiresOpenaiAuth": true});
        assert_eq!(
            sign_in(&chatgpt),
            SignInState::SignedIn {
                method: SignInMethod::Subscription {
                    plan: Some("plus".into())
                },
                account: None,
            }
        );
        assert!(!format!("{:?}", sign_in(&chatgpt)).contains("example.com"));
        assert_eq!(
            sign_in(&json!({"account": {"type": "chatgpt", "planType": null}})),
            SignInState::SignedIn {
                method: SignInMethod::Subscription { plan: None },
                account: None,
            }
        );
        assert_eq!(
            sign_in(&json!({"account": {"type": "apiKey"}, "requiresOpenaiAuth": true})),
            SignInState::SignedIn {
                method: SignInMethod::ApiKey,
                account: None,
            }
        );
        assert_eq!(
            sign_in(&json!({"account": {"type": "amazonBedrock"}})),
            SignInState::SignedIn {
                method: SignInMethod::CloudProvider {
                    name: "Amazon Bedrock".into()
                },
                account: None,
            }
        );
        assert_eq!(
            sign_in(&json!({"account": {"type": "enterpriseSso"}})),
            SignInState::SignedIn {
                method: SignInMethod::Other {
                    label: "enterpriseSso".into()
                },
                account: None,
            }
        );
        assert_eq!(
            sign_in(&json!({"account": null, "requiresOpenaiAuth": true})),
            SignInState::NotSignedIn
        );
        assert_eq!(
            sign_in(&json!({"account": null, "requiresOpenaiAuth": false})),
            SignInState::NotRequired
        );
        for unreadable in [
            json!({}),
            json!({"account": null}),
            json!({"account": {"type": 7}}),
            json!({"account": {"type": ""}}),
        ] {
            assert!(
                matches!(sign_in(&unreadable), SignInState::Unknown { .. }),
                "{unreadable}"
            );
        }
    }
}
