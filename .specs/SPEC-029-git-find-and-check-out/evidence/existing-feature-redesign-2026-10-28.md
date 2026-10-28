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
