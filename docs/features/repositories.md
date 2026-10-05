# Repositories

Git branches and worktrees.

## Managed worktree folders

New Git worktrees get a unique folder under the active data directory’s `worktrees` directory automatically; no path entry or manual folder creation is needed. In the worktree creation sheet, click Source branch to search local and remote branches; choose a result by clicking it or using arrow keys and Return.

## Branches and worktrees

Click the **Git branch status row** at the bottom of the project sidebar, or the project menu's **Git branches and worktrees…**, to browse local/remote branches and worktrees in a centered native sheet. Use Done or Escape to close it. Select a branch, then use the persistent **Switch branch**, **Open worktree…** or **New worktree…** buttons. **New branch in current worktree** expands branch creation; **Fetch branches** explicitly updates remote information. While a fetch, branch switch or worktree open, create or delete runs, **Cancel** stops it; a cancelled command is not shown as an error. A failed fetch says whether to check the network connection or credentials. The worktree sheet previews committed specs before checkout: select the specs to show and choose a new worktree folder, or open an existing worktree. A branch already checked out requires a new branch name or an explicit detached HEAD for another worktree. Your feature stays in its original worktree. **Visible specifications…** saves a separate sidebar subset for each worktree. After a colleague's spec is merged, open its version from `dev` and close the review project; its source-bound review history and Git folder remain retained. To remove a finished linked checkout from disk, open another worktree, choose **Worktrees → Delete worktree…**, and confirm the folder. Deletion keeps the Git branch and discussion history, closes affected projects, and refuses local changes (including untracked/ignored files), locked/main/current worktrees, active agent work and unsaved corrections. Run `scripts/test-native-repositories.sh` for the focused workflow checks and `scripts/test-native-repositories.sh --ui-only` for native sheet containment and transition checks at 1280×820 and 900×600.
