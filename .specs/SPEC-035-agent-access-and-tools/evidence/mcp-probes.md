# Real-provider probes of the built-in MCP server (SPEC-035 D7)

Run on 2026-11-03 on Windows 11. They check the transport recommended in `tools-architecture-memo.md`: one MCP server over
streamable HTTP on `127.0.0.1`, hand-written HTTP/1.1, JSON-only answers. Each probe made one short model call.

- Probe server: a Node script with only the built-in `http` module, `127.0.0.1:0`. The script is
  `a temporary probe directory`.
  It is not part of the repository.
- Server behaviour: `POST /mcp` answers `application/json` (or `202` for a notification); `GET` and `DELETE` answer `405`; a wrong
  `Origin` answers `403`; a missing or wrong bearer token answers `401`; an unknown method answers a JSON-RPC error `-32601`
  with HTTP 200. `initialize` echoes the client's `protocolVersion` when it is `2025-03-26`, `2025-06-18` or `2025-11-25`, else
  `2025-06-18`. Capabilities are `{tools:{}}`, the server name is `peerspec`.
- Tool: `look_at_design(screen, width?, height?)` with `annotations.readOnlyHint: true`. It returns `[image/png (a 64 x 64
  solid #FF00FF PNG), text "home.html at 1280 × 800"]`. A model can name the colour only if it saw the image.
- Prompt for every probe: `Call the look_at_design tool with screen "home.html" and tell me in one word the dominant color of
  the image.`
- Tokens and ports are elided below. The server logged only whether the `Authorization` header matched.

## Summary

| | Claude Code 2.1.296 | Codex 0.160.0 | OpenCode 1.19.3 (ACP) |
|---|---|---|---|
| JSON-only POST answers accepted | Yes | Yes | Yes |
| Server listed / ready | `system/init`: `mcp_servers` has `peerspec` `connected`; tool `mcp__peerspec__look_at_design` listed | `mcpServer/startupStatus/updated` `peerspec` `ready` | tool visible to the model as `peerspec_look_at_design` |
| Call asks for approval | No, with the allow rule `mcp__peerspec__*` (also under `dontAsk`) | Not while the tool has `readOnlyHint: true`; asks (MCP elicitation) without it | No, with `peerspec_*: allow`. Without the rule, the tool is not offered at all |
| Image reached the model | Yes (`Magenta`) | Yes (`Magenta`) | Yes with an image-capable model (`Magenta`); the default model is text-only and said so |
| Fallback needed | None | None (SSE not needed) | None |

All three providers work against the recommended design without a fallback. Two points need care in the implementation: Codex
asks for approval unless the tool is read-only-annotated or the approval mode is set, and OpenCode's default model cannot see images.

## Claude Code 2.1.296

Command (mirrors `invocation.rs` `headless` and `settings`; text prompt instead of stream-json input):

```
claude -p "<prompt>" --output-format stream-json --verbose --permission-mode default --restricted --strict-mcp-config \
  --mcp-config '{"mcpServers":{"peerspec":{"type":"http","url":"http://127.0.0.1:<port>/mcp","headers":{"Authorization":"Bearer <token>"}}}}' \
  --settings '{"permissions":{"allow":["mcp__peerspec__*"]}}' --tools "Read"
```

Never `--bare`. A second run with `--permission-mode dontAsk` gave the same result.

**Transport**

- The request order was: `POST server/discover`, `POST initialize`, `POST notifications/initialized`, `GET /mcp`, `POST tools/list`, `POST tools/call`.
- `server/discover` is a newer MCP method. Its request carries `MCP-Protocol-Version: 2026-07-28`. The probe's JSON-RPC error `-32601` (HTTP 200) was enough: Claude Code went on with `initialize`. The server must answer unknown methods with a JSON-RPC error, not a failed connection.
- `initialize` asked `protocolVersion` `2025-11-25`. Later requests carry `MCP-Protocol-Version: 2025-11-25`.
- `GET /mcp` with `Accept: text/event-stream` (the optional notification stream) was answered `405` and accepted.
- Headers on `POST`: `Accept: application/json, text/event-stream`, `Content-Type: application/json`, no `Origin`, no `Mcp-Session-Id` (the server never sent one).
- User agent: `claude-code/2.1.296 (claude-desktop, agent-sdk/0.3.309)`.
- `tools/call` params: `{"name":"look_at_design","arguments":{"screen":"home.html"},"_meta":{"claudecode/toolUseId":"toolu_…","progressToken":2}}`. The `_meta` carries Claude's own tool-use id.

**`system/init`**

- `tools`: `["Read","mcp__peerspec__look_at_design"]`.
- `mcp_servers`: `[{"name":"peerspec","status":"connected","source":"dynamic"}]`. The `source` key is extra; `verify_init` must tolerate it.
- `permissionMode`: `default`. The model was `claude-opus-5-5`.

**Approval:** none. The result's `tool_result_meta` shows `permission_decision: {decision:"accept", source:"config", reason_type:"rule"}`. `permission_denials` was empty.

**Tool-call shapes (join key: `tool_use.id` = `tool_result.tool_use_id`)**

- Assistant message content block:
  `{"type":"tool_use","id":"toolu_…","name":"mcp__peerspec__look_at_design","input":{"screen":"home.html"},"caller":{"type":"direct"}}`.
  The message also has `tool_use_meta: [{id, display_name:"Look At Design", server_display_name:"peerspec"}]`.
- User message content:
  `[{"type":"tool_result","tool_use_id":"toolu_…","content":[ image, text, text ]}]` with no `is_error` key. The content blocks are:
  1. `{"type":"image","source":{"type":"base64","media_type":"image/png","data":"…"}}`;
  2. `{"type":"text","text":"[Image: source: C:\\Users\\<user>\\.claude\\projects\\<project>\\<session>\\tool-results\\mcp-peerspec-blob-<ms>-<random>.png]"}` (added by Claude Code);
  3. the server's own text, `home.html at 1280 × 800`.
- The same array is repeated in the top-level `tool_use_result`, and `tool_result_meta` holds the `permission_decision`.
- Claude Code **saves the picture itself** under `~/.claude/projects/…/tool-results/` (the second text block names the file). The stored picture of Peer Spec is therefore independent of that file; the join must use `tool_use_id`, and a reader of the stream should not show the "[Image: source …]" text block.
- Not checked: the shapes with `--include-partial-messages` and `--input-format stream-json` (Peer Spec's real flags). The MCP behaviour does not depend on them.

**Recommended implementation:** `type:"http"` entry in `--mcp-config` with a stable per-context bearer token in `headers` (the token must stay the same for the process's life, or the launch arguments change and the process restarts); `--strict-mcp-config` stays; allow rule `mcp__peerspec__*` as for extensions; `verify_init` expects `peerspec` `connected` (ignore `source`); join the transcript row on `tool_use.id`.

## Codex 0.160.0

The configured default model was unavailable for the probe account (`model_not_found`), unrelated to MCP. The probes used `-m gpt-5.6-luna`, taken from `codex debug models`. No config file was changed.

**`codex exec`**

```
codex exec --json --skip-git-repo-check -m gpt-5.6-luna \
  -c 'mcp_servers.peerspec={url="http://127.0.0.1:<port>/mcp", http_headers={Authorization="Bearer <token>"}}' "<prompt>"
```

- The inline table syntax works. The rmcp client accepted JSON-only answers: no `text/event-stream` fallback was needed.
- Request order: `initialize`, `notifications/initialized`, `tools/list`, `tools/call`. There was no `GET /mcp`, no session id and no `server/discover`.
- `initialize` asked `2025-06-18`; later requests carry `MCP-Protocol-Version: 2025-06-18`. `Accept: text/event-stream, application/json`. User agent `codex-mcp-client/0.160.0`.
- Items: `item.started` and `item.completed` of type `mcp_tool_call`:
  `{"id":"item_N","type":"mcp_tool_call","server":"peerspec","tool":"look_at_design","arguments":{"screen":"home.html"},"result":null|{"content":[{"type":"image","data":"…","mimeType":"image/png"},{"type":"text","text":"home.html at 1280 × 800"}],"structured_content":null},"error":null,"status":"in_progress"|"completed"}`.
- The model answered `Magenta`.

**`codex app-server --stdio`** (what Peer Spec drives), with `-c approval_policy="on-request" -c approvals_reviewer="user"`, `thread/start` with `approvalPolicy:"on-request"`, `approvalsReviewer:"user"`, `sandbox:"read-only"`:

| Tool annotation | Extra config | What happened |
|---|---|---|
| `readOnlyHint: true` | none | No server request. The call ran; model answered `Magenta`. |
| none | none | Server request `mcpServer/elicitation/request` (below). Answered `{"action":"decline"}` as `elicitation_decline` does: the item failed with `user rejected MCP tool call` and the model answered "Unable." |
| none | `-c mcp_servers.peerspec.default_tools_approval_mode="approve"` | No request. The call ran; `Magenta`. |
| none | `-c mcp_servers.peerspec.tools.look_at_design.approval_mode="approve"` | No request. The call ran; `Magenta`. |

- The elicitation: `{"method":"mcpServer/elicitation/request","params":{"threadId","turnId","serverName":"peerspec","mode":"form","_meta":{"codex_approval_kind":"mcp_tool_call","persist":["session","always"],"tool_description":"…","tool_params":{…},"tool_params_display":[…]},"message":"Allow the peerspec MCP server to run tool \"look_at_design\"?","requestedSchema":{"type":"object","properties":{}}}}`.
  Peer Spec's `approvals::refusal` declines exactly this method, so an un-annotated, un-approved tool would fail inside Peer Spec.
- Accepted values: the schema (`generate-json-schema`) names `AppToolApproval = auto | prompt | writes | approve` for the app tool config; `approve` is the one tested for `mcp_servers`. `auto`, `prompt` and `writes` were not tested.
- `codex exec` with `-c approval_policy="on-request"` and an un-annotated tool did not ask (exec handles it without a person), so `exec` does not show this behaviour. Only the app-server run is evidence.
- The app-server item for the call (`item/started` and `item/completed` with `item.type` = `mcpToolCall`):
  `{"type":"mcpToolCall","id":"exec-<uuid>","server":"peerspec","tool":"look_at_design","status":"inProgress"|"completed"|"failed","arguments":{"screen":"home.html"},"appContext":null,"mcpAppUi":null,"pluginId":null,"readOnlyHint":true|null,"result":null|{"content":[{"type":"image","data":"…","mimeType":"image/png"},{"type":"text","text":"…"}],"structuredContent":null,"_meta":null},"error":null|{"message":"user rejected MCP tool call"},"durationMs":…}`.
  The item `id` is the join key. `readOnlyHint` echoes the server's annotation.
- `mcpServer/startupStatus/updated` reported `peerspec` `starting` then `ready`.
- Not checked: Peer Spec's own permission profile (`permissions:"peer-ask"` with its sandbox overrides), `mcpServerStatus/list` against an HTTP server (what `verify_mcp_servers` reads), and a resumed thread.

**Recommended implementation:** `-c mcp_servers.peerspec={url="…", http_headers={Authorization="Bearer …"}}` through `add_mcp_servers`, **plus** `-c mcp_servers.peerspec.default_tools_approval_mode="approve"` (so no tool ever reaches the declining elicitation path) and `readOnlyHint: true` on the tool. No SSE. Join on the app-server item `id`.

## OpenCode 1.19.3 (ACP)

Driven by a Node JSON-RPC script (`opencode-acp.mjs` in the same scratchpad folder) with the isolation of `opencode/invocation.rs` (`acp --pure --hostname 127.0.0.1 --port 0`, `OPENCODE_CONFIG_CONTENT`, `OPENCODE_PERMISSION`, an empty config dir, the `peer-spec` agent, `*: deny` and the `ask` rules). The permission rule `peerspec_*: allow` was the only change. The user's OpenCode config was not touched.

- `initialize` answered `mcpCapabilities {http:true, sse:true}`, `promptCapabilities.image: true`.
- `session/new` with `mcpServers:[{"type":"http","name":"peerspec","url":"…","headers":[{"name":"Authorization","value":"Bearer <token>"}]}]` worked. The result has `configOptions` (`model` = `opencode/big-pickle`, `mode` = `peer-spec`) and no `models` or `modes` fields.
- Request order: `POST initialize`, `POST notifications/initialized`, `GET /mcp` (answered `405`, accepted), `POST tools/list`, `POST tools/call`, then `POST notifications/cancelled` after the call completed (the server must answer `202` to it). No session id, no `server/discover`.
- `initialize` asked `2025-11-25`; `Accept: application/json, text/event-stream`; `MCP-Protocol-Version: 2025-11-25`; user agent `opencode/1.19.3`.
- Tool name for the agent: `peerspec_look_at_design` (`<server>_<tool>`).
- **Approval:** with `peerspec_*: allow` no `session/request_permission` arrived. Without that rule (and `*: deny`) the tool was not offered to the model: it used `bash` instead, which asked for permission. The allow rule is therefore required, not only a convenience.
- **Image:**
  - Default model `opencode/big-pickle` (free, text-only): the call worked, and the model said it cannot read images.
  - After `session/set_config_option {configId:"model", value:"opencode/nemotron-3.5-super-vl-free"}` (free, image-capable) the model answered `Magenta`. So the image does reach the model when the model can read images.
- **Tool-call updates** (`session/update`, join key `toolCallId`, which is the model API's own call id such as `call_00_…`):
  1. `{"sessionUpdate":"tool_call","toolCallId":"…","title":"peerspec_look_at_design","kind":"other","status":"pending","locations":[],"rawInput":{}}`. The arguments are not in this first update.
  2. `{"sessionUpdate":"tool_call_update","toolCallId":"…","status":"in_progress","kind":"other","title":"peerspec_look_at_design","locations":[],"rawInput":{"screen":"home.html"}}`.
  3. `{"sessionUpdate":"tool_call_update","toolCallId":"…","status":"completed","content":[{"type":"content","content":{"type":"text","text":"home.html at 1280 × 800"}},{"type":"content","content":{"type":"image","mimeType":"image/png","data":"…"}}],"rawOutput":{"output":"home.html at 1280 × 800","metadata":{"truncated":false},"attachments":[{"type":"file","mime":"image/png","url":"data:image/png;base64,…","id":"prt_…","sessionID":"ses_…","messageID":"msg_…"}]}}`. The content order is text first, then image.
- `acp/turn.rs` keeps only `kind`, `locations` and selected `rawInput` keys (not `screen`) and uses `title` as the step label. A look row therefore needs the `title` (`peerspec_look_at_design`) to recognise the tool, and the `screen` from `rawInput` of update 2.
- Not checked: `session/load` with the same server, and OpenCode 2.x (not installed).

**Recommended implementation:** `{"type":"http","name":"peerspec","url":"…","headers":[{"name":"Authorization","value":"Bearer …"}]}` in `session_servers` for `session/new` and `session/load`; permission `peerspec_*: allow` (already the rule for extension servers). The look tool is useful only with an image-capable model; with a text-only model the call succeeds but the agent cannot read the picture. The transcript should still show the stored picture to the person.

## What the server must handle (all three clients)

- Unknown methods (`server/discover`) answered with a JSON-RPC error and HTTP 200, not a dropped connection.
- Notifications (`notifications/initialized`, `notifications/cancelled`) answered `202` with an empty body.
- `GET /mcp` answered `405`; no provider needed more.
- Clients ask for `2025-06-18` (Codex) and `2025-11-25` (Claude Code, OpenCode). Echoing a supported version worked for all.
- No client used or needed `Mcp-Session-Id`. No client sent an `Origin` header.
- Not probed: a `401` response (wrong token) and what each client shows then.

## Left behind by the probes

- The temporary working folders under the scratchpad were deleted. Logs and the two scripts stay there.
- Claude Code and OpenCode keep their own session records of the probe runs in their normal data directories (for Claude Code, a `projects` folder named after the probe working directory). They were not removed.
