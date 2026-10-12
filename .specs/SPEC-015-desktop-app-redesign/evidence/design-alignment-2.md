# Design alignment 2 — 2026-10-11

Branch: `fix/SPEC-015-design-alignment`, from `c553e7e`. Source of truth: the prototype
`desktop/design/v1-redesign/index.html` and proposal §5–§7. Codex started the pass. Claude reviewed
its diff, kept what matched, fixed what did not, and finished the work.

## Decisions applied

- **Title bar order follows the prototype.** The navigator toggle comes first, then the app ⋯ menu.
  This reverses "app menu at the far left" from the first alignment pass. The e2e scenarios and
  `docs/features/settings-and-storage.md` were updated.
- **Agent work popover groups.** "Needs you · N" now holds questions and reviews together, followed
  by "Working · N". **Done today is not built.** The inbox reads give no completion time, so
  "today" cannot be derived without inventing rules in TypeScript. **Replies** stays in its place.
- **Icons.** Phosphor bold geometry is not installed, and vendoring more glyphs was not approved.
  `Icon` approximates the bold weight with an 8-unit, round-joined `currentColor` outline on the
  256 grid. `panel` and `back` are mirrored glyphs.
- **Per-specification "Auto-accept edits"** (commit `546a2ae`, made independent in the review
  pass below):
  - The override is its own nullable column, `editing_specs.automatically_apply_edits` (schema 27,
    `scheduling::upgrade_to_27`, inside the store's transactional upgrade).
    `EditingOptions` does not carry it, so setting or clearing it never pins the specification's
    other options.
  - The core resolves the effective value when an edit request is admitted
    (`scheduling::automatically_apply_edits`, used by `agent/capture.rs`), in this order:
    discussion composer choice, then specification, then app default.
  - `EditingActivity` exposes `automatically_apply_edits` (effective) and
    `automatically_apply_edits_override`. The command is
    `save_specification_automatic_edit_approval` (core, FFI and Tauri, revision-guarded).
  - Tauri bindings were regenerated with `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1`.
  - The Discussions panel ⋯ menu shows a switch row: "App default: on/off" or "Overrides the app
    default", plus "Use app default".

## Findings

| # | Area | Status | Notes |
|---|---|---|---|
| 1 | Menus | Fixed | 260–360 px, radius 10, neutral hover, check at the end, header, second-line, destructive and inline-control kinds. Up and Down reach an inline control (test added). |
| 2 | Buttons | Fixed | 24 px, radius 6, `--line` border, raised fill, weight 500, no shadow. Pressed toolbar toggles use the accent glyph on `--acc-soft`. The navigator toggle exposes `aria-pressed`. |
| 3 | Review bar, undo, change blocks | Partly | Floating pill: "Change N of M" with "k left · file", previous and next, Reject R, Accept A, Accept all, and Reject all in ⋯. The undo toast is built. Change blocks are ring cards (`renderer/reader.css`, shared with macOS). **Not done:** prose-level del/ins spans, because the core gives line diffs. The label reads "Agent · suggested change" because the proposal summary has no discussion title. |
| 4 | Question form | Fixed | Bordered attention card, "n of m" in the header, numbered option rows without radios, and a numbered "Something else…" row (its key now works). Previous is on the left, Next on the right. Choosing an option no longer advances by itself. |
| 5 | Selection colour, rows | Fixed | Neutral selected fill everywhere; selected navigator rows use weight 500. "Show N more" is a tertiary row. |
| 6 | Navigator header | Fixed | The "Projects" heading opens the projects menu, and the pin sits in the navigator header. The Home row is inside the scroll area. No action became unreachable: the old ⋯ "Project actions" menu is now the heading menu. |
| 7 | "Navigator" wording | Fixed | Toggle, Pin and Unpin, the aria "Navigator" label, the palette label, and two dialog texts. |
| 8 | Title bar | Fixed | Order and panel icon. The tooltip reads "Agent work: N need you, M running · Ctrl+Shift+A". The search field is `flex: 0 1 260px`, radius 7, gap 6. **Shortcut move:** Edit history was Ctrl+Shift+A and is now Ctrl+Shift+N. |
| 9 | Specification switcher | Partly | Two-line rows (last activity plus mark counts), project and recent section headers, and the placeholder "Switch specification…" with a Ctrl+P key cap. **Not done:** footer "Reveal in Explorer" and "Copy path". No specification-level reveal command exists, and copying has no failure surface there. The footer keeps Open project page, Add specification… and Refresh project. |
| 10 | Document bar | Fixed | Blue 5 px change dot 6 px after the label. One sliding indicator (120 ms; jumps under reduced motion). README quick tab. "More" pop-up. Zoom shown as a tertiary "100%" value; the zoom steps stay in the View menu and on Ctrl+/−. View menu gains Find in document. Outline is not built, so it is not listed. |
| 11 | Reading column | Fixed | Padding `36px 56px 120px 40px`, `p, li` margin 10, list indents 20/22, inline code 13 px on a 7% fill, monospace stack. These styles are Tauri-only (`renderer/hosts/tauri.html`). |
| 12 | Agent work lines | Fixed | "Worked for 41 s · 2 files · 1 search · 1 edit". "Working · 0:05" while active. Rail with a verb column, live shimmer, 160 ms step-in, reduced motion. No renderer protocol change: this is host markup. |
| 13 | "Agent", not "Codex" | Fixed | Who-line "Agent" with "for owner · model · time". Another person's agent reads "Agent · X's agent". |
| 14 | Floating comment composer | Partly | Placeholder "Comment, or ask the agent about this {word, selection, block, diagram}…". **Not done:** element-level names (paragraph, heading, list item, cell, code block, quote) need a target-kind field in the renderer protocol. |
| 15 | Model chip menu | Fixed | "Model" header with a checked list (only when more than one model is shown), "Reasoning" header with inline segments, no footnote. The visibility settings are respected (tests updated). |
| 16 | Panel ⋯ menu, thread bar, F6 | Fixed | Header, prototype labels and second lines, Auto-accept edits, Resolve all…, Edit history…. Expand is an icon button with Ctrl+Shift+Enter. F6/Shift+F6 cycle navigator → document bar → document → panel → title bar (test added). The Expand glyph is ArrowSquareOut because ArrowsOut is not vendored. |
| 17 | Settings › Reading, combos | Fixed | Segmented font, stepper, preview. Combos use the themed native `<select>` (28 px `.combo` look) everywhere. Codex's custom menu replacement was reverted to keep native keyboard and screen-reader behaviour. The (i) buttons are kept. |
| 18 | Home | Fixed | Subtitle "N need you · M working". Working rows show elapsed time and the live activity ("reading storage.rs"). |
| 19 | Agent work popover | Partly | 420 px, "Agent work", muted "all projects", close button, and the groups above. **Not done:** Done today and the prototype footer (concurrency limit, notifications), for which there is no core data. |
| 20 | Icons | Partly | See Decisions. `more` and the panel glyph are fixed. The bold weight is approximated with a stroke, not true bold geometry. |
| 21 | Command palette | Fixed | Decorative row icons removed; neutral selection. |
| 22 | Layout | Fixed | Overlay navigator radius `0 10px 10px 0`. Floating panel has radius 10, 4 px under the title bar, 8 px right and bottom. The user authorized core maxima of 360/520 on 2026-10-12. Wider saved widths are reduced on load; widths below the minimum remain invalid. See the width-limit commit and focused load/save tests. |
| 23 | Loading and empty states | Fixed | LoadingStatus appears after 300 ms. A 2 px progress line runs under the document bar after 300 ms (static under reduced motion). The empty list reads "No discussions yet". |
| 24 | Stop, About | Fixed | A labelled "Stop" button sits beside Send while running. "Network activity" is collapsed under "What Peer Spec connects to". |

## Compatibility

- **Schema 27.** Older builds refuse an upgraded store as newer, unmodified. Legacy rows have
  no override and follow the app default. The earlier alignment commits stored approval inside
  `EditingOptions` JSON, including null in app defaults. The transactional upgrade moves that
  specification value into the independent column and removes the obsolete JSON field from
  specification options and app defaults. All other choices are preserved; malformed approval
  refuses the upgrade without changes. An earlier explicitly saved options snapshot stays explicit:
  its prior authoring intent cannot be inferred. No file format or source history changes.
- **Shared change-block style.** The restyled change block in `renderer/reader.css` also applies in
  the macOS app.
- **Shortcut moves.** Agent work is Ctrl+Shift+A and Edit history is Ctrl+Shift+N, in both the
  native View menu and the palette. Their handlers remain shared with the keyboard routes.
- **Renderer protocol.** Additive `cycleFocus` message with generation and boolean `backward`:
  Tauri's iframe forwards F6/Shift+F6 to the shell. Older validators reject this message. The app
  packages its matching protocol, validator and shim together; macOS does not send it.
- **Widths.** Same presentation JSON fields and database schema. Load clamps only above the new
  maxima (navigator 360, panel 520); save continues to validate both bounds. Load never rewrites
  the file. A subsequent preference save persists the reduced widths.

## Correctness review — 2026-10-12

Reviewed `c553e7e..HEAD` and the interrupted reviewer's uncommitted edits. Kept the independent
core approval command, revision checks, UI/FFI mappings, native selects, keyboard selection priority,
mirrored glyph stylesheet, review button names and e2e stepper selectors. No dependencies installed.

1. **Issue 1 — Auto-accept inheritance (fixed).** Approval is independent of `EditingOptions`.
   Setting/clearing it does not pin mode/conflict handling or remove an explicit options snapshot.
   Focused tests cover app-default changes, admission capture, discussion precedence, stale
   revisions, reopen and independent options saves. A schema column is used because the existing
   options live in SQLite and revision-guarded writes must stay atomic; a separate file would split
   that transaction, while a JSON envelope would change the existing options representation.
2. **Issue 2 — Width limits (fixed).** Core 200..=360 / 300..=520, matching `windowLayout.ts`;
   load clamps wider saved values, preserves other choices and rejects below-minimum widths.
   The separate width increment covers 480/720, just-over-maximum and `u32::MAX` stored widths,
   read-only load, subsequent save, invalid minima and rejection of oversized new saves.
3. **Issue 3 — Menu focus (fixed).** Control-only model menus receive focus on their reasoning
   segment; horizontal arrows stay with the segments and vertical arrows navigate the menu.
   All-disabled menus receive focus so Escape stays local; ArrowDown opens the trigger.
   Auto-accept exposes its on/off state as a menu checkbox to assistive technology.
4. **Issue 4 — Renderer appearance (fixed).** Shared diff colours use the selected colour scheme
   rather than OS preference. Tauri prose spacing remains host-only. The shared diff stays a
   selectable line diff with native actions; no macOS layout or renderer targeting changes.
5. **Issue 5 — Accelerators (fixed).** Native View menu now lists Agent work and Show edit history
   with Ctrl+Shift+A / Ctrl+Shift+N. Keyboard and palette tests guard routing and collisions.
6. **Issue 6 — Earlier alignment stores (fixed).** Schema 26 JSON approval (null/false/true) migrates
   without losing options. Tests cover real prior-schema upgrade, invalid data refusal, column/data
   rollback and the older-version gate.
7. **Issue 7 — F6 inside the iframe (fixed).** Generation-checked Tauri messages ask the shell to
   cycle focus; iframe keys do not bubble. Tests cover forwarding, modifiers, superseded generation
   and document/panel focus order. The shell remains the owner of region order.

**Simplifications.** Removed stale question navigation, palette icons, back-glyph wrappers,
slider styles, duplicated border radius and hover token. Removed the unused Circle glyph,
appearance-sample tokens, obsolete sidebar/inspector metrics, unused prose/elevation/motion aliases
and unused diff/anchor tokens from the desktop theme; renderer tokens stay with their owner.
Reduced-motion work steps retain readable text without animation. Updated the design guide.

**Not fixed / not implemented.** The original partial findings 3, 9, 14, 19 and 20 remain for the
reasons in the table: no prose-level diffs, missing target kinds, no completion-time data, missing
switcher actions/failure surface, and no approved bold glyph input. The NOT-approved items remain
untouched: pin authors, message mode/place labels, blue cursor/CSP changes, vendored icons and
removal of Settings info buttons. Real-window and macOS verification remain pending.

## Earlier validation report (before this review)

Passed:

- **Core:** focused `cargo test --locked -p peer-spec-core` runs. They used the environment from
  `scripts/windows-build-environment.ps1`, with `RUSTC_WRAPPER=""` and
  `CARGO_TARGET_DIR=%LOCALAPPDATA%\peerspec-target-015core`.
  - Filter `specification_auto_accept` ran
    `specification_auto_accept_overrides_inherits_and_captures_effective_approval` and
    `specification_auto_accept_persists_and_legacy_options_follow_default`. Together they cover
    override, inherit, captured effective approval, persistence round-trip and legacy JSON.
  - Filter `automatic_edit_approval` ran the existing
    `automatic_edit_approval_is_frozen_at_admission_and_informs_provider_context`.
- **Desktop crate:** the `peer-spec-desktop` `bindings` tests and
  `editing_options_use_the_core_wire_format`.
- **Desktop app (`desktop/`):** `npx tsc --noEmit -p tsconfig.json`, `npx eslint .`,
  `npx prettier --check .`, and `npx vitest run` (125 files, 615 tests).
- **E2e scripts:** `node --check` on `toolbar`, `discussions-panel` and `fixture-project`.

Not run (real window): `pwsh scripts/run-desktop.ps1 -BuildOnly`, then
`node scripts/e2e/run.mjs toolbar navigator discussions-panel review home settings-page agent-providers`.
Visual fidelity, the sliding indicator, the review pill placement, the progress line and dark mode
are unverified on screen. The `peer-spec-ffi` mapping was not compiled, because it only builds on
macOS: `./scripts/test-core.sh -p peer-spec-ffi`.

## Final review validation — 2026-10-12 (Windows)

All Rust tests used `pwsh scripts/test-core.ps1`, `RUSTC_WRAPPER=""` and
`CARGO_TARGET_DIR=%LOCALAPPDATA%\peerspec-target-015core`. Before the first build:
`cargo clean -p peer-spec-core -p peer-spec-ffi -p peer-spec-desktop`.

Passed (expected test names confirmed):

- `pwsh scripts/test-core.ps1 -p peer-spec-core specification_auto_accept --lib` — six tests:
  `specification_auto_accept_overrides_inherits_and_captures_effective_approval`,
  `specification_auto_accept_persists_and_legacy_rows_follow_default`,
  `specification_auto_accept_schema_26_upgrade_preserves_options_and_follows_default`,
  `specification_auto_accept_upgrade_rolls_back_column_data_and_version_on_failure`,
  `specification_auto_accept_upgrade_moves_alignment_json_approval_without_losing_options`,
  `specification_auto_accept_upgrade_refuses_invalid_json_approval_unmodified`.
- `pwsh scripts/test-core.ps1 -p peer-spec-core automatic_edit_approval --lib` —
  `automatic_edit_approval_is_frozen_at_admission_and_informs_provider_context`.
- `pwsh scripts/test-core.ps1 -p peer-spec-core panel_widths_clamp_on_load --lib` —
  `panel_widths_clamp_on_load_and_reject_below_minimum`.
- `pwsh scripts/test-core.ps1 -p peer-spec-core layout_and_reading_preferences --lib` —
  `layout_and_reading_preferences_default_round_trip_and_reject_out_of_range_values`.
- `PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1` with
  `pwsh scripts/test-core.ps1 -p peer-spec-core renderer_protocol --lib` — regenerated protocol,
  thirteen tests passed, including `focus_cycling_requires_a_boolean_direction_and_current_generation`.
- `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1` with
  `pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings --lib` — regenerated bindings, two tests.
  `pwsh scripts/test-core.ps1 -p peer-spec-desktop editing_options_use_the_core_wire_format --lib`
  — one test. CEF used the existing prepared cache (`CEF_PATH=%LOCALAPPDATA%\peerspec-cef`).
- In `desktop/`: `node node_modules/typescript/bin/tsc --noEmit -p tsconfig.json`,
  `node node_modules/eslint/bin/eslint.js .`,
  `node node_modules/prettier/bin/prettier.cjs --check .`.
- `node node_modules/vitest/vitest.mjs run --configLoader native --no-cache` — 126 files, 623 tests.
  After the last all-disabled menu fix: the same command with `src/components/MenuButton.test.ts`
  — thirteen tests; focused ESLint and full typecheck passed again. The corrected keyboard-fixture
  constructor was also rechecked with its focused test (one passed).
- `node --check` for `renderer/hosts/tauri.js` and the e2e scenarios `fixture-project.mjs`,
  `settings-page.scenario.mjs`, `toolbar.scenario.mjs`, `discussions-panel.scenario.mjs`.
- `cargo fmt --all --check` and `git diff --check`.
- With regeneration disabled, the desktop `bindings` tests (two) and
  `renderer_protocol::tests::checked_in_protocol_matches_the_constants` (one) passed again,
  verifying the checked-in generated outputs.

The existing `desktop/node_modules` junction was kept throughout validation and then removed with
`cmd /c rmdir desktop\node_modules`. No npm install or changes to the main checkout were made.

Initial validation failures were resolved: capture fixtures needed permission to use the platform
temporary directory; Vite's default bundled config tried to write through the junction into the
main checkout, so native config loading and disabled test caching avoided that write; two test
fixtures needed lint corrections; CEF_PATH initially named the extracted tree rather than the
documented cache root. No source workaround or dependency installation was used.

Not run: a real app-window build/run or e2e scenarios. Next on Windows:
`pwsh scripts/run-desktop.ps1 -BuildOnly`, then
`node scripts/e2e/run.mjs toolbar navigator discussions-panel review home settings-page agent-providers`.
Check both themes and representative widths, menu/native accelerator focus, F6 from the document,
review pill/toast placement and reduced motion. Unit/static checks do not establish these UI properties.

Not run on this Windows host: the macOS FFI build and WebKit window checks. Next on an Apple Silicon
Mac: `./scripts/test-core.sh -p peer-spec-ffi`,
`CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh`, then `./scripts/test-native-reader.sh`.
Shared diff appearance and native source selection/actions remain visually unverified there.
