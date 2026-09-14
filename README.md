# peer-spec

A native application for developing and reviewing implementation specifications with local coding agents. This directory is the project root. Canonical specification files live in their projects; the app adds navigation, discussions, agent authoring and checked source history.

**Current status: v1 implementation authorized; M0 architecture proof passed; native GUI and Rust core implementation in progress.** The selected first platform is macOS with SwiftUI/AppKit, backed by a reusable Rust core. The earlier combined Tauri/IntelliJ planning and mockups have been replaced by three delivery specifications.

| Delivery | Outcome | Review documents |
|---|---|---|
| **SPEC-001 · Local macOS workbench** | Project/spec tree, automatic configured-directory discovery, tree search, reading and formatted discussions, local Codex/skills, inline proposals, direct iterations with Keep/Undo and history. No peer networking. | [Requirements](.specs/SPEC-001-local-macos-workbench/requirements.md) · **[Review v1 design](.specs/SPEC-001-local-macos-workbench/design.md)** · [Delivery increments](.specs/SPEC-001-local-macos-workbench/tasks.md) |
| **SPEC-002 · Live macOS collaboration** | Invited LAN sessions, roles, shared discussions/revisions, durable guest copies, named cursors and Follow. | [Requirements](.specs/SPEC-002-live-macos-collaboration/requirements.md) · [Design boundary](.specs/SPEC-002-live-macos-collaboration/design.md) · [Roadmap](.specs/SPEC-002-live-macos-collaboration/tasks.md) |
| **SPEC-003 · Portable and offline collaboration** | Native Windows delivery, editable private offline copies with reviewed reconciliation, and the optional external Codex review connection. | [Requirements](.specs/SPEC-003-portable-offline-collaboration/requirements.md) · [Design boundary](.specs/SPEC-003-portable-offline-collaboration/design.md) · [Roadmap](.specs/SPEC-003-portable-offline-collaboration/tasks.md) |

V1's sidebar automatically discovers specs under **`.specs` and `specs`** in each added project. Directories are configurable per project. Native search filters **All / Projects / Specifications**, retains parent context and never changes the open document or draft merely because a row is filtered out.

The application interface uses native windows, project navigation, menus, controls, settings and keyboard/accessibility behavior. A contained renderer handles Markdown/Mermaid documents and formatted agent messages. Code must follow Rust and Swift idioms, cohesive module ownership and concise type/contract documentation; see [AGENTS.md](AGENTS.md).

The v1 design defines six reviewable increments, M0–M5. M0 first proves the native dependencies, provider confinement and source/storage primitives. The user selected a CLI-only SwiftPM build. A compatible CLI toolchain, native runtime checks and a proven Codex execution policy remain prerequisites. A design document or unsupported CLI schema is not evidence that the agent workbench functions. The user authorized all v1 increments (M0–M5); each prerequisite proof still must pass before dependent implementation. Later specifications are not included.

## Build and run the native app

The current M1 build targets Apple Silicon macOS 14 or later and has been exercised on macOS 15.1. It uses Rust 1.98.1, Swift 6, Python 3.11+ and Apple's Command Line Tools; a full Xcode installation is not required. The checked-in locks and vendored renderer/SQLite inputs define the build. Cargo dependencies must already be available locally; the build runs offline.

```sh
CARGO_BIN="$HOME/.cargo/bin/cargo" ./scripts/build-app.sh
open ".build/Peer Spec.app"
```

The app stores local state in `~/Library/Application Support/PeerSpec`; specification files stay in the folders you select. To try the app with separate disposable local state:

```sh
open -n ".build/Peer Spec.app" --args --data-directory "$PWD/.build/demo-data"
```

This increment provides native project/specification navigation, scoped tree filtering, specification-location settings, exclusive Add Specification creation, Markdown/Mermaid reading and exact source access. Human chats now include autosaved drafts, formatted/source transcripts and shared detached composers. Anchored discussions, local Codex runs, proposals and Keep/Undo are still being implemented; see the [current task checklist](.specs/SPEC-001-local-macos-workbench/tasks.md). The local app is ad-hoc signed for testing; distribution signing is not claimed.

[Traceability](TRACEABILITY.md) maps all former requirements/scenarios to the three deliveries and identifies intentional scope changes. [Validation](VALIDATION.md) records the planning checks and remaining execution prerequisites. Old framework/plugin material was removed from the active project after a verified recovery copy outside it; no sibling project or installed skill was modified.

Project rows provide Rename and Remove from Opened Projects. Removal preserves source and local history; Add Project reopens the same verified folder. Source identities use persistent volume/file IDs so a remount does not create a false replacement. Existing identities upgrade when their prior evidence verifies; ambiguous legacy records remain retained and explicitly unverified.

After building, run `./scripts/test-native-conversations.sh` for conversation state/bridge checks and `./scripts/test-native-projects.sh` for project lifecycle and real FSEvents checks. `python3 scripts/test-identity-remount.py` verifies source/catalog/history through an actual disposable APFS remount. The tests use isolated local data; see [project and identity evidence](.specs/SPEC-001-local-macos-workbench/evidence/reports/project-controls-identity.md) for the separate native control walkthrough and remaining acceptance work.
