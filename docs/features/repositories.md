# Repositories

Git branches and worktrees.

## Managed worktree folders

New Git worktrees get a unique folder under the active data directory’s `worktrees` directory automatically; no path entry or manual folder creation is needed. In the worktree creation sheet, click Source branch to search local and remote branches; choose a result by clicking it or using arrow keys and Return.

## Branches and worktrees

Click the **Git branch status row** at the bottom of the project sidebar, or the project menu's **Git branches and worktrees…**, to browse local/remote branches and worktrees in a centered native sheet. Use Done or Escape to close it. Select a branch, then use the persistent **Switch branch**, **Open worktree…** or **New worktree…** buttons. **New branch in current worktree** expands branch creation; **Fetch branches** explicitly updates remote information. While a fetch, branch switch or worktree open, create or delete runs, **Cancel** stops it; a cancelled command is not shown as an error. A failed fetch says whether to check the network connection or credentials. The worktree sheet previews committed specs before checkout: select the specs to show and choose a new worktree folder, or open an existing worktree. A branch already checked out requires a new branch name or an explicit detached HEAD for another worktree. Your feature stays in its original worktree. **Visible specifications…** saves a separate sidebar subset for each worktree. After a colleague's spec is merged, open its version from `dev` and close the review project; its source-bound review history and Git folder remain retained. To remove a finished linked checkout from disk, open another worktree, choose **Worktrees → Delete worktree…**, and confirm the folder. Deletion keeps the Git branch and discussion history, closes affected projects, and refuses local changes (including untracked/ignored files), locked/main/current worktrees, active agent work and unsaved corrections. Run `scripts/test-native-repositories.sh` for the focused workflow checks and `scripts/test-native-repositories.sh --ui-only` for native sheet containment and transition checks at 1280×820 and 900×600.

## Desktop app (Windows and Linux)

The Git dialog of the desktop app (the navigator's Git row, a project's ⋯ menu or the app menu's **Git branches and worktrees…**) follows the same flows. Reading never fetches or changes anything; every change is a button.

- **Fetch branches** downloads from the remotes. **Switch branch** (on a branch no worktree uses) changes the files of the current worktree; **New branch in current worktree** creates and switches. **New worktree…** and, for a branch that already has a worktree, **Open worktree…** open the worktree sheet: source branch, new branch or detached copy, and the committed specifications to show (read from Git objects, so nothing is checked out yet). **Create worktree** puts the folder under the data directory's `worktrees` directory. On the Worktrees tab, **Open worktree** opens a listed folder as a project (then asks which specifications to show) and **Delete worktree…** asks the core what it would remove, then confirms; the confirmation starts on Cancel. Deleting keeps the branch and discussion history and closes the projects inside it.
- **A commit instead of a branch.** Opened from another person's code menu in a shared specification ([Collaboration](collaboration.md)), the worktree sheet can start on a commit your repository holds: it shows **Source commit** with the short hash, checks the commit out detached, or as a new branch when you name one, and previews the specifications committed there. A commit the repository lacks is refused before Git creates anything. Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- a_commit_opens`.
- **Progress and Cancel.** One command runs at a time. Its status shows Git's phase and percentage as the core reports it, and **Cancel** (or Escape) stops Git. A stopped Git command is reported by the core as an interruption, not as a clean cancellation, and its message names any `index.lock` or ref lock files left behind and what to do; the dialog shows that text as it is. Nothing is deleted for you.
- **After a command** the dialog reads the repository again and the navigator reads the catalog again; a refused command (changed branch, agent running, local changes, a locked worktree) shows the core's reason.
- **Ending the app (Windows).** Every Git and agent process the app starts ends with it, even when the app crashes or is ended from Task Manager, so no suspended `git.exe` is left behind. Files and folders opened from the app (default application, show in Explorer) are started outside that group and stay open after the app quits. If the app cannot set this up, it logs a warning and runs as before. Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core platform::windows::process`.
- Validation: `cargo test -p peer-spec-desktop` and, in `desktop/`, `npm test` (`src/features/repositories/`). On macOS the native flows are covered by `scripts/test-native-repositories.sh`.

## Native progress

Fetch, switch and worktree operations show the core's current phase, with determinate progress
when the core provides a total. Only the active operation identity can update the bar; late or
unrelated notices are ignored. Cancel keeps the core's interruption and leftover-lock diagnostic.
Focused check: `scripts/test-native-adaptation.sh` (local Git fixture, no network) and
`scripts/test-native-repositories.sh`.
