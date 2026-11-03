# What new sessions start with in other harnesses (2026-11-02)

This research checks other harnesses: when a person changes the model, the reasoning level or the access mode in one session,
does the next new session start with that change? The research is mostly from documentation pages and issues as served on
2026-11-02. Zed, VS Code Copilot Chat and Windsurf were not checked.

| Harness | Model | Reasoning | Access mode | Other open sessions |
|---|---|---|---|---|
| Claude Code CLI | `/model` is written to user settings and becomes the default; `s` in the picker makes it session-only | saved per model; `max` is session-only | startup uses `--permission-mode`, then `permissions.defaultMode`, then the built-in default; Shift+Tab changes are not persisted; bypass needs a launch flag or `defaultMode` | keep their own values (inferred) |
| Claude Code desktop / VS Code | picked before the first message | not documented | remembered per folder (desktop) or as last used (VS Code), except Plan and Bypass, which stay in that conversation | "each session … changes independently" |
| Codex | probably saved to `config.toml` (unconfirmed) | the same | presets are session-only; issue #19297 was a bug where full access leaked into the configuration | not documented |
| Cursor | Default Model can be set to "Last used" | part of the model | new chats always start in Agent mode (deliberately) | per chat |
| T3 Code | new threads reuse the last provider and model; a project setting overrides that | provider configuration | per thread; new threads take an explicit setting, not the mode of the thread being viewed; the built-in default is Full access | existing threads keep their values |
| OpenCode | `--model`, then configuration, then last used (`model.json` recent) | `variant` saved | no approval-mode concept | sessions restore their last model |

## Synthesis

- **Model and reasoning are remembered preferences.** A remembered value only seeds new sessions; existing sessions keep
  theirs.
- **Access is handled more conservatively.** The more dangerous the mode, the less it carries over:
  - Codex keeps full access to the one session.
  - Claude Code does not carry over bypass.
  - T3 Code uses an explicit default.
  - Cursor resets.
- **Applied to Peer Spec (proposal Q2 A):**
  - Every choice is per discussion.
  - The last choice seeds new discussions.
  - Full access picked in a discussion does not carry over; it becomes the default only when chosen in Settings.
