# Settings proposal for the desktop app

Design proposal (2026-10-06).

**Review 2026-10-06 (main session, on the user's delegation "make sure the design is good, then implement if time allows"):**
- Approved for implementation without contract changes: the 7-page structure, the save rules, and slices S1, S2–S4 (after T3.2 lands), S5–S7 (after T3.2), S11. G2 uses the **fallback** (Swift behaviour: integration and diagnostics switches disabled with the reason until a default model is saved) until the user decides Q2.
- Waiting for the user: Q1–Q5, and every contract change (G1 `containment_status`, G2 `set_default_model`/`save_agent_integrations`, G3 `SettingsChanged`, G5 credential catalog). S8 and S9 wait for those answers.
- Panel size: 720 × 560 is accepted provisionally, but the window minimum is 720 × 480 (`app_windows.rs`), so the panel must shrink to the window (minus 48) and scroll its page content; it never clips. Revert to 480 if the user prefers (Q1). Sources: the Swift Settings
(`macOS/PeerSpecApp/Features/Agent/*Settings*View.swift`, `App/AppearancePreference.swift`), `docs/features/settings-and-storage.md`
and `agent-and-proposals.md`, `desktop/design/swift-reference/{app-shell,agent}.md`, `desktop/DESIGN.md`, SPEC-008 (D19-D22, D39, D40,
REQ-053.3/.8/.10, REQ-057.4, REQ-058.5; T1.23, T1.24, T2.11, T3.2-T3.4) and the core (`preferences.rs`, `agent.rs`, `agent/persistence.rs`,
`agent/choice.rs`, `agent/scheduling/commands.rs`, `peer-spec-ffi/src/{agent,preferences,prompts,refinement,storage}.rs`).

**User decisions 2026-10-06 (implemented, see T2.11):** G1 `containment_status` (on demand, a **Check protection** button, no process when Settings opens), G2 in its model-free form (`agent_switches` / `save_agent_switches`; `set_default_model` and retiring `inline-chat-defaults.json` stay open) and G3 `SettingsChanged { area }` are approved. G5 is declined: no credential-catalog editor; the catalog stays as shipped plus `containment.json` `denied_reads`, and Peer Spec no longer filters the environment at all. The Agent safety page may be redesigned for simplicity within the design system.

## 1. Inventory of Swift settings

Save: **I** = immediate, **S** = Save button, **A** = explicit action. Files live in the data directory. "Host" = a `peer-spec-desktop` command.

| # | Swift setting | Swift location (control) | Save | Storage owner (core API / file) | Tauri status |
|---|---|---|---|---|---|
| 1 | Appearance System/Light/Dark | Appearance (preview cards) | I | `presentation_preferences` / `save_presentation_preferences`, `presentation.json` | Done (T2.11) |
| 2 | Discussion tab layout (arrows / wrap) | Inline chat (segmented) | I | same call, `presentation.json` `inline_discussion_tab_layout` | Host ready; no UI; no discussion rail uses it yet |
| 3 | External editor application | Reader "Open" menu, not in Settings | I | same call, `external_application_path` | Field exists; host opens with the system default only; no UI |
| 4 | Default model + reasoning (new discussions) | Inline chat (2 menus, Save bar) | S | `configure_agent` (`settings.toml`, validated by discovery) **and** `save_inline_chat_defaults` (`inline-chat-defaults.json`) | No host command (T3.2) |
| 5 | Refresh models | Inline chat, Diagram repair, Refiner (button) | A | `discover_agent` (cancellable operation) | No host command (T3.2) |
| 6 | Codex executable path | No control; shown nowhere, kept inside `AgentConfiguration.executable_path` | - | `configure_agent`, resolved by `agent/executable.rs` (T1.25) | Not shown |
| 7 | MCP servers / Plugins / Skills switches | Capabilities (switch rows) | I | `agent_configuration` + `configure_agent` read-modify-write, `settings.toml`; refused until a default model is saved | No host command |
| 8 | Debug diagnostics | Diagnostics (switch) | I | same, `settings.toml` `debug_diagnostics` | No host command |
| 9 | Comment prompts Ask / Request edit / Steer, restore defaults, preview | Prompts, then a sheet (Save/Cancel) | S | `agent_prompt_settings`, `save_agent_prompt_templates`, `preview_agent_prompt`, `prompts.json` | No host command |
| 10 | Prompt refiner: instructions with `$` skills, model, reasoning | Prompt refiner, then a sheet | S | `prompt_refinement_settings`, `save_prompt_refinement_settings`, `discover_refinement_skills`, `rank_skills`, `prompt-refinement.json` | No host command |
| 11 | Diagram repair model + reasoning | Diagram repair (2 menus, Save bar) | S | `diagram_repair_defaults` / `save_diagram_repair_defaults`, `diagram-repair-defaults.json` | No host command |
| 12 | Auto-approve agent changes (default) | Agent edits (switch) | I | `agent_edit_preferences` / `save_agent_edit_preferences`, `agent-edits.json` | No host command |
| 13 | Agent mode of the open specification (Parallel/Sequential/Single worker) | Agent edits, first row, only with a specification | I | `editing_activity`, `select_editing_mode(id, mode, revision)`, table `editing_specs` | T3.4 |
| 14 | App defaults: conflict handling, worker context, idle minutes, worker model, worker reasoning | Agent edits form (Save bar); worker rows only when the open specification is Single worker | S | `editing_options` / `save_editing_options`, table `editing_defaults` (`default_mode` is stored but has no control) | No host command |
| 15 | Storage usage, Clear temporary files, Cancel | Storage | A | `storage_usage`, `clear_temporary_storage` | Done (T2.11) |
| 16 | Per-specification overrides (Use app default) | Activity popover, not Settings | S | `save_specification_editing_options` | T3.4 |
| 17 | Per-discussion mode/model/reasoning/approval | Composer, not Settings | I | `ConversationPreferences`, `composer_state` | T3.2 |
| 18 | Project trust | Project menu (desktop only, D39) | I | `set_project_trust` | Done (T2.8) |
| 19 | About, versions, network disclosure | Desktop only (REQ-058.5) | - | `app_info` | Done (T2.11) |
| 20 | Enforcement matrix and weakest label | None (REQ-053.8 requires it in Settings) | - | None yet (T1.24) | Missing |

Not Settings in Swift and not proposed: project and specification sort, rail pin/expand (`presentation.json`, owned by sidebar and rail), reader zoom, project roots (project menu).

## 2. Problems with the Swift structure

1. **Nine one-purpose pages.** Prompts, Prompt refiner and Diagnostics hold one button or switch each; Inline chat mixes a presentation setting (tab layout) with provider defaults. The nav is a flat list of unrelated areas.
2. **Three save models, sometimes on one page.** Switches save at once; Inline chat, Diagram repair and Agent edits share one bottom Save bar; Prompts and the refiner open sheets with their own Cancel/Save. On Agent edits the mode menu and approval switch save at once while the form below needs Save, and the bar covers only the form. "Settings saved" disappears when any value changes; Save is disabled without saying why.
3. **Nested sheets** (620 and 580 wide) over a fixed 720x480 window: a second level of Save, and no room beside the editor.
4. **The model is chosen in five places** with five phrasings: Inline chat ("Default model"), Prompt refiner ("Model"), Diagram repair ("Model", "Choose a model"), worker model ("Worker model", "Use app default") and per discussion. "Refresh models" is repeated three times. Inline chat Save writes two files (`settings.toml` and `inline-chat-defaults.json`) non-atomically; only the first is read by turns (`agent/choice.rs`).
5. **Hidden coupling.** Capability and Diagnostics switches fail with "Save a default model... in Inline chat" until a model is saved, because `settings.toml` cannot exist without one. The switches are also disabled while discovery runs.
6. **Worker defaults are hidden.** The Single worker rows show only when the *open* specification is in Single worker mode; with no specification open the app defaults for the worker cannot be reached.
7. **A global window with per-specification content.** The first Agent edits row depends on the selected specification ("Select a specification to choose its agent mode"), while the rest of that specification's settings sit in Activity.
8. **Vocabulary drifts.** Inline chat / discussions; Capabilities / integrations (D19); Agent edits / Agent mode / editing mode; Reasoning / Default reasoning / Worker reasoning; Prompts / Comment prompts.
9. **No provider status.** Codex availability and its diagnostic appear only as a bottom notice; there is no executable path, no containment state, no policy version. Persistent captions (Inline chat, Capabilities, Prompts) conflict with REQ-057.4.
10. **Diagnostics are separated from their cleanup.** Debug logs are written by one switch and removed by Clear temporary files two pages away.

## 3. Proposed information architecture

Panel: in-window modal, left nav 175, content padding 24, section title `title3` semibold. Size: **720 x 560** (was 480), never taller than the window minus 48. The extra 80 px
is for inline editors and the matrix instead of nested sheets; the width is unchanged, so label + 250 pop-up + 20 info column still fits. Opening Settings starts no agent, scan or network call (REQ-057.5).

Nav (flat list, thin separators between groups): **General** | **Agent**, **Agent edits**, **Agent safety**, **Prompts** | **Storage and diagnostics**, **About**.

**Save rules, one set for every page.**
- *Choice controls* (switch, pop-up, segmented) save on change. Each row shows a small status at its right edge: spinner while writing, then "Saved" for 2 s (`aria-live="polite"`). On failure the control reverts to the stored value and an inline notice sits under the row with Retry. A row is disabled only while its own write is in flight; writes to one file are serialized. Model and effort are one choice: changing the model resets effort to the model's default (as Swift does), so a pair is always valid and needs no Save.
- *Text drafts* (comment prompts, refiner instructions) use a pane footer: unsaved-changes dot, **Revert**, **Save** (prominent). Pages stay mounted, so drafts survive page switches (Swift kept worker drafts too). The nav row shows a dot while dirty; Esc or Close with a dirty draft asks Save / Discard / Cancel.
- *Actions* (Refresh models, Clear temporary files, Preview) are buttons with their own progress; cancellable ones keep Cancel.
- One failure notice area per page (selectable text, core error code shown by the shared presenter), never a bottom banner that outlives the page.

### General
- **Appearance**: System / Light / Dark preview cards (existing). I.
- **Discussion tabs**: "When tabs overflow" segmented Arrows / Wrap, info popover (Swift text). I. Moved from Inline chat.
- **Open files with**: "System default" or an application path, Choose... / Use default, info popover. I. Optional slice (see 6): the host must first honour `external_application_path`.

### Agent
- **Provider status** (top row): "Codex" + state (Ready / Checking... / Unavailable), resolved executable path in monospace (truncated, tooltip), **Refresh models** (one button for the whole app, shows "Updated 14:02"). Unavailable: warning notice with the core's diagnostic text; every model picker below stays enabled for *viewing* but shows saved values as "{id} (saved, unavailable)" with a warning icon, never silently replaced (Swift rule kept). Info popover lists the executable search order (REQ-053.5). A "Choose..." button for the path is optional (see G2).
- **Models** (one list, label left, model pop-up 250 wide, reasoning pop-up, info column). Same `ModelRef` selector as the composers (provider-qualified names, one list across providers, D22/SCN-235):
  - *Discussions* - default for new discussions (Swift "Default model" + "Default reasoning").
  - *Prompt refiner* - model and reasoning only; the instructions are on Prompts.
  - *Diagram repair*.
  - Read-only line: "Single worker: {model} - change in Agent edits".
  - Unset (refiner, diagram repair): pop-up shows "Choose a model", reasoning disabled, plus a small **Copy discussion default** button that writes the same pair (a copy, labelled as one; the core has no inheritance).
  - Info on Discussions: "Each discussion keeps its own model, reasoning and mode. Changes in a discussion never change these defaults."
- Empty: no models known and Codex available: "No models loaded" with Refresh. Windows before T1.23/T1.24: discovery works, so pickers work; a warning row "Agents cannot start turns on this computer yet" is shown from the typed refusal the core returns (G1), not from an OS check in the interface.

### Agent edits
- **This specification** (only with a selected specification; heading names it, e.g. "Settings for 'Auth flow'"): **Agent mode** pop-up Parallel / Sequential / Single worker, info popover (Swift text), caption "Current: {mode}. Existing work will finish before switching." while pending. I. Without a selection: one muted line "Select a specification to choose its agent mode." In an untrusted project a warning row: "Agents are refused here because the project is not trusted" with **Trust project**. The control is the same component as the Activity popover's (T3.4), so both entry points share state and `EditingChanged`.
- **Approval**: *Auto-approve agent changes* switch + info popover (Swift text). I.
- **Conflict handling**: pop-up (Review changed targets / Merge independent changes / Merge and reconcile overlap) + info. I.
- **Single worker defaults** (always visible, labelled "Used when a specification runs in Single worker mode"; fixes problem 6): Worker context (Automatic reuse / Fresh for each job), Fresh context after inactivity (Disabled / 10 minutes / 1 hour / custom; only when reuse is automatic), Worker model (Same as discussions / models / "Unavailable: {id}"), Worker reasoning (shown with a model). I; each write is a read-modify-write of the whole `EditingOptions` (re-read when the page opens).
- Per-specification overrides ("Use app default") stay in the Activity popover with its own Cancel/Save (T3.4).

### Agent safety
- **Integrations**: MCP servers, Plugins, Skills switches (title + info popover with the Swift description; no persistent captions). I. Applies to new agent contexts; the info popover says running contexts keep theirs. A read-only row "Web search" - "Follows your Codex configuration" (D19). Enabled integrations that run outside the sandbox carry a "not sandboxed" tag (D19, REQ-053.3). While there is no saved default model the three switches are disabled with the reason "Choose a default model on the Agent page first" (G2).
- **Containment**: a chip with the *weakest label* of the current policy (REQ-053.8), policy version ("Policy 1"), when the probe last ran, and **Details**, which expands the enforcement matrix (rows: tool class and property; columns: label, residual-risk link). Counts of existing contexts still on an older policy with the newer-protection notice (D20). Loading/failed/unavailable states: "Checks have not run yet" (no probe cached), or the typed refusal naming the failed property (REQ-053.4).
- **Project trust** (optional): list of projects with state and Trust / Stop trusting, as in the project menu (`set_project_trust`); the project menu stays the primary place. Stopping trust does not stop running work (existing note).
- Network disclosure stays on About; one row here links to it.

### Prompts
- **Comment prompts**: Action segmented Ask / Request edit / Steer, monospace editor (170 high), **Restore all defaults**, **Preview sample** (core-rendered, 110 high). Info popover: variables `{{comment}}` (exactly once), `{{repository_path}}`, `{{specification_path}}`, rejection rules, what stays application-owned, and the config file path (moved from a persistent caption). Loads without Codex (works offline, as in Swift); load failure shows Retry. S (footer).
- **Prompt refiner**: instructions in the shared skill-aware editor (`$` completion) with `{{comment}}` rules in an info popover. The model is edited on Agent, with a link. S (footer; Save blocked, with the reason, until a refiner model is set, as in Swift).

### Storage and diagnostics
- **Local storage**: data directory, total, category grid, Refresh, Cancel, **Clear temporary files...** with the existing confirmation (existing pane, unchanged).
- **Diagnostics**: *Debug diagnostics* switch + info ("Save startup logs and prompt copies for new runs. Off by default. Clear temporary files removes existing logs."). I. Same G2 dependency as the integration switches.

### About
Unchanged: versions, interface, web engine, Network activity disclosure (REQ-058.5). No update controls (D40).

## 4. Deviations from Swift

| Deviation | Reason |
|---|---|
| 9 sections become 7 pages (Inline chat, Capabilities, Prompts, Refiner, Diagram repair, Diagnostics, Agent edits regrouped) | Problems 1, 4, 8, 10; every control is kept, none dropped (checked against rows 1-20) |
| Nested sheets become inline panes | Problem 3; a modal on a modal is worse in a 720 px panel |
| Model/effort pairs and the worker defaults save immediately | Pair stays valid by resetting effort on a model change; removes the Save bar, the vanishing "saved" label and mixed semantics (Swift `agent.md` suggestion 3) |
| Prompts and refiner instructions keep an explicit Save (drafts) | Multi-line text must not save per keystroke; drafts survive page switches |
| Tab layout moves to General | It is presentation, not provider config |
| Single worker defaults always visible | Problem 6; Swift made them depend on the open specification |
| Agent mode stays in Settings (also reachable from Activity) with the specification named | Keeps SPEC-008 design.md and parity; fixes the unnamed context (problem 7); shared component |
| Provider status, executable path, one Refresh models | Problem 9; REQ-053.5 resolves the executable, users on Windows need to see it |
| Enforcement matrix, weakest label, policy version, "not sandboxed" tags | REQ-053.8, D19, D20; new, required by SPEC-008 |
| Optional trust overview, "Open files with", "Copy discussion default" | Discoverability; each is small and removable without affecting the rest |
| Panel 720 x 560 | Inline editors and matrix (DESIGN.md deviation 9 says 720 x 480; update it if approved) |
| Persistent captions replaced by info popovers | REQ-057.4; actionable errors and required decisions stay visible |
| Sentence case labels ("Agent edits", "Agent safety", "Storage and diagnostics") | REQ-057.4 |
| Gear/Ctrl+, entry points unchanged | DESIGN.md deviation 9 |

Dropped: nothing. Not carried because the Swift UI had no such control: `EditingOptions.default_mode` (see Q4).

## 5. Core and host gaps (contract changes need approval)

Host (thin forwards, additive, no core change; each needs the specta derive on its types, `names.rs`, `build.rs`/capabilities and regenerated `bindings.ts`):
`agent_configuration`, `discover_agent` (operation id, cancellable), `configure_agent`, `inline_chat_defaults` + save, `diagram_repair_defaults` + save, `agent_edit_preferences` + save, `editing_options` + save, `agent_prompt_settings`, `save_agent_prompt_templates`, `preview_agent_prompt`, `prompt_refinement_settings` + save, `discover_refinement_skills`, `rank_skills`, and (T3.4) `editing_activity`, `select_editing_mode`, `save_specification_editing_options`. The core types (`AgentConfiguration`, `AgentSetup`, `AgentModel`, `ModelRef`, `EditingOptions`, ...) have no specta derive yet; T3.2 owns the `ModelRef`/`AgentModel` bindings, so this proposal must reuse its types and commands, not redefine them.

| ID | Gap | Proposal | Needs approval |
|---|---|---|---|
| G1 | No app-level containment status: weakest label, matrix, policy version, probe state, "agents unavailable" reason. T1.24 stores a matrix per run only | New read-only core call `containment_status()` returning `{policy_version, weakest_label, rows, unavailable: Option<typed reason>}`; the interface only renders it | Yes (new contract, T1.24) |
| G2 | Integration switches and diagnostics live in `AgentConfiguration`, which requires a model; toggles are refused until one is saved. Default model is also written to two files, only one read by turns | Preferred: one core call `set_default_model(ModelRef, effort)` that writes `settings.toml` (and retires `inline-chat-defaults.json`) and a `save_agent_integrations` that needs no model. Fallback with no contract change: keep Swift's behavior and disable the switches with the reason shown above | Yes (persistence, `settings.toml`, a migration for the JSON file) |
| G3 | No change notice for settings; a detached discussion window (T3.1) or open composer cannot tell a default changed | Additive `ChangeKind::SettingsChanged { area }` published by the save calls | Yes (change feed contract) |
| G4 | `EditingOptions.default_mode` has no control in Swift or here | Decide (Q4) | Maybe |
| G5 | The user-extendable credential catalog (D21) has no storage owner or format yet | Decide in T1.23; Settings would show it in Agent safety as an editor | Yes (T1.23) |
| G6 | `external_application_path` is not honoured by the host's open command | Host change in `commands/references.rs`; no core change | No |
| G7 | Executable path can be set only through `configure_agent` (needs a model) | Covered by G2; until then the path is read-only | Via G2 |
| G8 | App-level `EditingOptions` writes replace the whole struct, so two writers could overwrite each other | Settings is only in the main window, so re-reading on page open is enough; a field-level save call is the clean fix if multi-window settings are ever added | No |

## 6. Implementation slices (each sized for one agent)

| # | Slice | Depends on |
|---|---|---|
| S1 | Shell and save framework: 7-page nav and sections, 720 x 560, Switch component (none exists), row status (spinner, Saved, revert and notice), draft footer with dirty guard, **General** page (Appearance, Discussion tabs), Storage and diagnostics page without the switch, About; tests for the save rules | none (uses existing `save_presentation_preferences`) |
| S2 | Host: prompts, refinement, agent-edit approval, editing options commands, bindings, capabilities, permission test | specta derives; independent of T3.2 except `ModelRef` in `EditingOptions`/refinement |
| S3 | **Prompts** page: comment prompts, preview, restore, Retry; refiner instructions | S1, S2; the `$` skill editor from T3.2 for the refiner |
| S4 | **Agent edits** page: approval, conflict handling, Single worker defaults; the "This specification" section once T3.4 lands | S1, S2; T3.4 for the specification section and Activity-shared component |
| S5 | Host: `agent_configuration`, `discover_agent`, `configure_agent`, defaults commands (inline, diagram repair) | T3.2 (same types and the model selector); T1.25 done |
| S6 | **Agent** page: status, executable, Models list, Refresh, Copy discussion default | S1, S5, T3.2 selector |
| S7 | **Agent safety** page: integration switches, Web search row, "not sandboxed", diagnostics switch on Storage | S5, G2 decision |
| S8 | Containment section: weakest label chip, matrix, policy version, Windows "cannot start turns" row | T1.23, T1.24, G1 |
| S9 | Core: `SettingsChanged` notice and window refresh (G3) | S5; approval |
| S10 | Optional: trust overview, Open files with (G6) | S1; T2.8 done |
| S11 | Docs: `docs/features/settings-and-storage.md` desktop notes, `desktop/DESIGN.md` deviation 9 (new size, pages), T2.11 evidence in `.specs/SPEC-008-tauri-desktop/tasks.md` | each slice updates its own part |

Blocked on T1.23/T1.24: S8 and the Windows unavailable row only. Blocked on T3.2: S3 (refiner editor), S5, S6. Blocked on T3.4: the "This specification" part of S4. S1, S2 and the comment-prompts part of S3 can start now.

## 7. Open questions

1. **Panel size**: approve 720 x 560 (recommended) or keep 720 x 480 with scrolling inside the Prompts and Agent safety pages?
2. **Settings persistence (G2)**: may the core get `set_default_model` and a model-free `save_agent_integrations` (retiring `inline-chat-defaults.json`), or keep Swift's behavior and disable the switches until a model is saved?
3. **Containment status (G1)**: may T1.24 add the app-level `containment_status()` read call, so Settings (and the Windows "cannot start turns" row) come from the core, not from OS checks in the interface?
4. **Agent mode and `default_mode`**: keep the per-specification mode in Settings and Activity (recommended), and should the stored `default_mode` for new specifications get a control or stay hidden?
5. **Credential catalog (D21)**: should users extend it in Settings (Agent safety), and who owns its file and format (T1.23)?
