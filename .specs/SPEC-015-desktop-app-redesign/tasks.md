# Implementation Tasks — SPEC-015 Desktop app redesign (V1)

## Status, scope and inputs

- Status: **Proposed worklist, 2026-10-11. Not authorized.** Inputs: [requirements](requirements.md), [design](design.md), [proposal](../../desktop/design/v1-redesign/proposal.md), [prototype](../../desktop/design/v1-redesign/index.html).
- Sizes: S (under half a day), M (about a day), L (two to three days), XL (split before starting).
- Each task ends with its focused checks and a capture of the real window at 1200×800 and 1440×900 in light and dark.
- Implementation started 2026-10-11 on branch `feature/SPEC-015-desktop-redesign` at the user's request. Working
  assumptions, pending the user's confirmation: the open questions take their proposed defaults where they lie inside
  this specification (Q1 retire the inline card, Q2 persist reading positions and recent specifications, Q4 Ctrl+B and
  Ctrl+Shift+F); Q3 is not built (G2); Q5–Q7 are outside this increment. T12 waits for SPEC-012's context and limit
  reads (not in the core yet); T13 waits for G3 (SPEC-009 P0–P6 not complete).

### Gates

- **G1 Requirements review.** Open. The user approves or changes the requirements and answers Q1–Q6.
- **G2 SPEC-009 amendment** for contributor auto-accept (Q3). Open; blocks only T13's auto-accept part.
- **G3 SPEC-009 P0–P6** delivered before T13.

### Validation commands (Windows host)

| Purpose | Command |
|---|---|
| Interface (in `desktop/`) | `npm run typecheck`, `npm run lint`, `npx vitest run` |
| Focused core tests | `pwsh scripts/test-core.ps1 -p peer-spec-core <filter>` |
| Renderer protocol regeneration | `PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1` with the renderer_protocol test |
| End-to-end on the real window | `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs <scenario>` |

### Design alignment pass (2026-10-11)

Focused follow-up on `fix/SPEC-015-design-alignment`: full-window Settings isolation/transition,
left-edge app menu, aligned form/model defaults, shared composer segments and filtered/plain-text
model chips. The user subsequently authorized per-model reasoning visibility and true inheritance
for Prompt refiner and Diagram repair. Validation and remaining real-window checks:
[Settings/composer alignment evidence](evidence/settings-composer-alignment.md).
Review fixes for `e0de801`, including draft preservation, focus ordering, hover cancellation and
hidden reasoning recovery: [review evidence](evidence/settings-composer-review.md).
The resolved preference contracts, typed upgrades, core ownership and focused validation:
[model-contract evidence](evidence/settings-model-contracts.md).
Design alignment 2 (2026-10-11):
- Covers the 24 audit findings against the prototype, with the user's decisions: the prototype's
  title bar order, the Agent work groups, the bold-weight icon approximation and a per-specification
  **Auto-accept edits** owned by the core (its own `editing_specs` column, schema 27, independent of
  the specification's options).
- The evidence note marks each finding as fixed, partly or not done, with reasons and compatibility
  notes: [design alignment 2](evidence/design-alignment-2.md).
- Not done:
  - "Done today"
  - the prototype's footer in the switcher and Agent work
  - element-level comment target names
  - prose-level change diffs
- Not run: the real-window scenarios.

Correctness review (2026-10-12) finishes the interrupted review edits and the newly authorized
360/520 width limits with core load clamping. Independent approval, schema-26 JSON migration,
menu/iframe focus, accelerators and simplifications are recorded in
[design alignment 2](evidence/design-alignment-2.md), including final validation and deferred checks.

After a review of the running app: the title bar reserves the agent status and panel-toggle slots so the search field
keeps its place across agent states and between Home and a specification (toolbar scenario asserts it); the needs-you
state is amber text and dot; navigator, breadcrumb, search field, document bar, Home/project page, Settings, the
Discussions panel and thread, the shared Composer (segmented mode, model chip, square Send), reader headings,
selection, comment composer and review bar follow the prototype more closely. User decisions kept over the prototype:
the scalable centred page column, single-column Home, "Nothing needs your attention", the accent tab underline and no
explanatory text. Validated: all 20 end-to-end scenarios pass on a clean rebuild
(`node scripts/e2e/run.mjs`), plus typecheck, lint and vitest. Not done: pin author initials (no author data in the interface), rendered-prose inline change
blocks, "Same as Discussions" model choice (the stored setting has no inheritance), a theme segmented control, and a
screenshot comparison by verification agents. Collaboration avatars can still move the search field on shared
specifications.

## Phase 0 — Foundations

- [ ] **T1 Tokens, type and contrast** (M). REQ-097.1–3. Tokens of proposal §5; remove raw colours, radii, z-index; 12 px caption; tooltip component.
- [ ] **T2 Layout preferences** (M). REQ-086.5, 087.5, 094.3 storage. New `PresentationPreferences` fields (DD-03) with core round-trip tests.
- [ ] **T3 FLIP panel motion** (M). REQ-097.4, DD-02. Navigator hide/show and pin/unpin; focus kept on a toggle.
- [ ] **T4 Discussions state split and anchors read** (L). REQ-098.1–2, DD-04.

## Phase 1 — Navigator and bars

- [ ] **T5 Navigator rows, ⋯ menu, collapse all** (M). REQ-087.
- [ ] **T6 Unpinned navigator and width priority** (M). REQ-086.2–3; scenario `navigator`.
- [ ] **T7 Title bar, switcher, document bar** (L). REQ-088.

## Phase 2 — Discussions and agents

- [ ] **T8 Discussions panel** (L). REQ-086.1, 086.4, 089; retire the Document | Discussions switch (and the inline card if Q1); scenario `discussions-panel`.
- [ ] **T9 Comment anywhere** (XL, split: renderer targeting; composer and pins). REQ-090, DD-05.
- [ ] **T10 Agent status and work steps** (L). REQ-091, DD-06.
  - Core hot-path cleanup: turn-owned coalesced evidence, batched conversation work reads, lean
    specification-mark counts, and removal of the unused marker-focus renderer API. Validation
    and compatibility notes: [core hot-path evidence](evidence/core-hot-paths.md).
  - Desktop interface increment: work-step IPC/bindings, reply/live work lines, NeedsInput-only counts, inline numbered questions and own-agent addressing. Scope, core data gaps and validation: [agent UI evidence](evidence/agent-ui.md). Real-window validation remains deferred.
  - Core: bounded provider-reported `RunWorkStep` / `RunWorkStepKind`, `run_work_steps(run_id)` (optional capture), stored in run snapshot JSON with `RunChanged` notices; no schema change. Observation timestamps require lifecycle reports; raw reasoning and tool/file output are excluded.
  - Integration: expose `run_work_steps` and its two types in Tauri; regenerate bindings there. Older builds can read runs but may discard this additive evidence on a run write; desktop/UI and real-provider validation remain deferred.
  - Core validation passed: `pwsh scripts/test-core.ps1 -p peer-spec-core <filter> --lib` for `work_steps`, `agent::providers::codex::session`, `agent::providers::claude::stream` and `agent::persistence`, using `peerspec-target-015core`. New tests cover reported metadata, raw-content exclusion, bounds, change notices, restart/stale-save preservation and turn ownership; formatting and diff checks passed.
- [x] **T11 Review triage keys** (S). REQ-092. Built: J/K and [/] traversal, A/R on the focused change, held decisions with Ctrl+Z undo (earlier increments). Design alignment 2 adds the floating review pill (Reject R, Accept A, Accept all, Reject all in ⋯) and the undo toast. Validated with vitest; real-window `review` scenario not run, see [design alignment 2](evidence/design-alignment-2.md).
- [ ] **T18 One session mode** (L). REQ-099, DD-10. Core: route Ask to the worker context in this mode with origin routing, queue removal before read, mode switch rules; interface: third mode in the ⋯ menu and Settings, row states, session strip. Focused core tests for ordering, routing and mode switching; scenario `one-session`.
  - Desktop interface increment: shared mode picker and app default, origin worker-run/question presentation, composer destination and queued receipt labels, SCN-305 fake-provider scenario. Discussions-row/strip integration belongs to the concurrent panel work; context reads remain gated on SPEC-012. See [agent UI evidence](evidence/agent-ui.md).
  - Core decision: reuse `SingleWorker` for One session, preserving wire/enum values and the database schema. Ask and Edit retain separate FIFO jobs with origin routing; `session_position` includes the active request.
  - Core validation passed: `pwsh scripts/test-core.ps1 -p peer-spec-core <filter> --lib` for `agent::scheduling` (68 passed, 2 ignored), `agent::submission` (6), `agent::composer` (15), `agent::turn_tests` (6), using `peerspec-target-015core`. Desktop build, bindings and real-provider/UI checks are deferred to integration.
- [x] **T12 Context meter** (M). REQ-095, DD-07, after SPEC-012's core reads exist.
  - Built 2026-10-12 with SPEC-012 T10 to T12 (see [that task list](../SPEC-012-session-context-provider-usage/tasks.md)): the pie beside the model chip of every agent composer of an existing discussion, the popover (used share, tokens of the window, model and report time, disabled Compact now, account limits with resets, Refresh limits), the One session strip's pie, and Settings › Agent › Usage limits. Validated in the real window with scenario `usage` plus `discussions-panel`, `one-session`, `settings-page` and `comment-anywhere` (the strip scenario changed: the strip's context menu moved into the ⋯ menu). Not validated: 1440x900 captures, Claude Code's states in a window.

## Phase 3 — Pages and sharing

- [ ] **T13 Sharing interface** (L). REQ-093, after G3; auto-accept part after G2.
- [x] **T14 Settings page** (L). REQ-094, DD-09; scenario `settings-page`. Built: full-window `SettingsView` (Back, search, five sections), Reading (font, size, line width, line spacing, live preview; applied to documents and messages through `setPresentation`, whose protocol gained `fontSize`, `measure`, `lineSpacing`), Agent > Advanced model visibility with picker filtering and plain text for one choice, Edits with the default mode including One session. Validated: `renderer_protocol` core test, `tsc`, ESLint, Prettier and vitest. Not run: the end-to-end scenarios `settings-page` and `settings` (the integrator runs them).
  - [x] Authorized model-contract increment: per-model reasoning toggles, core picker filtering and
    default fallback; Same as Discussions for refiner and diagram repair; typed legacy-file upgrades;
      regenerated Tauri bindings, focused tests and documentation. See the model-contract evidence.
  - [x] Adversarial review of `17fc26e`: preserve unavailable saved models, repair defaults on
      late/changed metadata, capture effective refiner settings at admission, return typed
      invalid-preference errors and render individual singleton choices as text. Review findings
      and validation are recorded in the model-contract evidence.
  - [ ] Rebuilt-window model-contract verification: `settings-page` and `settings`, including
    1200×800 / 1440×900 in light and dark. Unit checks do not prove visual layout or native focus.
- [ ] **T15 Home and project page** (M). REQ-096.
- [ ] **T16 Overview track** (M). REQ-097.5.
- [ ] **T17 Documentation and evidence** (M). Update `docs/features/*` and `desktop/DESIGN.md`; record what was and was not validated.
