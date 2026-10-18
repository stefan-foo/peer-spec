# SPEC-021 design notes

Status: **Draft (2026-10-18).** [Requirements](requirements.md) decide behaviour; this file records where the work
lives, the facts that bound it and the proposed shapes. Research and sources: [evidence/research.md](evidence/research.md).

## Visual reference

[design/proposal.html](design/proposal.html): Providers (list and details at wide and narrow widths, states), Models
(grouped table), the model menu (before and after, one/three/five levels), and the sign-in states. Static prototype
with tokens copied from `desktop/src/theme/tokens.css`; measure against the running app.

## Where the work lives

| Area | Location | Change |
|---|---|---|
| Settings shell | `desktop/src/features/settings/SettingsView.tsx` (section array), `settingsSearch.ts` | New sections Providers and Models; Agent keeps Edits and Other people; `AgentSafetySettings` is dissolved (its rows, including web search and `ProtectionStatus`, move to Codex's details; `ClaudeCommandsRow` to Claude Code's). |
| Providers page | new `ProvidersPage.tsx` from `ProviderSection.tsx`, `providerState.ts`, `AgentLimitsSettings.tsx`, `IntegrationSwitchRow.tsx`, `ClaudeCommandsRow.tsx` | List and details (D2), sign-in block (D3), limits per provider, info popover (D9). Uses the existing `SelectableList`, `Switch`, `PopUpButton`, info-popover components. |
| Models page | `ModelVisibilitySettings.tsx`, `ModelDefaultRow.tsx`, `settings.css` (`.settings-model-table`) | Provider groups with heading, count, collapse, group toggle; defaults on top (D4). |
| Model menu | `desktop/src/features/composer/ComposerOptions.tsx`, `desktop/src/components/MenuButton.css`, `SegmentedControl.css`, `anchoredOverlay.ts` | Stable frame (D5), provider headings (D6). |
| Core status | `crates/peer-spec-core/src/agent/types.rs` (`ProviderStatus`, `InstallState`), `agent.rs` (`discover_agent_with_cancellation`) | Add `sign_in: SignInState` (D8, REQ-139). |
| Codex sign-in | `agent/providers/codex/` (new `account.rs` beside `limits.rs`) | `account/read` at discovery; login start/cancel and logout through app-server (REQ-135.2). |
| Claude sign-in and models | `agent/providers/claude/executable.rs`, `models.rs`, new cache beside it | Map `authMethod`; discovery from `initialize` (D7, gated by Q3). |
| Settings file | `agent/persistence.rs` | Switches move to `[provider.codex]`; per-provider sections only (REQ-139.2). |
| Host and bindings | `crates/peer-spec-desktop/src/commands/agent_settings.rs`, `desktop/src/ipc/agentSettings.ts`, `desktop/src/generated/bindings.ts` | `check_provider(provider)`, `sign_in_provider`, `sign_out_provider`, `cancel_sign_in`; status carries sign-in. |
| Docs | `docs/features/settings-and-storage.md`, `agent-and-proposals.md` | New structure, sign-in, menu behaviour. |

## Proposed shapes

```rust
/// What the provider's own program reports about sign-in. Peer Spec never holds the credential.
pub enum SignInState {
    SignedIn { method: SignInMethod, account: Option<String> },
    NotSignedIn,
    /// Not read yet, the program did not answer, or it answered with something unrecognised.
    Unknown { reason: String },
}
pub enum SignInMethod { Subscription { plan: Option<String> }, ApiKey, CloudProvider { name: String }, Other { label: String } }
```

- `ProviderStatus` gains `sign_in: SignInState`. `InstallState::NotSignedIn` stays as the readiness verdict; the
  sign-in field says how. Claude's `authMethod` strings and Codex's `account/read` result are mapped in their
  provider modules; an unmapped value becomes `Other { label }` (shown verbatim), not a guess.
- `[provider.codex]` gains `mcp_servers_enabled`, `plugins_enabled`, `skills_enabled`; `[provider]` keeps the
  default model and `debug_diagnostics`. No migration of older files (the app has no users, SPEC-020 D13).
- Model menu frame (D5), CSS-first:
  - The menu sets `width: max-content` within today's clamp (`min(260px, 100vw − 16px)` to
    `min(420px, 100vw − 16px)`), and the reasoning control reserves the widest set: an `aria-hidden`,
    `visibility: hidden; height: 0` sizer row renders the longest level set among the offered models, so the
    intrinsic width does not depend on the selected model. No pixel width is introduced.
  - Segments stay a wrapping flex row with `flex: 1 0 auto` (as `MenuButton.css` already does), so three levels
    stretch to the width five would take and whole labels wrap only when the window or text size leaves no room.
    (`repeat(auto-fit, minmax(max-content, 1fr))` is invalid CSS: auto-fit tracks need a fixed minimum.)
  - The Providers page needs more than the 720 px settings column for list and details side by side; it uses the
    wider fluid column used for Home pages (about 640–1040 px). Models and Agent keep 720 px.
  - The Reasoning header and row render whenever a model is selected; one level renders as a single selected,
    non-interactive segment (it is not a choice — SPEC-015 D12 still renders the whole chip as plain text when both
    model and level are the only choices).
  - `placeOverlay` keeps the `align="end"` anchor; with a stable width the edge no longer moves.
- Claude Code discovery (Q3): start `claude -p --input-format stream-json --output-format stream-json` with the
  normal argv, send the `initialize` control request, read the models and `supportedEffortLevels`, close stdin. The
  probe must show no model request and no usage before this is adopted; cache like `codex/provider_cache.rs`.

## Facts that bound the work

- Anthropic permits an end user signing in to the **unmodified** Claude Code binary with their own subscription; it
  forbids third parties offering Claude login, routing plan credentials on users' behalf, or holding tokens
  ([research §5](evidence/research.md#5-usage-terms)). Today's invocation already fits; this specification keeps it
  that way (REQ-135, REQ-138) and adds visibility, not new access.
- OpenAI tolerates app-server authentication for local and open-source apps, not hosted or commercial ones.
- `claude auth status` costs about 0.5 s and runs per turn today (`turn.rs`); Check again and focus refresh reuse it.
  Caching the per-turn check is not part of this specification.
- `MAX_SHOWN_CHOICES` (64), the visibility invariants and `repair_defaults` stay as they are.
- Changing the settings file, status types and bindings is a contract change: matching tests and the user's approval
  are needed (approval of this specification counts).

## Extensibility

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

- "Add provider" stores `{id, display name, command, args, env}` in `[provider.acp.<id>]`, or takes an entry from the
  public ACP registry (install command shown and confirmed by the user; Peer Spec runs nothing it did not show).
- Models and reasoning levels come from the agent's `configOptions` (`model`, `thought_level`) and appear on the
  Models page and in the model menu like built-in ones (REQ-143).
- Sign-in follows ACP's methods: `agent` (the agent handles it) or `terminal` (the user runs the agent's login).
- Capabilities degrade visibly: no usage limits or steer unless reported, and the protection tier of Q7.

**Example: local models through Ollama.** Peer Spec would not talk to Ollama. A user installs an agent that supports
Ollama (OpenCode lists Ollama among its providers; Goose too), adds it as an ACP provider, and picks its Ollama
models in Peer Spec. Codex can also be configured for local models in its own configuration; whether app-server's
`model/list` then reports them is not verified.

**Why not code plugins.** Loading third-party code (dynamic libraries, scripts) into Peer Spec would make every
plugin part of the trusted core: credentials, files and the containment promises. ACP keeps each added provider a
separate program that Peer Spec talks to over a narrow protocol and can deny (REQ-143.3). A plugin can still be
"installable" in the sense users expect: an ACP registry entry or a command line.

**What this specification does for it now.** Nothing ACP-specific is built. The status shape (D8), id-keyed
settings and model references, and interfaces that list what the core reports (REQ-143) keep the later ACP
specification additive.

## Constraints that stay

Rust owns state and authority; rendering Settings never starts an agent or a login; sentence case; disabled control
plus tooltip instead of hint text; optional explanations behind an info popover; compact density matching the
current Settings; arrow cursor on buttons.
