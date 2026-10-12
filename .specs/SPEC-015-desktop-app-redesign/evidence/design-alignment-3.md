# Design alignment 3 — 2026-10-12

Branch: `fix/SPEC-015-design-alignment-3`, from `c41d522`. Source of truth: the prototype
`desktop/design/v1-redesign/index.html` and proposal §5 and §6. The user's feedback on the running app
(screenshots of the navigator footer, title bar toggle, composer, model menu, Settings Advanced and two
editor references) is binding where it differs from the prototype; each such case is named below.

## Per item

| # | Item | Status | What and why |
|---|---|---|---|
| 1 | Navigator footer | Done | The footer is the branch, the changes dot and, right after them, a **Theme** menu (System, Light, Dark; the same saved preference as Settings › General › Theme). The Settings gear and the Git chevron are gone; Settings stays in the app menu, Ctrl+, and the palette. **Deviation:** the prototype footer actually draws a gear (a "Settings" button) at the far right and has no theme control. The user's feedback (theme next to the branch, no gear) was followed, not the prototype's markup. The theme menu uses the existing Palette glyph because Phosphor's Sun and Moon are not vendored (vendoring needs approval). |
| 2 | Discussions panel toggle | Done | A right-panel icon (Phosphor's sidebar glyph, mirrored) drawn **filled while the panel is open**, in the primary text colour, with no tinted button behind it. The navigator toggle uses the same treatment. The small amber count stays, because the prototype's toggle draws one (`.panel-toggle .count`, 9.5 px); it is the discussions that need you. The panel itself was already docked when pinned and floating when unpinned, as in the prototype; nothing changed there. |
| 3 | Content width | Done | A fourth line width, **Full width** (`ReaderMeasure::Full`, saved as `full`): no maximum, the column fills the window. The Reading row is now a pop-up (four labels do not fit the 240 px segmented column). The reading column's padding already is the prototype's `.doc` padding (36 / 56 / 120 / 40 px), so it was not changed. `setPresentation` keeps its string argument; the Tauri shim maps `full` to `100%` (`tauri.js`, `tauri.html`), the protocol text and `renderer/protocol.json` were regenerated, and the macOS renderer is untouched (its web view never receives `setPresentation`; `ReaderMeasure` is not in the FFI). Home and project pages were already a centred fluid column of 640–1040 px; they now use the prototype's page padding (32 / 36 / 60 px). |
| 4 | Title bar search | Done, with a caveat | From a title bar of 1000 px the search field (260 px, shrinking to 120) is centred in the toolbar between the breadcrumb side and the tools side (three-column grid; the sides take equal room). Below 1000 px the parts flow as before, so REQ-088.4's order (search shortens first) still holds there. **Caveats:** (a) the field is centred in the toolbar, not over the whole window, because the Windows caption buttons (138 px) sit outside the toolbar; (b) in the wide layout a long specification name ends in an ellipsis before the search field shrinks. The old `@container content` rules in `TitleBar.css` (sharing group) query a container that does not contain the title bar; they were left alone. |
| 5 | Model selectors | Done | The "Applies to this discussion…" footnote was already removed in alignment 2 (`ComposerOptions.tsx` has none); the screenshot predates it. The chip now shows the provider's display name and the capitalised level ("GPT-5.5 Codex · Medium"): the **name** ends in an ellipsis first and the **level and chevron never shrink**, with a minimum width of 7 rem. The control row no longer wraps, and the mode segments take their own width (not one equal width), so the chip aligns with Send and the mode control as in the prototype. The composer takes the prototype's padding (8 / 10 / 10 px). `xhigh` reads "Very high" in every picker (prototype `EFFORTS`; one `reasoningLabel` in `agentChoice.ts`). Home start, floating, thread and the Settings default rows share the label code. |
| 6 | Settings › Agent › Models | Done | **Choice:** an always-visible **Models** block, not a collapsed Advanced (an editor's language-model list is a table you see, and the section list and search already keep the page short). It has a search field and a table: show toggle, Name, Reasoning; reasoning levels are chips (shown = filled, hidden = muted); compact rows with hover and selected highlight; no explanatory paragraph. Refused toggles (last model, a model's last level) are drawn disabled and keep focus; the reason is a tooltip. The per-model visibility contract is unchanged. **Context size is omitted:** `AgentModel` carries no context size. **Eye glyph:** Phosphor's Eye is not vendored; the toggle uses the check-circle and circle glyphs, one line in `ModelVisibilitySettings.tsx` to swap. **Default models** is a table too (Used for, Model, Reasoning) with the same header, rows and pop-ups. |
| 7 | Settings overall | Done, with exceptions | A `SettingsSection` (heading, one muted line, content; (i) popover for longer text) now frames every section of every page, replacing the heading-plus-rule pattern; sections are 32 px apart, rows flush with hairlines. Kept on purpose: the About network disclosure (a privacy statement, already collapsed), two row descriptions in Reading, and status lines (storage retained-run counts, protection staleness, "No models loaded"), which report a state and are not explanations. The storage footnote "Specifications, discussions and saved history are kept." moved into the section's description. |
| 8 | Home | Done, with exceptions | Two columns from 1100 px of content (Needs you and Working | Shared with you and Continue, 1.35 : 1, 28 px gap; one column below); the start card follows `.startc` (radius 10, padding 10, hairline shadow); the project chooser is the prototype's bordered pill; the placeholders are the prototype's two examples (project pages name their project); lane gap 20 px. **Not done:** Continue's "read 40 %" progress (the reading record has no fraction the page may rely on: proposal NEW-1 needs DR-20); the empty line keeps "Nothing needs your attention" (the user's earlier wording) rather than the prototype's "Nothing needs you". |

## Specification text that now differs

REQ-094.4 and SCN-303 still say "Agent › Advanced, collapsed by default". The implementation is an
always-visible **Models** table (item 6, the user's choice of presentation). The requirement text was
not changed here; it needs the user's confirmation, and then an update to REQ-094.4 and SCN-303 in
SPEC-015's own files. Proposal §6.6 also says the navigator footer gear stays as a shortcut; the user's
feedback removed it.

## Compatibility

- **`presentation.json` with `reader_measure: "full"`** cannot be read by a build older than this one (the
  core refuses unknown variants). It is only written when the person chooses Full width. No schema or
  database change.
- **Shared renderer files:** only the Tauri host files changed (`renderer/hosts/tauri.js`,
  `tauri.html`) and the generated `renderer/protocol.json` text; macOS behaviour is unchanged.
- The **Settings footer button** and the **Advanced disclosure** no longer exist; the e2e scenarios were
  updated (`settings-page`, `toolbar`).
- **Generated bindings:** `desktop/src/generated/bindings.ts` was regenerated with
  `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1` (only `ReaderMeasure` changed).

## Validation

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
  `node scripts/e2e/run.mjs toolbar settings-page navigator home discussions-panel`. Light theme, the
  filled panel glyph in the title bar, the footer with a long branch name, the 1100 px Home columns and
  the Full width column in a wide window are unverified on screen.
- `./scripts/test-core.sh -p peer-spec-ffi` (macOS only; the FFI does not expose `ReaderMeasure`).
