# SPEC-026 research (2026-10-18)

Collected in the SPEC-021 session: my own reading of the harness code and of real session files, a Claude Code
documentation check, a survey of open-source apps that drive Claude Code, and an independent review by a stronger
model. Not verified by running the provider unless stated.

## 1. Real Claude Code sessions started by Peer Spec

Session files under `~/.claude/projects/*peerspec*` (Claude Code 2.1.296, 16 October 2026, builds before SPEC-020's
instruction changes landed).

Session `7c8c5555…` (three turns, one process each, `--resume` from turn 2):

| Turn | User message | Cache read | Cache written | Output |
|---|---|---|---|---|
| 1 | 15,894 chars | 0 | 13,171 | 224 |
| 2 (+4 min) | 17,680 chars | 13,171 | 7,154 | 224 |
| 3 (+1 min) | 17,552 chars | 20,325 | 7,088 | 153 |

- The system prompt (including `--append-system-prompt`) is stored as a `prompt_snapshot` attachment (10 parts,
  4,451 chars) when the session starts, not as a conversation message; it never appears in user messages.
- Turn 2 read everything of turn 1 from cache: no duplicated instructions.
- Each user message held: the prompt (36–79 chars), `peerspec_action` (613–2,236), `peerspec_inline_source`
  (1,274) and `peerspec_repository_instructions` (13,965: the whole `AGENTS.md`, every turn). The current code sends
  repository instructions once and a one-line reference afterwards (SPEC-020 decision 3); a session on the current
  build has not been measured.
- Replies arrive as a `StructuredOutput` tool call (the `--json-schema` mechanism).

## 2. Claude Code documentation (code.claude.com, fetched 2026-10-18)

- **System prompt on resume:** built on the first request, recorded in the session and reused until compaction,
  across `--resume`. A different `--append-system-prompt` later is ignored. `--system-prompt-snapshot off`
  (2.1.257+) rebuilds it every request, at the cost of cache reuse. (CLI reference, "System prompt flags in resumed
  conversations".)
- **Cache:** server-side, exact prefix, shared across processes. TTL 1 h on a subscription within plan usage,
  5 min with an API key unless `CLAUDE_CODE_PROMPT_CACHE_TTL=1h`. Broken by a changed tool set (so toggling
  commands costs one miss), model, fast mode, compaction; effort changes keep the cache on current models.
- **`--json-schema`:** print mode only; validated, re-prompted on mismatch, `error_max_structured_output_retries`
  when retries run out; a success can still lack `structured_output`.
- **Long-lived input:** `--input-format stream-json` keeps a session open for queued messages; `interrupt`,
  `setModel`, `setPermissionMode` work only there; tools cannot change mid-session; system-prompt options have no
  effect mid-session.
- **`--restricted`** (2.1.248+): removes command and code tools and WebFetch unless named in `--tools`, confines
  file tools to the working directories, loads only managed settings and `--settings`, refuses bypass permissions.
- **`--system-prompt`** replaces Claude Code's prompt and loses its tool guidance; append is recommended for coding
  agents.

## 3. Open-source apps that drive Claude Code (source read on GitHub)

| App | Process | System prompt | Permissions | Forced JSON | Per-turn context |
|---|---|---|---|---|---|
| Zed ACP adapter (zed-industries/claude-code-acp) | Agent SDK `query()`, long-lived, pushable input | `claude_code` preset + append, set once | `canUseTool`, hooks (PreToolUse on Edit/Write previews the patch) | no | ACP resources as content blocks |
| vibe-kanban (BloopAI) | CLI per run, `--resume`, stdio control protocol (initialize, set_permission_mode, hook callbacks) | none; text in the user message | `--permission-prompt-tool=stdio`, hooks | no | user text; Stop hook |
| claudecodeui (siteboon) | SDK `query()` per message, held-open input, `resume` | preset, no append | custom `canUseTool` | no | file tags in user text |
| Crystal (stravu) | CLI per turn, `--resume` | prepended to the first user prompt only | MCP `--permission-prompt-tool` | no | text |
| opcode (winfunc) | CLI per turn, `--resume` | none | skip permissions | no | text |
| t3code (pingdotgg) | SDK `query()`, long-lived queue; `setModel`, `setPermissionMode`, `interrupt` | not found | `canUseTool` | not found | — |
| happy (slopus) | SDK `query()`, pushable | one sentence appended (call an MCP tool to set the title) | permission handler to the phone app | no | text |
| agentapi (coder) | drives the terminal UI | — | — | — | — |

Lessons: nobody forces JSON; app actions go through MCP tools or hooks; system prompts are small and set once;
per-turn context sits in the user message; `--resume-session-at` supports rewinding a turn.

## 4. Independent review (second opinion)

Agrees the harness is right on facts-not-procedures, the stable prefix, workspace-derived proposals, trust labels,
the verified deny-by-default setup and auditability. Its top five changes, in order: drop the JSON contract;
stop refusing Codex contexts on wording changes; Windows Claude Code commands off by default with a send-time label;
give Claude Code a question tool and drop "Make this change?"; reconcile instructions with grants (scratch writes
under edit tools, network sentence, a Claude web switch). Open points it named: whether Codex keeps
`additionalContext` in thread history on resume, and the scratch-write refusal, both unverified.
