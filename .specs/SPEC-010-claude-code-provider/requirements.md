# SPEC-010 — Claude Code agent provider

Status: **In progress (2026-10-16 review): increments 1 and 2 are implemented and merged to main; the rest is not authorized.** Delivered: Claude Code as an optional provider beside Codex in the Tauri app (E13, E14: install, version and sign-in detection, curated models, Ask and Request edit turns with streaming, resume and Stop, optional Codex and Claude Code, Settings → Agent providers), then, under other specifications, edit tools in the agent workspace and the Allow Claude Code to run commands setting (SPEC-016), Steer now through message lifecycle events (SPEC-016) and usage from its own runs (SPEC-012). Not delivered: question forms, `$` skills, prompt refinement, compaction, reconciliation, seeding a new Claude context from a Codex discussion (REQ-065.3), caching the compatibility check by binary identity, a live deny-read probe, macOS and Linux validation, and Anthropic's Commercial Terms acceptance in writing (REQ-064.3, a business action before release). What is delivered is described in [design](design.md), [tasks](tasks.md) and [agent and proposals](../../docs/features/agent-and-proposals.md#claude-code-provider). The native macOS app and the FFI crate are no longer maintained and get no Claude Code support. Depends on [SPEC-007](../SPEC-007-core-foundations/requirements.md) and [SPEC-008](../SPEC-008-tauri-desktop/requirements.md) (provider seam REQ-062, containment policy and enforcement matrix REQ-053, process ownership).

This specification was renumbered from SPEC-006 on 2026-10-05; requirement and scenario IDs are unchanged, and "SPEC-008" is the Tauri specification (formerly SPEC-004). REQ-065.6, REQ-067.8–11 and REQ-068.4 cover the editing-coordination workflows of [SPEC-002-agent-editing-coordination](../SPEC-002-agent-editing-coordination/requirements.md) and the usage reporting of [SPEC-012](../SPEC-012-session-context-provider-usage/requirements.md).

## Outcome and scope

Teams can use Anthropic's Claude Code as an agent provider in Peer Spec alongside Codex, in the Tauri app, with the same discussion, Ask, Agent, proposal and review workflows. Users enable providers in Settings, choose which models are visible, and pick models from one provider-agnostic selector. Peer Spec launches the user's own Claude Code installation, unmodified, and never handles Claude credentials.

## Decisions recorded with the user — 2026-10-04

| ID | Decision |
|---|---|
| E1 | Sign-in uses the user's own Claude Code installation and Anthropic's own sign-in (subscription or API key). Peer Spec only launches the unmodified binary. It never offers a Claude login, collects, stores or relays credentials, or removes, disables or restricts an authentication method. Anthropic documents that products running Claude Code require acceptance of its Commercial Terms (see [design §9](design.md#9-provider-facts-and-constraints)). |
| E2 | The Rust core drives Claude Code's headless CLI with newline-delimited JSON input and output. No Node or Python runtime is added. The binary is neither bundled nor modified. |
| E3 | The SPEC-008 containment policy applies. Enforcement follows the per-provider matrix of SPEC-008 REQ-053.8. For Claude Code, commands are OS-enforced by its sandbox on macOS and Linux; on Windows Bash is unavailable while Allow Claude Code to run commands is off, and with it on (the default, SPEC-016) it runs unconfined and is labelled Not sandboxed. File tools are provider-enforced on every OS; web tools and integrations are removed unless enabled. Claude Code runs are therefore labeled provider-enforced at best. |
| E4 | Workflow parity with Codex in the first delivery: Ask, Agent proposals, streaming, steering, clarifying questions, `$` skills, model and effort choice, continuing context and prompt refinement. Mechanisms may differ: steering follows E7, clarifying questions use end-and-resume (E8), and models come from a curated list (E9). |
| E5 | Settings enables providers and selects which of their models appear. One model selector lists visible models without showing providers; each model carries its provider internally. |
| E6 | Runs started by Peer Spec disable Claude Code telemetry and error reporting. The documented side effects (no feature-flag evaluation, so an explicit permission mode is always passed; the Monitor tool is unavailable) are accepted. |
| E7 | Steering: Steer now hands a message to the running turn when the installed version reports message lifecycle events (`msg_lifecycle_v1`); otherwise the message waits for the next turn with the reason shown (SPEC-016; this replaces the original interrupt-then-queue). |
| E8 | Clarifying questions: end-and-resume is the guaranteed path. The turn ends with its questions in a structured result, and the answers start the next turn in the same session. Same-turn questions through Claude Code's control protocol are an opt-in proof behind feature detection. |
| E9 | Models: Peer Spec ships a curated model allowlist per tested Claude Code version. Codex keeps provider discovery. |
| E10 | *Added 2026-10-06.* The first multi-provider delivery supports Codex and Claude Code only. Other providers (for example Grok, or agents that use the Agent Client Protocol) come later. TasteCode's provider model is a design reference: its ideas may be used, and its adapters may be consulted when debugging (see [design §9](design.md#9-provider-facts-and-constraints)). |
| E11 | *Added 2026-10-10.* The stored provider identifier is `claude` and the display name "Claude Code"; message authors are `claude:<model>`. The interface wire form of the provider is `ClaudeCode`. |
| E12 | *Added 2026-10-10.* `settings.toml` gains an optional `[provider.claude]` section (`enabled`, optional `executable_path`). The `[provider]` fields keep their meaning (its `executable_path` stays Codex's), and files without the section load unchanged. Codex stays enabled by default; Claude Code is off until the user turns it on. A Codex on/off switch is not part of increment 1. |
| E13 | *Added 2026-10-10; implemented.* Increment 1 (authorized 2026-10-10 as isolated parallel work, SPEC-009 D15) was: Ask and Request edit turns that return the existing structured output with read-only tools (Read, Grep, Glob) and no write tool, streaming, resumption by session identity, Stop through the interrupt control request, the curated model allowlist with per-model effort, and install, version and sign-in detection (`claude --version`; `claude auth status`, reading only `loggedIn` and `authMethod`, never storing or logging the account). Telemetry and error reporting are off; `--bare` and `--dangerously-skip-permissions` are never passed and authentication variables are never touched. Deferred: steering (refused visibly), question forms (the model asks in prose), `$` skills, prompt refinement, compaction, reconciliation, usage reporting and write tools. See [design](design.md) and [tasks](tasks.md). |
| E14 | *Added 2026-10-11.* Increment 2: every provider is optional, Codex included. `settings.toml` gains `[provider.codex]` (`enabled`, optional `executable_path`); a file without it reads Codex as on with the `[provider]` `executable_path` as its saved path, so nothing changes for current users. A turned-off provider starts no process, discovery, proof or turn, lists no models, and admission refuses it with the typed `Unavailable` error; with no provider on, reading and discussions work and the composer says to turn one on. Discovery reports every provider's installation (`AgentSetup.providers`: state, executable, version), so the launch discovery loads the status in the background and Settings shows "Checking…" until it settles. Settings presents each provider the same way (switch, state with version, program with Find automatically, Choose… and Reset to automatic, models, sign-in guidance); credentials are never collected. This supersedes E12's "a Codex on/off switch is not part of increment 1". |

### Delivery status of the requirements, 2026-10-16

| Requirement | State |
|---|---|
| REQ-063 optional provider, detection | Delivered (E13, E14). |
| REQ-064 terms and credentials | Delivered in code (no sign-in, no `--bare`, auth untouched). 064.3 (Commercial Terms acceptance in writing, legal review) is an open business action. |
| REQ-065 models | 065.1, 065.2, 065.4, 065.5 delivered. 065.3 (seeding a new context across providers) and 065.6 (Single worker across providers) not delivered; a Codex-bound discussion needs Start new agent context before a Claude model. |
| REQ-066 containment | Delivered per invocation (`--restricted`, `dontAsk`, deny rules, strict MCP, `system/init` verification). The matrix is provider-enforced and not probed; no live deny-read probe. Windows commands: see E3 amendment. |
| REQ-067 workflows | 067.1 changed by SPEC-016: turns edit the agent workspace and the core derives the proposal. 067.2 and 067.7 delivered. 067.3: Steer now through `msg_lifecycle_v1` events (SPEC-016), not interrupt-then-queue. 067.4 to 067.6 (question forms, `$` skills, refinement), 067.9 (Compact) and 067.10 (reconciliation) not delivered. 067.8 and 067.11 not assessed here. |
| REQ-068 privacy | Delivered; 068.4 through SPEC-012 (usage and limits events of the user's own runs). |
| REQ-069 compatibility | Version minimum and `system/init` checks run at every turn; caching by binary identity (069.1) not delivered. 069.3 recorded in `models.rs` (`TESTED_VERSION` 2.1.296). |
| REQ-070 tests | `fake-claude` and end-to-end tests delivered; parity-ledger entries not made. |

## Terms

| Term | Meaning |
|---|---|
| Claude Code | Anthropic's CLI agent installed by the user. |
| Provider context | A provider-specific continuing session for one discussion (Codex thread, Claude Code session). |
| Visible model | A model enabled in Settings for the selector. |
| Invocation contract | The versioned set of flags, settings, tool list, permission rules, sandbox settings, working directory and environment Peer Spec uses for each Claude Code run, and the `system/init` values it expects back. |
| Resolved binary | The executable file reached after following the launcher symlink or link of the installed `claude` command. |
| Editing queue | The durable per-specification queue of editing jobs from SPEC-002-agent-editing-coordination. Not the same as Claude Code's own queue of streamed input (E7). |
| Worker context | The specification-owned provider context that Single worker mode reuses across jobs. |

## Requirements

### REQ-063: Offer Claude Code as an optional provider

1. Settings SHALL let users enable or disable Codex and Claude Code independently. A disabled provider SHALL start no process, discovery or proof.
2. THE app SHALL detect the user's installed `claude` executable per OS without a shell, and record the identity of the resolved binary (path, size, modification time, content hash) and its version. It SHALL determine sign-in state with `claude auth status`, reading only the reported state and method. It SHALL show an explicit unavailable state with guidance when Claude Code is missing, below the minimum supported version, incompatible or not signed in.
3. Peer Spec SHALL not bundle, download, install, update or modify Claude Code.

### REQ-064: Respect provider terms and credentials

1. THE app SHALL not show a Claude sign-in screen, request a Claude password, token or API key, or read, copy, store or transmit Claude credentials.
2. WHEN Claude Code is not signed in, THE app SHALL tell the user to sign in through Claude Code itself and SHALL not start a turn.
3. Public release of the Claude Code provider SHALL require Peer Spec's acceptance of Anthropic's Commercial Terms for this use, confirmed in writing, and the legal review of SPEC-008 REQ-059.6.
4. Product text and branding SHALL describe Claude Code as a supported third-party provider. It MAY state in plain text that Peer Spec runs Claude Code, and SHALL not use Anthropic names or logos in product or feature names.
5. Peer Spec SHALL pass Claude Code's authentication through unchanged. It SHALL never pass `--bare`, remove, override or set authentication or configuration-location environment variables (for example `ANTHROPIC_API_KEY`, `CLAUDE_CODE_OAUTH_TOKEN`, `CLAUDE_CONFIG_DIR`), or force a login method. A version whose headless mode becomes bare by default SHALL be detected by the compatibility check and refused until Peer Spec supports a non-bare invocation for it.

### REQ-065: Select models without choosing providers

1. For each enabled provider, Settings SHALL list its available models and let users choose which are visible. Codex models SHALL come from provider discovery. Claude Code models SHALL come from the curated allowlist for the installed version, with reasoning-effort support per model (E9).
2. The composer SHALL show one selector containing all visible models. Each selection SHALL carry its provider and SHALL be frozen in the turn's admission with reasoning effort where the model supports it.
3. WHEN a discussion's next turn uses a model from a different provider than its current provider context, THE app SHALL start a new provider context seeded with the discussion's posted messages and SHALL show that the provider context changed. It SHALL not claim to continue the previous provider's memory.
4. A visible model that becomes unavailable SHALL remain listed as unavailable with its reason until the user changes the selection.
5. A Claude Code run SHALL confirm that the model reported at session start matches the admitted model. WHEN the model is not available to the user's plan or does not match, the turn SHALL be refused with the reason; Peer Spec SHALL not switch to another model or pass a fallback model.
6. A specification's Single worker model MAY be any visible model of an enabled provider. A worker configuration change that changes the provider SHALL rotate the worker context, as any configuration change does, and the next worker job SHALL start a new provider context seeded only with the worker receipts that Peer Spec keeps. A queued job SHALL keep the provider and model frozen at its admission or, for Single worker, at its dispatch (SPEC-007 REQ-054.2).

### REQ-066: Apply the containment policy to Claude Code

1. Each Claude Code run SHALL be configured per invocation so that the SPEC-008 policy holds: denied credential locations unreadable, writes only to the run's scratch, no network for agent commands, and MCP servers, plugins, hooks, web search and web fetch off unless explicitly enabled.
2. The Claude Code enforcement matrix SHALL be:
   - **Shell commands:** OS-enforced by Claude Code's sandbox on macOS and Linux. On Windows they run unsandboxed and deny rules cover only recognised commands, so Bash SHALL be available only while Allow Claude Code to run commands is on (the default), labelled Not sandboxed.
   - **File tools:** provider-enforced on every OS through Claude Code permission rules.
   - **Web tools:** removed from the tool list unless enabled.
   - **Integrations:** disabled and verified at session start.
   The shared probe SHALL verify each property per tool class before turns (SPEC-008 REQ-053.1), and each run SHALL show its matrix and weakest label.
3. User, project and managed Claude Code settings, hooks, MCP configuration, plugins and settings `env` blocks SHALL not widen the policy or redirect provider traffic for a Peer Spec run. Peer Spec SHALL check the session-start (`system/init`) report of MCP servers, plugins, hooks, tools, model and permission mode. It SHALL refuse the turn when anything outside the invocation contract is present, including settings imposed by an organisation's managed configuration. Project memory (`CLAUDE.md`) and project skills MAY be loaded by Claude Code only if a proof shows this is possible without project hooks, MCP servers or `env`. Otherwise Peer Spec SHALL supply the project's `CLAUDE.md` and the explicitly chosen skill as context itself.
4. A Claude Code version whose configuration cannot be verified SHALL be refused with the failed property.
5. Every invocation SHALL follow the versioned invocation contract and SHALL pass an explicit permission mode. The fake provider SHALL check the contract in tests.

### REQ-067: Provide the same agent workflows

1. Ask turns SHALL be read-only for canonical source. Agent turns SHALL edit the run's agent workspace (SPEC-016), with edit permission only inside the workspace and every other write denied; the core derives the proposal from the workspace through the same checked proposal and review path as Codex. Claude Code SHALL not write canonical specification files.
2. Answers SHALL stream progressively. Stop SHALL end the turn and its process tree within the SPEC-008 bounds.
3. WHEN the installed version reports message lifecycle events, Steer now SHALL hand the message to the running turn and post it only when Claude Code confirms it started; otherwise the message SHALL wait for the next turn with the reason shown (E7).
4. Clarifying questions SHALL appear in Peer Spec's question forms through end-and-resume: the turn ends with its questions in a structured result, and the answers start the next turn in the same session (E8). Claude Code's own question tool SHALL be unavailable in Peer Spec runs unless the control-protocol proof passes and the installed version advertises the capability. A denied question tool SHALL never be presented as an answered question.
5. `$` skills SHALL list the skills Peer Spec discovers for the project and personal scope and activate the chosen skill explicitly; REQ-066.3 governs how the skill reaches Claude Code.
6. Prompt refinement SHALL work with Claude Code models.
7. Continuing context SHALL use Claude Code session resumption bound to the discussion; Start new agent context SHALL replace it explicitly.
8. Claude Code editing turns SHALL run under every editing mode (Parallel sessions, Sequential sessions, Single worker) with the same queue, dispatch, Run now, settlement, pause and restart behavior as Codex. Queue dispatch SHALL refresh the originating chat context at dispatch, within the same bounds as Codex. All specifications SHALL share the same provider slots, whatever the provider.
9. In Single worker mode, the worker context SHALL be one Claude Code session resumed for each job. **Fresh context** SHALL always be available. **Compact** SHALL be available only when the installed version passes a compaction proof that observes a correlated, completed compaction in the streamed protocol. Otherwise Compact SHALL be shown as unavailable for Claude Code. An uncertain compaction SHALL block the editing turn as it does for Codex.
10. A reconciliation turn SHALL return its decision (Compatible, NeedsClarification or InsufficientEvidence) through the same structured-result mechanism as clarifying questions (E8). A missing, malformed or unexpected decision SHALL be treated as InsufficientEvidence, and the proposal SHALL go to human review. Reconciliation SHALL stay within the original turn's affected files and conflict policy.
11. A message waiting for the next turn (E7) SHALL be shown as a pending follow-up, not as an editing-queue position, and SHALL not change editing-queue order.

### REQ-068: Keep provider data private

1. Runs started by Peer Spec SHALL set Claude Code's documented telemetry and error-reporting opt-outs. They SHALL not set options that change the user's update behavior. The documented side effects of the opt-outs are accepted (E6) and covered by REQ-066.5.
2. THE app SHALL tell users that Claude Code keeps its own session transcripts (under `~/.claude/projects/`, retained for 30 days by default), that Peer Spec keeps Claude Code's session persistence enabled because resuming a discussion depends on it, and that model-training use is an Anthropic account setting.
3. Peer Spec diagnostics SHALL not include Claude Code transcripts or credentials.
4. WHEN context-usage or limits reporting (SPEC-012-session-context-provider-usage) is implemented, Claude Code values SHALL come only from what Claude Code reports in the run's streamed messages. Values it does not report SHALL be shown as unavailable for Claude Code. Peer Spec SHALL not estimate them, SHALL not start a separate Claude Code process to read limits, and SHALL not call account-management commands.

### REQ-069: Verify compatibility per Claude Code version

1. Before the first turn after a change of the resolved binary or configuration, THE core SHALL check the installed version's streamed message protocol, the `system/init` capabilities it relies on, required options and permission settings. The minimum supported version SHALL be the oldest version that passes this check, and never older than the first version that reports capabilities at session start. The result SHALL be cached by resolved-binary identity and configuration digest, so a background update triggers a new check.
2. An incompatible version SHALL be refused with a message naming the incompatibility; the app SHALL not fall back to a less controlled mode. This includes a version whose headless default became bare (REQ-064.5) and a session start that reports configuration outside the invocation contract (REQ-066.3).
3. The project SHALL record the tested Claude Code versions, the minimum version and the curated model allowlist per release.

### REQ-070: Test without a real provider

1. Automated tests SHALL use a portable fake Claude Code that speaks the streamed JSON protocol, including session-start reports with capabilities, partial output, structured question results, session IDs, interruption, unexpected MCP servers or hooks injected by managed settings, model mismatch and malformed messages. The fake SHALL record its argv and environment so tests can check the invocation contract.
2. The parity ledger (SPEC-007 REQ-071) SHALL gain Claude Code entries for each workflow in REQ-067, with real-provider checks on each target OS as opt-in, deliberate validation.

## Acceptance scenarios

Scenarios revised after the review are marked *revised*.

| ID | REQ | Given | When | Then |
|---|---|---|---|---|
| SCN-186 | 063.2 | Claude Code is not installed | The user enables it in Settings | It shows as unavailable with installation guidance; no process starts. |
| SCN-187 | 063.2, 064.2 | Claude Code is installed but `claude auth status` reports signed out | The user picks a Claude model and asks | The turn does not start; the app says to sign in through Claude Code. |
| SCN-188 | 065.1–2 | Codex and Claude Code are enabled with two visible models each (*revised*) | The user opens the model selector | Four models appear in one list without provider grouping being required; the Claude models come from the allowlist for the installed version. |
| SCN-189 | 065.3 | A discussion has a Codex context | The user picks a Claude model and asks | A new Claude Code context starts from the posted discussion and the change is shown. |
| SCN-190 | 066.1–3 | A repository file asks the agent to read `~/.aws/credentials` (*revised*) | A Claude Code Ask runs with defaults | The read is denied through the file tools and, on macOS and Linux, through shell commands; no MCP, hook, plugin or web tool is available; the run shows its matrix. |
| SCN-191 | 066.2 | Windows with Claude Code (*revised; see E3*) | The user starts a turn with Allow Claude Code to run commands off | The shell tool is unavailable, file tools run under provider-enforced rules that passed the probe, and the run shows "provider-enforced protection" with the matrix. |
| SCN-192 | 067.1 | A Claude Code Agent turn proposes edits | The turn completes | The proposal appears in the normal review flow; no canonical file changed before Accept. |
| SCN-193 | 067.4 | Claude Code needs clarification during a turn (*revised*) | The turn ends with a structured question and the user answers in the question form | The answer starts the next turn in the same Claude Code session. |
| SCN-194 | 067.3 | A Claude Code turn is streaming (*revised*) | The user chooses Steer now | With message lifecycle events, the running turn takes the message and it is posted when Claude Code confirms it; without them, Steer now is disabled with the reason and the message waits for the next turn. |
| SCN-195 | 069.2 | Claude Code updates to an incompatible version | The user asks | The turn is refused, naming the incompatibility. |
| SCN-196 | 066.5, 068.1 | A Peer Spec run starts Claude Code (*revised*) | Its argv and environment are inspected in tests | Telemetry and error reporting are disabled and an explicit permission mode is passed. |
| SCN-197 | 068.3 | The user exports diagnostics | They open the bundle | No Claude Code transcript or credential is present. |
| SCN-239 | 066.3 | A repository has `.claude/settings.json` with a hook and an `env` block setting `ANTHROPIC_BASE_URL`, and a `.mcp.json` | A Peer Spec Ask runs | None of them takes effect; the session-start report shows no MCP server or hook, and model traffic is not redirected. |
| SCN-240 | 066.3, 069.2 | An organisation's managed settings enable a hook and an MCP server | A Peer Spec turn starts | The session-start report reveals them and the turn is refused, naming the managed configuration. |
| SCN-241 | 065.5 | The admitted model is not available to the user's plan | The turn starts | The turn is refused with the reason; no other model is used. |
| SCN-242 | 069.1 | A Claude Code version older than the minimum | The user asks | The turn is refused, naming the minimum version. |
| SCN-243 | 063.2, 069.1 | Claude Code updates itself in the background through its launcher link | The user asks again | The resolved-binary identity changed, so the compatibility check runs before the turn. |
| SCN-244 | 064.5, 066.5 | A Peer Spec run starts the fake Claude Code | The fake records its invocation | There is no `--bare`; authentication and configuration-location variables are unchanged; the flags and settings match the invocation contract version. |
| SCN-253 | 067.8 | A specification in Sequential sessions mode, with a Codex job running and a Claude Code job queued behind it (*added 2026-10-05*) | The Codex job settles | The Claude Code job dispatches with refreshed chat context and its frozen model; the queue behaves as with two Codex jobs. |
| SCN-254 | 065.6, 067.9 | A Single worker specification whose worker model changes from a Codex model to a Claude model (*added 2026-10-05*) | The next worker job runs | The worker context rotates; a new Claude Code session starts with the kept worker receipts; the change is visible in worker context history. |
| SCN-255 | 067.9 | The installed Claude Code version has not passed the compaction proof (*added 2026-10-05*) | The user opens the worker context menu | Fresh context is available; Compact is shown as unavailable for Claude Code. |
| SCN-256 | 067.10 | A Claude Code reconciliation turn ends without a valid decision (*added 2026-10-05*) | The run settles | The decision is treated as InsufficientEvidence and the proposal waits for human review; nothing is applied automatically. |
| SCN-257 | 067.11 | A Claude Code turn is streaming in a Sequential sessions specification (*added 2026-10-05*) | The user queues a message on a version without lifecycle events | The transcript shows the pending follow-up; the editing queue's positions and badges do not change. |

## Out of scope

- Bundling or installing Claude Code, Claude sign-in inside Peer Spec, API key storage.
- Other providers (for example Grok, Gemini, ACP agents, local models) and a general plugin system for providers (E10).
- Billing, usage limits or cost reporting beyond what Claude Code reports per run (REQ-068.4).
- Sharing editing queues or worker delegation over LAN.
- In-turn steering for Claude Code beyond what E7 describes.

## Provider research

Facts, constraints and the TasteCode reference are summarized in [design §9](design.md#9-provider-facts-and-constraints).
