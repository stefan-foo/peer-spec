# SPEC-035 tasks

The branch is `feature/SPEC-035-agent-access-and-tools`. It was cut from the SPEC-034 feature branch; SPEC-034 will be
merged into it again once its validation finishes.

## Lane rules

- Every lane works in its own worktree, with its own `npm ci --ignore-scripts` and its own
  `PEER_SPEC_TARGET_DIR=%LOCALAPPDATA%\pst-<lane>`. Never use junctions.
- Interface lanes run only `npm run typecheck`.
- Only one lane at a time builds Rust or runs cargo or e2e.
- All other validation happens in one session after the implementation.

## Tasks

| ID | Task | Decisions | Lane | State |
|---|---|---|---|---|
| T1 | Interface simplifications that need no core change | D9 (except A3 and A8's Access parts) | ui-simplify | in progress |
| T2 | Change card and review page redesign, with preview for designs and extension files; failure row (A11) | D8, D9 A11 | ui-changes | in progress |
| T3 | Core Access: type, settings, discussion preferences, migration and schema, provider mapping, commands allowance, approval cards, removals; bindings | D1–D4, D6 | core-access | implemented (branch `spec035/core-access`; see T3 notes) |
| T4 | Core in-place turns: snapshot, turn change, Undo for a turn and a file, validators after the turn, one in-place edit turn per specification | D5, D10 | core-inplace | pending (after T3) |
| T5 | Access interface: composer chip, Settings › Agent, removal of the approval interface and conflict handling, Undo wiring into T2's card and page | D1–D3, D5, D6, D9 A3 and A8 | ui-access | pending (after T3, T4) |
| T6 | MCP server, probes, `look_at_design`, "Viewed an image" row, removal of the look-again machinery | D7 | core-tools | pending (after T4) |
| T7 | Add-on notes and scenarios | D10 | with T4 and T5 | pending |
| T8 | Validation, docs, review, merge | all | main session | pending |

## T3 notes

**Interim semantics until T4 and T5.**

- **Edit automatically** still uses the automatic application of the proposal. Any error, or an affected file edited since the run started, leaves the change for review. In-place edits with Undo (D5) are T4.
- The composer has no Access menu yet; `Composer.tsx` carries a `T5:` marker where it goes. The seed has host commands (`access_seed`, `save_access_seed`) but no Settings row.
- **Codex Full access** is `approval_policy = "never"` with Codex's writable roots and the deny entries kept. Codex's sandbox still keeps the repository read-only and writes inside its roots; Codex never writes elsewhere, even at Full access.
- **Claude Code** gets Bash in every workspace turn, with no allow rule. Without a sandbox (Windows), each command reaches `can_use_tool` and is decided by the discussion's access and allowance. With a sandbox (macOS), only sandboxed commands run.
  - In a project discussion, the write hook leaves a write outside the project undecided (an empty response), so that Claude Code asks through `can_use_tool`. This is covered by a unit test only, not with a real Claude Code.
- `WorkspaceOwner::Reconciliation` stays as a legacy owner name. Older rows may still name it; it is never current.

**Codex probe** (codex-cli 0.160.0, Windows, on disposable folders):

- A `:root = "write"` profile fails with a sandbox setup error.
- `:root = "read"` with writable roots and `approval_policy = "never"` works.
- Danger-full-access is therefore not used.

**Migration.** Schema 46 → 47 moves the stored edit approval into `access`; see `docs/features/agent-and-proposals.md#access`.

- Removed settings keys are ignored and gone after the next save.
- `agent-edits.json` is adopted once and then removed.
- `navigator_pinned` and `inline_chat_rail_docked` were not removed: the interface still reads and saves them (`useWorkspaceLayout.ts`).

**Left for T5.**

- The e2e scenarios that drive removed controls need updating:
  - `opencode-approval` (Allow all);
  - `settings` (the Approvals pop-ups);
  - `conversation-steps.mjs` and `design-result` (`save_specification_automatic_edit_approval`);
  - `fake-provider.mjs` (Auto review policy).
- `composer-approvals` was deleted.
- Activity's **Options** dialog was removed: Conflict handling was its only setting.
