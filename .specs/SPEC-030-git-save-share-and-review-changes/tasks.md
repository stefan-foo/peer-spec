# SPEC-030 tasks

Status: **Draft (2026-10-24). Not authorized.** Starts after SPEC-029 T10. Each task is one reviewable vertical
increment authorized separately, one lane at a time. Windows is the validation host. Commands (AGENTS.md): core
`pwsh scripts/test-core.ps1 -p peer-spec-core <filter>`; desktop from `desktop/`: `npm run typecheck`, `npx vitest run
<paths>`; real window: `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs <scenario>`. macOS:
core best-effort, not run.

| Task | Work | Requirements | Validation |
|---|---|---|---|
| T1 | **Changes and the viewer's source.** `specification_changes`, `repository_document_diff`, host commands, bindings. | REQ-221.3, REQ-217.2 | Core tests: modified, added, deleted, renamed, untracked, `.peer-spec/` excluded, oversize and binary files. |
| T2 | **Commit.** Identity resolution and `set_git_identity`, hooks switch (needs the ADR-001 approval first), `commit_specification` with admission and typed refusals, progress and cancel. | REQ-217, REQ-219, REQ-220, REQ-227 | Core tests with `test_support/git.rs`: commit exactly the ticked files, other staged files untouched, hook pass, hook fail, bypass, identity missing, changed revision, path outside the folder, acceptance writing, untrusted project, cancel. |
| T3 | **Push and the route.** `push_repository_branch`, publish with upstream, remote chooser data, `PushRejected`, never force, Fast-forward first. | REQ-218 | Core tests with a local bare remote: push, publish, another remote, rejected, diverged, authentication failure (fake helper), cancel with lock text, detached refused. |
| T4 | **Commit sheet and menu items.** `CommitSheet`, `commitModel`, specification menu items, route with the remote button, all failure states, drafts. | REQ-217, REQ-218, REQ-219.2, REQ-220.2, REQ-225 | Vitest for prefill, keys, drafts, state mapping; e2e `repository`: commit, commit and push, hook failure and bypass, identity form, rejected push. |
| T5 | **Changes viewer.** `ChangesViewer` with Inline and Side by side, pill sources, remembered layout; click a file opens it; the review bar and full review dialog adopt it. | REQ-221 | Vitest for layout mapping and pill sources; e2e `changes-viewer`: sheet file, an agent change with Accept, Reject, keys, layout survives restart, Done keeps position. |
| T6 | **History and the commit table.** `repository_history` with search, History tab, specification history, `CommitTable` (search, resize), palette commit search, the preview table. | REQ-222 | Core tests for history, search and marks; Vitest for column resize (mouse, keys, minimum, persistence) and search; e2e `repository`. |
| T7 | **Reset, undo, revert.** `reset_branch`, `undo_last_commit`, `revert_commit`, the commit menu, the Hard confirmation. | REQ-223 | Core tests: soft keeps changes, hard discards and removes commits, tip stays, undo only for the unpushed newest, revert, every refusal; e2e `repository`. |
| T8 | **Popover, palette and worktree counts.** Uncommitted list, Commit… rows, commit step, `Commits` search group, per-worktree change counts. | REQ-224 | Core test for passive per-worktree status; Vitest palette and popover; e2e `repository`, `visible-specifications`. |
| T9 | **Docs and review.** `docs/features/repositories.md` for version 2, index row, `/simplify` and `/code-review --fix` over the combined diff; keyboard and screen-reader walk-through in `evidence/`. | REQ-226, all | Full `repository` and `changes-viewer` e2e sets pass. |

Order: T1, T2, T3 (core), then T4, T5, T6, T7, T8, T9. T2 waits for the user's decision on ADR-001 and Q1–Q6.

Not validated yet: everything (draft). Record what ran, what did not and the exact commands still to run in this table
and in `evidence/` when work lands.
