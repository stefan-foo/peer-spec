# Probe 3: Claude Code `AskUserQuestion` under `-p --permission-mode dontAsk`

- Date: 2026-10-19. Windows 11, Claude Code 2.1.296, `claude-haiku-5-5`.
- Raw logs: `%LOCALAPPDATA%\peerspec-probes\p3-claude-ask\frames-*.jsonl`.
- Base command: contract 2 without `--json-schema`, `--tools Read,AskUserQuestion`, `--settings
  {"permissions":{"deny":[…],"allow":["AskUserQuestion"]}}`, `--session-id <uuid>`. Prompt: "Ask me which of two
  colours I prefer (red or blue) using your question tool, then tell me my answer in one line." Stdin stays open.

## Variants

| Variant | Extra flags / messages | `system/init` tools | Outcome |
|---|---|---|---|
| plain | none | `["Read"]` | Tool not offered; the model asks in prose. |
| stdio | `--permission-prompt-tool stdio` | `["AskUserQuestion","Read"]` | `tool_use` then `system/permission_denied` (`decision_reason_type: "mode"`, "denied because Claude Code is running in don't ask mode") and an `is_error` tool_result; the allow rule does not help. Listed in `result.permission_denials`. No control_request. |
| stdio, `--permission-mode default` | as above | same | `control_request` `can_use_tool` (below); reply allow + `answers` → answered. Works, but drops `dontAsk`. |
| **hook (chosen)** | `--permission-prompt-tool stdio` + `initialize` control request registering a PreToolUse hook callback; mode stays `dontAsk` | same | `control_request` `hook_callback`; reply `permissionDecision: "allow"` with `updatedInput.answers` → answered, turn continues. |
| hook without `--permission-prompt-tool stdio` | | `["Read"]` | Tool not offered. The flag is required. |
| hook, answer after 200 s (no `timeout`) / 150 s (`timeout: 3600`) | | | Turn waits and continues normally. |

## Exact JSON (hook variant, dontAsk)

Host → stdin, before the first user message:

```json
{"type":"control_request","request_id":"init-1","request":{"subtype":"initialize",
 "hooks":{"PreToolUse":[{"matcher":"AskUserQuestion","hookCallbackIds":["ask_hook"],"timeout":3600}]}}}
```

Claude Code replies `{"type":"control_response","response":{"subtype":"success","request_id":"init-1","response":{"commands":[…],…}}}`.

Assistant `tool_use` (stdout `assistant` line):

```json
{"type":"tool_use","id":"toolu_016X…","name":"AskUserQuestion","input":{"questions":[{"question":"Which colour do you prefer: red or blue?",
 "header":"Colour","multiSelect":false,"options":[{"label":"Red","description":"Choose red as your preferred colour."},
 {"label":"Blue","description":"Choose blue as your preferred colour."}]}]}}
```

Claude Code → stdout:

```json
{"type":"control_request","request_id":"f4933131-…","request":{"subtype":"hook_callback","callback_id":"ask_hook",
 "input":{"session_id":"…","transcript_path":"…","cwd":"…","permission_mode":"dontAsk","hook_event_name":"PreToolUse",
  "tool_name":"AskUserQuestion","tool_input":{"questions":[…]},"tool_use_id":"toolu_016X…"},"tool_use_id":"toolu_016X…"}}
```

Host → stdin (answers keyed by question text, value = option label):

```json
{"type":"control_response","response":{"subtype":"success","request_id":"f4933131-…","response":{
 "hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"allow","permissionDecisionReason":"Peer Spec answered",
  "updatedInput":{"questions":[…unchanged…],"answers":{"Which colour do you prefer: red or blue?":"Blue"}}}}}}
```

Result in the stream: `user` tool_result "Your questions have been answered: \"Which colour do you prefer: red or
blue?\"=\"Blue\". You can now continue with these answers in mind.", `tool_use_result {questions, answers}`,
`tool_result_meta[0].permission_decision {"decision":"accept","source":"hook","reason_type":"hook"}`; the model then
answers "You prefer blue." and `result` is `success`.

The `default`-mode alternative exchange, for reference: `{"type":"control_request","request_id":"925b…","request":
{"subtype":"can_use_tool","tool_name":"AskUserQuestion","display_name":"AskUserQuestion","input":{"questions":[…]},
"tool_use_id":"toolu_01V3…","requires_user_interaction":true}}` → `{"type":"control_response","response":
{"subtype":"success","request_id":"925b…","response":{"behavior":"allow","updatedInput":{"questions":[…],"answers":{…}}}}}`.

## Verdict: PASS (with `--permission-prompt-tool stdio` and a PreToolUse hook callback; `dontAsk` kept)

## Implementation consequences

- Add `--permission-prompt-tool stdio` and `AskUserQuestion` to `--tools`; keep `--permission-mode dontAsk` (every
  other unallowed call is still refused by the mode without asking the host; seen in probe 3 "stdio" and probe 5).
  The allow rule for `AskUserQuestion` is not what admits it; the hook is.
- Keep stdin open for the turn. Send the `initialize` control request with the PreToolUse hook (matcher
  `AskUserQuestion`, explicit `timeout`, e.g. 3600 s) before the user message.
- On `hook_callback` for `ask_hook`: show `tool_input.questions` (question, header, options, multiSelect) in the
  question form; reply with the same `request_id` and `updatedInput` = original input + `answers` map
  `{question text: chosen label}` (multi-select: Claude Code's convention is comma-separated labels; not probed).
  To refuse (user dismisses/stop), reply `permissionDecision: "deny"` with a reason (not probed).
- The turn stays open while the host waits (200 s observed with no timeout field). Stop during a pending question
  should use the interrupt control request (probe 6).
- This requires a process whose stdin stays open during the turn, i.e. it fits the long-lived process (D10) and also
  works in today's one-process-per-turn model if stdin is not closed before `result`.
