# ADR-002: One branch list, names only, worktrees as badges

Status: Proposed (2026-10-24), recorded with the user's decisions D3, D4 and D10.

## Context

The current dialog lists branches and worktrees as two separate searchable lists, and branch rows swap their buttons
(Switch, Open worktree, New worktree…) depending on whether a worktree holds the branch. Search results in other
places would add a third list. The user asked that search look for branches alone, show which worktree holds a branch
when it appears, never show people in search, and offer checkout choices from a menu opened by clicking the branch.

## Decision

A single pure model (`branchListModel`) produces the rows, ordering, highlighting, badges and menu items for the
footer popover, the command palette step and the dialog's Branches tab. Rows are branch names; a branch held by a
worktree carries that worktree's folder name as a badge. A click, right-click, Space or Shift+F10 opens the row's menu;
Enter runs its first item. The Worktrees tab remains the place that lists worktrees.

## Consequences

- One matcher and one order, so a person learns it once; a change is made in one place and tested in one file.
- Worktrees are not search results; finding a worktree is done on the Worktrees tab or through its branch.
- Buttons that changed meaning with the selection are gone; the menu's first item is the default and the menu items
  are generated per state, so an unavailable action (Check out here for a held branch) is absent rather than disabled.
- Authors and avatars are not part of the branch list; they return with the commit list in version 2.
