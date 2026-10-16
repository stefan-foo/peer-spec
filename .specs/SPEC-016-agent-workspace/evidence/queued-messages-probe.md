# T14 — Queued messages probe (2026-10-14)

Host: Windows 11 Pro 10.0.26200. Short real probes approved for T14; disposable folders, removed after. Raw logs were
kept in the session's scratch folder; the lines below are excerpts with example UUIDs substituted.

## Claude Code 2.1.296 under contract 2's flags

argv (both probes):

```
claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages
  --permission-mode dontAsk --restricted --strict-mcp-config --model haiku --effort low --tools Read,Grep,Glob
  --append-system-prompt "You are a probe." --json-schema {"type":"object","properties":{"answer":{"type":"string"},
  "proposal":{"type":"null"}},"required":["answer","proposal"],"additionalProperties":false}
  --settings {"permissions":{"deny":[]}} --session-id <uuid>
```

`system/init` capabilities (identical in every start):

```json
["interrupt_receipt_v1","interrupt_cancel_queued_v1","interrupt_send_now_v1","msg_lifecycle_v1",
 "request_marker_lists_v1","sdk_mcp_tools_list_changed","sdk_mcp_manifests","mcp_read_resource_v1",
 "mcp_tool_ui_meta_v1","ui_surface_v1"]
```

### Probe 1 — a message steered into a turn with several tool calls

Sent mid-turn, between two `Read` calls:

```json
{"type":"user","uuid":"00000000-0000-4000-8000-000000000001","priority":"next","message":{"role":"user","content":[{"type":"text","text":"New instruction from the person: stop reading further files now. Answer with the word STEERED followed by the colours read so far."}]},"parent_tool_use_id":null,"session_id":""}
```

Lifecycle (`queued` 29 ms after the write, `started` 24 ms later at the next tool boundary):

```json
{"type":"command_lifecycle","command_uuid":"00000000-0000-4000-8000-000000000001","state":"queued","uuid":"00000000-0000-4000-8000-000000000002","session_id":"00000000-0000-4000-8000-000000000003"}
{"type":"command_lifecycle","command_uuid":"00000000-0000-4000-8000-000000000001","state":"started","uuid":"00000000-0000-4000-8000-000000000004","session_id":"00000000-0000-4000-8000-000000000003"}
{"type":"command_lifecycle","command_uuid":"00000000-0000-4000-8000-000000000001","state":"completed","uuid":"00000000-0000-4000-8000-000000000005","session_id":"00000000-0000-4000-8000-000000000003"}
```

`result` (excerpt): `{"subtype":"success","is_error":false,"num_turns":4,"user_message_uuids":["630262f9-…","00000000-0000-4000-8000-000000000001"],"terminal_reason":"completed","structured_output":{"answer":"STEERED. I read only a.txt before stopping. …"}}`.
The model obeyed; the steered message is listed in `user_message_uuids`.

A second message with `"priority":"later"` sent at the same moment stayed `queued`. A cancel sent **at `result`**:

```json
{"type":"control_request","request_id":"cancel-00000000-0000-4000-8000-000000000006","request":{"subtype":"cancel_async_message","message_uuid":"00000000-0000-4000-8000-000000000006"}}
{"type":"command_lifecycle","command_uuid":"00000000-0000-4000-8000-000000000006","state":"started",…}
{"type":"control_response","response":{"subtype":"success","request_id":"cancel-00000000-0000-4000-8000-000000000006","response":{"cancelled":false}}}
```

The message had already started (4 ms after `result`) and ran a second turn in the same process (a second
`system/init` and `result` with `user_message_uuids:["00000000-0000-4000-8000-000000000006"]`, answer "LATER"). So a cancel at `result` is too
late to rely on, and a message starting after `result` is not part of the turn.

### Probe 2 — cancel while the final answer is written

A `"priority":"next"` message written after the last tool call; the cancel sent at the main-conversation `assistant`
line that calls `StructuredOutput`:

```json
{"type":"command_lifecycle","command_uuid":"00000000-0000-4000-8000-000000000007","state":"queued",…}
{"type":"control_request","request_id":"cancel-00000000-0000-4000-8000-000000000007","request":{"subtype":"cancel_async_message","message_uuid":"00000000-0000-4000-8000-000000000007"}}
{"type":"command_lifecycle","command_uuid":"00000000-0000-4000-8000-000000000007","state":"cancelled","uuid":"00000000-0000-4000-8000-000000000008","session_id":"00000000-0000-4000-8000-000000000009"}
{"type":"control_response","response":{"subtype":"success","request_id":"cancel-00000000-0000-4000-8000-000000000007","response":{"cancelled":true}}}
```

then `result` with `user_message_uuids:["7b474d34-…"]` (only the turn's own message), 2 ms later.

`interrupt` with `cancel_queued` (advertised by `interrupt_cancel_queued_v1`) stops the turn, so it is not used for
this.

### Design A8 settled

- Delivery evidence: the `started` lifecycle event (or the uuid in `result.user_message_uuids`).
- Cancel: `cancel_async_message` when the final-answer line arrives, and again at `result` for anything not yet
  cancelled, with a 5 s grace for the response; `cancelled:true` (or a `cancelled`/`discarded`/`refused` event)
  returns the row; anything else, including a start after `result`, is `Uncertain` and never re-sent.
- A session without `msg_lifecycle_v1`: none was available (2.1.296 always reports it); covered by the fake
  (`scn_328_a_claude_session_without_message_lifecycle_refuses_steer_now`).

## Codex 0.160.0 — the reported Steer now problems

Protocol (model `gpt-5.6-luna`; the default `gpt-6-astra` is refused for a ChatGPT account): `turn/steer` with
`{threadId, expectedTurnId, input, clientUserMessageId}` is acknowledged at once with `{"turnId": <the turn>}`
(3 ms) and taken at the next tool boundary, also while the final answer is streaming. Through the app (Parallel
sessions, a project discussion) Steer now on a follow-up row worked end to end.

Reproduced problems, all in the interface and the core's notion of "the discussion's turn", not in the Codex adapter:

1. One session: while the worker ran the discussion's own job, the composer offered no Stop, no follow-up row and no
   Steer now; Enter queued a whole new job ("One session · 2nd in line"). Cause: worker runs were excluded from the
   discussion's turn (`WORKER_RUN` in `has_turn` and `personal_run_ids`), and the desktop's `steersTurn` required a
   personal `activeRunId`, `!next_submission_queued` and not Submit work.
2. The same gating sent an Agent-mode message during a Sequential sessions turn to the editing queue instead of the
   follow-ups.
3. The composer's own Steer now could stay disabled during a running turn (observed in the app probe): it read the
   run status from the newest run and compared it with the active run's id.
4. Refusals said "The comment remains posted" for follow-up rows that were never posted.

Fix: the core names the discussion's turn (`DISCUSSION_TURN`, `discussion_turn_id`, `ComposerState.turn_run_id`,
SPEC-016 D22: a personal run or the Single worker's run of this discussion's job); `has_turn`, `send_follow_up_now`
and the composer use it; the desktop routes on `turn_run_id` and no longer needs the run status for Steer now;
neutral refusal wording. Regression tests: `scn_333_the_workers_run_of_the_discussions_job_is_its_turn` and
`composerAdvice.test.ts`.

## Concurrent Codex sandbox tests (T6 follow-up)

`real_windows_probe_passes_on_fixtures` and `real_workspace_thread_writes_only_its_workspace` run at the same time
without any process-wide lock: passed 3 of 3 (about 35 s each). The T6 failure ("the scratch write was refused")
did not reproduce, so no lock was added.

## Earlier probe on Claude Code 2.1.293 (2026-10-12, folded from the removed analysis)

`claude -p --input-format stream-json --output-format stream-json --verbose --model haiku --allowedTools Read,Glob` in a
scratch folder with six files; the first message asked for six separate `Read` calls and two more user messages were
written to stdin after the first `tool_use`.

- Both extra messages were read inside the running turn at the next tool boundary; one `result` with `num_turns: 4`
  and `user_message_uuids: [msg1, msg2]`.
- With `priority: "next"` on one message and `"later"` on the other, the first merged into the running turn and the
  second started a turn of its own after the first `result`.
- Each stdin message produced `command_lifecycle` events (`queued`, `started`, `completed`) keyed by its uuid;
  `system/init` listed `msg_lifecycle_v1`, `interrupt_receipt_v1`, `interrupt_cancel_queued_v1` and
  `interrupt_send_now_v1`. Without `--replay-user-messages` the user message itself is not echoed; the lifecycle events
  and `user_message_uuids` are the delivery evidence.
- Documentation (code.claude.com: interactive mode, agent SDK streaming and `SDKUserMessage.priority`): Enter while
  working queues and injects at the next tool boundary; queued messages go out in order and leftovers start the next
  turn; `priority` is `next`, `later` or `now`.
