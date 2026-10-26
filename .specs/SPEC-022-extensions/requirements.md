# SPEC-022 — Extensions

Status: **Draft (2026-10-18). Not authorized; nothing built.** Decisions D1–D8 come from the user's review on
2026-10-18 (in the SPEC-021 session); Q1–Q5 are answered by D8. Next: design and tasks. Background research: [SPEC-021 evidence/research.md](../SPEC-021-provider-settings/evidence/research.md)
(how OpenCode, VS Code, Zed, JetBrains and T3 Code extend themselves).

## Outcome and scope

Peer Spec can be extended without growing the app for everyone. One plugin system lets people install official
extensions from a Peer Spec catalog, or any extension from a file at their own risk, see what is installed, and turn
it off or remove it. Features tied to an outside system or a narrow audience ship as extensions; the core workflow
stays built in.

In scope: the shared plugin host in the core (manifest, install, update, enable, disable, uninstall, start and stop),
the two plugin kinds, trust and distribution, the Extensions page in Settings, and the rule for what is built in.

Out of scope here (each its own specification, building on this one): GitLab and other code-host review
([SPEC-017](../SPEC-017-code-review/proposal.md), the first extension), agent providers added as plugins
([SPEC-023](../SPEC-023-agent-provider-plugins/requirements.md)), and view plugins' rendering API (the C4 viewer and
similar are a future idea; only the kind is reserved).

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| SPEC-017 | Its plugin host (install from a file, manifest and checksum, enable, disable, uninstall, start on demand, JSON-RPC over stdio) becomes this specification's program-plugin host, shared by every program plugin. SPEC-017 keeps its code-review protocol and screens. |
| SPEC-013 | The official catalog uses the same release origin and signing as app updates; its hosting decision gates the catalog (Q1). |
| SPEC-021 | Settings gains an Extensions page beside Providers and Models; provider plugins also appear on Providers and Models. |
| SPEC-008 | Local trust model (D32): your own computer and the extensions you choose to install are trusted. |

## Decisions

### Recorded with the user (2026-10-18)

| ID | Decision |
|---|---|
| D1 | **Two kinds of plugin.** *Program plugins* are separate programs Peer Spec starts and talks to over a JSON-RPC protocol on stdin and stdout (code hosts, agent providers): any language, and a crash cannot take the app down. *View plugins* are JavaScript loaded into the document renderer and talking to it through its host messages (file viewers such as C4 diagrams). Each kind fits what it extends. The user accepts the risk of running third-party code in the app; the split is about fit, not safety. |
| D2 | **What is built in.** The core workflow stays built in: reading, discussions, agents with Codex and Claude Code, review, collaboration. Only edge features become extensions: those tied to outside systems or a narrow audience, or that move at their own pace (code hosts, additional agent providers, additional file viewers). No feature picker at install; built-in features can still be hidden by their own settings. Disk is not the reason: the app's size is dominated by the embedded browser runtime, and all renderer libraries together are about 8 MB. |
| D3 | **Distribution.** An in-app catalog lists official extensions, signed with Peer Spec's release key and fetched from the release origin (when SPEC-013 hosting exists). "Install from file…" installs anything else after a confirmation that it is not verified by Peer Spec. Install from file comes first; the catalog follows hosting. |
| D4 | **Where extensions appear.** A new **Extensions** page in Settings lists every installed extension (name, kind, publisher, version, verified or not, checksum) with enable, disable, update and uninstall. An extension that adds a provider also appears on Providers and its models on Models, like built-in ones, so it is configured where it is used. |
| D5 | **First extension:** GitLab review (SPEC-017) is built on this host first. |
| D6 | Codex and Claude Code stay built in, not extensions. |
| D8 | (Q1–Q5 answered) The catalog uses the same release origin and signing key as app updates (SPEC-013); file install until then. One `plugin.toml` manifest (id, name, kind, publisher, version, protocol version, entry point per OS or script) in a zip per OS for program plugins and one zip for view plugins. An unsupported protocol version is refused at start with the reason, offering a catalog update if one exists; updates are checked with app updates and installed only on Update. Enable and disable are global, not per project, at first. |
| D7 | View plugins are reserved as a kind, but their rendering API is not specified now; the C4 viewer is a future idea. |
| D9 | **First increment** (user, 2026-10-25): the plugin host with install from a zip file, the Extensions page (one row per extension with a switch; uninstall in a row menu) and one contribution point, a *viewer* that claims a file suffix and draws the file in a sandboxed frame. Enable and disable stay global (D8). The manifest is `plugin.toml`; the `zip` and `toml` crates are approved for it. Program plugins, validators, agent tools and the catalog come later. Research: [evidence/research.md](evidence/research.md). |

### Open questions

| ID | Question | Proposed answer |
|---|---|---|
| Q1 | Catalog hosting: the same origin and key as app updates (SPEC-013, undecided), or a separate extension index? | Same origin and key, so one decision serves both. Until then, file install only. |
| Q2 | Package format: SPEC-017's per-OS zip with `plugin.toml`, or one format for both kinds (a view plugin is OS-independent)? | One manifest (`plugin.toml`: id, name, kind, publisher, version, protocol version, entry point per OS or the script), a zip per OS for program plugins and one zip for view plugins. |
| Q3 | Protocol versions: how does an older plugin meet a newer app? | The manifest names the protocol version it speaks; the host refuses an unsupported version with a clear reason and offers the catalog update when one exists. No silent fallbacks. |
| Q4 | Updates: automatic for official extensions, or always on request? | Check with app updates; install on request ("Update"), never silently. |
| Q5 | Per-project enablement (an extension on for one project only)? | Not at first; global enable and disable only. |

## Requirements

### REQ-144: Plugin host

1. The core SHALL install an extension only from a verified catalog entry or from a file the user chose, after showing
   its name, kind, publisher, version, checksum and whether Peer Spec verified it.
2. An installed extension SHALL be copied into the data directory; enabling, disabling and uninstalling SHALL take
   effect without reinstalling the app, and uninstalling SHALL remove its files and its stored settings.
3. Program plugins SHALL start on demand and stop when idle or when Peer Spec quits; a plugin that exits or answers
   with an unsupported protocol version SHALL show a typed, visible error, never a silent fallback.
4. Rendering a view SHALL never install, update or start an extension.

### REQ-145: Extensions page

1. Settings SHALL list every installed extension with the fields of D4 and its state (enabled, disabled, failed with
   reason, update available).
2. With no extension installed, the page SHALL offer "Install from file…" (and the catalog once Q1 is settled) and
   nothing else.

### REQ-146: What ships built in

1. A feature SHALL be an extension only if D2 applies to it; such a feature SHALL leave no code path, interface or
   network traffic in the app when it is not installed.

## Scenarios

| ID | Scenario |
|---|---|
| SCN-411 | Install from file: the dialog shows "Not verified by Peer Spec", the publisher and checksum; after confirming, the extension appears on the Extensions page, enabled. |
| SCN-412 | Disabling the GitLab extension removes its navigator entry and stops its program; enabling brings both back without restart. |
| SCN-413 | An extension built for an older protocol version is refused at start with the version named; nothing else changes. |
| SCN-414 | Uninstalling removes its files and settings; with nothing installed the page shows only "Install from file…". |
