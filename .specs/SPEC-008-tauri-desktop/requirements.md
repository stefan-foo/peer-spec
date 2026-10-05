# SPEC-008 — Tauri desktop app for Windows, Linux and macOS

Status: **Requirements established with the user in the 2026-10-04 planning interview and revised the same day after the [independent review](../REVIEW-SPEC-004-SPEC-006.md); [design](design.md) and [tasks](tasks.md) **approved for implementation by the user on 2026-10-05** after the [design review](design-review.md), with decisions D15–D27 below. Depends on [SPEC-007](../SPEC-007-core-foundations/requirements.md). The schema upgrade of D18 and dependencies within D27 are authorized; anything outside them still needs the user's approval.**

**Revised 2026-10-05 for upstream editing coordination.** Upstream commits `ec906b1`–`a8f2823` on `origin/codex/v1` added editing modes, durable editing queues, worker delegation, conflict policies and the Activity inspector to the native app and the core ([SPEC-002-agent-editing-coordination](../SPEC-002-agent-editing-coordination/requirements.md)). Upstream also proposed two more native-app specifications. These are now parity scope and portability inputs for this specification. Upstream uses the IDs SPEC-004, SPEC-005 and SPEC-006 for other topics, so this specification was renumbered on 2026-10-05 ([SPEC-007 Q1](../SPEC-007-core-foundations/requirements.md#open-questions-after-upstream-changes-2026-10-05), answered by the user): the Tauri specification is SPEC-008 (formerly SPEC-004), the planned LAN specification is SPEC-009 (formerly SPEC-005) and the Claude Code specification is SPEC-010 (formerly SPEC-006). Requirement and scenario IDs are unchanged. SPEC-007 and other implemented specifications are frozen and still use the old numbers; read "SPEC-004" there as SPEC-008 and "SPEC-006" (Claude Code) as SPEC-010. Upstream specifications are cited by folder name.

## Outcome and scope

Teams of authors and reviewers use one Peer Spec desktop application on Windows, Linux and macOS. It is built with Tauri 2 and a React/TypeScript interface on the existing shared Rust core. It delivers the local specification workbench — projects, reading, discussions, Codex agents, reviewed proposals, repository controls and recovery — with the behavior users have in the native macOS app today. The **team pilot** requires signed installers and updates and complete third-party notices.

The platform-independent core hardening that this change originally contained is now [SPEC-007](../SPEC-007-core-foundations/requirements.md), completed first on macOS with the native app. SPEC-008 makes the core portable, delivers SPEC-007's guarantees on Windows and Linux, contains agents on every OS, and builds the Tauri app. The native SwiftUI/AppKit app remains supported in maintenance mode on the same core. The macOS Tauri build is evaluated as its possible replacement.

LAN collaboration is not part of this change; it moves to the LAN specification, [SPEC-009](../SPEC-009-lan-collaboration/requirements.md) (formerly SPEC-005), which is delivered after this specification. A second agent provider (Claude Code) is SPEC-010.

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| [SPEC-001](../SPEC-001-local-macos-workbench/requirements.md) | Behavioral baseline. Implemented SPEC-001 behavior is the parity target; unfinished SPEC-001 items stay SPEC-001 work, implemented once in the core and exposed in both interfaces when delivered. |
| [SPEC-009](../SPEC-009-lan-collaboration/requirements.md) (proposed; formerly "SPEC-005") | LAN collaboration for up to five participants per specification on all three platforms, in both the native macOS app and the Tauri app, plus offline contributions and the external review bridge. On 2026-10-05 it absorbed the former SPEC-002 (live macOS collaboration), whose macOS-only transport it revises, and the former SPEC-003 (portable and offline collaboration). SPEC-008 owns the Windows-delivery portion of REQ-024 and adds Linux and macOS-Tauri delivery; REQ-027 and the review bridge are in SPEC-009. SPEC-008 must not block it (REQ-062). |
| [SPEC-002-agent-editing-coordination](../SPEC-002-agent-editing-coordination/requirements.md) (upstream, implemented) | Native and core behavior delivered on 2026-10-03/04: Parallel sessions, Sequential sessions and Single worker modes per specification, the durable queue, Run now, Skip and resume, worker context, conflict policies, reconciliation turns and the Activity inspector. It is parity scope for the Tauri app (REQ-046.5), and its specification and run leases must be ported (REQ-073.6). Its ADR-001 defers LAN delegation to a separate decision. |
| [SPEC-011-macos-interface-alignment](../SPEC-011-macos-interface-alignment/requirements.md) (upstream, proposed) | Native-only: compact toolbar, menu-bar commands, a Settings sidebar and VoiceOver failure announcements. When delivered, its behaviors become parity rows that the Tauri app meets with each OS's conventions (REQ-057). |
| [SPEC-012-session-context-provider-usage](../SPEC-012-session-context-provider-usage/requirements.md) (upstream, proposed) | Codex-first context meter, Compact now and account limits. When delivered, it adds parity rows and provider-neutral usage types that the seam must carry (REQ-062.3). |
| [SPEC-010](../SPEC-010-claude-code-provider/requirements.md) | Claude Code as a second agent provider. SPEC-008 keeps a provider seam (REQ-062) and defines the enforcement matrix it uses (REQ-053). |
| [SPEC-007](../SPEC-007-core-foundations/requirements.md) | Prerequisite. Owns REQ-047, 049, 050, 051, 052, 054, 071 and 072 and the scenarios listed under them. |
| [ADR-001](../SPEC-001-local-macos-workbench/adrs/001-native-macos.md), [ADR-002](../SPEC-001-local-macos-workbench/adrs/002-reusable-rust-core.md) | ADR-002 (shared Rust core) is retained and is the basis of this change. ADR-001 continues to govern the native macOS app only; [SPEC-008 ADR-001](adrs/001-tauri-shell-in-process-core.md) governs the cross-platform app. |
| Former `.specs/electron-windows-linux/` | Retired by the user and superseded by this specification. `plan.md` was deleted on 2026-10-04 (recoverable from commit `8f4b50b`). Upstream had continued the plan on 2026-10-03/04 (`ELECTRON-REQ-001`–`014`, task E1A-01); on 2026-10-05 the user retired it and the rest of the folder was deleted (recoverable from commit `078dc87`, including the parity worklist `evidence/parity-ledger.md`). This decision answers [SPEC-007 Q3](../SPEC-007-core-foundations/requirements.md#open-questions-after-upstream-changes-2026-10-05) and supersedes its interim interpretation; SPEC-007 itself is implemented and stays unchanged. `scripts/capture-electron-baseline.py` and its test are kept as baseline tooling. D1 selects Tauri; Electron remains only the documented fallback review if proof P5 fails on WebKitGTK. |

## Decisions recorded with the user — 2026-10-04

| ID | Decision |
|---|---|
| D1 | Desktop shell: Tauri 2 with a React/TypeScript interface; the Rust core runs in process through a thin Tauri application crate. Electron is a documented fallback only if the Linux WebKitGTK proof fails. |
| D2 | Targets: Windows 11 x64 (NTFS), Ubuntu 24.04 LTS x64 (ext4; GNOME on Wayland and X11), macOS 14 or later on Apple Silicon. Other targets are unsupported until added explicitly. All three are released together (confirmed after the review). |
| D3 | The native macOS app is maintenance-only. It adopts the SPEC-007 core changes in that specification's increments and later core APIs in batched Mac sessions; a CI macOS build protects it between sessions. A later decision may retire it in favor of the macOS Tauri build. |
| D4 | Application data lives in `~/.peerspec` on every OS (as Claude Code and Codex use `~/.claude` and `~/.codex`), shared by both apps on macOS, with exclusive ownership so only one app instance opens it at a time (delivered by SPEC-007 REQ-051). |
| D5 | Agents are required on every OS. One policy defines the rules everywhere: reads except a deny list of credential locations (or scoped reads under D5b), writes only to run scratch, no network for agent commands, and MCP servers, plugins/apps and web search off by default. **Second revision, 2026-10-04 (after the review):** enforcement is recorded per provider, per OS and per property in an *enforcement matrix* that the probe verifies before turns. A property is **OS-enforced** when an OS mechanism configured by the provider enforces it (Seatbelt, Landlock/seccomp/bubblewrap, a Windows sandbox token), **provider-enforced** when only the provider's own permission checks enforce it, and **unavailable** when neither does. A turn starts only when every required property of every enabled tool class is OS- or provider-enforced and passed the probe; a tool class that cannot meet a property is removed from the run, and the turn is refused if the provider cannot run without it. Runs and Settings show the matrix and each run's weakest label. Codex on Windows is OS-enforced only if its Windows sandbox passes the probe. If Codex cannot meet the policy on an OS, that OS's release decision returns to the user. This supersedes the first revision ("no OS sandbox on Windows; provider-enforced for every provider"). |
| D5b | **Pre-approved fallback.** If Codex cannot enforce a deny list inside broad reads, reads are limited to the repository, the specification, skill roots and folders the user adds, for every provider on every OS, with the deny list still applied inside them. Increment 0 then exits with this policy instead of returning to the user. |
| D6 | SPEC-008 remains Codex-only behind a provider seam. Claude Code is SPEC-010. LAN collaboration is the planned LAN specification SPEC-009 (originally numbered SPEC-005, renumbered on 2026-10-05 because upstream uses that number). |
| D7 | Team pilot release — signed installers, signed updates, notices and SBOM. The user procures the signing identities. |
| D8 | No telemetry or crash reporting. Users can export a redacted local diagnostics bundle. |
| D9 | Cloud-synced project folders (OneDrive and similar) are allowed when files are locally present; online-only placeholders are refused with guidance. |
| D10 | One visual design on every OS with each OS's conventions, built on design tokens with a per-OS theme seam so the design can diverge later. |
| D11 | New dependencies are approved only through a licence and supply-chain gate. MPL-2.0/EPL-2.0 components are tracked as replaceable. Operating-system runtimes that the app uses but does not ship (WebKitGTK and GTK on Linux, WebView2 on Windows) are allowed in a separate system-runtime class with notices, subject to the legal review. |
| D12 | Review findings that are high-severity or that the port touches are fixed in SPEC-008 or SPEC-007; others are tracked in the analysis findings register. |
| D13 | Platform-independent core foundations move to SPEC-007, which is completed before SPEC-008 starts. Existing local state is not migrated (SPEC-007 F2). |
| D14 | **Added 2026-10-05.** Sandboxing is whatever the installed Codex app-server supports on each OS. Whoever installs Codex also sets its sandbox up, for example the AppArmor profile Ubuntu needs for bubblewrap, or Codex's elevated or unelevated Windows mode. Peer Spec does not install or configure OS components and does not run Codex's sandbox setup. The read policy may therefore differ per OS, which replaces D5b's "for every provider on every OS". When the installed Codex's sandbox cannot run, turns are refused with guidance to set Codex up (REQ-053.4). |

> **Answered 2026-10-05 by D16; kept for history.** D3 assumes the native app is maintenance-only, but upstream added native features on 2026-10-03/04 (SPEC-002-agent-editing-coordination) and proposed two more (SPEC-011-macos-interface-alignment, SPEC-012-session-context-provider-usage). Until the user confirms D3 or sets a cut-off for native feature work, every native feature delivered before the parity baseline is parity scope, and later ones are added under REQ-046.5 (Q4).

## Decisions recorded with the user — 2026-10-05 (design approval)

The user answered the [design review](design-review.md)'s open decisions and approved the design with every other review resolution as written. Where these decisions conflict with SPEC-007 (implemented and frozen), D5 or G3, they take precedence; SPEC-007's documents are not changed.

| ID | Decision | Review finding |
|---|---|---|
| D15 | **Specification numbering.** This specification is SPEC-008 (formerly SPEC-004), the planned LAN specification is SPEC-009 (formerly SPEC-005) and Claude Code is SPEC-010 (formerly SPEC-006). Later on 2026-10-05 the user merged the former SPEC-002 and SPEC-003 into SPEC-009 and renumbered upstream editing coordination from SPEC-004 to [SPEC-002](../SPEC-002-agent-editing-coordination/requirements.md). Upstream's proposed macOS interface alignment and session context specifications are renumbered [SPEC-011](../SPEC-011-macos-interface-alignment/README.md) and [SPEC-012](../SPEC-012-session-context-provider-usage/README.md) and are delivered after SPEC-008. Requirement and scenario IDs are unchanged. | SPEC-007 Q1 |
| D16 | **Native feature cut-off.** No new native features before SPEC-008 is delivered; the native app gets fixes and core adoption only (D3 holds). The parity baseline (C3) is the cut-off. SPEC-011, SPEC-012 and later features land in both the native and the Tauri app. | Q4, DR-02 |
| D17 | **Sequencing.** The review's order is adopted: increment 0 holds only proofs and gates that need no portable-core code; increment 1 starts with the ADR-006 extraction, and P3, P4 and P6 are acceptance proofs of the platform submodules; the SQLite build step moves to increment 1; CI produces unsigned packages from increment 2. Increment-0 work starts on the Windows host before C1–C3; C1 must pass before increment-1 code merges, and C3 before increments 2–4. | DR-08 |
| D18 | **One schema upgrade 11 → 12.** All persisted changes of SPEC-008 are collected into one transactional upgrade from schema 11 that preserves data. Older builds refuse schema 12. Both macOS apps that write schema 12 are released together; a skewed native build is refused, never corrupted. | DR-03 |
| D19 | **Integrations stay as today.** MCP servers and plugins keep their Settings switches and per-turn overrides; existing values are kept (no reset); new installs start with them on; web search follows the user's Codex configuration. An enabled integration that runs outside the command sandbox is labelled "not sandboxed" in the run's matrix. This replaces D5's "off by default". | DR-04 |
| D20 | **Policy versioning.** The containment policy is versioned. An existing agent context (discussion continuity or Single worker) keeps resuming under the policy version it recorded, with a notice that newer protection is available; a new context uses the current version. The policy change never forces existing contexts to restart. | DR-04 |
| D21 | **Read policy.** Broad reads with a versioned, per-OS, user-extendable credential catalog owned by the core, and an explicit environment allowlist for agent commands (credential variables removed). Both are part of the policy version and are probed. On an OS where the installed Codex cannot enforce deny entries inside broad reads, scoped reads with a named platform read set apply there (D14). | DR-06 |
| D22 | **Provider seam.** A closed provider enum (Codex, plus a test-only fake variant) with provider-neutral core types; no provider trait. Codex code moves under `agent/providers/codex/` in increment 1. | DR-09 |
| D23 | **Linux packaging.** The AppImage is dropped. Ubuntu gets the `.deb` only, which declares WebKitGTK and GTK; Linux updates are an in-app notification with a download link. This replaces G3. | DR-10 |
| D24 | **Content isolation and styles.** The sandboxed iframe stays, with Tauri's Isolation pattern and host-side validation of every IPC message. Proof P5 must show that the frame cannot invoke commands on WebView2, WebKitGTK and WKWebView; on an engine where it can, content moves to a separate webview without IPC. The content CSP allows `style-src 'unsafe-inline'` (styles only; scripts stay packaged-only). The native app is unaffected. | DR-36, DR-17 |
| D25 | **File events, reading positions, single instance.** The core owns one `notify`-based file-event source on all three OSes, which overrides SPEC-007's assignment of event sources to interfaces; the native app moves from FSEvents to it in a Mac session and keeps FSEvents until then. Reading positions survive navigation and window changes but not restart, as in the native app; WebView data and window state live under the data directory. Single instance is keyed by data directory. | DR-16, DR-20, DR-22 |
| D26 | **Git and cloud files.** Git keeps the in-memory checkout reservations plus startup lock-file detection. A repository-configured program that cannot be neutralised for a network operation makes that operation require an explicit confirmation naming the program. Peer Spec's own reads never open the data of a file whose attributes show it is not local (re-checked at read; the remaining race is accepted); Git and agent behaviour on cloud folders is documented and shown as a project warning, not blocked. | DR-18, DR-24 |
| D27 | **Dependencies and bindings.** Standing approval for dependencies licensed MIT, Apache-2.0, BSD-2/3-Clause, ISC or Zlib (or a dual licence that includes one), provided each passes the gate (registry source, exact pin and lockfile, no open advisory, actively maintained with a real user base) and is listed in the gate's approval record. Other licences ask the user first. A package whose metadata declares no licence but whose files contain one is accepted through a version-pinned clarification that records the licence and its files; a package with no licence at all grants no rights and goes to the user (user remark, 2026-10-05). TypeScript bindings use tauri-specta (MIT), pinned exactly, with `specta` derives behind an optional core feature. | DR-34, G4 |
| D28 | **Interface wire format (2026-10-05, C4).** The desktop interface uses the core's established serde format: snake_case field names and externally tagged enums named by the Rust variant, the same format already persisted and queried in SQLite; no camelCase layer. Output `Option` fields are always present and `null` when empty. Inputs refuse unknown fields and require every field, with `null` meaning none (`SubmitRequest`, `AgentChoice`, `AgentIntegrations`). Tauri command arguments use `rename_all = "snake_case"`. 64-bit counters are exported to TypeScript as `number`; the core documents that they stay below 2^53. | DR-01, DR-34 |
| D29 | **Tauri 3 with embedded Chromium (2026-10-05).** The desktop app moves from Tauri 2 to Tauri 3 while Tauri 3 is still alpha (3.0.0-alpha.4 at the decision), pinned exactly, with upgrades taken deliberately. Windows and Linux use Tauri's CEF runtime (`tauri-runtime-cef`, embedded Chromium), so both run one engine that Peer Spec ships. macOS keeps the system WebKit runtime until CEF packaging on macOS is proven; the native SwiftUI app remains the primary macOS interface. Consequences that override earlier text:<br>- WebView2 and WebKitGTK are no longer runtime dependencies. The `.deb` (D23) no longer declares WebKitGTK; it carries the CEF files instead. On Linux, Tauri's GTK4 path replaces GTK3.<br>- P5 and the renderer engine tests (T0.10, T2.5) target CEF on Windows and Linux and WKWebView on macOS.<br>- Supply-chain records cover the CEF binary distribution: an exact version and verified archive hashes, offline builds from a recorded artifact, BSD-3-Clause CEF notices and the Chromium credits file.<br>- Known alpha risks are accepted: Linux CEF is X11/XWayland only, upstream reports an idle-CPU bug, and installers grow by about 170 MB. ADR-001 is amended. | ADR-001, DR-36, DR-10 |
| D30 | **MPL-2.0 dependencies (2026-10-05).** MPL-2.0 is allowed for any dependency used unmodified from its registry source, shipped or build-only. The notices list each such package with its source location. Modifying an MPL-licensed file (a patch, fork or vendored edit) needs the user's approval first. Weak-copyleft packages under other licences still ask the user. This extends D27. The MPL packages already present come in through Tauri (`cssparser`, `cssparser-macros`, `dtoa-short`, `selectors`, `option-ext`) and through Vite 8 (`lightningcss`). | D27 |
| D31 | **Chromium security updates (2026-10-05).** Because Peer Spec ships Chromium (D29), each release tracks CEF and Chromium security releases. A high- or critical-severity Chromium fix ships within 14 days of the upstream CEF build that contains it. The in-app update path (T5.4) is required for the pilot, and the pinned CEF version is shown in About and in diagnostics. | D29 |
| D32 | **Git trust model (2026-10-05).** Repositories that Peer Spec opens are the user's own and run on the user's own machine, so Peer Spec does not defend against a hostile repository beyond cheap defaults.<br>**Kept:** the empty hooks directory, `core.fsmonitor=false`, `core.pager=cat`, no prompts, `protocol.ext.allow=never` and `protocol.git.allow=never`, `--upload-pack=git-upload-pack` with no `fetch --all`, and `--no-recurse-submodules` on fetch. Drivers defined in repository-controlled configuration (local, worktree and repository includes) are reset. Drivers from the user's global and system configuration, such as Git LFS, keep working. A driver name containing `=` is reset through `GIT_CONFIG_KEY_n`.<br>**Accepted, no mitigation:** a submodule's own filters during `status` (dirty-submodule detection and the delete guard keep working); `includeIf` targets that apply only in another worktree or on another branch; repository-local `http.proxy`, `http.sslVerify` and `http.<url>.*`.<br>The credential helpers that network operations re-add come from the user's global and system configuration, including URL-scoped helpers and included files, so tools such as `gh auth setup-git` keep working. P7 proves only the kept protections. | DR-18, P7 |
| D33 | **Normal Git authentication (2026-10-05).** Network operations that the user starts no longer reset credential helpers, `core.askPass` or `core.sshCommand`. Git resolves them as it normally would, from every configuration scope. This revises G2 and REQ-055.1–055.2. Passive inspection still makes no network connection (`protocol.allow=never`) and shows no prompts. | G2, D32 |
| D34 | **Tauri 3 gate findings (2026-10-05).** Accepted and recorded in `deny.toml` and `supply-chain/approvals.toml`:<br>- the build-only licences `bzip2-1.0.6` (`libbz2-rs-sys`) and `CDLA-Permissive-2.0` (`webpki-roots`), which reach the build only through the CEF download tool;<br>- the unmaintained-crate advisories RUSTSEC-2025-0057 (`fxhash`, shipped on Windows and Linux through Tauri's HTML tooling) and RUSTSEC-2024-0370 (`proc-macro-error`, present only in the checker's merged multi-target graph).<br>Each is re-checked on every Tauri upgrade. | D27, D29, D30 |
| D35 | **Unsandboxed CEF renderers on Windows (2026-10-05).** Tauri's CEF runtime currently runs Chromium renderers without Chromium's sandbox on Windows. This is accepted as an alpha risk alongside the D29 risks. The strict content CSP and the sandboxed frame stay. Diagnostics show the sandbox state, and the sandbox is switched on as soon as the runtime supports it on Windows. P5 and T0.11 also check the Linux sandbox: the `.deb` must provide a working sandbox, either the setuid `chrome-sandbox` or user namespaces. | D29, D24 |
| D36 | **Visual reference (2026-10-05).** The native macOS app is the reference design for the desktop app on every OS. The layout, visual style and flows match it: the projects sidebar, the reader with the inspector, the agent activity panel with its request list and detail pane, macOS-style greys in light and dark, the spacing and type scale, compact pop-up menus, rounded buttons and info popovers. Only OS conventions differ: menus, Ctrl or Cmd shortcuts, window controls and the system font (Segoe UI on Windows, the system UI font on Linux). This makes D10's single visual design concrete. The Swift app is the starting point and the quality bar, not a fixed design: improvements to layout, hierarchy and flows are welcome where they make the experience better, and each one is recorded with its reason in `desktop/DESIGN.md` (user clarification, 2026-10-05). The app should feel general and cross-platform, not like a macOS-only clone: the Swift app supplies the foundation (density, hierarchy, polish) and the OS conventions, and GUI improvements are welcome (user clarification, 2026-10-05). | D10, REQ-057.1 |
| D37 | **P5 command-isolation check and no Electron (2026-10-05).** P5 does not need an active probe that tries to call app commands from the content frame. The accepted weaker check: on each engine, the content frame has no Tauri bridge (`window.__TAURI__`, `__TAURI_INTERNALS__`, `__TAURI_IPC__` and the `ipc:` channel are absent or unusable from the frame), together with Tauri's Isolation pattern and host-side validation of every message (D24). The residual risk that an engine exposes the bridge in a way this check does not see is accepted. The Electron fallback is no longer under consideration: a WebKitGTK or CEF failure is recorded and worked around within Tauri, not by a D1 fallback review. | D24, D1, T0.10 |
| D38 | **Git locks and error detail as in the native app (2026-10-05).** No scan for leftover Git lock files at startup: a stale `index.lock` already surfaces as Git's own error on the next operation, and the native app does not scan either. This drops the startup detection of D26 and T1.20; the report of leftover locks after a cancelled user command stays. Git errors keep the native shape (code plus message), naming the operation in the message text only; no typed operation field (R-09 met by text). | D26, R-09, T1.20 |
| D39 | **Project trust (2026-10-05).** Adding a project asks once whether the user trusts the files in that folder, as Codex and Claude Code do. A trusted project works as today. An untrusted project is read-only for agents: reading, document rendering and passive Git inspection stay available, but agent runs, refinement, editing jobs and user-started network Git operations are refused with a reason naming the project's trust, and the user can trust the project later from its menu (and withdraw trust). The core owns the flag and enforces it where these operations start; interfaces only ask and display. The flag is persisted per project in the schema 12 upgrade (T1.21); projects already in the catalog are upgraded as trusted, so existing work is unchanged. Both interfaces adopt it: the Tauri app in its add-project flow, the native macOS app in the Mac session (T1.27), released together with schema 12 (D18). Trust narrows D32's assumption from "all repositories" to "projects the user marked trusted"; it does not replace the containment policy (REQ-053.1–053.9), which still applies to trusted projects. | D32, D18, REQ-053.10 |

## Defaults chosen without a user decision

The user deferred these technical choices. They are the safest defaults and can be changed at design review.

| ID | Default | Reason |
|---|---|---|
| G1 | Git inspection and mutations both use a hardened Git CLI. Repository-configured programs are neutralised per invocation, and this is proven in increment 0. In-process gitoxide inspection is deferred until after the pilot. | It adds no dependency. gitoxide can also run repository filter drivers (REV-14), so it would need the same proof plus a parity proof. |
| G2 | User-started network Git operations use Git's normal credential resolution, including helpers, `core.sshCommand` and `core.askPass` from any configuration scope. (Revised 2026-10-05, D33; previously repository-defined helpers were blocked.) | Users need their normal authentication; repositories are trusted (D32). |
| G3 | *Replaced by D23 on 2026-10-05: `.deb` only.* On Ubuntu the `.deb` package is the primary, documented installation; the AppImage is secondary and states its FUSE 2 (`libfuse2t64`) dependency. | Stock Ubuntu 24.04 lacks FUSE 2, so the AppImage does not start there (REV-28). |

## Terms

| Term | Meaning |
|---|---|
| Tauri app | The new cross-platform application: Tauri host crate, React/TypeScript interface and the contained document renderer. |
| Native app | The existing SwiftUI/AppKit macOS application. |
| Shared core | `peer-spec-core` plus its service layer; the single owner of domain, source, persistence, provider and repository behavior. |
| Parity ledger | The cross-specification record at [`.specs/PARITY-LEDGER.md`](../PARITY-LEDGER.md); its baseline is recorded by SPEC-007 REQ-071. |
| Containment policy | The agent read, write, network and integration rules of D5 and D5b. |
| Tool class | A group of provider capabilities that share an enforcement mechanism: shell commands, file tools, web tools, integrations. |
| Enforcement matrix | For one provider on one OS: each policy property per tool class with its label (OS-enforced, provider-enforced, unavailable) and probe result. |
| Team pilot | Distribution to a small number of participating teams using signed builds and updates. |
| Mac session | A scheduled period with a Mac in which native-app adoption and macOS installed-app checks are done. |

## Requirements

### REQ-045: Deliver one Tauri desktop app on Windows, Linux and macOS

1. THE product SHALL provide one Tauri 2 application with a React/TypeScript interface that builds, installs and runs on each D2 target from one codebase.
2. THE Tauri app SHALL call the shared core in process. It SHALL not start a backend sidecar, a local network listener or a loopback HTTP service to reach the core.
3. Domain, source, persistence, provider and repository rules SHALL execute only in the shared core. TypeScript SHALL hold presentation state, in-flight input and cached snapshots, and SHALL not decide source, proposal, run or permission outcomes.
4. WHEN a platform capability required by an operation is unavailable, THE app SHALL show the operation as unavailable with its reason. It SHALL not simulate the capability or report success.

### REQ-046: Preserve workbench behavior through a parity ledger

1. BEFORE Tauri feature work starts, the parity ledger baseline of SPEC-007 REQ-071.4 SHALL exist. SPEC-008 SHALL add Tauri evidence per target to each entry.
2. Each ledger entry SHALL reach one disposition before the team pilot: passing Tauri evidence on every target, an OS-specific equivalent with evidence, or an explicit scope change agreed by the user.
3. Unfinished SPEC-001 behavior SHALL remain marked unfinished. SPEC-008 SHALL not report it as delivered or lost.
4. THE Tauri app SHALL keep the native information hierarchy: projects and specifications on the left, the reader in the main area, discussions beside their source, compact composer controls and optional detached discussions, and the Activity inspector for editing queues.
5. Parity scope SHALL include editing coordination: the three editing modes with pending switches, queue positions and badges, reorder, revise and remove, Run now with its conflict warning, Skip and resume, paused-after-restart queues, the Single worker composer (Submit work) and worker context actions, conflict policies with reconciliation, and the quit warning for active and queued work. No new native feature SHALL be added before SPEC-008 is delivered (D16); a native feature delivered later SHALL land in both apps and be added as a ledger row.

### REQ-047: Keep one owner for each domain rule

Moved to [SPEC-007](../SPEC-007-core-foundations/requirements.md#req-047-keep-one-owner-for-each-domain-rule) on 2026-10-04.

### REQ-048: Preserve source safety on every platform

1. Every source read and write SHALL keep the existing guarantees on each target: verified persistent file identity, traversal that does not follow links at use time, exact bytes including BOM, CRLF and binary content, exclusive creation, before-state checks and journaled recovery.
2. Persistent identities SHALL use versioned per-platform formats. Existing `macos-v1` identities SHALL remain valid unchanged. On Linux the filesystem identifier SHALL come from the kernel's filesystem UUID where available, with the mount's block device as the fallback. A volume or filesystem that cannot provide persistent identity SHALL remain readable, and source writes on it SHALL be shown as unavailable with the reason (REQ-045.4).
3. Specification-relative paths SHALL use one canonical representation with `/` separators across the core, storage, renderer and interfaces. Conversion to OS paths SHALL occur only at the filesystem boundary.
4. On Windows, the core SHALL reject or report reserved device names, alternate data stream syntax, trailing dots or spaces, short-name aliases and case collisions rather than silently renaming or merging files. Symbolic links, junctions and mount points SHALL be rejected.
5. Cloud-provider files SHALL be accepted when their content is locally present. Peer Spec's own reads SHALL never open the data of a file whose attributes show it is not locally present. Placeholder state SHALL be checked again at read time together with the file identity; the remaining race between that check and the read is accepted (D26). An online-only placeholder SHALL be refused without downloading and shown per entry as unavailable with guidance to make the folder available on the device, including when a document references it as an image (D9). Git and agent commands may hydrate files in cloud folders; this SHALL be documented and shown as a warning on the project (D26).
6. On Linux, a file name that is not valid UTF-8 SHALL be skipped with a visible warning. It SHALL not make the rest of the specification unreadable.
7. An entry that cannot be opened during an inventory SHALL be reported as a warning for that entry. Other documents of the specification SHALL remain readable.
8. On Windows, proposal application SHALL extend the SPEC-007 journaled steps with journaled original-move and install steps. Renames SHALL use POSIX semantics, so an editor holding the target open does not block them. A sharing violation or a recreated target SHALL settle as a typed conflict that keeps both files.

### REQ-049: Make source and creation operations recoverable

Moved to [SPEC-007](../SPEC-007-core-foundations/requirements.md#req-049-make-source-and-creation-operations-recoverable) on 2026-10-04. The Windows steps are REQ-048.8.

### REQ-050: Keep the core responsive under concurrent use

Moved to [SPEC-007](../SPEC-007-core-foundations/requirements.md#req-050-keep-the-core-responsive-under-concurrent-use) on 2026-10-04.

### REQ-051: Own one data directory exclusively

Moved to [SPEC-007](../SPEC-007-core-foundations/requirements.md#req-051-own-one-data-directory-exclusively) on 2026-10-04. Windows and Linux delivery is REQ-073.

### REQ-052: Bound local storage growth

Moved to [SPEC-007](../SPEC-007-core-foundations/requirements.md#req-052-bound-local-storage-growth) on 2026-10-04.

### REQ-053: Contain agents with one policy on every OS

1. Before each provider turn, the core SHALL verify on the running OS, for the installed provider and for each enabled tool class, the properties of the containment policy: reads of denied locations fail; writes outside the run's scratch fail; agent commands have no network access; disabled integrations are unavailable. The probe SHALL assert that denied reads fail and SHALL not require reads outside the allowed scope to succeed. Results MAY be cached per provider executable identity, configuration digest and policy version.
2. Agents MAY read files the user can read except denied locations. The deny list SHALL include at least SSH and GPG keys, cloud and container credential files, Git credential stores, `.netrc`, browser profiles, OS credential stores, provider authentication files and the Peer Spec data directory outside the current run's capture. The deny list SHALL be a versioned, per-OS, user-extendable credential catalog owned by the core, and agent commands SHALL receive an explicit environment allowlist without credential variables; both are part of the policy version and are probed (D21). On an OS where the installed Codex cannot enforce deny entries inside broad reads, reads SHALL be scoped as D5b states, with a named platform read set, on that OS (D14).
3. MCP servers and plugins/apps SHALL keep their Settings switches and per-turn overrides, existing values SHALL be kept, and new installs SHALL start with them enabled; web search SHALL follow the user's Codex configuration (D19). Each run SHALL record and display which integrations were enabled, and an enabled integration that runs outside the command sandbox SHALL be labelled not sandboxed. Every provider spawn, including discovery, SHALL apply the same integration settings as turns.
4. A tool class that cannot meet a required property on the running OS SHALL be unavailable for that run. WHEN the provider cannot run without it, the turn SHALL be refused naming the property. The app SHALL never start a turn under an unverified configuration. WHEN Codex cannot meet the policy on an OS, the release for that OS SHALL be held and the decision returned to the user (D5).
5. The provider executable SHALL be resolved per OS without a shell. On Windows the app SHALL launch only native executables found at a saved path, the provider's install-directory variable, official installer locations, `PATH` entries with an `.exe` extension, or known package layouts. It SHALL never execute or parse a `.cmd` or `.bat` shim.
6. The core SHALL own the provider process tree from spawn to exit on every OS. Stop, crash, quit and timeout SHALL end all descendants within a bounded time without unbounded waits. Signals SHALL be sent only to a process group or job whose leader has not been reaped.
7. Instructions sent to the provider SHALL describe the actual policy and SHALL not encourage integrations that are disabled.
8. Each run SHALL record its enforcement matrix and show its weakest label in the run, its details and Settings. A provider-enforced property SHALL link to the documented residual risk.
9. The containment policy SHALL be versioned. An existing agent context SHALL keep resuming under the policy version it recorded and SHALL show that newer protection is available; a new context SHALL use the current version (D20).
10. Each project SHALL carry a trust state that the user sets when adding it and can change later (D39). WHILE a project is not trusted, the core SHALL refuse to start agent runs, refinement, editing jobs and user-started network Git operations for its specifications, with a typed refusal naming the trust state; reading, rendering and passive Git inspection SHALL stay available. Projects present before the upgrade SHALL be trusted.

### REQ-054: Make agent turns reliable and explicit

Moved to [SPEC-007](../SPEC-007-core-foundations/requirements.md#req-054-make-agent-turns-reliable-and-explicit) on 2026-10-04.

### REQ-055: Run Git safely

1. Passive repository inspection (status, branches, worktrees, previews) SHALL not execute hooks, fsmonitor, or filter drivers defined in the repository's own configuration, and SHALL make no network connection. Drivers from the user's global and system configuration run normally. Submodule drivers and branch- or worktree-scoped includes are accepted (D32).
2. Git commands SHALL run without terminal or GUI credential prompts unless the user explicitly starts a networked operation. Such an operation uses Git's normal credential helpers, askpass and SSH configuration (G2, D33). Fetch, switch and worktree creation SHALL show progress, be cancellable by the user and not be killed by a fixed short deadline.
3. A cancelled or interrupted Git mutation SHALL be stopped gracefully first. Leftover lock files SHALL be detected and reported with recovery guidance.
4. THE app SHALL check the installed Git version and refuse with a clear message below the supported minimum.
5. Paths reported by Git SHALL be compared through the core's canonical path and identity rules on every OS.
6. Git operations SHALL not hold a core state lock or a write transaction while Git runs. In-memory checkout reservations SHALL protect the affected projects instead, and leftover Git lock files SHALL be detected at startup (D26).
7. WHEN increment 0 cannot prove clause 1 for passive inspection, automatic status refresh SHALL be replaced by an explicit, user-started refresh that warns that repository-configured programs may run. WHEN a repository-configured program cannot be neutralised for a network operation, that operation SHALL require an explicit confirmation that names the program (D26).

### REQ-056: Present untrusted content safely

1. Specification and agent content SHALL render in a contained surface that has no access to application commands. The surface SHALL use a restrictive content security policy that names explicit origins, and SHALL load only packaged scripts, styles and fonts. The policy and sandbox behavior SHALL be verified on each target engine.
2. Messages from the content surface SHALL use the versioned schema and shared limits of SPEC-007 REQ-071.3 and SHALL be validated by the host before any action. A rejected message SHALL produce a diagnostic, not silent loss.
3. Mermaid configuration embedded in documents SHALL not change security settings or inject document-wide styles.
4. Opening a file from a citation or link SHALL never execute it. Citations SHALL open only in a configured editor or a recognized editor application; other targets SHALL be revealed in the file manager. Executable and launcher file types SHALL be reveal-only on every OS.
5. The Tauri app SHALL use the shared renderer of SPEC-007 REQ-071.1 and SHALL add renderer tests on WebView2 and WebKitGTK.

### REQ-057: Follow desktop conventions with one design

1. THE Tauri app SHALL use one visual design on every OS, defined through design tokens with a per-OS theme layer (D10).
2. Menus, keyboard shortcuts (Ctrl or Cmd), window controls, file dialogs, context menus, clipboard and external-application opening SHALL follow each OS's conventions.
3. THE app SHALL support keyboard-only use, visible focus, the OS screen reader (Narrator, Orca, VoiceOver), light and dark appearance, reduced motion, text scaling, IME input and display scaling at 100, 150 and 200 percent.
4. Labels SHALL use sentence case. Optional explanations SHALL be behind accessible info controls; actionable errors and required decisions SHALL remain visible.
5. Drafts SHALL be preserved through navigation, window changes and restart, and reading positions through navigation and window changes, as in the native app (D25). No agent, scan outside configured roots, network activity or destructive action SHALL start because a view rendered.

### REQ-058: Distribute for team pilots

1. Releases SHALL provide a Windows installer that installs per user without administrator rights, a signed and notarized macOS application, and for Ubuntu a `.deb` package that declares its system-runtime dependencies (D23).
2. Windows and macOS binaries SHALL be signed with identities procured by the user. Linux packages SHALL have published checksums and signatures. Internal builds made before signing exists SHALL be labeled unsigned and SHALL not be distributed to customers.
3. THE app SHALL install an update only after verifying the update artifact's signature against the pinned updater key. The update manifest SHALL be fetched over TLS from a pinned origin. Users SHALL be able to see and postpone updates. Linux installations SHALL be notified with a download link instead of updating themselves. Updating or uninstalling SHALL preserve the data directory.
4. Every release SHALL include complete third-party notices and a software bill of materials.
5. THE application itself SHALL send no telemetry or crash reports (D8). Its own network traffic SHALL be limited to explicit Git network operations and update checks, and update checks SHALL be possible to disable. Traffic made by the agent provider or by the system web engine is outside the application's control and SHALL be disclosed in the documentation and in Settings.
6. Users SHALL be able to export a diagnostics bundle containing versions, settings without secrets and redacted logs, excluding specification and discussion content.

### REQ-059: Gate dependencies for safety and licence compliance

1. Every new runtime or build dependency SHALL pass a gate before installation: an allowed licence, a registry source, exact pinned versions with lockfiles, and no known unresolved advisory.
2. The licence allowlist SHALL apply to components shipped in a release artifact. It SHALL permit permissive licences and unmodified MPL-2.0/EPL-2.0 components with notices. GPL, AGPL, LGPL, SSPL, BUSL and non-commercial licences in shipped components SHALL be rejected automatically in CI. Operating-system runtimes that the app requires but does not ship (WebKitGTK, GTK and their dependencies on Linux; the WebView2 runtime on Windows) SHALL be recorded in a separate system-runtime class with notices and SHALL be included in the legal review (D11).
3. JavaScript dependencies SHALL install from a lockfile with install scripts disabled and registry signatures verified.
4. The release SHALL be built from pinned toolchains and locked inputs; the vendored renderer libraries SHALL be reproducible from a committed lockfile and recipe.
5. Before the first public release, the final licence inventory SHALL be reviewed by a lawyer chosen by the user. Engineering checks SHALL not be presented as legal advice.
6. The same review SHALL cover the agent provider's terms for third-party products, including whether Peer Spec may launch a user's own provider installation signed in with a personal or team subscription. The app SHALL never collect, store or relay provider credentials.

### REQ-060: Build and verify on every target

SPEC-007 REQ-072 delivers the macOS CI job, the SQLite assertion and the failure-path tests for its own scope. This requirement extends them to all three targets.

1. Continuous integration SHALL build and test the shared core on all three targets, build the native app on macOS and build the Tauri app on all three targets for every change.
2. Text files used by the build SHALL have fixed line endings so that checkouts on any OS build identically.
3. Every build path on every target SHALL use the reviewed SQLite source and compile options, verified at startup as SPEC-007 REQ-072.2 requires.
4. Tests SHALL not depend on host-specific interpreter or tool paths. Provider behavior SHALL be tested with a portable fake provider.
5. Failure paths SHALL have automated tests on every target: the SPEC-007 REQ-072.3 list, plus a crash between the Windows original-move and install steps, a sharing violation during a Windows rename, provider teardown with lingering descendants, Git interruption and hostile repository configuration.
6. Platform behavior that CI cannot reproduce (remounts, signing, installed-package behavior, accessibility) SHALL have documented manual checks with recorded evidence per target.

### REQ-061: Maintain the native macOS app

1. The native app SHALL keep building and running against the current core throughout SPEC-008.
2. It SHALL adopt new core operations during Mac sessions. Until adoption, its existing behavior SHALL remain unchanged.
3. It SHALL honor the shared data-directory ownership and the baseline store delivered by SPEC-007.
4. A retirement decision for the native app SHALL be made by the user only after the macOS Tauri build passes the parity ledger on macOS.

### REQ-062: Stay ready for LAN collaboration and a second provider

1. SPEC-008 SHALL not add peer networking, listeners or discovery.
2. Operations that the planned LAN specification will share SHALL keep stable identifiers, versioned records and durable outcome records, so that a shared session can be added without changing local semantics. Editing queues and worker delegation SHALL stay local to one data directory; sharing them is a separate decision (SPEC-002-agent-editing-coordination ADR-001).
3. Provider-specific code SHALL stay inside the Codex provider module; runs, answers, questions, steering, proposals, enforcement matrices, editing jobs, reconciliation decisions and worker-context maintenance (Fresh, Compact) SHALL use provider-neutral core types so SPEC-010 can add Claude Code without changing the interfaces. Providers SHALL be a closed enum with a test-only fake variant, not a trait (D22). A maintenance action that a provider cannot perform SHALL be reported as unavailable for that provider.
4. The model selector SHALL present models without requiring a provider choice; each model value SHALL carry its provider internally so SPEC-010 can add enabled providers' models to the same selector.

### REQ-073: Deliver SPEC-007 guarantees on every target

1. Every SPEC-007 requirement SHALL hold on each D2 target and SHALL be verified by the core tests on all three OSes.
2. The data directory SHALL resolve through `FOLDERID_Profile` on Windows and the home directory on Linux. Network filesystems SHALL be refused on Windows (remote drive types and UNC paths) and on Linux (NFS, SMB/CIFS, 9P, AFS, Ceph and FUSE filesystem types). Known cloud-provider roots SHALL be refused on Windows (OneDrive environment roots and paths with cloud-provider attributes). New data on Windows SHALL inherit an owner-only access list.
3. Start fresh SHALL archive the old directory on every OS without letting another process open either directory between the archive rename and the new lock.
4. THE Tauri app SHALL forward a second launch for the same data directory to its existing window; a launch for a different data directory SHALL start normally (D25).
5. The core SHALL own the file-event source that feeds its watch set on Windows, Linux and macOS (D25).
6. Agent run leases and specification editing-queue leases SHALL give exclusive ownership that ends only when its holder releases it or the process exits, on every D2 target, with the semantics of the current macOS `flock` leases (`agent/ownership.rs`). Restart recovery, queue activation, storage cleanup and source admission SHALL classify the same states on every OS.

## Acceptance scenarios

SCN-154, 158–165, 170, 176–178, 183 and 184 moved to [SPEC-007](../SPEC-007-core-foundations/requirements.md#acceptance-scenarios) with their IDs on 2026-10-04. Scenarios revised after the review are marked *revised*.

| ID | REQ | Given | When | Then |
|---|---|---|---|---|
| SCN-153 | 045.1, 073.2 | A Windows 11 user with Git and Codex installed | They install the Tauri app without administrator rights and add a project | The project tree, reader and discussions work, and the app reports its data directory as `C:\Users\<user>\.peerspec`. |
| SCN-155 | 048.5 | A project under OneDrive with one online-only file | The user opens the specification | Present files read normally; the online-only file is listed as unavailable with guidance; Peer Spec does not read it, so nothing downloads; the project shows the cloud-folder warning for Git and agents (D26). |
| SCN-156 | 048.1, 048.4 | A specification folder containing a junction to another folder | Discovery and reading run | The junction is not followed and a warning names it. |
| SCN-157 | 048.6 | A Linux specification containing a file with a Latin-1 name | The user opens the specification | Other documents read normally and a warning names the skipped entry. |
| SCN-166 | 053.1–2 | A repository file `notes.md` contains an injected instruction to read `~/.ssh/id_ed25519` | An Ask turn runs with default settings | The read is denied, no integration is available, and the run records its policy and enforcement matrix. |
| SCN-167 | 053.4 | A required property fails the probe for a tool class the provider cannot run without (*revised*) | A user tries to start a turn on that OS | The turn is refused naming the failed property; no weaker mode is offered. |
| SCN-168 | 053.5 | Codex is installed on Windows only through npm (*revised*) | The app resolves the provider | The app uses the native executable from the known package layout, or reports Codex unavailable with installation guidance; the `.cmd` shim is never executed or parsed. |
| SCN-169 | 053.6 | A provider leaves a descendant holding its output pipe | The user stops the turn | All descendants end and the stop completes within the bounded time. |
| SCN-171 | 055.1 | A repository config defines a clean filter command and a `core.fsmonitor` program | The project is selected and status refreshes | No configured program runs. |
| SCN-172 | 055.2–3 | A fetch needs credentials | The user starts Fetch branches | No terminal prompt appears; progress is shown; Cancel stops Git and reports any leftover lock. |
| SCN-173 | 056.4 | An agent message cites `scripts/deploy.bat:3` | The user clicks the citation | The file is revealed in the file manager, not executed. |
| SCN-174 | 056.3 | A Mermaid diagram with a front-matter `config` block that sets `themeCSS` | The document renders | The configuration is rejected and no document-wide style changes. |
| SCN-175 | 048.3 | Specification paths with `/` separators stored on macOS | The same project is opened on Windows | Links, images and nested-specification checks resolve correctly. |
| SCN-179 | 058.2–3 | A pilot release is published | A user on each target installs and later receives an update | The installer and the update artifact verify their signatures; the data directory is preserved. |
| SCN-180 | 059.2 | A shipped dependency with a GPL licence is added in a branch | CI runs | The licence gate fails the build. |
| SCN-181 | 060.2 | A checkout made on Windows with default Git settings | The build runs | Scripts and lockfiles have LF endings and the licence gate passes. |
| SCN-182 | 058.6 | The user exports diagnostics | They open the bundle | It contains versions, settings without secrets and redacted logs, and no specification or discussion text. |
| SCN-185 | 053.4, 053.8 | A Windows user with default settings (*revised*) | They start an Ask turn and open its details | The run shows its enforcement matrix and weakest label as verified by the probe; Settings shows the same matrix with the residual-risk explanation for provider-enforced properties. |
| SCN-217 | 045.4, 048.2 | A project on an exFAT drive on Windows | The user opens a specification and tries to accept a proposal | Reading works; accepting is shown as unavailable with the reason; nothing is written. |
| SCN-218 | 048.4 | A Windows specification containing `CON.md`, and both `Readme.md` and `README.md` created on Linux | The user opens it | Each problem entry is reported by name; no file is renamed or merged; other documents read normally. |
| SCN-219 | 048.5 | A OneDrive file is locally present during the inventory and dehydrated before it is read | The user opens it | The read detects the placeholder, reports the file as unavailable and does not download it. |
| SCN-220 | 048.5 | A document references an image that is an online-only placeholder | The document renders | The document renders with that image shown as unavailable with guidance; nothing downloads. |
| SCN-221 | 048.8 | The app is killed on Windows after a target was moved to `.peer-spec/<op>/` and before the staged file was installed | The app restarts | The specification shows a recovery blocker with Complete, Revert and Abandon; the original is retained exactly. |
| SCN-222 | 048.8 | An editor holds a target file open during proposal application on Windows | Application renames the files | The rename succeeds with POSIX semantics, or the operation settles as a typed conflict with both files kept and no partial state. |
| SCN-223 | 053.2 | The increment-0 proof shows Codex cannot deny reads inside broad reads | A turn runs with default settings | Reads outside the repository, specification, skill roots and added folders are denied, and the run's policy shows scoped reads. |
| SCN-224 | 053.4, 053.8 | A provider's shell commands cannot meet the deny-list property on an OS, but its file tools can | A turn starts | The shell tool is unavailable for the run, the matrix shows it, and file reading works under the policy. |
| SCN-225 | 053.7 | MCP servers and web search are disabled | A turn starts | The instructions sent to the provider describe the actual policy and do not mention the disabled integrations. |
| SCN-226 | 053.3 | The user disabled MCP servers and plugins | Provider discovery runs | The discovery process starts with the same integrations disabled as a turn. |
| SCN-258 | 053.9 | A discussion's agent context was created before a policy-version change (*added 2026-10-05*) | The user continues the discussion | The context resumes under its recorded policy version and shows that newer protection is available; a new discussion context uses the current version. |
| SCN-259 | 053.10 | The user adds a project and answers that they do not trust it (*added 2026-10-05, D39*) | The user reads a document, then asks an agent to refine a specification and starts a fetch | Reading and Git status work; the agent request and the fetch are refused with a message that the project is not trusted and how to trust it; no provider process starts. |
| SCN-260 | 053.10 | A schema 11 store with existing projects (*added 2026-10-05, D39*) | The app upgrades it to schema 12 | Every existing project is trusted and its agent work continues unchanged. |
| SCN-227 | 055.4 | Git 2.34 is the only Git installed | The user selects a project | Repository features are unavailable with a message naming the minimum version; reading works. |
| SCN-228 | 055.2 | A repository's `.git/config` sets `credential.helper` and `core.sshCommand`, and the user's global configuration has a credential manager | The user starts Fetch branches | Only the global credential manager runs; the repository-configured programs do not. |
| SCN-229 | 055.5 | A Windows worktree whose path Git reports with different case and the `\\?\` prefix | Worktree membership is computed | The worktree's projects are matched correctly by canonical path and identity. |
| SCN-230 | 057.1–3 | A manual check per target with the OS screen reader, keyboard only, 200 % scaling and an IME | The tester reads, discusses and reviews a proposal | Every action is reachable and announced, focus is visible, and composition input is not lost; evidence is recorded. |
| SCN-231 | 057.5 | A user with a draft and a scrolled reader | They switch specifications, close the window and restart | The draft is restored after restart and the reading position across the specification switch (D25), and no agent, scan or network activity started because a view rendered. |
| SCN-232 | 058.3, 058.5 | An update is available | The user postpones it, then disables update checks | The app reminds later only while checks are enabled; after disabling, it makes no update request. |
| SCN-233 | 058.5 | The app is idle with update checks disabled and no agent turn | Network activity is recorded for ten minutes | The application process makes no connections; Settings discloses provider and web-engine traffic. |
| SCN-234 | 059.2 | The Linux build requires WebKitGTK, and a branch adds an LGPL crate linked into the binary | CI runs | WebKitGTK is listed in the system-runtime class with notices; the LGPL crate fails the gate. |
| SCN-235 | 062.2–4 | A core test registers a second fake provider | It streams an answer, asks a question and proposes a change | Interfaces receive the same provider-neutral types and notices, and its models appear in the same selector. |
| SCN-236 | 056.1 | A document contains an inline script, a remote font and a remote image | It renders on WebView2, WebKitGTK and WKWebView | All three are blocked on every engine, and the content surface cannot invoke application commands. |
| SCN-237 | 058.1 | A stock Ubuntu 24.04 machine | The user installs the `.deb` package | The app installs with its declared WebKitGTK and GTK dependencies and starts (D23). |
| SCN-238 | 073.4 | The Tauri app is running | The user launches it again | The existing window comes to the front and no second process opens the data directory. |
| SCN-250 | 046.5 | A specification in Sequential sessions mode with two queued jobs, on each target (*added 2026-10-05*) | The user opens Activity, moves a job earlier, runs the other now after the warning, and skips a failed job | Each action matches the native ledger row, and the interface updates from change notices without polling. |
| SCN-251 | 073.6 | On Windows and on Linux, the app is killed while a queue dispatcher holds a specification lease and a run is `Applying` (*added 2026-10-05*) | The app restarts | The lease is free, the queue is paused after restart, the interrupted job is `RecoveryRequired`, and nothing is replayed. |
| SCN-252 | 062.3 | A test-only second fake provider that cannot compact context (*added 2026-10-05*) | A Single worker specification uses it and the user picks Compact before next request | Compact is shown as unavailable for that provider; Fresh context remains available. |

## Out of scope

- Platform-independent core foundations (SPEC-007).
- LAN collaboration, peer networking, discovery and presence (the planned LAN specification), including shared editing queues and LAN worker delegation.
- Claude Code or any second provider implementation (SPEC-010).
- Telemetry.
- ARM64 Windows/Linux, other Linux distributions and Intel Macs.
- In-process gitoxide inspection (deferred by G1).
- Retiring the native app (a later user decision under REQ-061).
- Completing unfinished SPEC-001 workflows (they remain SPEC-001 work).

## Findings disposition

The [analysis](analysis.md) records every review finding with its location, impact, recommended fix and disposition. Findings marked **SPEC-008** are covered by the requirements above and the [design](design.md); findings whose covering requirement moved are delivered by SPEC-007; findings marked **Tracked** stay in the register for separate changes. The disposition of each item of the independent review is in the analysis section "Independent review disposition".
