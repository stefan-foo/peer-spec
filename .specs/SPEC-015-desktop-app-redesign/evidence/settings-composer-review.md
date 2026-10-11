# Settings and composer review fixes — 2026-10-11

Reviewed `git diff 8cbd9cd..e0de801` against proposal §6.6/§6.7 and the prototype.
Scope remains desktop React/TypeScript; no Rust contracts, preferences or dependencies changed.

## Findings

1. **Issue 1 — Hidden sole reasoning level (fixed).** A saved level hidden by Advanced could
   leave one shown model/level with no model or reasoning action that selects it. The menu now
   offers the shown level when the saved level is absent. It never reintroduces hidden choices.
2. **Issue 2 — Dirty Settings search (fixed).** No search results unmounted the entire draft
   registry subtree, losing dirty pages. Dirty pages now remain mounted even with no results.
   A failed Save clears the filter and reveals the failed page.
3. **Issue 3 — Focus restoration order (fixed).** Capture the workspace focus before setting
   siblings inert, since Chromium can blur inert controls. Release inertness before restoring
   focus. A single effect owns both lifecycles. The real-window scenario now checks Back focus.
4. **Issue 4 — Pending navigator hover (fixed).** Opening Settings cancels a pending edge-hover
   timer, preventing it from changing navigator state behind the inert page.
5. **Issue 5 — Crowded composer row (fixed).** Restore wrapping for controls that cannot fit a
   narrow composer, including running/refinement controls. Ordinary rows still fit on one line.
6. **Issue 6 — Escape on closed menu buttons (fixed).** A closed Settings menu button stopped
   Escape from reaching the page after its menu was dismissed. The shared MenuButton now lets
   Escape reach the enclosing view; its open menu still consumes Escape to dismiss itself.
7. **Issue 7 — Theme search (fixed).** Search listed General for Appearance/Light/Dark but hid
   its Theme row. The row now matches its setting name and visible choices; System also finds it.

## Simplifications and coverage

- Removed unused Settings navigation icon data and the old appearance-card CSS.
- Removed inline model explanations, the description prop/CSS and the table-layout switch on
  SettingsRow. The ordinary form rows share the existing grid inside a labelled default-model
  group; explanations remain behind info buttons.
- Reused the existing capitalization function, removed the duplicate reasoning array alias and
  skipped building unused actions in Comment mode.
- Replaced the fake `.settings-view` command test with the actual Settings page, covering keyboard,
  host-menu and interface command suspension and release. Added draft/no-results, failed Save,
  menu Escape and hidden sole-level regressions. Model-control tests reset state per test.
- Added coverage for no compatible visible choices, empty discovery, and restoring a hidden model
  only after showing a compatible level. Existing explicit fallback behaviour is preserved.
- Segmented-control grid and E2E selectors match current markup; no selector correction needed.

## Deferred decisions and validation

**Risk 1 — Pending preference decision (unchanged).** "Same as Discussions" inheritance and
per-model reasoning visibility remain pending as requested. Global reasoning checkboxes and the
copy-default button retain their current semantics.

Subsequently resolved by the user's Decisions A and B; see
[model-contract evidence](settings-model-contracts.md). The preceding review describes the earlier pass.

Validation ran through the existing project binaries in the dependency junction; nothing was
installed. Final results:

- TypeScript passed: in `desktop/`, `node node_modules/typescript/bin/tsc --noEmit -p tsconfig.json`.
- ESLint passed across `desktop/`: `node node_modules/eslint/bin/eslint.js .`. After the final
  test/search edits, their scoped ESLint checks passed too.
- Prettier passed across `desktop/`: `node node_modules/prettier/bin/prettier.cjs --check .`.
  The final changed files passed their scoped checks too.
- Vitest passed **30 files / 151 tests** after the final edits:
  `node node_modules/vitest/vitest.mjs run src/features/settings src/features/composer src/app/appCommands.test.ts src/components/SegmentedControl.test.ts src/components/MenuButton.test.ts --configLoader runner --cache=false`.
  The initial runs exposed fixture/type/lint problems and the closed-menu Escape regression;
  those were corrected before this successful run. The menu test also accounts for the existing
  focus-tooltip Escape dismissal before the enclosing Settings page closes.
- `node --check scripts/e2e/scenarios/settings-page.scenario.mjs` and `git diff --check` passed.
- No Rust build or real-window suite ran, as requested. Unit tests do not prove native focus,
  inertness or visual layout. Verify focus/inert behaviour, hover cancellation and crowded
  composer layouts at 1200×800 and 1440×900 in light/dark with:

```powershell
pwsh scripts/run-desktop.ps1 -BuildOnly
node scripts/e2e/run.mjs settings-page settings comment-anywhere toolbar appearance
```
