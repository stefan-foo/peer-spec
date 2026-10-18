# SPEC-021 design notes

Status: **Implemented (2026-10-19).** Where the implementation differs, [requirements.md § Implementation notes](requirements.md#implementation-notes-2026-10-19) wins. [Requirements](requirements.md) decide behaviour; this file records where the work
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
| Host and bindings | `crates/peer-spec-desktop/src/commands/agent_settings.rs`, `desktop/src/ipc/agentSettings.ts`, `desktop/src/generated/bindings.ts` | `check_provider`, `refresh_sign_in`, `sign_in_provider`, `sign_out_provider` (cancel through `cancel_operation`), `provider_program`/`save_provider_program`, `session_switches`/`save_session_switch`, `set_provider_models_shown`, `default_models`, `containment_status(provider)`; status carries sign-in, protection and model source. |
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

Moved on 2026-10-18 to [SPEC-023 design](../SPEC-023-agent-provider-plugins/design.md) (agent providers through ACP) and
[SPEC-022](../SPEC-022-extensions/requirements.md) (the plugin system). This specification only keeps the status shape,
id-keyed settings and interfaces that list what the core reports (REQ-143), so those stay additive.

## Constraints that stay

Rust owns state and authority; rendering Settings never starts an agent or a login; sentence case; disabled control
plus tooltip instead of hint text; optional explanations behind an info popover; compact density matching the
current Settings; arrow cursor on buttons.
