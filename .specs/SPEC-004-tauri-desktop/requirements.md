# SPEC-004 — Tauri desktop app for Windows, Linux and macOS

Status: **Requirements established with the user in the 2026-10-04 planning interview and revised the same day after the [independent review](../REVIEW-SPEC-004-SPEC-006.md); design proposed for review; tasks pending design approval. Depends on [SPEC-007](../SPEC-007-core-foundations/requirements.md). No implementation, dependency installation or schema change is authorized by this document.**

**Revised 2026-10-05 for upstream editing coordination.** Upstream commits `ec906b1`–`a8f2823` on `origin/codex/v1` added editing modes, durable editing queues, worker delegation, conflict policies and the Activity inspector to the native app and the core ([SPEC-004-agent-editing-coordination](../SPEC-004-agent-editing-coordination/requirements.md)). Upstream also proposed two more native-app specifications. These are now parity scope and portability inputs for this specification. Upstream uses the IDs SPEC-004, SPEC-005 and SPEC-006 for other topics. Until the user decides how to renumber ([SPEC-007 Q1](../SPEC-007-core-foundations/requirements.md#open-questions-after-upstream-changes-2026-10-05)), upstream specifications are cited by folder name, and the planned LAN specification is called "the planned LAN specification".

## Outcome and scope

Teams of authors and reviewers use one Peer Spec desktop application on Windows, Linux and macOS. It is built with Tauri 2 and a React/TypeScript interface on the existing shared Rust core. It delivers the local specification workbench — projects, reading, discussions, Codex agents, reviewed proposals, repository controls and recovery — with the behavior users have in the native macOS app today. The **team pilot** requires signed installers and updates and complete third-party notices.

The platform-independent core hardening that this change originally contained is now [SPEC-007](../SPEC-007-core-foundations/requirements.md), completed first on macOS with the native app. SPEC-004 makes the core portable, delivers SPEC-007's guarantees on Windows and Linux, contains agents on every OS, and builds the Tauri app. The native SwiftUI/AppKit app remains supported in maintenance mode on the same core. The macOS Tauri build is evaluated as its possible replacement.

LAN collaboration is not part of this change; it moves to the planned LAN specification (formerly called SPEC-005). A second agent provider (Claude Code) is SPEC-006.

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| [SPEC-001](../SPEC-001-local-macos-workbench/requirements.md) | Behavioral baseline. Implemented SPEC-001 behavior is the parity target; unfinished SPEC-001 items stay SPEC-001 work, implemented once in the core and exposed in both interfaces when delivered. |
| [SPEC-002](../SPEC-002-live-macos-collaboration/requirements.md) | Superseded in platform scope by the planned LAN specification, which revises its macOS-only transport (Network.framework, Keychain, Bonjour) into a cross-platform design. Its domain rules remain review input. |
| [SPEC-003](../SPEC-003-portable-offline-collaboration/requirements.md) | SPEC-004 takes over the Windows-delivery portion of REQ-024 and adds Linux and macOS-Tauri delivery. REQ-027 and the external review bridge remain in SPEC-003. |
| Planned LAN specification (ID to be assigned; formerly "SPEC-005") | LAN collaboration for up to five participants per specification on all three platforms. SPEC-004 must not block it (REQ-062). |
| [SPEC-004-agent-editing-coordination](../SPEC-004-agent-editing-coordination/requirements.md) (upstream, implemented) | Native and core behavior delivered on 2026-10-03/04: Parallel sessions, Sequential sessions and Single worker modes per specification, the durable queue, Run now, Skip and resume, worker context, conflict policies, reconciliation turns and the Activity inspector. It is parity scope for the Tauri app (REQ-046.5), and its specification and run leases must be ported (REQ-073.6). Its ADR-001 defers LAN delegation to a separate decision. |
| [SPEC-005-macos-interface-alignment](../SPEC-005-macos-interface-alignment/requirements.md) (upstream, proposed) | Native-only: compact toolbar, menu-bar commands, a Settings sidebar and VoiceOver failure announcements. When delivered, its behaviors become parity rows that the Tauri app meets with each OS's conventions (REQ-057). |
| [SPEC-006-session-context-provider-usage](../SPEC-006-session-context-provider-usage/requirements.md) (upstream, proposed) | Codex-first context meter, Compact now and account limits. When delivered, it adds parity rows and provider-neutral usage types that the seam must carry (REQ-062.3). |
| [SPEC-006](../SPEC-006-claude-code-provider/requirements.md) | Claude Code as a second agent provider. SPEC-004 keeps a provider seam (REQ-062) and defines the enforcement matrix it uses (REQ-053). |
| [SPEC-007](../SPEC-007-core-foundations/requirements.md) | Prerequisite. Owns REQ-047, 049, 050, 051, 052, 054, 071 and 072 and the scenarios listed under them. |
| [ADR-001](../SPEC-001-local-macos-workbench/adrs/001-native-macos.md), [ADR-002](../SPEC-001-local-macos-workbench/adrs/002-reusable-rust-core.md) | ADR-002 (shared Rust core) is retained and is the basis of this change. ADR-001 continues to govern the native macOS app only; [SPEC-004 ADR-001](adrs/001-tauri-shell-in-process-core.md) governs the cross-platform app. |
| Former `.specs/electron-windows-linux/plan.md` | Deleted at the user's request on 2026-10-04 and superseded by this specification. It remains recoverable from commit `8f4b50b`. Upstream continued it on 2026-10-03/04: Electron on macOS too, `ELECTRON-REQ-001`–`014`, task E1A-01 (baseline capture and parity worklist) authorized and partly done, and `scripts/capture-electron-baseline.py`. Merging the branches therefore conflicts with the local deletion. D1 still selects Tauri; whether the upstream Electron files are retired is an open user decision ([SPEC-007 Q3](../SPEC-007-core-foundations/requirements.md#open-questions-after-upstream-changes-2026-10-05)). |

## Decisions recorded with the user — 2026-10-04

| ID | Decision |
|---|---|
| D1 | Desktop shell: Tauri 2 with a React/TypeScript interface; the Rust core runs in process through a thin Tauri application crate. Electron is a documented fallback only if the Linux WebKitGTK proof fails. |
| D2 | Targets: Windows 11 x64 (NTFS), Ubuntu 24.04 LTS x64 (ext4; GNOME on Wayland and X11), macOS 14 or later on Apple Silicon. Other targets are unsupported until added explicitly. All three are released together (confirmed after the review). |
| D3 | The native macOS app is maintenance-only. It adopts the SPEC-007 core changes in that specification's increments and later core APIs in batched Mac sessions; a CI macOS build protects it between sessions. A later decision may retire it in favor of the macOS Tauri build. |
| D4 | Application data lives in `~/.peerspec` on every OS (as Claude Code and Codex use `~/.claude` and `~/.codex`), shared by both apps on macOS, with exclusive ownership so only one app instance opens it at a time (delivered by SPEC-007 REQ-051). |
| D5 | Agents are required on every OS. One policy defines the rules everywhere: reads except a deny list of credential locations (or scoped reads under D5b), writes only to run scratch, no network for agent commands, and MCP servers, plugins/apps and web search off by default. **Second revision, 2026-10-04 (after the review):** enforcement is recorded per provider, per OS and per property in an *enforcement matrix* that the probe verifies before turns. A property is **OS-enforced** when an OS mechanism configured by the provider enforces it (Seatbelt, Landlock/seccomp/bubblewrap, a Windows sandbox token), **provider-enforced** when only the provider's own permission checks enforce it, and **unavailable** when neither does. A turn starts only when every required property of every enabled tool class is OS- or provider-enforced and passed the probe; a tool class that cannot meet a property is removed from the run, and the turn is refused if the provider cannot run without it. Runs and Settings show the matrix and each run's weakest label. Codex on Windows is OS-enforced only if its Windows sandbox passes the probe. If Codex cannot meet the policy on an OS, that OS's release decision returns to the user. This supersedes the first revision ("no OS sandbox on Windows; provider-enforced for every provider"). |
| D5b | **Pre-approved fallback.** If Codex cannot enforce a deny list inside broad reads, reads are limited to the repository, the specification, skill roots and folders the user adds, for every provider on every OS, with the deny list still applied inside them. Increment 0 then exits with this policy instead of returning to the user. |
| D6 | SPEC-004 remains Codex-only behind a provider seam. Claude Code is SPEC-006. LAN collaboration is the planned LAN specification (originally numbered SPEC-005; the number is now used upstream). |
| D7 | Team pilot release — signed installers, signed updates, notices and SBOM. The user procures the signing identities. |
| D8 | No telemetry or crash reporting. Users can export a redacted local diagnostics bundle. |
| D9 | Cloud-synced project folders (OneDrive and similar) are allowed when files are locally present; online-only placeholders are refused with guidance. |
| D10 | One visual design on every OS with each OS's conventions, built on design tokens with a per-OS theme seam so the design can diverge later. |
| D11 | New dependencies are approved only through a licence and supply-chain gate. MPL-2.0/EPL-2.0 components are tracked as replaceable. Operating-system runtimes that the app uses but does not ship (WebKitGTK and GTK on Linux, WebView2 on Windows) are allowed in a separate system-runtime class with notices, subject to the legal review. |
| D12 | Review findings that are high-severity or that the port touches are fixed in SPEC-004 or SPEC-007; others are tracked in the analysis findings register. |
| D13 | Platform-independent core foundations move to SPEC-007, which is completed before SPEC-004 starts. Existing local state is not migrated (SPEC-007 F2). |

> **Open after upstream changes, 2026-10-05.** D3 assumes the native app is maintenance-only, but upstream added native features on 2026-10-03/04 (SPEC-004-agent-editing-coordination) and proposed two more (SPEC-005-macos-interface-alignment, SPEC-006-session-context-provider-usage). Until the user confirms D3 or sets a cut-off for native feature work, every native feature delivered before the parity baseline is parity scope, and later ones are added under REQ-046.5 (Q4).

## Defaults chosen without a user decision

The user deferred these technical choices. They are the safest defaults and can be changed at design review.

| ID | Default | Reason |
|---|---|---|
| G1 | Git inspection and mutations both use a hardened Git CLI. Repository-configured programs are neutralised per invocation, and this is proven in increment 0. In-process gitoxide inspection is deferred until after the pilot. | It adds no dependency. gitoxide can also run repository filter drivers (REV-14), so it would need the same proof plus a parity proof. |
| G2 | User-started network Git operations may use credential helpers from the user's global or system Git configuration; helpers, `core.sshCommand` and `core.askPass` from the repository's own configuration never run. | Users need their normal authentication; repository-local configuration is the untrusted input. |
| G3 | On Ubuntu the `.deb` package is the primary, documented installation; the AppImage is secondary and states its FUSE 2 (`libfuse2t64`) dependency. | Stock Ubuntu 24.04 lacks FUSE 2, so the AppImage does not start there (REV-28). |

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

1. BEFORE Tauri feature work starts, the parity ledger baseline of SPEC-007 REQ-071.4 SHALL exist. SPEC-004 SHALL add Tauri evidence per target to each entry.
2. Each ledger entry SHALL reach one disposition before the team pilot: passing Tauri evidence on every target, an OS-specific equivalent with evidence, or an explicit scope change agreed by the user.
3. Unfinished SPEC-001 behavior SHALL remain marked unfinished. SPEC-004 SHALL not report it as delivered or lost.
4. THE Tauri app SHALL keep the native information hierarchy: projects and specifications on the left, the reader in the main area, discussions beside their source, compact composer controls and optional detached discussions, and the Activity inspector for editing queues.
5. Parity scope SHALL include editing coordination: the three editing modes with pending switches, queue positions and badges, reorder, revise and remove, Run now with its conflict warning, Skip and resume, paused-after-restart queues, the Single worker composer (Submit work) and worker context actions, conflict policies with reconciliation, and the quit warning for active and queued work. A native feature delivered after the parity baseline SHALL be added as a ledger row with a disposition before the team pilot.

### REQ-047: Keep one owner for each domain rule

Moved to [SPEC-007](../SPEC-007-core-foundations/requirements.md#req-047-keep-one-owner-for-each-domain-rule) on 2026-10-04.

### REQ-048: Preserve source safety on every platform

1. Every source read and write SHALL keep the existing guarantees on each target: verified persistent file identity, traversal that does not follow links at use time, exact bytes including BOM, CRLF and binary content, exclusive creation, before-state checks and journaled recovery.
2. Persistent identities SHALL use versioned per-platform formats. Existing `macos-v1` identities SHALL remain valid unchanged. On Linux the filesystem identifier SHALL come from the kernel's filesystem UUID where available, with the mount's block device as the fallback. A volume or filesystem that cannot provide persistent identity SHALL remain readable, and source writes on it SHALL be shown as unavailable with the reason (REQ-045.4).
3. Specification-relative paths SHALL use one canonical representation with `/` separators across the core, storage, renderer and interfaces. Conversion to OS paths SHALL occur only at the filesystem boundary.
4. On Windows, the core SHALL reject or report reserved device names, alternate data stream syntax, trailing dots or spaces, short-name aliases and case collisions rather than silently renaming or merging files. Symbolic links, junctions and mount points SHALL be rejected.
5. Cloud-provider files SHALL be accepted when their content is locally present. Opening a file SHALL never trigger hydration. Placeholder state SHALL be checked again at read time together with the file identity. An online-only placeholder SHALL be refused without downloading and shown per entry as unavailable with guidance to make the folder available on the device, including when a document references it as an image (D9).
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
2. Agents MAY read files the user can read except denied locations. The deny list SHALL include at least SSH and GPG keys, cloud and container credential files, Git credential stores, `.netrc`, browser profiles, OS credential stores, provider authentication files and the Peer Spec data directory outside the current run's capture. If the deny-within-broad-read proof fails for Codex, reads SHALL be limited as D5b states for every provider on every OS.
3. MCP servers, plugins/apps and web search SHALL be off by default for Ask and Agent turns. Enabling them SHALL be an explicit setting, and each run SHALL record and display which integrations were enabled. Provider discovery SHALL apply the same integration settings as turns.
4. A tool class that cannot meet a required property on the running OS SHALL be unavailable for that run. WHEN the provider cannot run without it, the turn SHALL be refused naming the property. The app SHALL never start a turn under an unverified configuration. WHEN Codex cannot meet the policy on an OS, the release for that OS SHALL be held and the decision returned to the user (D5).
5. The provider executable SHALL be resolved per OS without a shell. On Windows the app SHALL launch only native executables found at a saved path, the provider's install-directory variable, official installer locations, `PATH` entries with an `.exe` extension, or known package layouts. It SHALL never execute or parse a `.cmd` or `.bat` shim.
6. The core SHALL own the provider process tree from spawn to exit on every OS. Stop, crash, quit and timeout SHALL end all descendants within a bounded time without unbounded waits. Signals SHALL be sent only to a process group or job whose leader has not been reaped.
7. Instructions sent to the provider SHALL describe the actual policy and SHALL not encourage integrations that are disabled.
8. Each run SHALL record its enforcement matrix and show its weakest label in the run, its details and Settings. A provider-enforced property SHALL link to the documented residual risk.

### REQ-054: Make agent turns reliable and explicit

Moved to [SPEC-007](../SPEC-007-core-foundations/requirements.md#req-054-make-agent-turns-reliable-and-explicit) on 2026-10-04.

### REQ-055: Run Git safely

1. Passive repository inspection (status, branches, worktrees, previews) SHALL not execute programs configured by the repository, such as filter, textconv and merge drivers, hooks, fsmonitor, credential helpers, askpass programs or SSH commands.
2. Git commands SHALL run without terminal or GUI credential prompts unless the user explicitly starts a networked operation. Such an operation MAY use credential helpers from the user's global or system Git configuration; programs configured only in the repository's own configuration SHALL not run (G2). Fetch, switch and worktree creation SHALL show progress, be cancellable by the user and not be killed by a fixed short deadline.
3. A cancelled or interrupted Git mutation SHALL be stopped gracefully first. Leftover lock files SHALL be detected and reported with recovery guidance.
4. THE app SHALL check the installed Git version and refuse with a clear message below the supported minimum.
5. Paths reported by Git SHALL be compared through the core's canonical path and identity rules on every OS.
6. Git operations SHALL not hold a core state lock or a write transaction while Git runs. Durable reservations SHALL protect the affected projects instead.
7. WHEN increment 0 cannot prove clause 1 for passive inspection, automatic status refresh SHALL be replaced by an explicit, user-started refresh that warns that repository-configured programs may run.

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
5. Drafts and reading positions SHALL be preserved through navigation, window changes and restart as in the native app. No agent, scan outside configured roots, network activity or destructive action SHALL start because a view rendered.

### REQ-058: Distribute for team pilots

1. Releases SHALL provide a Windows installer that installs per user without administrator rights, a signed and notarized macOS application, and for Ubuntu a `.deb` package as the primary installation and an AppImage whose FUSE 2 dependency is documented (G3).
2. Windows and macOS binaries SHALL be signed with identities procured by the user. Linux packages SHALL have published checksums and signatures. Internal builds made before signing exists SHALL be labeled unsigned and SHALL not be distributed to customers.
3. THE app SHALL install an update only after verifying the update artifact's signature against the pinned updater key. The update manifest SHALL be fetched over TLS from a pinned origin. Users SHALL be able to see and postpone updates. `.deb` installations SHALL be notified with a download link instead of updating themselves. Updating or uninstalling SHALL preserve the data directory.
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

1. The native app SHALL keep building and running against the current core throughout SPEC-004.
2. It SHALL adopt new core operations during Mac sessions. Until adoption, its existing behavior SHALL remain unchanged.
3. It SHALL honor the shared data-directory ownership and the baseline store delivered by SPEC-007.
4. A retirement decision for the native app SHALL be made by the user only after the macOS Tauri build passes the parity ledger on macOS.

### REQ-062: Stay ready for LAN collaboration and a second provider

1. SPEC-004 SHALL not add peer networking, listeners or discovery.
2. Operations that the planned LAN specification will share SHALL keep stable identifiers, versioned records and durable outcome records, so that a shared session can be added without changing local semantics. Editing queues and worker delegation SHALL stay local to one data directory; sharing them is a separate decision (SPEC-004-agent-editing-coordination ADR-001).
3. Provider-specific code SHALL stay inside the Codex provider module; runs, answers, questions, steering, proposals, enforcement matrices, editing jobs, reconciliation decisions and worker-context maintenance (Fresh, Compact) SHALL use provider-neutral core types so SPEC-006 can add Claude Code without changing the interfaces. A maintenance action that a provider cannot perform SHALL be reported as unavailable for that provider.
4. The model selector SHALL present models without requiring a provider choice; each model value SHALL carry its provider internally so SPEC-006 can add enabled providers' models to the same selector.

### REQ-073: Deliver SPEC-007 guarantees on every target

1. Every SPEC-007 requirement SHALL hold on each D2 target and SHALL be verified by the core tests on all three OSes.
2. The data directory SHALL resolve through `FOLDERID_Profile` on Windows and the home directory on Linux. Network filesystems SHALL be refused on Windows (remote drive types and UNC paths) and on Linux (NFS, SMB/CIFS, 9P, AFS, Ceph and FUSE filesystem types). Known cloud-provider roots SHALL be refused on Windows (OneDrive environment roots and paths with cloud-provider attributes). New data on Windows SHALL inherit an owner-only access list.
3. Start fresh SHALL archive the old directory on every OS without letting another process open either directory between the archive rename and the new lock.
4. THE Tauri app SHALL forward a second launch to its existing window.
5. The core watch set SHALL receive file events from an in-core event source on Windows and Linux.
6. Agent run leases and specification editing-queue leases SHALL give exclusive ownership that ends only when its holder releases it or the process exits, on every D2 target, with the semantics of the current macOS `flock` leases (`agent/ownership.rs`). Restart recovery, queue activation, storage cleanup and source admission SHALL classify the same states on every OS.

## Acceptance scenarios

SCN-154, 158–165, 170, 176–178, 183 and 184 moved to [SPEC-007](../SPEC-007-core-foundations/requirements.md#acceptance-scenarios) with their IDs on 2026-10-04. Scenarios revised after the review are marked *revised*.

| ID | REQ | Given | When | Then |
|---|---|---|---|---|
| SCN-153 | 045.1, 073.2 | A Windows 11 user with Git and Codex installed | They install the Tauri app without administrator rights and add a project | The project tree, reader and discussions work, and the app reports its data directory as `C:\Users\<user>\.peerspec`. |
| SCN-155 | 048.5 | A project under OneDrive with one online-only file | The user opens the specification | Present files read normally; the online-only file is listed as unavailable with guidance; nothing downloads. |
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
| SCN-227 | 055.4 | Git 2.34 is the only Git installed | The user selects a project | Repository features are unavailable with a message naming the minimum version; reading works. |
| SCN-228 | 055.2 | A repository's `.git/config` sets `credential.helper` and `core.sshCommand`, and the user's global configuration has a credential manager | The user starts Fetch branches | Only the global credential manager runs; the repository-configured programs do not. |
| SCN-229 | 055.5 | A Windows worktree whose path Git reports with different case and the `\\?\` prefix | Worktree membership is computed | The worktree's projects are matched correctly by canonical path and identity. |
| SCN-230 | 057.1–3 | A manual check per target with the OS screen reader, keyboard only, 200 % scaling and an IME | The tester reads, discusses and reviews a proposal | Every action is reachable and announced, focus is visible, and composition input is not lost; evidence is recorded. |
| SCN-231 | 057.5 | A user with a draft and a scrolled reader | They switch specifications, close the window and restart | The draft and reading position are restored, and no agent, scan or network activity started because a view rendered. |
| SCN-232 | 058.3, 058.5 | An update is available | The user postpones it, then disables update checks | The app reminds later only while checks are enabled; after disabling, it makes no update request. |
| SCN-233 | 058.5 | The app is idle with update checks disabled and no agent turn | Network activity is recorded for ten minutes | The application process makes no connections; Settings discloses provider and web-engine traffic. |
| SCN-234 | 059.2 | The Linux build requires WebKitGTK, and a branch adds an LGPL crate linked into the binary | CI runs | WebKitGTK is listed in the system-runtime class with notices; the LGPL crate fails the gate. |
| SCN-235 | 062.2–4 | A core test registers a second fake provider | It streams an answer, asks a question and proposes a change | Interfaces receive the same provider-neutral types and notices, and its models appear in the same selector. |
| SCN-236 | 056.1 | A document contains an inline script, a remote font and a remote image | It renders on WebView2, WebKitGTK and WKWebView | All three are blocked on every engine, and the content surface cannot invoke application commands. |
| SCN-237 | 058.1 | A stock Ubuntu 24.04 machine | The user installs the `.deb` package | The app installs and starts; the documentation states the AppImage's FUSE 2 dependency. |
| SCN-238 | 073.4 | The Tauri app is running | The user launches it again | The existing window comes to the front and no second process opens the data directory. |
| SCN-250 | 046.5 | A specification in Sequential sessions mode with two queued jobs, on each target (*added 2026-10-05*) | The user opens Activity, moves a job earlier, runs the other now after the warning, and skips a failed job | Each action matches the native ledger row, and the interface updates from change notices without polling. |
| SCN-251 | 073.6 | On Windows and on Linux, the app is killed while a queue dispatcher holds a specification lease and a run is `Applying` (*added 2026-10-05*) | The app restarts | The lease is free, the queue is paused after restart, the interrupted job is `RecoveryRequired`, and nothing is replayed. |
| SCN-252 | 062.3 | A test-only second fake provider that cannot compact context (*added 2026-10-05*) | A Single worker specification uses it and the user picks Compact before next request | Compact is shown as unavailable for that provider; Fresh context remains available. |

## Out of scope

- Platform-independent core foundations (SPEC-007).
- LAN collaboration, peer networking, discovery and presence (the planned LAN specification), including shared editing queues and LAN worker delegation.
- Claude Code or any second provider implementation (SPEC-006).
- Telemetry.
- ARM64 Windows/Linux, other Linux distributions and Intel Macs.
- In-process gitoxide inspection (deferred by G1).
- Retiring the native app (a later user decision under REQ-061).
- Completing unfinished SPEC-001 workflows (they remain SPEC-001 work).

## Findings disposition

The [analysis](analysis.md) records every review finding with its location, impact, recommended fix and disposition. Findings marked **SPEC-004** are covered by the requirements above and the [design](design.md); findings whose covering requirement moved are delivered by SPEC-007; findings marked **Tracked** stay in the register for separate changes. The disposition of each item of the independent review is in the analysis section "Independent review disposition".
