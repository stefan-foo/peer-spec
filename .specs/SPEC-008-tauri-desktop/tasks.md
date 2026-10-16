# Implementation Tasks — SPEC-008 Tauri desktop app

## Status and how to read this file

Status (2026-10-16 review): approved 2026-10-05; implemented on Windows, partly on macOS, not on Linux. The original worklist was a 275 KB log with a checkbox per target; its per-commit notes, validation transcripts and the checkboxes (which were never kept current) were removed. This file records the state of each task and what is open; the tests and decisions are in [requirements](requirements.md) and [design](design.md), and the code and `scripts/e2e` scenarios are the evidence of what runs. States: **Done** (implemented and exercised on Windows unless noted), **Partial** (what remains is named), **Open**, **Withdrawn**, **Moved**. Unless a row says otherwise, Linux and macOS verification of a task has not been done.

Inputs: [requirements](requirements.md), [design](design.md), ADR-001 and ADR-003–006, [SPEC-007](../SPEC-007-core-foundations/requirements.md) (implemented and read-only). Hosts: Windows 11 is the development host (the repository sits inside OneDrive, so builds use a target directory outside it); the Ubuntu 24.04 machine and Mac sessions are not available routinely; hosted CI runs the gate and core tests.

## Gates

- **G1 Design approval** passed 2026-10-05 (D15–D27). **G3 user decisions** were taken 2026-10-05 and later (D28–D43). **G4 dependencies:** standing approval for MIT, Apache-2.0, BSD-2/3-Clause, ISC and Zlib dependencies that pass the gate (D27, D30), recorded in `supply-chain/approvals.toml`.
- **G2 SPEC-007 exit evidence** and **G5 environments** (an Ubuntu machine, a Mac, signing identities) are open.

## Carried from SPEC-007

| Task | State |
|---|---|
| C1 macOS verification of SPEC-007 (full core suite, CI macOS job) | Open for the core; the native-app part is dropped (the native app is unmaintained, D3). |
| C2 REQ-050.9 budgets on macOS | Open. |
| C3 Parity-ledger baseline (`.specs/PARITY-LEDGER.md`) | Open as a SPEC-008 gate; the ledger columns for Tauri were not filled. |
| C4 Interface DTO completeness (`wire` module, D28) | Done. |

## Increment 0 — proofs and gates

| Task | State |
|---|---|
| T0.1 Line endings (`.gitattributes`, LF) | Done. |
| T0.2 Dependency gate (`scripts/dependency-gate.py`, `deny.toml`, `supply-chain/`) | Done; passes for both Cargo workspaces. Linux runs in the CI gate job. |
| T0.3 CI skeleton and toolchain targets (`cross-platform.yml`) | Done; Clippy and core-test jobs were non-blocking and the workflow ran only after pushes. |
| T0.4 Proof harness (`scripts/proof.py`, evidence layout) | Done. |
| T0.5 P1 deny-within-broad-read on Linux and macOS | Open. |
| T0.6 P2 Codex Windows sandbox | Done: [proof-p2-windows](evidence/proof-p2-windows.md). |
| T0.7 P8 executable resolution | Done on Windows and macOS; Linux open. |
| T0.8 P7 Git neutralisation | Done on Windows with Git 2.42; the Git 2.36 run and `%PROGRAMDATA%\Git\config` are open. |
| T0.9 Codex tool-class inventory | Done: [codex-tool-classes](evidence/codex-tool-classes.md). |
| T0.10 P5 content-surface proof | Done on Windows; Linux (IME, screen reader) and macOS open. |
| T0.11 Linux package contents (`.deb`, renderer sandbox) | Open. |

## Increment 1 — portable core

| Task | State |
|---|---|
| T1.1 Platform module extraction (`platform/`, ADR-006, `check-platform-boundary.py`) | Done; macOS-verified. |
| T1.2 OS facts and the ADR-006 function set | Partial: OS metadata names (`.DS_Store`, `Thumbs.db`, `desktop.ini`) done; the credential-location catalog lives in the containment policy; the skill-digest executable-bit decision is open. |
| T1.3 Reviewed SQLite on every target (`tools/sqlite-build`) | Done on Windows and macOS; Linux open. |
| T1.4 Canonical specification paths (`SpecPath`) | Done. |
| T1.5 Path normalization at OS, Git and provider boundaries | Done on Windows and macOS. |
| T1.6 Linux platform module (`linux-v1` identity, `openat2`, `renameat2`) | Open. |
| T1.7 P3 Linux identity matrix | Open. |
| T1.8 Windows identity, traversal and names (`windows-v1`, reparse policy, 8.3 aliases, case collisions, surrogates) | Done; read-only access for unadmitted volumes is open (they are refused). |
| T1.9 Windows writes, durability and permissions (no-replace rename, DACL, bounded sharing retries) | Done. |
| T1.10 Windows application steps (4a/4b journal rows, recovery) | Done; crash injection at every row passes. |
| T1.11 Windows identity matrix and P4 evidence | Open. |
| T1.12 Cloud placeholders and P6 | **Withdrawn** (D43): cloud files are ordinary files; the placeholder code was removed. |
| T1.13 Inventory robustness (per-entry warnings, invalid names) | Done. |
| T1.14 Data directory on Windows and Linux (network refusal, Start fresh sibling lock) | Done on Windows; Linux open. |
| T1.15 Leases (`RunLease`, `TemporaryFilesLease`) | Done on Windows (SCN-251 test); Linux open. |
| T1.16 Core file-event source (`notify`, returning roots re-armed) | Done; macOS-verified. |
| T1.17 Provider and Git process ownership (Job Object, bounded waits and drop) | Done on Windows; the Unix SIGTERM step for providers, group kill after reap and Linux `pidfd` are open. |
| T1.18 Portable fake provider and portable tests (`fake-codex`, isolated Git) | Done; three legacy test gates still need decisions (approved read roots, Windows absolute citations, post-reply suggestion presentation). |
| T1.19 Git hardening (policy flags, environment allowlist, fetch rules) | Done; macOS-verified. |
| T1.20 Git operations (progress, cancel, lock report) | Done; macOS-verified. |
| T1.21 Persisted-format upgrade 11 → 12 and project trust (D18, D39) | Done; later specifications extended the upgrade chain. |
| T1.22 Provider seam (`ProviderKind`, `ModelRef`, `compact_context`) | Done. |
| T1.23 Containment policy (catalog, versioning, notice, instructions) | Done; no environment filtering (user decision). |
| T1.24 Enforcement matrix and `peer-spec-probe` | Done on Windows; the MCP switch finding (`-c mcp_servers={}` does not disable the user's servers) is handled by refusing turns, a provider-behavior decision for the user is open. macOS and Linux probes unrun. |
| T1.25 Provider executable resolution | Done on Windows; macOS order changed to the design's. |
| T1.26 Reference opening policy (`OpenInEditor`, `RevealOnly`) | Done. |
| T1.27 Mac session A: native-app adoption and macOS proofs | **Withdrawn** (the native app is unmaintained). |
| T1.28 Core CI on three targets and the failure-path tests | Open. |
| T1.29 Measurements on Windows and Linux | Open. |
| T1.30 Documentation for increment 1 | Partial: `docs/features` entries and AGENTS.md Windows commands exist; the README policy statement was not checked. |

## Increment 2 — Tauri read workbench

| Task | State |
|---|---|
| T2.1 Host crate and scaffolding (Tauri 3, CEF, `tools/cef-fetch`) | Done on Windows. |
| T2.2 Command layer and generated bindings (`specta-typescript`, hand-written wrappers) | Done. |
| T2.3 Change feed and entity cache | Done. |
| T2.4 Content surface (opaque-origin iframe, CSP, renderer and asset protocols) | Done on Windows. |
| T2.5 Renderer hardening and engine tests | Partial: hardening done in the shared renderer; engine tests on CEF/WebKit, the transcript surface and the vendored-library bundle recipe open. |
| T2.6 Design system (tokens, per-OS layer) | Done; adopting React Aria Components for all controls is open. |
| T2.7–T2.11 Shell, projects and catalog, reader, repository inspection, settings and disclosures | Done on Windows, redesigned by SPEC-015; trust, multi-window, command palette and the reader additions followed. |
| T2.12 Test harness | Partial: Vitest and the CDP end-to-end runner (`scripts/e2e`, debug builds only) run on Windows and replaced the tauri-driver plan; Linux and macOS drivers open; ledger columns not filled. |

## Increment 3 — discussions and agents

| Task | State |
|---|---|
| T3.1 Discussions and transcripts | Done on Windows (reworked by SPEC-014 and later specifications). |
| T3.2 Composers and submission | Done. |
| T3.3 Agent runs (questions, steering, refinement, matrix and weakest label) | Done. |
| T3.4 Editing coordination (Activity, modes) | Done, simplified by D41. |
| T3.5 Quit flow (`prepare_shutdown`) | Done. |
| T3.6 Agent ledger evidence | Open. |

## Increment 4 — review and recovery

| Task | State |
|---|---|
| T4.1 Proposal review | Done (SPEC-016 changed derivation and added Revert). |
| T4.2 Recovery blockers | Done. |
| T4.3 Repository mutations (fetch, switch, worktrees) | Done. |
| T4.4 Review and recovery ledger evidence | Open. |
| T4.5 Queue simplification (D41) | Done. |

## Increment 5 — team pilot

| Task | State |
|---|---|
| T5.1 Licences, notices and SBOM (`scripts/release-inventory.py`) | Done and tested on Windows. |
| T5.2 Packaging | Partial: unsigned per-user NSIS installer for Windows (`scripts/package-windows.ps1`, see [installation and upgrade](../../docs/features/installation-and-upgrade.md)); the Linux `.deb` and the macOS `.dmg` are open. |
| T5.3 Signing (Authenticode, Developer ID with notarization, GPG checksums) | Open; needs the user's identities. |
| T5.4 Updater | **Moved** to [SPEC-013](../SPEC-013-desktop-updater/tasks.md) (D40). |
| T5.5 Network discipline | Done on Windows by code audit (no HTTP client, WebSocket, updater or telemetry dependency); `scripts/check-idle-network.ps1` exists, an idle run against the installed app is not recorded. |
| T5.6 Diagnostics export (`<data>/logs/peer-spec.log`, redaction tests) | Done on Windows. |
| T5.7 Accessibility, input and scaling checks | Open. |
| T5.8 Mac session B: signing, notarization, installed-app checks | Open. |
| T5.9 Legal review handoff | Open. |
| T5.10 Ledger completion and pilot readiness | Open. |
| T5.11 Documentation (AGENTS.md Tauri section, `docs/features`, README) | Partial. |

## Completion checks (all open except as noted)

- Core tests pass on Windows, Linux and macOS in CI (T1.28).
- The Tauri app builds on three targets and the end-to-end runner passes on Windows (done) and Linux.
- Every proof has a report with its decision (P1 and P3 do not).
- Every parity-ledger row has a disposition.
- Signed installs, and installing a newer release over an existing one, work on three targets (in-app updates are SPEC-013).
- `docs/features`, README and AGENTS.md are updated.
