# SPEC-030 design notes

Status: **Draft (2026-10-24).** [Requirements](requirements.md) decide behaviour. The exact core contract, hook
mechanism, security implications and the interaction detail per surface are in the design document
[desktop/design/git-final-2026-10-24.md](../../desktop/design/git-final-2026-10-24.md) (sections 3, 5 and 6; its
decision numbers are cited `design D‹n›`); this file records where the work lives and what it relies on.

## Visual reference (version 2 frames)

| Frame | Shows |
|---|---|
| A1, A2, A4 | Specification right-click menu, commit sheet, commit as a palette step. |
| A3, A5, A6 | The changes viewer: Inline, Side by side, the agent's changes in the same viewer. |
| C3, C4 | History tab with the commit table (search, resizable columns, state dots), a specification's history, the reset menu. |
| S1–S5, S7, S8, S10 | Hook failed, identity, authentication, remote moved, diverged, nothing to commit, running with Cancel, Hard reset confirmation. |
| S9 | The route's remote chooser. |
| D1, D2 | Commit sheet and popover in dark. |

## Where the work lives

| Area | Location | Change |
|---|---|---|
| Core changes | new `crates/peer-spec-core/src/repository/changes.rs` | `specification_changes(project_id, specification_id)`: files of the folder with kind and `+/−`; `.peer-spec/` never listed. |
| Core commit | new `repository/commit.rs` | `commit_specification(...)`: admission, intent-to-add for new files, `git commit --only`, hooks switch, identity check, status re-read. |
| Core push | new `repository/publish.rs` | `push_repository_branch(...)`: push, publish with upstream, remote chooser, typed `PushRejected`; never force. |
| Core history | new `repository/history.rs` | `repository_history(project_id, specification_id, query, limit)` and the search over message, name, author and path; ahead/behind/on-remote marks. |
| Core diff | new `repository/document_diff.rs` | `repository_document_diff(project_id, source, path)` through `source_diff::proposal_diff`. |
| Core rewrite | new `repository/rewrite.rs` | `reset_branch`, `undo_last_commit`, `revert_commit` with the refusals of REQ-223.4. |
| Core identity | `repository/identity.rs` | resolve with `git var GIT_AUTHOR_IDENT`; `set_git_identity` (the only Git-configuration write). |
| Core worktree changes | `repository.rs` | passive status per listed worktree (REQ-224.3). |
| Policy | `repository/policy.rs` | `UserOperation::Commit`, `Push`, `IdentityWrite`, `Reset`, `Revert`, `UndoCommit`; `GitAccess` option to omit the hooks override for Commit and Push. |
| Host and bindings | `crates/peer-spec-desktop/src/commands/repositories.rs`, `desktop/src/ipc/repositories.ts`, `generated/bindings.ts` | One command per core function; mutations on the external lane under a registered operation. |
| Commit sheet | `desktop/src/features/repositories/CommitSheet.tsx`, `commitModel.ts` (draft, prefill, keys), `RouteLine` (SPEC-029) with the remote button | Sheet, states S1–S5, S8. |
| Specification menu | `desktop/src/features/projects/ProjectSidebar.tsx` (`specificationActions`) | **Commit and push…**, **History**. |
| Changes viewer | new `desktop/src/features/review/ChangesViewer.tsx`, extending `ReviewBar.tsx`, `ProposalDiff.tsx`, `FullReviewDialog.tsx`, `ChangeCard.tsx`, `review.css` | Inline and Side by side layouts (one renderer), pill sources, remembered layout in presentation preferences. |
| History | `HistoryTab.tsx`, `CommitTable.tsx` (resize, search), `SpecificationHistory.tsx` | Dialog tab, panel beside the reader, preview table in the palette step. |
| Popover, palette | `GitPopover.tsx`, `desktop/src/features/palette/paletteModel.ts` | Uncommitted list, commit step, commit search group. |
| Docs, tests | `docs/features/repositories.md`, `scripts/e2e/scenarios/repository.scenario.mjs` and a new `changes-viewer` scenario | Updated with the work. |

## Facts this relies on

- Every Git call sets `core.hooksPath` to an empty app-owned folder today (`policy.rs`, SPEC-008 D32/D33). For Commit and
  Push the override is omitted; **Bypass hooks** keeps it, which is today's proven behaviour and needs no `--no-verify`.
- `branch_specifications`, `repository_switch_carry`, `fast_forward_repository_branch`, `run_in_checkout` (admission,
  reservation, progress, cancellation) and the operation lanes already exist and are reused unchanged.
- `source_diff::proposal_diff` is bounded (`MAX_PROPOSAL_DIFF_BYTES`, 250 ms) and returns `ProposalDiffOutput`; both
  layouts render from it, side by side being presentation only.
- The review bar's decisions, keys (R, A), holds and the full review dialog are in `desktop/src/features/review/`;
  the viewer wraps them and adds no new decision semantics.
- A commit records what is already on disk; no database schema, source history, acceptance or proposal changes.

## Constraints that bound the design

- The hooks rule change needs explicit approval before T2 (ADR-001); untrusted projects cannot commit.
- A hook can change files outside the folder; the core re-reads status and never hides it.
- Writing Git configuration (identity) is the only write outside the project and is user-started.
- Windows is the validation host; macOS core paths best-effort; the FFI crate is not touched.

## Verification

Core: `pwsh scripts/test-core.ps1 -p peer-spec-core repository` with a local bare remote and fake hooks. Desktop:
`npm test` in `desktop/` (`src/features/repositories/`, `review/`, `palette/`, `projects/`). Real window: `pwsh
scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs repository changes-viewer` at 1200 x 800 and 900 x
600, light and dark. UI properties are claimed only after the real-window run.
