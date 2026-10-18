# T4: Codex sign-in protocol and deliberate real check

Date: 2026-10-18. Host: Windows 11, `codex-cli 0.160.0` on PATH.

## Protocol (generated, not assumed)

`codex app-server generate-ts --out <scratch>` (codex-cli 0.160.0), files under `v2/`:

| Purpose | Method | Shape used by Peer Spec |
|---|---|---|
| Start browser login | `account/login/start` | params `{"type": "chatgpt"}`; response `{"type": "chatgpt", "loginId", "authUrl"}` (`authUrl`: "URL the client should open in a browser") |
| Completion | notification `account/login/completed` | `{loginId: string \| null, success: boolean, error: string \| null, ...}` |
| Cancel | `account/login/cancel` | params `{loginId}`; response `{status: "canceled" \| "notFound"}` |
| Sign out | `account/logout` | params undefined (sent as `null`, like `account/rateLimits/read`); response `{}` |
| Account change | notification `account/updated` | `{authMode, planType}`; not used: the status is read again with `account/read` after completion |

`LoginAccountParams` also offers `apiKey`, `chatgptDeviceCode`, `chatgptAuthTokens`, `amazonBedrock*`. Peer Spec
sends only `{"type": "chatgpt"}`; it never sends tokens or keys, and refuses any other start answer.

## Deliberate real check

Command (Windows, after a clean of the workspace members):

```
pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- --ignored --nocapture --exact agent::providers::codex::account::tests::real_codex_starts_and_cancels_a_browser_login
```

The test starts the Codex that Peer Spec's detection resolves, reads `account/read`, starts a ChatGPT login,
never opens the page, cancels the login, waits up to 5 s for Codex's completion notification and reads
`account/read` again. It prints no address, login id or account data.

Output (verbatim):

```
codex Some("0.163.0-alpha.10.2"): login started, page is https: true, login id present: true
cancel answered: Canceled
completion after cancel: success Some(false), error present true
sign-in before: signed in (subscription), after: signed in (subscription)
test ... real_codex_starts_and_cancels_a_browser_login ... ok
```

Observed:

- Codex returned an `https` auth URL and a login id for `{"type": "chatgpt"}`.
- `account/login/cancel` answered `canceled`, and Codex then sent `account/login/completed` with
  `success: false` and an error, so a cancelled login never reads as signed in.
- The real sign-in was the same before and after (signed in with a subscription). No sign-out and no completed
  login were performed. Peer Spec never opened the page; the schema says the client opens it, and this check
  cannot observe whether Codex itself would open a browser.
- Detection resolved a Codex reporting `0.163.0-alpha.10.2`, not the `codex-cli 0.160.0` on PATH whose schema
  was generated. Login start, cancel, completion and `account/read` were exercised on 0.163; `account/logout`
  was checked only in the 0.160 schema.

Not checked for real (deliberately): completing a login in the browser and `account/logout`, which would change
the user's sign-in. Both are covered by the core tests against the fake app-server
(`agent::provider_settings_tests`).
