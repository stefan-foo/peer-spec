# How agents receive Peer Spec's tools: advisor memo (2026-11-02)

An advisor (Fable) wrote this memo for SPEC-034 D7, the look-at-design tool. It is now input to SPEC-035. The facts by provider are in
`.specs/SPEC-034-design-mode-and-agent-transcript-refinements/evidence/look-tool-mcp.md` on branch `spec034/look`.

## Recommendation

Peer Spec runs **one MCP server over streamable HTTP on 127.0.0.1**. Every provider receives it through its standard MCP
configuration. Extension servers stay direct stdio servers. No native mechanisms are used.

**Why:**

- **Fewer bugs.** Every provider already serializes `McpServer`:
  - `claude/invocation.rs:495-507`
  - `codex/policy.rs:593-627`
  - `acp/client.rs:16-28`
  - OpenCode 2 `server/launch.rs:54-58`

  The built-in server becomes one more entry, `McpServer::Http { name, url, token }` beside `Stdio`, so each provider gets
  one more match arm. The name-based checks stay as they are: `verify_init`, `verify_mcp_servers` and
  `extensions::add_to_boundary`.
- **Continuity.** The MCP configuration lives where each provider already fixes it. Resumed Codex threads keep
  configuration-level MCP servers. They would not keep `dynamicTools`, which also exist only on `thread/start` and are
  experimental, so `dynamicTools` is rejected.
- **Rejected:** Claude SDK MCP (an undocumented wire, a second dispatch path, unproven under `--restricted`) and a stdio
  bridge binary (still needs a listener into the app, plus Windows stdio hazards).
- **Reference.** Figma's desktop app serves `http://127.0.0.1:3845/mcp`. `claude mcp add --transport http`, Codex
  `mcp_servers.<n>.url` and OpenCode `remote` all accept exactly this kind of server.
- **UX.** The person configures nothing. The agent sees the tools under the usual `peerspec` server name.

**Per provider.** The bearer token is minted per provider process or session, the same lifetime as its MCP
configuration, so Claude does not restart every turn.

- **Claude Code:** `--mcp-config` gets a `type:"http"` entry; `--strict-mcp-config` stays; the allow rule is
  `mcp__peerspec__*`; `verify_init` expects the server.
- **Codex:** `-c mcp_servers.peerspec={url, http_headers}`, added through `add_mcp_servers` and recorded in the boundary.
- **OpenCode 1.x (ACP):** a `type:"http"` entry in `session_servers`; permission `peerspec_*: allow`.
- **OpenCode 2.x:** `mcp.servers.peerspec = {type:"remote", url, headers}` at launch, with one token per server launch.

**The listener:**

- The core owns it: a `std::net::TcpListener` on `127.0.0.1:0`.
- It is bound once per opened workbench, at the first turn that offers tools, never by a view.
- It is a minimal hand-written HTTP/1.1 server:
  - `POST /mcp` with a JSON-RPC body answers `application/json`, or 202 for a notification.
  - `GET` and `DELETE` answer 405.
  - `Origin` must be absent or a loopback address.
  - The bearer token is required.
- It follows the style of `collaboration/host.rs:129` and the hand-written client in `opencode/server/http.rs`, so it
  adds no dependency.
- It serves `initialize`, `tools/list`, `tools/call` and `ping`.

## Result flow

1. `tools/call look_at_design` runs inside the core. The token leads to its holder, then to the holder's single live run,
   then to the run's specification and agent copy.
2. The core checks authority: the screen belongs to that specification and the sizes are bounded. The height defaults to
   the request's viewport, otherwise 16:10.
3. The core registers an in-memory pending look (30-second deadline, the turn's cancellation) and publishes a change notice.
4. The host's capture loop renders the screen in CEF and answers through `Workbench::answer_look`.
5. The core stores the picture as run evidence and returns MCP content: an image (base64 PNG) and the text "‹screen› at W × H".
   A timeout or cancellation returns a tool error.
6. The transcript row comes from the provider's own tool-call item, joined to the stored picture.

**Extension servers:** they stay direct stdio servers, unchanged. Proxying them through the Peer Spec endpoint would need an
aggregator, which is the largest new source of bugs and gives the agent nothing it can see.

## OpenCode 2.x and Codex

- **OpenCode 2.x** gets the built-in server at launch.
  - The core answers a call only while that server has exactly one live Peer Spec turn; otherwise it returns a typed tool
    error.
  - Extension stdio servers stay refused there until OpenCode 2 is installed and probed. The later path is `type:"local"`
    entries in the launch configuration, with the server relaunched when the set of extensions changes.
- **Codex** uses no `dynamicTools`. Add `tools.look_at_design.approval_mode` only if the probe shows a prompt.

## Probes before implementation

1. **Codex:** its rmcp HTTP client works against a JSON-only POST server, and image content reaches the model.
   - If the client fails, reply with `text/event-stream`.
2. **Claude Code:** a `type:"http"` server works under `--restricted --strict-mcp-config`, `system/init` lists it, and image
   blocks are accepted.
   - If not, use SDK MCP for Claude only.
3. **OpenCode 1.19.3:** an ACP `type:"http"` server in `session/new` with headers works, and the `peerspec_*` permission
   naming applies.
   - If not, use a stdio bridge for OpenCode 1 only.

## Delete or simplify

- **Core:** remove the database state machine of `design/look_again.rs`, which is 993 lines:
  - the Check and Turn rows in `design_checks`, and the table itself (dropped in a schema upgrade);
  - the posted "How it looks" message;
  - the automatic second turn.
- **Settings:** remove the look-again switch and its preference.
- **Host:** `design_capture/look_again.rs` keeps only: follow notices, render, answer.
- **Types:** `McpServer` becomes a two-variant enum. `SessionPlace::mcp_servers` (`capture.rs:2452`) appends the built-in
  entry on specification-discussion turns.
