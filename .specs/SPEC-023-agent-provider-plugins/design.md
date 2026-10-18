# SPEC-023 design notes

Status: **Draft (2026-10-18).** Moved from SPEC-021 design on the split. [Requirements](requirements.md) decide behaviour.

## Why ACP, and what it costs

**What a provider is here.** Peer Spec's providers are agent programs (a harness with its own tools, sign-in and
model catalogue), not model APIs. OpenCode's "75+ providers" are model APIs behind one harness, OpenCode itself; it
can afford that because its catalogue is data (models.dev) and the AI SDK, and only special sign-ins need code. Peer
Spec's equivalent of "all providers" is therefore "all agent programs", and the equivalent of OpenCode's catalogue is
whatever each agent program supports.

**What a native adapter costs.** Measured on `main` (2026-10-18), production lines without tests:
`agent/providers/codex` 7,180 (plus 1,937 test lines), `agent/providers/claude` 2,718 (plus 1,012), shared
`agent/providers.rs` 414. A native adapter carries process and protocol handling, models, sign-in, usage, steering,
containment and the output contract. Ten native adapters would be roughly 30,000–70,000 lines to keep working against
programs that change monthly. That is why only the two main providers stay native.

**The extension point: ACP, one generic adapter.** The Agent Client Protocol is a JSON-RPC protocol over stdio that
about 40 agents speak (OpenCode, Goose, Gemini CLI, Cursor, Kilo, and adapters for Claude Code and Codex; Zed,
JetBrains, T3 Code and Goose use it as their plug-in route). One ACP adapter in the core (estimated 2,000–3,000
lines: launch, `initialize` and authentication methods, `session/new`, prompt and streamed updates, permission
requests, client file and terminal methods, `configOptions` for model, reasoning level and mode) would add any of
them without provider-specific code:

- "Add provider" stores `{id, display name, command, args, env}` in `[provider.<id>]`, or takes an entry from the
  public ACP registry (install command shown and confirmed by the user; Peer Spec runs nothing it did not show).
- Models and reasoning levels come from the agent's `configOptions` (`model`, `thought_level`) and appear on the
  Models page and in the model menu like built-in ones (SPEC-021 REQ-143).
- Sign-in follows ACP's methods: `agent` (the agent handles it) or `terminal` (the user runs the agent's login).
- Capabilities degrade visibly: no usage limits or steer unless reported, and the protection tier of D3.

**Example: local models through Ollama.** Peer Spec would not talk to Ollama. A user installs an agent that supports
Ollama (OpenCode lists Ollama among its providers; Goose too), adds it as an ACP provider, and picks its Ollama
models in Peer Spec. Codex can also be configured for local models in its own configuration; whether app-server's
`model/list` then reports them is not verified.

**How this fits SPEC-022.** An ACP agent is a *program plugin* in SPEC-022 terms: installed from the official catalog
or a file (or added as a bare command), listed on the Extensions page, and shown on Providers and Models like the
built-in providers. Official provider extensions are ACP agents or adapters packaged with a manifest, optionally
implementing the Peer Spec extension methods.

**Prepared by SPEC-021.** The common status shape (SPEC-021 D8), id-keyed settings and model references, and
interfaces that list what the core reports (SPEC-021 REQ-143) make this specification additive.

