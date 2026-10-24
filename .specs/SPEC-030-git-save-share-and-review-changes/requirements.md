# SPEC-030 — Save, send and review changes (Git, version 2)

Status: **Draft (2026-10-24). Not authorized; no code.** Builds on [SPEC-029](../SPEC-029-git-find-and-check-out/requirements.md)
(Git version 1: find and check out), which must land first. Decisions D1–D14 were settled with the user in the design
review of 2026-10-23/24; the open questions at the end have a proposed answer. Design: [design.md](design.md). Tasks:
[tasks.md](tasks.md). The full design is
[desktop/design/git-final-2026-10-24.md](../../desktop/design/git-final-2026-10-24.md) (decisions D1–D23 there are cited
as `design D‹n›`).

## Outcome and scope

You can save the work on one specification to Git without leaving the app: right-click it, tick the files, name the
commit, and commit or commit and push. You can see what changed in the reader the way an editor's comparator shows it,
for your own uncommitted work, for any commit, and for what an agent changed in a turn, all through one viewer. A
History tab and a specification's own history list commits as a table you can search and resize. You can reset the
branch to a commit, undo your newest unpushed commit or revert a pushed one from the commit list. Nothing is added to
the window while you read; everything opens from a menu, the popover, the palette or the Git dialog.

In scope:

- Commit and push of one specification's folder from its right-click menu, with a sheet, the route, push, publish,
  and the remote chooser; the sync button's Push and Fast-forward; running the repository's hooks and bypassing them;
  the Git name and email fallback.
- The changes viewer (Inline and Side by side) and its use for uncommitted work, commits and agent changes.
- History: the dialog's History tab, a specification's history, commit search, the commit table.
- Reset, undo commit and revert.
- The popover's Uncommitted list, the palette's commit and history actions, per-worktree change counts.
- The failure, progress and edge states of all of these; keyboard, accessibility, dark theme; documentation and e2e.

Out of scope: pull or merge of any kind, rebase, stash, discarding single files, force push, branch deletion,
committing files outside a specification's folder, staging areas, an agent-written commit message (a later opt-in
idea), automatic fetch, comparing a specification between branches, pull requests (SPEC-017).

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| SPEC-029 | Prerequisite. Its branch list model, popover, dialog split, route and exact-time helpers, sync facts and branch menu are reused; this specification adds the Git writes and the changes viewer. |
| SPEC-008 (Tauri desktop app) | D32 and D33 (Git runs with an empty hooks folder; trusted repositories). **Override:** for Commit and Push only, the repository's own hooks run (ADR-001); every other command keeps the empty hooks folder. |
| SPEC-015 / SPEC-020 | The review bar (Change N of M, Reject, Accept, Accept all, Done) and the proposal diff become the shared changes viewer (ADR-002); decisions and acceptance semantics are unchanged. |
| SPEC-009 (LAN collaboration) | Matching another person's version keeps its fast-forward and switch commands; they are not edited. |
| SPEC-017 (code review) | Pull and merge requests stay out of scope; the changes viewer is the part a review plugin may later reuse. |

Frozen specifications are not edited; this one wins where it conflicts.

## Decisions

### Recorded with the user (2026-10-23/24)

| ID | Decision |
|---|---|
| D1 | Commit and push work on one specification's folder, from its right-click menu (**Commit and push…**, **History**), never from the reading view. Files outside the folder are never committed from Peer Spec. |
| D2 | Hooks run for Commit and Push, with the project trusted; **Bypass hooks** appears only after a hook fails, next to the hook's output. It is not a standing checkbox. |
| D3 | Git's own name and email are used when Git resolves them; the form appears only when Git has neither, at the moment a commit needs it. |
| D4 | The route names the remote branch in full; before a push its remote part is a button whose menu lists the upstream, the same branch on another remote and **Another branch name…**. Counts are written (`↑ 2 ahead`, `↓ 3 behind`), times are exact. |
| D5 | Peer Spec never forces a push and never merges, rebases or stashes. Anything beyond fast-forward is done in the person's Git tool and the dialog says so in one line. |
| D6 | Clicking a file row (not its checkbox) shows its changes in the reader. There is no separate Review button. |
| D7 | The viewer has two layouts, Inline (default) and Side by side (last version left, new version right, line numbers, hatched gaps), chosen on the floating pill and remembered. |
| D8 | One changes viewer serves every source: uncommitted work, a commit, and an agent's changes in a turn. The existing review bar gains the layout switch; only the source badge and the decision buttons differ. |
| D9 | Commits are a table: **Commit** (short name), **Message**, **Author**, **Date** (exact, never relative); a state dot column in History; no avatars or circular icons; search over message, name, author and file; columns resize by drag or keyboard. |
| D10 | Right-click (or click) on a commit offers **Reset current branch to here ▸ Soft / Hard**, **Revert commit**, **Copy commit name**; the newest unpushed commit offers **Undo commit** instead of a reset. The clicked commit stays as the tip. Hard asks first and lists what it discards. |
| D11 | The commit message is prefilled deterministically from the specification and its changed documents; there is no agent call. |
| D12 | Explanations in the interface are short visuals (the route, counts, letters) or behind an info button, not paragraphs. Secondary actions live on menus. |
| D13 | No warning when committing on `main` or `dev`. |
| D14 | The popover's **Uncommitted** list and its **Commit…** rows exist, but nothing about changes is shown anywhere else in the window while reading. |

### Open questions

| ID | Question | Proposed answer |
|---|---|---|
| Q1 | Hooks run with only the environment variables Peer Spec passes to Git today (PATH, home and profile folders, proxies, SSH agent, Git Credential Manager settings). A hook that needs another variable fails here but not in a terminal. Keep that list? | Keep it, show the hook's output so the cause is visible, widen only for named variables later. |
| Q2 | When Git has no name and email, offer to save them, and for all repositories or only this one? | Offer it, default all repositories, as a user-started action. |
| Q3 | Which remote does **Publish branch** use when there are several and no upstream? | The branch's configured remote, else `origin`, else a small menu on the button. |
| Q4 | A specification that is a single file has no folder of its own. Offer **Commit and push…** for it? | Only for specifications with their own folder. |
| Q5 | Reset past commits already on origin leaves the branch behind origin and a later push would need force. Allow? | Yes, with the confirmation; Revert is the safe choice for pushed commits. |
| Q6 | Should hooks also run for the Fast-forward and Reset commands? | No: only Commit and Push (the commands that run Git's commit and push hooks). |

## Terms

- **Folder** — the specification's own directory under a configured root. **Route**, **change time**, **held** are
  defined in SPEC-029.
- **Ahead / behind** — commits on this branch the remote lacks / commits on the remote this branch lacks.
- **Viewer** — the reader's read-only mode showing a file's changes with the floating pill.

## Requirements

### REQ-217: Commit a specification

1. The specification's right-click menu SHALL offer **Commit and push…** with the count of changed files as its
   trailing text; with nothing to commit it SHALL be disabled with a reason, and with only unpushed commits it SHALL
   read **Push ‹n› commits…**. It SHALL be absent outside Git.
2. It SHALL open a sheet titled `Commit ‹specification title›` with the route (REQ-218), the changed files of that
   specification's folder only (status letter, path, `+n −n`; all ticked, one checkbox each, select all), a message
   field prefilled per D11 (`Update SPEC-009 LAN collaboration: design, tasks, ADR-004`), an optional description,
   and **Cancel**, **Commit**, **Commit and push** (primary).
3. **Commit** SHALL commit exactly the ticked files; files staged elsewhere stay as they are and are not committed.
   The staging area SHALL NOT be shown.
4. The core SHALL refuse paths outside the folder, unchanged paths, an empty message, an untrusted project, a changed
   revision, an unresolved source recovery and an acceptance writing to the folder, each with a typed reason.
5. The sheet SHALL keep the message and ticks as a draft per specification while it is closed and the window stays
   open, and SHALL clear them after a successful commit.
6. While Git runs the sheet SHALL show progress and **Cancel**; a stop is an interruption, not an error.

### REQ-218: Push, publish and the route

1. **Commit and push** SHALL commit, then push the current branch to its remote branch; if the push fails the commit
   SHALL stay and the sheet SHALL say `Committed ‹name›, not pushed` with the reason and **Push again**.
2. A branch without a remote branch SHALL read **Commit and publish**; it pushes with `--set-upstream` to the chosen
   remote branch.
3. The route in the sheet SHALL show its remote part as a button before a push (menu: the upstream checked, the same
   branch name on another remote, **Another branch name…**); choosing sets the branch's upstream and is what the push
   uses. It SHALL be read-only while a push runs and everywhere else.
4. Push SHALL never use `--force`, `--force-with-lease` or `--mirror` and SHALL refuse a detached HEAD.
5. A rejected push (the remote has commits the branch lacks) SHALL show an alert (`origin has 2 commits you don't
   have`), the diverged route, and one line `Merge or rebase in your Git tool`; before committing, when the last
   fetch shows the branch only behind, the sheet SHALL offer **Fast-forward first** (the existing core command).
6. The popover and dialog headers SHALL carry one state-driven button next to the Fetch button of SPEC-029: **Push** when only
   ahead, **Publish branch** without a remote branch, **Fast-forward** when only behind, disabled with the reason
   when diverged.
7. Authentication and network failures SHALL show Git's message with **Push again** and SHALL NOT include credentials;
   the sheet SHALL say the author used is the one Git resolves.

### REQ-219: Hooks

1. Commit and Push SHALL run the repository's own hooks (the project must be trusted); every other Git command SHALL
   keep the app's empty hooks folder (ADR-001).
2. A failed hook SHALL show `‹hook› hook failed · exit code ‹n›`, the hook's output (selectable, scrollable) and the
   route saying `nothing committed` when nothing was; the buttons are **Cancel**, **Bypass hooks** and **Try again**.
   **Bypass hooks** repeats the command with the app's empty hooks folder.
3. Hooks see the environment Peer Spec passes to Git today (Q1). Terminal prompts stay disabled; a hook waiting for
   input waits until **Cancel**. Commit and Push have no fixed time limit.
4. After a commit the core SHALL re-read status; files a hook changed outside the folder SHALL appear in the popover's
   Uncommitted list and SHALL NOT be committed.

### REQ-220: Git identity

1. Before committing, the core SHALL resolve the author as Git does (repository, global and included configuration,
   the author environment variables); when it resolves, nothing SHALL be asked.
2. When it does not, the sheet SHALL show `Name and email for commits`, with Name, Email and **Save for** All
   repositories / This repository (Q2), and **Save and commit** enabled only for valid values.
3. Saving SHALL write `user.name` and `user.email` through Git configuration, SHALL be user-started and SHALL name its
   scope; Peer Spec SHALL NOT write Git configuration otherwise.

### REQ-221: Changes viewer

1. Clicking a file row in the commit sheet, the palette commit step or History SHALL open that file's changes in the
   reader with a floating pill (the review bar's shape): a source badge (`Uncommitted`, a commit name, or `Agent`),
   the file, `Change N of M`, previous and next, the layout switch, and the source's actions.
2. **Inline** SHALL show removed and inserted blocks in one column with signs and the overview track; **Side by
   side** SHALL show the last version on the left and the new version on the right with line numbers and hatched
   gaps. The choice SHALL be remembered once for every source.
3. The diff SHALL be read from Git objects (a commit against its parent, the working tree against HEAD) and compared
   with the existing bounded proposal diff; an oversize or binary file SHALL say so instead of rendering.
4. The pill's actions: `Uncommitted` offers **Commit…** and **Done**; a commit offers **Done**; `Agent` offers
   **Reject**, **Accept**, **Accept all** and **Done** exactly as the review bar does today.
5. The full review dialog and the transcript's change cards SHALL open this viewer instead of drawing their own diff;
   reject, accept, undoable holds and keyboard keys (R, A, next/previous) SHALL be unchanged.
6. Done SHALL keep the reading position.

### REQ-222: History and commit table

1. The Git dialog SHALL gain a **History** tab: the current branch's commits as a table with a state dot (filled:
   ahead of the remote; hollow: behind it; grey: already on the remote), **Commit**, **Message**, **Author**, **Date**.
   A specification's own history (right-click **History**) SHALL show the commits that changed its folder, plus
   `Uncommitted` first when it has changes, in a panel beside the reader that keeps two-line rows at that width.
2. A search field SHALL match the message, the commit name, the author's name and a file path (local history only).
   The palette SHALL list matching commits under **Commits**; Enter opens the commit's changes (REQ-221).
3. Table columns SHALL resize by dragging a header separator or with the arrow keys (Home and End for the extremes,
   double-click resets), keep a minimum width each, and be remembered per table.
4. Dates SHALL be exact (`24 Oct, 09:21`, year when it differs); authors SHALL be names, never avatars or circular
   icons; the selected commit's detail shows its files and opens the viewer on click.
5. The branch preview of SPEC-029 (palette switch step) SHALL gain the same commits table with search and resizing.

### REQ-223: Reset, undo and revert

1. **Reset current branch to here ▸ Soft** SHALL move the branch to the clicked commit, keeping every change as
   uncommitted changes and the clicked commit as the tip; it SHALL run without confirmation.
2. **Hard** SHALL first read what it would discard and show a confirmation with the route (`1 commit removed · ‹name›
   stays as the tip`) and the uncommitted files that will be lost; **Cancel** SHALL be the default.
3. The newest unpushed commit SHALL offer **Undo commit** (changes stay, the commit goes) instead of a reset; a commit
   already on the remote SHALL offer **Revert commit** (a new commit that undoes it).
4. Reset SHALL be refused on a detached HEAD, for a commit that is not an ancestor of HEAD, while an agent works in the
   checkout or while an acceptance is writing; revert SHALL be refused for a merge commit and when it would conflict,
   each with a typed reason.
5. After a reset past commits the remote already has, the route SHALL show the branch behind (Q5); no push SHALL be
   offered that needs force.

### REQ-224: Popover, palette and Worktrees additions

1. The popover SHALL list **Uncommitted** (one row per changed specification with its file count and a **Commit…**
   button) between the route and Recent, only when something is changed; no marker SHALL appear outside it.
2. The palette SHALL add **Commit and push ‹specification›…** (with the changed file count), **Push** (with the
   route), **History of ‹specification›**, and the commit step: a chip, the message as the input, the files with
   Space to tick, Enter to commit and push, Shift+Enter to commit only, Tab into files, Escape one step back.
3. The Worktrees tab SHALL show each worktree's uncommitted file count as words (`2 changes`), read passively from
   that worktree without opening it as a project.

### REQ-225: Failure, progress and edge states

1. Hook failure, missing identity, authentication failure, network failure, rejected push, diverged branch, nothing
   left to commit (all files unticked: the buttons are disabled with `Tick at least one file`), running with Cancel
   and a cancelled command SHALL each have a defined state in the sheet, popover or dialog and SHALL name their reason.
2. A cancelled command SHALL show the core's interruption text including any lock file it left, verbatim.

### REQ-226: Keyboard, accessibility, themes and size

1. Every action SHALL be keyboard-reachable; the commit sheet is a modal dialog with the focus order about,
   all files, each file, message, description, buttons; Ctrl+Enter commits and pushes, Ctrl+Shift+Enter commits only;
   next and previous change keep `]`/`j` and `[`/`k`.
2. Status SHALL never rely on color alone (letters, signs, words); tables use table roles with column headers and
   separators with `role="separator"`.
3. Every new surface SHALL work in light and dark and from 420 px width upward.

### REQ-227: Safety invariants

1. Every mutation SHALL be bound to the displayed revision, run on the external lane under a registered cancellable
   operation, and be refused for an untrusted project.
2. Commit, Push, Reset, Undo, Revert and the identity write SHALL be user-started explicit actions; reading and
   rendering a view SHALL NOT start any of them, fetch, run hooks or start an agent.
3. Hard reset and Delete worktree SHALL be the only operations that discard uncommitted work, and only after a
   confirmation that lists it.
4. Source bytes, source history, acceptance and proposals SHALL be unchanged by these commands; a commit records what
   is already on disk.

## Scenarios

| ID | Scenario |
|---|---|
| SCN-525 | Right-click a specification with three changes: **Commit and push…** shows `3 files`; with none it is disabled with a reason. |
| SCN-526 | The commit sheet lists only that specification's files, all ticked; unticking one and choosing Commit commits the other two. |
| SCN-527 | Clicking `design.md` in the sheet opens its changes in the reader with the `Uncommitted` pill; Done returns to the sheet's specification at the same position. |
| SCN-528 | Commit and push to a branch with a remote branch: progress shows, the route's dots drain to `0 ahead`, the footer's changes dot disappears. |
| SCN-529 | A branch with no remote branch shows **Commit and publish**; the route's remote button lists `origin/feature/local-collaboration`, `backup/feature/local-collaboration` and **Another branch name…**; publishing sets the upstream. |
| SCN-530 | A pre-commit hook fails: the hook output is shown, nothing is committed, **Bypass hooks** commits with the empty hooks folder and **Try again** reruns the hook. |
| SCN-531 | A hook formats a file outside the folder: the commit succeeds without that file and the popover lists it under Uncommitted. |
| SCN-532 | Git has no name or email: the form appears at Commit, **Save for** defaults to all repositories, and saving then commits; with both set the form never appears. |
| SCN-533 | The remote moved: the push is rejected, the alert and diverged route show, no force is offered; with the branch only behind before committing the sheet offers **Fast-forward first**. |
| SCN-534 | Authentication fails on push: Git's message and **Push again** show; the commit stays. |
| SCN-535 | Side by side: the pill's switch changes the layout for the commit sheet, History and an agent proposal alike, and the choice survives a restart. |
| SCN-536 | An agent's change in a turn opens in the same viewer with the `Agent` pill; Accept and Reject behave as before and the review bar's keys still work. |
| SCN-537 | The History tab lists commits with state dots, exact dates and no avatars; searching `Maya` or `design.md` filters the table; dragging the Message separator widens the column and the width is kept. |
| SCN-538 | A specification's history lists `Uncommitted` first, then its commits; clicking a commit opens its changes for that specification. |
| SCN-539 | Right-click an older unpushed commit, **Reset current branch to here ▸ Soft**: the later commits are removed, their changes stay uncommitted and the clicked commit is the tip. |
| SCN-540 | **Hard** shows the confirmation with the commits removed and the uncommitted files lost; Cancel is the default; confirming discards them. |
| SCN-541 | The newest unpushed commit offers **Undo commit**; a pushed commit offers **Revert commit** and creates a reverting commit. |
| SCN-542 | The popover lists **Uncommitted** with `SPEC-009 · 3 files  Commit…` only when something is changed; with nothing changed the section is absent. |
| SCN-543 | Ctrl+K `commit` runs the palette commit step; Space ticks a file, Enter commits and pushes, Shift+Enter commits only, Escape goes back one step. |
| SCN-544 | The Worktrees tab shows `2 changes` for a worktree with two changed files without opening it as a project. |
| SCN-545 | A running push can be cancelled; the sheet shows the interruption text with any lock file. |
| SCN-546 | An untrusted project, a changed revision, an acceptance writing to the folder and a detached HEAD each refuse the matching command with a named reason. |
