# Electron desktop app plan for Windows, Linux and macOS

Status: **Proposed plan, 2026-10-02; scope clarified 2026-10-03. No product implementation or dependency installation performed.**

Build a new installable Electron desktop application for Windows, Linux and macOS alongside the existing Swift macOS application, backed by the same Rust core. One Electron codebase produces packages for all three operating systems. **V1 delivers both the local workbench and LAN collaboration across the complete supported client matrix**, including **macOS-to-macOS, macOS-to-Windows and Windows-to-Windows**. Provide the same features and similar workflows using modern UI components.

**Platform allocation: retain SwiftUI/AppKit for macOS and also support macOS in the shared Electron codebase with Windows and Linux; one Rust core for all three operating systems.** Swift and UniFFI remain supported product components. Linux and Electron macOS are Phase 1 acceptance targets. The new app runs locally as an installed desktop application with its own windows, OS integration and bundled backend. Platform differences use focused interfaces in their owning Rust modules, with macOS regression gates for shared-core changes.

This document is the entry point, architecture model and delivery plan for adding the Electron application. Read the delivery outline, target architecture, feature inventory and Phase 1 gate first. Embedded diagrams are the diagram sources. The dependency register governs their relationships. Platform proofs and unresolved decisions are identified below; proposed library choices are not approved dependency additions.

The [V1 requirements](requirements.md) establish these immediate platform, collaboration and core-ownership contracts. The [task checklist](tasks.md) breaks them into owned work with dependencies and acceptance evidence. The existing directory name is retained; it does not exclude Electron macOS support.

**V1 release boundary:** the existing Phase 1 labels describe local foundation increments and Phase 2 labels describe LAN increments within the same V1. Both are required for V1 completion. Establish all client pairings at requirements/protocol design time and test them from the first communication proofs. Local packages are internal foundation/pilot builds until the V1 collaboration gates pass. Communication work can integrate once its required core/adapter/reader/discussion boundaries are proven, while remaining local UI/package work continues. Phase 3 platform expansion and Phase 4 offline editing/external review remain subsequent scope.

## Delivery outline

| Phase | Outcome | Completion boundary |
|---|---|---|
| **1. V1 local foundation** | Installable Windows, Linux and macOS applications, one React UI, the existing Rust core, current feature parity, and the local source/history foundations required by collaboration | Internal foundation gate: local workflows pass on each OS; source, persistence, IPC and recovery proofs pass; Swift macOS remains working |
| **2. V1 LAN collaboration** | Electron Windows/Linux/macOS and Swift macOS participants share discussions, proposals, verified revisions and presence; each keeps their own agent | All same-platform/cross-platform pairings from the first communication proofs; V1 release includes macOS↔macOS, macOS↔Windows, Windows↔Windows and the one-host/four-guest privacy/recovery/performance scope |
| **3. Broaden supported desktop targets** | Additional Linux distributions/desktops, package formats and architectures where needed; retain the two presentation implementations | Actual package, accessibility, provider and interoperability evidence for each added target |
| **4. Offline contributions and external review bridge** | Editable private offline branches, reviewed reconciliation, and the separately enabled external Codex review connection | Existing SPEC-003 behavior implemented without weakening host authority or checked source application |

Phase 3 is not a prerequisite for Phase 2 or Phase 4. The existing Swift application is both a maintained product and a behavioral reference. Electron builds on any OS do not require Swift or its UniFFI generator; Swift macOS builds do not require Electron or Node. Shared-core changes require relevant checks for both adapters and the affected installed shells.

## Decisions and relationship to existing specifications

**User-selected direction:** add one Electron app for Windows/Linux and also macOS alongside the retained Swift macOS app; reuse the same Rust core; preserve features and a similar UI. The 2026-10-03 clarifications require the complete same-platform/cross-platform LAN matrix in V1, explicitly macOS-to-macOS, macOS-to-Windows and Windows-to-Windows; shared communication logic in Rust; preservation of working macOS behavior; and clear core interfaces where platform behavior differs. Windows portability remains an early engineering priority; macOS LAN paths are required from the first protocol proofs.

**Recommended implementation choices:** React/TypeScript; a packaged Rust backend executable; private typed IPC; local NTFS, ext4 and the existing APFS baseline as initial source filesystems; Windows 11 x64, Ubuntu 24.04 LTS x64 and macOS 14+ Apple Silicon as initial release baselines. These are proposed engineering baselines, not claims of tested Electron support. Prove a compatible Electron/runtime minimum for macOS in 1A rather than assuming the Swift app's minimum is sufficient.

The existing documents describe a different platform sequence. Their domain rules and Swift macOS direction remain valid, but their Electron and collaboration allocation must be reconciled before Electron implementation:

| Existing document | Retain | Alignment for the new Electron app |
|---|---|---|
| [SPEC-001 requirements](../SPEC-001-local-macos-workbench/requirements.md), [design](../SPEC-001-local-macos-workbench/design.md), [tasks](../SPEC-001-local-macos-workbench/tasks.md) | Swift macOS application and local catalog, reading, conversations, source safety, agents, review, history and recovery behavior | Link an Electron parity specification for Windows/Linux/macOS; preserve the Swift presentation mandate and its evidence, and distinguish the additional Electron macOS shell |
| [SPEC-002 design](../SPEC-002-live-macos-collaboration/design.md), [protocol](../SPEC-002-live-macos-collaboration/protocol.md), [tasks](../SPEC-002-live-macos-collaboration/tasks.md) | Host-ordered review, optional capability, manual secure admission, private/public boundaries, durable replicas, personal agents, presence and failure semantics | Replace the mandatory Network.framework/Swift transport and Keychain-only proof with portable Rust transport and proven OS-specific secret/fence storage; include Windows-to-Windows and every supported Electron/Swift pairing |
| [SPEC-003 requirements](../SPEC-003-portable-offline-collaboration/requirements.md) and [design](../SPEC-003-portable-offline-collaboration/design.md) | Offline R/L/H reconciliation and the restricted external review bridge | Move Windows delivery into Phase 1, add Linux and Electron macOS there, and remove the future Windows-native/WinUI stack-selection prerequisite |
| [Project instructions](../../AGENTS.md) and [README](../../README.md) | Rust ownership, Swift macOS rules, source invariants, dependency approval, reviewable increments, validation and retained state | Add separate Electron build/UI guidance for all three OSes and shared-core/macOS regression checks when the specification is adopted |

Do not renumber existing requirement/scenario IDs or mark old milestones complete merely because their presentation changes. Record a mapping from each retained behavior to its Electron acceptance case. Existing edits to these documents are preserved by this planning change.

## Shared core reuse and new platform work

The reusable engine exists: [`peer-spec-core::Workbench`](../../crates/peer-spec-core/src/lib.rs) owns serialized state and agent runtime; [`peer-spec-ffi`](../../crates/peer-spec-ffi/src/lib.rs) wraps that core for Swift. Reuse the core directly from the new executable rather than wrapping the Swift binding or duplicating workbench behavior in TypeScript.

The current implementation is not yet portable merely because it is Rust:

| Evidence in the current checkout | Work required for the new app |
|---|---|
| [`files/identity.rs`](../../crates/peer-spec-core/src/files/identity.rs) encodes `macos-v1` identities and calls Darwin `fgetattrlist` | Add explicit platform identity formats and verified Windows/Linux implementations; retain existing macOS identities |
| [`files.rs`](../../crates/peer-spec-core/src/files.rs), [`review/source_changes.rs`](../../crates/peer-spec-core/src/review/source_changes.rs), [`creation.rs`](../../crates/peer-spec-core/src/creation.rs) use descriptor-relative Unix filesystem operations | Preserve no-follow traversal, identity checking, exclusive creation, source journals and race resistance using each OS's real primitives |
| [`storage/settings.rs`](../../crates/peer-spec-core/src/storage/settings.rs) uses Unix permissions and directory sync; [`storage_maintenance.rs`](../../crates/peer-spec-core/src/storage_maintenance.rs) also uses Unix file access | Prove ACL/mode, atomic replacement, durability and checked cleanup behavior on all Electron targets while retaining current macOS formats |
| [`agent/transport/process.rs`](../../crates/peer-spec-core/src/agent/transport/process.rs) owns Unix process groups/signals; [`agent/policy.rs`](../../crates/peer-spec-core/src/agent/policy.rs) explicitly rejects non-macOS profiles | Implement and prove Windows process-tree ownership and separate Windows/Linux provider policies; a successful process spawn is insufficient |
| [`repository/process.rs`](../../crates/peer-spec-core/src/repository/process.rs) selects `/usr/bin/git` and `/dev/null` | Resolve a verified platform Git executable and hook-disable mechanism without shell interpolation or inherited Git redirection |
| [`ProjectWatchSet.swift`](../../macOS/PeerSpecApp/App/ProjectWatchSet.swift) supplies FSEvents observation | Add Rust-owned Windows/Linux/macOS watchers for Electron; preserve the functioning Swift/FSEvents adapter and shared discovery/generation rules |
| [`WorkbenchView.swift`](../../macOS/PeerSpecApp/Features/Projects/WorkbenchView.swift) composes the sidebar, reader, discussion and toolbar workflows | Build corresponding React surfaces using the existing workflows and state transitions as the behavioral reference |
| [`renderer.js`](../../macOS/PeerSpecApp/Features/Reader/Resources/Renderer/renderer.js) already implements presentation behavior but calls `window.webkit.messageHandlers` | Reuse portable rendering/source-map behavior with separate WebKit and Electron host adapters; verify both engines |
| [`storage.rs`](../../crates/peer-spec-core/src/storage.rs) currently declares schema 8 and accepts schema 7 for upgrade | Establish the supported schema and upgrade baseline from current code; older design text about schema versions is not the storage contract |
| [`scripts/test-core.sh`](../../scripts/test-core.sh) forces `aarch64-apple-darwin`; [`compile-sqlite.sh`](../../scripts/compile-sqlite.sh) uses Apple ARM flags | Add target-aware builds/tests and preserve the pinned SQLite source, safety flags and resource manifests |

The README and v1 checklist still identify incomplete end-to-end agent, direct iteration, Keep/Undo and broader history work. Treat those as unfinished product work and verify the underlying behavior separately from building the new screens. Phase 1 explicitly finishes the local primitives needed by the planned Phase 2 authoring workflow.

## Target architecture

For Electron on Windows/Linux/macOS, use **Electron main + sandboxed React renderer + one packaged Rust backend process per data directory**. The backend links `peer-spec-core`. The maintained Swift macOS app continues to link that same core in process through UniFFI. Both adapters expose core-owned behavior; neither owns a fork of the domain rules. Electron macOS reuses the existing Darwin source identity and provider policy implementations through this backend, with separate bundle/lifecycle proofs.

| Owner | Responsibilities |
|---|---|
| React renderer | Workbench layout, accessible controls, selection, focus, transient presentation state, content display and drafts in flight |
| Narrow preload bridge | Named application methods and bounded subscriptions; no raw Electron/Node API exposure |
| Electron main | Window/menu/dialog lifecycle, desktop integrations, trusted resource serving, IPC admission and backend supervision |
| Rust backend adapter | Decode/validate versioned local commands, call the core, manage subscriptions/cancellation and encode results/events |
| Existing Rust core | Domain validation, catalogs, source authority, proposals, conversations, durable drafts, history, settings, repository operations, provider processes and recovery |
| Rust platform modules | Actual file identities/handles, checked source I/O, watchers, process ownership and platform policy enforcement |
| Rust collaboration modules in `peer-spec-core`, V1 | All peer communication: TLS/connection lifecycle, codec/framing/validation, admission, discovery, roles, event ordering, receipts/retries/reconnect, transfer, replicas, publication and presence; call existing core owners for domain decisions |
| SwiftUI/AppKit and UniFFI, macOS | Retained native presentation/platform integration and generated adapter to the same core; expose collaboration through native controls in Phase 2 |

This remains one application domain with modules. The renderer, backend adapter and collaboration transport are not separate bounded contexts with independent business rules. There is one logical local store per installation; Phase 2 adds private and replicated record groups, not database replication or a second source writer.

The same Rust collaboration runtime is compiled into the Electron backend on every OS and into the Swift app through UniFFI. Keep sockets, peer framing/codecs, authentication, synchronization, retry/outcome logic and session state in `peer-spec-core`, with focused Rust-owned OS bindings where needed. Electron main/preload and Swift only forward typed actions, snapshots/events and cancellation and present OS/UI effects. The desktop adapter translates local process IPC; it has no second peer implementation. No JavaScript or Swift networking/session fork is required for a new client pairing.

### Platform boundaries and macOS regression contract

Keep shared domain decisions above focused, typed platform interfaces in the modules that own each effect. Use traits where substitution or multiple implementations need them; concrete platform modules and enums are sufficient elsewhere. Choose the implementation at composition/build boundaries rather than scattering OS branches through domain workflows. Do not add a universal platform service or duplicate review/storage rules.

| Owning module / interface responsibility | Platform-specific behavior | Shared contract |
|---|---|---|
| `files` / identity and verified source access | Darwin descriptors, Windows handles/reparse rules, Linux descriptors/filesystem identity | Persistent identity, held authority, exact bytes, no-follow traversal and explicit unsupported capability |
| `storage` / durable settings and ownership | Permissions/ACLs, atomic replacement, sync and process locking | Preserve formats, one data-root owner, acknowledged durability and checked cleanup |
| `agent` and `repository` / owned processes and execution policy | Job Objects, process groups/parent lifetime, executable discovery, provider sandbox and Git settings | Owned descendants, bounded cancellation/output, explicit permissions and no shell interpolation |
| `projects` / watch subscriptions | Windows/Linux observation and macOS observation for the Electron backend; retained Swift FSEvents integration | Scoped roots, generation fencing and verified rescans after loss |
| Phase 2 security / protected state | Windows store, Linux keyring and macOS Keychain | Secret confinement, independent authority fence, explicit unavailable/rollback refusal |

Each interface has shared behavioral contract cases plus real OS cases for its different guarantees. Preserve `macos-v1` identities, current macOS source/provider behavior, supported state upgrades and generated Swift contracts. Unsupported capabilities return a typed blocker; they do not select a weaker implementation silently.

Every coherent shared-core change must pass its narrow meaningful core checks and relevant Swift/macOS regressions before completion. Regenerate changed UniFFI contracts and build the complete Swift app with `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh`; exercise affected native flows when behavior/UI changes. Keep existing build caches. Check Electron macOS separately where backend, watcher, renderer or bundle behavior differs; a Swift build alone does not prove Electron macOS. Do not postpone macOS regression verification until the final release.

### Why a Rust executable

A sidecar executable provides an explicit lifecycle and crash boundary, uses the existing native Rust core, and can be exercised without the GUI. It avoids making core availability depend on a Node native-module build. Its cost is a versioned IPC contract, process supervision and packaging one binary per target.

A NAPI-RS addon in an Electron utility process is a valid alternative if measurements later justify it; it still needs cross-process messaging and target-specific packaging. Do not maintain both bridges. WASM is unsuitable for preserving this core's filesystem, SQLite and process authority without substantial redesign. A loopback HTTP server is unnecessary for local desktop calls and must not become the LAN API by accident.

### Suggested repository layout

```text
desktop/
  src/main/                 # Electron lifecycle, OS UI, backend supervisor
  src/preload/              # Narrow renderer capabilities
  src/renderer/
    features/               # Catalog, reader, conversations, review, settings
    components/             # Shared visual controls and tokens
  src/generated/            # Rust-derived transport declarations
  tests/                    # UI flows, IPC boundary, packaged application checks
crates/
  peer-spec-core/            # Existing behavior owner; platform modules in owning areas
  peer-spec-desktop/         # New Rust executable and local transport DTOs
  peer-spec-ffi/             # Maintained generated Swift adapter
macOS/                      # Maintained SwiftUI/AppKit macOS application
scripts/                    # Reproducible target-aware build and verification entry points
```

Extract a common rendering asset package only when both shells consume it, with small WebKit and Electron host adapters. Move source definitions and regenerate outputs using build scripts; avoid copied renderer forks. Domain behavior and transport fixtures are shared; each shell owns its UI components and acceptance tests. Do not introduce a generic plugin framework, universal service container or new database abstraction.

### C4 System Context — Electron Peer Spec — target

The software system is Peer Spec, including Swift macOS and Electron Windows/Linux/macOS installations. Arrows describe user interaction or required external capabilities. LAN traffic is internal communication between installations of this system, including two Windows installations.

```mermaid
flowchart LR
  U["Person: Author or reviewer<br/>Reads, discusses and approves changes"]
  PS["Software system: Peer Spec<br/>Local specification workbench and optional LAN review"]
  A["External system: Personal agent provider<br/>Runs only for its local participant"]
  G["External system: Git tooling<br/>Performs checked repository operations"]
  U -->|"Navigates and issues explicit commands"| PS
  PS -->|"Invokes captured local agent turns over stdio"| A
  PS -->|"Invokes validated repository commands"| G
```

### C4 Container — one Electron installation and a remote peer — target

Containers describe runtime and data-store boundaries. The Rust core is compiled into the Electron backend container. A second Electron installation has the same components and its own store. A Swift macOS peer instead runs the shared Rust runtime in process through UniFFI; its native UI has no independent peer protocol implementation. The collapsed remote endpoint below represents either runtime allocation.

```mermaid
flowchart TB
  U["Person: Local participant<br/>Owns decisions and local agent"]
  subgraph PS["Software system: Peer Spec"]
    R["Container: React renderer<br/>Presents workbench and isolated content"]
    M["Container: Electron main<br/>Owns windows, OS integration and supervision"]
    B["Container: Rust backend<br/>Owns workbench rules, source writes and agents"]
    D[("Data store: SQLite and objects<br/>Retains local state and exact history")]
    F[("Data store: Selected project files<br/>Canonical local source")]
    K[("Platform store: Device secrets and authority fence<br/>Protects Phase 2 identity outside app DB")]
    P["Container: Remote Peer Spec endpoint<br/>Rust in Electron backend or Swift app owns its session"]
  end
  O["External platform: Desktop services<br/>Dialogs, menus and external applications"]
  A["External system: Local provider<br/>Runs personal agent turns"]
  G["External system: Git executable<br/>Operates on verified repositories"]
  U -->|"Navigates, composes and reviews"| R
  R -->|"Calls named commands through preload / Electron IPC"| M
  M -->|"Dispatches commands over private framed stdio"| B
  B -->|"Streams bounded results and events over stdio"| M
  M -->|"Delivers scoped presentation updates via Electron IPC"| R
  M -->|"Invokes desktop APIs after user actions"| O
  B -->|"Commits transactions and immutable objects"| D
  B -->|"Captures and applies checked source through OS handles"| F
  B -->|"Starts and owns provider lifecycle over stdio"| A
  B -->|"Executes argument-array commands through OS process APIs"| G
  B -->|"Reads and changes protected identity state through OS APIs in Phase 2"| K
  B <-->|"Exchanges authenticated commands, events, objects and presence via TLS/TCP in Phase 2"| P
```

### Dependency register

All rows are target relationships unless marked existing. The diagrams aggregate some command/event directions; this table records ownership and guarantees. Platform store adapters remain Rust-owned even when an OS requires a small native binding.

| ID | Kind and direction | Capability / mechanism | Authority and contract owner | Consistency / failure expectations | Evidence or view |
|---|---|---|---|---|---|
| D1 | Interaction: participant → renderer | Explicit workbench actions | Human intent; UI action contract | Preserve drafts/focus; rendering cannot start agents or sessions | Context/container; current workbench |
| D2 | Capability: renderer → main | Named commands through preload/Electron IPC | Main validates window, frame, payload and allowed action; Rust validates domain intent | No raw channel/file/process API; cancellation and typed errors | Container; Electron security guidance |
| D3 | Capability: main → backend | Versioned framed stdio commands | Rust transport definitions; core is authoritative | Handshake, bounded queues, operation IDs, deadline/cancellation and outcome lookup | Container/runtime 1 |
| D4 | Runtime: backend → main → renderer | Scoped result/event stream over stdio then IPC | Core owns domain versions; main owns window subscriptions | Ordered per subscription; gaps require resnapshot; stale generations ignored | Container/runtime 1 |
| D5 | Capability: backend → local store | SQLite transactions plus immutable objects | Core storage/domain owners; existing | One writer owner, durable drafts/history, verified schema/recovery | Container/runtime 1 |
| D6 | Capability: backend → source | Verified handle-based file access | Core files/review owners; existing semantics, new OS adapters | Exact bytes, no-follow traversal, journaled application, explicit uncertain outcomes | Container/runtime 1 |
| D7 | Capability: backend → provider | Personal provider app-server over stdio | Core agent owner; Windows/Linux policy implementations required | Explicit invocation, bounded output, private context and owned descendants | Context/container |
| D8 | Capability: backend → Git | Argument-array subprocess | Core repository owner; Windows/Linux executable and policy support required | Verified repository, cancellation, guarded checkout/deletion, no ambient redirection | Context/container |
| D9 | Capability: main → desktop services | Menus/dialogs/clipboard/open association/notifications | Main owns OS presentation; core grants source-related access | Explicit external opening; validated destinations and visible failures | Container |
| D10 | Capability: guest Rust runtime → host Rust runtime | Admission, authorized decisions/objects through TLS/TCP; Electron process or Swift in-process core | Host core session; separately versioned peer protocol | Current roles, host-only apply, idempotent receipts, independent local state | Container/runtime 2 |
| D11 | Runtime: host Rust runtime → guest Rust runtime | Durable events/objects; ephemeral presence on separate paths, independent of UI technology | Host event order; participant owns presence | Contiguous checkpoints, verified complete revisions, bounded catch-up; no durable presence replay | Container/runtime 2 |
| D12 | Capability: backend → platform store | Device keys and independent authority generation/fence | Core security lifecycle; OS-specific storage adapter | Missing/rolled-back/unavailable proof denies old-authority resume; app DB encryption alone is insufficient | Container; Phase 2 trust proof |
| D13 | Code dependency: desktop adapter and Swift FFI → core | Direct Rust crate calls; generated client declarations | Rust owners define operations; adapters map DTOs | No duplicated rules; generated outputs checked for drift | Table-only build relationship; not an extra runtime container |

### Local IPC and lifecycle contract

The local desktop transport and LAN protocol are separate contracts. Do not expose the desktop command dispatcher over the network.

- Launch the packaged backend by a verified application resource path with `shell: false`, private inherited pipes and an explicit data directory. No PATH lookup for the application's backend and no listener at startup.
- Handshake on transport major/minor, build identity and capabilities before opening the workbench. Bundle matching binaries; incompatible versions fail visibly without mutating state.
- Rust transport DTOs are the source of truth for generated TypeScript declarations. Prefer `ts-rs` for declarations; generation does not replace runtime validation. Rust validates all input; main checks command envelopes, limits, sender/frame identity and destinations.
- Encode UUIDs/digests canonically and 64-bit versions as decimal strings. Preserve absent versus null and UTF-8 byte offsets. Never derive source offsets from JavaScript character counts without the existing checked conversion.
- Use length-delimited frames, bounded payloads, bounded outstanding requests and backpressure. Paginate lists/history; chunk larger content and assets. Coalesce progress/geometry updates without dropping committed results. Do not introduce unbounded base64 JSON documents.
- Return domain versions, request correlation, subscription generation and explicit errors. Events update presentation; core state remains authoritative. Reconnect/reload takes a coherent snapshot and resumes or replaces its subscription without a missing interval.
- Consequential operations retain stable operation IDs and authoritative outcome records where needed. Closing a window or losing a reply does not mean an accepted source operation failed. Never blindly replay source application, posting or provider invocation.
- A renderer reload reconnects to the existing backend. A backend crash enters visible recovery, settles journals before new mutations, and does not automatically resume a provider or network session. Unacknowledged draft buffers remain in the surviving renderer with an unsaved indication; acknowledged drafts survive app restart.
- Enforce a cross-process data-directory ownership lock in Rust for both supported shells. Electron's single-instance behavior alone cannot exclude a second binary or process. Coordinate Electron detached windows through the same backend; prevent concurrent source writers across overlapping data roots. This is a shared-core invariant, not a requirement to move the Swift app out of process.
- During orderly quit, await draft acknowledgements and settle/cancel owned work with bounded waits and visible blockers. During abrupt termination, process ownership and journal recovery provide the fallback; no success is inferred from elapsed time.

### Content isolation

Package scripts, styles, fonts and Mermaid/highlighting assets locally. Use sandboxed renderers, context isolation, disabled Node integration, restricted navigation, explicit permission denial, a restrictive CSP and validated external links. Electron's [security guidance](https://www.electronjs.org/docs/latest/tutorial/security) specifically makes IPC sender validation and restricted bridge exposure part of the boundary.

Render specification/agent content in a separately sandboxed content surface with no application command bridge. Its limited messages carry selection, source generation and geometry; the trusted UI validates sender identity and payload before translating a user action. The first renderer proof must choose and demonstrate the iframe/content-surface isolation details, including inline overlay geometry and CSP behavior. Arbitrary document HTML/SVG must not become active application UI. External HTML continues to open only through the explicit external-open action.

Reuse the core's Markdown/source-span model and existing rendering behavior first. Switching to a new Markdown parser would risk changing anchors and proposal context. CodeMirror is for source presentation/search, not an alternate source-write path.

## Recommended libraries

Use a small coherent stack and add optional pieces only for an exercised need. Freeze exact compatible versions, lockfiles, licenses and supported Electron/Node/Rust toolchains in Phase 1A. Do not select versions solely because they are newest.

| Area | Recommendation | Purpose and boundary |
|---|---|---|
| Runtime and UI | Electron, React, strict TypeScript | One desktop shell and shared UI; main/preload/renderer code are separate build targets |
| Build and packaging | Vite through `electron-vite`; `electron-builder` | Fast UI iteration plus Windows NSIS, Linux packages and a macOS app/distribution package; Rust compiled separately and packaged as a resource |
| Controls and styling | shadcn/ui with one selected primitive family, Tailwind CSS, Lucide icons | Consistent menus, dialogs, tabs, tooltips and tokens; prefer the Radix-based family for the initial proof and avoid mixing implementations of the same control |
| Catalog tree | React Aria Tree, if the 1A interaction proof passes | Keyboard tree navigation, focus and accessible drag/drop; style it with the same tokens rather than adopting a second visual theme |
| Presentation state | Zustand, narrowly scoped | Selection, panel layout and transient UI state; persisted domain state/drafts still belong to Rust |
| Large lists | TanStack Virtual when measurement requires it | Catalog/discussion/history list rendering; transcript virtualization must preserve selection, find, reading position and accessibility |
| Source view | CodeMirror 6 | Read-only source/search/selection and existing language presentation; review applies Rust's exact hunk model |
| Rendering | Existing Rust parser and packaged Mermaid/highlighter | Preserve byte spans, diagrams and current discussion anchors |
| IPC declarations | `ts-rs` in the Rust desktop adapter | Generate TypeScript declarations from serialized DTOs and fail checks on generation drift |
| Rust platform support | Focused Windows API bindings and `notify` candidate | OS handles/process ownership and cross-platform observation; watchers trigger verified rescans and never authorize writes |
| Tests | Existing Rust tests, Vitest/Testing Library, Playwright Electron | Core behavior, UI behavior, and actual installed-app journeys; complement automation with native desktop/accessibility checks |
| Phase 2 networking | Tokio + rustls; evaluate one maintained mDNS library | Portable bounded TLS/TCP runtime; discovery is optional/untrusted and manual secure join must work first |

These choices are recommendations based on the project's responsibilities and primary documentation, not benchmark results. shadcn distributes editable component source, so upstream fixes become an explicit maintenance responsibility. Playwright's Electron support is documented as experimental; pin the tested combination and retain real package/manual checks. Electron Forge remains an alternative, but its Vite plugin is also documented as experimental; do not silently combine competing packaging pipelines.

Avoid introducing a second SQL implementation in Node, an ORM over core state, a web server framework, or a collaborative text editor/CRDT package. They do not solve the current review workflow and would add competing owners.

## Feature parity inventory

Phase 1A turns this inventory into an executable acceptance ledger: existing requirement/scenario, current observed behavior, baseline evidence, Rust operation, Electron surface, platform checks and completion state. Every currently functioning feature must have a disposition; no feature is dropped because it is absent from this summary.

| Feature group | Behavior to preserve | Delivery |
|---|---|---|
| Project/specification catalog | Add/open/rename/close, `.specs` and `specs`, configured locations and Tab completion, discovery limits, search, manual drag order, sorting/activity, missing-source archive and verified Locate | 1C |
| Repository workflows | Branch search/checkout, managed worktree creation/deletion, subset visibility, local-change guards, source identity and active-run guards | 1C/1E |
| Reader | Markdown/Mermaid/assets, outline, Read/Source, zoom, find, selection/copy, diagram viewport/repair entry, seamless external refresh and preserved reading position | 1C |
| External applications | Saved editor/app selection, default association, browser opening for HTML, reveal in file manager and visible launch errors | 1C; OS-specific equivalents |
| Discussions | Global/inline placement, anchored overlays/rail/overview, browser/list panel, detached windows, draft autosave, rename/delete/correct/resolve/reopen, bulk resolve, ordering/activity and find | 1D |
| Composer and transcript | Agent/Ask/Comment, refinement, model/reasoning, skills, streaming/formatted/source views, citations, questions/answers, steering, paging, copying and scroll retention | 1D |
| Agent lifecycle | Discovery/configuration, local evidence access, explicit start/stop, continuation and explicit context reset, owned descendants, private diagnostics and completion notifications | 1B/1D |
| Proposal review | Exact diff, per-file/group/block decisions where currently supported, Accept/Reject/request revision, stale-base refusal/relocation, continuation invalidation, history and reader refresh | 1E |
| Approval preferences | Explicit-review default, app preference and persisted session override, captured approval at turn start, checked automatic apply and Ask remaining read-only | 1D/1E |
| Source lifecycle | Immutable captures, application journals, recovery, direct global iterations, Keep/checked Undo, history and checked Restore | Existing behavior plus unfinished collaboration prerequisites completed in 1E |
| Settings and retained state | Provider/capability settings, storage cleanup, appearance, UI preferences, durable identities/conversations/history and graceful missing-provider operation | Throughout; verified in 1F |
| Desktop behavior | Menus/shortcuts, resize/focus, text selection, native file dialogs, accessibility, reduced motion, light/dark, IME and multiwindow consistency | Throughout; verified in 1F |

Preserve the current information hierarchy: project/spec/file tree on the left, reader in the main area, discussions alongside source, compact composer controls and optional detached discussions. Adapt Ctrl/Cmd shortcuts, window chrome, file associations, scaling and context menus to the host OS. Keep optional help in accessible popovers, sentence-case labels and actionable errors visible.

“Keep all features” covers existing implemented behavior and retained approved requirements. Unfinished v1 requirements must stay visible in the ledger. Complete the iteration/history/recovery subset needed by Phase 2 in Phase 1; identify any other unfinished requirement as pending product work rather than claiming either parity loss or completion.

## Phase 1 — Windows, Linux and macOS Electron local workbench

Each increment ends with a demonstrable vertical slice on all three Electron target operating systems. Windows may lead within an increment, but Linux and Electron macOS must pass that increment's platform gate before it is complete. Relevant Swift/macOS regressions are a gate for each shared-core change.

### 1A — Freeze the baseline and prove the difficult boundaries

1. Record the current working app/build and actual feature evidence, including uncommitted work intended for the baseline. Reconcile the specification/platform conflicts above; produce the parity ledger without resetting existing requirements or data.
2. Pin the initial target matrix: Windows 11 x64 on local NTFS; Ubuntu 24.04 LTS x64 on local ext4, with GNOME Wayland and X11 exercised; Electron macOS on the proven compatible macOS 14+ Apple Silicon/APFS baseline. Retain the Swift macOS matrix. Treat other filesystems/desktops/architectures as explicit additional targets. Windows 10, Windows/Linux ARM64, Intel macOS, network shares, cloud-synchronized roots and WSL paths need separate proof before source-write support is claimed. Decide Electron macOS's default data root and any explicit same-machine state reuse before production state is opened; never migrate or upgrade Swift state implicitly.
3. Build a packaged Electron window that calls one real Rust workbench operation through the proposed backend. Exercise a sizable document and a stream of events, cancellation, backend loss and a renderer reload. Measure startup, memory and IPC overhead against the current workload.
4. Prove Windows/Linux identity, no-follow access, checked replacement and crash recovery on disposable real filesystems; prove that Electron macOS preserves the existing Darwin guarantees through the sidecar. Existing Linux branches in a few functions do not establish portable identity or end-to-end safety.
5. Prove one real Codex Ask and one checked proposal flow on each target OS, plus stop/descendant termination and denied source writes in Ask. Verify the existing account-readable evidence policy, scratch-only tool writes, supported integrations and network policy; do not silently weaken them to make a provider run. Preserve the existing macOS policy and prove relevant core changes through its current suite.
6. Exercise the chosen tree, isolated reader, inline overlay, resizable panels, focus and detached conversation in the production Electron window configuration. Choose component/isolation details based on that result.
7. Review/pin dependencies and package licenses. Record exact tested toolchains and package contents; build from locks and cached approved inputs.

**Exit:** all three Electron OS proofs and relevant Swift regressions pass or expose a specific blocking design decision. Prove source safety and provider feasibility before broad UI implementation. No LAN listener or production peer subsystem is built in this increment.

### 1B — Make the Rust backend genuinely portable

Keep portability work in the owners that need it: `files`, `review`, `creation`, `storage`, `agent` and `repository`. Use small platform implementations with common contracts instead of scattering unchecked OS conditionals or inventing a universal platform service.

- **Core interfaces/macOS:** implement the focused contracts above, retain the current Darwin implementation and exercise it from both the Swift and Electron adapters. Preserve existing identities, settings, journals and provider permissions. Prove same-machine Swift/Electron data-root contention before allowing explicit state reuse.

- **Windows files:** investigate held-handle volume/file identifiers, reparse-point/junction rejection at each traversal component, safe sharing modes, rename/replacement behavior, case-insensitive collisions, reserved device names, alternate streams, trailing dots/spaces, long paths and UTF-16 names. Preserve ACLs and exact file bytes. Sharing violations or antivirus locks produce bounded retries only where safe, otherwise an explicit recoverable failure.
- **Linux files:** prove stable filesystem/object identity for the supported ext4 target, including rename/remount and inode reuse. Evaluate filesystem handles/generation evidence where available; do not substitute mount-local device/inode or path/content similarity for the existing persistent-identity guarantee. Use descriptor-relative no-follow operations and checked directory/file sync. Unsupported identity/filesystem capabilities must be reported explicitly.
- **Both:** preserve BOM/CRLF/binary bytes, source exclusions, exclusive creation, before-state checks, partial application evidence and recovery. No-follow path checks must remain valid at use time; canonicalizing then reopening is insufficient. Reject unsupported cross-platform names rather than silently renaming source.
- **Processes:** Windows Job Objects and Linux/macOS process groups/parent-lifetime handling must own descendants from spawn through setup failure, cancel, backend crash and exit. Job ownership is not a security sandbox. Provider confinement remains separately verified. Select executable paths without shell interpolation; adapt scratch/temp handling and permissions while preserving the Swift app's existing policy.
- **Watching:** implement scoped Windows/Linux/macOS watches in Rust for Electron; coalesce, fence stale generations and rescan on overflow/loss. Preserve the current Swift/FSEvents macOS lifecycle while sharing the core scan contract. Verify external editor atomic saves, missing-root reappearance and worktree changes without broadening scans.
- **Persistence/build:** retain SQLite durability settings and the checked-in source/version; compile for each target. Implement atomic personal-setting writes and cleanup on Windows/Linux and retain the macOS behavior. Add data-root locking, generated transport contracts and target-aware test scripts.

**Exit:** core source/discovery/draft/proposal/recovery and provider tests run on actual Windows/Linux/macOS targets; no platform test is skipped merely because it was Unix-specific. Regenerate affected UniFFI bindings, build Swift and run relevant macOS regressions for each shared-core increment. Electron macOS backend lifecycle and watchers also pass.

### 1C — Ship navigation and reading end to end

Implement the window, native menu integration, project/spec/file tree, settings for discovery, filtering, ordering, repository controls, reader/source/outline/find/zoom, safe assets, external opening and reading-position persistence. Add an Electron host adapter for shared rendering callbacks and test source/selection offset round trips with Unicode.

Use real core snapshots and files. Include empty, missing, inaccessible, partially scanned and changed-source states. Exercise keyboard navigation, project drag ordering and external save refresh in the packaged application on all three OSes.

**Exit:** a user can install, add their project, navigate/read/search specifications, use worktree controls and reopen the app with the same selection/preferences. Provider absence does not block reading.

### 1D — Ship discussions and personal agents

Implement global/inline conversations, source-attached overlays, lists/rail, detachable windows and one shared conversation identity across presentations. Preserve autosave acknowledgements, draft versions, posted-message corrections, bulk resolution, search, streaming, citations and notification navigation.

Connect provider configuration, model/reasoning and skills, clarification questions, explicit start/stop/steering, continuation/reset and prompt refinement. Preserve app/session approval settings and their captured-per-turn behavior. Implement explicit presentation state machines; source and provider decisions remain in Rust.

**Exit:** on each platform, complete comment → Ask → question/answer if requested → streamed response → follow-up → detach/reattach → restart with preserved posted history/drafts. Exercise stop, provider absence/failure, concurrent windows and lost IPC replies.

### 1E — Complete checked editing and the local foundations for collaboration

Connect proposal diff/preview, acceptance/rejection/revision, independent/coherent changes, block acceptance, stale/relocated review and proposal history. Reuse the Rust writer and journals; there is no JavaScript direct-write path.

Finish the local direct-global-iteration, Keep/checked Undo, source-history/Restore and recovery primitives required by the current Phase 2 plan. Track these as explicit completion tasks for unfinished shared-core behavior. Implement shared rules once in Rust and expose the required user flows in both Electron and the maintained Swift app. Preserve the distinction between a verified external/current source revision and a human-approved result.

Expose source references, conversation/message versions, immutable captures, operation outcomes and capability states through typed contracts. UI surfaces must not assume every future readable specification has a local project folder or every proposal has a local provider run. Define these seams with contract cases; introduce shared provenance/storage only with the corresponding Phase 2 implementation, never fake local runs or placeholder paths.

**Exit:** on all three Electron platforms and the affected Swift flows, prove exact checked apply, stale refusal, external edit during review, crash during application, retained recovery, direct iteration → Keep, direct iteration → checked Undo, and checked Restore. This removes the local source-lifecycle blockers that otherwise postpone the complete Phase 2 authoring pilot.

### 1F — Package, preserve state and establish the Phase 2 baseline

- Deliver Windows installer, Linux `.deb` plus AppImage where its sandbox/package checks pass, and a macOS Electron `.app` with the selected distribution package. Keep it distinguishable from the Swift app. Support standard-user operation; no development Rust/Node/Swift toolchain is needed on the user's machine. Git and the optional agent have explicit discovery/setup states.
- Separate core data from Electron browser caches. Retain the explicit `--data-directory` override and existing Swift `~/.peerspec` macOS state. Recommend OS-local app data for new Windows installs and an XDG data location for Linux; finalize exact names and the Electron macOS data-root policy in 1A. Never reset state silently on a new build or open/upgrade the Swift store implicitly. Explicit same-machine reuse, if selected, requires compatible identities/schema and one Rust-owned data-root lock across both shells.
- Preserve current supported schemas and add transactional, backed-up schema upgrades for new platform/transport data. An incompatible newer schema is refused without modification. Test upgrade interruption and recovery; application rollback must not open an incompatible upgraded database.
- Each installation owns its local state. New Windows/Linux installations start with their own catalog, settings and local identities. Existing macOS absolute paths and file identities cannot become Windows/Linux identities by copying the database. Any future cross-machine import/relink feature needs a separate design. The macOS application retains its existing state and upgrade path.
- Sign Windows releases and nested backend binaries; sign/notarize the Electron macOS app and nested executable for distribution without altering the Swift signing/build setup. Verify hashes and package contents. Linux distribution needs a documented integrity/signature mechanism. A clearly labeled internal unsigned or ad-hoc pilot may support development, but production signing/integrity remains a release gate.
- Prove install/upgrade/uninstall retaining user data, backend cleanup, data-root contention and restart after interruption. Manual verified package upgrades are sufficient for the first pilot; background update infrastructure can be designed separately.
- Run actual Windows scaling at representative 100/150/200% settings; Linux Wayland/X11; and macOS Retina/scaling, app menus and window conventions. Exercise file dialogs, clipboard, file associations and installed package sandbox behavior on each OS. Never resolve a Linux packaging issue by shipping `--no-sandbox`.
- Check small/large windows, long paths/names, large documents/discussion lists, light/dark, reduced motion, text selection, keyboard/IME, Windows accessibility, Linux screen-reader behavior and macOS VoiceOver. Capture startup/memory/responsiveness measurements with a declared workload; choose numeric budgets after the 1A baseline.

**Exit:** usable Windows, Linux and macOS Electron local foundation packages and a working retained Swift macOS app. This is the local half of V1 acceptance; the V1 release also requires the collaboration gates below.

### Phase 1 completion gate

All of the following must be true before declaring Phase 1 complete:

1. Windows, Linux and macOS installable packages execute the same Rust core and shared Electron UI.
2. The baseline parity ledger covers every currently functioning feature, with passing evidence or an explicitly agreed scope change; unfinished retained requirements are not mislabeled complete.
3. All three Electron platforms pass real source identity/traversal, exact bytes, checked write, settings, cleanup, crash recovery and owned-process tests through focused core platform interfaces.
4. Real personal-agent flows and their permission boundaries work on all three targets. A human-only build remains useful but does not satisfy full feature parity.
5. Global/inline/detached conversations preserve drafts, versions, focus and reading positions through navigation, reload and restart as applicable.
6. Local proposals, direct iterations, Keep/Undo, history and Restore needed by Phase 2 have passing end-to-end evidence.
7. The UI/backend boundary supports asynchronous results, event resynchronization, cancellation, unknown outcomes and one data-directory owner without duplicating domain rules.
8. Installed-app security, accessibility, package/resource integrity and upgrade checks pass on the declared matrix.
9. The Phase 2 spec has been reconciled with all Electron targets, Windows-to-Windows LAN behavior and the new boundaries; protocol/secret-storage proof work is clearly assigned. No peer network activity occurs during Phase 1 startup or view rendering.
10. The Swift macOS app continues to build and operate against the shared core, with relevant source/storage/provider/UI regression evidence and regenerated bindings where contracts changed throughout the increments. Electron macOS has separate package/backend/UI evidence; state is preserved and same-data-root contention is refused across the shells.

V1 communication proofs begin as soon as the required 1B/1C boundaries are stable; integrate each collaboration slice after its specific core/security/UI prerequisites pass. The local foundation gate and collaboration gate both must pass before V1 release. Broad Linux distribution coverage is subsequent scope. The Swift app remains supported throughout.

## Phase 2 — V1 LAN collaboration across Electron and Swift

Preserve the existing SPEC-002 behavior, including reviewed private conversation publication, host-only acceptance/restore, personal agents, direct host iteration/Keep/Undo, retained app copies and receipt recovery. Add matching collaboration surfaces to Electron and Swift. Their different UI implementations share the same collaboration authority model and Rust implementation.

Use Rust networking so Windows, Linux and macOS run the same protocol implementation. Electron reaches it through the backend adapter; Swift reaches it through regenerated UniFFI operations, snapshots and cancellable event subscriptions. Retain TLS 1.3/TCP and independent bounded control/event, object-transfer and presence paths from the current protocol. Prove the portable certificate/key and platform-store implementation before freezing the details. Discovery must never be the source of trust.

The complete LAN matrix is an immediate V1 requirement. Two independent macOS apps, a macOS and Windows app, or two Windows apps can each host or join, exchange comments/proposals/revisions and use presence directly. The acceptance matrix includes all pairings of Electron Windows, Electron Linux, Electron macOS and Swift macOS, including each same-client pairing. Exercise both host directions from the first communication proofs and initial share/join slice. Use separate machines/data roots; two windows over one backend do not prove LAN collaboration. V1 release evidence includes each client type hosting mixed guests.

| Increment | Deliverable | Gate |
|---|---|---|
| **2A. Trust and protocol proof** | Freeze wire tables/golden vectors; prove the shared Rust TLS/mTLS, invitations, roles, revocation, protected keys and authority-restore fencing; inject loss/fragmentation and test bounded traffic | Every same-/cross-client pairing in both host directions, explicitly macOS↔macOS, macOS↔Windows and Windows↔Windows, plus real OS protected-state proofs; no custom cryptography or unprotected secret fallback |
| **2B. Enable, share, join and discuss** | Off-by-default capability; explicit Share/Join; manual invitation then optional discovery; complete verified guest replica; durable global/inline comments and private drafts; Electron and Swift controls | Every matrix pair collaborates without an agent or guest project folder; disabled/restarted apps do not silently start sessions |
| **2C. Personal agents and source review** | Local agent on either machine; reviewed answer/proposal publication; host-only checked acceptance; private/public conversations; live host iteration and Keep/Undo | Proven provenance/privacy, source reservation, role and lost-outcome behavior; receiving peer messages never starts a provider |
| **2D. Presence and two-person pilot** | Named same-revision cursors, explicit Follow and full workflow continuity | Complete the full workflow for every pairing already proven in 2A/2B; reconnect, disable, unavailable host and differing WebKit/Chromium layout/zoom preserve drafts and correct anchors |
| **2E. Full history and checked copies** | Shared historical browsing, host-only Restore and optional guest project materialization | Verified copies survive offline; divergence never overwrites local files or becomes two-way upload |
| **2F. Five-person release** | One host plus four guests with bounds, privacy, failure isolation and measured latency | Electron Windows/Linux/macOS-host and Swift macOS-host matrices, same-OS and mixed guests, bulk transfer, slow/malicious peer, firewall/discovery failures and restart/restore evidence |

Current SPEC-002 P0–P6 map to 2A–2F: P0→2A; P1/P2→2B; P3→2C; P4→2D; P5→2E; P6→2F. Keep existing scenarios and latency budgets when changing platform evidence. The two-person pilot is not full Phase 2 completion.

### V1 release gate

V1 requires both the Phase 1 local foundation gate and all Phase 2 collaboration exits. Prove every supported client pairing in both host directions, full one-host/four-guest sessions with each client type hosting, current permission/privacy/source-recovery behavior and continued Swift macOS operation. In particular, macOS↔macOS and macOS↔Windows must work in the released V1. A local-only package or Windows/Linux-only collaboration pilot cannot complete this release gate.

### Foundations to carry forward from Phase 1

| Phase 1 foundation | Phase 2 use |
|---|---|
| Core-owned source reservations, journal and history | Host remains the sole canonical writer; recovery publishes the settled result once |
| Stable local IDs, immutable captures and typed byte references | Shared identities/revisions can be separate from local filesystem identities and paths |
| Versioned commands, operation IDs and known/unknown outcomes | Shared receipts and retry handling can preserve one effect after lost acknowledgements |
| Snapshot/subscription recovery and bounded progress | Host events and guest synchronization do not require a second UI state architecture |
| Multiple views over one core-owned conversation | Private/shared conversations, detached windows and publication transitions retain one presentation identity |
| Explicit capability state independent of provider setup | Collaboration enablement works without Codex and cannot be triggered by rendering |
| Portable OS boundaries and installed packages | LAN implementation starts with tested filesystem/process behavior on each supported platform |

Phase 1 does not need membership tables, invitations, discovery, outbox replay or dummy networking implementations. Those belong to real Phase 2 increments.

### Platform trust and networking constraints

Windows DPAPI/Credential Manager or appropriate key storage, Linux Secret Service/keyring integration and macOS Keychain need explicit semantics for keys **and** the independent authority-restore fence. Encryption alone does not detect an old database, and a fence copied inside the same restored app data is not independent. Prove database-only restore, interrupted security intent/finalization, locked/missing store and reinstall; define the limit for restoring the whole OS/profile. If continuity cannot be proved, retire the authority and require explicit new admissions.

Do not silently use Electron `safeStorage`'s Linux `basic_text` fallback or assume Windows same-user isolation. Its [documented platform differences](https://www.electronjs.org/docs/latest/api/safe-storage) make an explicit store policy necessary. Keep secret/key bytes out of renderers, logs, source, shared captures and exported backups.

Provide contextual Windows firewall/network-profile and Linux firewall/interface help; joining manually bypasses discovery, not reachability restrictions. Never change firewall settings just because a window opened. Exercise multiple interfaces, IPv4/IPv6, sleep/wake and discovery-disabled networks. A guest disconnect does not elect a new host or authorize offline shared writes.

### Runtime 1 — checked acceptance and backend interruption — target

This sequence uses D2–D6. The core's source journal remains authoritative across the filesystem/SQLite boundary; the UI acknowledges only a settled result.

```mermaid
sequenceDiagram
  participant R as React renderer
  participant M as Electron main
  participant B as Rust backend
  participant D as SQLite and objects
  participant F as Canonical source
  R->>M: Accept exact reviewed proposal and operation ID
  M->>B: Validated local command
  B->>D: Check versions and reserve journaled source operation
  B->>F: Verify identities and exact before-bytes, then apply
  B->>D: Settle outcome and retain exact source history
  alt Backend reply reaches UI
    B-->>M: Committed outcome and refreshed source reference
    M-->>R: Display decided proposal and refreshed document
  else Backend or connection interrupted
    M-->>R: Show recovery or unknown outcome, preserve draft
    M->>B: Reopen backend after explicit recovery handling
    B->>D: Load journal and original operation identity
    B->>F: Observe actual source without repeating the command
    B->>D: Settle known result or retain recovery blocker
    B-->>M: Original outcome or explicit unresolved state
    M-->>R: Reconcile presentation from authoritative result
  end
```

### Runtime 2 — peer proposal to one verified shared revision — target

This sequence uses D5/D6/D10/D11. Guest receipt, host source application and complete-revision activation are distinct states. Private provider context never crosses the peer connection.

```mermaid
sequenceDiagram
  participant G as Guest Rust backend
  participant H as Host Rust backend
  participant D as Host SQLite and objects
  participant F as Host canonical source
  G->>H: Publish reviewed proposal with stable operation identity over TLS
  H->>D: Validate role/evidence and commit proposal with receipt/event
  H-->>G: Publication receipt, or reconnect queries same identity
  Note over H,F: Host person reviews and explicitly accepts locally
  H->>F: Apply through existing checked source owner and journal
  H->>D: Settle source outcome and durable publication obligation
  H-->>G: Ordered revision event and authorized object references
  G->>H: Request missing bounded object chunks
  H-->>G: Send authorized chunks separately from control traffic
  Note over G: Verify complete manifest/bytes, atomically activate replica
  G-->>H: Advance contiguous verified checkpoint
```

## Phase 3 — broaden supported desktop targets

Broaden Linux support deliberately: additional supported distributions/desktops, KDE/keyring behavior and additional package formats are separate matrix entries. Add Windows/Linux ARM64 or Intel macOS only with a tested Rust/Electron/provider/installer combination. Existing Phase 1 Windows/Linux/macOS Electron package quality and Phase 2 same-platform/macOS interoperability are prerequisites already delivered, not deferred work here.

Maintain two presentation implementations with one behavior ledger, Rust core and peer protocol. Feature work changes shared rules once and provides the required Electron and Swift surfaces. Continue separate shell-specific accessibility, renderer-engine and packaging checks. Versions of the apps need not be identical forever, but negotiated protocol compatibility and core schema support must be explicit for each release.

This expansion is optional follow-on work and does not gate Phase 4. Swift remains a maintained macOS implementation, and Electron supports Windows/Linux/macOS.

## Phase 4 — editable offline work and external review

Retain SPEC-003's private base/local/host revision model (R/L/H), explicit conflict review, checked contribution publication and binary/path/case collision handling. Verified app-copy reading and private drafts already work in Phase 2; independent offline source editing remains a distinct capability.

The external Codex review bridge stays separately enabled, capture-scoped and loopback-only with short-lived authorization. It stages review results, never exposes the local desktop dispatcher or bypasses host/source acceptance. This phase does not introduce a cloud server, relay, mesh, automatic merge or remote agent execution.

## Validation, sequencing and remaining decisions

Use the existing Rust behavioral tests as the contract baseline and replace OS-specific fixtures with meaningful target equivalents. Run narrow suites during each increment; run the declared platform acceptance set before its exit. Add native Windows/Linux build runners early. A macOS cross-build, mocked IPC result or browser-only preview cannot prove an installed Windows/Linux workflow.

The V1 critical dependencies are **platform/source/provider proof → portable core/backend → proven reader/discussion and source-lifecycle contracts → integrated local and LAN acceptance**. Rust LAN protocol/trust work begins once its required core boundaries are stable and carries the whole client matrix immediately; it can progress alongside local UI/package work. Successful screenshots do not waive failed source/provider/security gates. Estimate schedule after 1A; the largest uncertainty is platform/source/provider behavior and unfinished existing macOS source lifecycle, not the number of React screens.

| Decision or proof | Recommended starting point | When it must be resolved |
|---|---|---|
| Exact supported targets | Windows 11 x64 + Ubuntu 24.04 LTS x64 + compatible macOS 14+ Apple Silicon, NTFS/ext4/APFS; Windows first within increments | 1A, before claiming platform support |
| Persistent Linux file identity | Prove an ext4 identity/handle scheme preserving current invariants without elevated normal app operation | 1A; blocks source parity if unavailable |
| Provider confinement on all Electron OSes | Native provider path with equivalent proven application permissions; explicit setup/limitations; retained Swift macOS policy | 1A; no silent unrestricted or WSL fallback |
| UI primitive/tree/content isolation combination | Listed stack with one small real-window proof | 1A, before broad UI implementation |
| Dependency versions/licenses and release signing | Exact approved lock set and declared distribution credentials/process | 1A for dependencies; 1F for release |
| Data schema/path/upgrade baseline | Current supported core state, explicit OS-local locations, Electron macOS default/reuse policy, preserved Swift state and retained override | 1A/1B before writing production state |
| Durable LAN key/authority fence across OSes | OS-protected independent state with demonstrated rollback detection and fail-closed authority invalidation | 2A before peer admission |
| Shared-core and dual-shell release discipline | Focused platform interfaces; keep Swift/UniFFI and Electron adapters on tested core contracts; share domain fixtures and maintain separate UI checks | Every coherent core increment and every later release |

Electron's larger runtime/package footprint and Chromium update cadence are accepted tradeoffs of the requested shared UI direction. Measure idle memory, startup and long-document/streaming responsiveness, bound event work and keep supported runtime/security updates part of release maintenance. Do not promise native footprint or responsiveness without evidence.

## Resources and planning evidence

Repository evidence comes from the linked working-tree files and current specifications, including ongoing local changes. Graph discovery and direct source inspection were used; coverage checks reported no recorded issues for the cited baseline files. This is a bounded planning audit, not an exhaustive code review or runtime certification. No usable project-memory index was found in this checkout.

Primary external documentation checked on 2026-10-02 informed the recommendations:

- [Electron security](https://www.electronjs.org/docs/latest/tutorial/security): renderer isolation, restricted capabilities and IPC validation.
- [electron-vite production build](https://electron-vite.org/guide/build) and [electron-builder project](https://github.com/electron-userland/electron-builder): separate build outputs and cross-platform packaging pipeline.
- [Electron Forge Vite plugin](https://www.electronforge.io/config/plugins/vite): experimental status of that alternative pipeline.
- [shadcn/ui](https://ui.shadcn.com/docs), [React Aria Tree](https://react-aria.adobe.com/Tree), [Zustand](https://zustand.docs.pmnd.rs/getting-started/introduction), [TanStack Virtual](https://tanstack.com/virtual/latest/docs/introduction) and [CodeMirror source](https://github.com/codemirror/dev): UI components, presentation state, bounded rendering and source view candidates.
- [ts-rs](https://docs.rs/ts-rs/latest/ts_rs/): Rust-derived TypeScript declarations; transport serialization still needs explicit tests.
- [notify](https://docs.rs/notify/latest/notify/), [Tokio](https://tokio.rs/) and [rustls](https://rustls.dev/): candidate observation and portable networking foundations, not proof of Peer Spec behavior.
- [Windows file identity](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_id_info) and [Job Objects](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects): handle-based identity and process-tree ownership primitives requiring application-specific proof.
- [Official Windows sandbox documentation](https://learn.chatgpt.com/docs/windows/windows-sandbox): native provider sandbox modes and setup constraints. Availability of those modes does not prove compatibility with Peer Spec's existing read/write policy.
- [Electron secure storage](https://www.electronjs.org/docs/latest/api/safe-storage): Windows/Linux/macOS protection differences and unsafe fallback conditions.
- [Playwright Electron](https://playwright.dev/docs/api/class-electron): actual-app automation with an explicitly experimental integration.

Planning validation consists of source/specification review and document consistency/link checks. No Electron application, provider, source-safety, networking or visual acceptance test has run for this proposal on Windows, Linux or macOS. Existing Swift macOS evidence remains scoped to that application.
