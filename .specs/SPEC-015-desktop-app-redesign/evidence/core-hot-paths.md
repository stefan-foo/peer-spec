# SPEC-015 core hot-path cleanup

Branch: `spec015/fixc`. Authorized cleanup items preserve behavior except the requested
coalesced observation cadence and additive conversation batch read.

1. **Item 1 — Turn-owned evidence.** Codex `TurnSession` and Claude `Live` retain bounded steps
   in memory. Deltas no longer parse or serialize the run snapshot or take the writer per event.
   Dirty evidence flushes about every 250 ms, on reported completion and on every turn exit,
   before the provider result reaches terminal persistence. Observation timestamps keep
   millisecond UTC precision. Stop never invents completion; raw reasoning remains excluded.
   The 1,000-delta regression checks few snapshot version increments and matching run notices.
2. **Item 2 — Conversation batch.** `conversation_work_steps` returns all local runs, their
   committed status and nullable capture through core, Tauri, generated types and IPC. The
   transcript uses one batch and one run-notice observer instead of per-message reads and
   subscriptions. Missing capture stays null; unavailable conversations and corrupt evidence
   remain errors. The new command is explicitly granted by the desktop capability.
3. **Item 3 — Lean marks.** Counts project only the specification identity and the existing
   exclusive group expression. Message/version/person joins and preview/attention projections
   are absent. Membership serializes specification identities only; an empty catalog avoids
   JSON construction. The group/NEEDS_YOU predicates remain single-sourced.
4. **Item 4 — Dead renderer API.** Searches of `desktop/src`, `macOS/PeerSpecApp` and
   `renderer/hosts` found no callers of `peerSpecFocusDiscussionMarker` or
   `focusDiscussionMarker`. Remove the implementation and protocol declaration and regenerate
   `renderer/protocol.json`; the supported `focusDiscussion` API remains.

## Validation

All final checks passed:

| Check | Command / result |
|---|---|
| Evidence and batch regressions | `pwsh scripts/test-core.ps1 -p peer-spec-core work_steps --lib`: 9 passed, including both new tests |
| Existing marks tests, unchanged | `pwsh scripts/test-core.ps1 -p peer-spec-core conversations::marks:: --lib`: 2 passed |
| Renderer protocol regeneration and equality | `PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1` with `pwsh scripts/test-core.ps1 -p peer-spec-core renderer_protocol --lib`: 12 passed |
| Provider ownership/lifecycle | `pwsh scripts/test-core.ps1 -p peer-spec-core agent::providers::codex::session --lib`: 1 passed; `agent::providers::claude::stream --lib`: 5 passed |
| Snapshot preservation | `pwsh scripts/test-core.ps1 -p peer-spec-core agent::persistence --lib`: 8 passed |
| Bindings regeneration and equality | `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1` with `pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings --lib`: 2 passed |
| Explicit command permissions | `pwsh scripts/test-core.ps1 -p peer-spec-desktop the_capability_grants_exactly_the_declared_commands --lib`: 1 passed |
| TypeScript | From `desktop/`: `npm run typecheck`, `npm run lint` (ESLint and Prettier) passed; `npx vitest run`: 120 files, 586 tests passed |
| Static checks | Rustfmt check on the changed core/provider/command/binding Rust files; `node --check renderer/renderer.js`; `git diff --check` passed |

Shared-target package clean ran first; all Cargo calls clear `RUSTC_WRAPPER`. The dot-sourced
Windows build helper verified CEF/SQLite. The existing fake Codex binary was rebuilt after the
required clean (`cargo build --locked -p peer-spec-core --bin fake-codex`). Sandbox fixture
attempts failed because Public Documents lies outside the writable roots; elevated reruns
passed. Lint's sandbox attempt could not load the shared ESLint formatter; normal-user access
passed. npm/npx checks used the installed CLI entry points; no dependencies were installed.

## Compatibility and remaining coverage

No dependency, database schema or existing command shape changes. The batch command and DTO
are additive and require the matching desktop host. The removed renderer API had no callers in
either shipped interface. No real-provider or real-window/e2e scenarios are run in this cleanup;
the existing `creation-review` scenario covers live work and the committed reply. Next deliberate
GUI check: `node scripts/e2e/run.mjs creation-review` after a desktop/fake-provider build.
An abrupt process crash can lose the pending coalescing interval's observations; reported
completions and normal turn teardown flush retained evidence before terminal persistence.
