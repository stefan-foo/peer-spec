# How agent tools name conversations and offer follow-ups (2026-10-19)

Source reading on GitHub and in official documentation by a research subagent; nothing run against a live provider
unless stated. Supports D15 and D16.

## Titles

| Tool | Mechanism | Model | When | Rename |
|---|---|---|---|---|
| OpenCode (`session/prompt.ts` `ensureTitle`, v1.2.27) | Separate call through a hidden `title` agent, no tools, temperature 0.5, ~350-token system prompt with few-shot examples, first user message as input; first line kept, cut to 100 chars. | `small_model` config, else the main model. | Started with the first user message, in parallel with the reply. | Only while the title is the default placeholder; a user rename wins. |
| Codex TUI (`tui/src/app/thread_title.rs`) | The app-server never generates names; the TUI starts a hidden ephemeral thread (read-only, tools and MCP off) and one turn with an output schema `{title, maxLength 36}`, low effort, 30 s timeout, prompt capped at 960 bytes; applies it with `thread/name/set`. | A small model for ChatGPT accounts, else the current model. | When the first user message completes and the thread has no name. | Applied only if the thread still has no name; a manual rename cancels it. |
| Claude Code | Background request to the small/fast (Haiku-class) model summarising the first prompt (sessions documentation). `claude -p` runs started from scripts get no generated title. No stream-json event carries a title. | Haiku-class. | Background, early. | `--name`, `/rename`, SDK `renameSession()` win. |
| happy (slopus/happy) | Asks the main agent: an MCP tool `change_title` and a system-prompt rule to call it at the start and when the title becomes stale. | The session model. | During the main turn. | — |
| Zed (`agent/src/thread.rs` `generate_title`) | Separate call with the whole history: "concise 3-7 word title…". | `thread_summary_model` (a fast model). | After the first turn completes. | Not checked. |

So titles are not built into the models: every tool either spends a separate small-model call (OpenCode, Codex TUI,
Claude Code, Zed) or asks the main agent through a tool (happy). Separate calls use normal tokens from the same
account, on a cheap model.

## Suggested follow-ups

- Claude Code: a separate background request after the reply on the session model, reusing the prompt cache (mostly
  cache reads plus a few output tokens); headless `--prompt-suggestions` emits `prompt_suggestion` messages.
- Agno, ChatJS, Qwen Code: a second call after the reply. ChatGPT, Perplexity, Cursor: no primary source found.

## Choice for Peer Spec (D15, D16)

Peer Spec cannot read provider credentials, so a separate call means another provider process per discussion
(`claude -p --model haiku --tools "" --system-prompt … --no-session-persistence --strict-mcp-config`, or an ephemeral
Codex thread with a small model): a cold start, a model choice that depends on the account, and a second code path per
provider. Asking the agent in its own reply (happy's approach, without an MCP server) costs a stable-instruction
paragraph that is cached with the prefix, one turn-context line while the title is provisional, and about ten output
tokens; it works the same for both providers and needs no process. The same trailer carries suggested replies, which
Claude Code's own suggestions would only give for one provider. The cost: the title arrives when the first reply is
posted rather than seconds after sending. Chosen: the trailer. If the delay turns out to matter, the Codex TUI pattern
(ephemeral thread, small model, `thread/name/set` semantics) is the fallback to add later.
