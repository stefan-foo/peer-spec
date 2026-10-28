# Existing Git feature redesign — 2026-10-28

The user authorized presentation of existing Git capabilities, supporting reads/UI only as needed,
and explicitly retained existing worktree deletion safeguards. This is a subset of SPEC-029; it does
not complete T2–T10 or authorize SPEC-030.

Implemented: footer popover and full Git dialog share their command owner; route/upstream, counts and
exact fetch time use existing T1 facts; Recent uses the existing reflog read; consistent branch search,
ordering, local/remote deduplication, holding-worktree badges, row menus and keys; checkout preflight
uses existing `repository_branch_preview` and `repository_switch_carry`; cancellation of that read
prevents a later write; existing worktree sheet/selection and deletion refusals remain; the palette
can open the existing Git dialog. No Rust or serialized contract change.

Intentionally omitted: forced removal/agent stopping/unlocking/pruning, change-time ordering, a separate
palette switch step, and every SPEC-030 capability.

Validation in the isolated worktree:

- `cd desktop && npm run typecheck` — passed.
- `cd desktop && npx vitest run src/features/repositories src/features/palette src/features/projects/ProjectSidebar.test.ts` — 8 files, 44 tests passed after the final presentation extraction.
- After the last preflight Cancel/shortcut-label edit: `npm run typecheck` and
  `npx vitest run src/features/repositories/RepositoryDialog.test.ts` — passed (4 tests).
- Focused ESLint over repository sources, palette model and sidebar — passed.
- Prettier check over all touched TypeScript/CSS sources — passed.
- `node --check scripts/e2e/scenarios/repository.scenario.mjs` and `git diff --check` — passed.
- `scripts/e2e/scenarios/repository.scenario.mjs` now checks the footer popover, passive opening,
  Escape/focus and expansion before its existing repository/selection scenarios.

The real-window scenario is not run here: this is macOS and the app's CDP harness requires Windows CEF.
Still required on Windows: `pwsh scripts/run-desktop.ps1 -BuildOnly`, then
`node scripts/e2e/run.mjs repository visible-specifications`.
The integrating agent owns the final app build and native macOS visual checks; no visual property is
claimed from these DOM tests.

## Integrated verification

The combined composer, project-chat and Git increment was reviewed and simplified before native
verification. The simplify pass replaced nested hook-JSON mutation with direct construction,
removed a forwarding callback, and consolidated duplicate presentation rules. Historical creation
contracts and evidence remain supported. The old fresh-creation e2e scenario is replaced by
`project-direct-edits`; historical creation acceptance and revision remain covered by core tests.

- Node 24.19.0: 11 focused frontend files / 72 tests passed, including composer, repository,
  palette, sidebar and start-composer checks. After the native keyboard correction, 12 affected
  files / 83 tests passed, covering modal/menu/info/attachment behavior as well. The final long-label
  markup change was followed by the 8 repository-dialog tests, all passing.
- `npm run build` (including typecheck), focused ESLint/Prettier checks, scenario syntax checks and
  `git diff --check` passed. No dependency or generated binding change.
- `NODE_BIN=<Node 24 executable> ./scripts/run-desktop.sh --skip-frontend --build-only`, with Rust
  1.98.1 on PATH, built and verified the ad-hoc signed macOS bundle. Existing macOS-only unused-code
  warnings remain. The initial shell's Node 23 was rejected by the launcher; no installation was needed.
- Native system-WebKit checks used disposable project/data folders, a local remote, 16 linked
  worktrees plus the main checkout, and one locked worktree. Checks used 1200 x 800 in light and
  dark appearance and the larger native window in light appearance. Observed full **Your agent**
  in the 360-point dark floating panel, light pinned panel and expanded discussion in both themes;
  Git popover and dialog alignment; ahead/upstream route; branch search
  and Return checkout; worktree scrolling without overlapping rows; locked Delete disabled.
- Native checks exposed and repaired WebKit modal Escape handling and a clipped long branch-creation
  action. The rebuilt bundle confirmed expanded Git Escape with footer focus, nested worktree-sheet
  Escape without closing its parent, then parent Escape, and the fully readable wrapped action.
  The shared modal fix preserves attachment Left/Right navigation and menu Escape ownership.

Root-chat core verification: the broad selected run had 238 passes, 27 failures and 9 deliberate
ignores. Its 12 Claude failures exactly reproduced unchanged Rust code (baseline Claude module:
70 passes, 12 failures, 2 ignores); the other 15 were fake OpenCode server listeners blocked by the
executor sandbox, and passed with local-listener access (34 passes, 1 deliberate ignore). Final
Codex/capture/project/repository checks passed 57 tests with 3 deliberate ignores; after simplify,
the 3 focused Claude hook regressions passed. These include direct create/edit/delete, folder-derived
names, retained project ownership, selected-project boundaries and concurrent specification deletion
without losing its proposal or resurrecting source. Real model calls were not run.

Windows e2e remains pending by agreement. On Windows, build the app and current fake-provider
prerequisites, then run:

```powershell
pwsh scripts/test-core.ps1 -p peer-spec-core project_run_tests
pwsh scripts/run-desktop.ps1 -BuildOnly
node scripts/e2e/run.mjs repository visible-specifications composer-recipient project-direct-edits
```

Not verified here: Windows/Linux windows, real provider/model calls, VoiceOver walkthrough,
or long recipient/model content in the native composer (no model configured in the disposable store).

## Review corrections

The footer now routes close requests to the mounted command owner: during checkout reads it cancels
the pending continuation, and during Git it requests cancellation while keeping the controls visible.
Unexpected removal invalidates checkout reads and asks the existing operation hook to cancel an
in-flight Git command. The worktree sheet's focus/blur does not dismiss its parent popover. Explicitly
closing an expanded browser restores the original footer anchor after removal.

Remote deduplication uses a local branch's known configured upstream only; same-named branches on
another remote remain searchable and usable.

Validation after these corrections: `npm run typecheck` passed; focused Vitest
`src/features/repositories/RepositoryDialog.test.ts`, `useRepositoryOperation.test.ts` and
`branchListModel.test.ts` passed (3 files, 14 tests); focused ESLint passed. The repository e2e now also
checks footer focus after closing the expanded browser; `node --check` passed, but the real Windows
scenario remains unrun on this Mac.
