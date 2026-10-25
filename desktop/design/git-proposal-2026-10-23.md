# Git dialog redesign and commit/push for specifications

Design proposal (2026-10-23). **Not authorized for implementation.** Nothing here changes code, contracts or
specifications. It needs the decisions in section 6 first.

**Superseded in part (2026-10-24):** the user found this design inelegant and asked for three different directions. They are mocked up at [private design reference removed] (A: Git panel in the sidebar, B: Git workspace with its own views, C: versions and drafts in document terms), with a comparison and a recommendation (A). The core needs in section 4 hold for all three. Two findings changed since this text was written: other tools (GitHub Desktop) run commit hooks and offer a bypass, so Q1 now recommends running hooks with a bypass, and other people's branches stay out of search results.

**Visual mockup (8 frames, example data):** [private design reference removed] (private to its owner). Revision 2 (same day) adds the comparison with other apps (section 7), search everywhere (3.5), other people's branches (3.6) and switching with uncommitted changes (3.7).

Scope: the Git dialog of the desktop app (the sidebar's branch row → tabs **Branches** and **Worktrees**), plus a new way to
**commit and push one specification at a time**, from the specification itself (revised after the user's note: commit and push belong at the specification level, not in the branch dialog). Sources read: `desktop/src/features/repositories/*`,
`crates/peer-spec-core/src/repository*`, `crates/peer-spec-desktop/src/commands/repositories.rs`, `docs/features/repositories.md`.

## 1. What is rusty today

| # | Finding | Where |
|---|---|---|
| G-01 | The dialog answers "which Git object do I pick?", not "where am I and what do I do next?". The top card says only `Current branch`, the name and `Clean` / `Local changes`. It never says what changed, whether the branch is ahead of or behind its remote, or when it was last fetched. | `RepositoryDialog.tsx:273-287` |
| G-02 | The action buttons change with the selection. On a branch the first button is **Switch branch** or **Open worktree…** depending on whether a worktree holds it, next to **New worktree…**. Remote-only branches, branches in other worktrees and the current branch all share one row of buttons. | `:379-424` |
| G-03 | Creating a branch is hidden in a `<details>` ("New branch in current worktree") while creating a worktree is a primary button. They are one decision: new branch, and where it lives. | `:425-464`, `:397-424` |
| G-04 | Two refresh controls in two places: a refresh icon at the top (re-reads Git) and **Fetch branches** bottom left (downloads). Neither says when the last fetch was. | `:258-265`, `:533-541` |
| G-05 | The branch list is flat: local branches, then every remote branch, including each one that already has a local copy. Long lists have no recency order and no ahead/behind. | `repositoryModel.ts:78-82`, `:320-326` |
| G-06 | Worktree rows show a path and `Current` / `Missing` / `Locked`, not whether the folder has changes, is open as a project, or has an agent working. **Delete worktree…** is a full-width button beside **Open worktree**, selected from the list. | `:344-374`, `:474-514` |
| G-07 | **Done** duplicates Escape and sits where a primary action should be. An info icon holds a whole paragraph. | `:254-257`, `:547` |
| G-08 | There is no way to save work to Git. Specifications are edited and accepted in the app, but committing and pushing happen in a terminal. The core has no commit or push command (only fetch, switch, fast-forward, worktree create/open/delete). | `repository.rs` (no commit/push) |
| G-09 | `RepositoryDialog.tsx` is 628 lines holding both tabs, all command wiring and the preview. Adding a third tab there would make it worse. | file size |

## 2. Principles

1. **State first, actions second.** The header says what is true (branch, changes, ahead/behind, last fetch) and offers the one next action.
2. **One primary action per row**, chosen by the row's state, and everything else in a `…` menu. No buttons that swap meaning.
3. **Specifications are the unit.** You commit and push the specification you are looking at, not the repository. The Git dialog stays about branches and worktrees.
4. **Reading never changes anything.** Every Git change stays an explicit button (existing rule). Fetch stays explicit.
5. **Nothing destructive in v1**: no force push, no discard, no branch delete.

## 3. Proposed design

### 3.1 Commit and push from the specification (new)

**Revised after the user's comment on the mockup: nothing sits in the reader or the sidebar rows showing changes.** No chip in the specification header, no dot per specification. The entry is the specification's **right-click menu** in the sidebar (mockup frame 1):

| State | Menu item | Opens |
|---|---|---|
| Uncommitted changes | **Commit and push…** (caption `3 changes`) | the sheet below |
| Committed, branch ahead of its remote | **Push 2 commits…** | the sheet on the push step |
| No upstream yet | **Publish branch…** | the sheet with the remote |
| Nothing to save or push | item disabled | n/a |
| Outside Git | item absent | n/a |

Other ways in, all explicit: the command palette (`git` lists **Commit this specification…** and **Push**), and the Git dialog's state header (**Push**). The only always-visible Git state stays where it is today: the branch row at the foot of the sidebar with its existing dot and `↑2`.

The sheet is a small modal (about 480 px; Escape closes), mockup frames 2 and 3:

```
 Save SPEC-009 LAN collaboration              feature/local-collaboration
 ☑ M  design.md                                        +42 −7
 ☑ M  tasks.md                                          +6 −1
 ☑ A  adrs/ADR-004-sharing.md                              +58
 ┌──────────────────────────────────────────────────────────┐
 │ Update SPEC-009 LAN collaboration: design, tasks       │
 └──────────────────────────────────────────────────────────┘
 Push sends feature/local-collaboration: this commit and 1 earlier one.
                          [ Commit ]  [ Commit and push ]
```

- **Scope is the specification's folder only.** Files outside it are never listed, and other specifications' changes are not touched. To save two specifications you do it twice (one commit each, which also keeps history readable). The specification's files are all checked by default, each with one checkbox; `+/−` counts and status letters reuse the change-card tokens.
- The suggested message is built from the specification name and the changed documents. It is a normal editable field, never an agent call.
- **Commit** commits exactly the checked files. The staging area is not shown or used; anything staged elsewhere stays as it is and is not committed.
- **Commit and push** commits, then pushes the current branch. The line above the buttons says what a push sends, because a push sends the whole branch, not just this specification: "this commit and 1 earlier one", or "this commit" when nothing else is ahead. If the push fails the commit stays; the sheet says "Committed, not pushed: …" and offers **Push**.
- With no upstream the push button reads **Publish branch** (`git push --set-upstream`, remote chosen in Q3).
- Push is never forced. If the remote has commits the branch lacks, push is refused: "origin has 2 commits you don't have. Fetch, then bring them in before pushing." **Fast-forward** (already in the core) is offered when only the remote moved. A diverged branch says it must be merged or rebased in Git; Peer Spec does not merge.
- Refusals use the existing pattern: the core's reason as a notice, with leftover-lock guidance after a cancelled command. While an agent is accepting a change into this specification, or recovery of its source is unresolved, **Commit** is disabled with that reason as its tooltip.
- No per-specification indicator anywhere (decision after review). The specification context menu reads the state when it opens, so a changed specification is discoverable by right-clicking, not by decoration.

### 3.2 The Git dialog keeps branches and worktrees only

Same modal, widened from 520 to about 640 px, with a state header. Escape closes; **Done** goes away (progress and Cancel keep the footer while a command runs).

```
┌ Git · Peer Spec ───────────────────────────────────────────────┐
│  ⎇ feature/local-collaboration                          Main worktree      │
│  4 files changed in 2 specifications · 2 to push · 1 behind      │
│  origin/feature/local-collaboration · fetched 4 min ago      [Fetch] [Push] │
├────────────────────────────────────────────────────────────────┤
│  Branches   Worktrees (3)                                        │
```

- The header says what is true: branch, worktree kind, changed files and specifications (a count, not a list; saving happens at the specification), ahead/behind its upstream, last fetch time.
- **Fetch** is a quiet button with the last-fetch time. The separate refresh icon goes: the dialog re-reads Git when it gains focus and after every command (reading is passive).
- **Push** appears when the branch is ahead (**Publish branch** with no upstream, **Fast-forward** when only the remote moved). It is the same command as the specification's, for the case where you committed several specifications and push once.
- The dialog opens on **Branches**.

### 3.3 Branches tab

- **Search + `New branch…`** in one row. `New branch…` opens one small form: name, `From` (selected branch, default the current one) and `Create in`: **this worktree** / **a new worktree**. That merges G-03.
- Master and detail: the list on the left (about 330 px), the selected branch's detail on the right. The search field and an `All | Mine | People` filter sit above both.
- Groups: **Current**, **Recent** (last 5 by commit date), **People · origin** (other people's remote branches, with their avatar and "Maya · 2 h ago"), **Mine · not checked out**. A remote branch that has a local copy is not listed twice; the local row shows its upstream.
- A row shows the name and small badges: `In worktree`, `↑2`, `↓3`. Nothing else.
- Detail pane: who, when, `4 commits ahead of main`, whether it is on this computer, **the specifications it changes versus main** (status letter, name, files) and the latest commits, all read from Git objects without a checkout. Then one primary action chosen by the branch's state: **Switch** (free local branch), **Open worktree** (held by another worktree), **Open in new worktree…** (someone else's branch; see 3.6), with **Check out here** beside it. `…` holds **New worktree from this…**, **New branch from this…**, **Copy name**.

### 3.4 Worktrees tab

- Row: branch, folder (existing relative-path rule), chips for `Current`, `Changes`, `↑2`, `Open` (already a project), `Agent working`, `Locked`, `Missing`.
- One primary button: **Open** (not open as a project) or **Switch to** (open elsewhere). `…`: **Reveal in Explorer**, **Copy path**, **Delete worktree…** (disabled with the existing reason as tooltip). The deletion confirmation keeps its current rules and starts on Cancel.
- `New worktree` stays a prominent button in the tab header.
- The per-worktree `Changes` and `↑↓` chips need the core to read status of each listed worktree. That is passive and cheap, but it reverses today's rule that a snapshot never opens other worktrees (`repository.rs:127`). It is optional (increment 3).

### 3.5 Search everywhere (mockup frames 3, 4 and 5)

You asked to be able to search for branches. Three entry points share one matcher and one result ordering, so a person learns it once:

1. **Branch switcher** (the sidebar's branch row, also `Ctrl+B`): a popover above the row with a search field, an `All | Mine | People` filter, groups (This computer, People · origin, Worktrees) and a `Create branch “web” from feature/local-collaboration…` row when nothing matches exactly. Matches are highlighted. Keys: `↑↓` move, `↵` the safe default (switch your own free branch; open someone else's in a new worktree), `⇧↵` check out here, `Esc` close. A `Manage…` link opens the dialog. This is what GitHub Desktop and VS Code both do; it makes the common action one popover, not a dialog.
2. **Command palette** (existing `Ctrl+K`): new groups **Branches** and **Worktrees** beside Commands, Specifications and Discussions, each row saying what Enter does. Typing `git` lists the Git commands (commit this specification, push, fetch, switch branch, new worktree). The palette model gains two groups and two actions in `paletteModel.ts`.
3. **Git dialog**: the same field, searching name, person and specification.

Search matches the branch name, the author's name, and the names of specifications the branch changes. It reads only local refs and remote-tracking refs already downloaded (no network).

### 3.6 Other people's work: look first, then check out (mockup frames 3 and 5)

I read your request as: see what colleagues have, and check it out when you want it. The design:

- **People's branches** are remote branches whose last commit author is not you (by Git email). They are grouped under **People · origin** with an avatar and "Maya · 2 h ago". A person who is currently in the same shared specification (the existing presence data) keeps the existing **Match their version** menu; this section is for branches without a live person.
- **Look before you check out.** Selecting a branch shows which specifications it changes versus its base (usually `main`) and its latest commits, read from Git objects. Nothing is checked out, fetched or changed.
- **Open in new worktree… is the default** for someone else's branch. It reads their version in its own folder and leaves your files and branch alone. **Check out here** exists beside it for when you do want to continue on it, and goes through the carry rules in 3.7.
- Your own **Fetch** button is how their new branches arrive (decision Q6 on automatic fetch).

### 3.7 Switching with uncommitted changes (mockup frame 7)

GitHub Desktop asks "leave my changes or bring them". Peer Spec does not stash (existing rule), so the second option is better: **open in a new worktree instead**.

- **They can come along** (the files are identical on both branches; the core already computes this in `repository_switch_carry`): a short sheet lists the files, with **Switch and bring changes**, **Open in new worktree instead** and **Cancel**.
- **They are in the way** (the other branch changes a file you changed): the sheet says which file, and offers **Commit changes first…** (opens the specification's commit sheet), **Open in new worktree** (primary) and **Cancel**.
- Changes outside the specification folders still stop a switch, with the core's own reason.


## 4. What the commit and push need from the core

All additive; no database schema change, no change to source bytes, history or acceptance rules (a commit records what is already on disk).

| Piece | Proposal |
|---|---|
| Snapshot | `RepositorySnapshot` gets `upstream: Option<String>`, `ahead`, `behind` (from local remote-tracking refs, "as of the last fetch"), `last_fetch` (from `FETCH_HEAD` time, `None` if unknown) and `changed_specifications` (count). `RepositoryBranch` gets `upstream`, `ahead`, `behind`, `committed_at` for ordering. Reading stays passive. |
| `specification_changes(specification_id)` | Passive status limited to that specification's folder: path, kind, `+/−` counts, plus the commits a push would send (`ahead`) and the upstream. `.peer-spec/` is never listed. |
| `commit_specification(operation, specification_id, generation, revision, paths, message)` | `git add -- <paths>` for new files, then `git commit --only -- <paths>`. Re-reads status and refuses when `revision` (HEAD and branch) changed, a path is outside the specification folder, or a path is no longer changed. Refuses while source recovery for the specification is unresolved or an acceptance is writing. Refuses an empty message or an unset `user.name` / `user.email`, with the guidance to set them; Peer Spec never writes Git identity. Requires a trusted project, like fetch and switch. |
| `push_repository_branch(operation, project_id, generation, revision, remote)` | Plain `git push` (with `--set-upstream` when there is none), never `--force` or `--force-with-lease`. Refuses a detached HEAD. Uses Git's normal credential helpers and SSH config as fetch does; terminal prompts stay off. Cancellable, with Git's progress through `OperationProgressed`. Typed errors: rejected as non-fast-forward, authentication/network, no remote. Branch-level on purpose: Git pushes branches, and the specification sheet and the dialog header both call it. |
| Branch facts for search and people | `RepositoryBranch` also gets `author_name`, `author_email` and `committed_at` of its tip (one `for-each-ref` format string, no extra process per branch), and `is_mine` is decided in the interface by comparing the email with `user.email`. |
| `repository_branch_comparison(project_id, reference, base)` | Passive, Git objects only: commits ahead and behind `base`, the specification folders changed under the project's roots with status per file, and the latest 3 commits. Extends today's `repository_branch_preview`. |
| Policy | New `UserOperation::Commit` and `UserOperation::Push` in `repository/policy.rs`. Shared code in new `repository/changes.rs` and `repository/publish.rs`, not in `repository.rs` (1,381 lines). |
| Desktop host | Three commands in `commands/repositories.rs` on the external lane, same pattern as `fetch_repository_branches`; typed bindings regenerated. The FFI crate is not touched (unmaintained). |
| Collaboration | A commit changes HEAD, so presence (`branch @commit`) updates and a pushed branch becomes reachable for others' "match their version". No change needed there. |

Risks to state to the user: (a) with hooks off, a repo's `pre-commit`, `commit-msg` or `pre-push` hook does not run (Q1); (b)
commit and push change Git history on the user's behalf: bound by revision, explicit buttons, never forced; (c) a push sends the whole branch, so the sheet names the other commits it carries; (d) repository-local
`filter` drivers are reset by policy, so a path that depends on one (rare in specification folders) would be committed unfiltered.

## 5. Increments

1. **Commit and push from the specification** (the requested feature). Core: snapshot fields, `specification_changes`, commit, push, policy, typed errors, tests in `repository/tests.rs` using `test_support/git.rs` with a local bare remote. Desktop: the "Commit and push…" item in the specification right-click menu, the commit sheet, the palette commands, the header's state line and **Push** in the Git dialog. Docs: `docs/features/repositories.md` (and `projects-and-catalog.md` for the menu item). E2e: extend `repository.scenario.mjs` (edit a specification, commit it, push to the bare remote, read it back).
2. **Find and switch** (3.5 and 3.7): the branch switcher popover, palette groups, the switch-with-changes sheet. Needs the branch facts row of section 4. This is the increment that answers "search for branches".
3. **Branches and Worktrees redesign** (3.3, 3.4, 3.6): master/detail, People group, `repository_branch_comparison`, the unified `New branch…` form, Done removal. Split `RepositoryDialog.tsx` (628 lines) into `CurrentCheckout`, `BranchesTab` and `WorktreesTab` at the start.
4. **Optional:** per-worktree changes chips.

Validation per increment (not run; this document is proposal-only): `pwsh scripts/test-core.ps1 -p peer-spec-core repository`,
`cargo test -p peer-spec-desktop`, `npm test` in `desktop/` (`src/features/repositories/`), then
`pwsh scripts/run-desktop.ps1 -BuildOnly` and `node scripts/e2e/run.mjs repository`. Real-window check at 1200×800 and 900×600, light and dark.

## 6. Decisions needed

| Q | Question (visible effect) | Recommendation |
|---|---|---|
| Q1 | Peer Spec runs every Git command with the repository's hooks switched off. If your repo has a hook that checks commit messages or runs checks before a push, it will **not** run when you commit or push from Peer Spec. Keep that, or run hooks for commit and push? | Keep hooks off and say so in the info popover. A hook that waits for input or edits files would hang or surprise a window with no terminal. |
| Q2 | Saving covers one specification's folder; code and config files elsewhere in the repository are never committed from Peer Spec. Right? | Yes. Peer Spec commits specifications; everything else stays in your usual Git tool. |
| Q3 | When a branch has no upstream and the repository has several remotes, which remote does **Publish branch** use? | The branch's configured remote, else `origin`, else ask once in a small menu. |
| Q4 | Committing while on `main`/`dev`: block, warn, or nothing? | Nothing blocks; a one-line caption "You are on main" next to the message field. |
| Q5 | When the branch has commits of its own and the remote moved, Peer Spec only fast-forwards or refuses; merging or rebasing is done in your Git tool. OK for the first version? | Yes. It never merges, stashes, discards or force-pushes. |
| Q6 | Other people's branches only appear after **Fetch**. Fetch automatically when the window regains focus (at most every 10 minutes)? | Off in the first version; one click **Fetch** with the last-fetch time. Reading stays passive. |
| Q7 | A specification with no folder of its own (a single file among other documents): can it be saved from its right-click menu? | Only a specification with its own folder gets the menu item; the dialog header count still reports other changes. |

After Q1–Q3 I would implement increment 1 only, then stop and report, per the one-increment rule.

## 7. What other apps do (summary; table with decisions is frame 8 of the mockup)

Checked in the apps' own documentation (labels in the live apps may differ): **GitHub Desktop** (branch menu with filter and Recent; leave-or-bring changes on switch; one toolbar button for Fetch origin then Pull origin; new branch asks for a base), **VS Code** (Commit and Commit & Push; Publish Branch without an upstream; Sync Changes pulls then pushes; branch picker with search in the status bar), **Tower and GitKraken** (worktrees in the sidebar with badges; GitKraken checks out a pull request into a new worktree), **Obsidian Git** (notes in Git for non-developers: scheduled commit-and-sync, a history view; a pull conflict stops with a notice). Not verified and therefore not relied on: how GitBook, Notion and Fork handle versions or worktrees.

Taken: filter plus Recent, base-branch picker, one state-driven header button, explicit Commit and Commit and push, Publish branch, picker in the footer row, worktree-first for other people's work, stop-and-explain on conflict. Left out on purpose: stash, Sync Changes (hides a merge), auto-commit.
