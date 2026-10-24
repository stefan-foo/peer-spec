# ADR-001: Deleting a worktree resolves what Peer Spec holds instead of refusing

Status: Proposed (2026-10-24), recorded with the user's decision D7.

## Context

Today (`repository/deletion.rs`) deletion removes only a clean, unlocked linked worktree and refuses when a project is
open, an agent is working, the folder has local changes (including untracked and ignored files), the worktree is
locked or current, or corrections are unsaved. The user asked that a worktree Peer Spec itself uses must still be
deletable, and that the app must never end in a bare "error deleting".

## Decision

Deletion is confirmed once, with the effects listed, and then Peer Spec does what it needs: it stops the agents
working in the checkout, closes its projects there (the window moves to the main worktree when the current one is
deleted), discards uncommitted changes and unsaved corrections that the confirmation listed, removes a lock, and runs
`git worktree remove --force`. Only the main worktree is refused. Files another program still holds are reported by
name with **Try again**; a missing folder offers **Remove record**. The branch, discussions and source history are
kept, as before.

## Consequences

- The earlier safety was a set of refusals; the new safety is the confirmation (Cancel is the default) and its
  explicit file list. A discard is irreversible, so the list is bounded but never hidden.
- The core gains an effects plan, an agent-cancellation wait and a forced removal; policy gains `Unlock` and `Prune`.
- Conflicts with SPEC-008's deletion rules are resolved in favour of this decision (SPEC-008 stays unedited).
- Windows sharing violations are retried for a bounded time before they are reported; macOS and Linux do not need
  the retry.

## Rejected

Refusing with a reason (the user does not want to be told to do Peer Spec's own cleanup), a "Force delete" second
button (two buttons for one intent), and deleting the branch with the worktree (the branch holds the work).
