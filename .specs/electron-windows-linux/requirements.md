# Electron V1 requirements

Status: **V1 platform, LAN scope and core-ownership direction confirmed by the user on 2026-10-03; detailed acceptance baseline proposed for review. Planning only.** No product implementation, dependency installation or runtime acceptance is claimed.

V1 includes one Electron application for Windows, Linux and macOS, the maintained Swift macOS application, and LAN collaboration across every supported client pairing. The [plan](plan.md) and [tasks](tasks.md) implement this single release boundary. Their 1A–1F local foundation and 2A–2F collaboration labels describe increments within V1. Further distributions/architectures and editable offline contributions/external review remain subsequent scope.

These requirements extend the existing local and collaboration specifications without renumbering their requirement/scenario IDs. Reconcile their older platform allocation before implementation; retain their domain behavior, security, privacy, source/history and recovery contracts.

## Requirements

### ELECTRON-REQ-001: deliver Electron on all three operating systems

1. V1 SHALL deliver one shared Electron application codebase with installable Windows, Linux and macOS packages, backed by the same Rust core as the existing Swift macOS app.
2. The SwiftUI/AppKit macOS application and UniFFI adapter SHALL remain maintained and operational. Electron macOS SHALL be an additional supported shell with its own package/backend/UI acceptance evidence.
3. The initial proposed targets are Windows 11 x64/NTFS, Ubuntu 24.04 LTS x64/ext4 with GNOME Wayland/X11, and a proven compatible macOS 14+ Apple Silicon/APFS baseline. Exact runtime/OS/toolchain support SHALL be frozen from real proofs; Swift compatibility does not establish Electron compatibility.
4. Installed apps SHALL run as a standard user without Rust, Node or Swift development tools. Git and the optional personal provider SHALL have explicit discovery/setup/unavailable states.

### ELECTRON-REQ-002: require the complete LAN matrix in V1

1. V1 SHALL support direct LAN collaboration between every pairing of the supported clients below. Every client SHALL be able to host or join; same-platform pairs SHALL not require another operating system as a relay.
2. **macOS-to-macOS, macOS-to-Windows and Windows-to-Windows SHALL work in V1**, including the maintained Swift macOS app and the Electron macOS app.
3. The full matrix SHALL be a requirement from the first protocol/communication proof and initial share/join slice. Full-workflow acceptance SHALL extend the same matrix as features integrate.
4. Acceptance SHALL use independent installations/machines/data roots and both host directions. Multiple windows over one backend SHALL not count as LAN evidence.

| Pair | Host/join acceptance |
|---|---|
| Electron Windows ↔ Electron Windows | Each of two independent Windows machines hosts |
| Electron Windows ↔ Electron Linux | Both directions |
| Electron Windows ↔ Electron macOS | Both directions |
| Electron Windows ↔ Swift macOS | Both directions |
| Electron Linux ↔ Electron Linux | Each of two independent Linux machines hosts |
| Electron Linux ↔ Electron macOS | Both directions |
| Electron Linux ↔ Swift macOS | Both directions |
| Electron macOS ↔ Electron macOS | Each of two independent Macs hosts |
| Electron macOS ↔ Swift macOS | Both directions on independent Macs |
| Swift macOS ↔ Swift macOS | Each of two independent Macs hosts |

### ELECTRON-REQ-003: own peer communication in the reusable Rust core

1. `peer-spec-core` SHALL own the peer transport/runtime, TLS/connection lifecycle, framing/codecs/input validation, compatibility negotiation, admission/discovery, authentication/authorization, session state, event ordering, receipts/retry/reconnect, transfer, replica synchronization, publication and presence.
2. The same collaboration implementation SHALL execute in the Electron backend on each OS and in the Swift app through UniFFI. Changing a client pairing SHALL not require a JavaScript, Swift or desktop-adapter peer implementation.
3. Electron and Swift SHALL expose typed core actions, snapshots/events and cancellation and own presentation/platform UI effects. The Rust desktop adapter SHALL translate versioned local process IPC into core calls; it SHALL not own a second peer session runtime.
4. OS-specific communication/security operations SHALL use focused Rust-owned implementations or minimal native bindings with explicit contracts. Peer rules and durable state SHALL remain in shared Rust owners.
5. The local desktop dispatcher SHALL remain separate from the peer protocol and SHALL not be exposed over LAN or reused as an unrestricted remote API.

### ELECTRON-REQ-004: separate actual platform differences through focused contracts

1. Identity/verified source access, settings durability/ownership, process lifetime, provider policy, Git resolution, watches and protected state SHALL have typed contracts in their responsible Rust modules where platform behavior differs.
2. Domain workflows SHALL call these contracts without duplicating validation/review rules or scattering OS-specific decisions through domain state transitions.
3. Existing Darwin implementations SHALL be preserved while boundaries are introduced. Use traits at real multi-implementation/substitution boundaries and concrete modules/enums elsewhere; no universal platform service/framework is required.
4. Every platform implementation SHALL have shared behavioral contract cases and real OS-specific cases for differing guarantees. Missing/unsupported guarantees SHALL return explicit typed blockers without silent weaker fallbacks.

### ELECTRON-REQ-005: preserve working macOS behavior throughout core changes

1. Shared-core changes SHALL preserve existing macOS source identities, exact-byte/source safety, provider permission profiles, persistence/upgrade behavior, drafts, discussions, proposals, history and recovery outside the authorized change.
2. Each coherent core change SHALL pass the narrow meaningful core checks and relevant Swift/macOS regressions before completion. Changed UniFFI contracts SHALL be regenerated and the complete Swift app SHALL build; affected native flows SHALL be exercised when behavior/UI changes.
3. Electron macOS SHALL separately prove sidecar/process/watch, Chromium/rendering and package/signing behavior. A Swift build or cross-build SHALL not establish these properties.
4. Build/cache behavior SHALL be retained. Failed or omitted checks and their remaining risks SHALL be recorded; macOS verification SHALL not be deferred to final release.

### ELECTRON-REQ-006: preserve the local workbench and visible unfinished scope

1. V1 SHALL preserve currently functioning catalog, configured discovery/completion/search/order/archive, repository/worktree, reader/source/diagram/find/selection, external opening, discussion/composer/transcript, provider/skill/refinement, proposal/approval, settings/storage and desktop workflows.
2. A parity ledger SHALL map every functioning feature and retained requirement/scenario to baseline evidence, core operation, shell surface, task, platform acceptance and completion state. Existing uncommitted baseline work SHALL be preserved.
3. Unfinished existing macOS requirements SHALL remain identified as unfinished. V1 SHALL complete the direct-iteration, Keep/checked Undo, history/Restore and recovery subset required by its LAN authoring workflow in shared Rust and the required shells.
4. Reading, human comments and settings SHALL remain usable without a provider. Navigation/multiwindow use SHALL retain drafts, focus and reading positions according to the existing behavior.

### ELECTRON-REQ-007: retain checked source authority and durable local outcomes

1. Rust SHALL remain the source writer, with persistent platform identities, held no-follow authority, exact bytes, exclusive creation, before-state checks, reservations/journals and retained recovery evidence. Renderers SHALL have no direct source-write path.
2. Proposal acceptance, checked relocation, partial/coherent decisions, automatic approval, direct iterations, Keep/Undo and Restore SHALL retain their existing exact reviewed/captured version contracts.
3. Source application SHALL preserve supported encoding/BOM/CRLF/binary bytes and applicable ACL/mode semantics. Unsupported names, aliases, filesystems or identity capabilities SHALL be refused explicitly rather than silently normalized or weakened.
4. Lost acknowledgements, partial writes and crashes SHALL reconcile the original authoritative outcome or retain an explicit blocker; they SHALL not trigger blind source replay or infer success from timing.

### ELECTRON-REQ-008: preserve personal-provider ownership and permissions

1. Each participant SHALL explicitly invoke and own their local provider, model/reasoning/skills, context continuation/reset, questions, steering and stop lifecycle.
2. Receiving peer messages, rendering a view, reconnecting or opening a notification SHALL not invoke or steer a provider, accept a proposal or resolve a discussion.
3. Platform policy SHALL preserve the existing account-readable evidence and action-specific scratch/source-write boundaries, integration/network restrictions and owned-descendant guarantees. Process ownership SHALL not be treated as sandbox proof.
4. Windows/Linux/Electron macOS SHALL have real provider/permission evidence. Unavailable or unsupported policies SHALL remain visible blockers; no unrestricted or WSL fallback is implied.

### ELECTRON-REQ-009: bound local IPC and preserve one data owner

1. Electron SHALL use a verified packaged Rust backend, private framed IPC, compatible build/capability handshake and generated Rust-derived declarations with runtime input/sender validation.
2. Traffic/requests/subscriptions SHALL be bounded, paginated/chunked where needed, correlated and cancellable. Core versions/UTF-8 offsets/IDs SHALL retain their explicit serialization contracts; event gaps SHALL require coherent resynchronization.
3. Rust SHALL enforce one data-root owner across backends and the Swift app. Same-machine Swift/Electron state reuse, if selected, SHALL require compatible state/identities and exclusive ownership; it SHALL never open/upgrade the Swift store implicitly.
4. Renderer reload SHALL reconnect without automatically replaying consequential actions. Acknowledged drafts SHALL survive restart; surviving unacknowledged buffers SHALL remain visibly unsaved. Backend restart SHALL settle source recovery before later mutations and SHALL not automatically restart providers or sessions.

### ELECTRON-REQ-010: retain secure optional collaboration and private boundaries

1. Collaboration SHALL be disabled initially and independently available without a provider. Enable SHALL expose Share/Join only; listener/discovery/session activity SHALL require an explicit action. Restart/re-enable SHALL return to idle.
2. Admission SHALL use the reviewed TLS/pin/invitation/device/current-role contract. Discovery SHALL remain optional and untrusted, with working manual join and contextual OS network help.
3. Device keys and independent authority-restoration evidence SHALL use proven OS-specific protected stores. Missing/locked/rolled-back proof SHALL deny old-authority continuation or require explicit retirement/new admissions; no plaintext fallback is allowed.
4. Private drafts/conversations/provider internals SHALL remain local. Make public SHALL preview/freeze the exact full posted conversation and evidence/audience, preserve pending/unknown outcomes, and use normal public behavior after commitment. Downloaded copies SHALL not be claimed recallable.
5. Disable/Stop SHALL fence admission/callbacks and stop networking/retries/Follow/receipt-only grants while retaining private work, verified copies and admitted source recovery.

### ELECTRON-REQ-011: retain host authority, ordered replication and recovery

1. One host SHALL own canonical shared source and durable event order. Only the current host person SHALL accept proposals, run shared canonical iterations/Keep/Undo or Restore; no disconnect SHALL elect a host or authorize offline shared writes.
2. Guests SHALL read complete verified app replicas without a project folder/provider. Bounded object transfers and ordered events SHALL advance only verified contiguous checkpoints; malformed, incomplete or unauthorized objects SHALL not activate source.
3. Consequential commands/publications SHALL use stable operation identities and authoritative receipts. Reconnect SHALL preserve permissions/epochs and one effect after a lost reply; fresh authorization SHALL be required for the retained ended-session receipt-only recovery contract.
4. Optional guest project materialization SHALL check the recorded base and preserve uncaptured divergence independently of the app replica. It SHALL not become two-way upload.

### ELECTRON-REQ-012: preserve presence, history and full V1 session workflows

1. V1 SHALL include global/inline discussions, private conversations/reviewed publication, personal agents/reviewed results, host source review/iterations, historical browsing/Restore, verified copies, named same-revision locations and explicit Follow.
2. Presence SHALL use bounded ephemeral latest-value updates, expire on loss and never replay as durable history. Source evidence SHALL map correctly across WebKit/Chromium layouts/zoom without unexpected reader movement.
3. Every client pairing SHALL pass the complete two-person workflow in both host directions. V1 SHALL also pass one-host/four-guest sessions with each of Electron Windows/Linux/macOS and Swift macOS hosting same-platform and mixed guests.
4. Retain the existing collaboration scenario failure/privacy semantics, object limits and latency budgets. Bulk transfer, slow/malicious guests and unavailable host SHALL not corrupt state, leak private content or stall unrelated participants.

### ELECTRON-REQ-013: accept installed security, accessibility and retained state

1. Electron SHALL use sandboxed/context-isolated renderers, narrow validated preload methods, inert separately isolated document/message content, controlled packaged resources, restricted navigation/permissions and safe explicit external opening.
2. Installed packages SHALL prove signatures/integrity, resource/backend compatibility, install/upgrade/uninstall retention, supported transactional backed-up upgrades, newer-schema refusal and restart after interruption. Existing Swift data/build/signing SHALL remain preserved.
3. V1 SHALL pass actual Windows scaling/accessibility, Linux Wayland/X11/screen-reader and macOS Retina/VoiceOver/menu/window checks, including resize, long content, light/dark, reduced motion, keyboard/IME, dialogs/clipboard/associations and multiwindow continuity.
4. Startup/memory/responsiveness and traffic bounds SHALL be measured with declared workloads and reviewed budgets. A screenshot, mock, document lint or cross-build SHALL not establish installed safety, permissions, GUI or recovery behavior.

### ELECTRON-REQ-014: complete both local and LAN gates before V1 release

1. V1 SHALL pass both local foundation and complete collaboration gates with recorded actual-target evidence, including macOS↔macOS, macOS↔Windows and Windows↔Windows.
2. Protocol/communication work SHALL integrate once its specific proven core/security/UI prerequisites are available; it need not wait for unrelated local UI/package polish or broader distribution support. Source writes SHALL still wait for their source-lifecycle proofs.
3. The local-only foundation and partial client-matrix pilots SHALL be tracked as internal milestones. Neither SHALL be marked complete V1 delivery.
4. Additional platform targets and editable offline R/L/H contributions/external review SHALL remain subsequent scope; verified offline reading/private drafts already belong to V1. Planning/task existence SHALL not claim implementation or dependency approval.

## Task traceability

| Requirement | Primary tasks |
|---|---|
| ELECTRON-REQ-001 | E1A-03–05, E1A-08, E1B-02, E1F-01 |
| ELECTRON-REQ-002 | E1A-02, E2A-02, E2B-02, E2D-02, E2F-02 |
| ELECTRON-REQ-003 | E1B-01, E2A-01, E2A-02, E2B-01–03 |
| ELECTRON-REQ-004 | E1A-06–09, E1B-01, E1B-03–07, E2A-03 |
| ELECTRON-REQ-005 | E1A-08, E1E-06, E1F-02; per-change task execution rule |
| ELECTRON-REQ-006 | E1A-01, E1C-01–05, E1D-01–06, E1E-01–06, E1F-05 |
| ELECTRON-REQ-007 | E1A-06–08, E1B-03, E1E-01–06, E2C-03 |
| ELECTRON-REQ-008 | E1A-09, E1B-05, E1D-04–06, E2C-01 |
| ELECTRON-REQ-009 | E1A-05, E1B-04, E1B-08–10, E1F-02 |
| ELECTRON-REQ-010 | E1A-10, E2A-01–03, E2B-01–03, E2C-02, E2C-04 |
| ELECTRON-REQ-011 | E1E-05, E2B-02, E2C-03, E2C-04, E2E-01, E2E-02 |
| ELECTRON-REQ-012 | E2B-03, E2C-01–04, E2D-01, E2D-02, E2E-01, E2E-02, E2F-01, E2F-02 |
| ELECTRON-REQ-013 | E1A-10, E1B-10, E1F-01–04, E2F-01, E2F-02 |
| ELECTRON-REQ-014 | E1F-05, E2A-01, E2F-02; E3-01/02 and E4-01–04 remain subsequent |

All acceptance evidence is pending. This file records the user's current release/platform/ownership requirements and their task mapping; it does not establish product, LAN, filesystem, provider, security or GUI correctness.
