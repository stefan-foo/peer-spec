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
- **Per-specification "Auto-accept edits"** (commit `546a2ae`):
  - `EditingOptions.automatically_apply_edits: Option<bool>` is stored in the existing JSON
    `editing_specs.options`. There is no schema change.
  - The core resolves the effective value in `scheduling/state.rs` and `agent/capture.rs`, in this
    order: discussion composer choice, then specification, then app default.
  - `EditingActivity.automatically_apply_edits` exposes the effective value. App defaults reject an
    override.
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
| 22 | Layout | Partly | Overlay navigator radius `0 10px 10px 0`. Floating panel has radius 10, 4 px under the title bar, 8 px right and bottom. **Not done:** maximum widths 360 and 520. The core owns `NAVIGATOR_WIDTH` 200..=480 and `DISCUSSIONS_PANEL_WIDTH` 300..=720. Narrowing them would make saved preferences fail validation, which is a persistence decision. Codex's UI-only change was reverted. |
| 23 | Loading and empty states | Fixed | LoadingStatus appears after 300 ms. A 2 px progress line runs under the document bar after 300 ms (static under reduced motion). The empty list reads "No discussions yet". |
| 24 | Stop, About | Fixed | A labelled "Stop" button sits beside Send while running. "Network activity" is collapsed under "What Peer Spec connects to". |

## Compatibility

- **Older builds cannot read new option snapshots.** `EditingOptions` keeps
  `serde(deny_unknown_fields)`, and the new field is always serialized, as `null` when inherited.
  An older build reading `editing_specs.options` written by this build will reject it. Older
  snapshots without the field read as "follows the app default".
- **Setting an override pins the whole snapshot.** Setting the switch saves the displayed options
  snapshot. That specification then stops following later app changes to its mode and conflict
  defaults (`uses_app_default` becomes false). This is the existing per-specification options
  model.
- **Shared change-block style.** The restyled change block in `renderer/reader.css` also applies in
  the macOS app.
- **Shortcut moves.** Agent work is now Ctrl+Shift+A and Edit history is now Ctrl+Shift+N.
  Neither is in `menu.rs`.

## Validation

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
