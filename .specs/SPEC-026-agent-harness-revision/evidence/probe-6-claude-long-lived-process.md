# Probe 6: one long-lived Claude Code stream-json process

- Date: 2026-10-19. Windows 11, Claude Code 2.1.296, `claude-haiku-5-5` then `claude-sonnet-5-5`.
- Raw log: `%LOCALAPPDATA%\peerspec-probes\p6-claude-longlived\frames.jsonl`.

## Command

One process: contract 2 without `--json-schema`, `--tools Read,Grep,Glob --add-dir <work> --session-id <uuid>`,
stdin kept open. Messages are `{"type":"user","uuid":"<id>","message":{"role":"user","content":[{"type":"text","text":…}]}}`.

## Sequence and observations

1. Message 1 (`uuid 1111…`): `command_lifecycle` `{"command_uuid":"1111…","state":"queued"}`, then `"started"`, then
   `system/init`, answer "ONE", `result` `success` with `user_message_uuids: ["1111…"]`.
2. Message 2 (`uuid 2222…`): first `command_lifecycle` `1111… "completed"` (emitted only when the next message
   arrives), then `2222…` queued/started, **`system/init` again** (same session id, same capabilities), "TWO",
   `result` with `user_message_uuids: ["2222…"]`. Same `session_id` throughout.
3. Idle after turn 2 (5 s): one `claude.exe`, no child processes; Working Set 199.4 MB, private 380.5 MB
   (after turn 4: 209.8 MB / 417.2 MB).
4. Message 3 (`uuid 3333…`, read 25 files one by one): after the first `Glob` tool_use, host sent
   `{"type":"control_request","request_id":"int-1","request":{"subtype":"interrupt"}}` →
   `{"type":"control_response","response":{"subtype":"success","request_id":"int-1","response":{"still_queued":[]}}}`,
   a `user` line "[Request interrupted by user for tool use]", then `result` `{"subtype":"error_during_execution",
   "terminal_reason":"aborted_tools","user_message_uuids":["3333…"]}`; afterwards `command_lifecycle 3333… "cancelled"`
   (after it had been `started`).
5. `{"subtype":"set_permission_mode","mode":"dontAsk"}` → `{"response":{"subtype":"success","request_id":"perm-1","response":{"mode":"dontAsk"}}}`.
6. `{"subtype":"set_model","model":"sonnet"}` → a replayed `user` line `<local-command-stdout>Set model to `sonnet
   (claude-sonnet-5-5)`</local-command-stdout>` (`isReplay: true`) and `{"response":{"subtype":"success","request_id":"model-1"}}`.
7. Message 4 (`uuid 4444…`) in the same process: queued/started, `system/init` with `model: "claude-sonnet-5-5"`,
   answer "FOUR" from `claude-sonnet-5-5`, `result success`, `user_message_uuids: ["4444…"]`.

`system/init.capabilities`: `interrupt_receipt_v1, interrupt_cancel_queued_v1, interrupt_send_now_v1,
msg_lifecycle_v1, request_marker_lists_v1, sdk_mcp_tools_list_changed, sdk_mcp_manifests, mcp_read_resource_v1,
mcp_tool_ui_meta_v1, ui_surface_v1`.

## Verdict: PASS

## Implementation consequences

- Correlate a turn by the `uuid` Peer Spec puts on the user message: `command_lifecycle started` is the delivery
  evidence (clears the pending fence), and `result.user_message_uuids` names the message(s) the result belongs to.
- Expect `system/init` on every turn of the process; verify it each time (model can change via `set_model`), do not
  treat a repeated init as a new session.
- A message's `completed` lifecycle event arrives lazily (with the next message); `result` ends the turn. An
  interrupted message reports `started` then `cancelled`; do not read `cancelled` after `started` as "not delivered"
  (it is in history). The interrupted `result` is `error_during_execution` / `aborted_tools`, and the process stays
  usable.
- Stop = `interrupt` control request, keep the process. Model change = `set_model` (accepts the alias, reply has no
  body; confirm from the next `system/init`). Permission mode = `set_permission_mode`.
- Budget roughly 200 MB working set (≈380–420 MB private) per idle process on Windows; this supports the "few live
  processes, LRU stop" rule of D10.
