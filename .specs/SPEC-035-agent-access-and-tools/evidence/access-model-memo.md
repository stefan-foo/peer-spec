# Agent access model: advisor memo (2026-11-02)

A Fable advisor wrote this memo in answer to the user's request: "more freedom for agents; maybe edits outside the
specification; a setting like Approve / Full access; copy vs. full access vs. copy-but-read-outside; cleaner, more
elegant". Paths are relative to the repository.

## Today

Six overlapping concepts:

- **Approval mode** (`Ask` / `Auto review` / `Full access`), set per provider (`agent/types.rs:164-185`,
  `agent/persistence.rs:161-196`, `agent/approvals.rs:56-66`). It appears in Settings → Providers, on a composer chip and
  as "Allow all" on cards.
- **The private copy** (`agent/workspace.rs`), from which proposals are derived.
- **Auto-accept edits**, in three places:
  - the app default `agent-edits.json`;
  - per specification, `editing_specs.automatically_apply_edits`;
  - per discussion, `ComposerPreferences.automatically_apply_edits`.

  The value is resolved in `capture.rs:2030-2039`.
- **"Allow Claude Code to run commands"**, a Claude-only switch (`claude/invocation.rs:160-250`).
- **Web access**, per provider.
- **Containment**: denied credential reads, `containment.json`, the probe, policy version 3 (`agent/policy.rs`).

Inconsistencies:

- "Full access" is not full access: edits stay in the copy. It means "allow every card and read anywhere".
- Codex reads anywhere in every mode; Claude Code and OpenCode read anywhere only under Full access.
- Auto review exists for only two of the three providers.
- Only Claude Code has a commands switch. On Windows, Ask still runs Bash without a sandbox and without asking.
- Auto-accept is a fourth control, living in three places.

## Recommended model: one control, "Access"

These rules hold at every level:

- The agent reads anywhere except credential paths and Peer Spec's store.
- Web access stays a separate switch.

| Level | Edits land | Writes | Commands | Approval cards |
|---|---|---|---|---|
| **Review changes** (default) | private copy → proposal you review | copy + scratch | allowed where sandboxed; ask per call where not (OpenCode; Claude Code on Windows) | ask |
| **Apply changes** | private copy → applied at once; deletions, renames and large changes are still held (`review.rs:1155`) | copy + scratch | as above | ask |
| **Full access** | directly in the specification and project (no copy, no proposal); recorded in local history so Version history and Revert work | anywhere except denied paths | allowed; sandboxed where a sandbox exists | none; a blocked action fails and the agent is told |

**References:** Claude Code's default, acceptEdits and bypassPermissions modes; Codex's approval policies `on-request`,
`on-request` and `never` with `danger-full-access`.

**Provider mapping** (each provider enforces the level itself):

- **Codex:** levels 1–2 stay as today (`peer-ask`, `on-request`, `user` reviewer). Level 3 uses `approval_policy = "never"`
  and a root-write profile that keeps the existing deny entries. If Codex refuses that profile, the fallback is
  `danger-full-access`. **Probe this first.**
- **Claude Code:** every root is always passed with `--add-dir`.
  - Levels 1–2: `default` with today's rules. Bash is allowed only where sandboxed; elsewhere it asks.
  - Level 3: allow edits on every root and allow Bash; deny credential reads, edits and writes; the sandbox `denyWrite`
    lists the denied paths.
- **OpenCode 1.x and 2.x:** `FileAuthority` always reads anywhere. Level 3 writes anywhere except the denied paths.
  Commands ask at levels 1–2 and are allowed at level 3.

**Where it lives:**

- Settings → Agent → **Access** sets the default (one pop-up with three entries).
- The composer chip overrides it per discussion, the same way the model is chosen.
- It is not set per provider or per specification.
- Switching to or from Full access starts a new agent context.

## Removed and migrated

**Removed:**

- `ApprovalMode` and its three settings.
- Auto review.
- The Claude Code commands switch.
- `ApprovalsRow` and `ComposerApprovals`.
- "Allow all".
- `Reads::Roots` and `reading_anywhere`.
- Per-specification auto-accept, and the field `automatically_apply`.

**Migration:**

- Old settings keys are read once and dropped on the next save.
- `automatically_apply: true` becomes Apply changes; otherwise Review changes.
- An old **Full access maps to Review changes**, never to the new Full access, because the meaning differs.

## Risks

- **In-place edits at Full access:** after the turn, Peer Spec derives the changed files from the captured source and
  records them in local history, so they can be reverted. Git remains the backstop.
- **What the sandbox still guarantees:**
  - Credential reads stay denied at every level. The OS enforces this for Codex and for Claude Code on macOS; for Claude
    Code on Windows and for OpenCode, only the provider enforces it.
  - At Full access, only the denied paths are protected from writes.
- **Behaviour change:** Claude Code on Windows now asks before each Bash call at levels 1–2.
- **Probes and checks:** the probe's expectations must depend on the level.

## Tools

- Peer Spec's own MCP server and extension servers are allowed without asking at every level.
- Tools act under the core's authority. A tool that writes files writes where the level allows.
