# peer-spec

A native application for developing and reviewing implementation specifications with local coding agents. This directory is the project root. Canonical specification files live in their projects; the app adds navigation, discussions, agent authoring and checked source history.

**Current status: v1 implementation authorized; M0 architecture proof passed; native GUI and Rust core implementation in progress.** The selected first platform is macOS with SwiftUI/AppKit, backed by a reusable Rust core. The earlier combined Tauri/IntelliJ planning and mockups have been replaced by three delivery specifications.

| Delivery | Outcome | Review documents |
|---|---|---|
| **SPEC-001 · Local macOS workbench** | Project/spec tree, automatic configured-directory discovery, tree search, reading and formatted discussions, local Codex/skills, inline proposals, direct iterations with Keep/Undo and history. No peer networking. | [Requirements](.specs/SPEC-001-local-macos-workbench/requirements.md) · **[Review v1 design](.specs/SPEC-001-local-macos-workbench/design.md)** · [Delivery increments](.specs/SPEC-001-local-macos-workbench/tasks.md) |
| **SPEC-002 · Live macOS collaboration** | Invited LAN sessions, roles, shared discussions/revisions, durable guest copies, named cursors and Follow. | [Requirements](.specs/SPEC-002-live-macos-collaboration/requirements.md) · [Design boundary](.specs/SPEC-002-live-macos-collaboration/design.md) · [Roadmap](.specs/SPEC-002-live-macos-collaboration/tasks.md) |
| **SPEC-003 · Portable and offline collaboration** | Native Windows delivery, editable private offline copies with reviewed reconciliation, and the optional external Codex review connection. | [Requirements](.specs/SPEC-003-portable-offline-collaboration/requirements.md) · [Design boundary](.specs/SPEC-003-portable-offline-collaboration/design.md) · [Roadmap](.specs/SPEC-003-portable-offline-collaboration/tasks.md) |

V1's sidebar automatically discovers specs under **`.specs` and `specs`** in each added project. Directories are configurable per project. Native search covers **all projects and specifications** without a scope selector, retains parent context and never changes the open document or draft merely because a row is filtered out.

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

The current build provides native project/specification navigation, magnifier-activated all-catalog search, specification-location settings, exclusive Add Specification creation, Markdown/Mermaid reading, JSON/YAML source access and reader zoom. Global and inline discussions use retained anchors, autosaved drafts, formatted/source transcripts and shared detached composers. Compact Codex model/reasoning controls and exact existing-file proposals are connected. Comments post independently; separate Ask agent and Request edit actions use captured posted discussion versions, with checked suggestions requiring acceptance. Real core/provider Ask, follow-up, inline proposal acceptance and revised-proposal rejection pass. Native proposal diff/preview/Accept and reader refresh pass with disposable test data; the complete native agent workflow, broader source history and Keep/Undo remain incomplete; see the [current task checklist](.specs/SPEC-001-local-macos-workbench/tasks.md) and [reader/discussion/Ask evidence](.specs/SPEC-001-local-macos-workbench/evidence/reports/reader-discussions-ask.md). The local app is ad-hoc signed for testing; distribution signing is not claimed.

[Traceability](TRACEABILITY.md) maps all former requirements/scenarios to the three deliveries and identifies intentional scope changes. [Validation](VALIDATION.md) records the planning checks and remaining execution prerequisites. Old framework/plugin material was removed from the active project after a verified recovery copy outside it; no sibling project or installed skill was modified.

Project rows provide Rename and Close Project. Closing preserves source and local history; Add Project reopens the same verified folder. Active Codex turns block project closure until explicitly stopped or completed. Source identities use persistent volume/file IDs so a remount does not create a false replacement. Existing identities upgrade when their prior evidence verifies; ambiguous legacy records remain retained and explicitly unverified.

After building, run `./scripts/test-native-reader.sh` for bounded exact diffs and the real WebKit selection callback, `./scripts/test-native-conversations.sh` for conversation state/bridge checks and `./scripts/test-native-projects.sh` for project lifecycle and real FSEvents checks. `python3 scripts/test-identity-remount.py` verifies source/catalog/history through an actual disposable APFS remount. The tests use isolated local data; see [project and identity evidence](.specs/SPEC-001-local-macos-workbench/evidence/reports/project-controls-identity.md) for the separate native control walkthrough and remaining acceptance work.

View → Appearance offers System, Light and Dark across native and rendered surfaces. The Markdown gutter plus opens a comment beneath its block. Discussions and unposted drafts have checked Delete actions; source files and immutable run/proposal/source history remain retained. Provider model discovery begins at app startup, while agent turns still require Ask agent or Request edit. See [appearance and deletion validation](.specs/SPEC-001-local-macos-workbench/evidence/reports/appearance-and-discussion-deletion.md), including the schema v12 migration and remaining native pilot checks.

Empty discussion composers stay in memory only while an editor is open; closing the last editor removes an empty unposted draft from the workspace. Draft autosave begins with non-whitespace comment text; clearing an unposted draft removes its saved content, while clearing an unsent reply preserves the posted discussion and its history.

The discussion browser opens located inline threads directly at their source and closes itself. Global and unattached threads remain readable in the browser; Open in Window is an optional secondary menu action.

The project tree shows currently available specifications. Missing roots and specs reconcile quietly after filesystem changes; retained records are available from Projects → … → Specification Archive. Returning folders reuse history only when their filesystem identity verifies. Recreated folders appear separately, preserving the old history in the archive. The archive retains existing discussions and captured history, not uncaptured source files; bulk archive deletion is not yet implemented.

Inline discussions now open in a native overlay below the selected passage without expanding the document. The card aligns with the source block and stays directly beneath it while scrolling, with a compact composer and independently scrolling transcript.

The reader toolbar’s Open split button opens the selected file in the last chosen external application, or its macOS default initially. Its menu offers installed editors (including IntelliJ IDEA and VS Code), other registered applications, an application chooser and Finder. Selecting a destination saves it immediately across sessions without opening the file. Only the main Open button launches the selected application (or reveals the file in Finder); external launch errors remain visible.

Codex agents inspect the whole live repository, including uncommitted files, without manual context selection. Runs start from the specification directory and use Codex's normal AGENTS.md discovery. Ask and Request edit keep repository files read-only; exact specification captures still protect reviewed proposal acceptance. Codex continuity persists across Ask actions and provider processes. The discussion menu offers Start new agent context when an explicit replacement is needed; unavailable or incompatible threads never fall back automatically. The instruction toggle remains removed.

The toolbar notification bell counts unread agent completions across loaded discussions for the current app session. Clicking a completed answer or suggestion opens its originating discussion and reveals an attached source passage, including across specifications. The discussions browser also explicitly scrolls to a selected inline thread, even when reopening the same thread. Notifications do not accept proposals or resolve discussions; OS banners and notification history across restart are not included.
