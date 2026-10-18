# SPEC-021 tasks

Status: **Implemented (2026-10-19) on Windows.** Authorized 2026-10-18; built on `feature/SPEC-021-provider-settings`
in parallel lanes and merged to `main`. Windows checks: `pwsh scripts/test-core.ps1 -p peer-spec-core --tests --lib --
<filters>`; desktop from `desktop/`: `npm run typecheck`, `npx vitest run <paths>`; e2e: `pwsh
scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs <scenario>`. macOS: core code paths written
best-effort and **not run** (no Mac here; the FFI crate is not maintained). Implementation choices:
[requirements.md § Implementation notes](requirements.md#implementation-notes-2026-10-19).

| Task | Work | State | Validated (Windows, 2026-10-18/19) |
|---|---|---|---|
| T1 | Model menu stable frame and provider headings (D5, D6; REQ-137). | Done | Vitest `ComposerOptions`, `MenuButton`; e2e `model-menu-frame` passes (frame 275×379 px, unchanged across 1-, 3- and 5-level models at 1400 and 420 px) |
| T2 | Core `SignInState`, Codex `account/read` at discovery, Claude `authMethod` mapping, `check_provider`, protection and model source in the status (REQ-134.3, REQ-139, REQ-142). | Done | Core tests with fake programs for each sign-in outcome and unknown values (`agent::provider_settings_tests`, `codex::account`, `claude::tests`). |
| T3 | Per-provider settings sections; Codex switches in `[provider.codex]`; field-level saves (REQ-139.2). | Done | Persistence round-trip and typed-error tests (`agent::persistence`). |
| T4 | Codex sign-in and sign-out through app-server, cancel (REQ-135.2). | Done | Core tests with a scripted fake app-server (start → completed → status, failure, cancel, deadline, logout). Real check against the installed Codex: login started and cancelled, sign-in unchanged ([evidence](evidence/t4-codex-sign-in-check.md)). A full real sign-in (SCN-402 end to end) was **not** run: it needs a person in the browser. |
| T5 | Probe: Claude Code `initialize` lists models and levels without a model call (Q3). | Done — PASS | Real `claude` 2.1.296 ([evidence](evidence/t5-claude-initialize-probe.md)). |
| T6 | Claude Code model discovery and cache, curated fallback labelled (D7, REQ-140). | Done | Core tests: parse, dedupe, default level, malformed input → fallback with reason (SCN-408), cache hit/miss by identity and invocation digest, timeout and cancellation end the process. Real discovery against `claude` 2.1.296 ([evidence](evidence/t6-claude-discovery-check.md)). |
| T7 | Settings: Providers page with list and details, sign-in block, limits per provider, info popovers (D2, D3, D9; REQ-133, REQ-134, REQ-135.3–4, REQ-138.2). | Done | Vitest `ProvidersPage`, `ProviderSignIn`, `providerState`, `settingsSearch`; e2e `providers-page` passes (no horizontal scroll at 900 and 1400 px; light and dark) |
| T8 | Settings: Models page grouped by provider, defaults on top, off-provider headings (D4; REQ-136). | Done | Core tests for `set_provider_models_shown` and group counts; Vitest `ModelGroups`; e2e `models-page` passes |
| T9 | Responsive pass over Settings and the menu (REQ-141), feature docs, settings search entries. | Done | Screenshots from the e2e runs at 900 and 1400 px (Providers) and 420 and 1400 px (menu), in `.build/e2e/providers-page/` and `.build/e2e/model-menu-frame/`, reviewed by eye. Docs: `docs/features/settings-and-storage.md`, `agent-and-proposals.md`, `discussions.md`. |
| T10 | Policy re-check before release (REQ-138.3). | Done | Posture unchanged ([evidence](evidence/t10-policy-recheck.md)). Re-check again before a public release. |

Review: `/simplify` and `/code-review --fix` ran over the combined diff before the merge; their fixes are part of the
branch. Full e2e suite: 43 of 46 pass. The 3 failures are scenarios already stale on `main` before SPEC-021 (`run-details`: control removed in 3e8f1345; `agent-instructions`: its run-line step; `match-version`: UI redesigned). `project-discussion-window` is flaky in the full run and passes alone.

Not validated: macOS (run `./scripts/test-core.sh -p peer-spec-core agent::` and the native suites on a Mac); a real
Codex browser sign-in and sign-out (SCN-402) and a Claude Code API-key sign-in (SCN-401) against real accounts;
Claude Code's sandbox refusal on macOS (SCN-410).
