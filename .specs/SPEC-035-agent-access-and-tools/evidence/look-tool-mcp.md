# Agent tools across providers: transports and today's plumbing (SPEC-034 D7, step 1)

Evidence gathered on 2026-11-02 for the "look at design" tool and, more generally, for how Peer Spec's own tools and
extension tools can reach every provider. The evidence comes from:

- official documentation (linked below);
- the installed programs (`opencode --version` 1.19.3, `codex-cli 0.160.0`, `claude --version` 2.1.296), read through
  their `--help` output, `codex app-server generate-json-schema [--experimental]` and one ACP `initialize` exchange
  with `opencode acp`;
- the code on `spec034/look` at `ce132ed4`.

No model was called, and no real-provider probe has run yet.

## 1. What each installed provider supports

| Provider (installed) | Streamable HTTP MCP | stdio MCP | Native tool mechanism (not MCP) |
|---|---|---|---|
| Claude Code 2.1.296 | Yes: `--mcp-config` entry `{"type":"http","url":…,"headers":{…}}` (`streamable-http` is an alias). `claude mcp add --help` lists `-t, --transport (stdio, sse, http)` and `-H, --header`. | Yes (used today) | **SDK MCP servers** (in-process), as documented for the Agent SDK. Results may hold `image` blocks (base64 PNG, JPEG, GIF or WebP), which "reach Claude as visual input". The Agent SDK runs over the same stream-json control protocol: a `--mcp-config` entry of type `sdk` makes Claude Code send `control_request` `subtype: "mcp_message"` to the host on stdout, and the host answers on stdin. No port is needed. This wire shape comes from the earlier investigation of the SDK implementation; the public docs do not describe it. Peer Spec already decodes such requests and refuses them (`claude/tests.rs:1574`, `:1638`). |
| Codex 0.160.0 | Yes: `[mcp_servers.<name>]` with `url`, `bearer_token_env_var`, `http_headers`, `env_http_headers`, `startup_timeout_sec`, `tool_timeout_sec`, `enabled_tools`, `default_tools_approval_mode` and `tools.<tool>.approval_mode`. `codex mcp add --help` says: "Use --url for a streamable HTTP server", `--bearer-token-env-var`. Settable as `-c mcp_servers.<name>={url=…,http_headers={…}}`. | Yes (used today) | **`dynamicTools`** (experimental app-server API): the field exists only on `ThreadStartParams` (`--experimental` schema; absent from `ThreadResumeParams` and `TurnStartParams`). Codex calls the client with the server request `item/tool/call` (`DynamicToolCallParams`: `threadId`, `turnId`, `callId`, `namespace`, `tool`, `arguments`). The response content items include `inputImage {imageUrl}`, so an image can be returned. Peer Spec already opts into `experimentalApi` (`codex/transport.rs:102`). Because the tools are fixed at `thread/start`, a resumed thread (`thread/resume`, `codex/thread.rs:316`) cannot gain or change them. |
| OpenCode 1.19.3, ACP (`opencode acp`) | Yes: `initialize` answered `agentCapabilities.mcpCapabilities = {"http":true,"sse":true}`, so `session/new` and `session/load` accept `{"type":"http","name","url","headers":[{name,value}]}`. | Yes (used today) | Custom tools and plugins from configuration directories (`.opencode/tool`, plugins). Peer Spec's launch isolates the configuration and disables these on purpose (`opencode/invocation.rs:1-3`). ACP itself defines no client-provided tools. |
| OpenCode 2.x, server (`opencode serve`; **not installed here**) | Per [v2 MCP docs](https://opencode.ai/v2/docs/mcp-servers/): `mcp.servers.<name> = {type:"remote", url, headers}`, which "uses the MCP Streamable HTTP transport". This is set in **launch configuration only**. The v2 docs give no runtime route to add a server. The 1.x server docs list `POST /mcp {name, config}`, but this is not documented for 2.x. | `type:"local"`, `command` array | None documented beyond configuration (custom tools and plugins). |

Reference pattern for a desktop app that serves tools to agents: Figma's desktop MCP server listens on
`http://127.0.0.1:3845/mcp` (streamable HTTP). Its documented client setup is
`claude mcp add --transport http figma-desktop http://127.0.0.1:3845/mcp`
([Figma local server installation](https://developers.figma.com/docs/figma-mcp-server/local-server-installation)).

Docs: [Claude Code MCP](https://code.claude.com/docs/en/mcp), [Claude Agent SDK custom tools (SDK MCP servers)](https://code.claude.com/docs/en/agent-sdk/custom-tools),
[Codex MCP](https://learn.chatgpt.com/docs/extend/mcp?surface=cli), [OpenCode MCP servers (1.x)](https://opencode.ai/docs/mcp-servers/),
[OpenCode v2 MCP servers](https://opencode.ai/v2/docs/mcp-servers/), [OpenCode server API](https://opencode.ai/docs/server/).

### Not yet verified

These points still need a real-provider probe:

- **Images in a tool result.** We have not confirmed that each provider passes an MCP image block to the model:
  - Claude Code renders MCP image content;
  - for Codex and OpenCode this is unconfirmed.
- **Tool approval.** Each provider decides on approval differently:
  - Claude: our `--settings` allow rules decide;
  - Codex: `default_tools_approval_mode` or the per-tool `approval_mode` decides;
  - OpenCode: `permission` rules `<server>_*` decide.

## 2. Process and session lifetimes (they decide how a token can be scoped)

| Provider | Process | When MCP configuration is fixed | Consequence for a per-turn credential |
|---|---|---|---|
| Claude Code | One long-lived process per agent context, reused across turns (`claude/live.rs:1-30`). The `LaunchIdentity` includes the arguments. When they differ, the process restarts with `--resume` (`live.rs:52-62`). | At process launch (`--mcp-config`) | A token that changes each turn changes the arguments. That restarts the process on every turn: no context is lost (`--resume`), but the warm process is lost. A token stable per context (per app run) keeps the process. An SDK server needs no token: calls arrive on the turn's own stdio. |
| Codex | A new `app-server` process per session open, with `-c` overrides (`codex/opening.rs:149-160`). The thread is resumed or started for each turn. | At process spawn (`-c`). For `dynamicTools`: at `thread/start` only. | A per-turn token in `-c` works. `dynamicTools` cannot be added to an existing (resumed) thread. |
| OpenCode 1.x ACP | A new `opencode acp` process per turn (`acp/turn.rs:98`). Servers are given in `session/new` and `session/load` (`acp/turn.rs:110`). | Per turn | A per-turn token works directly. |
| OpenCode 2.x server | **One shared server per program**, serving every turn concurrently, each turn in its own OpenCode session (`opencode/server.rs:1-20`). Configuration is set at launch through `OPENCODE_CONFIG_CONTENT` (`opencode/server/launch.rs:54-58`, `"mcp":{}`). | At server launch | No per-turn or per-session MCP configuration is documented. An MCP request from the shared server does not say which OpenCode session made it. While several turns run on one server, a call cannot be attributed to one turn by credential alone. |

## 3. How Peer Spec passes extension MCP servers today

Source: `agent/extensions.rs`. `McpServer {name: "peerspec-<id>", command, args: ["mcp","--root",<cwd>]}` is always
stdio. A turn reads the servers from its capture (`SessionPlace::mcp_servers`, `capture.rs:2452`).

| Provider | Turn | Compact now | Tool permission | Boundary or verification |
|---|---|---|---|---|
| Claude Code | `--strict-mcp-config --mcp-config {"mcpServers":{name:{"type":"stdio",…}}}` (`claude/invocation.rs:296-300`, `:495-507`), via `claude/turn.rs:159`. | `claude/compaction.rs:77` | `--settings` allow `mcp__<server>__*` (`invocation.rs:407-416`) | `extensions::add_to_boundary` (`claude/turn.rs:350`). `system/init` may report only these servers (`turn.rs:737`). |
| Codex | `-c mcp_servers.<name>={command=…,args=…}`, or the whole `mcp_servers` table when the user's servers are off (`codex/policy.rs:593-627`, `codex/opening.rs:149`) | `codex/compaction.rs:117` | No explicit approval setting is passed today | `verify_mcp_servers` checks that `mcpServer` status reports exactly these servers (`policy.rs:634`). Recorded as `extension_mcp_servers` in the continuity boundary (`codex/boundary.rs:80-91`). |
| OpenCode 1.x ACP | `mcpServers` of `session/new` and `session/load` as ACP stdio servers (`acp/client.rs:16-28`, `acp/turn.rs:88-118`) | No compaction (refused) | `permission` `<server>_*: allow` (`opencode/invocation.rs:28-33`) | `add_to_boundary` (`acp/turn.rs:95`) |
| OpenCode 2.x server | **Not passed.** The launch configuration has `"mcp":{}`, and a turn whose command requires extension tools is refused with "This extension needs agent tools, which Peer Spec cannot provide to OpenCode 2 yet" (`opencode.rs:295-300`). | Not applicable | Not applicable | Not applicable |

Peer Spec has **no HTTP server crate** in the core. `Cargo.lock` contains `hyper 1.11.1` and `tokio 1.53.2` through other
crates, but `peer-spec-core` depends only on `ureq` (client). The collaboration host binds `std::net::TcpListener` itself
(`collaboration/host.rs:129`, `:3014`) with its own TLS framing, not HTTP. A streamable-HTTP MCP server in the core
would therefore be either:

- a small HTTP/1.1 handler on `std` (POST JSON-RPC, then a single `application/json` response; `405` for GET and
  DELETE, which the MCP spec allows); or
- a new core dependency (hyper and tokio), which needs approval.

## 4. Options this evidence leaves open

| Option | Claude Code | Codex | OpenCode 1.x | OpenCode 2.x | New machinery |
|---|---|---|---|---|---|
| **A. One Peer Spec MCP server over streamable HTTP on 127.0.0.1** (Figma pattern) | `type:"http"` with an `Authorization` header. The token must stay stable per context, or the process restarts each turn. | `-c mcp_servers.peerspec={url=…,http_headers=…}` per session | `type:"http"` in `session/new` and `session/load`, per turn | `mcp.servers.peerspec` at server launch, with one token per server. A call is attributable to a turn only while that server runs one Peer Spec turn. | A loopback listener with an HTTP/1.1 handler on `std` (or approve hyper), a token registry, and a pending-look registry |
| **B. stdio bridge** (a mode of a shipped binary that forwards to the app) | stdio, as extensions today | stdio | stdio | `type:"local"`; the same attribution problem as A | Bridge binary mode, plus a local channel into the app (still a listener) |
| **C. Native where better, MCP elsewhere** | SDK MCP server (`type:"sdk"`). Calls arrive on the turn's own control channel: no port, no token, attribution exact. Extension servers could stay stdio. | `dynamicTools` on `thread/start` plus `item/tool/call`. Attribution is exact, and image output is supported. The tool cannot be added to resumed threads (existing contexts), and the API is experimental. Otherwise MCP as in A. | A (HTTP, per-turn token) or B | A or B, with the attribution limit | The control-protocol handler for Claude; an `item/tool/call` handler and the thread-start restriction for Codex; plus A or B for OpenCode |

Common to every option: the core owns the tool list, dispatch, authority (live run, a screen of the run's
specification, bounded sizes) and the pending-look registry (the turn's cancellation and a deadline). The host renders
through the existing off-screen capture (`peer-spec-desktop/src/design_capture/look_again.rs`).
