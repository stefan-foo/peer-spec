# SPEC-026 real-provider probes (D11)

Run 2026-10-19 on Windows 11 with Claude Code 2.1.296 (`haiku` = `claude-haiku-5-5`, low effort) and codex-cli
0.160.0 app-server (`gpt-6-luna`, low effort), in fresh directories under `%LOCALAPPDATA%\peerspec-probes\`, where
the raw stream logs stay. No product code changed. The D1 42-message replay (research §7 item 7) was not part of
this round.

| # | Probe | Verdict | File |
|---|---|---|---|
| 1 | Claude instruction update as a marked section in the next message after `--resume` | PASS | [probe-1](probe-1-claude-instruction-update.md) |
| 2 | Codex per-turn developer instructions | FAIL via `collaborationMode`; PASS via `additionalContext` `application` | [probe-2](probe-2-codex-instruction-update.md) |
| 3 | Claude `AskUserQuestion` under `dontAsk` | PASS with `--permission-prompt-tool stdio` + PreToolUse hook callback | [probe-3](probe-3-claude-ask-user-question.md) |
| 4 | Web tools | PASS Claude; PARTIAL Codex (apps connector searches when `web_search` is off) | [probe-4](probe-4-web-tools.md) |
| 5 | Claude writes to scratch and `new-specification` under the edit-tools grant | PASS | [probe-5](probe-5-claude-scratch-write.md) |
| 6 | Long-lived Claude stream-json process (two turns, interrupt, set_model) | PASS | [probe-6](probe-6-claude-long-lived-process.md) |
| 7 | Codex automatic thread names | No (never named) | [probe-7](probe-7-codex-thread-names.md) |

## Implementation consequences

1. **Instruction updates.** Claude Code: put the changed text in the next user message as
   `<peerspec_instructions kind="application">…</peerspec_instructions>`; keep the first turn's
   `--append-system-prompt` on every resume (a changed one is ignored). Codex: send it once as
   `turn/start.additionalContext {"peerspec_instructions":{"kind":"application","value":…}}`; it is persisted as one
   developer message and keeps the cached prefix. Do **not** use `collaborationMode.settings.developer_instructions`
   (recorded, never shown to the model) or a changed `developerInstructions` on `thread/resume` (ignored).
2. **Asking (D5).** Claude Code needs `--permission-prompt-tool stdio`, `AskUserQuestion` in `--tools`, and an
   `initialize` control request registering a PreToolUse hook callback (matcher `AskUserQuestion`, explicit
   `timeout`). On `hook_callback`, reply `hookSpecificOutput {permissionDecision:"allow", updatedInput: input +
   answers{question: label}}`. `dontAsk` stays and still refuses everything else; the allow rule alone does nothing.
3. **Web (D6).** Claude Code: tools + allow rules `WebSearch`, `WebFetch`; list `input.query` / `input.url`. Codex:
   `thread/start|resume.config.web_search` (`live`/`disabled`); when off also `config.features.apps=false` (or disable
   the Search Service app), else the model searches through `codex_apps/search_service.web_run`. List `webSearch`
   items (from `item/completed`) and Search Service `mcpToolCall` items.
4. **Scratch and `new-specification` (D2, D3).** One `--add-dir` and one `Edit(<rule_path>/**)` allow rule per
   directory; `Edit` covers `Write`. Claude Code puts its own temp files in scratch (`claude/…`).
5. **Long-lived process (D10).** Correlate by user-message `uuid` (`command_lifecycle started`,
   `result.user_message_uuids`); `system/init` repeats every turn; interrupt keeps the process
   (`error_during_execution`/`aborted_tools`); `set_model` and `set_permission_mode` work in place; ~200 MB working
   set per idle process.
6. **Titles.** Codex does not name threads; Peer Spec owns discussion titles.
7. Side finding: the user's Codex config default model (`gpt-6-astra`) is rejected for a ChatGPT account; Peer Spec
   already passes the model explicitly, which avoids it.
