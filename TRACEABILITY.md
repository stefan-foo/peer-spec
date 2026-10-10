# Specification split and traceability

The user selected **local macOS → live macOS LAN → portable/offline collaboration** and native SwiftUI/AppKit for v1 on 2026-09-12. This replaces the single combined specification; v1 is proposed for review and later increments require their own design review. Requirement/scenario IDs remain identifiable; framework/platform and stage-specific wording changes below are intentional.

## Requirement ownership

| ID | Current owner | Scope / migration note |
|---|---|---|
| REQ-001 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Open and navigate a complete specification |
| REQ-002 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Read rendered documents with source access |
| REQ-003 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Discuss a precise subject |
| REQ-004 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Ground answers in visible context |
| REQ-005 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Review proposed edits while reading |
| REQ-006 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Accept independent changes and coherent groups |
| REQ-007 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Enforce source authority and the edit boundary |
| REQ-008 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Detect stale and conflicting proposals |
| REQ-009 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Preserve and relocate discussion anchors |
| REQ-010 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Resolve discussions independently of edits |
| REQ-011 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Run a global specification iteration on request |
| REQ-012 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Make agent continuity explicit and replaceable |
| REQ-013 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local interruption in v1; guest retention/catch-up in v2; editable offline branches in v3. |
| REQ-014 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Bound resource use |
| REQ-015 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local provider Stop in v1; host Stop/sharing lifecycle in v2. |
| REQ-016 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Keep reading and collaboration concise |
| REQ-017 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Native macOS/settings in v1; Windows and Linux conventions in [SPEC-008](.specs/SPEC-008-tauri-desktop/requirements.md) (REQ-057), transferred from v3 on 2026-10-04. |
| REQ-018 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Discover and invite deliberately |
| REQ-019 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Authenticate members and authorize every shared action |
| REQ-020 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Synchronize one coherent review history |
| REQ-021 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local provider in v1; personal-provider isolation and shared answers in v2. |
| REQ-022 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Keep repository grounding local and evidence inspectable |
| REQ-023 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Limit exposure and handle hostile content |
| REQ-024 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Native macOS pilot now REQ-038 in v1. Windows delivery transferred to [SPEC-008](.specs/SPEC-008-tauri-desktop/requirements.md) (REQ-045–062) on 2026-10-04. The LAN criterion (4) stays in SPEC-009, extended to Linux. |
| REQ-025 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local captured review round in v1; shared round/outbox concurrency in v2. |
| REQ-026 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local history/restore in v1; shared actor/permission/replication effects in v2. |
| REQ-027 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Continue private work and reconcile with the returning host |
| REQ-028 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local project files from creation retained; automatic discovery/search added in REQ-035/036. |
| REQ-029 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Discover and invoke local skills in the app |
| REQ-030 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | In-app review comments in v1; optional external capture/bridge is an explicit v3 extension. |
| REQ-031 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Browse sessions and delete their local data |
| REQ-032 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Render formatted agent messages |
| REQ-033 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local direct writes/review in v1; shared live publication and audience grants in v2. |
| REQ-034 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained in full for v2; no cursor UI or transient peer channel in v1. |
| REQ-035 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Automatic project/spec discovery |
| REQ-036 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Project/spec tree filtering |
| REQ-037 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Modular idiomatic documented code |
| REQ-038 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Native macOS local pilot |

## Phase 2 planning extension — 2026-10-02

The [updated Phase 2 plan](.specs/SPEC-009-lan-collaboration/design.md) preserves the existing collaboration scenario IDs and adds these proposed requirements and scenarios. The user confirmed shared review/proposal workflows and plugin-like activation/deactivation. This is planning, not implementation or native acceptance evidence.

| IDs | Owner | Purpose |
|---|---|---|
| REQ-041; SCN-126 | [SPEC-009 requirements](.specs/SPEC-009-lan-collaboration/requirements.md) | Measurable LAN responsiveness and isolation from bulk transfer/slow guests. |
| REQ-042; SCN-127–134 | [SPEC-009 requirements](.specs/SPEC-009-lan-collaboration/requirements.md) | Retry, snapshot/transfer integrity, compatibility, object scope, private output and shared-root safety; also extends REQ-018–020. |
| REQ-043; SCN-135–138 | [SPEC-009 requirements](.specs/SPEC-009-lan-collaboration/requirements.md) | Disabled-by-default optional capability, independent session start, deactivation and callback/source-recovery fencing. |
| REQ-044; SCN-139–143/150/151 | [SPEC-009 requirements](.specs/SPEC-009-lan-collaboration/requirements.md) | Confirmed personal conversations, full reviewed Make public, ordinary public behavior afterward, private proposals, undisclosed migration and bounded atomic publication. |
| REQ-018; SCN-144 | [SPEC-009 requirements](.specs/SPEC-009-lan-collaboration/requirements.md) | Share/Resume waits for private source writes, manual review and recovery before fresh disclosure. |
| REQ-042; SCN-145–148 | [SPEC-009 requirements](.specs/SPEC-009-lan-collaboration/requirements.md) | Independent authority continuity after restore, interrupted security transitions, and freshly authorized ended-session receipt recovery without replay. |
| REQ-021; SCN-149 | [SPEC-009 requirements](.specs/SPEC-009-lan-collaboration/requirements.md) | Explicit local agent continuation includes every eligible shared human actor once; private context remains excluded from shared-only capture. |

## Cross-platform desktop extension — 2026-10-04

The user selected a Tauri 2 desktop application for Windows, Linux and macOS on the shared Rust core. LAN collaboration moves to SPEC-009 (cross-platform revision of the former SPEC-002); a second agent provider (Claude Code) is a planned SPEC-010. These were numbered SPEC-004 (Tauri), SPEC-005 (LAN) and SPEC-006 (Claude Code) until 2026-10-05, when they were renumbered because upstream uses those IDs for editing coordination, macOS interface alignment and session context. Requirement and scenario IDs are unchanged; implemented specifications such as SPEC-007 keep the old numbers. The former Electron plan was retired at the user's request: `.specs/electron-windows-linux/plan.md` was deleted on 2026-10-04 (recoverable from commit `8f4b50b`) and the rest of that folder on 2026-10-05 (recoverable from commit `078dc87`).

| IDs | Owner | Purpose |
|---|---|---|
| REQ-045, 046, 048, 053, 055–062, 073; SCN-153, 155–157, 166–169, 171–175, 179–182, 185, 217–238, 250–252, 258 | [SPEC-008 requirements](.specs/SPEC-008-tauri-desktop/requirements.md) | Tauri app on three platforms, parity evidence, portable source safety, per-provider agent containment with an enforcement matrix, safe Git and content, desktop conventions, team-pilot distribution, dependency gate, CI, native-app maintenance, SPEC-007 guarantees on Windows and Linux, and SPEC-009/010 readiness. |
| REQ-047, 049–052, 054, 071, 072; SCN-154, 158–165, 170, 176–178, 183, 184, 198–216, 245–249 | [SPEC-007 requirements](.specs/SPEC-007-core-foundations/requirements.md) | Core foundations moved from SPEC-008 with their IDs after the [independent review](.specs/REVIEW-SPEC-004-SPEC-006.md): single-owner domain rules, recoverable operations, responsive core and change feed, exclusive data directory with a fresh baseline store, bounded storage, reliable turns, shared renderer and parity baseline, macOS verification. Sequenced before SPEC-008. |
| REQ-024 (Windows portion) | [SPEC-008 requirements](.specs/SPEC-008-tauri-desktop/requirements.md) | Windows delivery, together with Linux and macOS-Tauri delivery. |

## Specification merge and renumbering — 2026-10-05

The user merged the former SPEC-002 (live macOS collaboration) and SPEC-003 (portable and offline collaboration) into [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md), delivered after SPEC-008, and decided that LAN collaboration works in both the native macOS app and the Tauri app. Upstream editing coordination was renumbered from SPEC-004 to [SPEC-002](.specs/SPEC-002-agent-editing-coordination/requirements.md). Requirement, scenario and ADR IDs are unchanged. Implemented specifications keep their text: in SPEC-001 and SPEC-007, read "SPEC-004" for editing coordination as SPEC-002, "SPEC-002"/"v2" for LAN collaboration and "SPEC-003"/"v3" for offline work as SPEC-009; only their link paths were updated.

| IDs | Owner | Purpose |
|---|---|---|
| REQ-074; SCN-259–262 | [SPEC-009 requirements](.specs/SPEC-009-lan-collaboration/requirements.md) | Both desktop apps host and join the same sessions through one core-owned protocol, with exact bytes, reported path collisions and no silent identity adoption between apps. |
| REQ-084; SCN-283–291 | [SPEC-009 requirements](.specs/SPEC-009-lan-collaboration/requirements.md) | Devices pair by self-signed, pinned keys: discovery and invitation fallback, Secured (comparison code) and Open sessions, known people with one-click rejoin, and warnings on a changed key. |
| REQ-085; SCN-292–295 | [SPEC-009 requirements](.specs/SPEC-009-lan-collaboration/requirements.md) | Project discussions and creation proposals are shared in a session; private agent discussions stay local and only the host creates a specification. |
| REQ-063–070; SCN-186–197, 239–244, 253–257 | [SPEC-010 requirements](.specs/SPEC-010-claude-code-provider/requirements.md) | Claude Code as an optional second provider: user's own installation and sign-in, provider-agnostic model selection with a curated allowlist, per-tool-class containment, workflow parity, privacy, version compatibility, invocation contract and fake-provider tests. |

The cross-specification [parity ledger](.specs/PARITY-LEDGER.md) is created by SPEC-007 and extended by SPEC-008 and SPEC-010.

## Scenario ownership

Each previous SCN-001–101 occurs in exactly one current requirements table. SCN-102–112 add explicit project discovery/filtering cases. The behavior manifests retain all 41 previously selected scenarios and add five catalog cases; native tests do not exist yet.

| Scenarios | Owner | Adaptation |
|---|---|---|
| SCN-001 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-002 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-003 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-004 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-005 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-006 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-007 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Failed continuation retains input; a separate provider thread requires explicit new-context creation (REQ-012). |
| SCN-008 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-009 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-010 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-011 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-012 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-013 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-014 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-015 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-016 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-017 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-018 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-019 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-020 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local-only actor/storage wording; corresponding shared extension belongs to v2. |
| SCN-021 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-022 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-023 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-024 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-025 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-026 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-027 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-028 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-029 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local-only actor/storage wording; corresponding shared extension belongs to v2. |
| SCN-030 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-031 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-032 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-033 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-034 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-035 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-036 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-037 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-038 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-039 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-040 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-041 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-042 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-043 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local-only actor/storage wording; corresponding shared extension belongs to v2. |
| SCN-044 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-045 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-046 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-047 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-048 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-049 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-050 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-051 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-052 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-053 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-054 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-055 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-056 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-057 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-058 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-059 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-060 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-061 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-062 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-063 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-064 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-065 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-066 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local-only actor/storage wording; corresponding shared extension belongs to v2. |
| SCN-067 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-068 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local-only actor/storage wording; corresponding shared extension belongs to v2. |
| SCN-069 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-070 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-071 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-072 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local-only actor/storage wording; corresponding shared extension belongs to v2. |
| SCN-073 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-074 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-075 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-076 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-077 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local-only actor/storage wording; corresponding shared extension belongs to v2. |
| SCN-078 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local-only actor/storage wording; corresponding shared extension belongs to v2. |
| SCN-079 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local-only actor/storage wording; corresponding shared extension belongs to v2. |
| SCN-080 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-081 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-082 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-083 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-084 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-085 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-086 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local-only actor/storage wording; corresponding shared extension belongs to v2. |
| SCN-087 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local-only actor/storage wording; corresponding shared extension belongs to v2. |
| SCN-088 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local-only actor/storage wording; corresponding shared extension belongs to v2. |
| SCN-089 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-090 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local-only actor/storage wording; corresponding shared extension belongs to v2. |
| SCN-091 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local-only actor/storage wording; corresponding shared extension belongs to v2. |
| SCN-092 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Local-only actor/storage wording; corresponding shared extension belongs to v2. |
| SCN-093 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-094 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-095 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | Retained outcome at this delivery stage. |
| SCN-096 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-097 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-098 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-099 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-100 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-101 | [SPEC-009](.specs/SPEC-009-lan-collaboration/requirements.md) | Retained outcome at this delivery stage. |
| SCN-102 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | New project-tree case. |
| SCN-103 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | New project-tree case. |
| SCN-104 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | New project-tree case. |
| SCN-105 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | New project-tree case. |
| SCN-106 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | New project-tree case. |
| SCN-107 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | New project-tree case. |
| SCN-108 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | New project-tree case. |
| SCN-109 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | New project-tree case. |
| SCN-110 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | New project-tree case. |
| SCN-111 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | New project-tree case. |
| SCN-112 | [SPEC-001](.specs/SPEC-001-local-macos-workbench/requirements.md) | New project-tree case. |

## Superseded artifacts

The former `SPEC-001-agent-specification-review` task has been split into these three specifications. SPEC-001 retains the initial delivery identity with a local-macOS slug; SPEC-002 and SPEC-003 owned subsequent releases until 2026-10-05, when both merged into SPEC-009. The old M0–M8 monolithic Tauri/IntelliJ worklist and platform-specific mockups are superseded, not completed. Current SPEC-001 M0–M5 are a new reviewable macOS sequence; old source/history concepts are carried into requirements/design, not retained as competing instructions.

Removed active material includes IntelliJ/plugin preflight/lifecycle records, Windows LAN help in the initial delivery, Tauri/Rust/React module paths, obsolete SVG/PNG mockups and their generator, historical investigation transcripts and old multi-revision validation logs. A verified pre-split recovery archive was made outside the project before removal. No sibling repository/plugin/installed skill is part of this cleanup.

The missing shared SDD controller skill remains an environment limitation. Existing phase references and directly authorized restructuring were used; no controller completion or design/implementation approval is claimed.
