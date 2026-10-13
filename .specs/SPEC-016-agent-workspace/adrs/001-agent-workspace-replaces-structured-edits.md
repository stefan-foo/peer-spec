# ADR-001 — The agent workspace replaces the structured edit contract

Status: **Proposed, 2026-10-12 (fifth draft).** Awaits the user's review with SPEC-016's requirements.

## Context

Agent turns that may edit a specification return their edits inside the provider's structured result: per file a
full text, a list of unique `before`/`after` replacements, or a SHA-256-pinned file staged in a scratch folder
(`agent/output.rs`, `agent/text_edits.rs`). The core validates that description against a captured copy and turns it
into a proposal. New, renamed and deleted files are refused.

This contract dates from the time Codex's sandbox could not be trusted to confine writes (SPEC-001 ADR-003's
evidence). It is provider-specific (Claude Code has to be taught it separately), brittle (unique `before` strings,
size caps, schema refusals), and the reason an agent cannot create a file. Codex's sandbox now confines writes on every
platform Peer Spec supports; Claude Code confines its edit tools by permission rules and its commands by an OS sandbox
on macOS and Linux (to be proven at the gate, SPEC-016 G2). Every current agent host reviews a turn's changes as a
diff of files the agent wrote itself.

SPEC-001 ADR-003 (app-owned file tools, with the core as the only writer during the run) was rejected by the user:
shell and scripts must stay available to the agent.

## Decision

The agent edits a **workspace**: a private copy of the specification owned by the core, one per editing-capable agent
context, the working directory of every turn of that context and the only non-temporary location its tools and
confined commands may write. When a turn ends the core derives the proposal from `diff(workspace, base)`: modified,
added and deleted files (renames presented from a matching pair). The structured result keeps the answer, the
rationale and the reconciliation decision and loses the edit list and the predecessor; the core assigns the
predecessor. Review, acceptance, block acceptance, auto-accept, conflicts, journalled installation and recovery are
unchanged in principle and extended to added and deleted files with the existing journal step kinds. Every applied
proposal can be reverted through an inverse proposal built from the applied operations' evidence and applied by the
same path. Synchronization of the workspace is lazy, at the next turn's preparation, outside the serialized writer;
decisions only mark it. Posting a follow-up no longer rejects a pending proposal; the next turn revises it.

Where the provider cannot confine commands (Claude Code by default, and always on Windows), the turn gets edit tools
only; a user setting enables Claude Code commands where its sandbox exists. Per-edit approval prompts offered by the
providers are not used. Pre-upgrade agent contexts are ended rather than migrated. Messages sent during a turn follow
one core-owned rule for every provider (queued for the running turn, delivered between tool calls in batches,
leftovers start the next turn; verified against Claude Code 2.1.293), replacing SPEC-010's interrupt-then-queue
steering for Claude Code.

## Alternatives considered

- **Live specification folder with a snapshot** (Zed, Cline). Rejected: a guest's agent cannot write the host's
  folder; inline review needs the canonical text plus changes; the write would precede the record. See analysis §4.
- **Per-edit approval through provider callbacks.** Rejected: an interactive round trip per file, incompatible with
  queued and Single-worker modes, no safety beyond the workspace boundary. See analysis §5.
- **Keep the structured contract and add create/delete/rename to it.** Rejected: it keeps every weakness and adds
  more schema the agent must satisfy; the derived diff gives the same information from bytes.
- **Working directory stays the live specification folder, workspace as write target.** Rejected: agents edit the
  folder they are in; a split would produce refused writes and confusion. The cost (Codex's instruction-file discovery
  and relative links into the repository) is paid by supplying the instruction files and the real paths explicitly.
- **Eager synchronization after each decision.** Rejected: it would copy files under the writer or inside a
  decision, and would overwrite a running turn's workspace.
- **Git worktree for specifications.** Rejected for this specification: specifications need not sit in a repository
  and the core already has an object store and journal; kept as the later workspace kind for implementation runs.

## Consequences

- One schema upgrade (entry kinds, a new digest domain, `revert` origin, `agent_workspaces`, every context closed);
  older builds refuse the upgraded store; existing agent sessions end.
- Both providers' contract versions and the containment policy version change; the enforcement probe and the matrix
  property change with them.
- The collaboration wire edit gains a kind behind an optional capability; peers without it have additions and
  deletions withheld with a notice.
- Preview, relocation, blocks, journal payloads and the recovery classification gain a kind; no new step kinds.
- Disk: a workspace per editing context (bounded by today's 200 MiB per specification); Synced workspaces are
  reclaimable cache under a budget; base objects are referenced by the record.
- Both platforms are written together behind `platform/`; macOS runs of the tests and the Swift binding regeneration
  are deferred to an Apple Silicon host, best-effort.
- Future "Implement this specification" work reuses the same principle with a repository worktree as the workspace.

## Related records

- [SPEC-001 ADR-003 — App-owned agent file operations](../../SPEC-001-local-macos-workbench/adrs/003-app-owned-agent-file-tools.md), rejected; its reason (keep shell and scripts) is honoured here.
- [SPEC-002 ADR-001 — Per-specification editing authority](../../SPEC-002-agent-editing-coordination/adrs/001-per-specification-editing-authority.md), unchanged.
- [SPEC-008 ADR-003 — Portable source application](../../SPEC-008-tauri-desktop/adrs/003-portable-source-application.md), extended; [SPEC-008 ADR-004 — Uniform agent containment](../../SPEC-008-tauri-desktop/adrs/004-uniform-agent-containment.md), whose policy gains the workspace as its one writable grant; [SPEC-008 ADR-006 — Central platform module](../../SPEC-008-tauri-desktop/adrs/006-central-platform-module.md), kept.
- [Requirements](../requirements.md), [design](../design.md), [analysis](../analysis.md).
