# peer-spec

A native application for developing and reviewing implementation specifications with local coding agents. This directory is the project root. Canonical specification files live in their projects; the app adds navigation, discussions, agent authoring and checked source history.

**Current status: v1 implementation authorized; M0 architecture proof passed; native GUI and Rust core implementation in progress.** The selected first platform is macOS with SwiftUI/AppKit, backed by a reusable Rust core. The earlier combined Tauri/IntelliJ planning and mockups have been replaced by the delivery specifications below. The cross-platform track is SPEC-007 (implemented), then SPEC-008 (approved 2026-10-05, in progress), then SPEC-009 (LAN collaboration), then SPEC-010 (proposed), possibly API work, then SPEC-013 (desktop updater, planned; SPEC-008 D40). SPEC-011 and SPEC-012 follow SPEC-008.

| Delivery | Outcome | Review documents |
|---|---|---|
| **SPEC-001 · Local macOS workbench** | Project/spec tree, automatic configured-directory discovery, tree search, reading and formatted discussions, local Codex/skills, inline proposals, direct iterations with Keep/Undo and history. No peer networking. | [Requirements](.specs/SPEC-001-local-macos-workbench/requirements.md) · **[Review v1 design](.specs/SPEC-001-local-macos-workbench/design.md)** · [Delivery increments](.specs/SPEC-001-local-macos-workbench/tasks.md) |
| **SPEC-002 · Agent editing coordination** | Upstream, implemented: per-specification editing modes (Parallel sessions, Sequential sessions, Single worker), the durable editing queue, conservative automatic merge and one-turn overlap reconciliation. Numbered SPEC-004 until 2026-10-05. | [Requirements](.specs/SPEC-002-agent-editing-coordination/requirements.md) · [Design](.specs/SPEC-002-agent-editing-coordination/design.md) · [Tasks](.specs/SPEC-002-agent-editing-coordination/tasks.md) |
| **SPEC-007 · Core foundations** | Platform-independent core hardening delivered first on macOS with the native app: responsive core with a change feed, recoverable operations, a fresh baseline store with exclusive data-directory ownership, domain rules moved from Swift, the shared renderer and the parity-ledger baseline. Proposed; not authorized. | [Requirements](.specs/SPEC-007-core-foundations/requirements.md) · **[Design](.specs/SPEC-007-core-foundations/design.md)** |
| **SPEC-008 · Tauri desktop app** | One Tauri 2 application for Windows, Linux and macOS on the shared Rust core: portable core, per-provider agent containment, safe Git, and team-pilot distribution. Depends on SPEC-007. Approved 2026-10-05; in progress. | [Requirements](.specs/SPEC-008-tauri-desktop/requirements.md) · [Analysis](.specs/SPEC-008-tauri-desktop/analysis.md) · **[Design](.specs/SPEC-008-tauri-desktop/design.md)** |
| **SPEC-009 · LAN collaboration** | Optional capability with Enable/Disable; invited LAN sessions, shared discussions/proposals/revisions, durable guest copies, named cursors and Follow, in both the native macOS app and the Tauri app. Two-person pilot, then five-person release; then editable private offline copies with reviewed reconciliation and the optional external Codex review connection. Merges the former SPEC-002 and SPEC-003; follows SPEC-008. Proposed; not authorized. | [Requirements](.specs/SPEC-009-lan-collaboration/requirements.md) · **[Design](.specs/SPEC-009-lan-collaboration/design.md)** · [Protocol](.specs/SPEC-009-lan-collaboration/protocol.md) · [Delivery steps](.specs/SPEC-009-lan-collaboration/tasks.md) |
| **SPEC-010 · Claude Code provider** | Claude Code as a second agent provider alongside Codex, using each user's own installation and sign-in. Requirements proposed; depends on SPEC-007 and SPEC-008. | [Requirements](.specs/SPEC-010-claude-code-provider/requirements.md) · [Analysis](.specs/SPEC-010-claude-code-provider/analysis.md) |
| **SPEC-013 · Desktop updater** | Signed in-app updates for the Tauri app from a pinned release origin, with postpone and disable, and a download-link notice on Linux. Split from SPEC-008 on 2026-10-06; delivered after SPEC-009 and SPEC-010 once the user has decided where to host updates. Planned; not authorized. | [Requirements](.specs/SPEC-013-desktop-updater/requirements.md) · [Design](.specs/SPEC-013-desktop-updater/design.md) · [Tasks](.specs/SPEC-013-desktop-updater/tasks.md) |

The application interface uses native windows, project navigation, menus, controls, settings and keyboard/accessibility behavior. A contained renderer handles Markdown/Mermaid documents and formatted agent messages. Code must follow Rust and Swift idioms, cohesive module ownership and concise type/contract documentation; see [AGENTS.md](AGENTS.md).

The v1 design defines six reviewable increments, M0–M5. M0 first proves the native dependencies, provider confinement and source/storage primitives. The user selected a CLI-only SwiftPM build. A compatible CLI toolchain, native runtime checks and a proven Codex execution policy remain prerequisites. A design document or unsupported CLI schema is not evidence that the agent workbench functions. The user authorized all v1 increments (M0–M5); each prerequisite proof still must pass before dependent implementation. Later specifications are not included.

## Features

User-facing behavior is documented by area in [docs/features](docs/features/README.md): [projects and catalog](docs/features/projects-and-catalog.md), [reader](docs/features/reader.md), [discussions](docs/features/discussions.md), [agent and proposals](docs/features/agent-and-proposals.md), [repositories](docs/features/repositories.md) and [settings and storage](docs/features/settings-and-storage.md). Each section names its focused validation command.

The current build provides native project/specification navigation, magnifier-activated all-catalog search, specification-location settings, exclusive Add Specification creation, Markdown/Mermaid reading, JSON/YAML source access and reader zoom. Global and inline discussions use retained anchors, autosaved drafts, formatted/source transcripts and shared detached composers. Compact Codex model/reasoning controls and exact existing-file proposals are connected. Comments post independently; separate Ask agent and Request edit actions use captured posted discussion versions, with checked suggestions requiring acceptance. Real core/provider Ask, follow-up, inline proposal acceptance and revised-proposal rejection pass. Native proposal diff/preview/Accept and reader refresh pass with disposable test data; the complete native agent workflow, broader source history and Keep/Undo remain incomplete; see the [current task checklist](.specs/SPEC-001-local-macos-workbench/tasks.md) and [reader/discussion/Ask evidence](.specs/SPEC-001-local-macos-workbench/evidence/reports/reader-discussions-ask.md). The local app is ad-hoc signed for testing; distribution signing is not claimed.

## Build and run the native app

The current M1 build targets Apple Silicon macOS 14 or later and has been exercised on macOS 15.1. It uses Rust 1.98.1, Swift 6, Python 3.11+ and Apple's Command Line Tools; a full Xcode installation is not required. The checked-in locks and vendored renderer/SQLite inputs define the build. Cargo dependencies must already be available locally; the build runs offline.

```sh
CARGO_BIN="$HOME/.cargo/bin/cargo" ./scripts/build-app.sh
open ".build/Peer Spec.app"
```

Builds reuse SQLite when its source, toolchain and output hashes match, and preserve unchanged generated Swift files. Native test scripts cache successful compilation by source, FFI, toolchain and flags; each invocation still executes its tests. Keep `.build` between tasks. The first build of a native driver after relevant changes still compiles its selected sources.

For focused Rust checks, use `./scripts/test-core.sh -p peer-spec-core <test-filter>`; Cargo arguments and harness options after `--` are forwarded. With no arguments it runs the full workspace. Tests remain serial by default for existing process-state assumptions; set `RUST_TEST_THREADS` or pass `-- --test-threads=N` when the selected tests support concurrency. For example, `./scripts/test-native-conversations.sh --discussion-deletion-only` selects the existing deletion checks. Run only the native suite/mode affected by a change; broad suites, mounted GUI checks, real provider calls and APFS remount checks are separate deliberate validation choices.

## Local data

The app stores local state in the data directory: the SQLite database, captured objects, provider settings/run files and presentation preferences. It is `--data-directory` if given, else `PEERSPEC_HOME`, else `~/.peerspec`. Only one Peer Spec application can use a data directory at a time, and network shares are refused. A store from before the schema 11 baseline is refused unmodified; **Start fresh** archives it beside the new one and never deletes it. Details are in [Settings and storage](docs/features/settings-and-storage.md#data-directory). Specification files stay in the folders you select. Old Application Support state and macOS preferences are not imported. To try the app with separate disposable local state:

```sh
open -n ".build/Peer Spec.app" --args --data-directory "$PWD/.build/demo-data"
```

## Planning records

[Traceability](TRACEABILITY.md) maps all former requirements/scenarios to the delivery specifications and identifies intentional scope changes. [Validation](VALIDATION.md) records the planning checks and remaining execution prerequisites. Old framework/plugin material was removed from the active project after a verified recovery copy outside it; no sibling project or installed skill was modified.

Originating-session controls preserve scheduled work when switching to Ask; sending in Ask requires an explicit removal confirmation for Sequential sessions. Single worker Ask stays independent. Stop targets the chat's queue-owned run and offers Continue after cancellation is confirmed, within the five-second window. Application setup explicitly starts retained eligible queues; errors and uncertain work remain held for review. Opening storage alone never starts a provider. Existing common-baseline stores upgrade transactionally from schema 11 to 12 for the Stop/Continue deadline; pre-baseline stores still require Start fresh.
