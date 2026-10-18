# SPEC-021 — Provider settings and provider organisation

Status: **Draft (2026-10-18). Not authorized; nothing built.** Decisions D1–D11 are proposals (D10 from the user) from the research in
[evidence/research.md](evidence/research.md) and need the user's review (open questions Q1–Q8). Design notes:
[design.md](design.md). Tasks: [tasks.md](tasks.md). Visual proposal (open in a browser):
[design/proposal.html](design/proposal.html). It is the reference for structure and density; this document wins
where they differ.

## Outcome and scope

Settings say clearly which agent programs Peer Spec can use, whether each one is ready and signed in, and which of
their models and reasoning levels the pickers offer. Provider connection (program, sign-in, limits, provider
options) is separated from model choice (which models and levels appear, which are the defaults), as OpenCode, VS
Code and T3 Code do. The model list across all providers, with a show toggle per model and per level, stays as it is
today, now grouped by provider. The composer model menu keeps one size while you switch models. Settings and the
menu reflow from the narrowest window the app allows to wide screens without fixed content widths.

The core gives every provider the same status shape (program, version, sign-in and how, models) so the interface
branches on capabilities rather than provider names, and Claude Code's models are discovered from the installed
program instead of a hard-coded list, if the probe in Q3 holds.

In scope: the desktop Settings (`desktop/src/features/settings`), the composer model menu
(`desktop/src/features/composer/ComposerOptions.tsx`, `desktop/src/components/MenuButton.*`), the core provider
status, settings file and Claude Code model discovery (`crates/peer-spec-core/src/agent/`), host commands and
bindings, feature docs and e2e scenarios. macOS: core best-effort, no Swift screens (FFI is not maintained).

Out of scope (recorded as later, see [research §6](evidence/research.md#6-patterns-adopted-deferred-or-rejected)):
adding providers through a local ACP command, several accounts or instances per provider, per-project provider
switches, a per-provider environment editor, favourites and recents in the picker, catalogs of raw model APIs
(models.dev) and API-key model providers that are not agent programs.

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| SPEC-010 | Optional providers, the user's own installation and sign-in (E1), `[provider.*]` sections (E12, E14) stay. **Override:** E5 "one selector lists visible models without showing providers" — the menu shows provider headings when visible models come from more than one provider (D6, Q4). E9 curated allowlist is replaced by discovery (D7) if Q3 holds. REQ-069.1 (cache by binary identity) is delivered for Claude Code by D7. |
| SPEC-012 | Usage limits move from Settings › Agent into each provider's details (D2). Capabilities and refresh rules are unchanged. |
| SPEC-015 | REQ-094 (Agent section with provider, default models, models, edits, safety) is restructured by D1. The one-choice rule (D12: a single choice renders as plain text) stays. |
| SPEC-016 | "Allow Claude Code to run commands" stays; it moves from Safety into Claude Code's details (D2). |

Frozen specifications are not edited; this one wins where it conflicts.

## Decisions

### Proposed (need the user)

| ID | Decision |
|---|---|
| D1 | Settings navigation becomes General, **Providers**, **Models**, Agent, Prompts, Storage and diagnostics, About. Providers holds connection; Models holds visibility and defaults; Agent keeps only behaviour shared by all providers (Edits, Other people). The Safety section is removed: all its rows are provider-specific and move per D2. |
| D2 | **Providers** lists every provider Peer Spec supports as one row: name, state ("Ready", "Not signed in", "Not installed", "Too old", "Off"), version, how it is signed in, and the Use switch. Selecting a row shows its details beside the list on wide windows and below it on narrow ones: Program (path, Find, Choose…, Reset to automatic), Sign-in, Usage limits, Check again, and that provider's own options (Codex: MCP servers, plugins, skills, web search "Follows your Codex configuration", and the Protection check, which asks Codex's sandbox; Claude Code: Allow commands). Nothing per provider remains on other pages. |
| D3 | Sign-in belongs to the agent program. Peer Spec shows the program's own sign-in state and method (for example "ChatGPT plan", "Claude subscription", "API key", "Cloud provider") and never reads, stores or passes credentials. Codex: "Sign in" and "Sign out" use the app-server's own ChatGPT login (Codex owns the browser flow). Claude Code: no in-app sign-in; the details show the `claude auth login` command with Copy (Q2). When Claude Code is signed in with an API key, the row says so, so usage that bills an API account is never a surprise. |
| D4 | **Models** keeps today's table (show toggle per model, a chip per reasoning level, search, at least one of each) and groups it by provider: a heading per provider with "‹n› of ‹m› shown", collapse, and Show all or Hide all for the group (the last shown model of all providers cannot be hidden). Default models (Discussions, Prompt refiner, Diagram repair) move to the top of this page. A provider that is off or not ready shows its heading with the reason and a link to Providers instead of an empty group. |
| D5 | The composer model menu keeps one width and height while you switch models: its width fits the longest reasoning set among the models it offers (not a fixed pixel width, clamped to the window), the Reasoning row stays for every model, and a model with one level shows that level as the only, selected choice. The level list is rebuilt from the selected model each time; a saved level the model does not offer is replaced by the model's default and the chip shows it. |
| D6 | The model menu shows a small provider heading over each group when visible models come from more than one provider; with one provider it stays a plain list (Q4). |
| D7 | Claude Code's models and levels are discovered from the installed program (its `initialize` response), cached by program identity like Codex's, and refreshed by Refresh models. The curated allowlist remains only as the fallback when discovery fails, labelled as such (Q3). |
| D8 | The core describes each provider with one status shape (enabled, program, version, install state, sign-in state with method, models, capabilities). Provider-specific settings live in that provider's `[provider.<id>]` section, including the switches now in `[provider]` that only Codex uses. `ProviderKind` stays a closed enum; no plugin mechanism is added for hypothetical providers. |
| D9 | Peer Spec states its terms posture in the product: Claude Code's details carry an info popover ("Uses your own Claude Code sign-in. Anthropic's terms apply.") and Codex's the equivalent for OpenAI. The provider is named in plain text ("Claude Code", "Codex"), never with its logo, and Peer Spec keeps its own name. |

| D10 | (User, 2026-10-18) Each provider's details show its own **Protection**. Codex: today's check of Codex's sandbox. Claude Code: on macOS, commands run in Claude Code's own sandbox (Seatbelt), which Peer Spec already requires and refuses to run without (`failIfUnavailable`); the details say so and Check confirms it. On Windows, where Claude Code has no command sandbox, the details say commands run unconfined, and the Allow commands switch's tooltip says the same. Where a provider's protection exists on a platform, Peer Spec uses it. |
| D11 | Codex and Claude Code stay **built in** with native adapters. Other agent programs are added later through one generic adapter for the Agent Client Protocol (ACP), not through code per provider and not through code plugins loaded into Peer Spec: "Add provider" takes a local command (or an entry from the public ACP registry), and models, levels and modes come from what the agent reports. Local models (for example through Ollama) arrive through an agent that supports them (such as OpenCode or Goose), not through Peer Spec calling model APIs. This specification only keeps the door open (REQ-143); ACP itself is its own specification (Q6). See [design.md, Extensibility](design.md#extensibility). |

### Open questions

| ID | Question | Proposed answer |
|---|---|---|
| Q1 | Split Settings › Agent into Providers, Models and Agent (D1)? | Yes. |
| Q2 | Claude Code sign-in: copyable `claude auth login` only, or also "Open terminal" that runs it? | Copy only. It keeps Anthropic's own flow in the user's hands; a launched terminal is closer to "offering Claude login" in the app. |
| Q3 | Discover Claude Code models from the program? Needs a probe that `initialize` lists models and levels without a model call or cost. | Yes if the probe passes; otherwise keep the allowlist and only fix the cache. |
| Q4 | Provider headings in the model menu (overrides SPEC-010 E5)? | Yes, only when two providers have visible models. |
| Q5 | Usage limits in the provider details instead of their own Agent card? | Yes; the composer usage popover is unchanged. |
| Q6 | Next increment after this one: "Add provider" with a local ACP command (D11), or favourites and recents in the picker? | ACP command first, as its own specification. |
| Q8 | (User, 2026-10-18) Rename Agent to "Harness" and make Prompts its subsection? | Keep the name **Agent**: the harness is the provider program (Codex, Claude Code), which lives on Providers, and "harness" is jargon. Do move **Prompts** under Agent (a section of the page, or a nested navigation item if its editor is too large for one page), so navigation becomes General, Providers, Models, Agent, Storage and diagnostics, About. |
| Q7 | ACP agents get weaker protection than built-in providers (Peer Spec can deny their permission requests and run them in the private copy, but cannot confine tools the agent runs itself, except by an OS sandbox around the whole process). Accept a visibly "less protected" tier for added providers? | Yes, labelled on the provider row and in its Protection, decided in the ACP specification. |

## Terms

- **Provider** — an agent program Peer Spec runs (Codex, Claude Code). **Sign-in method** — what the program reports
  it uses (subscription, API key, cloud provider). **Model menu** — the composer's Model and Reasoning menu.

## Requirements

### REQ-133: Settings structure

1. Settings SHALL present Providers, Models and Agent as separate sections (D1); every current control SHALL exist in
   exactly one of them, and settings search SHALL find it there.
2. No provider-specific control SHALL remain outside that provider's details (D2).

### REQ-134: Providers page

1. Each supported provider SHALL appear once with its state, version and sign-in method from the core, whether it is
   on or off. An unknown or unread sign-in state SHALL be shown as unknown, never as signed in.
2. Turning a provider off SHALL stop discovery and refuse its runs as today; turning it on SHALL discover it without a
   restart.
3. Check again SHALL re-read program, version, sign-in and models for that provider only and show the outcome.
4. Program path editing SHALL keep today's validation (absolute path, size limit) and lazy verification.

### REQ-135: Sign-in

1. Peer Spec SHALL NOT read, store, copy or pass provider credentials or tokens, and SHALL NOT pass options that skip
   a program's own sign-in (`--bare`) or remove a sign-in method.
2. Codex sign-in and sign-out SHALL use the app-server's own login methods in which Codex owns the browser flow; the
   host-held token login (`chatgptAuthTokens`) SHALL NOT be used.
3. Claude Code SHALL offer no in-app login (Q2); its details SHALL show the command to run and refresh the state on
   Check again and when the window regains focus.
4. A Claude Code sign-in through an API key SHALL be visible on the provider row.

### REQ-136: Models page

1. The model table SHALL group models by provider in a stable order (Codex, Claude Code, then others by name) with a
   shown count, collapse and a group toggle; collapse state is per person and survives restart.
2. Today's invariants stay: at least one model shown, at least one level per shown model, hidden defaults repaired
   by the core, refusals explained by the disabled control's tooltip.
3. Defaults (Discussions, Prompt refiner, Diagram repair) SHALL be on this page and offer only shown models and levels.
4. A provider that is off or not ready SHALL show its reason and a link to its row on Providers.

### REQ-137: Model menu

1. The menu SHALL NOT change width or height when the selected model changes among the models it offers (D5). Its
   width SHALL derive from its content and the window, never from a fixed pixel width.
2. The Reasoning row SHALL list exactly the selected model's shown levels, rebuilt on each change. A saved level the
   model does not offer SHALL be replaced by the model's default, visibly.
3. Provider headings SHALL follow D6.
4. The menu SHALL stay inside the window from the discussion window's minimum width (420 px) upward, wrapping level
   labels rather than clipping them, with full keyboard and screen-reader access.

### REQ-138: Terms posture

1. Peer Spec SHALL run each provider's program unmodified, with the user's own sign-in, and SHALL NOT bundle, share or
   resell provider credentials or usage.
2. Each provider's details SHALL carry the info popover of D9. Provider names SHALL appear as plain text without logos.
3. Before a release, the policy sources in [evidence/research.md §5](evidence/research.md#5-usage-terms) SHALL be
   re-checked and the result recorded in this specification's evidence.

### REQ-139: Core provider model

1. The core SHALL report one status per provider with: enabled, program path, version, install state, sign-in state
   (signed in with method, not signed in, unknown) and models (D8). The interface SHALL decide by these fields and
   `UsageCapabilities`, not by provider name, except for provider-specific options.
2. Provider settings SHALL be stored in `[provider.<id>]` sections; switches only one provider uses move into its
   section. Compatibility with older settings files is not a goal (the app has no users); invalid or missing values
   stay typed errors, not silent defaults.
3. Codex status SHALL include its sign-in state (today read only with limits).

### REQ-140: Claude Code model discovery (if Q3 holds)

1. Models and levels SHALL come from the installed program, cached by program identity (path, size, modification
   time, digest) and the configuration digest, and SHALL never be inferred from timing.
2. When discovery fails, the curated list SHALL be used and the Models page SHALL say the list is not from the
   program; the failure SHALL be visible in the provider's details.

### REQ-141: Responsive layout

1. Settings pages SHALL be usable from the main window's minimum width (900 px) to wide screens: the Providers list and
   details sit side by side when there is room and stack otherwise; tables keep columns readable without
   horizontal page scroll.
2. Content widths SHALL use fluid rules (`clamp`, `min`, `max`, container queries): the existing 720 px settings
   column, and for Providers the wider fluid column (about 640–1040 px) its list and details need; no new fixed
   widths for content containers.

### REQ-142: Protection per provider

1. Each provider's details SHALL show the protection that provider's runs get on this computer, from the core, with
   Check where the core can verify it (D10). The Codex check keeps REQ-053.8 and REQ-057.5 (opening Settings starts
   nothing).
2. On macOS, Claude Code command turns SHALL keep requiring Claude Code's sandbox and SHALL be refused when it is
   unavailable; the details SHALL state this. Where no sandbox exists (Windows), the details SHALL say so; nothing
   SHALL claim protection the core did not establish.

### REQ-143: Room for more providers

1. The Providers page, the Models groups and the model menu SHALL render the providers the core reports, in the
   core's order; no interface code SHALL assume exactly two providers.
2. Provider identity in stored settings, model references and status SHALL be the provider's id string, so a later
   provider kind (an ACP entry) needs no change to these formats' shape.
3. No mechanism that loads third-party code into Peer Spec's process SHALL be added; later providers are separate
   programs (D11).

## Scenarios

| ID | Scenario |
|---|---|
| SCN-399 | Settings › Providers shows Codex "Ready · ChatGPT plan" and Claude Code "Off"; turning Claude Code on discovers it and its models appear on Models without restart. |
| SCN-400 | Claude Code installed but not signed in: its row says "Not signed in", details show `claude auth login` with Copy; after signing in elsewhere, focusing the window shows "Ready · Claude subscription". |
| SCN-401 | Claude Code signed in with an API key: the row shows "API key". |
| SCN-402 | Codex signed out: "Sign in" opens Codex's own browser login; afterwards the row shows the plan. Sign out returns it to "Not signed in". |
| SCN-403 | Models: collapsing Claude Code and hiding all Codex models except one keeps one model shown; hiding the last is refused with a tooltip. |
| SCN-404 | Composer: switching from a five-level model to a three-level and a one-level model leaves the menu's size and position unchanged; the one-level model shows its level selected. |
| SCN-405 | A discussion saved with "Very high" on a model that no longer offers it opens with that model's default and the chip shows it. |
| SCN-406 | With models from both providers shown, the menu has "Codex" and "Claude Code" headings; hiding all Claude Code models removes the headings. |
| SCN-407 | At 900 px Providers stacks details under the list; at 1400 px they sit side by side; the composer menu fits a 420 px discussion window. |
| SCN-408 | Claude Code model discovery fails: the curated list is used and labelled, and the reason is in the provider's details. |
| SCN-410 | On macOS, Claude Code's Protection reads "Commands run in Claude Code's sandbox"; with the sandbox unavailable a command turn is refused with that reason. On Windows it reads "No command sandbox on Windows". |
| SCN-409 | No run passes credentials or `--bare`; the run's effective input shows the unmodified program and the user's own environment (REQ-135.1, REQ-138.1). |
