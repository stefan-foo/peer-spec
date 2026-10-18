# SPEC-021 tasks

Status: **Draft (2026-10-18). Not authorized; no task started.** Order follows dependencies; T1 and T5 can start
alone. Windows checks: `pwsh scripts/test-core.ps1 -p peer-spec-core <filter>`; desktop from `desktop/`:
`npm run typecheck`, `npx vitest run <paths>`; e2e: `pwsh scripts/run-desktop.ps1 -BuildOnly`, then
`node scripts/e2e/run.mjs <scenario>`. macOS not run (unmaintained).

| Task | Work | Depends on | Validation |
|---|---|---|---|
| T1 | Model menu stable frame and provider headings (D5, D6; REQ-137). | Q4 for headings only | Vitest for `ComposerOptions`, `MenuButton`; e2e `model-menu-frame` measuring the menu box across 1-, 3- and 5-level models at 420 px and 1400 px (SCN-404–406). |
| T2 | Core: `SignInState`, Codex `account/read` at discovery, Claude `authMethod` mapping, `check_provider` (REQ-134.3, REQ-139). | — | Core tests with fake programs for each sign-in outcome and unknown values. |
| T3 | Core: per-provider settings sections, switches moved to `[provider.codex]` (REQ-139.2). | — | Persistence round-trip tests; typed errors for invalid values. |
| T4 | Codex sign-in and sign-out through app-server, cancel (REQ-135.2). | T2 | Core test with a fake app-server; one deliberate real sign-in check (SCN-402). |
| T5 | Probe: does Claude Code `initialize` list models and levels without a model call (Q3)? Record evidence. | — | Real program, deliberate; capture the transcript in `evidence/`. |
| T6 | Claude Code model discovery and cache, curated fallback labelled (D7, REQ-140). | T5 passing, Q3 | Core tests: cache hit/miss by identity, fallback path (SCN-408). |
| T7 | Settings: Providers page with list and details, sign-in block, limits per provider, info popovers (D2, D3, D9; REQ-133, REQ-134, REQ-135.3–4, REQ-138.2). | T2, T3 (T4 for Codex buttons) | Vitest; e2e `providers-page` (SCN-399–402, SCN-407). |
| T8 | Settings: Models page grouped by provider, defaults on top, off-provider headings (D4; REQ-136). | T7 for links | Vitest; e2e `models-page` (SCN-403). |
| T9 | Responsive pass over Settings and the menu (REQ-141), feature docs, settings search entries. | T1, T7, T8 | e2e screenshots at 900, 1200, 1600 px and 420 px discussion window. |
| T10 | Policy re-check before release (REQ-138.3). | — | Recorded in `evidence/`. |
