# SPEC-021 T10 (REQ-138.3): usage-terms re-check

Date: 2026-10-18 (sources fetched the same day as research.md §5, so no elapsed time between the two reads).
Compared against: `peer-spec-spec021/.specs/SPEC-021-provider-settings/evidence/research.md` §5, REQ-135, REQ-138.
Not legal advice. Web pages were read through a summarising fetch tool, not a raw download; the OpenAI page was truncated at 100k characters and read in two parts.

## Sources

| Source | Fetched | Changed vs research.md | Relevance |
|---|---|---|---|
| https://code.claude.com/docs/en/legal-and-compliance | yes | No substantive change. Wording is a little broader: customers "may not pay for, resell, or intermediate Claude usage". Research said "paying for or reselling". Carve-out still present: "signing in to the unmodified Claude Code binary with their own Claude subscription". | High. Governs how Peer Spec starts `claude`. |
| https://code.claude.com/docs/en/agent-sdk/overview | yes | No change: "Unless previously approved, Anthropic does not allow third party developers to offer claude.ai login or rate limits". New or unnoted: a branding section that forbids "Claude Code" as a name for SDK partners. | Low. Peer Spec runs the CLI, not the SDK. The branding rule applies to products built on the SDK, and the legal page allows the plain-text "runs Claude Code". |
| https://support.claude.com/en/articles/15036540 | yes | No contradiction. Page is titled "Use the Claude Agent SDK with your Claude plan". It confirms "still use the Claude Agent SDK, `claude -p`, and third-party apps with your subscription limits". New since research: an Oct 7 note that Max and Team plans include monthly API credits. | Medium. Subscription-limit use stays allowed. The credits are additive and do not affect the code. |
| https://learn.chatgpt.com/docs/app-server | yes (truncated; auth section read from the second part) | Core statements confirmed: "App-server authentication has never been permitted for commercial or hosted services". `account/login/start` types are `apiKey`, `chatgpt`, `chatgptDeviceCode` and experimental `chatgptAuthTokens`. `account/logout` is as described. One nuance is not in research.md: existing apps "can continue using it, though we recommend migrating to Sign in with ChatGPT". I did not see the verbatim "should be avoided" for `chatgptAuthTokens`; the page calls it experimental. It requires `capabilities.experimentalApi`, and the host app supplies and refreshes the tokens. | High. Peer Spec's Codex sign-in uses the Codex-owned `chatgpt` flow. |

## Newer announcements (last 30 days, 2026-09-18 to 2026-10-18)

- Anthropic: nothing new found beyond the 7 Oct support-article update, which research.md already recorded. Search results only covered the Jan, Feb and Apr 2026 history.
- OpenAI: DevDay on 29 Sep 2026 reportedly expanded "Sign in with ChatGPT" so third-party apps (OpenCode, OpenClaw and others) can use users' Plus/Pro allowance via an OAuth scope. Evidence is secondary only (The New Stack "sign-in-with-chatgpt", The Star 2026-10-04, found by search). I could not fetch the article body or an OpenAI primary announcement, so the details are unverified. It is an additional opt-in route for third-party apps. It does not change the Codex-owned login and does not restrict local or open-source use of the app-server. Peer Spec uses neither.
- No Anthropic or OpenAI notice was found that changes third-party use of the Claude Code CLI or Codex app-server sign-in.

## Conformance of the code (worktree peer-spec-spec021, commit d02211a9)

- Claude Code is started unmodified, no `--bare`: `crates/peer-spec-core/src/agent/providers/claude/invocation.rs:30-33` ("Never passed: `--bare` ... No authentication or configuration-location variable is set or removed"). A test guards it: `claude/tests.rs:220` and `invocation.rs:357`.
- The only environment Peer Spec adds is `DISABLE_TELEMETRY` and `DISABLE_ERROR_REPORTING` (`invocation.rs:235-238`; scratch temp-dir variables in `providers/process.rs:73-75`). None is a credential or auth variable. Note: REQ-135.1 and REQ-138.1 speak of "the user's own environment" and no env removal. This is additive, not removal, and does not touch auth, but the wording "unmodified environment" is not literally exact.
- No `env_clear` or `env_remove` anywhere under `agent/` (grep). The only `ANTHROPIC_API_KEY` hits are tests and a fixture (`claude/tests.rs:232`, `claude/executable.rs:325`).
- Claude sign-in is only a copyable command. The command text is `claude auth login` (`agent/providers.rs:240`). The UI shows it with a Copy button and "Peer Spec never asks for your credentials" (`desktop/src/features/settings/ProviderSignIn.tsx:85-91`). There is no in-app login.
- Codex sign-in is `account/login/start` with `{"type":"chatgpt"}` (`codex/account.rs:85`). It refuses any other response type (`account.rs:81`) and signs out with `account/logout` (`account.rs:76`). The header at `account.rs:9` says `chatgptAuthTokens` and API-key logins are never used. Grep finds `chatgptAuthTokens` only in that comment. Completion is only Codex's `account/login/completed` notification (`account.rs:127`).
- Codex `CODEX_HOME` is passed through from the user's own environment (`codex/executable.rs:162-163`, `codex/policy.rs:500`). It is not a credential.
- Terms popover: `desktop/src/features/settings/providerState.ts:24-33` gives "Uses your own {Codex|Claude Code} sign-in. {OpenAI|Anthropic}'s terms apply." The ProviderDetails popover test is `ProvidersPage.test.ts:212-220`.
- Names are plain text, no logos: no `<img>`, `.svg` or `.png` references under `desktop/src/features/settings/`, and no logo or icon asset names for Claude, OpenAI or Codex in `desktop/src` or `desktop/public`.
- Not checked: whether any other UI surface (model menu, discussion header) uses a provider logo. Only the Providers page was inspected.

## Verdict

Posture unchanged. Peer Spec still matches Anthropic's carve-out (user signs in to the unmodified binary, no token handling, no `--bare`, plain-text name) and OpenAI's tolerated category (local, open-source, Codex-owned `chatgpt` login, no `chatgptAuthTokens`). Remaining grey areas are the ones research.md already lists (whether the Agent SDK's "unless previously approved" wording could be read onto a CLI wrapper, and billing evolution). No code change is required before release.

Optional follow-ups, none blocking:
1. Add to research.md §5 the OpenAI nuance: "recommend migrating to Sign in with ChatGPT", plus the DevDay 29 Sep expansion once a primary OpenAI source is confirmed.
2. Add to research.md §5 the legal-page wording "intermediate", and note that the 7 Oct credit change is additive.
