# How other harnesses undo an agent's in-place edits (2026-11-03)

This research was done by a Sonnet subagent. Sources:

- Claude Code checkpointing docs
- Cline checkpoints docs
- Cursor checkpoints docs
- Zed agent panel docs
- OpenCode TUI docs
- Aider git docs
- Codex code-review docs and openai/codex PR #19481
- t3code `apps/server/src/vcs/GitVcsDriver.ts`

| Tool | In place | Rollback | Conversation | Limits |
|---|---|---|---|---|
| Codex app | yes | review pane: revert all, a file or a hunk; turn undo (ghost commits) removed 2026-04-28 | not rewound | needs Git; the pane shows every uncommitted change |
| Claude Code | yes | `/rewind`: a checkpoint per prompt | files, conversation, or both | only its edit tools are tracked; Bash is not; 100 checkpoints, about 30 days |
| Cursor | yes | Restore checkpoint per message | files only | local checkpoints, not version control |
| Cline / Roo | yes | a shadow Git repository, a checkpoint per tool use; Compare | files, task, or both | storage cost on large repositories |
| T3 Code | yes | a checkpoint commit per turn under a Git ref (untracked files included); whole checkout | files and provider turns together | refused on shared workspaces |
| Aider | yes | a commit per edit; `/undo` | not rewound | `--no-git` gives no undo |
| Zed | likely | Restore checkpoint; review per hunk after the fact | unknown | depends on the agent |
| OpenCode | yes | `/undo` / `/redo` per exchange | both | needs Git |

## Synthesis

- **Edits land in place everywhere.** Safety comes from a snapshot taken before the turn (Cline takes one before each tool
  use).
- **Review happens after the fact**, as a diff against the snapshot. Undo is per turn; per-file and per-hunk revert exists
  where a diff view is built. No tool uses "copy, then accept".
- **Rewinding the conversation is optional.** Cursor restores files only.
- **Snapshots cover only what the tool sees:**
  - Claude Code misses changes made through Bash.
  - Git-based tools need a Git repository.
  - A whole-tree restore is unsafe when the person also edited the files: T3 Code refuses it on a shared workspace, and
    Claude Code limits it to the files it touched.

## For Peer Spec

- **Snapshot and restore without Git.** Peer Spec already has the parts: the object store, local history, and the journaled
  file replacement of `own_changes` and `review`.
- **Snapshot before each automatic turn.** Snapshot the files of the folder the turn may change. A diff of that folder after
  the turn also catches edits made through Bash.
- **Revert only what the turn changed.** Undo restores the files that still hold the agent's version, and asks about a file
  the person changed since.
