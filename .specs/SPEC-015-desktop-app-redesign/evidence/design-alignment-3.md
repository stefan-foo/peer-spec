# Design alignment 3 — 2026-10-12

Branch: `fix/SPEC-015-design-alignment-3`, from `c41d522`. Source of truth: the prototype
`desktop/design/v1-redesign/index.html` and proposal §5 and §6. The user's feedback on the running app
(screenshots of the navigator footer, title bar toggle, composer, model menu, Settings Advanced and two
editor references) is binding where it differs from the prototype; each such case is named below.

## Per item

| # | Item | Status | What and why |
|---|---|---|---|
| 1 | Navigator footer | Done | The footer is the branch, the changes dot and, right after them, a **Theme** menu (System, Light, Dark; the same saved preference as Settings › General › Theme). The Git chevron is gone. At the user's later request the review pass put the Settings gear back at the end of the row (Windows and Linux; macOS uses the app menu), as the prototype's `.nav-foot` draws it. **Deviation:** the prototype has no theme control; the user's feedback (theme next to the branch) was followed. The theme button shows the current choice: Phosphor's Desktop (System), Sun (Light) or Moon (Dark) (see the review pass below). |
| 2 | Discussions panel toggle | Done | A right-panel icon (Phosphor's sidebar glyph, mirrored) drawn **filled while the panel is open**, in the primary text colour, with no tinted button behind it. The navigator toggle uses the same treatment. The small amber count stays, because the prototype's toggle draws one (`.panel-toggle .count`, 9.5 px); it is the discussions that need you. The panel itself was already docked when pinned and floating when unpinned, as in the prototype; nothing changed there. |
| 3 | Content width | Done | A fourth line width, **Full width** (`ReaderMeasure::Full`, saved as `full`): no maximum, the column fills the window. The Reading row is now a pop-up (four labels do not fit the 240 px segmented column). The reading column's padding already is the prototype's `.doc` padding (36 / 56 / 120 / 40 px), so it was not changed. `setPresentation` keeps its string argument; the Tauri shim maps `full` to `100%` (`tauri.js`, `tauri.html`), the protocol text and `renderer/protocol.json` were regenerated, and the macOS renderer is untouched (its web view never receives `setPresentation`; `ReaderMeasure` is not in the FFI). Home and project pages were already a centred fluid column of 640–1040 px; they now use the prototype's page padding (32 / 36 / 60 px). |
| 4 | Title bar search | Done, with a caveat | From a title bar of 1000 px the search field (260 px, shrinking to 120) is centred in the toolbar between the breadcrumb side and the tools side (three-column grid; the sides take equal room). Below 1000 px the parts flow as before, so REQ-088.4's order (search shortens first) still holds there. **Caveats:** (a) the field is centred in the toolbar, not over the whole window, because the Windows caption buttons (138 px) sit outside the toolbar; (b) in the wide layout a long specification name ends in an ellipsis before the search field shrinks. The old `@container content` rules in `TitleBar.css` (sharing group) queried a container that does not contain the title bar; the review pass retargeted them (below). |
| 5 | Model selectors | Done | The "Applies to this discussion…" footnote was already removed in alignment 2 (`ComposerOptions.tsx` has none); the screenshot predates it. The chip now shows the provider's display name and the capitalised level ("GPT-5.5 Codex · Medium"): the **name** ends in an ellipsis first and the **level and chevron never shrink**, with a minimum width of 7 rem. The control row no longer wraps, and the mode segments take their own width (not one equal width), so the chip aligns with Send and the mode control as in the prototype. The composer takes the prototype's padding (8 / 10 / 10 px). `xhigh` reads "Very high" in every picker (prototype `EFFORTS`; one `reasoningLabel` in `agentChoice.ts`). Home start, floating, thread and the Settings default rows share the label code. |
| 6 | Settings › Agent › Models | Done | **Choice:** an always-visible **Models** block, not a collapsed Advanced (an editor's language-model list is a table you see, and the section list and search already keep the page short). It has a search field and a table: show toggle, Name, Reasoning; reasoning levels are chips (shown = filled, hidden = muted); compact rows with a hover highlight (the pointer-only row selection was removed in the review pass); no explanatory paragraph. Refused toggles (last model, a model's last level) are drawn disabled and keep focus; the reason is a tooltip. The per-model visibility contract is unchanged. **Context size is omitted:** `AgentModel` carries no context size. **Eye glyph:** the toggle is Phosphor's Eye, and EyeSlash while the model is hidden (review pass). **Default models** is a table too (Used for, Model, Reasoning) with the same header, rows and pop-ups. |
| 7 | Settings overall | Done, with exceptions | A `SettingsSection` (heading, one muted line, content; (i) popover for longer text) now frames every section of every page, replacing the heading-plus-rule pattern; sections are 32 px apart, rows flush with hairlines. Kept on purpose: the About network disclosure (a privacy statement, already collapsed), two row descriptions in Reading, and status lines (storage retained-run counts, protection staleness, "No models loaded"), which report a state and are not explanations. The storage footnote "Specifications, discussions and saved history are kept." moved into the section's description. |
| 8 | Home | Done, with exceptions | Two columns from 1100 px of content (Needs you and Working | Shared with you and Continue, 1.35 : 1, 28 px gap; one column below); the start card follows `.startc` (radius 10, padding 10, hairline shadow); the project chooser is the prototype's bordered pill; the placeholders are the prototype's two examples (project pages name their project); lane gap 20 px. **Not done:** Continue's "read 40 %" progress (the reading record has no fraction the page may rely on: proposal NEW-1 needs DR-20); the empty line keeps "Nothing needs your attention" (the user's earlier wording) rather than the prototype's "Nothing needs you". |

## Specification text

The user confirmed the always-visible **Models** table. The review pass updated SPEC-015's own text,
keeping the IDs: REQ-094.2 lists Agent as provider, default models, models, edits and safety;
REQ-094.4 reads "Agent › Models SHALL list the provider's models, each with a show toggle and its
reasoning levels as chips, and SHALL choose which models and reasoning levels appear in pickers"
(the rest unchanged); SCN-303 is "Models shows only Astra at Low" and expects "Astra · Low"; design.md
says the Models table, not Advanced, exposes available models for recovery. Proposal §6.6 still says
the navigator footer gear stays as a shortcut; the user's feedback removed it.

## Compatibility

- **`presentation.json` with `reader_measure: "full"`** cannot be read by a build older than this one (the
  core refuses unknown variants). It is only written when the person chooses Full width. No schema or
  database change.
- **Shared renderer files:** only the Tauri host files changed (`renderer/hosts/tauri.js`,
  `tauri.html`) and the generated `renderer/protocol.json` text; macOS behaviour is unchanged.
- The **Advanced disclosure** no longer exists; the e2e scenarios were updated (`settings-page`,
  `toolbar`). The footer's **Settings** gear is back (review pass).
- **Generated bindings:** `desktop/src/generated/bindings.ts` was regenerated with
  `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1` (only `ReaderMeasure` changed).

## Review pass (merge of `feature/SPEC-015-desktop-redesign`, 2026-10-12)

Merge integrity:

- `renderer/protocol.json` and `desktop/src/generated/bindings.ts` were regenerated the documented way
  after the merge (`PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1` renderer_protocol,
  `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1` bindings); both came out byte-identical to the merged files.
- Semantic breakage fixed: the other side removed the `unselected` icon (Phosphor Circle) that the
  Models table used; the table now uses Eye and EyeSlash. No code uses the tokens or classes the other
  side removed; MenuButton's new `checkKind` and keyboard changes are compatible with the Theme menu.

Findings fixed:

- **Title bar, wide layout:** the end group (sharing, agent status, Discussions toggle) sat in a
  `minmax(0, 1fr)` column with `justify-content: flex-end`, so a shared specification's controls wider
  than half the bar overflowed leftwards over the search field. The end column is now
  `minmax(min-content, 1fr)`: the field moves off centre instead. Reasoned from the CSS: at a 900 px
  bar the flowing row applies unchanged (REQ-088.4 order); at 1000 px (toolbar about 830 px after the
  Windows caption buttons and padding) each side gets about 280 px and an idle end group needs about
  100 px, so the field is centred; at 1400 px likewise. Caveat kept: in the wide layout a long
  specification name ends in an ellipsis while the field keeps 260 px. `TitleBar.tsx` said 900 px; it
  says 1000 px now.
- **Sharing give-way rules:** the `@container content` rules in `TitleBar.css` were dead (the content
  column does not contain the title bar), so the documented narrowing of the sharing group
  (docs/features/collaboration.md) never happened. They now query the title bar's own `titlebar`
  container, whose width at the default window equals the 890 px the breakpoints were written for.
  Retargeted rather than removed, because removal would have left the "more" menu and the documented
  behaviour dead.
- **Models table:** a hidden model's reasoning chips (refused by the core because the model is
  hidden) said "Keep at least one reasoning level shown"; they now say "Show this model to choose its
  reasoning levels". The unreachable "This model cannot be shown" text is gone (the core always lets a
  hidden model be shown). A toggle that is saving now uses `aria-disabled`, not `disabled`, so keyboard
  focus stays on it. The pointer-only row selection (no keyboard equivalent, no action) was removed.
- **Default models table:** the failure notice inside a `role="row"` is now a `role="cell"` spanning
  the three columns.
- **Footer and buttons (user requests):** the Settings gear is back after the Theme menu; both are
  borderless 28 px toolbar items (prototype `.ib`). Icon buttons are borderless everywhere through the
  shared component: `IconButton` defaults to borderless and no longer accepts the bordered or
  destructive variants; borderless and toolbar buttons use the prototype's `--hover` fill
  (`--surface-hover`) on hover, `--surface-selected` while pressed, and a toggle that is on takes the
  accent on `--color-accent-soft`; an icon-only borderless button draws its glyph in secondary text.
  Focus rings are unchanged. The one icon button that was bordered by choice (Remove location) is
  borderless; the three that were bordered by default (the question form's Retry save, Full review's
  Zoom out and Zoom in) follow the new default. Kept on purpose: the title bar's navigator and Discussions toggles
  still draw a filled glyph with no tint when on (item 2, the user's earlier choice), and Home's
  project chooser keeps the prototype's bordered `.chip`.

Checked, no change needed: the Theme menu and Settings › General › Theme call the same
`AppearanceModel.setPreference` (now covered by `ThemeMenu.test.ts`); refused toggles follow the
core's `can_toggle`; Full width's older-build refusal is documented in `preferences.rs`, the bindings
and the settings doc; reduced motion is unaffected (no new transitions).

Simplified: dead `settings-lead`, `settings-note`, `settings-rule` and `settings-subheading` rules (the
section pattern replaced them); the `appearance` icon meaning and the vendored Palette glyph (unused once
the Theme menu shows its choice); the row-selection state and CSS.

Icons: Phosphor Eye, EyeSlash, Sun and Moon (regular and fill) copied unmodified from the approved
`@phosphor-icons/react` 2.1.10 tarball already in the local npm cache (same version and integrity as
the existing glyphs; nothing downloaded or installed); System uses the vendored Desktop glyph, so
Monitor was not added. 55 glyphs now (DESIGN.md and `supply-chain/approvals.toml` updated).

Validation of the review pass (Windows, `RUSTC_WRAPPER=""`,
`CARGO_TARGET_DIR=%LOCALAPPDATA%\peerspec-target-015b`, after `cargo clean -p peer-spec-core -p
peer-spec-ffi -p peer-spec-desktop`; `CEF_PATH` from `cef_fetch.py verify`):

- `pwsh scripts/test-core.ps1 -p peer-spec-core -- renderer_protocol layout_and_reading_preferences
  panel_widths_clamp_on_load specification_auto_accept`: 21 passed (13 renderer_protocol, the two
  preference tests, six specification_auto_accept).
- `pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings`: 2 passed (with and without the update
  variable).
- In `desktop/`: `tsc --noEmit`, ESLint, `prettier --check .`, Vitest 127 files, 630 tests passed.
- `node --check` on `settings-page.scenario.mjs` (now opens Settings with the footer gear and expects
  focus back on it) and `toolbar.scenario.mjs`.

## Validation (first pass)

Run (Windows, `RUSTC_WRAPPER=""`, `CARGO_TARGET_DIR=%LOCALAPPDATA%\peerspec-target-015b`):

- `pwsh scripts/test-core.ps1 -p peer-spec-core renderer_protocol` (12 passed), run once with
  `PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1` to regenerate `renderer/protocol.json`, then again to verify it.
- `pwsh scripts/test-core.ps1 -p peer-spec-core layout_and_reading_preferences` (passed; the round trip
  now saves `full`).
- `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1 cargo test --locked -p peer-spec-desktop bindings` (passed).
- In `desktop/`, with the project binaries called directly: `tsc --noEmit -p tsconfig.json`, ESLint on
  the whole project, `prettier --check .`, and the whole Vitest run (125 files, 619 tests).
- `node --check` on `scripts/e2e/scenarios/toolbar.scenario.mjs` and `settings-page.scenario.mjs`.
  Their selectors were updated (flattened title bar groups and a centred-search assertion at 1500 px; the
  Models table; the Theme button as focus anchor; "Astra · Low").
- A throwaway browser harness (removed) rendered the real Settings sections, both tables, the title bar
  CSS and a 340 px composer row in the dark theme: the tables read as designed, the wide title bar
  centred the 260 px search field exactly, and the chip kept its full level beside a truncated name.

Not run:

- The real window: `pwsh scripts/run-desktop.ps1 -BuildOnly`, then
  `node scripts/e2e/run.mjs toolbar settings-page settings navigator home discussions-panel`.
  Also unverified on screen: the borderless icon buttons in both themes, the footer gear and Theme
  button, and a shared specification's title bar at 900 to 1400 px. Light theme, the
  filled panel glyph in the title bar, the footer with a long branch name, the 1100 px Home columns and
  the Full width column in a wide window are unverified on screen.
- `./scripts/test-core.sh -p peer-spec-ffi` (macOS only; the FFI does not expose `ReaderMeasure`).
