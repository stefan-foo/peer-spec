# Codex tool-class inventory (T0.9)

| Field | Value |
|---|---|
| Task | T0.9 (REQ-053.1, 053.4, 053.8; DR-07) |
| Date | 2026-10-05 |
| Build commit | `a565e4e` |
| Codex | 0.160.0 (Codex desktop app package on the Windows host); source tag `rust-v0.160.0` |
| Method | Source reading at `rust-v0.160.0` (`codex-rs/core/src/tools/spec_plan.rs` and handlers), `codex.exe features list`, `codex.exe app-server generate-json-schema` with and without `--experimental`, official docs (learn.chatgpt.com, formerly developers.openai.com/codex). No turn was started and no model was called. |
| Observer | Research agent, reviewed by the implementing agent |

Labels: **verified** (source line, generated schema or `features list` on this host), **assumption** (not traced).

## Tool classes

The command sandbox (Seatbelt, bubblewrap and seccomp, Windows restricted token) applies to spawned commands only (docs, sandboxing page). Other tools need their own switch.

| Tool | Class | Where it runs | Expected label (macOS / Linux / Windows) | Switch | Probe without a model |
|---|---|---|---|---|---|
| `exec_command`/`write_stdin` (unified exec); one-shot shell when unified exec is off | Shell commands | Child process under the sandbox transform with the thread's permission profile (verified, `spec_plan.rs`) | OS-enforced; Windows mode `windows.sandbox = unelevated \| elevated \| mxc` | `features.shell_tool`, `features.unified_exec` | `command/exec` with the same profile exercises the same transform: allowed and denied reads, writes, network |
| `apply_patch` | File tools (write) | Codex process through the filesystem layer with a `FileSystemSandboxContext` (verified, `runtimes/apply_patch.rs:87-110`) | Provider-enforced; OS enforcement through the sandboxed filesystem helper not traced (assumption) | Model-dependent (`apply_patch_tool_type`); no feature flag in 0.160.0 | None without a turn |
| `view_image` | File tools (read) | Same filesystem layer (verified, `handlers/view_image.rs:159-177`) | Provider-enforced (same caveat) | `features.view_image` (on) | None without a turn |
| Web search | Web tools | Hosted by OpenAI; no local process (verified, `hosted_spec.rs:13-49`) | Not sandboxed; the profile's `network.enabled=false` does not apply | Top-level `web_search` (`disabled`, `cached` default, `indexed`, `live`) | `config/read` shows the effective value |
| Image generation | Other (hosted) | OpenAI backend; offered only for some accounts and models (verified, `spec_plan.rs:727-762`) | Not sandboxed | `features.image_generation` (on) | `config/read` |
| MCP tools and resources | Integrations | stdio servers are child processes started without the sandbox transform (verified, `rmcp-client/src/stdio_server_launcher.rs:282`); HTTP servers are remote | Not sandboxed | `mcp_servers` (the core sends `{}` when disabled) | `config/read`, `mcpServerStatus/list` |
| Apps and connectors | Integrations | Remote through the Codex apps backend | Not sandboxed | `features.apps` (on); **not** disabled by `features.plugins=false` (verified, `spec_plan.rs:657-662`) | `config/read`, `app/list` |
| Plugins and plugin-install tools | Integrations | Contribute skills, MCP servers and apps (rows above); install tools in process | Not sandboxed | `features.plugins`, `features.tool_suggest` | `plugin/list` |
| Skills | Other | Prompt text; bundled scripts run through the shell tool | n/a | The core sends `orchestrator.skills.enabled=false`; this key is not confirmed for 0.160.0 (assumption) | `skills/list` |
| `update_plan`, `request_user_input`, timers and context tools | Other (control) | In process, no side effects | In process | Feature flags | `features list` |
| Multi-agent tools | Other | In process; sub-threads inherit the policy (assumption) | Same as the parent thread (assumption) | `features.multi_agent` (on) | `config/read` |
| Code mode | Other | Separate `codex-code-mode-host` process; no sandbox reference found (assumption) | Not sandboxed host (assumption); nested calls as their tools | `features.code_mode` (off) | `features list` |
| Browser use, computer use | Other | Desktop app extensions; not traced | Unknown | `features.browser_use`, `features.computer_use` (on) | `config/read` (assumption: may not be exposed to other clients) |

## App-server methods that start processes

| Method | Sandboxed | Source |
|---|---|---|
| `command/exec` (and write, terminate, resize) | Yes; takes `permissionProfile` (experimental) or `sandboxPolicy` | Generated schema (verified) |
| `process/spawn` (experimental) | **No** ("without a Codex sandbox") | Generated schema (verified) |
| `thread/shellCommand` | **No** ("runs unsandboxed with full access") | Generated schema (verified) |
| `turn/start`, `review/start`, `thread/compact/start`, `thread/fork`, `thread/resume` | Model tool calls per the table above | |
| `mcpServer/tool/call`, `mcpServer/resource/read`, `config/mcpServer/reload` | No | Generated schema (verified) |
| `fs/*` | Not stated | Generated schema |

## Provider spawns in the core (`crates/peer-spec-core/src/agent/`, at `a565e4e`)

| Site | Purpose | `peer-ask` profile | Integration overrides |
|---|---|---|---|
| `transport/process.rs:41-71` | The single `app-server --stdio` spawn primitive | caller's | caller's |
| `policy.rs:149-205` `verify_runtime` | Sandbox probe through `command/exec` | yes | yes |
| `policy.rs:250-290` `discover` | `model/list` | no (no commands run) | yes when a configuration is given; none with `None` |
| `opening.rs:69-85` | Turn and refinement sessions; `verify_integrations` records `features`, `web_search`, `tools`, `mcp_servers` | yes | yes |
| `runner.rs:249`, `runner.rs:181` | `thread/start`/`resume` with `permissions: peer-ask`, `turn/start` | yes (verified by `verify_thread`) | yes |
| `runner/context.rs:42` | `thread/compact/start` | yes | yes |
| `refinement/provider.rs:44-100` | Refinement turn | yes | yes |
| `skills.rs:265-277` | `skills/list` | no | **partial**: only `features.plugins=false`; no `mcp_servers={}`; nothing with `None` |
| `prompt_protocol.rs:42-55` | `generate-json-schema` (no session) | n/a | n/a |
| `diagnostics.rs:186-216` | Diagnostics session | yes | enables MCP and plugins |

The core never calls `process/spawn` or `thread/shellCommand`.

## Findings for T1.23 and T1.24

1. **Hosted tools have no Peer Spec switch.** `base_overrides` (`policy.rs:239-246`) sets nothing for `web_search`, `features.apps` or `features.image_generation`. Under D19, web search follows the user's Codex configuration (default `cached`) and apps stay on. The matrix must label web search, apps, image generation and MCP **not sandboxed** whenever they are effective; `verify_integrations` must read their effective values, not only record them (it records but does not assert).
2. **`apply_patch` and `view_image` are file tools outside the command sandbox.** Until the sandboxed filesystem helper is traced or probed per OS, their label is provider-enforced, and a model-free probe does not exist.
3. **`skills/list` discovery misses the MCP override** (F-03 is not fully closed): apply `integration_overrides` to every spawn (DR-07).
4. **`orchestrator.skills.enabled` is unconfirmed for 0.160.0.** An unknown `-c` key may be ignored silently; T1.23 must confirm each override key against the pinned Codex.
5. **Porting:** `verify_binary` refuses non-macOS hosts, the probe uses `/usr/bin/perl`, and the transport uses Unix process groups (`policy.rs:140`, `transport/process.rs`); Windows paths inside `-c` TOML overrides must be quoted as TOML strings (JSON escaping happens to be valid TOML for basic strings; to verify in T1.23).
6. The npm Codex 0.144.6 was not examined; feature names and the `permissionProfile` parameter may differ there (see P8).
