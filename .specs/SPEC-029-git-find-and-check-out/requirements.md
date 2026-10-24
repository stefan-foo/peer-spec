# SPEC-029 — Find and check out branches and worktrees (Git, version 1)

Status: **Draft (2026-10-24). Not authorized; no code.** Decisions D1–D11 were settled with the user in the design
review of 2026-10-23/24; the open questions at the end have a proposed answer. Design: [design.md](design.md).
Tasks: [tasks.md](tasks.md). The full design (version 2 included) is
[desktop/design/git-final-2026-10-24.md](../../desktop/design/git-final-2026-10-24.md). This specification takes only the
parts of that design that improve what the app already does; everything else is [version 2](#version-2-later).

## Outcome and scope

You can find a branch fast, see which worktree already has it, and check it out the way you want: in the current
worktree, with a clear report of anything in the way, or in a new worktree. A worktree you no longer need can always
be deleted, even when Peer Spec itself is using it. When you add a worktree as a project, the specifications you can
make visible are listed newest change first. The Git state you already see (the footer branch row) is the only
thing that is always on screen; everything else opens when you ask.

Version 1 changes how the existing Git features are found and used. It adds no Git command that changes history or
sends anything to a remote.

In scope:

- The footer branch row opens a small Git popover (search, recent branches, sync state, Fetch).
- One branch search with one set of results in the popover, the command palette and the Git dialog, names only, with
  the worktree that holds a branch shown as a badge.
- A branch menu (click, right-click, Space or Shift+F10) with the checkout choices.
- **Check out here** reports what is in the way before it changes anything and offers a new worktree instead.
- The Git dialog: a state header, Branches and Worktrees tabs with search, worktree row menus.
- **Delete worktree** that works whenever the worktree is not the main one (D7).
- Sync state written as counts and the remote branch in full, with an exact time for the last fetch.
- The specification pickers (new worktree sheet, **Visible specifications…**) ordered by change time, newest first.
- Feature documentation and end-to-end scenarios for all of the above.

Out of scope: see [Version 2](#version-2-later).

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| SPEC-008 (Tauri desktop app) | The Git browser, worktree sheet, deletion and Git policy (D32, D33, D39) are the base. **Override:** the deletion refusals for open projects, running agent work, local changes, the current worktree and locked worktrees are replaced by D7 (ADR-001). Git still runs with the app's own hooks folder; nothing in version 1 runs repository hooks. |
| SPEC-009 (LAN collaboration) | Matching another person's version (switch, new worktree, fast-forward) is unchanged. |
| SPEC-015 (desktop redesign) | Window layout, command palette and design tokens are unchanged; the popover and menus use the existing components. |
| `docs/features/repositories.md` | Rewritten for version 1 when the work lands (T9). |

Frozen specifications are not edited; this one wins where it conflicts.

## Decisions

### Recorded with the user (2026-10-23/24)

| ID | Decision |
|---|---|
| D1 | Version 1 reads and navigates. No commit, push, publish, hooks, Git identity, history, reset, revert or change viewer; those are version 2. |
| D2 | Nothing new is added to the window chrome. No chips, dots or badges for changes while reading. The footer branch row stays as it is; the popover opens from it. |
| D3 | Search finds branches only, by name. A branch that a worktree holds shows that worktree's folder as a badge on its row. Worktrees are not separate results, and people are not shown. |
| D4 | Choosing a branch opens a menu: click, right-click, Space or Shift+F10. Its first item is the usual action. Enter on a highlighted row runs the usual action without opening the menu. Secondary actions (copy name, new branch from here, reveal) live on menus, not as buttons. |
| D5 | **Check out here** says what is in the way before it changes anything, and offers **Check out in new worktree**. There is no "commit first" choice until version 2. |
| D6 | Sync state is written the way Git reports it: `↑ 2 ahead`, `↓ 3 behind`, the remote branch in full (`origin/feature/web-sync`), and the last fetch as an exact date and time. No relative times. |
| D7 | **Delete worktree** resolves what Peer Spec itself holds (stops agents, closes its projects, moves the window off the current worktree, unlocks), shows the uncommitted files it will discard, never ends in a bare "error deleting", and refuses only the main worktree. |
| D8 | Specification pickers are ordered by change time, newest first, each row showing its exact date. The change time comes from Git, not from file times, because a new worktree's files all carry the checkout time. |
| D9 | The command palette gets the existing Git actions (switch branch with a preview of the specifications it holds, new branch, new worktree, fetch, open the Git dialog). |
| D10 | One branch list model, one matcher and one ordering serve the popover, the palette and the dialog. |
| D11 | Recent branches come from the checkout history Git already keeps (the HEAD reflog), so a switch made outside Peer Spec counts too. |

### Open questions

| ID | Question | Proposed answer |
|---|---|---|
| Q1 | Peer Spec can fast-forward a branch that is only behind its remote (the core command exists and collaboration uses it). Show a **Fast-forward** button next to **Fetch** in version 1? | No; version 1 shows the counts and Fetch only. Fast-forward comes with Push in version 2. |
| Q2 | If a branch's remote name differs from its local name, show both? | Yes, always: the remote side of the route is the full remote branch (D6). |
| Q3 | Should **Open its worktree** (a branch held by another worktree) switch the window to that worktree's project when it is already open, and open it as a project when it is not? | Yes. |

## Terms

- **Worktree** — a separate folder with its own checkout of the same repository. **Held** — a branch is checked out
  in a worktree, so Git will not check it out a second time elsewhere.
- **Change time** — for a specification, the committer time of the newest commit on the branch (or checkout) that
  changed its folder; uncommitted edits count with their file time.
- **Route** — `branch ●● → origin/branch  2 ahead`: the local branch, one dot per commit not on the remote, the
  remote branch, the count in words.

## Requirements

### REQ-204: Footer popover

1. Activating the footer branch row (click, Enter or Space) SHALL open a popover above it; Escape SHALL close it and
   return focus to the row. The row itself SHALL keep today's content (branch, local-changes dot) and add nothing.
2. The popover SHALL show, top to bottom: the current branch as a route with the sync state (REQ-209), a Fetch
   button, a search field focused on open, **Recent** branches (up to 5), and two quiet buttons, **New branch…** and
   **All branches and worktrees…** (opens the Git dialog).
3. Opening the popover SHALL only read Git state; it SHALL NOT fetch, change a branch or start an agent.
4. A project outside Git SHALL show no footer row, as today; a Git failure SHALL show the core's message in the
   popover where the lists would be.
5. The popover SHALL stay inside the window from 420 px width upward and wrap the route rather than clip it.

### REQ-205: Branch search

1. Typing in the popover, the palette's switch step or the dialog's Branches tab SHALL filter the same list of
   branches with the same matcher and the same order: current first, then local, then each remote.
2. Results SHALL be branch names only, with the matched text highlighted. A remote branch that has a local copy SHALL
   be listed once, as the local branch.
3. A branch held by a worktree SHALL show that worktree's folder name as a badge on its row (D3). Worktrees SHALL NOT
   appear as results of their own and authors SHALL NOT appear.
4. When nothing matches exactly, a last row **Create branch "‹text›" from ‹current branch›…** SHALL offer creating it.
5. Matching SHALL be case-insensitive on the whole name and each `/`-separated part, and SHALL read only branches
   the core already holds (no network).

### REQ-206: Branch menu

1. A click, right-click, Space or Shift+F10 on a branch row SHALL open a menu anchored to the row. Enter SHALL run
   the first item without opening it. Escape SHALL close the menu and keep the row focused.
2. For a branch no worktree holds: **Check out here**, **Check out in new worktree**, separator, **New branch from
   this…**, **Copy name**. For a remote branch **Check out here** creates the local tracking branch as today.
3. For a branch another worktree holds: **Open its worktree**, separator, **New branch from this…**, **Copy name**.
   **Check out here** SHALL NOT be offered, because Git refuses it.
4. For the current branch: **New branch from this…**, **Copy name**.
5. **Check out in new worktree** SHALL open today's worktree sheet with the branch preselected (REQ-208);
   Ctrl+Enter SHALL do the same from the keyboard.

### REQ-207: Check out here

1. Before the checkout runs, the core SHALL say what it would do with uncommitted changes (the existing switch-carry
   rule), and the interface SHALL show the result without changing anything.
2. If nothing is changed in the checkout, or every changed file is the same in both commits, the checkout SHALL run
   at once; when changes come along a one-line notice in the progress status SHALL say so.
3. If a changed file would be overwritten, or a change lies outside the specification folders, a dialog SHALL list
   those files, the ones in the way first, and offer **Cancel** and **Check out in new worktree**. Nothing SHALL change
   until the person chooses.
4. The checkout SHALL run with today's progress and Cancel, today's refusals (agent working, recovery pending,
   untrusted project) and today's typed error text, which SHALL name the reason; a bare "failed" SHALL NOT be shown.

### REQ-208: Check out in new worktree

1. The worktree sheet SHALL behave as today (source branch, new branch or detached copy, folder under the data
   directory, specifications to show) and open with the chosen branch preselected.
2. Its specification list SHALL follow REQ-212.

### REQ-209: Sync state

1. The snapshot SHALL carry the branch's remote branch (`upstream`), the commits ahead and behind it, and the time of
   the last fetch (`FETCH_HEAD`), all read without network access. A branch without a remote branch SHALL read
   `no remote branch`.
2. The route SHALL show the local branch, one dot per commit ahead (filled) or behind (hollow, left of the remote),
   and the remote branch in full. The caption SHALL read `↑ 2 ahead`, `↓ 3 behind` or `↑ 1 ahead · ↓ 2 behind`
   (with `Diverged` when both), omit a zero side, and add `fetched 24 Oct, 09:36` (year shown when it is not the
   current one). Counts SHALL always be written; dots alone SHALL NOT carry them.
3. The same route and caption SHALL head the popover and the Git dialog.
4. Counts reflect the last fetch; **Fetch** SHALL stay the only way to refresh them and SHALL be explicit as today.

### REQ-210: Worktrees list

1. The Git dialog's Worktrees tab SHALL have a search field matching the folder name, branch and path.
2. A row SHALL show the branch (or `Detached at ‹commit›`), the folder, and state words: `Current`, `Open` (already a
   project in Peer Spec), `Missing`, `Locked`. State SHALL be words, never color alone.
3. A click, right-click, Space or Shift+F10 on a row SHALL open a menu: **Open** (or **Switch to** when open),
   **Visible specifications…**, **Reveal in Explorer** (Finder on macOS), **Copy path**, separator, **Delete
   worktree…** (red).
4. **New worktree…** SHALL be the tab's one prominent button.

### REQ-211: Delete worktree

1. **Delete worktree…** SHALL be available for every worktree except the main one (REQ-211.7).
2. The confirmation SHALL list, in short rows, what Peer Spec will do first: stops the agents working there, closes
   its projects in this window, discards uncommitted changes and unsaved corrections (the files listed), and removes
   a lock. It SHALL say that the branch and its discussions are kept. **Cancel** SHALL be the default button.
3. When the worktree is the current one, the window SHALL move to the main worktree first; the person SHALL NOT be
   asked to do that.
4. After confirmation the core SHALL perform those steps itself, then remove the folder, retrying a file the system
   still holds for a bounded time.
5. If files remain held by another program, the dialog SHALL say how many, list them and name the program where the
   system can report it, with **Try again**, **Close** and **Reveal in Explorer**. It SHALL NOT end in a bare
   "error deleting".
6. A worktree whose folder is already gone SHALL offer **Remove record** (prune that entry) instead of failing.
7. The main worktree SHALL be refused with a one-line reason as the disabled item's tooltip.
8. Deleting SHALL keep the branch, its discussions and its source history, as today.

### REQ-212: Specification pickers ordered by change time

1. The worktree sheet's **Visible specifications** list and the **Visible specifications…** dialog (also shown right
   after a worktree is opened as a project) SHALL list specifications by change time, newest first, ties by title.
2. Each row SHALL show its change time as an exact date and time (`24 Oct, 09:21`), year added when not the current
   one. A specification without a known change time SHALL be listed last with no time.
3. In the worktree sheet the change time SHALL come from Git objects (no checkout needed): the committer time of the
   newest commit at the branch tip that changed the specification's folder. In the dialog it SHALL be the same Git
   time, raised to the file time of any uncommitted change in the folder; a project outside Git SHALL fall back to the
   specification's observed modification time.
4. Selections, saved paths and "All specifications" SHALL work as today; ordering SHALL NOT change what is saved.
5. The search field in both pickers SHALL keep filtering within that order.

### REQ-213: Command palette

1. The palette SHALL list Git actions when the project is in Git, under a **Git** heading, for the query `git` and for
   their own names: **Switch branch…**, **New branch…**, **New worktree…**, **Fetch**, **Branches and worktrees…**.
2. **Switch branch…** SHALL open a step with a chip, a search field, the branch list of REQ-205 on the left and a
   preview on the right: the branch's route and sync state, and the specifications it holds (REQ-212 order). Enter
   SHALL run **Check out here**, Ctrl+Enter **Check out in new worktree**, Escape SHALL go back one step.
3. The step SHALL read Git state only; nothing SHALL be checked out, fetched or created until Enter.

### REQ-214: Git dialog

1. The dialog SHALL open on Branches, header the route and sync state (REQ-209), one **Fetch** button, no refresh
   icon (it re-reads Git when it gains focus and after every command) and no **Done** button (Escape and the close
   button close it).
2. The Branches tab SHALL have the search field of REQ-205 and rows with the menu of REQ-206; **New branch…** SHALL
   open one small form (name, from which branch, in this worktree or in a new worktree).
3. While a command runs the dialog SHALL show today's progress and Cancel; a cancelled command is not an error.

### REQ-215: Keyboard, accessibility, themes and size

1. Every action SHALL be reachable by keyboard; the popover and palette lists are comboboxes with listboxes, menus use
   the menu roles, dialogs are modal and named, icon buttons have labels, errors are alerts, progress is a polite
   status. Focus returns to the control that opened a surface.
2. State SHALL never rely on color alone (words, letters and counts accompany dots and badges).
3. Every new surface SHALL work in light and dark and from 420 px width upward; text stays at 12 px or more.
4. Strings SHALL use sentence case, and explanations SHALL be short visuals or behind an info button, never
   paragraphs (decided in the review).

### REQ-216: Version 1 changes no Git history and sends nothing

1. The only Git writes version 1 performs are today's: fetch, switch, create branch, create worktree, open worktree,
   fast-forward for collaboration, and the delete of REQ-211. No other Git write command SHALL be added.
2. Reading (opening the popover, searching, previewing, the palette step) SHALL NOT fetch, change a ref, run
   repository hooks or start an agent.

## Scenarios

| ID | Scenario |
|---|---|
| SCN-507 | Click the footer row: the popover opens with the route `feature/web-sync ●● → origin/feature/web-sync`, `↑ 2 ahead · fetched 24 Oct, 09:36`, Fetch, search focused, up to five recent branches. Escape closes it and focus returns to the row. |
| SCN-508 | Type `web`: only branch names that match are listed (current, local, then `origin`), the match highlighted; no worktree group and no people. A branch held by a worktree shows that folder as a badge. |
| SCN-509 | Type `zzz` with no match: a single row `Create branch "zzz" from feature/web-sync…` is offered. |
| SCN-510 | Click a free local branch: a menu opens with Check out here first, then Check out in new worktree, New branch from this…, Copy name. Enter on the row runs Check out here without the menu. |
| SCN-511 | Click a branch another worktree holds: the first item is Open its worktree; Check out here is absent. Choosing it opens or focuses that worktree's project. |
| SCN-512 | Check out here with no changes in the checkout: it runs with progress and the footer shows the new branch. |
| SCN-513 | Check out here where `design.md` is changed here and differs on the target: a dialog lists `design.md` as in the way and offers Check out in new worktree and Cancel; nothing has changed on disk. Choosing the new worktree opens the sheet with the branch preselected. |
| SCN-514 | Check out here where the changed files are identical on both branches: the checkout runs and says the changes came along. |
| SCN-515 | A remote-only branch is checked out here: Peer Spec creates the local tracking branch with the same name, as today. |
| SCN-516 | After Fetch, the caption shows a new exact fetch time and updated counts `↓ 3 behind`; a branch with no remote branch reads `no remote branch`. |
| SCN-517 | The Worktrees tab search `reach` shows only worktrees whose folder, branch or path match; the row of an open project says `Open`. |
| SCN-518 | Delete a worktree that is open as a project with an agent working: the confirmation lists "Stops 1 agent working here", "Closes its project in this window", the discarded file, "Keeps the branch and its discussions". Confirming stops the agent, closes the project, removes the folder, keeps the branch. |
| SCN-519 | Delete the worktree the window is on: the window moves to the main worktree and the folder is removed, with no instruction to do it first. |
| SCN-520 | Delete a worktree while another program has two files open: the dialog says 2 files remain, names them and the program, and **Try again** succeeds after the program closes them. |
| SCN-521 | The main worktree's Delete item is disabled with a reason tooltip; a worktree whose folder is missing offers Remove record. |
| SCN-522 | The new worktree sheet lists the branch's specifications newest change first with exact dates; a specification last changed in a commit at 09:21 precedes one changed at 08:42; ordering does not change which paths are saved. |
| SCN-523 | Open a worktree as a project: **Visible specifications…** lists them by the same Git change times, not by the checkout time every file now carries. |
| SCN-524 | Ctrl+K, `git`: the Git actions appear; **Switch branch…** opens the step with the preview (route, specifications) and runs Check out here on Enter, Check out in new worktree on Ctrl+Enter. |

## Version 2 (later)

Kept out of version 1 on purpose, all designed in [the design document](../../desktop/design/git-final-2026-10-24.md):

- Commit and push of one specification from its right-click menu; Publish branch; Fast-forward and Push on the
  sync button; running the repository's hooks and bypassing them; the Git name and email fallback.
- The History tab, a specification's history, the commit table with search and resizable columns, and commit
  search.
- Reset (Soft, Hard), Revert and Undo commit from the commit list.
- The shared changes viewer (Inline and Side by side) for uncommitted work, commits and the agent's changes.
- The Uncommitted list in the popover, **Commit…** rows, and changes-in-the-way choice **Commit…**.
- Per-worktree change counts on the Worktrees tab.
