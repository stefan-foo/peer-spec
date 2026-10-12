# Analysis — SPEC-016 Agent workspace

Status: investigation record, 2026-10-12. Sources were read on that day; claims marked (unsourced) were not.

## 1. What Peer Spec does today

- The agent never writes the specification. Each run copies the specification into
  `agent-runs/<run_id>/capture/specification/` and gets a writable `scratch/` folder; the live specification and the
  repository are read-only (`crates/peer-spec-core/src/agent/capture.rs:933-944`, `providers/codex/policy.rs:325-382`).
- Codex runs with `approvalPolicy: never` and a custom `peer-ask` permission profile, a `filesystem` map of
  read/write/deny entries rather than Codex's `workspace-write` preset (`providers/codex/thread.rs:199-201`,
  `policy.rs:501-521`); scratch under the data directory is already a write entry under a read grant, so that
  combination is known to work.
  Claude Code runs with `--permission-mode dontAsk --restricted --tools Read,Grep,Glob`
  (`providers/claude/invocation.rs:8-20`); it has no write tool at all (SPEC-010 E13).
- Edits come back in the **structured result**: per file, `after_source`, `replacements` (`{before, after}`, `before`
  unique) or `staged_file` (SHA-256-pinned file under `scratch/proposals/`) with `expected_revision`
  (`agent/output.rs:318-345`, `agent/text_edits.rs`). The instruction that explains this is about 200 words per
  provider (`agent/capture.rs:1171-1175`), dense with format rules the agent must satisfy.
- Posting a message in a discussion rejects its outstanding proposals (`conversations.rs:1713-1721`); a successor
  proposal removes its predecessor from review (`review/presentation.rs:108`).
- `review.rs:378-589` validates the result: existing captured files only ("New, renamed or deleted files require a
  scope-preview workflow that is not yet available", `review.rs:474`), Markdown and configuration text, 2 MiB per
  file, 4 MiB per proposal, 2,000 entries.
- Evidence: `proposals.evidence` holds the inventory and `replacements: {relative_path, before_digest, after_digest}`;
  bytes live in the content-addressed object store; no diff is stored (`review/types.rs:225-238`).
- Acceptance: `source_changes.rs` reserves, stages under `<spec>/.peer-spec/<op>/`, swaps (macOS: atomic exchange;
  Windows: move-aside then install, ADR-003), verifies, settles; interrupted operations become recovery blockers
  (Complete, Revert, Abandon). Block acceptance exists (`review.rs:213`). Revert exists only inside recovery.
- Guests (SPEC-009) send `RemoteEdit {relative_path, base_digest, after_source}` (`collaboration/share.rs:379`).
- SPEC-001 ADR-003 ("app-owned agent file tools") was **rejected by the user**: shell and scripts must stay available.

The structured edit contract was built when the Codex sandbox could not be trusted to confine writes (ADR-003's
evidence). It is provider-specific (Claude Code reimplements it), brittle (unique `before` strings, size caps, schema
refusals), and it is the reason agents cannot create files.

## 2. Provider primitives (official docs, 2026-10-12)

| Need | Codex app-server | Claude Agent SDK / CLI |
|---|---|---|
| Approval before an edit or command | `item/fileChange/requestApproval`, `item/commandExecution/requestApproval` (decisions accept, acceptForSession, decline, cancel); `approvalPolicy` never / on-request / granular | `canUseTool` callback; `PreToolUse` hook (allow, deny, ask, defer); permission modes default, acceptEdits, plan, bypassPermissions, dontAsk, auto |
| Confining writes | OS sandbox: `read-only`, `workspace-write` (`writableRoots`), `danger-full-access`; `.git`, `.agents`, `.codex` read-only inside writable roots | File tools gated by permissions (cwd + `additionalDirectories`, `Edit(path)` allow/deny rules); Bash sandbox OS-enforced on macOS/Linux/WSL2, **not on native Windows** |
| Seeing the turn's changes | `turn/diff/updated` (aggregated unified diff per turn); `fileChange` items with per-file diffs | No diff event; `tool_use` blocks for Edit/Write; hooks `PostToolUse`, `FileChanged` |
| Rollback | None documented; `thread/revert` is conversation-only; vendor says use git | `rewindFiles(uuid)` restores files to a user-message checkpoint; tracks Write/Edit/NotebookEdit only, not Bash, subagents or external edits; "not a replacement for version control" |
| Worktrees | Codex app keeps managed worktrees under `$CODEX_HOME/worktrees`, snapshot before delete | Claude Code desktop opt-in worktree sessions under `.claude/worktrees/` |

Sources: learn.chatgpt.com/docs/app-server, learn.chatgpt.com/docs/agent-approvals-security,
learn.chatgpt.com/docs/environments/git-worktrees, github.com/openai/codex (codex-rs/app-server/README.md),
code.claude.com/docs/en/agent-sdk/permissions, …/hooks, …/file-checkpointing, …/sandboxing, …/checkpointing.

## 3. How agent hosts review and roll back (2026)

| Product | Agent writes to | Review | Rollback | Granularity |
|---|---|---|---|---|
| Zed agent panel | working tree (unsourced) | after the turn: Review Changes multibuffer | Restore Checkpoint per message | hunk |
| Cursor | working tree (unsourced) | after the turn | local checkpoints, separate from git | whole state |
| Cline / Roo / Kilo | working tree | auto-approve + compare checkpoint | shadow git per tool use | per message/step |
| Conductor, Superset, Crystal, Vibe Kanban | git worktree per task | end: diff then PR | git | file / PR |
| Jules, Copilot coding agent | cloud branch | plan approval up front (Jules); PR at the end | git | PR |
| Codex desktop app | working tree or managed worktree | after the turn: Unstaged / Last turn / Staged / Commit / Branch scopes, inline comments | revert all / file / hunk via git | hunk |
| Claude Code desktop | local or worktree session | Manual (per edit), Accept edits (review after), Plan; diff viewer with line comments | worktree / branch | per edit or whole diff |

Sources: zed.dev/docs/ai/agent-panel, cursor.com/docs/agent/overview, docs.cline.bot/features/checkpoints,
conductor.build/docs, jules.google/docs, docs.github.com (coding agent), learn.chatgpt.com/docs/code-review,
code.claude.com/docs/en/desktop.

Converging patterns: the agent writes real files with its own tools; isolation comes from *where* (a snapshot of the
tree, or a worktree/copy per task); the review unit is the turn; accept/revert per file or hunk; a cheap app-level
snapshot for undo plus git for durable history; cloud agents end in a PR.

## 4. Why copy-then-diff rather than live-tree-with-snapshot

Live-tree-with-snapshot (Zed, Cline) suits one person editing one working tree. Three Peer Spec requirements rule it
out for specifications:

1. **Guests.** The guest's agent runs on the guest's machine (SPEC-015 D4); it cannot write the host's folder. A
   derived proposal is a change object that travels; a live edit is not.
2. **Inline review in the document** (SPEC-015 REQ-092) needs the canonical text plus the changes against it. With a
   live tree the canonical text is already overwritten and the reverse diff would have to be rendered to pretend it is
   not.
3. **Immutable evidence.** Canonical files change only through reviewed acceptance, with before and after kept. A
   live tree inverts this: the write happens first and the record is reconstructed afterwards.

Copy-then-diff keeps the object store, the journal, the recovery blockers and the review UI. It is the
"worktree per task" pattern with the app's own snapshot instead of git, because specifications need not sit in a
repository. For "Implement this specification" (a later specification) the workspace *is* a git worktree, and
promotion is a commit or PR: one principle, two workspace kinds (D9).

## 5. Why not per-edit approval

Both vendors expose it, and both steer hosts away from it in favour of auto-accept plus a diff after the turn. Per-edit
prompts cost an interactive round trip per file, break the Single worker and queued modes (nobody is there to answer),
and give no safety the workspace boundary does not already give. The workspace is the sandbox; the diff is the review.

## 6. Commands and scripts

The derived proposal does not care how a byte changed: a script, `sed`, a rename or a subagent all show up the same
way. This is stronger than Claude Code's own rewind, which sees only its edit tools. The only question is whether a
command can write *outside* the workspace: Codex's sandbox confines it on every platform; Claude Code's sandbox
confines it on macOS and Linux and not on native Windows (SPEC-010 E3). Hence D5.

## 7. Mid-turn messages: verified on Claude Code 2.1.293 (2026-10-12)

Probe: `claude -p --input-format stream-json --output-format stream-json --verbose --model haiku --allowedTools
Read,Glob` in a scratch folder with six files; message 1 asked for six separate `Read` calls; after the first
`tool_use` two more user messages were written to stdin (script kept in the session scratchpad, `steer-test/run.mjs`).

- Both extra messages were read inside the running turn at the next tool boundary (the model stopped after the third
  file and obeyed the second message in its answer); one `result` with `num_turns: 4` and
  `user_message_uuids: [msg1, msg2]`.
- With `priority: "next"` on one and `"later"` on the other: the first was merged into the running turn, the second
  started a second turn by itself after the first `result` (`user_message_uuids: [msg3]`).
- Each stdin message produced `command_lifecycle` events (`queued`, `started`, `completed`) keyed by the uuid sent;
  `system/init` listed `msg_lifecycle_v1`, `interrupt_receipt_v1`, `interrupt_cancel_queued_v1`,
  `interrupt_send_now_v1` among the capabilities. No echo of the user message itself appears without
  `--replay-user-messages`; the lifecycle events and `user_message_uuids` are the delivery evidence.

Documentation (code.claude.com/docs/en/interactive-mode, agent-sdk/typescript `SDKUserMessage.priority`,
agent-sdk/streaming-vs-single-mode, agent-sdk/agent-loop, headless): Enter while working queues and injects at the
next tool boundary; Escape interrupts; queued messages go out in order and leftovers start the next turn; `priority`
`next` / `later` / `now`; merged messages reported in `user_message_uuids`; no documented queue limit.

The probe ran without Peer Spec's own invocation flags (`--restricted`, permission mode, `--json-schema`,
`--resume`); the implementation's proof repeats it under contract 2 (tasks T14).

## 8. Risks found during analysis

- Claude Code permission evaluation order (hooks → deny → ask → mode → allow → `canUseTool`) and whether `dontAsk`
  with allow rules or `acceptEdits` with deny rules keeps Edit/Write confined to cwd under `--restricted` (which
  treats `--add-dir` roots as working directories) needs a runtime check with the real binary before the contract
  version is fixed (design DD-08, tasks T6). Bash for Claude Code cannot coexist with `--restricted`, hence the
  user setting (D13).
- Codex: the working directory moves into the data directory, outside any project trust; the enforcement probe must
  be rewritten for the new grant (tasks T5).
- The move-aside and exchange paths gain install-without-original and move-aside-without-install shapes; the
  classification table must be re-proven with crash injection on both platforms (tasks T4).
- Guests: a new guest sending additions to an old host would fail its strict decoding; hence an optional capability
  with withholding, not a version bump (REQ-106.2).
- Continuity boundaries compare the permission override and the working directory, so the grant must be identical
  for Ask and Request edit turns of one context (REQ-105.1).
- Revert must be built from what acceptance actually wrote (relocated merges, partial blocks), which the operation
  evidence records, not from the proposal's base (REQ-103.2).
