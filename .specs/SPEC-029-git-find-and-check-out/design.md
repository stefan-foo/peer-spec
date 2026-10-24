# SPEC-029 design notes

Status: **Draft (2026-10-24).** [Requirements](requirements.md) decide behaviour; this file records where the work
lives, the shapes it proposes and the facts that bound it. The visual reference is the version-2-inclusive
[design document](../../desktop/design/git-final-2026-10-24.md), whose D-numbers are cited as `design D‹n›`.

## Visual reference (version 1 frames)

| Frame | Shows |
|---|---|
| B1, B2, D2 | Footer popover: route, Fetch, search, recent branches, the branch menu, branch-only search with worktree badges, dark. |
| B3, B4 | Palette Git actions, **Switch branch…** step with preview (version 1 keeps only the route and the specifications in the preview, not the Commits table). |
| C1, C2 | Git dialog: Branches, Worktrees with the row menu. |
| S9 is not used (it belongs to push); S11, S12 | Delete worktree confirmation, files held by another program. |
| S13 | Check out here with changes in the way (version 1 offers Check out in new worktree and Cancel). |
| K1 | Keyboard and accessibility map (the commit and diff rows are version 2). |

Frames A*, C3, C4, S1–S5, S7–S10 and D1 are version 2.

## Where the work lives

| Area | Location | Change |
|---|---|---|
| Core snapshot | `crates/peer-spec-core/src/repository.rs` (`RepositorySnapshot`, `RepositoryBranch`, `inspect`), `repository/checkout.rs` | Add `upstream`, `ahead`, `behind`, `last_fetch` (snapshot) and per-branch `upstream`, `committed_at` (REQ-209, REQ-205). Passive, from refs already read; no extra process per branch. |
| Core recent branches | `repository.rs` | New `repository_recent_branches(project_id, limit)` from the HEAD reflog (D11). |
| Core change times | `repository.rs` (`branch_specifications`), new `repository/change_times.rs` | `RepositoryBranchPreview` carries each specification with `changed_at`; new `specification_change_times(project_id, relative_paths)` for opened projects (REQ-212). |
| Core deletion | `repository/deletion.rs`, `agent` (cancel turns for a checkout), `projects` (close projects of a checkout) | New confirmation shape and steps (REQ-211, ADR-001). |
| Core policy | `repository/policy.rs` | No new `UserOperation` for version 1 except `Unlock` and `Prune` (REQ-211.4, REQ-211.6); reading stays `Inspection`. |
| Host | `crates/peer-spec-desktop/src/commands/repositories.rs`, `desktop/src/ipc/repositories.ts`, `desktop/src/generated/bindings.ts` | Commands for the new reads; the deletion command takes the previewed effects as confirmation. The FFI crate is not touched (unmaintained). |
| Branch list model | `desktop/src/features/repositories/branchListModel.ts` (new) | One matcher, ordering, grouping, badges and menu items for popover, palette and dialog (D10). Pure, unit-tested. |
| Popover | `desktop/src/features/repositories/GitPopover.tsx` (new), `RepositoryFooter.tsx` | The footer button opens it instead of the dialog. |
| Branch menu | `BranchMenu.tsx` (new), uses `MenuButton`/menu components in `desktop/src/components` | Click, context menu, Space, Shift+F10. |
| Check out here | `RepositoryDialog.tsx` split into `BranchesTab.tsx`, `WorktreesTab.tsx`, `CurrentCheckout.tsx`; new `CheckoutBlockedDialog.tsx`; `repositoryModel.ts` | Pre-check, report, alternative. |
| Worktree sheet | `WorktreeCheckoutDialog.tsx`, `repositoryModel.ts` | Ordered specification list with exact dates. |
| Visible specifications | `desktop/src/features/projects/VisibleSpecificationsDialog.tsx`, `ProjectSidebar.tsx` | Same ordering and dates. |
| Palette | `desktop/src/features/palette/paletteModel.ts`, `CommandPalette.tsx` | `git` group and the switch step. |
| Docs, tests | `docs/features/repositories.md`, `scripts/e2e/scenarios/repository.scenario.mjs`, `*.test.ts` beside the models | Updated with the work. |

## Core shapes

All additive except the preview, which changes shape (no older data to keep: the app has no users, see the
project's no-backward-compatibility rule). Nothing here changes the database schema.

```rust
RepositorySnapshot { …, upstream: Option<String>, ahead: u32, behind: u32, last_fetch: Option<i64> }
RepositoryBranch   { …, upstream: Option<String>, committed_at: i64 }
RepositoryBranchPreview { reference, head, specifications: Vec<PreviewSpecification> }
PreviewSpecification { relative_path: String, changed_at: Option<i64> }
RecentBranch { reference: String, name: String, remote: bool }
```

- `ahead`, `behind` come from `rev-list --left-right --count HEAD...@{upstream}`; `0` and `0` when there is no
  upstream (the `upstream` field says which). `last_fetch` is the newest mtime of `FETCH_HEAD` in the common directory and in
  each linked worktree's Git directory (`<common>/worktrees/<name>`), because Git writes `FETCH_HEAD` per worktree
  while the remote-tracking refs, and so the counts, are shared (found in T1 with Git 2.42); `None` when no worktree
  ever fetched. An upstream that is configured but whose remote-tracking ref is gone keeps its name in `upstream` and
  counts `0` and `0`.
- Recent branches: `git reflog show --format=%gs -n 200 HEAD` parsed for `checkout: moving from A to B`, newest first,
  deduplicated, branches that no longer exist dropped, the current one excluded; at most 5. A detached name (a commit
  id) is skipped. Each entry gives B, then A, so the branch a clone started on counts; a name that is not a local
  branch but an existing remote-tracking branch (a detached checkout of it) is returned as remote; symbolic refs
  (`origin/HEAD`) are skipped as in the snapshot. Outside Git the read is `Unavailable`, like the other repository
  reads.
- Change times: for a branch preview, one `git log --format=%ct --name-only -z` pass limited to the configured roots
  at the tip, folded into the newest time per specification folder (bounded like `branch_specifications`: 10,000
  entries per root, and a commit limit of 2,000 with the remainder shown without a time). For an opened project the
  same read runs at HEAD and the result is raised to the file time of any path `git status` reports changed inside
  the folder. A non-Git project keeps `SpecificationRow.modified_at`.

## Delete worktree (REQ-211, ADR-001)

Preview (`preview_repository_worktree_deletion`, now returns a `WorktreeDeletionPlan`): the target snapshot as today,
plus `effects`: agents working there (count and names), projects open there, whether it is the window's current
worktree, uncommitted files and unsaved corrections (listed, bounded), whether it is locked, whether the folder is
missing, and whether it is the main worktree (the only refusal).

Delete (`delete_repository_worktree`, takes the plan's revision as confirmation) runs these steps, each cancellable
until the folder removal starts:

1. Admission as today (revision recheck, trusted project, source recovery, spec creation).
2. Cancel the agent turns working in the checkout and wait for them to settle (the agent module's existing
   cancellation, then a bounded wait).
3. If it is the current worktree, tell the interface (a notice) to move to the main worktree's project first; the
   project is closed by step 5 after Git succeeds, as today.
4. `git worktree unlock` when locked; `git worktree remove --force` (the person confirmed the discard), with a bounded
   retry (about 10 s) on Windows sharing violations.
5. After Git reports success: close the projects, mark source unavailable, publish the catalog (as today).

A failure that remains after the retry returns a typed `WorktreeInUse { files: Vec<String>, holders: Vec<String> }`
(holders from the Windows Restart Manager when it answers, empty otherwise) or `WorkbenchError` text naming the file.
A missing folder offers `prune_repository_worktree_record` (`git worktree prune` for that entry). Git keeps the branch.

## Check out here (REQ-207)

The interface calls `repository_branch_preview` (the tip commit it already returns), then `repository_switch_carry`
(existing) with that commit. `SwitchCarry` already separates files that come along, files in the way and changes
outside the specification folders; version 1 maps them to: none or all-identical → run; in the way or outside → the
blocked dialog. The switch command still rechecks revision and Git still protects files, so a race reports Git's
reason in an alert.

## Interface notes

- **Footer button.** `RepositoryFooter` keeps its markup and `aria-label`; its `onOpen` opens `GitPopover` anchored
  above it (existing anchored-overlay helper) and no longer opens the dialog directly.
- **Popover and palette step** share `branchListModel`: `rows(snapshot, query)` returns grouped rows
  `{ kind: "current" | "local" | "remote" | "create", reference, name, badges, worktree }`; the model owns highlight
  ranges and the key rules (Enter default, Ctrl+Enter new worktree, Space or click menu).
- **Menus** use the app's menu components and roles; items come from one function (`branchMenuItems(row)`) so
  the popover, dialog and palette cannot disagree.
- **Route** is a small component (`RouteLine`) with an accessible label; dots are decoration, the count is text
  (REQ-209.2, REQ-215.2).
- **Time formatting** is one helper (`exactTime(seconds, now)`): `24 Oct, 09:21`, year added when different from the
  current one, in the person's locale and time zone.
- **Split of `RepositoryDialog.tsx`** (631 lines) into three tab components happens first (T4), so later steps land in
  small files.

## Constraints that bound the design

- Reading never starts a fetch, hook, agent or destructive action (AGENTS.md; REQ-216).
- Deletion stays user-started and confirmed; Peer Spec never deletes a branch.
- The repository policy still resets repository-local drivers and runs Git with the app's empty hooks folder.
- Windows is validated here; macOS core code paths are best-effort and not run (no FFI changes).

## Verification

Core: `pwsh scripts/test-core.ps1 -p peer-spec-core repository` (new tests per task). Desktop: `npm test` in
`desktop/` (`src/features/repositories/`, `src/features/palette/`, `src/features/projects/`). Real window: `pwsh
scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs repository` (extended scenarios) at 1200 x 800 and
900 x 600, light and dark. UI properties are claimed only after the real-window run.
