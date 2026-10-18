# SPEC-021 research: how multi-provider tools organise providers and models

Collected 2026-10-18 by five research passes (current code, OpenCode, GUI editors, agent-orchestrator apps, usage
terms), reconciled here. Claims cite their source; "secondary" marks news or third-party summaries. Pages change
often: re-check the policy sources before a release. This is not legal advice.

## 1. Peer Spec today (verified in code on `main` 2026-10-18)

- Providers are a closed enum `ProviderKind { Codex, ClaudeCode }` (`crates/peer-spec-core/src/agent/providers.rs`);
  provider differences are `match`es on it, with `UsageCapabilities` as the one capability table (SPEC-012 D2).
- **Codex** runs `codex app-server --stdio`; models come from `model/list` (with `supportedReasoningEfforts`,
  `defaultReasoningEffort`, `hidden`), cached by executable identity in `codex/provider_cache.rs`. Sign-in is Codex's
  own; Peer Spec reads it only when reading limits (`account/read`). `InstallState::Ready` does not check sign-in.
- **Claude Code** runs the user's installed `claude` binary headless, one process per turn
  (`claude -p --input-format stream-json --output-format stream-json …`, `claude/invocation.rs`). The environment is
  the user's own plus two telemetry opt-outs; no credential variable is set or removed; `--bare` is never passed.
  Status runs `claude --version` (minimum 2.1.296) and `claude auth status` (decodes only `loggedIn`, `authMethod`).
  Models are a hard-coded allowlist (`claude/models.rs`: Opus 5.5, Sonnet 5.5, Haiku 5.5, efforts
  low–max). No discovery cache (SPEC-010 REQ-069.1 undelivered).
- **Settings files** (data directory): `settings.toml` (`[provider]` default model and the shared switches,
  `[provider.codex]`, `[provider.claude]`), `model-visibility.json` (shown models, shown levels per model; `null` =
  all), plus per-feature default files. No settings table in SQLite.
- **Settings UI**: one "Agent" page holds Providers (two `ProviderSection` rows), Usage limits, Default models,
  Models (flat table: eye, name, level chips; no provider grouping), Edits, Other people and Safety (MCP, plugins,
  skills — Codex-oriented — and the Claude-only "run commands" switch). The content column is capped at 720 px.
- **Composer picker** (`ComposerOptions.tsx` in a `MenuPopup`): a Model list, then "Reasoning" with a
  `SegmentedControl`. `.ps-menu` has `min-width: min(260px, …)` and `max-width: min(360px, …)` but no width, so
  the menu sizes to its content: Claude's five levels widen it, a three-level model narrows it, a one-level model
  removes the Reasoning row (height drops), and `align="end"` makes the left edge jump. This is the reported resize.
- Window minimums: main 900×600, discussion windows 420×320 (`crates/peer-spec-desktop/src/app_windows.rs`).

## 2. OpenCode (anomalyco/opencode, formerly sst/opencode)

- Catalog from models.dev (75+ providers), bundled snapshot plus periodic refresh
  ([providers](https://opencode.ai/docs/providers/), `packages/core/src/models-dev.ts`).
- Auth: `/connect` or `opencode auth login`; methods per provider (API key, OAuth, device code); credentials in
  `~/.local/share/opencode/auth.json`; env and config sources too. On `dev`, auth is a typed method registry
  (`oauth`, `command`, `key`, `external`, `env`, each with an optional form), used by built-in provider plugins and
  third-party plugins alike (`packages/plugin/src/effect/README.md`).
- Per provider: `options` (baseURL, headers, timeouts), model `whitelist`/`blacklist`; global
  `enabled_providers`/`disabled_providers` (block wins) ([config](https://opencode.ai/docs/config/)).
- Reasoning as **variants** per model (Anthropic `high`/`max`, OpenAI `none`…`xhigh`), cycled with `ctrl+t`; v2
  chooses the variant per session, not on the global default ([models](https://opencode.ai/docs/models/)).
- Desktop/web settings (from source, `packages/app/src/settings/`): tabs include **Providers** ("Connected
  providers" with a source tag — Environment, API key, Account, Config — Disconnect only for stored credentials,
  multi-account menu; "Popular providers" with Connect) and **Models** ("Choose which models appear in model picker":
  search, collapsible provider groups, a switch per model and per group).
- Picker: Favorites, Recent, then provider groups, search, "Manage models" and "Connect provider" in the footer.
- Anthropic: Claude Pro/Max OAuth was removed in v1.3.0 after legal requests (PR
  [#18186](https://github.com/anomalyco/opencode/pull/18186), 2026-03-19); OpenCode had sent Claude Code's beta
  header (secondary: VentureBeat). Anthropic is now API key only in OpenCode.

## 3. GUI editors

- **Zed** ([configuration](https://zed.dev/docs/ai/configuration), [external agents](https://zed.dev/docs/ai/external-agents)):
  Agent Settings has LLM Providers (a section per provider, API key in the OS keychain, env var overrides), External
  Agents (ACP; install from registry or a custom `agent_servers` command) and MCP. External agents own their auth
  and models ("/login" inside the thread). Visibility is only favourites. Reasoning for ACP agents is a
  `thought_level` config option; Zed PR [#50246](https://github.com/zed-industries/zed/pull/50246) fixed stale levels
  when switching models — rebuild the level list on every model change.
- **VS Code Copilot** ([language models](https://code.visualstudio.com/docs/copilot/customization/language-models)):
  a "Manage language models" editor — searchable table grouped by provider, visibility toggle per row, gear per
  provider for key/endpoint, "Add models", extension-contributed providers. Picker: hover shows an eye (hide) and pin;
  reasoning models show a "Thinking effort" **submenu**; the chip reads "Model · High"; models without levels have no
  arrow, so nothing resizes.
- **Cursor** (forum, staff posts 2026-04/05): moved from one row per effort variant to one row per model family
  with an Edit control for the level, after user complaints.
- **JetBrains** ([providers & keys](https://www.jetbrains.com/help/ai-assistant/settings-reference-models.html)):
  provider dropdown, key/URL, **Test connection**; ACP agents under Settings › Agents.
- **Junie CLI**: `/effort` levels depend on the model; unsupported values fall back silently (Peer Spec should show
  the fallback instead).

## 4. Apps that run local agent CLIs

- **T3 Code** ([docs](https://github.com/pingdotgg/t3code/tree/main/docs/user)) — closest analogue. Settings ›
  Providers: a card per provider (Codex, Claude, Cursor, Grok, OpenCode, Antigravity), version and "behind latest"
  with Update now, binary path, environment overrides (secrets masked), config home (`CODEX_HOME`,
  `CLAUDE_CONFIG_DIR`), custom model IDs, per-project enable with Reset, "Refresh provider status". "Add provider →
  Local ACP command" (command, args, env, display name). Provider **instances** (several accounts per provider). Auth
  delegated to each CLI (`claude auth login`, `codex login`); Codex also offers in-app ChatGPT sign-in.
- **Conductor** ([providers](https://www.conductor.build/docs/guides/providers)): Settings › Harnesses with per-harness
  credentials and auth status; warns that a stray `ANTHROPIC_API_KEY` silently moves usage to API billing; uses
  Claude Code through the Agent SDK.
- **Vibe Kanban**: Settings › Agents, two columns (agents | named configuration variants with env table).
- **Emdash**, **Jean**, **opcode**: auto-detect CLIs on PATH and known locations (opcode picks the highest version),
  delegate login to each CLI, remember model and effort per agent.
- **Goose**: API, CLI and ACP providers; "Thinking effort" dropdowns only for models that have them.
- **ACP** ([session config options](https://agentclientprotocol.com/protocol/session-config-options),
  [authentication](https://agentclientprotocol.com/protocol/authentication)): agents report `configOptions`
  (`model`, `thought_level`, `mode`) and the client renders them in order and re-renders on update; auth methods
  `agent` and `terminal` (the client runs the agent's login interactively). A public registry lists ~42 agents.
- **Codex app** ([models](https://learn.chatgpt.com/docs/models)): effort labels differ per client (Light, Medium,
  High, Extra High); exotic levels (Ultra) are opt-in.

## 5. Usage terms

**Anthropic** — [Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance) (fetched
2026-10-18):
- Subscription OAuth is for subscribers using Claude Code and Anthropic's apps; product developers "should use API
  key authentication". Third parties may not offer Claude.ai login in their apps, route requests through Free/Pro/Max
  credentials on users' behalf, or "collect, store, or intermediate" Claude.ai credentials or tokens.
- The restriction does not prevent "an end user from signing in to the unmodified Claude Code binary with their own
  Claude subscription".
- Products that run Claude Code: binary unmodified, no auth method removed, no paying for or reselling usage, each
  user authenticates themselves; plain-text "runs Claude Code" is fine, the name or logo may not be part of the
  product's name or imply endorsement.
- [Agent SDK overview](https://code.claude.com/docs/en/agent-sdk/overview): third parties may not offer claude.ai login
  or rate limits "unless previously approved" (stricter wording than for the CLI).
- [Support article 15036540](https://support.claude.com/en/articles/15036540), update of 7 Oct 2026: the Agent SDK,
  `claude -p` and third-party apps can still use subscription limits; the June credit change was paused.
- History (secondary): January 2026 server-side block of tokens used outside Claude Code (OpenCode spoofed headers);
  February docs wording, later called a "docs clean up"; April: OpenClaw-style third-party tools moved to extra usage.

**Assessment for Peer Spec.** What Peer Spec does — start the user's own unmodified `claude`, signed in by the user,
never reading or storing tokens, no `--bare`, no stripped auth method, open source, local — is the shape Anthropic's
own carve-out describes. What was blocked elsewhere (token extraction, header spoofing, in-app Claude login) Peer
Spec does not do. Remaining grey areas: whether a third-party app starting the CLI counts as routing requests "on
behalf of" users, how billing for such use evolves, and naming. Residual risk: low to moderate. Ways to keep it low
are requirements in REQ-138. Only written confirmation from Anthropic turns grey into approved.

**OpenAI** — [app-server](https://learn.chatgpt.com/docs/app-server): app-server is the interface for rich clients;
its authentication "has never been permitted for commercial or hosted services", while local or open-source apps may
keep using it; Codex owns the `chatgpt` and `chatgptDeviceCode` login flows; `chatgptAuthTokens` (host app holds
tokens) is experimental and should be avoided; identify the client with `clientInfo.name`. Peer Spec (local, open
source, Codex-owned login) is in the tolerated category; a hosted or commercial edition would need "Sign in with
ChatGPT" partnership instead.

## 6. Patterns adopted, deferred or rejected

| Pattern | Seen in | SPEC-021 |
|---|---|---|
| Separate "Providers" (connection) from "Models" (what pickers show) | OpenCode, VS Code | Adopted (D1) |
| Provider row with status, version, sign-in method, switch; details on demand | T3, Conductor, OpenCode | Adopted (D2) |
| Auth owned by the agent program; show its state, never hold tokens | Zed, T3, Goose, ACP | Adopted (D3) |
| Show auth source (subscription vs API key) to prevent billing surprises | Conductor | Adopted (D3) |
| Models grouped by provider, collapsible, group toggle, search | OpenCode, VS Code | Adopted (D4) |
| Reasoning list rebuilt per model, stable picker frame | VS Code, Zed #50246 | Adopted (D5) |
| Model list discovered from the agent, cached by binary identity | Codex app-server, ACP | Adopted for Claude Code if the probe holds (D7, Q3) |
| Test connection / Check again | JetBrains, T3 | Adopted (existing Check) |
| Add provider: local ACP command | T3, Zed, JetBrains | Later (own spec) |
| Provider instances / several accounts | T3, OpenCode | Later |
| Per-project provider enablement | T3 | Later |
| Environment variable editor per provider | T3, Vibe Kanban | Later |
| Favourites and recents in the picker | OpenCode, Zed, VS Code pin | Later |
| models.dev catalog, direct API-key providers | OpenCode, Zed | Rejected: Peer Spec runs agents, not raw model APIs |
| Effort baked into model names | Cursor (old), Warp | Rejected |
