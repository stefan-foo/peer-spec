# Access: final design memo (2026-11-03)

This is a read-only advisory by Fable, written after the user approved proposal Q1–Q5 A. It folds automatic acceptance of
edits into Access and covers changes mid-session and the add-ons. Paths are relative to the repository.

## Levels (three)

The user's idea of "manual" access is level 1.

| | Review changes (default) | Apply changes | Full access |
|---|---|---|---|
| **Edits** | private copy → proposal you accept | private copy → applied when the turn ends; deletions, renames and large changes held | directly in the real files, recorded in local history (Revert works) |
| **Reads outside** | allowed; credential paths and Peer Spec's store denied | same | same |
| **Writes outside the copy or repository** | card | card | allowed, except denied paths |
| **Commands** | run where sandboxed; where there is no sandbox (Claude Code on Windows, OpenCode), a card with **Allow for this discussion** | same | run; sandboxed where possible |
| **Approval cards** | yes | yes | none; a blocked action fails and the agent is told |

**Provider mapping:**

- **Review changes and Apply changes** behave like today's Ask.
- **Full access:**
  - **Codex:** `approval_policy = "never"`, with writable roots set to the real specification folder or project. This needs a
    probe; the fallback is `danger-full-access`.
  - **Claude Code:** Edit is allowed on the real folder, Bash is enabled, and the credential deny rules stay.
  - **OpenCode:** `FileAuthority` writes anywhere except the denied paths, and the shell is allowed.

## Changes mid-session

The level is read when a turn is admitted and frozen for that run, so a change applies from the next turn.
"Allow for this discussion" is a discussion flag that is read per request.

| Change | Codex | Claude Code | OpenCode 1.x (ACP) | OpenCode 2.x |
|---|---|---|---|---|
| **Review ↔ Apply, command allowance** | no restart | no restart | no restart | no restart |
| **Model** | `turn/start` per turn | `set_model` control request | `session/set_config_option` | per prompt |
| **Reasoning** | `turn/start` per turn | in `LaunchIdentity` → restart with `--resume`; transcript kept | `session/set_config_option` | per prompt |
| **To or from Full access** | the working folder and boundary change → replacement context with the transcript replayed | sessions are keyed by their start folder → replacement context, replayed | `cwd` is fixed at `session/new` → replacement session, replayed | the directory is fixed at creation → replacement session, replayed |

Only switching Full access on or off replaces the context. That costs one prompt-cache miss, like a compaction, and the
existing path `continuity::for_extension_boundary` already handles it. A per-provider `set_permission_mode` path is not
worth adding: it would change the mode, but not the deny rules or the working folder, which are what Full access changes.

The Peer Spec MCP server is the same at every level and never restarts a context. Extension servers are rooted at the working
directory, which changes only with Full access.

## References

- **T3 Code**: Supervised / Auto-accept edits / Auto / Full access, set per thread, with a Settings default for new threads.
- **Claude Code SDK**: `setPermissionMode` / `setModel`; permission changes apply on the next turn.
- **Codex app-server**: per-turn `cwd`, `approvalPolicy`, `sandboxPolicy`, `model` and `effort`, which carry over to later
  turns.
- **ACP**: `session/set_mode` is being replaced by `session/set_config_option`.
- **Zed**: per-tool allow, deny or confirm, with "Always for <tool>".
- **OpenCode**: "always" lasts for the current session only.

## UI

- **Composer:** a text chip **Review changes ▾** sits left of the model chip. Its menu holds Review changes, Apply changes and
  Full access, with Full access tinted as a caution. A checked row **Commands allowed** appears while commands are allowed;
  selecting it turns the allowance off.
- **Settings › Agent:** one row, **Access**, which seeds new discussions.
- **Settings › Providers:** the Approvals rows and the Claude commands row are removed.
- **Discussions ⋯ menu:** Auto-accept edits and Use app default are removed.
- **Approval cards:**
  - "Allow this command?" offers Deny and Allow, plus **Allow for this discussion** in the chevron menu.
  - "Allow writing outside the project?" offers Deny and Allow.
  - "Allow all" is removed.
- **Deleted:**
  - interface: `ComposerApprovals.tsx`, `ApprovalsRow.tsx`, `ApprovalModeIcon.tsx`, `useProviderApprovals.ts`,
    `approvals.css`, `ClaudeCommandsRow.tsx`, `claudeCommands.ts`, `autoAcceptActions`, and the auto-accept part of
    `AgentEditsSettings.tsx`;
  - types: `ApprovalMode` / `ProviderApprovals`, `AgentEditPreferences`, `Reads::Roots` / `reading_anywhere`;
  - the e2e scenario `composer-approvals`.

## Migration

- **`settings.toml`:**
  - `[provider.*] approvals`, `auto_review` and `commands` are ignored when read and are absent after the next save.
  - The new key is `[agent] access`.
  - Nothing carries over from the old Full access or from `commands = true`.
- **`agent-edits.json`:** read once. `automatically_apply: true` becomes `apply_changes`, and the file is removed on save.
- **Schema N+1 (one transaction):**
  - `composer_preferences` gains `access` and `commands_allowed`.
  - For each conversation, `access` takes its explicit `automatically_apply_edits`; otherwise the specification's setting;
    otherwise it stays absent and follows Settings.
  - The old fields are removed.

## Extensions

- **Servers:** both are allowed without asking at every level. Their root is the copy at Review and Apply, and the real folder
  at Full access.
- **Writes:** extensions that edit files work within the granted root.
- **Validators:**
  - At Review and Apply the gate runs as today.
  - **Must change:** after a Full access turn, the core validates the changed files it records for local history and
    posts the findings on the run; `agent::corrections` then starts a fix turn from those findings rather than from a
    pending proposal.
- **Add-on agent notes:** the claims "won't let a proposal with errors be accepted" and "refuses a proposal that adds
  collisions" are true only at Review and Apply. Reword them to "Peer Spec checks the file after your change and reports
  errors".

## Risks and open question

- **Risks:**
  - At Full access, Stop leaves partial edits in the real files; local history can revert them.
  - The Codex real-folder profile needs a probe.
- **Open question:** at Apply changes, should held deletions, renames and large changes stay (recommended)?
