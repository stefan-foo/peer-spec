//! Codex's sign-in (SPEC-021 D3, REQ-139.3, REQ-135.2): the `account/read` answer as the neutral
//! [`SignInState`], read at discovery through the discovery's own app-server process, and signing
//! in and out through the app-server's own login methods.
//!
//! Only the account's `type`, its `planType` and `requiresOpenaiAuth` are read. The e-mail and
//! every routing or account identifier are never decoded, held or logged; no credential passes
//! through PeerSpec but an API key the person pastes. Sign-in uses the ChatGPT browser login
//! (`account/login/start` with `{"type": "chatgpt"}`), in which Codex runs the callback server and
//! keeps the tokens, or the API-key login (`{"type": "apiKey", "apiKey": ...}`), in which Codex
//! stores the key the person pasted; PeerSpec passes that key once on the login request's stdin
//! frame and never keeps, logs or echoes it. The host-held token login (`chatgptAuthTokens`) is
//! never used. A browser login's completion is only Codex's `account/login/completed`
//! notification, never inferred from timing; a key login is complete when Codex answers it, and
//! its effect is what `account/read` reports on the same process.
//!
//! Dependency direction: uses the transport and the neutral sign-in types of `agent`; used by
//! discovery (`policy::discover_with_sign_in`) and by `Workbench::sign_in_provider`,
//! `Workbench::sign_in_with_api_key` and `Workbench::sign_out_provider` (`agent::sign_in`).
use super::policy::spawn_metadata_server;
use super::transport::{Transport, rpc_rejection};
use crate::WorkbenchError;
use crate::agent::stop::StopCheckpoint;
use crate::agent::{ApiKey, SessionSwitches, SignInMethod, SignInState, unavailable};
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

/// How long the person has to finish Codex's browser sign-in before it is cancelled.
pub(in crate::agent) const LOGIN_TIMEOUT: Duration = Duration::from_secs(600);
/// How long Codex has to answer `account/login/cancel` before its process is ended anyway.
const CANCEL_TIMEOUT: Duration = Duration::from_secs(10);
/// How long Codex has to answer its API-key login, which only stores the key.
const KEY_LOGIN_TIMEOUT: Duration = Duration::from_secs(30);
/// How often the login wait looks at the stop checkpoint and the deadline.
const LOGIN_POLL: Duration = Duration::from_millis(100);

/// A browser sign-in Codex started: its login and the page the person opens to sign in.
#[derive(Debug)]
pub(in crate::agent) struct BrowserLogin {
    pub login_id: String,
    pub auth_url: String,
}

/// Codex's answer to `account/login/cancel`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::agent) enum CancelledLogin {
    /// Codex stopped the login.
    Canceled,
    /// Codex had no such login any more (it had already ended).
    NotFound,
}

/// What Codex reports on the process that signed it in or out: its version and its sign-in,
/// read with `account/read` after the change.
#[derive(Debug)]
pub(in crate::agent) struct AccountAfter {
    pub version: Option<String>,
    pub sign_in: SignInState,
}

/// Signs in to Codex with ChatGPT on a metadata app-server owned for the login's duration:
/// starts the browser login, hands its page to `open_sign_in_page`, waits for Codex's completion
/// and reads the new sign-in on the same process. A stop, a failure to open the page or
/// [`LOGIN_TIMEOUT`] cancels the login in Codex; the process ends on every path when the
/// transport drops.
pub(in crate::agent) fn sign_in_with_chatgpt(
    executable: &Path,
    directory: &Path,
    switches: &SessionSwitches,
    open_sign_in_page: &mut dyn FnMut(&str) -> Result<(), WorkbenchError>,
    stop: &StopCheckpoint,
) -> Result<AccountAfter, WorkbenchError> {
    let mut transport = spawn_metadata_server(executable, directory, directory, switches, stop)?;
    let login = start_login(&mut transport)?;
    if let Err(error) = open_sign_in_page(&login.auth_url) {
        abandon_login(&mut transport, &login);
        return Err(error);
    }
    await_login(&mut transport, &login, stop, LOGIN_TIMEOUT)?;
    read_after(&mut transport, stop)
}

/// Signs in to Codex with the API key `key` on a metadata app-server: Codex's own key login
/// (`account/login/start` with `apiKey`) stores the key, then the sign-in is read on the same
/// process. Codex's refusal is an error that names neither the key nor Codex's own text, which
/// could quote it. Codex does not check the key with OpenAI here; a key OpenAI rejects fails the
/// first turn with Codex's own authentication error.
pub(in crate::agent) fn sign_in_with_api_key(
    executable: &Path,
    directory: &Path,
    switches: &SessionSwitches,
    key: &ApiKey,
    stop: &StopCheckpoint,
) -> Result<AccountAfter, WorkbenchError> {
    let mut transport = spawn_metadata_server(executable, directory, directory, switches, stop)?;
    let id = transport.begin_request(
        "account/login/start",
        json!({"type": "apiKey", "apiKey": key.expose()}),
    )?;
    let deadline = Instant::now() + KEY_LOGIN_TIMEOUT;
    let response = loop {
        stop.check()?;
        if Instant::now() >= deadline {
            return Err(unavailable(&format!(
                "ChatGPT did not answer the API key sign-in within {} seconds. Check again to see ChatGPT's sign-in.",
                KEY_LOGIN_TIMEOUT.as_secs()
            )));
        }
        let Some(frame) = transport.receive(LOGIN_POLL)? else {
            continue;
        };
        if frame.id != Some(json!(id)) || frame.method.is_some() {
            continue;
        }
        if frame.error.is_some() {
            return Err(unavailable(
                "ChatGPT refused the API key. Check that it is a complete OpenAI API key, then try again.",
            ));
        }
        break frame.result.unwrap_or(Value::Null);
    };
    if response["type"].as_str() != Some("apiKey") {
        return Err(unavailable(
            "ChatGPT answered the API key sign-in in a form PeerSpec does not read. Check again to see ChatGPT's sign-in.",
        ));
    }
    read_after(&mut transport, stop)
}

/// Signs out of Codex (`account/logout`) on a metadata app-server, where Codex removes its own
/// stored sign-in, and reads the sign-in on the same process.
pub(in crate::agent) fn sign_out(
    executable: &Path,
    directory: &Path,
    switches: &SessionSwitches,
    stop: &StopCheckpoint,
) -> Result<AccountAfter, WorkbenchError> {
    let mut transport = spawn_metadata_server(executable, directory, directory, switches, stop)?;
    transport.request("account/logout", Value::Null)?;
    read_after(&mut transport, stop)
}

/// The version and sign-in the open `transport` reports.
fn read_after(
    transport: &mut Transport,
    stop: &StopCheckpoint,
) -> Result<AccountAfter, WorkbenchError> {
    Ok(AccountAfter {
        sign_in: read(transport, stop)?,
        version: transport.version(),
    })
}

/// Starts Codex's ChatGPT browser login (`account/login/start`) and returns its login and page.
/// Any other answer is refused: PeerSpec never completes a login by passing tokens.
pub(in crate::agent) fn start_login(
    transport: &mut Transport,
) -> Result<BrowserLogin, WorkbenchError> {
    let response = transport.request("account/login/start", json!({"type": "chatgpt"}))?;
    let text = |key: &str| {
        response[key]
            .as_str()
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    match (response["type"].as_str(), text("loginId"), text("authUrl")) {
        (Some("chatgpt"), Some(login_id), Some(auth_url)) => {
            Ok(BrowserLogin { login_id, auth_url })
        }
        _ => Err(unavailable(
            "ChatGPT did not start its browser sign-in in a form PeerSpec reads. Nothing was signed in.",
        )),
    }
}

/// Waits for Codex's `account/login/completed` of `login`. Success is only that notification's
/// `success: true`; a failed completion is an error without Codex's own text. A stop or the
/// `timeout` cancels the login in Codex first.
pub(in crate::agent) fn await_login(
    transport: &mut Transport,
    login: &BrowserLogin,
    stop: &StopCheckpoint,
    timeout: Duration,
) -> Result<(), WorkbenchError> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Err(error) = stop.check() {
            abandon_login(transport, login);
            return Err(error);
        }
        if Instant::now() >= deadline {
            abandon_login(transport, login);
            return Err(unavailable(&format!(
                "The ChatGPT sign-in was not finished within {} seconds, so it was cancelled. Sign in again.",
                timeout.as_secs()
            )));
        }
        let Some(frame) = transport.receive(LOGIN_POLL)? else {
            continue;
        };
        if frame.method.as_deref() != Some("account/login/completed") {
            continue;
        }
        // Codex may leave the login out of its completion; this process runs only this login.
        let login_id = &frame.params["loginId"];
        if !(login_id.is_null() || login_id.as_str() == Some(login.login_id.as_str())) {
            continue;
        }
        return match frame.params["success"].as_bool() {
            Some(true) => Ok(()),
            _ => Err(unavailable(
                "ChatGPT reported that the sign-in did not finish. Nothing was signed in; sign in again.",
            )),
        };
    }
}

/// Asks Codex to cancel `login` (`account/login/cancel`) and waits at most [`CANCEL_TIMEOUT`] for
/// its answer. Works after a stop: the request is sent and awaited without the stop checkpoint.
pub(in crate::agent) fn cancel_login(
    transport: &mut Transport,
    login: &BrowserLogin,
) -> Result<CancelledLogin, WorkbenchError> {
    let id = transport.begin_request("account/login/cancel", json!({"loginId": login.login_id}))?;
    let deadline = Instant::now() + CANCEL_TIMEOUT;
    while Instant::now() < deadline {
        let Some(frame) = transport.receive(LOGIN_POLL)? else {
            continue;
        };
        if frame.id != Some(json!(id)) || frame.method.is_some() {
            continue;
        }
        if let Some(error) = &frame.error {
            return Err(rpc_rejection("account/login/cancel", error));
        }
        return match frame
            .result
            .as_ref()
            .and_then(|result| result["status"].as_str())
        {
            Some("canceled") => Ok(CancelledLogin::Canceled),
            Some("notFound") => Ok(CancelledLogin::NotFound),
            _ => Err(unavailable(
                "ChatGPT answered the sign-in cancel in a form PeerSpec does not read.",
            )),
        };
    }
    Err(unavailable(&format!(
        "ChatGPT did not confirm the sign-in cancel within {} seconds.",
        CANCEL_TIMEOUT.as_secs()
    )))
}

/// Cancels `login` on the way out of [`sign_in_with_chatgpt`]. Its answer does not change the
/// outcome: the caller ends Codex's process next, which ends the login and its callback server
/// either way.
fn abandon_login(transport: &mut Transport, login: &BrowserLogin) {
    let _ = cancel_login(transport, login);
}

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
                reason: format!("ChatGPT did not report its sign-in: {error}"),
            })
        }
    }
}

/// Maps an `account/read` response (codex-cli 0.160.0: `{account: null | {type, ...},
/// requiresOpenaiAuth}`) to the neutral sign-in state. A known account type maps to its method;
/// any other type is shown verbatim as [`SignInMethod::Other`].
pub(in crate::agent) fn sign_in(response: &Value) -> SignInState {
    let unrecognised = || SignInState::Unknown {
        reason: "ChatGPT reported its sign-in in a form PeerSpec does not read.".into(),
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
    SignInState::SignedIn { method }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Cancellation;

    /// A Codex login nobody finishes is cancelled in Codex when the wait's deadline passes, and
    /// the wait is an error; a sign-in is never assumed from elapsed time.
    #[test]
    fn an_unfinished_login_is_cancelled_at_its_deadline() {
        let folder = std::env::temp_dir().join(format!("peer-login-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        let log = folder.join("codex.log");
        let executable = crate::test_support::fake_provider::install(
            &folder,
            "codex",
            &json!({"log": log.to_str().unwrap(), "rules": [
                {"method": "account/login/start", "steps": [{"respond": {"type": "chatgpt",
                    "loginId": "login-1", "authUrl": "https://auth.example.test/oauth"}}]},
                {"method": "account/login/cancel", "steps": [{"respond": {"status": "canceled"}}]}
            ]}),
        );
        let stop = StopCheckpoint::from(&Cancellation::new());
        let mut transport =
            Transport::spawn(&executable, &folder, &folder, &[], &stop, false).unwrap();
        let login = start_login(&mut transport).unwrap();
        assert_eq!(login.login_id, "login-1");
        let error =
            await_login(&mut transport, &login, &stop, Duration::from_millis(300)).unwrap_err();
        assert!(error.to_string().contains("not finished"), "{error}");
        transport.terminate();
        let log = std::fs::read_to_string(&log).unwrap();
        assert!(log.contains("request account/login/cancel"), "{log}");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// The deliberate real check of SPEC-021 T4 (SCN-402): the installed Codex starts a ChatGPT
    /// browser login and returns its page, and cancels it when asked. The page is never opened,
    /// the login never completes and the user's own sign-in is read before and after, unchanged.
    /// Prints no address, login or account data.
    #[test]
    #[ignore = "Starts and cancels a login of the installed Codex; no browser, no sign-in change"]
    fn real_codex_starts_and_cancels_a_browser_login() {
        let folder = std::env::temp_dir().join(format!("peer-login-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        let executable = super::super::executable::default_executable().unwrap();
        let stop = StopCheckpoint::from(&Cancellation::new());
        let mut transport =
            Transport::spawn(&executable, &folder, &folder, &[], &stop, false).unwrap();
        let kind = |state: &SignInState| match state {
            SignInState::SignedIn { method, .. } => match method {
                SignInMethod::Subscription { .. } => "signed in (subscription)",
                SignInMethod::ApiKey => "signed in (API key)",
                SignInMethod::CloudProvider { .. } => "signed in (cloud provider)",
                SignInMethod::Other { .. } => "signed in (other)",
            },
            SignInState::NotSignedIn => "not signed in",
            SignInState::NotRequired => "not required",
            SignInState::Unknown { .. } => "unknown",
        };
        let before = read(&mut transport, &stop).unwrap();
        let login = start_login(&mut transport).unwrap();
        println!(
            "codex {:?}: login started, page is https: {}, login id present: {}",
            transport.version(),
            login.auth_url.starts_with("https://"),
            !login.login_id.is_empty()
        );
        assert!(login.auth_url.starts_with("https://"));
        let cancelled = cancel_login(&mut transport, &login).unwrap();
        println!("cancel answered: {cancelled:?}");
        assert_eq!(cancelled, CancelledLogin::Canceled);
        // What Codex reports about the login after the cancel, if anything, within 5 seconds.
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Some(frame) = transport.receive(LOGIN_POLL).unwrap()
                && frame.method.as_deref() == Some("account/login/completed")
            {
                println!(
                    "completion after cancel: success {:?}, error present {}",
                    frame.params["success"].as_bool(),
                    !frame.params["error"].is_null()
                );
                break;
            }
        }
        let after = read(&mut transport, &stop).unwrap();
        println!("sign-in before: {}, after: {}", kind(&before), kind(&after));
        assert_eq!(before, after);
        transport.terminate();
        std::fs::remove_dir_all(&folder).unwrap();
    }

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
            }
        );
        assert!(!format!("{:?}", sign_in(&chatgpt)).contains("example.com"));
        assert_eq!(
            sign_in(&json!({"account": {"type": "chatgpt", "planType": null}})),
            SignInState::SignedIn {
                method: SignInMethod::Subscription { plan: None },
            }
        );
        assert_eq!(
            sign_in(&json!({"account": {"type": "apiKey"}, "requiresOpenaiAuth": true})),
            SignInState::SignedIn {
                method: SignInMethod::ApiKey,
            }
        );
        assert_eq!(
            sign_in(&json!({"account": {"type": "amazonBedrock"}})),
            SignInState::SignedIn {
                method: SignInMethod::CloudProvider {
                    name: "Amazon Bedrock".into()
                },
            }
        );
        assert_eq!(
            sign_in(&json!({"account": {"type": "enterpriseSso"}})),
            SignInState::SignedIn {
                method: SignInMethod::Other {
                    label: "enterpriseSso".into()
                },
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
