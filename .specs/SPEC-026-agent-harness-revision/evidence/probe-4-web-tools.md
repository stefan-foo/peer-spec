# Probe 4: web access for Claude Code (`WebSearch`, `WebFetch`) and Codex (web search)

- Date: 2026-10-19. Windows 11, Claude Code 2.1.296 (`claude-haiku-5-5`), codex-cli 0.160.0 app-server (`gpt-6-luna`, low).
- Raw logs: `%LOCALAPPDATA%\peerspec-probes\p4-claude-web\frames.jsonl`, `p4-codex-web\frames-{threadconfig,off,offapps}.jsonl`.

## Claude Code

Command: contract 2 without `--json-schema`, `--permission-mode dontAsk --restricted --tools Read,WebSearch,WebFetch`,
`--settings {"permissions":{"deny":[…],"allow":["WebSearch","WebFetch"]}}`. Prompt: "Search the web for the Rust 1.0
release date and fetch https://blog.rust-lang.org/2015/05/15/Rust-1.0.html, answer in one line."

- `system/init` tools: `["Read","WebFetch","WebSearch"]`. No `permission_denied`, `permission_denials: []`.
- Tool calls as they appear in the `assistant` line (what run details must list):
  - `{"type":"tool_use","name":"WebSearch","input":{"query":"Rust 1.0 release date"}}`
  - `{"type":"tool_use","name":"WebFetch","input":{"url":"https://blog.rust-lang.org/2015/05/15/Rust-1.0.html","prompt":"What is the release date …"}}`
- Results arrive as `user` tool_result lines with `tool_use_result`:
  - WebSearch: `{"query":"Rust 1.0 release date","results":[…links…],"durationSeconds":3.78,"searchCount":1}`
  - WebFetch: `{"bytes":451,"code":200,"codeText":"OK","result":"<summary by a small model>","durationMs":4050,"url":"https://…"}`
    (the page was a redirect; WebFetch reports it, the answer used the search results).
- `result.usage.server_tool_use` stayed `{"web_search_requests":0,"web_fetch_requests":0}` despite the calls; do not
  rely on it for counting. Cost of the turn: $0.0133.

## Codex

Toggle: `thread/start` (and `thread/resume`) param `config: {"web_search": "live"|"cached"|"disabled"}` (enum
`WebSearchMode`: disabled, cached, indexed, live) overrides the process-level `-c web_search=…`.

| Process `-c web_search` | Thread `config` | Observed |
|---|---|---|
| `"disabled"` | `{"web_search":"live"}` | `webSearch` item: started `{"type":"webSearch","id":"exec-…","query":"","action":null,"results":null}`, completed `{"type":"webSearch","query":"Rust 1.0 release date","action":{"type":"search","query":"Rust 1.0 release date","queries":null},"results":[{"type":"text_result","domain":"blog.rust-lang.org","title":…,"url":…,"snippet":…},…]}` |
| `"live"` | `{"web_search":"disabled"}` | **Still searched**, through the apps connector: `mcpToolCall` `{"server":"codex_apps","tool":"search_service.web_run","arguments":{"system2_search_query":[{"q":"Rust 1.0 release date official"}],"open":[{"ref_id":"https://blog.rust-lang.org/2015/05/15/Rust-1.0/"}],…},"appContext":{"connectorId":"connector_openai_search_service","appName":"Search Service",…}}` |
| `"live"` | `{"web_search":"disabled","features":{"apps":false}}` | No search or fetch item; answer from model knowledge. |

`WebSearchAction` variants: `search {query, queries}`, `openPage {url}`, `findInPage {url, pattern}`, `other`. Only
`search` was observed. The query is empty on `item/started`; read it from `item/completed`.

## Verdict: PASS (Claude Code); PARTIAL (Codex: `web_search` alone does not turn web access off)

## Implementation consequences

- Claude Code: web on = add `WebSearch,WebFetch` to `--tools` and `"WebSearch","WebFetch"` to `permissions.allow`;
  off = leave both out. List `tool_use.input.query` (WebSearch) and `tool_use.input.url` (WebFetch) in run details;
  `tool_use_result.code` gives the fetch status.
- Codex: set web search per thread with `config.web_search` on `thread/start`/`thread/resume` (`"live"` on,
  `"disabled"` off). When off, also set `config.features.apps = false` (or otherwise disable the
  `connector_openai_search_service` app), because the Search Service app gives the model web search and page opening
  without `web_search`. Turning apps off removes all apps, so check this against how Peer Spec records the apps
  integration today (`policy.rs` `integration_record`).
- Codex run details: list `webSearch` items from `item/completed` (`query` or `action.query`/`action.queries`,
  `action.url` for `openPage`/`findInPage`), and `mcpToolCall` items of `codex_apps`/`search_service.web_run`
  (`arguments.system2_search_query[].q`, `arguments.open[].ref_id`) when apps stay enabled.
