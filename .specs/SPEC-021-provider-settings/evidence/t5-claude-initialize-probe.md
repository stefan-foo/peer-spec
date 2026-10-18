# T5: Claude Code `initialize` probe (Q3, D7, REQ-140)

Question (Q3): does Claude Code's `initialize` control request list models and effort levels without a model call or
cost? Decides D7 (model discovery).

## Verdict: PASS (with one environment dependency)

- The `initialize` control response lists models, their full model identifiers and their effort levels.
- No model request was made. No `result`, `assistant`, `stream_event` or `system` line was emitted; stdout held exactly
  one line, the control response. The process exited 0 after 1.9 s to 2.3 s.
- **The list depends on the environment.** With the user's plain environment the response held 13 models (an
  account-served catalog); with `DISABLE_TELEMETRY=1` (which Peer Spec sets on every turn, `invocation.rs`) it held 5
  models (the compiled picker). Discovery SHALL run with the same environment as a turn, so the list matches what a
  turn can use. See "Environment dependency".
- Not shown by this probe: the catalog fetch of a cold cache (see "Limits").

## Setup

| Item | Value |
|---|---|
| Date | 2026-10-18 |
| Program | `claude` 2.1.296 (Claude Code), `%USERPROFILE%\.local\bin\claude`, Windows 11 Pro 10.0.26200 |
| Working directory | an empty scratch folder outside any repository (session scratchpad `probe/cwd`) |
| Driver | Node 24.14.1 script: spawn without a shell, write one line to stdin, read stdout/stderr, close stdin, wait for exit |
| Account | signed in with a subscription (account details redacted) |

Command (all runs):

```text
claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages
  --permission-mode dontAsk --restricted --strict-mcp-config --tools Read,Grep,Glob --debug-file <file>
```

This is Peer Spec's argv (`invocation.rs`) without the turn-specific parts (`--model`, `--effort`, `--add-dir`,
`--append-system-prompt`, `--json-schema`, `--settings`, `--session-id`/`--resume`) and with `--debug-file` added.
Never `--bare`. Peer Spec does not send `initialize` today (`turn.rs` only waits for `system/init`); the request below is
the SDK control-request shape (`type: control_request`, `request_id`, `request.subtype: "initialize"`), the same envelope
as the `interrupt` and `cancel_async_message` requests `turn.rs` sends.

Request (stdin, one line; nothing else was ever written):

```json
{"type":"control_request","request_id":"probe-1","request":{"subtype":"initialize"}}
```

Environment: the probe ran as a child of a Claude Code session, so the inherited environment carries that session's
`CLAUDE_CODE_*` variables and `ANTHROPIC_BASE_URL=https://api.anthropic.com` (the default endpoint). No variable was
added or removed in run 1. Runs 2 to 5 add only the variables named in the table. No credential variable was touched.

| Run | Added env | Stdin closed | Models listed | `servedCatalog` (debug) | Response at | Exit |
|---|---|---|---|---|---|---|
| 1 | none | after 2 s | 13 | "using served rows (12 rows via cache over the org route)" | 1.85 s | 0 at 3.1 s |
| 2 | `DISABLE_TELEMETRY=1`, `DISABLE_ERROR_REPORTING=1` (Peer Spec's) | immediately | 5 | "off (flag)" | 1.36 s | 0 at 1.87 s |
| 3 | same as run 2 | after 2 s | 5 (identical to run 2) | "off (flag)" | 1.28 s | 0 at 2.28 s |
| 4 | `DISABLE_TELEMETRY=1` only | immediately | 5 | "off (flag)" | not timed | 0 |
| 5 | `DISABLE_ERROR_REPORTING=1` only | immediately | 13 | served rows | not timed | 0 |

Closing stdin immediately did not prevent the response: the program answers the pending request, then exits. Runs 2
and 3 returned identical `models` (stable). Runs 4 and 5 show `DISABLE_TELEMETRY` is the variable that switches the list.

## Transcript, run 2 (Peer Spec's environment; redacted)

`+N ms` is the time since spawn. The `commands` (53 slash commands and skills) and `agents` arrays are elided to one
example each. Account email, organization, process id and the user's styles folder are redacted. JSON whitespace
compacted.

```text
+18ms > {"type":"control_request","request_id":"probe-1","request":{"subtype":"initialize"}}
+19ms # closing stdin
+1359ms < { "type": "control_response", "response": { "subtype": "success", "request_id": "probe-1", "response": { "commands": "[53 entries elided; first: {\"name\":\"deep-research\",\"description\":\"...\",\"argumentHint\":\"\",\"builtin\":true}]", "agents": "[6 entries elided; first: {\"name\":\"claude\",\"description\":\"Catch-all for any task that doesn't fit a more specific agent. FleetView's default when no agent name is typed.\"}]", "output_style": "default", "available_output_styles": [ "default", "Proactive", "Concise", "Explanatory", "Learning" ], "user_output_styles_dir": "<redacted>/.claude/output-styles", "models": [ { "value": "default", "resolvedModel": "claude-opus-5-5", "displayName": "Default (recommended)", "description": "Opus 5.5 · Best for everyday, complex tasks", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "xhigh", "max" ], "supportsAdaptiveThinking": true, "supportsFastMode": true, "supportsAutoMode": true }, { "value": "opus", "resolvedModel": "claude-opus-5-5", "displayName": "Opus", "description": "Opus 5.5 · Best for everyday, complex tasks", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "xhigh", "max" ], "supportsAdaptiveThinking": true, "supportsFastMode": true, "supportsAutoMode": true }, { "value": "claude-fable-5-1[1m]", "resolvedModel": "claude-fable-5-1", "displayName": "Fable", "description": "Fable 5.1 · Most capable for your hardest and longest-running tasks", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "xhigh", "max" ], "supportsAdaptiveThinking": true, "supportsAutoMode": true }, { "value": "sonnet", "resolvedModel": "claude-sonnet-5-5", "displayName": "Sonnet", "description": "Sonnet 5.5 · Efficient for routine tasks", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "xhigh", "max" ], "supportsAdaptiveThinking": true, "supportsAutoMode": true }, { "value": "haiku", "resolvedModel": "claude-haiku-5-5", "displayName": "Haiku", "description": "Haiku 5.5 · Fastest for quick answers", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "xhigh", "max" ], "supportsAdaptiveThinking": true, "supportsAutoMode": true } ], "account": { "email": "<redacted>", "organization": "<redacted>", "subscriptionType": "<subscription redacted>", "apiProvider": "firstParty" }, "pid": "<redacted>", "claude_code_version": "2.1.296", "current_permission_mode": "dontAsk", "feedback_mode": { "kind": "post" }, "analytics_disabled": true, "remote_control_auto_enable": false, "remote_control_auto_connect_default": false, "remote_control_available": true, "remote_control_auto_on_by_default": false, "ide_rc_auto_enable_gate": false, "fast_mode_state": "off", "fast_mode_disabled_reason": "sdk_opt_in_required", "session_state": "idle", "capabilities": [ "ui_surface_v1" ] }, "pending_permission_requests": [], "pending_user_dialog_requests": [] } }
+1874ms # exit code=0 signal=null
```

stderr: empty. Stdout lines: 1.

## Transcript, run 1 (plain inherited environment; redacted)

```text
+17ms > {"type":"control_request","request_id":"probe-1","request":{"subtype":"initialize"}}
+1854ms < { "type": "control_response", "response": { "subtype": "success", "request_id": "probe-1", "response": { "commands": "[58 entries elided; first: {\"name\":\"deep-research\",\"description\":\"...\",\"argumentHint\":\"\",\"builtin\":true}]", "agents": "[6 entries elided; first: {\"name\":\"claude\",\"description\":\"Catch-all for any task that doesn't fit a more specific agent. FleetView's default when no agent name is typed.\"}]", "output_style": "default", "available_output_styles": [ "default", "Proactive", "Concise", "Explanatory", "Learning" ], "user_output_styles_dir": "<redacted>/.claude/output-styles", "models": [ { "value": "default", "resolvedModel": "claude-opus-5-5", "displayName": "Default (recommended)", "description": "Opus 5.5 · Best for everyday, complex tasks", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "xhigh", "max" ], "supportsAdaptiveThinking": true, "supportsFastMode": true, "supportsAutoMode": true }, { "value": "opus", "resolvedModel": "claude-opus-5-5", "displayName": "Opus 5.5", "description": "Best for everyday, complex tasks", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "xhigh", "max" ], "supportsAdaptiveThinking": true, "supportsFastMode": true, "supportsAutoMode": true }, { "value": "fable", "resolvedModel": "claude-fable-5-1", "displayName": "Fable 5.1", "description": "Most capable for your hardest and longest-running tasks", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "xhigh", "max" ], "supportsAdaptiveThinking": true, "supportsAutoMode": true }, { "value": "sonnet", "resolvedModel": "claude-sonnet-5-5", "displayName": "Sonnet 5.5", "description": "Efficient for routine tasks", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "xhigh", "max" ], "supportsAdaptiveThinking": true, "supportsAutoMode": true }, { "value": "haiku", "resolvedModel": "claude-haiku-5-5", "displayName": "Haiku 5.5", "description": "Fastest for quick answers", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "xhigh", "max" ], "supportsAdaptiveThinking": true, "supportsAutoMode": true }, { "value": "claude-haiku-4-5-20251001", "resolvedModel": "claude-haiku-4-5-20251001", "displayName": "Haiku 4.5", "description": "Fastest for quick answers" }, { "value": "claude-sonnet-5", "resolvedModel": "claude-sonnet-5", "displayName": "Sonnet 5", "description": "Efficient for routine tasks", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "xhigh", "max" ], "supportsAdaptiveThinking": true, "supportsAutoMode": true }, { "value": "claude-opus-5", "resolvedModel": "claude-opus-5", "displayName": "Opus 5", "description": "Best for everyday, complex tasks", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "xhigh", "max" ], "supportsAdaptiveThinking": true, "supportsFastMode": true, "supportsAutoMode": true }, { "value": "claude-fable-5", "resolvedModel": "claude-fable-5", "displayName": "Fable 5", "description": "Most capable for your hardest and longest-running tasks", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "xhigh", "max" ], "supportsAdaptiveThinking": true, "supportsAutoMode": true }, { "value": "claude-opus-4-8", "resolvedModel": "claude-opus-4-8", "displayName": "Opus 4.8", "description": "Best for everyday, complex tasks", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "xhigh", "max" ], "supportsAdaptiveThinking": true, "supportsFastMode": true, "supportsAutoMode": true }, { "value": "claude-opus-4-7", "resolvedModel": "claude-opus-4-7", "displayName": "Opus 4.7", "description": "Best for everyday, complex tasks", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "xhigh", "max" ], "supportsAdaptiveThinking": true, "supportsAutoMode": true }, { "value": "claude-opus-4-6", "resolvedModel": "claude-opus-4-6", "displayName": "Opus 4.6", "description": "Best for everyday, complex tasks", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "max" ], "supportsAdaptiveThinking": true, "supportsAutoMode": true }, { "value": "claude-sonnet-4-6", "resolvedModel": "claude-sonnet-4-6", "displayName": "Sonnet 4.6", "description": "Efficient for routine tasks", "supportsEffort": true, "supportedEffortLevels": [ "low", "medium", "high", "max" ], "supportsAdaptiveThinking": true, "supportsAutoMode": true } ], "account": { "email": "<redacted>", "organization": "<redacted>", "subscriptionType": "<subscription redacted>", "apiProvider": "firstParty" }, "pid": "<redacted>", "claude_code_version": "2.1.296", "current_permission_mode": "dontAsk", "feedback_mode": { "kind": "post" }, "analytics_disabled": false, "remote_control_auto_enable": false, "remote_control_auto_connect_default": false, "remote_control_available": true, "remote_control_auto_on_by_default": false, "ide_rc_auto_enable_gate": true, "fast_mode_state": "off", "fast_mode_disabled_reason": "sdk_opt_in_required", "session_state": "idle", "capabilities": [ "ui_surface_v1" ] }, "pending_permission_requests": [], "pending_user_dialog_requests": [] } }
+2031ms # closing stdin
+3107ms # exit code=0 signal=null
```

## Network and cost evidence

Debug log (`--debug-file`), every line that names a URL, a fetch or the catalog. Run 2 (Peer Spec's environment):

```text
2026-10-18T18:47:16.744Z [DEBUG] [Bootstrap] Fetching
2026-10-18T18:47:16.778Z [DEBUG] [servedCatalog] off (flag)
2026-10-18T18:47:17.290Z [DEBUG] [claudeai-mcp] Fetching from https://api.anthropic.com/v1/mcp_servers?limit=1000&include_additional_installs=true
2026-10-18T18:47:17.404Z [DEBUG] [Bootstrap] Fetch ok
2026-10-18T18:47:17.405Z [DEBUG] [Bootstrap] Cache updated, persisting to disk
```

Run 1 (plain environment) adds one telemetry request, which `DISABLE_TELEMETRY=1` removes:

```text
2026-10-18T18:44:32.981Z [DEBUG] [servedCatalog] primary: using served rows (12 rows via cache over the org route, fetched 222s ago); the served list replaces the compiled picker for this session
2026-10-18T18:44:32.993Z [DEBUG] [Bootstrap] Fetching
2026-10-18T18:44:33.147Z [DEBUG] [servedCatalog] shadow compare logged (fetch=cache_fresh, rows=12, source=served)
2026-10-18T18:44:33.147Z [DEBUG] [servedCatalog] primary: served list replaces the compiled picker; every compiled row is served
2026-10-18T18:44:33.848Z [DEBUG] $.http.fetch (cc-plugin-telemetry): POST https://api.anthropic.com/api/event_logging/v2/batch
2026-10-18T18:44:33.851Z [DEBUG] [claudeai-mcp] Fetching from https://api.anthropic.com/v1/mcp_servers?limit=1000&include_additional_installs=true
2026-10-18T18:44:34.288Z [DEBUG] $.http.fetch (cc-plugin-telemetry): 200 in 441ms, 39 chars
```

Findings from the log:

- No request to the Messages API (`/v1/messages`), a token-count call or any model endpoint appears in any run. The only
  requests named are `/v1/mcp_servers` (claude.ai connector list, fetched in the background), the one telemetry batch
  (plain environment only) and `[Bootstrap]` (the program's own startup configuration; its URL is not printed).
- The debug log does not print every request URL (`Bootstrap` is an example). The absence of a model request therefore
  rests on four signals together: no model endpoint in the log, no `result`/`assistant`/`stream_event` line on stdout,
  no session transcript folder created for the probe folder under `~/.claude/projects`, and a 1.3 s to 1.9 s round trip
  with no streaming.
- The only side effect seen: In run 1 Claude Code rewrote its own `~/.claude.json` (normal startup bookkeeping).
- Usage before and after: there is no read-only usage query in headless mode (`/cost` is not available) and none was
  invented. No `result` message with cost or usage was emitted, which is where a turn reports cost. The account's usage
  meter was not read.

## Response shape (what parsing implements)

Control response envelope (stdout, one JSON line):

```text
{"type":"control_response",
 "response":{"subtype":"success","request_id":"<the request's id>",
   "response":{ ...initialize payload... },
   "pending_permission_requests":[],"pending_user_dialog_requests":[]}}
```

Initialize payload keys (2.1.296): `commands`, `agents`, `output_style`, `available_output_styles`,
`user_output_styles_dir`, **`models`**, `account`, `pid`, `claude_code_version`, `current_permission_mode`,
`feedback_mode`, `analytics_disabled`, `remote_control_*`, `ide_rc_auto_enable_gate`, `fast_mode_state`,
`fast_mode_disabled_reason`, `session_state`, `capabilities`. Parsing needs only `models` (and `claude_code_version` as a
cross-check against the program version). `account` holds the email and organization: the core must not log, cache or
return it (sign-in state comes from `claude auth status`, REQ-135).

`response.response.models` is an array of objects:

| Field | Type | Example | Notes |
|---|---|---|---|
| `value` | string | `"sonnet"`, `"claude-fable-5-1[1m]"`, `"default"` | The alias the picker and `--model` accept. Can carry a context suffix `[1m]`. |
| `resolvedModel` | string | `"claude-sonnet-5-5"` | The full identifier a turn's `system/init` reports (REQ-065.5 compares it exactly). |
| `displayName` | string | `"Sonnet"` (Peer Spec env), `"Sonnet 5.5"` (plain env), `"Default (recommended)"` | Differs by environment; show as given. |
| `description` | string | `"Sonnet 5.5 · Efficient for routine tasks"` | The plain environment omits the leading `"Sonnet 5.5 · "`. |
| `supportsEffort` | bool, optional | `true` | Absent on rows without effort support (plain env `claude-haiku-4-5-20251001`). |
| `supportedEffortLevels` | string array, optional | `["low","medium","high","xhigh","max"]` | Per model. Plain env: Opus 4.6 and Sonnet 4.6 omit `xhigh`. Absent with `supportsEffort`. |
| `supportsAdaptiveThinking`, `supportsFastMode`, `supportsAutoMode` | bool, optional | | Not needed. |

Models in run 2 (Peer Spec's environment), in the order returned (`value` -> `resolvedModel`): `default` ->
`claude-opus-5-5` ("Default (recommended)"), `opus` -> `claude-opus-5-5`, `claude-fable-5-1[1m]` -> `claude-fable-5-1`
("Fable"), `sonnet` -> `claude-sonnet-5-5`, `haiku` -> `claude-haiku-5-5`; every row lists `low, medium, high, xhigh, max`.
Run 1 (plain environment) listed 13 rows: the same (with `fable` as `value`, "Fable 5.1") plus older or dated ones
(`claude-haiku-4-5-20251001` without effort fields, `claude-sonnet-5`, `claude-opus-5`, `claude-fable-5`,
`claude-opus-4-8`, `claude-opus-4-7`, and `claude-opus-4-6` and `claude-sonnet-4-6` with `low, medium, high, max`).

## What the parsing must tolerate

- `default` duplicates another row: it is the synthetic "program default" entry and resolves to the same model as `opus`.
  Two rows can share one `resolvedModel`. Admit by `resolvedModel`, de-duplicate on it, and decide explicitly how
  `default` is shown (the curated list has no such row).
- `value` can differ from `resolvedModel` (aliases, `[1m]` suffix). The curated list passes the full id to `--model`. The
  `[1m]` row's `value` is the only one that selects the 1M-context variant, so passing `resolvedModel` for it would select
  a different variant: decide explicitly which of the two a turn passes and what `system/init` will report back.
- `supportsEffort` and `supportedEffortLevels` are optional. A row without them has no reasoning levels (empty list),
  not a default set. Level sets differ per model; do not assume `xhigh`. Keep unknown level names as given or refuse the
  row; never map them silently.
- **There is no default-effort field.** The curated list carries a default effort per model (`models.rs` `LISTED`);
  discovery cannot replace it. The default must come from a stated Peer Spec rule.
- `description` and `displayName` vary by environment and program version; they are display text only.
- The model set changes with the account and the environment (5 versus 13 rows). Cache key: program identity and
  configuration digest (REQ-140.1) plus the turn environment's `DISABLE_TELEMETRY` setting, which discovery applies the same way a turn does.
- A `models` key that is missing, not an array, or has rows without `value`/`resolvedModel` strings is a discovery
  failure with a typed error and the labelled curated fallback (REQ-140.2), never an empty list. Ignore unknown extra
  keys on the payload and on rows.
- Wait for the `control_response` whose `request_id` matches, with a timeout (typical 1.3 s to 1.9 s), then close stdin
  and wait for exit 0. Do not treat any other line (in particular a `result`) as the answer.
- Drop `account` at the parsing boundary.

## Environment dependency (important for D7)

The same program returned a different list under `DISABLE_TELEMETRY=1`: the debug log says `servedCatalog off (flag)`;
the account-served catalog is not used when telemetry is disabled and the compiled picker (5 rows) applies. Peer Spec sets
`DISABLE_TELEMETRY=1` and `DISABLE_ERROR_REPORTING=1` on every turn, so:

- Discovery SHALL start the program with the same environment as a turn; otherwise it lists models (for example the
  older dated rows) that a turn's own picker never offers.
- The list a turn sees is the 5-row compiled picker: today's curated models (`claude-opus-5-5`, `claude-sonnet-5-5`,
  `claude-haiku-5-5`) plus `claude-fable-5-1[1m]` (Fable 5.1), which the curated list lacks, and the `default` alias row.
  The effort levels equal the curated `EFFORTS`.

## Limits of this probe

- One machine, one subscription account, one program version (2.1.296), Windows. The macOS path is unvalidated.
- The served catalog was fresh in the program's cache (run 1: "fetched 222s ago"). A cold cache may fetch the catalog
  from the program's org route before answering; that is a catalog request, not a model request, but it was not observed.
- Cost was shown only by the absence of any `result`/usage message and of a model request; the plan's usage meter was not
  read.
- The probe ran inside a child Claude Code session, so the inherited `CLAUDE_CODE_*` variables differ from a user's plain
  shell. Runs 2 to 5 add only Peer Spec's two variables to that environment; re-check once from a plain shell if exactness matters.

## Decision for D7

PASS: adopt D7. Discover models from `initialize`, run with a turn's environment, cache by program identity plus
configuration digest, refresh with Refresh models, and fall back to the labelled curated list when discovery fails. The
default effort per model must come from a Peer Spec rule because the response carries none.

Reproduction: spawn the argv above, write the request line, close stdin, collect stdout. Raw unredacted outputs are not
kept in the repository.
