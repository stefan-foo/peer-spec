# SPEC-029 tasks

Status: **In progress. T1 done (2026-10-24); T2–T10 not authorized.** Each task is one reviewable vertical increment; the user authorizes
them in order. Windows is the validation host. Commands (AGENTS.md): core `pwsh scripts/test-core.ps1 -p
peer-spec-core <filter>`; desktop from `desktop/`: `npm run typecheck`, `npx vitest run <paths>`; real window: `pwsh
scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs <scenario>`. macOS: core written best-effort, not
run. Run the narrowest check once after the final edit of a task.

| Task | Work | Requirements | Validation |
|---|---|---|---|
| T1 | **Core read facts.** `upstream`, `ahead`, `behind`, `last_fetch` on the snapshot; `upstream`, `committed_at` per branch; `repository_recent_branches` from the reflog. Host commands and bindings. | REQ-209.1, REQ-205.1, D11 | Core tests with `test_support/git.rs` and a local bare remote: ahead, behind, diverged, no upstream, never fetched, reflog parsing (switch from the command line, deleted branch, detached). **Done 2026-10-24, Windows:** `pwsh scripts/test-core.ps1 -p peer-spec-core repository` 73 passed (9 new in `repository::sync_tests`, incl. linked worktree and `origin/HEAD`); `peer-spec-desktop bindings` passed; `npm run typecheck`, `npx vitest run src/features/repositories src/features/collaboration` passed. Not run: macOS `./scripts/test-core.sh -p peer-spec-core repository`. No user-visible change, so no feature doc yet (T10). See `evidence/T1.md`. |
| T2 | **Core change times.** `PreviewSpecification.changed_at` from Git; `specification_change_times` for opened projects with the uncommitted raise and the non-Git fallback. | REQ-212.3 | Core tests: newest commit per folder, folder never committed, files all carrying checkout time, uncommitted edit raises time, 10,000-entry and 2,000-commit bounds. |
| T3 | **Core worktree deletion.** Plan with effects; stop agents, unlock, forced remove with bounded retry, typed `WorktreeInUse`, `prune_repository_worktree_record`, window-move notice for the current worktree. | REQ-211, ADR-001 | Core tests: clean, with changes, locked, with an agent running, the current worktree, a held file (a test process keeps a file open on Windows), missing folder, main refused, branch and discussions kept. |
| T4 | **Split the dialog and add the branch list model.** `RepositoryDialog.tsx` into `BranchesTab`, `WorktreesTab`, `CurrentCheckout`; `branchListModel.ts` (matcher, order, groups, badges, menu items), `exactTime`, `RouteLine`. No visible change yet except the route and caption in the header. | REQ-205, REQ-209.2–3, REQ-214.1 | Vitest for the model (matching, once-only remote, create row, badges, menu items per state) and for time formatting; existing repository tests still pass. |
| T5 | **Branch menu and Check out here.** `BranchMenu`, click/right-click/Space/Shift+F10 on rows, pre-check with `switch_carry`, `CheckoutBlockedDialog`, **Open its worktree**, **New branch…** form. | REQ-206, REQ-207, REQ-214.2 | Vitest for menu items and the pre-check mapping; e2e `repository`: free branch, held branch, in-the-way file, identical files. |
| T6 | **Footer popover.** `GitPopover` (route, Fetch, search, recent, New branch…, All branches and worktrees…); footer opens it. | REQ-204, REQ-205, REQ-209 | Vitest; e2e `repository` extended; screenshots at 1200 x 800 and 420 px, light and dark. |
| T7 | **Worktrees tab and deletion UI.** Search, state words, row menu, delete confirmation (S11), held-file dialog (S12), Remove record. | REQ-210, REQ-211 | Vitest for deletion plan mapping; e2e: delete a worktree with an open project and a running fake agent, the current worktree, a held file. |
| T8 | **Specification pickers in change-time order.** Worktree sheet and `VisibleSpecificationsDialog`, exact dates, search inside the order. | REQ-212, REQ-208 | Vitest for ordering (ties, missing times, saved paths unchanged); e2e: new worktree sheet and Visible specifications after opening a worktree. |
| T9 | **Command palette.** `git` group, the switch step and its preview. | REQ-213 | Vitest `paletteModel`; e2e: Ctrl+K `git`, switch step, Enter and Ctrl+Enter. |
| T10 | **Docs and review.** `docs/features/repositories.md` rewritten for version 1 (with each area's validation command), `README` index row, `/simplify` and `/code-review --fix` over the combined diff. | all | Doc build not needed; the full `repository` e2e scenario set passes; keyboard and screen-reader walk-through noted in `evidence/`. |

Order: T1, T2, T3 (core, any order, one lane at a time) then T4, T5, T6, T7, T8, T9, T10. T4 first among the
interface tasks because it splits the large file. Version 2 tasks are written when version 1 lands.

Not validated yet: T2–T10. When the work lands, record what ran, what did not and the exact commands
still to run, in this table's last column and in `evidence/`.

## Authorized existing-feature redesign (2026-10-28)

This increment implements the current Git navigation surfaces, rather than all remaining tasks:
footer popover with the existing T1 read facts and recents; shared branch matching/order/deduplication,
worktree-folder badges and row menus; existing checkout preflight feedback; Branches/Worktrees dialog,
new-branch source selection, existing worktree sheet and progress/cancellation; palette access to the
existing Git dialog. `BranchList`, `WorktreesTab`, `BranchPreview` and `RepositoryRoute` separate the
presentation while the dialog/popover share the same command owner.

The user explicitly retained deletion safeguards: **T3 and the destructive behavior of T7/REQ-211 are
not implemented**. No new Git command, schema or provider behavior is introduced. T2/T8 change-time
reads and picker ordering, and T9's separate palette switch step, remain unimplemented. Existing
visible-specification choices and their ordering are preserved. Version 2/SPEC-030 remains excluded.

Validation for this subset is recorded in `evidence/existing-feature-redesign-2026-10-28.md`.
