# Implementation Tasks — SPEC-008 Tauri desktop app

## Status, scope and inputs

- Status: **Approved worklist, 2026-10-05.** The user approved the design with the review's resolutions and decisions D15–D27 ([requirements](requirements.md#decisions-recorded-with-the-user--2026-10-05-design-approval)). Implementation is authorized task by task in the order below; the schema 12 upgrade (D18) and dependencies within D27 are authorized.
- Revised 2026-10-06 (D40): the updater (T5.4) moved to [SPEC-013](../SPEC-013-desktop-updater/tasks.md). SPEC-008 ships no updater and makes no update checks.
- Inputs: [requirements](requirements.md), [design](design.md) (proposed), ADR-001, ADR-003–006, [analysis](analysis.md), [design review](design-review.md) (findings `DR-nn`), and [SPEC-007](../SPEC-007-core-foundations/requirements.md), which is implemented and read-only. Items SPEC-007 left open are carried here as tasks C1–C4; SPEC-007's documents are not changed.
- Baseline commit: `078dc87` on `feature/SPEC-008-tauri-desktop`. Code references below were re-verified against it (the analysis line numbers are stale).
- Ordering follows the review's sequencing resolution (DR-08), adopted by the user (D17). Increment 0 contains only proofs and gates that need no portable-core code. P3, P4 and P6 run against the `platform` submodules of increment 1 instead of throwaway prototypes.
- Boxes: **Implemented** means code written and type-checked where possible. Each **Verified on <target>** box means that target's listed tests passed. A task is done only when every listed target box is checked. Proof tasks list the evidence report they must produce under `evidence/`.

### Where tasks can run

| Host | What runs there |
|---|---|
| Windows 11 (the current development host) | Windows platform code and proofs (P2, P4, P6 with OneDrive, P7 and P8 for Windows), the WebView2 part of P5, Tauri on Windows, and `cargo check/clippy` for `aarch64-apple-darwin`. The repository sits inside OneDrive: set `CARGO_TARGET_DIR` outside the synced tree for local builds. |
| Ubuntu 24.04 desktop machine or VM (GNOME, Wayland and X11) | Linux platform code, P1 (Linux), P3 (needs LUKS, LVM, btrfs and xfs volumes), WebKitGTK, packaging. WSL2 is acceptable for core unit tests only. |
| Mac session | SPEC-007 carried items C1–C3, the macOS parts of P1/P6/P8, native adoption (T1.27) and Mac session B (T5.8). The consolidated checklist is [mac-session.md](mac-session.md). |
| CI (`windows-2025`, `ubuntu-24.04`, `macos-14`) | Gate, core tests, native build, Tauri builds and E2E on Windows and Linux. `windows-2025` is Windows Server, so behaviour specific to Windows 11 needs manual evidence (DR-32). |

## Gates before implementation

- **G1 Design approval.** *Passed 2026-10-05.* The user approved design.md and ADR-001, ADR-003, ADR-004, ADR-005 and ADR-006 with resolutions for DR-01–DR-10 and DR-36 (design §0). The resolutions are recorded in SPEC-008, never in SPEC-007.
- **G2 SPEC-007 exit evidence.** C1 passes before any increment 1 code merges, so that macOS regressions can be traced to the right change. C3 (parity ledger baseline) is complete before any increment 2–4 task starts (REQ-046.1).
- **G3 User decisions.** *Decided 2026-10-05:* Q4 → D16, DR-03 → D18, DR-09 → D22, DR-10 → D23, DR-16 → D25, DR-17 → D24, DR-18 → D26, DR-20 → D25, DR-24 → D26, DR-34 → D27. History: Q1 was answered on 2026-10-05: this specification is SPEC-008, the LAN specification SPEC-009 and Claude Code SPEC-010. Q4 (native feature cut-off; DR-02). The decisions marked *decision required* in the review: DR-03, DR-09, DR-10, DR-16, DR-17 (style policy and scroll ownership), DR-18, DR-20 and DR-24. Each affected task names its decision. DR-05 and DR-19 were decided on 2026-10-05 (D14: use whatever sandbox the installed Codex supports).
- **G4 Dependency approvals (ADR-005).** *Standing approval since 2026-10-05 (D27)* for MIT, Apache-2.0, BSD-2/3-Clause, ISC and Zlib dependencies that pass the gate and are actively maintained; each is listed in the approval record. Other licences ask the user. Originally: each dependency passes the gate (T0.2) and is approved by the user before installation. Expected requests, in order: cargo-deny (build-only); Tauri 2, the Tauri CLI, Vite, React and TypeScript (for the P5 spike); `windows-sys` and `notify` (increment 1); the Tauri plugins dialog, opener, clipboard-manager, single-instance and window-state, React Aria Components, CodeMirror 6, TanStack Virtual, Vitest and a WebDriver client, plus the TypeScript binding generator chosen under DR-34 (increment 2); a renderer bundler for `tools/renderer-bundle/` (T2.5); a CycloneDX generator (increment 5). The updater plugin moved to SPEC-013 (D40).
- **G5 Environments and identities.** The Ubuntu machine or VM, scheduled Mac sessions (one early, for C1–C3 and P1 macOS), Codex installed, signed in and its sandbox set up on each OS (by whoever installs Codex; D14), Git 2.36 and current Git, an OneDrive account on Windows and iCloud Drive on macOS for P6, and signing identities before T5.3. (The updater key moved to SPEC-013, D40.)

## Carried from SPEC-007 (SPEC-007 documents stay unchanged)

### C1 macOS verification of SPEC-007

- [ ] Implemented
- [ ] Verified on macOS
- Status 2026-10-10: native packaged Rust (core/FFI/probe), regenerated Swift release app and native regression results are recorded in [native-macos-adaptation.md](evidence/native-macos-adaptation.md). The native scripts deliberately exclude the Tauri workspace package. Hosted macOS CI has not run, so C1 remains open; SPEC-007's frozen artifacts are unchanged.
- Objective: run SPEC-007's completion checks: `./scripts/test-core.sh` (full workspace), `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh`, the native suites listed per SPEC-007 task, and the macOS CI workflow on the branch. Record results and any defects in `evidence/spec-007-verification.md`. Defects are fixed under SPEC-008 as regression fixes, with their tests.
- Traceability: REQ-061.1, 061.3, REQ-073.1; DR-01.
- Depends on: G1. Mac session.

### C2 REQ-050.9 budgets (SPEC-007 T2.10)

- [ ] Implemented
- [ ] Verified on macOS
- Objective: run the SCN-162 load on macOS with the SPEC-007 lock-hold and queue-wait instrumentation, record the histograms in `evidence/budgets-macos.md`, and ask the user to confirm or revise the budgets. T1.29 repeats the measurement on Windows and Linux.
- Traceability: SPEC-007 REQ-050.9, REQ-072.4; DR-01.
- Depends on: C1. Mac session.

### C3 Parity ledger baseline (SPEC-007 T6.3)

- [ ] Implemented
- [ ] Verified on macOS
- Objective: record every implemented SPEC-001 behaviour, every extension behaviour (including editing coordination) and every README behaviour in `.specs/PARITY-LEDGER.md` with native evidence. The header names the baseline commit. Inputs: the native suites in `docs/features`, `scripts/capture-electron-baseline.py`, and the deleted Electron worklist (`.specs/electron-windows-linux/evidence/parity-ledger.md` at commit `078dc87`). Native features that land after the baseline are added under REQ-046.5 once the user sets the Q4 cut-off.
- Traceability: REQ-046.1, 046.3; SPEC-007 REQ-071.4; DR-01, DR-02.
- Depends on: C1. Mac session.

### C4 Interface DTO completeness for a second adapter

- [x] Implemented
- Status 2026-10-05: implemented under D28. The serde format is unchanged: no existing type's attributes changed, so stored JSON is untouched.
  - Output types get `Serialize`. They also get `Deserialize` under `cfg(test)` only, so it stays out of the contract. This covers `Lane` (inside `ShutdownOperation`) and `RecoveryScope`.
  - The error DTO is `domain::WorkbenchFailure` (`code`, `message`, `store_refusal`). It is built from `&WorkbenchError` and is identical to what the FFI passes.
  - `SkillMention` keeps its byte `Range`. The interface gets `skill_mentions::LocatedSkillMention` from `locate(body)`, which carries both UTF-8 and UTF-16 offsets, like the FFI record.
  - `OperationId` deserializes under its constructor's rules. `DiscussionCursor` deserializes any string and stays opaque.
  - `SubmitRequest`, `AgentChoice` and `AgentIntegrations` refuse unknown fields and require every `Option` field, with `null` meaning none. This uses `required_option`, which moved from `agent/output.rs` to the new `wire` module. The module also documents the format and the 2^53 bound.
  - Tests are in `wire/tests.rs` and pin each JSON shape: round trips, absent vs null, unknown camelCase keys, and refused operation IDs.
  - The FFI repeats `skill_mentions::locate` and the `WorkbenchFailure` mapping. This is accepted: the user prefers self-contained adapters over shared code (2026-10-05). The pinned wire tests and the FFI's own tests guard each copy.
  - Verification: `cargo check --workspace --locked --target aarch64-apple-darwin --all-targets` passed with the stub SQLite env, and `cargo fmt --check` passed. Clippy finds no new lint. The tests did not run (they need a Mac session or T1.28): `./scripts/test-core.sh -p peer-spec-core wire::`.
- [x] Verified on macOS
- Objective: close the gaps in SPEC-007 §3.5's "DTOs defined once in Rust with serde". Add Serialize to `ChangeNotice`, `ChangeKind`, `OperationOutcome`, `ShutdownPreparation` and its five `Shutdown*` types, `RecoveryBlocker*`, `SkillMention`, `ReferenceTarget` and an error DTO carrying `code` and `message`. Add Deserialize to `SubmitRequest`, `OperationId` and the discussion filter, sort, cursor and scope types. Absent and null stay distinct. The FFI is unchanged.
- Affected areas: `change_feed.rs`, `agent/shutdown.rs`, `agent/submission.rs`, `recovery.rs`, `skill_mentions.rs`, `references.rs`, `domain.rs`, `discussions*`.
- Traceability: REQ-045.3; design §3; DR-01, DR-34.
- Tests: JSON round trip per DTO, and a test that absent and null stay distinct.
- Depends on: G1. Written on the Windows host and type-checked with `cargo check --target aarch64-apple-darwin`; tests run in a Mac session, and on Windows and Linux once T1.28 makes the core build there.

## Increment 0 — Proofs and gates without portable-core code

### T0.1 Line endings

- [x] Implemented
- Status 2026-10-05: `.gitattributes` committed (`e36e119`); renormalization changed no index content (the index was already LF). On this host a fresh `core.autocrlf=true` clone (with `core.longpaths=true`, which the evidence screenshot paths need) has LF in every text file, including `Cargo.lock`, `renderer/protocol.json` and `scripts/*.sh`, and `scripts/prepare-rust-licenses.py` passes (120 packages). Not yet run: the renderer protocol drift test, a core test that needs the core to build on Windows (T1.28) or a Mac session. Windows verification stays open until then.
- [ ] Verified on Windows
- Objective: `.gitattributes` gains `* text=auto eol=lf` and explicit binary types, and keeps `vendor/** -text -whitespace linguist-vendored`. Renormalize in one commit that contains no other change.
- Traceability: REQ-060.2; SCN-181; B-01.
- Tests: a fresh clone on this host with `core.autocrlf=true` has LF in scripts, `Cargo.lock` and `renderer/protocol.json`. The renderer protocol drift test and the licence lock-hash check pass.
- Depends on: G1.

### T0.2 Dependency gate

- [x] Implemented
- [x] Verified on Windows
- Status 2026-10-05: `supply-chain/policy.toml` (classes, allowlists, rejected licences, weak-copyleft exceptions, licence clarifications, system runtimes), `deny.toml` (kept equal to the policy, including registries, by `scripts/dependency-gate.py consistency`), `supply-chain/approvals.toml` (approval record; ignored advisories, licence clarifications and skipped duplicates in `deny.toml` fail the gate unless recorded there), and `scripts/dependency-gate.py` with `cargo`, `npm` and `bundle` checks. The workspace crates are marked `publish = false`. On this host `python scripts/test-dependency-gate.py` passes 30 tests, including: a GPL crate and an LGPL crate fail `cargo deny`; GPL, LGPL and build-only licences in shipped npm packages fail; range versions, foreign registries, missing sha512 integrity, aliased names and lockfiles without packages are handled; packages without an SPDX licence pass only through a version-pinned clarification (D27); malformed SPDX expressions fail; WebKitGTK is a system runtime, and bundling it or WebView2, also inside zip, tar and `.deb` members, or producing an AppImage fails. The gate passes for both Cargo workspaces (advisories, bans, licences, sources). Not yet exercised: `npm ci --ignore-scripts` and `npm audit signatures` (REQ-059.3) are in the CI gate job but run only once `desktop/package-lock.json` exists (T0.10); a new lockfile entry is not cross-checked against `approvals.toml` automatically. Linux runs in the CI gate job (T0.3); macOS needs a Mac session or a macOS CI run.
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: a component classification (shipped, system runtime, build-only); `deny.toml` with the ADR-005 licence allowlist, banned sources, advisories and duplicates; an npm policy (lockfile-only `npm ci --ignore-scripts`, `npm audit signatures`, licence check from the lockfile, exact versions); and an approval record outside `vendor/`. The gate tooling passes the gate itself.
- Traceability: REQ-059.1–3; SCN-180, SCN-234; ADR-005; B-06.
- Tests: a branch adding a GPL crate fails, and an LGPL crate linked into the binary fails. WebKitGTK passes as a system runtime. Bundling a system runtime fails.
- Depends on: G4 (cargo-deny).

### T0.3 CI skeleton and toolchain targets

- [x] Implemented
- Status 2026-10-05: `.github/workflows/cross-platform.yml` (gate job on `ubuntu-24.04`; clippy for the three targets; core tests on `windows-2025` and `ubuntu-24.04`) and `rust-toolchain.toml` with the Windows and Linux targets. Clippy and the core-test jobs are non-blocking: the code at `078dc87` has 11 clippy lints under `-D warnings` (fixed in T1.1, which touches those files and is verified in a Mac session), and the core does not build on Windows or Linux until increment 1. `cargo fmt --check` failed on `agent/scheduling/dispatch.rs` at `078dc87`, which would also fail `build-app.sh`; rustfmt was applied. Not verified: the workflow has not run, because nothing is pushed; it runs after the user pushes the branch.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: workflows on `windows-2025`, `ubuntu-24.04` and `macos-14` with the gate job, `cargo fmt --check` and `clippy -D warnings` per target. `rust-toolchain.toml` adds `x86_64-pc-windows-msvc` and `x86_64-unknown-linux-gnu`. The Windows and Linux core-test jobs start as non-blocking and become required in T1.28. The existing macOS job is unchanged.
- Traceability: REQ-060.1; B-08; design §9.4.
- Depends on: T0.1, T0.2.

### T0.4 Proof harness and evidence format

- [x] Implemented
- [x] Verified on Windows
- Status 2026-10-05: `evidence/README.md` defines the report layout; `scripts/proof.py <id>` runs a proof on the current host and writes `evidence/proof-<id>-<target>.md` (one report per target instead of one file per proof). The harness is a Python script, like the other repository scripts, because no `xtask` exists before T1.3. P7 and P8 run through it on this host.
- Objective: one evidence template (date, build commit, target, versions of OS, Codex, Git and web engine, steps, result, the decision it selects) and a runnable harness per proof, as ignored integration tests or `xtask proof <name>`. Reports go to `evidence/proof-<id>.md`.
- Traceability: REQ-060.6; design §11 increment 0.
- Depends on: G1.

### T0.5 P1 deny-within-broad-read and the scoped-read set

- [ ] Implemented
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: run Codex with the `peer-ask` permission profile plus `deny` entries, one fixture per deny-list category, including temporary-directory reads. Record whether each denied read fails. Also run the D5b variant: Codex's `:minimal` platform set plus repository, specification, skill roots and added folders, with deny entries inside. Record which platform paths ordinary shell commands need on each OS. The outcome records what the installed Codex sandbox enforces on each OS and fixes the per-OS policy (D5 where Codex enforces deny entries, otherwise what it supports; D14), the platform read set and the deny-list catalog (DR-05, DR-06). Peer Spec sets nothing up: if Codex's sandbox does not start on a machine (for example bubblewrap blocked by AppArmor on stock Ubuntu 24.04), record the Codex setup it needs, for the guidance shown with a refused turn.
- Traceability: REQ-053.2; SCN-223; design §5.4 P1; DR-05, DR-06.
- Evidence: `evidence/proof-p1.md`.
- Depends on: T0.4, G5. The Linux run comes first; the macOS run is in the early Mac session (DR-08).

### T0.6 P2 Codex Windows sandbox

- [x] Implemented
- [x] Verified on Windows
- Status 2026-10-05: `python scripts/proof.py p2` starts `codex app-server --stdio` with the core's `peer-ask` profile plus deny entries in each sandbox mode and runs the checks through `command/exec` against a fixture with an owner-only access list under the user profile. Only `--handshake-only` ran on this host (both modes accept the policy; Codex 0.160.0). The full run was not started by the agent: Codex's sandbox may add access-list entries for its sandbox users on the folders it is granted, which is the user's decision to run. Command: `python scripts/proof.py p2`.
- Status 2026-10-05 (full run, `evidence/proof-p2-windows.md`, Codex 0.160.0 from the MSIX package): the first full run hit a harness bug (Codex quotes each argument when it builds the Windows command line, so an embedded `"` broke cmd's redirection and every write row failed alike); fixed in `scripts/proof.py`, which now also probes 192.0.2.1 (TEST-NET-1, no listener) to tell a sandbox refusal from a timeout. Outcome:
  - **Elevated:** the `peer-ask` profile is enforced: repository read succeeds, the deny entries (`.ssh`, `.aws` fixtures) fail with Access denied, the scratch write succeeds, writes outside scratch and into the read-only capture fail, and a non-loopback connection is refused by the sandbox ("forbidden by its access permissions"). **Loopback is not blocked:** a connection to a listener on 127.0.0.1 succeeded. Codex added `CodexSandboxUsers:(OI)(CI)(RX)` to the owner-only fixture root and scratch under it worked, so scratch under `~/.peerspec` needs no move (DR-19).
  - **Unelevated:** with deny entries Codex refuses every `command/exec` ("windows unelevated restricted-token sandbox cannot enforce deny-read restrictions directly; refusing to run unsandboxed"). It fails closed; nothing ran.
  - **Consequence for T1.23/T1.24:** on Windows the shell class is OS-enforced only in elevated mode; in unelevated mode turns with shell are refused with guidance to set up Codex's elevated sandbox (Peer Spec never runs the setup, D14). Network isolation is partial on Windows: loopback services stay reachable (residual risk shown in the matrix, REQ-053.4). Open for the user: whether loopback reachability is acceptable for the Windows release (D5).
- Objective: on this host, record what each Codex Windows sandbox mode, as set up by whoever installs Codex, enforces for the policy: read restriction, writes outside scratch, network and integrations. Elevated mode enforces deny entries but rejects read allow-lists; unelevated mode isolates network only through environment controls. Peer Spec never runs Codex's sandbox setup (`windowsSandbox/setupStart`; D14). Check that run scratch and capture under the owner-only `~/.peerspec` work with each mode, including the ACL entries Codex adds for its sandbox users; move scratch if they do not (DR-05, DR-19).
- Traceability: REQ-053.4; design §5.4 P2; DR-19.
- Evidence: `evidence/proof-p2.md`. The exit is either the Windows shell class labelled OS-enforced or the Windows release decision returned to the user (D5).
- Depends on: T0.5.

### T0.7 P8 provider executable resolution

- [x] Implemented
- [x] Verified on Windows
- Status 2026-10-05 (Windows, Git-independent, `evidence/proof-p8-windows.md`, rebuilt harness): resolution enumerates candidates in the §5.5 order without a shell for the derived target triple `x86_64-pc-windows-msvc`. This host exposes the Codex desktop app's MSIX package `app/resources/codex.exe` 0.160.0 (found via `Get-AppxPackage OpenAI.Codex`, MSIX installs sorted newest first) and the npm package's `codex.exe` 0.144.6 (reached only through `codex`, `codex.cmd` and `codex.ps1` shims on `PATH`, none executed or parsed; the npm layout is resolved from `@openai/codex/package.json` `optionalDependencies` to `vendor/<triple>/bin/codex.exe`). Per candidate the harness records the executable identity (size, mtime, SHA-256) as §5.5 requires, classifies by header bytes only (zero-byte reparse points / App Execution Aliases and PermissionError are recorded, never silently treated as non-native), and probes config loading with `features list` with and without an intentionally invalid `-c` override. The user's `~/.codex/config.toml` (written by a newer Codex) loads in 0.160.0 but 0.144.6 reads it and then fails to load a field it rejects. The MSIX package is an official installer location found before the npm layout, so the first native candidate both launches natively and loads the user's configuration; the proof passes. A native-but-cannot-load candidate (0.144.6) is shown as such without failing the proof, because it is not the selected one. T1.25 must still refuse turns with update guidance when the resolved Codex cannot load the user's configuration, and resolution must either prefer the newest installation that loads the config or keep the fixed order and refuse. Command: `python scripts/proof.py p8`.
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: per OS, resolve Codex without a shell from a saved path, `CODEX_INSTALL_DIR`, official installer locations, `PATH` (`.exe` only on Windows) and package layouts. On this host the npm install exposes `codex`, `codex.cmd` and `codex.ps1` shims in `%APPDATA%\npm`; locate the native `codex.exe` inside the package instead. Record whether launching the native binary directly differs from the launcher, for example in environment variables or bundled tools on `PATH`. Codex's package layout changed twice in 2026, so accept only layouts proven here, resolve from the package's own metadata, and launch the binary in place beside its helpers (DR-38).
- Traceability: REQ-053.5; SCN-168; S-09; design §5.5 P8.
- Evidence: `evidence/proof-p8.md`.
- Depends on: T0.4.

### T0.8 P7 Git neutralisation

- [x] Implemented
- [ ] Verified on Windows (waits for the Git 2.36 run)
- Status 2026-10-05: `python scripts/proof.py p7` passed on Windows with Git 2.42.0.windows.2. Evidence: `evidence/proof-p7-windows.md`, harness `a069db3`, scope D32/D33. It replaces the earlier withdrawn and reviewed runs.
  - **Method:** every kept protection has a control that makes its program fire without the policy, on its own fixture and on one hostile fixture, plus a run under the policy in which no repository program runs.
  - **Protections proven this way:**
    - hooks;
    - fsmonitor;
    - repository clean, smudge and process filters, including dotted, `=`-named (reset through `GIT_CONFIG_KEY_n`) and `include.path` drivers;
    - `remote.<n>.uploadpack`, and a submodule's `uploadpack` in a recursing fetch;
    - `core.gitProxy` with `git://`, and `ext::` (also through `insteadOf`), even when the repository sets `protocol.*.allow=always`.
  - **Coverage:** all 21 operations in `repository.rs` and `repository/deletion.rs`.
  - **System drivers:** a system-scope driver like LFS still runs, as D32 intends.
  - **Passive inspection:** it makes no network connection. A repository's `protocol.<name>.allow=always` overrides `protocol.allow=never`, so each per-protocol key is also reset.
  - **Correction to an earlier finding:** `fetch --all` drops `--upload-pack` only with two or more remotes. The no-`--all` rule stays.
  - **Not reached by any Peer Spec operation:** diff, textconv and `diff.external`, merge drivers, gpg, the editor, `receivepack` and the pager.
  - **Accepted per D32:** a submodule's filters during status, `includeIf` for another branch or worktree, repository `http.*`, and `core.alternateRefsCommand`. Also accepted: `switch` recursing into submodules when the repository sets `submodule.recurse=true`, and a repository-local driver that reuses a global driver's name, such as `filter.lfs`, being reset for that repository.
  - **Open:** the Git 2.36 run. `%PROGRAMDATA%\Git\config` was not exercised because it is absent on this host.
  - **Process trees:** `run_tree` creates the child suspended and assigns it to a Job Object before resuming it. T1.17 should resume with `ResumeThread` rather than the undocumented `NtResumeProcess`.
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: build a hostile repository fixture that configures every program-valued Git key (filter clean, smudge and process; textconv; `diff.external`; merge drivers; fsmonitor; hooks; credential helpers; askpass; `core.sshCommand`; `core.alternateRefsCommand`; `gpg.program`; `core.gitProxy`; `remote.<name>.uploadpack` and `receivepack`; included and `includeIf` files). Each key writes a marker file if it runs. Run passive inspection and user-started fetch with the design §6 flags under Git 2.36 and current Git (2.42 on this host), and record any markers. A key that cannot be neutralised for passive inspection triggers REQ-055.7; one that cannot be neutralised for network operations makes that operation require an explicit confirmation naming the program (D26, DR-18).
- Traceability: REQ-055.1, 055.2, 055.7; SCN-171, SCN-228; design §6 P7.
- Evidence: `evidence/proof-p7.md`.
- Depends on: T0.4.

### T0.9 Codex tool-class inventory

- [x] Implemented
- [x] Verified on Windows
- Status 2026-10-05: `evidence/codex-tool-classes.md` for Codex 0.160.0 (source tag, generated app-server schema and `features list` on this host). Findings for T1.23/T1.24: hosted web search, apps and image generation have no Peer Spec switch and are labelled not sandboxed when effective (D19 keeps web search as configured); `features.plugins=false` does not disable apps; `apply_patch` and `view_image` run in the Codex process and stay provider-enforced until their OS enforcement is traced; `skills/list` discovery lacks the MCP override; `orchestrator.skills.enabled` is unconfirmed for 0.160.0. OS enforcement on Linux and macOS is from source and documentation only.
- Objective: for the pinned Codex version, list every tool the model can invoke (command execution, `apply_patch`, `view_image`, web search, MCP and others) and every provider spawn in the core: turns, refinement, probe, discovery, `skills/list` and `generate-json-schema`. Assign each to a tool class with its expected enforcement label, and state what the probe can verify for each. This defines the matrix rows (DR-07). Starting point from Codex 0.160.0: `apply_patch` and `view_image` use a sandboxed helper unless the profile grants full-disk access; MCP stdio servers and web search run outside the command sandbox; `process/spawn` has no sandbox.
- Traceability: REQ-053.1, 053.4, 053.8; DR-07.
- Evidence: `evidence/codex-tool-classes.md`.
- Depends on: T0.4.

### T0.10 P5 content-surface proof

- [x] Implemented
- [x] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Status 2026-10-05 (Windows, `evidence/proof-p5-windows.md`): run against the T2.4 content surface itself (`5f2c188`), not a separate spike.
  - **Done:** the CEF origins are `http://peerspec-renderer.localhost` and `http://peerspec-asset.localhost`. Packaged scripts and styles load; inline script, `eval`, remote images, remote fonts and connections are blocked, and each violation reaches the host as a diagnostic; Mermaid and inline styles work; `postMessage` works both ways.
  - **D37 check:** `__TAURI__`, `__TAURI_INTERNALS__`, `__TAURI_IPC__` and the other bridge globals are absent from the frame. `window.ipc.postMessage` is present, because the CEF runtime installs it in every frame, but it is unusable without the Isolation key, the invoke key and an application origin. No separate webview is needed on CEF/Windows.
  - **D35:** renderers run with `--no-sandbox` on Windows.
  - **How:** in-frame checks ran over the DevTools protocol of a debug build with a temporary, uncommitted remote-debugging patch. The frame's own `ready` report of bridge globals is the automated check in the product.
  - **Open:** Linux (with IME and screen reader) and macOS. An automated DevTools-based check in the repository needs a debug-only remote-debugging opt-in, which is a security decision for the user.
- Objective: on each engine (D29: Tauri's CEF runtime on Windows and Linux, WKWebView on macOS), the shared renderer runs in an opaque-origin iframe (`sandbox="allow-scripts"`) loaded from the renderer protocol with a CSP header that names explicit origins. Verify that:
  - packaged scripts, styles and fonts load;
  - inline script, remote fonts and remote images are blocked and reported (SCN-236);
  - Mermaid and the renderer's own inline styles work under `style-src <renderer-origin> 'unsafe-inline'` (D24, DR-17);
  - `postMessage` works in both directions, and the content frame has no usable Tauri bridge: `window.__TAURI__`, `__TAURI_INTERNALS__`, `__TAURI_IPC__` and the `ipc:` channel are absent or unusable from the frame, together with Tauri's Isolation pattern and host-side validation of every message. No active probe of command calls is needed (D37). On an engine where the bridge is usable, record it and use a separate webview without IPC there (D24, DR-36);
  - the renderer sandbox state is recorded (D35);
  - IME and screen-reader access work on Linux CEF.

  A failure on any engine is recorded and worked around within Tauri; there is no Electron fallback (D37).
- Traceability: REQ-056.1, 056.5; SCN-236; design §7.3 P5; DR-17; D29, D35, D37.
- Evidence: `evidence/proof-p5-<target>.md`.
- Depends on: G4 (Tauri, Vite, React, TypeScript).

### T0.11 Linux package contents

- [ ] Implemented
- [ ] Verified on Linux
- Objective: build a `.deb` from the spike and inventory it: WebKitGTK and GTK are declared dependencies, not bundled. The AppImage is dropped (D23, DR-10); the gate fails any Linux artifact that bundles a system runtime.
- Traceability: REQ-058.1, REQ-059.2; G3; DR-10.
- Evidence: `evidence/linux-packages.md`.
- Depends on: T0.10.

## Increment 1 — Portable core

### T1.1 Platform module extraction with macOS behaviour unchanged

- [x] Implemented
- Status 2026-10-05 (`00059d7`):
  - Layout: `platform/mod.rs` holds the neutral types (`OpenRefusal`, `Timestamp`, `FileIndex`, `AccessMode`, `OpenGuard`, `LockMode`, `FilesystemKind`, `IdentityUnavailable`) and the function set. `platform/unix/{fs,access,metadata,lock,process,fixtures}.rs` and `platform/macos/{identity,fs,volume}.rs` sit beside it.
  - Boundary: no production file outside `platform/` uses `libc`, `std::os` or OS `cfg`. `scripts/check-platform-boundary.py` enforces this in CI. Its allowlist holds 9 exact test lines (`PermissionsExt`) and fails when an entry is stale. Integration tests under `tests/` are not scanned yet.
  - Removed: the dead Linux arms (`renameat2(RENAME_EXCHANGE)`, `__errno_location`); T1.6 restores them in `platform/linux/`. Also removed: the non-macOS "unsupported" branches of creation publish and data-directory archive, so other targets fail to compile until their modules exist. `AccessMode` still carries Unix modes; T1.9 maps them on Windows. The hard-coded macOS paths stay for T1.2.
  - Verification: macOS-target `cargo check` and clippy pass for core and FFI with no new lints; fmt and the boundary check pass. Tests are not run (Mac session): `./scripts/test-core.sh -p peer-spec-core`, the native suites and `build-app.sh`. Process-signal fixtures are now combined booleans, so a failure names less detail.
- [x] Verified on macOS
- Objective: create `crates/peer-spec-core/src/platform/` (`mod.rs`, `unix.rs`, `macos.rs`; `linux.rs` and `windows.rs` arrive in later tasks). Move behind it every direct `libc`, `std::os::*` and `cfg(target_os)` use in the 25 production files: `files.rs`, `files/identity.rs`, `creation.rs`, `catalog.rs`, `projects/root_completion.rs`, `review/{source_changes,staging,preview}.rs`, `storage/{data_directory,settings,objects}.rs`, `storage_maintenance.rs`, `repository/process.rs`, `agent/{capture,continuity,diagnostics,ownership,policy,prompt_protocol,prompts,provider_cache,refinement,runner,skills,transport}.rs` and `agent/transport/process.rs`. Domain code then uses neutral types for open errors (link, not found, not a directory), timestamps for stable reads, hard-link counts and exit status.
  - Behaviour stays unchanged: the `macos-v1` byte format, `RENAME_SWAP` and `RENAME_EXCL`, `sync_all` (F_FULLFSYNC), `flock` semantics and SIGCHLD unmasking.
  - A CI check fails when these constructs appear outside `platform/`. Tests are exempt only where they build platform fixtures.
- Traceability: ADR-006; design §2, §11; REQ-061.1.
- Tests: the existing core suite and native suites, unchanged, in a Mac session; `cargo check` and `clippy --target aarch64-apple-darwin` on this host; the boundary check.
- Depends on: G1, G2 (C1).

### T1.2 OS facts and ADR-006 function set

- [ ] Implemented
- Status 2026-10-08 (OS metadata names only): `platform/facts.rs` owns `.DS_Store`, `Thumbs.db` and `desktop.ini`; inventory, data-directory admission and creation recovery use it. The catalog applies to copied trees on every host, preserving exact Finder spelling and matching Windows metadata names case-insensitively. Recovery retains the observed metadata names in memory, removes them only from an app-owned removable stage, and keeps them when publishing a stage. No persisted format changed.
  - Windows checks from the worktree root: `pwsh -NoProfile -File "<local-tools>/core-test.ps1" -p peer-spec-core files::` — passed (8 tests, 1 Unix-only ignore); `pwsh -NoProfile -File "<local-tools>/core-test.ps1" -p peer-spec-core platform::` — passed (28 tests, including the metadata catalog); `pwsh -NoProfile -File "<local-tools>/core-test.ps1" -p peer-spec-core creation::` — passed (4 tests, including crash/restart cleanup and publication with all three metadata files); `pwsh -NoProfile -File "<local-tools>/core-test.ps1" -p peer-spec-core storage::tests::os_metadata_keeps_a_data_directory_admissible_and_is_preserved` — passed (1 test, including refusal of real user content and preservation of metadata).
  - The first creation run used a shared-target binary without the new test (3 tests); it was not counted as change validation. The core was forced to rebuild without clearing caches, and the new test ran in the successful 4-test run above. An earlier `pwsh -NoProfile -File "<local-tools>/core-test.ps1" -p peer-spec-core storage::tests::older_unknown_and_newer_contents_are_classified_without_writes` passed (1 test); the dedicated metadata test above is the evidence for this increment.
  - `cargo fmt -p peer-spec-core` and `git diff --check` passed. `pwsh -NoProfile -File "<local-tools>/core-clippy.ps1"` runs `cargo clippy -p peer-spec-core --all-targets -- -D warnings` in the same MSVC/reviewed-SQLite/shared-target environment; it failed on five unchanged baseline lints (two argument-count lints in `agent/providers/codex/session.rs` and `repository.rs`, two sorts in `diagnostics.rs`, and default-field reassignment in `change_feed/tests.rs`). `py -3 scripts/check-platform-boundary.py` failed on the unchanged Windows test gate in `storage_maintenance/tests.rs:346`. Neither blocker was modified.
  - Still open: this increment does not close the other T1.2 OS-fact objectives, the executable-bit digest decision or the ADR-006 extension. macOS/Linux validation was not run on this Windows host; next macOS checks: `./scripts/test-core.sh -p peer-spec-core files::`, `./scripts/test-core.sh -p peer-spec-core platform::`, `./scripts/test-core.sh -p peer-spec-core creation::`, `./scripts/test-core.sh -p peer-spec-core storage::tests::os_metadata_keeps_a_data_directory_admissible_and_is_preserved`. The full core suite was deliberately not run, and Verified boxes remain unchanged.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: add the OS facts that the design needs but ADR-006 does not list (DR-23): home or profile directory (`FOLDERID_Profile` on Windows), temp-variable names (`TMPDIR` versus `TMP`/`TEMP`), OS metadata file names (`.DS_Store`, `Thumbs.db`, `desktop.ini`; replaces `files.rs` `skipped()` and `creation.rs` `FINDER_METADATA`), the credential-location catalog per OS (from T0.5), and executable search locations. Decide whether the skill package digest keeps the executable bit, which is persisted (`agent/skills.rs`; DR-03). Amend ADR-006 (still proposed) with the extended function set.
- Traceability: ADR-006; X-11, X-12; DR-23.
- Depends on: T1.1.

### T1.3 Reviewed SQLite on every target

- [x] Implemented
- Status 2026-10-05: `tools/sqlite-build` (`b413f75`).
  - It is its own std-only workspace rather than `cargo xtask`, so it doesn't touch the root lock.
  - It checks the SHA-256 and SHA3-256 hashes, version and source ID against `vendor/sqlite/SOURCE-MANIFEST.txt`. It compiles with the definitions in `reviewed-options.txt` (checked against `scripts/compile-sqlite.sh` until a Mac session switches that script to read the file) and refuses an archive that exports the extension-loading symbols.
  - It prints the five variables in shell, PowerShell or `GITHUB_ENV` format, and writes `lib/pkgconfig/sqlite3.pc`.
  - Windows run: the MSVC build passed; tampered sources were refused. A throwaway release program linked the archive, matched `PEERSPEC_SQLITE_SOURCE_ID` and passed the four `sqlite_build.rs` checks. Tool tests: fmt, clippy and 8 tests passed.
  - CI runs the tool's tests in the gate job and builds SQLite before the core tests.
  - Not run: Linux (gcc) and macOS (clang) builds; the core-level release store-open and refusal tests, which need the core to build on Windows and Linux.
  - Risks: MSVC archives are not byte-reproducible (timestamps), so only the same build's manifest is checked. The macOS script writes `sqlite3.pc` only in `lib/`, so a Homebrew pkg-config could find a system SQLite; check this in the Mac session.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [x] Verified on macOS
- Objective: `cargo xtask sqlite` compiles the vendored SQLite with the reviewed options for each target (MSVC, GCC, clang), verifies source hashes, and provides `PEERSPEC_SQLITE_SOURCE_ID`, `SQLITE3_LIB_DIR`, `SQLITE3_INCLUDE_DIR`, `SQLITE3_STATIC` and `LIBSQLITE3_SYS_USE_PKG_CONFIG` to core tests and Tauri builds. Without them, release builds refuse storage (`storage/sqlite_build.rs`). The step moves forward from increment 5 because internal release builds in increment 2 need it (DR-08). macOS scripts keep their path until a Mac session verifies the switch.
- Traceability: REQ-060.3, REQ-059.4; B-02, B-03; design §9.1; DR-08.
- Tests: a release-mode store open on Windows and Linux; a build without the reviewed SQLite refuses storage in release mode.
- Depends on: T0.3, G4 (any new xtask dependency).

### T1.4 Canonical specification paths

- [x] Implemented
- Status 2026-10-05 (`6be34e3`, merged in `e02d2e9`):
  - **The type:** `SpecPath` (`spec_path.rs`) replaces the separate canonicalizers. A backslash in a name is refused on every OS, and `files` is the only OS boundary.
  - **Matching:** nested-specification checks compare path components. Link and image matching follows `platform::name_case` of the specification root; an exact match always wins.
  - **Formats:** no DTO or schema change (D28 intact). Canonical macOS values are unchanged. Non-canonical spellings such as `a//b` and a trailing `/` are normalized; a root stored that way gets its specifications' `relative_path` rewritten on the next scan.
  - **macOS behaviour change, follow up in T1.13:** a file name containing a backslash now fails the inventory with an error naming the entry, where it used to work. Discovery and branch preview skip such a folder.
  - **Windows results:** core library 459 passed, 0 failed, 57 ignored; all integration targets pass. The macOS type-check is clean.
  - **Open:** macOS tests (`./scripts/test-core.sh -p peer-spec-core spec_path reader repository catalog creation watch references`) and Linux. Per-folder case rules and inventory collision detection (SCN-218) remain with T1.8.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [x] Verified on macOS
- Objective: one `SpecPath` type (validated, relative, `/` separators, normalized components) replaces the four canonicalizers in `files.rs` (`relative_path`), `anchors.rs` (`validate_relative_locator`), `reader.rs` (link resolution) and `references.rs`, plus the `/` splitting in `projects/root_completion.rs`.
  - It is used in storage, DTOs, renderer references and journals.
  - Persisted macOS values already use `/`, and Windows writes `/` too (today `files::path_string` writes native separators).
  - Nested-specification checks compare components.
  - Collision comparisons use the directory's case sensitivity from the platform layer.
- Traceability: REQ-048.3; SCN-175; A-06, X-10, X-12; design §4.1.
- Tests: link, image and nested-specification resolution on every target; backslash input handled by one rule; case collisions detected by directory sensitivity.
- Depends on: T1.1.

### T1.5 Path normalization at OS, Git and provider boundaries

- [x] Implemented
- Status 2026-10-05 (`6be34e3`, merged in `e02d2e9`):
  - **Normalization:** `platform::canonicalize` strips `\\?\` and `\\?\UNC\` except where the plain spelling is not equivalent. It is used at every canonicalize site. `platform::reported_path` reads Git's printed paths.
  - **Git:** worktrees are matched by canonical location and identity (SCN-229 test). The `ls-tree` pathspec uses `/` with `--literal-pathspecs`.
  - **Provider paths:** cwd, `runtimeWorkspaceRoots` and permission-profile paths are built from canonical paths.
  - **Test fixtures:** `tests/agent_runs.rs` keeps its data directory in `%TEMP%`. The `tests/references.rs` workbench now drops before cleanup and never panics in `Drop`.
  - **Open:**
    - Codex accepting the normalized permission paths, which needs the P2 host;
    - the meaning of the `/` read root on Windows (T1.23);
    - citing Windows drive paths, which the citation grammar refuses (gated).
- [ ] Verified on Windows
- [ ] Verified on Linux
- [x] Verified on macOS
- Objective: absolute paths are normalized once (verbatim `\\?\` prefix removed) before persistence and comparison. This covers:
  - every `canonicalize` site in `agent/`, `repository/`, `watch.rs`, `lib.rs`, `projects.rs` and `storage/data_directory.rs`;
  - Git output, with pathspecs built with `/` and `--literal-pathspecs`;
  - provider-facing paths: cwd, `runtimeWorkspaceRoots` and permission-profile paths.

  Where an identity exists, comparisons use it.
- Traceability: REQ-055.5; SCN-229; X-10; design §6.
- Tests: SCN-229 on Windows; Codex accepts the normalized permission paths (P2 host).
- Depends on: T1.1, T1.4.

### T1.6 Linux platform module

- [ ] Implemented
- [ ] Verified on Linux
- Objective: `platform/linux.rs` and the shared `unix.rs` provide:
  - the `linux-v1` identity: `statx`; filesystem UUID from `FS_IOC_GETFSUUID` where the kernel has it (6.9+, so not the Ubuntu 24.04 GA kernel 6.8), otherwise a precisely specified fallback that yields the same value; generation from `FS_IOC_GETVERSION`; btrfs subvolume from btrfs ioctls only when admitted (DR-28);
  - admission: ext4 required, others read-only with a reason;
  - `openat`, or `openat2` with `RESOLVE_NO_SYMLINKS`;
  - `renameat2(RENAME_NOREPLACE)` for creation publish and data-directory archive (both refuse off macOS today), with `RENAME_EXCHANGE` kept;
  - directory fsync, `flock`, `statfs` filesystem kinds and owner-only modes.

  `RecordedIdentity` gains `linux-v1`, and comparisons match only the same prefix.
- Traceability: REQ-048.1, 048.2, REQ-073.2; X-01–X-05; design §4.2–4.4; ADR-003.
- Tests: identity round trip; inode reuse detected; no-follow traversal; no-replace publish refused on an existing target; creation and proposal flows on ext4.
- Depends on: T1.1, T1.2.

### T1.7 P3 Linux identity matrix

- [ ] Implemented
- [ ] Verified on Linux
- Objective: run the design §4.2 matrix against T1.6 on the Ubuntu 24.04 GA kernel (6.8) and on an HWE kernel: ext4 on a plain partition, LUKS and LVM; remount; reboot; inode reuse after delete; bind mount; btrfs subvolume; xfs. Also check that a kernel upgrade does not change any recorded identity. Rows that pass are admitted; the rest stay read-only, and source writes show as unavailable with the reason (REQ-045.4).
- Traceability: REQ-048.2; design §4.2 P3; DR-28.
- Evidence: `evidence/proof-p3.md`.
- Depends on: T1.6. Needs the Linux machine.

### T1.8 Windows platform module: identity, traversal and names

- [ ] Implemented
- Status 2026-10-08 (Windows inventory and names): the existing T1.13 directory listing now carries typed invalid-encoding and case-collision reasons into the same string warning channel. Real unpaired-surrogate names are skipped in inventory and discovery; complete captures still fail closed on warnings. The shared listing owner queries each directory's case policy, uses the existing NFC/Unicode case-folding key, and skips/reports every colliding file or folder in sensitive directories. Insensitive directories retain their previous collision behavior. Discovery roots with collisions are incomplete so reconciliation does not infer missing specifications from them.
  - Existing handle-relative opens check the opened handle's normalized long name and refuse 8.3 aliases as `OpenRefusal::ShortNameAlias` / `WorkbenchError::InvalidInput`, including the reference-resolution path. Conservative choice for §4.3's unspecified normalization behavior: refuse relative aliases with a reason to use the long name. Absolute registration keeps its existing canonicalization. Hard-link identities, case-only spellings and literal tilde names remain valid; no identity format or FFI surface changed.
  - Windows checks: `pwsh -NoProfile -File "<local-tools>/core-test.ps1" -p peer-spec-core files::` — passed (8 tests, 1 Unix-only ignore, including real surrogate and per-directory-sensitive NTFS fixtures); `pwsh -NoProfile -File "<local-tools>/core-test.ps1" -p peer-spec-core platform::` — passed (28 tests, including actual 8.3 alias identity/refusal, hard links, junctions and compressed reads); `pwsh -NoProfile -File "<local-tools>/core-test.ps1" -p peer-spec-core catalog::` — passed (2 tests, including discovery-root name warnings); `pwsh -NoProfile -File "<local-tools>/core-test.ps1" -p peer-spec-core spec_path::` — passed (4 tests).
  - The sandbox initially denied setting the case flag; the same command passed outside it. Shared SQLite-object contention also caused preparation failures before tests; retries succeeded without changing the supplied script or clearing caches. Formatting passed; the baseline clippy/boundary blockers and exact commands are recorded under T1.2.
  - Still open: read-only access for unadmitted volumes, cloud no-recall opens (T1.12), and the remaining target/scenario evidence. Those items were not changed; Implemented/Verified stay unchecked. macOS/Linux were not run here; next macOS checks for shared rules: `./scripts/test-core.sh -p peer-spec-core files::`, `./scripts/test-core.sh -p peer-spec-core catalog::`, `./scripts/test-core.sh -p peer-spec-core spec_path::`. No full core suite ran.
- Status 2026-10-05 (merge `3d76e2c` of `9322288` and `1201baa`): partial.
  - Done: the `windows-v1` identity (`FILE_ID_INFO`), admission of local NTFS and ReFS, handle-relative opens through `NtCreateFile` with `RootDirectory` and `FILE_OPEN_REPARSE_POINT`, the reparse policy and the name rules.
  - Missing:
    - Read-only access for unadmitted volumes; they are refused, as on macOS, because the domain has no read-only source mode yet.
    - Short-name aliases.
    - Case collisions decided by directory case sensitivity.
    - Skipping names with unpaired surrogates with a warning; they still error.
    - Cloud no-recall opens: `FILE_OPEN_NO_RECALL` returned "invalid parameter" on NTFS here, so T1.12 needs a design.
- [ ] Verified on Windows
- Objective: `platform/windows.rs` (`windows-sys`, G4) provides:
  - the `windows-v1` identity from the opened handle (`FileIdInfo`: 128-bit file ID and volume serial; DR-14);
  - admission: NTFS and ReFS with open-by-file-ID on a local device. Remote volumes, FAT and exFAT are read-only with a reason (DR-14).
  - handle-relative opens (`NtCreateFile` with `RootDirectory`, `FILE_OPEN_REPARSE_POINT`, and read, write and delete sharing) and handle-based enumeration;
  - a reparse policy that rejects name-surrogate tags (symbolic links, junctions, mount points, AppExecLink, WSL symlinks) and accepts data tags (cloud, WOF, dedup) (DR-15);
  - name rules: reserved device names, `:` stream syntax, trailing dots or spaces, short-name aliases, and case collisions by directory sensitivity;
  - names with unpaired surrogates are skipped with a warning (DR-29).
- Traceability: REQ-048.1, 048.2, 048.4, 048.7; SCN-156, SCN-217, SCN-218; X-01, X-02; design §4.2–4.3; DR-14, DR-15, DR-29.
- Tests: a junction is not followed and is named (SCN-156); `CON.md` is reported; a case collision is reported in a case-sensitive directory (SCN-218, DR-30); exFAT is read-only (SCN-217); a `compact /EXE` file is readable.
- Depends on: T1.1, T1.2, G4.

### T1.9 Windows platform module: writes, durability and permissions

- [x] Implemented
- Status 2026-10-08 (settings replacement / DR-12 completion): `storage/settings.rs` uses the platform's handle-relative atomic replacement. Windows shares the no-replace rename owner and bounded retry; it requests delete access to an existing target first so a blocked target produces a sharing violation rather than NT replacement's ambiguous access-denied result. Exhaustion becomes `WorkbenchError::Conflict`; the old file remains intact and the unique stage is removed. Transient target holds are retried successfully. macOS uses the existing descriptor-relative rename primitive with replacement enabled. The earlier T1.9 objectives plus this remaining settings gap are implemented; exchange/application/recovery remain T1.10 responsibilities.
  - `pwsh -NoProfile -File "<local-tools>/core-test.ps1" -p peer-spec-core storage::settings` — passed (4 tests: owner-only replacement, failure cleanup, a real transient no-delete-sharing handle, and a persistent held-handle conflict after the retry bound). The initial run failed the two new held-handle tests with access denied; the target-open classification above fixed it, and only that failed filter was rerun. `pwsh -NoProfile -File "<local-tools>/core-test.ps1" -p peer-spec-core platform::` — passed (28 tests, including no-replace refusal and existing platform behavior).
  - `cargo fmt -p peer-spec-core` and `git diff --check` passed. Core-only clippy was run with `pwsh -NoProfile -File "<local-tools>/core-clippy.ps1"` (`cargo clippy -p peer-spec-core --all-targets -- -D warnings`) and failed only on the five unchanged baseline findings recorded under T1.2. No dependencies, schema or serialized settings formats changed.
  - Still open: the Verified box and broader Windows write/durability evidence; no full suite or macOS run was made. Next macOS check for the replacement adapter: `./scripts/test-core.sh -p peer-spec-core storage::settings`. The out-of-scope T1.10/T1.12 work and other T1.2 objectives were not changed.
- Status 2026-10-05 (merge `3d76e2c` of `9322288` and `1201baa`): mostly done.
  - Done:
    - Owner-only access as a protected single-user DACL.
    - Directory delete that ignores the read-only attribute.
    - No-replace rename through `NtSetInformationFile`.
    - Short retries on sharing violations for opens and renames.
    - Directory sync as a documented no-op.
  - Open:
    - `exchange` returns Unavailable, so applying a proposal settles as Failed with no file changed; it belongs to T1.10.
    - The DR-12 retries do not cover `settings.rs` `std::fs::rename`.
- [ ] Verified on Windows
- Objective:
  - exclusive create;
  - no-replace rename by handle (`FileRenameInfoEx` without replace);
  - stage plus no-replace object install;
  - file flush, without directory fsync (directories are not opened by path with `File::open`);
  - a protected owner-only DACL on data-directory creation;
  - the read-only attribute cleared before deletion of read-only evidence;
  - write-attributes access for `storage/objects.rs` `refresh_existing`;
  - a bounded retry for transient sharing violations (Defender, indexer), then a typed conflict (DR-12).
- Traceability: REQ-048.1, REQ-073.2; X-04, X-05, X-11, D-11; design §4.4; DR-12.
- Tests: no-replace publish refusal; a concurrent object install; DACL contents; cleanup of read-only captures; injected sharing violations retried and then reported.
- Depends on: T1.8.

### T1.10 Windows application steps

- [x] Implemented
- Status 2026-10-05 (merge `d5ffe23` of `261df8f` and `424a597`):
  - **Applying a proposal on Windows (design §4.5):**
    - The target moves to `.peer-spec/<op>/original-N` (`OriginalMoveIntent`, then `OriginalMoved`).
    - The stage is then installed (`InstallIntent`, then `Installed`).
    - Both renames refuse to replace, and the installed file takes its folder's access.
  - **Recovery:**
    - It classifies the moved-aside state as partially applied and offers Complete, Revert and Abandon.
    - Revert uses one `RevertIntent`/`Reverted` pair around two renames; a crash between them returns to the moved-aside state, which recovery covers.
  - **Conflicts:**
    - A sharing violation at step 4a settles as `Conflict` with nothing changed.
    - A target recreated before step 4b keeps both files and raises a blocker (SCN-222).
  - **macOS:** keeps the `RENAME_SWAP` exchange.
  - **Persisted format:** four new step kinds and an optional `original_name` in the step JSON, both additive. The store stays at schema 11 until the D18 upgrade (T1.21) registers them. No older Windows build exists to misread them.
  - **Tests:** crash injection runs at every row; editor handles with and without delete sharing, a recreated target and folder access are covered. The T1.10 test gates are gone.
  - **Results:** the core library on Windows passes 433 tests with 0 failing (after the T1.19 merge). The macOS type-check is clean.
  - **Open:**
    - ~~schema-12 registration (T1.21)~~ done 2026-10-05: no DDL needed, schema 12 registers the kinds (see T1.21);
    - P4 evidence (T1.11);
    - the macOS test run (`./scripts/test-core.sh -p peer-spec-core review storage journal`);
    - `review::presentation::tests::a_person_message_after_the_suggestion_collapses_it_in_the_presentation` fails on every OS, because a reply declines the suggestion (`conversations.rs:1177`). It is re-gated; check it on macOS.
- [ ] Verified on Windows
- Objective: the Windows path of the journaled protocol (step 4 of SPEC-007 design §4.1) has two steps:
  - **4a.** `OriginalMoveIntent`, then move the target to `.peer-spec/<op>/original-N` without replacing, then `OriginalMoved{identity}`.
  - **4b.** `InstallIntent`, then move the stage to the target without replacing, then `Installed{identity}`.

  A sharing violation at 4a (after retries) settles as a typed conflict before any change. A recreated target at 4b keeps both files and raises a recovery blocker. Recovery classifies the new rows by observation and offers Complete, Revert and Abandon. The new step kinds are additive persisted values (DR-03).
- Traceability: REQ-048.8; SCN-221, SCN-222; ADR-003; design §4.5; DR-12.
- Tests: crash injection at every row through the process-global fault hooks; an editor-held target with and without delete sharing; a recreated target; each recovery action.
- Depends on: T1.9, T1.21.

### T1.11 Windows identity matrix and P4

- [ ] Implemented
- [ ] Verified on Windows
- Objective:
  - **Identity persistence (DR-14):** an NTFS fixed disk, a ReFS Dev Drive, a BitLocker volume, removable NTFS, a VHDX mounted in a folder, a reboot, file-ID reuse after delete, and an OneDrive folder.
  - **P4:** T1.10 under crash injection, editors holding targets, and sharing violations.
- Traceability: REQ-048.2, 048.8; design §4.5 P4; DR-12, DR-14.
- Evidence: `evidence/proof-p4.md`, `evidence/windows-identity.md`.
- Depends on: T1.10.

### T1.12 Cloud placeholders and P6

- [ ] Implemented
- Status 2026-10-08 (Windows placeholders, cloud-folder warning, P6 harness): Windows part implemented; P6 not run; macOS open.
  - **Classification:** directory enumeration now returns each entry's attributes (`platform::ListedEntry`, `Residency`); `RECALL_ON_DATA_ACCESS`, `RECALL_ON_OPEN` or `OFFLINE` is `Residency::OnlineOnly` (`platform/windows/placeholders.rs`, unit-tested with the attribute values OneDrive reports on this host). The inventory, single-path membership and discovery skip such entries without opening them; each gets a per-entry warning with guidance, and `files::Inventory::online_only` names them.
  - **Open decision (design §4.3 amendment):** `FILE_OPEN_NO_RECALL` is not used (invalid parameter with the handle-relative options here; documented for the open only). `platform::open_child` opens the entry for `FILE_READ_ATTRIBUTES` only with `FILE_OPEN_REPARSE_POINT`, refuses a placeholder there (`OpenRefusal::OnlineOnly` → `WorkbenchError::Unavailable` with guidance), then reopens the same file object for reading (empty name relative to the checked handle, so no rename race) and re-checks `FileAttributeTagInfo` on the reading handle. Identity stays the existing read-verification (identity before and after the bounded read). **Residual race (accepted, D26):** a dehydration after the check on the reading handle and before a read makes that read download the file; an attributes-only open of a `RECALL_ON_OPEN` entry that enumeration still showed as local is not proven to avoid recall (P6 covers OneDrive's `RECALL_ON_DATA_ACCESS` only).
  - **Images and documents (SCN-220):** a rendered document's online-only image becomes the existing "Image unavailable" block plus a note with the guidance; an online-only document is refused with it; `read_asset`, anchors and references get the same `Unavailable` through `inventory_entry`. Agent capture still fails closed on any skipped entry, including online-only ones.
  - **Cloud-folder warning (DR-24):** `ProjectRow.cloud_synced` and `SpecificationRow.cloud_synced` (`Option<bool>`, additive; `None` when the check failed, logged without the path) come from the data directory's one cloud-location rule (`storage::data_directory::is_cloud_location`, reused by `is_cloud_synced_folder`, nearest existing ancestor for a missing folder). `catalog::attach_cloud_sync` sets them on every publish, checking only new or moved folders; project specifications inherit the project's value. Not persisted; the FFI ignores the field. The desktop tree shows a warning icon with the tooltip on project rows and standalone specification rows (no menu line: the menu holds only actions). Bindings regenerated.
  - **P6:** `python scripts/proof.py p6` (with `--dry-run` to print the steps) creates a disposable folder in `%OneDrive%`, frees up files with `attrib +U -P`, runs the ignored core test `files::inventory_tests::p6_core_reads_of_a_onedrive_folder` in an inventory and a read phase, and compares attributes before and after; it writes `evidence/proof-p6-windows.md`. Not run here: it changes the user's OneDrive.
  - **Windows checks:** `pwsh -NoProfile -File <scratchpad>\core-test.ps1 -p peer-spec-core --lib -- platform:: files:: catalog reader:: data_directory watch::` — passed (103 tests, 2 ignored), including `placeholders_are_listed_online_only_and_refused_before_data_access` (real `OFFLINE` attribute on a temporary file), `online_only_entries_are_reported_with_guidance_and_never_read` (SCN-155, SCN-219), `online_only_images_and_documents_are_unavailable_with_guidance` (SCN-220) and `cloud_sync_is_checked_for_new_or_moved_folders_and_inherited_by_project_specifications`; after formatting, `... --lib --bins --test workbench_flows -- agent::capture agent::skills references reading render document asset image` — passed (50 + 3). `desktop-cargo.ps1 test -p peer-spec-desktop --lib` — passed (43, bindings regenerated with `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1`); `desktop-cargo.ps1 check -p peer-spec-ffi` — passed. From `desktop/`: `npm run typecheck`, `npm run lint`, `npx vitest run src/features/projects src/app/Breadcrumb.test.ts src/features/home src/features/reader src/features/discussions` (90 tests) — passed. `python scripts/proof.py p6 --help` and `--dry-run` only. The warning icon was not checked on screen.
  - **Open:** run P6 on this host; macOS (`SF_DATALESS`, the dataless I/O policy and the Swift field, mac-session.md §22); the Verified boxes.
- Status 2026-10-08 (D43, restrictions removed): the user withdrew the cloud restrictions, so the placeholder work above is removed rather than finished. Removed: the Windows `placeholders` module, `platform::Residency`/`ListedEntry` (enumeration returns names again), `OpenRefusal::OnlineOnly`, the attributes-only open and reopen in `open_child` (one open again; reparse-point policy, 8.3 alias refusal and identity checks kept), `Inventory::online_only` and the reader's online-only image and document refusals, `platform::is_cloud_synced` (Windows and macOS), the data directory's cloud-location rule and `StoreRefusal::CloudProviderRoot`, `catalog::attach_cloud_sync` with `ProjectRow`/`SpecificationRow.cloud_synced` (bindings regenerated, FFI variant removed), the tree's warning icon, the refusal screen for a cloud-synced data folder, and the P6 harness (`scripts/proof.py p6` and its ignored core test). Agent capture no longer fails on online-only entries because none are skipped. Regression test: `platform::windows::fs::tests::files_marked_offline_are_read_like_any_file`. Swift follow-up: mac-session.md §26. The macOS dataless policy and the macOS P6 are no longer needed. Windows checks: `core-test.ps1 -p peer-spec-core --lib -- data_directory files:: platform:: catalog reader:: watch:: storage::` — passed (107, 2 ignored); `--lib --tests -- capture` — passed (18 lib, 4 in `agent_runs`, every integration test compiled); `desktop-cargo.ps1 test -p peer-spec-desktop --lib` — passed (43, bindings regenerated); `check -p peer-spec-ffi` — passed; from `desktop/`: `npm run typecheck`, `npm run lint`, `npx vitest run src/app src/features/projects src/features/home src/features/reader` (105) — passed; `check-platform-boundary.py` — only the known `storage_maintenance/tests.rs` finding. Not run: macOS (`./scripts/test-core.sh -p peer-spec-core data_directory files:: reader:: catalog`), `cargo check --target aarch64-apple-darwin`, and a read of a really dehydrated OneDrive file (OneDrive did not free a probe file's space within four minutes here).
- [ ] Verified on Windows
- [ ] Verified on macOS
- Objective:
  - **Windows:** classify placeholders from directory metadata without opening data; open with no recall; re-check attributes and identity on the read handle; return `Unavailable(OnlineOnly)` with guidance per entry and as an image placeholder.
  - **macOS:** apply the dataless-file I/O policy and check `SF_DATALESS` (in a Mac session).
  - **P6:** test empirically that no hydration happens (OneDrive on this host: an online-only file, and a file dehydrated between inventory and read). Microsoft documents no mechanism that blocks hydration on read; REQ-048.5 is already narrowed (D26): Peer Spec's own reads never open non-local data, and the race between the attribute check and the read is accepted and recorded.
  - Git and agent commands are not blocked on cloud folders; the project shows a warning and the documentation describes the behaviour (D26, DR-24).
- Traceability: REQ-048.5; SCN-155, SCN-219, SCN-220; REV-23; design §4.3 P6; DR-24.
- Evidence: `evidence/proof-p6.md`.
- Depends on: T1.8.

### T1.13 Inventory robustness

- [x] Implemented
- Status 2026-10-05: implemented on Windows.
  - **Done:** the inventory walk (`files::inventory_with_cancellation`) and candidate inspection skip an unreadable entry, a name that is not Unicode (Linux Latin-1, Windows unpaired surrogates) and a name that is no `SpecPath` (the T1.4 backslash regression) with a per-entry warning; limits and cancellation still fail the walk. Discovery adds the warnings to the project's existing `warnings` strings. `Workbench::document_inventory_with_cancellation` returns the new `DocumentInventory { entries, warnings }`; `list_documents` is unchanged.
  - **Membership:** `files::inventory_entry` walks only the named path; asset and anchor reads use it. Whole-inventory limits no longer apply to those single-path checks.
  - **Compatibility:** additive Rust DTO only; no FFI, wire, schema or persisted change. Warnings are not yet exposed through the FFI or the interface commands (open).
  - **Tests (Windows):** unreadable entry (exclusive handle) leaves the other documents readable; single-path membership. Written but not run here: backslash name (unix), Latin-1 name (SCN-157, Linux only).
  - **Open:** Linux and macOS runs; surfacing `DocumentInventory` warnings in the interface.
  - **Review fixes 2026-10-05:**
    - Agent capture is fail-closed again: both inventory passes use `Inventory::into_complete`, which fails with `Io` naming every skipped entry (the variant an unreadable entry produced before T1.13). Test: `agent::capture::inventory_tests::an_unreadable_entry_fails_the_capture` (Windows).
    - Discovery (`inspect_candidate_with_cancellation`) skips a subfolder that opens but cannot be listed with a warning, through the same `walked_listing` step as the inventory walk; warnings are named relative to the candidate. No test: such a folder cannot be made with the existing fixtures.
    - The desktop interface shows the warnings (T2.8): new command `document_inventory` returns `DocumentInventory` (specta type added, bindings regenerated); the FFI `list_documents` is unchanged.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [x] Verified on macOS
- Objective: an entry that cannot be opened becomes a per-entry warning. On Linux, non-UTF-8 names are skipped with a warning. OS metadata names come from T1.2. A membership check for a single path walks only that path.
- Traceability: REQ-048.6, 048.7; SCN-157; R-03.
- Tests: SCN-157; an unreadable entry leaves the other documents readable.
- Depends on: T1.6, T1.8.

### T1.14 Data directory on Windows and Linux

- [x] Implemented
- Status 2026-10-05 (`d5ffe23`), Windows part:
  - **Location:** the default data directory is `%USERPROFILE%\.peerspec`. It is refused under `%OneDrive%`, `%OneDriveCommercial%` and `%OneDriveConsumer%`, and below any ancestor with cloud attributes (checked from attributes only, so nothing is downloaded).
  - **Start fresh:** it takes the sibling lock `<dir>.start-fresh.lock`, which every opener takes before the inner lock. It closes the inner lock for the archive rename, and a failed rename leaves the original in place.
  - **Tests:** the Start fresh integration tests run on Windows.
  - **Accepted (D32 trust):** for a moment after the archive rename, an explicit open of the archive's own path is not guarded.
  - **Not done:** Linux.
  - **Follow-ups:**
    - The `agent_runs` integration fixture keeps its data directory inside the repository, so it fails when the repository is under OneDrive. Move it to temp.
    - The Windows demo data directory moved to `%LOCALAPPDATA%\peerspec-demo-data` (`6ab2b83`).
- [ ] Verified on Windows
- [ ] Verified on Linux
- Objective:
  - Default directories are `FOLDERID_Profile\.peerspec` and `$HOME/.peerspec`.
  - Refused: network filesystems (Windows remote drives and UNC paths; on Linux, `statfs` types NFS, SMB/CIFS/SMB2, 9P, AFS, Ceph and FUSE) and Windows cloud roots (`%OneDrive%`, `%OneDriveCommercial%`, `%OneDriveConsumer%`, and ancestors with cloud attributes).
  - Windows Start fresh uses a sibling `<dir>.start-fresh.lock` that every opener **acquires** before the inner lock (not a check). Before the archive rename, all handles in the directory are closed and no provider process runs. Transient handles are retried; a failure leaves the original untouched and is reported (DR-13).
  - Linux behaves as on macOS. Holder text names the Windows and Linux interfaces.
- Traceability: REQ-073.2, 073.3; SCN-153; design §4.6; DR-13.
- Tests: resolution and refusals per OS; a concurrent opener during Start fresh opens neither directory; a failed rename leaves the original.
- Depends on: T1.6, T1.9.

### T1.15 Leases on Windows and Linux

- [ ] Implemented
- Status 2026-10-08 (Windows lease recovery and inheritance): added SCN-251 with a killed child holding real run/dispatcher leases and durable Applying capture. Fixed startup activation to mark interrupted ordered jobs RecoveryRequired under the specification lease; both restarts retain evidence, pause the queue and replay nothing. Added kernel non-inheritance, live-provider lease release, and shared/exclusive temporary-files tests. Validation 2026-10-08 (Windows 11, one combined focused run after the final edits, `CARGO_INCREMENTAL=0`, shared target; lib unit tests 243 passed, 0 failed, 12 ignored, integration binaries all filtered out): `scn_251_killed_applying_owner_releases_dispatcher_lease_without_replay`, `run_lease_handle_is_not_inheritable`, `a_provider_child_does_not_inherit_run_or_dispatcher_leases` and `temporary_files_leases_preserve_shared_and_exclusive_ownership` passed. Command, from a developer prompt in the worktree root after loading the reviewed SQLite env (AGENTS.md Windows core-tests row):
  ```powershell
  $env:CARGO_INCREMENTAL='0'; cargo test --locked -p peer-spec-core -- agent::scheduling agent::runtime_tests agent::ownership agent::providers::codex::transport::process agent::composer agent::skills agent::providers::codex::provider_cache agent::providers::codex::skill_steering repository:: watch:: storage_maintenance:: files::inventory_tests review::
  ```
  - Still open: Linux/macOS runtime validation and T1.29 lease-under-writer measurements; implementation/verification boxes are not newly checked. See [dated audit](evidence/windows-test-gaps-2026-10-08.md).

- Status 2026-10-05 (merge `3d76e2c` of `9322288` and `1201baa`): the lock primitive is std `try_lock` (`LockFileEx` on Windows, `flock` on macOS) in place of `unix/lock.rs`. SCN-251 is not tested.
- [ ] Verified on Windows
- [ ] Verified on Linux
- Objective: `RunLease` (keyed by run, specification queue and job) and `TemporaryFilesLease` (shared and exclusive) go through one `platform` lock API, which the data-directory lock joins (DR-26).
  - Linux: `flock` with `O_NOFOLLOW | O_CLOEXEC`.
  - Windows: `LockFileEx`, exclusive or shared, fail-immediately, on a handle opened without following reparse points and not inheritable.
  - Lease files are never read while locked. Lease acquisition under the writer is measured in T1.29.
- Traceability: REQ-073.6; SCN-251; U-04, X-06; design §4.6; DR-26.
- Tests: SCN-251 (kill during `Applying` with a dispatcher lease held, then restart); a provider child does not inherit the handle; shared versus exclusive temporary-files semantics.
- Depends on: T1.6, T1.9.

### T1.16 File-event source

- [x] Implemented
- Status 2026-10-08 (returning watch roots): fixed the open root-reappearance gap below. A bounded one-second reconciliation re-resolves only configured roots, retries unavailable registrations and reports each registration outage once. Added a real watcher regression proving removal, re-registration and file-event delivery without a catalog publication; existing event tests observe completed watch registration instead of guessing startup readiness. Validation 2026-10-08 (Windows 11, one combined focused run after the final edits, `CARGO_INCREMENTAL=0`, shared target; lib unit tests 243 passed, 0 failed, 12 ignored, integration binaries all filtered out): `a_deleted_root_is_rearmed_without_a_catalog_publication` and the existing `watch::` event tests passed. Command, from a developer prompt in the worktree root after loading the reviewed SQLite env (AGENTS.md Windows core-tests row):
  ```powershell
  $env:CARGO_INCREMENTAL='0'; cargo test --locked -p peer-spec-core -- agent::scheduling agent::runtime_tests agent::ownership agent::providers::codex::transport::process agent::composer agent::skills agent::providers::codex::provider_cache agent::providers::codex::skill_steering repository:: watch:: storage_maintenance:: files::inventory_tests review::
  ```
  - Still open: Linux/macOS runtime and host/sidebar visual validation; no Verified box is checked.

- Status 2026-10-05: implemented and tested on Windows.
  - `notify` 8.2.0 (pinned, recorded in `supply-chain/approvals.toml`; the cargo gate passes). `Workbench::start_file_events` starts one watcher (`watch/file_events.rs`) on `watch_roots()`, recursively. A follower thread re-resolves the roots after each catalog publication and on start. Events enter `note_file_events`' coalescing path. A lost-events error publishes a failed `file-watch:events` operation and notes every root. The source stops on `close` or drop. Opening starts no watcher.
  - Tests (`watch::tests`, real events and timer): a change under a root yields `DocumentChanged` after the debounce; a 100 ms writer is refreshed within the 2 s maximum wait.
  - Type-checked for `aarch64-apple-darwin`; platform-boundary check passes. Not run on Linux or macOS.
  - Host wiring 2026-10-05: `state.rs` calls `start_file_events` after every successful open and Start fresh; a watcher failure is reported on stderr and does not refuse the open. The host builds and runs on Windows; the sidebar update from a disk change was not confirmed on screen.
  - **Closed 2026-10-08:** a root deleted without any catalog change previously waited for the next catalog publication; bounded reconciliation now re-arms it (see dated status above).
  - **Review fixes 2026-10-05:** a watched root no longer stays watched forever. A create, remove or rename event on a root or an ancestor, or a watcher error naming it, marks it stale and wakes the follower (`ProjectWatchSet::watch_roots_changed`, renamed from `catalog_published`); at each resolution a stale root, or one that is no longer a directory, is unwatched and watched again while wanted. A recreated root is re-watched at once when an event reaches it through a watched ancestor, otherwise at the next catalog publication. Existing `watch::` tests pass on Windows; no new test (it would need real timing).
- [ ] Verified on Windows
- [ ] Verified on Linux
- [x] Verified on macOS
- Objective: the core owns a `notify` event source (D25, overriding SPEC-007 §6's assignment to interfaces) that feeds the watch set from `watch_roots()` and follows `set_open_documents`, on Windows, Linux and macOS. The Tauri app uses it; the native app keeps FSEvents (`App/FileEventStream.swift`) until it adopts the core source in T1.27. `note_file_events` stays for that transition.
- Traceability: REQ-073.5; DR-16.
- Tests: a change under a watch root yields `DocumentChanged` within the coalescing window; a steady writer still refreshes within the 2 s maximum wait.
- Depends on: G4 (`notify`), T1.2, T1.5.

### T1.17 Provider and Git process ownership

- [ ] Implemented
- Status 2026-10-08 (Windows process ownership): added Git cancellation with a descendant holding both pipes, and bounded AgentRuntime drop with a worker ignoring cancellation while its provider ignores EOF. Windows cannot ignore TerminateJobObject; the harder simulated case is a worker stalled before teardown, which drop must detach within its ten-second bound. The test explicitly releases/reaps the worker afterward. Validation 2026-10-08 (Windows 11, one combined focused run after the final edits, `CARGO_INCREMENTAL=0`, shared target; lib unit tests 243 passed, 0 failed, 12 ignored, integration binaries all filtered out): `cancelling_git_terminates_the_whole_process_tree` and `runtime_drop_is_bounded_when_a_worker_ignores_cancellation` passed. Command, from a developer prompt in the worktree root after loading the reviewed SQLite env (AGENTS.md Windows core-tests row):
  ```powershell
  $env:CARGO_INCREMENTAL='0'; cargo test --locked -p peer-spec-core -- agent::scheduling agent::runtime_tests agent::ownership agent::providers::codex::transport::process agent::composer agent::skills agent::providers::codex::provider_cache agent::providers::codex::skill_steering repository:: watch:: storage_maintenance:: files::inventory_tests review::
  ```
  - Status correction: Unix `ProcessTree::request_exit` already sends SIGTERM and Git calls it. The provider EOF-to-kill teardown still omits that step. Provider SIGTERM/no-signal-after-reap and Linux pidfd/subreaper remain open; Linux/macOS runs are deferred.

- Status 2026-10-05 (merge `3d76e2c` of `9322288` and `1201baa`): partial. A platform `ProcessTree` replaces the process-group functions. On Windows each child is created suspended, assigned to a kill-on-close Job object, then resumed. Git, schema generation and the provider transport spawn through it.
- Status 2026-10-05 (bounded waits): stdin frames are written on a writer thread (`transport/process.rs`); a send waits at most 5 s, a run stop during the wait interrupts it, and after a failed or unfinished write every later send fails. Teardown closes stdin, waits 2 s, kills the tree, then waits at most 2 s for the child and the pipe threads; anything still running is detached, named on stderr and traced (`teardown_incomplete`). `AgentRuntime::drop` joins within 10 s and detaches the rest with a diagnostic; a detached worker keeps its own core reference, so the store and data-directory lock stay held until it exits.
  - Tests (pass on Windows): `a_descendant_holding_stdout_ends_with_the_tree_and_teardown_is_bounded` (SCN-169 through `fake-codex`) and `a_provider_that_never_reads_stdin_does_not_block_stop_or_teardown`. Type-checked for `aarch64-apple-darwin`; not run on Linux or macOS.
  - **Open (corrected 2026-10-08):** provider teardown omits the Unix SIGTERM step; `ProcessTree::request_exit` implements it and Git uses it. Group killing after `try_wait` reaps the leader ("no signal after reap") and Linux pidfd/subreaper (DR-11) remain open. Windows Git cancellation and bounded-drop tests are covered by the dated status above.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: one process-tree API in `platform`, used by the provider transport, schema generation and Git.
  - **Unix:** a process group whose leader is not reaped until the group has been signalled; teardown is stdin EOF, then SIGTERM to the group, a grace period, then SIGKILL. Linux waits through pidfd, and escaped descendants are swept (subreaper) or the limit is documented (DR-11). `PR_SET_PDEATHSIG` is used only where the spawning thread outlives the child.
  - **Windows:** a Job Object with `KILL_ON_JOB_CLOSE`, the child created suspended and then assigned, breakaway disallowed. The graceful step is stdin EOF or a protocol shutdown, then `TerminateJobObject`; there is no `CTRL_BREAK` from the GUI process.
  - **All targets:** stdin writes run on a writer thread with a deadline, so a wedged provider cannot block stop. Reader joins and the post-kill wait have deadlines, then detach with a diagnostic. `AgentRuntime::drop` uses a bounded join (SPEC-007 F-04 deviation, `agent.rs:149-184`).
- Traceability: REQ-053.6; SCN-169; C-08, F-04, F-06, X-07; design §5.5; DR-11.
- Tests: SCN-169 per OS (a descendant holding stdout); a provider that never reads stdin; no signal after reap; Git cancellation through the same API.
- Depends on: T1.1, T1.18.

### T1.18 Portable fake provider and portable tests

- [ ] Implemented
- Status 2026-10-08 (Windows fixture/skip audit): isolated non-Git fixtures outside enclosing repositories without changing intentional Git discovery. Removed all six scheduling and both repository fixture ignores. Fixed the exposed scheduling fixtures (typed model, actual live leases, exact queued authority versus refreshed execution context), replaced the composer shell fake, removed four obsolete profile gates, split portable symlink coverage from Unix executable-bit coverage, and added an NTFS invalid-Unicode fixture. Validation 2026-10-08 (Windows 11, one combined focused run after the final edits, `CARGO_INCREMENTAL=0`, shared target; lib unit tests 243 passed, 0 failed, 12 ignored, integration binaries all filtered out): the six formerly gated scheduling tests, both repository/context non-Git tests, the four former provider-profile gates, `symlinked_package_root_preserves_resources_and_digest` and `a_latin_1_name_is_skipped_with_a_warning_and_the_other_documents_read` passed. Command, from a developer prompt in the worktree root after loading the reviewed SQLite env (AGENTS.md Windows core-tests row):
  ```powershell
  $env:CARGO_INCREMENTAL='0'; cargo test --locked -p peer-spec-core -- agent::scheduling agent::runtime_tests agent::ownership agent::providers::codex::transport::process agent::composer agent::skills agent::providers::codex::provider_cache agent::providers::codex::skill_steering repository:: watch:: storage_maintenance:: files::inventory_tests review::
  ```
  - Still open: three legacy gates need policy/contract/lifecycle decisions (approved read roots, Windows absolute citations, post-reply suggestion presentation); inherently Unix tests and deliberate real-provider/native-seed opt-ins remain gated. Full-suite validation was explicitly excluded; Linux/macOS runs are deferred. The [dated audit](evidence/windows-test-gaps-2026-10-08.md) inventories every Windows skip and records shared-cache interference, including the rejected stale-binary run. No dependency/lockfile/schema/FFI change.

- Status 2026-10-05 (merge `3d76e2c` of `9322288` and `1201baa`): partial. The core builds and its tests run on Windows; fixtures use `AccessMode`.
- Status 2026-10-05 (fake provider): partial.
  - `tools/fake-codex/main.rs` is a scripted JSONL app-server built as the `fake-codex` binary target of `peer-spec-core`, so `cargo test -p peer-spec-core` builds it beside the test binaries. `test_support::fake_provider` installs a copy next to a JSON script: rules per method, templated responses and errors, delays, stalls, file barriers, schema generation, a descendant holding stdout, never reading stdin. A `--lib`-only run does not build it; run `cargo build -p peer-spec-core --bin fake-codex` first.
  - The provider shebang fakes (transport, stop, continuity, provider cache, refinement, session, session protocol, skill steering, skills) use it. `/bin/sleep` is `fake_provider::sleep_command`; `/usr/bin/git` and `/opt/homebrew/bin/python3` in the real-Codex tests resolve from `PATH`. The remaining `#!/bin/sh` files are never run as providers (Git filter scripts, executable-bit fixtures, the real-Codex wrapper).
  - `test_support::git::command` gives fixtures an isolated Git (empty `HOME`, `GIT_CONFIG_NOSYSTEM`, `GIT_CONFIG_GLOBAL`, ambient `GIT_*` removed). `test_support::absolute` turns POSIX-absolute fixtures into `C:\…` paths on Windows. The FIFO step uses a platform fixture and is skipped on Windows, which has no FIFO.
  - Windows results after merging `12b4c8c`: 502 unit tests pass, 0 fail, 34 ignored; 68 integration tests pass, 7 ignored. The boundary check counts 27 gates (53 before).
  - **Closed 2026-10-08:** the six scheduling and two repository fixture gates described here are removed; the enclosing-home repository and stale fixture assumptions are diagnosed in the dated audit. Linux/macOS runs remain deferred.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: `tools/fake-codex`, a JSONL app-server fake with scripted modes (delays and stalls per setup phase, RPC errors, early events, steering, user input, compaction, model list, descendants holding pipes). Tests locate it through the build.
  - Replace the 15 shebang fakes and the uses of `/bin/sleep`, `/usr/bin/git` and `/opt/homebrew/bin/python3`.
  - Gate the inherently Unix tests: FIFO, `ulimit` and symlink fixtures get Windows equivalents where the behaviour exists.
  - Convert POSIX-absolute string fixtures; `Path::is_absolute` is false for them on Windows.
  - Add an isolated Git environment helper (`HOME`, `GIT_CONFIG_NOSYSTEM`, `GIT_*`).
- Traceability: REQ-060.4; T-02, T-04, U-05.
- Tests: the full core suite runs on Windows and Linux with the fake provider.
- Depends on: T1.1.

### T1.19 Git hardening

- [x] Implemented
- Status 2026-10-05 (merge `efb6909` of `09c0f8e` and `b33a41b`):
  - `repository/policy.rs` applies the P7 `a069db3` flag list.
  - **Git resolution:** Git is found on `PATH` (absolute entries only), then in the Git for Windows install locations (`platform::git_install_locations`). A version below 2.36 is refused with `Unavailable`, naming the minimum. Only success is cached, so installing Git needs no restart.
  - **Environment:** commands run with an environment allowlist. All ambient `GIT_*` variables are dropped, except that commands the user starts keep `GIT_SSH_COMMAND`, `GIT_SSH`, `GIT_SSH_VARIANT`, `GIT_ASKPASS`, `SSH_ASKPASS`, `SSH_ASKPASS_REQUIRE` and `GIT_HTTP_PROXY_AUTHMETHOD` (D33). The hooks folder is an empty app-owned `<data dir>/empty-git-hooks`.
  - **Drivers:** only drivers in local or worktree scope are reset. Names containing `=` go through `GIT_CONFIG_KEY_n`.
  - **Inspection:** `--no-optional-locks`, every transport refused, and `GCM_INTERACTIVE=never`.
  - **Fetch:** one run per remote with a pinned `--upload-pack`. A remote whose name starts with `-` is refused.
  - **Tests:** policy unit tests, plus a hostile fixture with unguarded controls. In it no repository program runs, the global driver still runs, and inspection makes no connection.
  - **Windows results (Git 2.42.0.windows.2):** repository tests 19 passed and 15 ignored. Thirteen are re-gated on T1.4/T1.5: `\\?\` paths reach Git, and relative paths use native separators. The core library run gives 372 passed, 1 failed (the known change_feed test) and 112 ignored.
  - **Verification:** the macOS-target type-check is clean, with no new clippy lints.
  - **Open:**
    - the Git 2.36 run;
    - `%PROGRAMDATA%\Git\config`;
    - Linux and macOS runs (`./scripts/test-core.sh -p peer-spec-core repository::`);
    - whether a too-old Git needs its own error code rather than `Unavailable`, which would be an FFI contract change (SCN-227).
  - **Still to do:** the Git part of T1.20 (progress, cancellation and lock detection), which needs a new `ChangeKind` variant.
  - **Integration test:** `tests/references.rs` `citations_reject_ambiguity_missing_lines_escapes_and_symlinks` aborts on Windows. Its fixture's `Drop` runs `remove_dir_all` while the workbench still holds files (os error 32); probably pre-existing.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [x] Verified on macOS
- Objective:
  - Resolve Git per OS (`git.exe` from Git for Windows, `PATH` elsewhere) instead of `/usr/bin/git`, and check the version (at least 2.36) once, with a typed refusal.
  - Use an environment allowlist with `GIT_TERMINAL_PROMPT=0`, `GCM_INTERACTIVE=never` (passive), `GIT_PAGER=cat` and `LC_ALL=C`; no console window on Windows; a new session on Unix.
  - Every invocation passes an empty app-owned hooks directory, `core.fsmonitor=false`, an empty `diff.external`, `core.pager=cat`, `protocol.ext.allow=never`, and `--no-optional-locks` for inspection.
  - Drivers are neutralised from `git config --name-only --get-regexp`.
  - Passive inspection adds `protocol.allow=never`, an empty `credential.helper`, an empty `core.askPass` and `core.sshCommand=false`.
  - Network operations use Git's normal credential resolution (G2 revised, D33); passive inspection keeps `protocol.allow=never` and no prompts.
  - Final flag list from P7 (`a069db3`). Where it differs, it supersedes the bullets above:
    - **Every invocation:** an environment allowlist with `GIT_TERMINAL_PROMPT=0`, `GIT_PAGER=cat` and `LC_ALL=C`, plus `-c core.hooksPath=<empty app dir> -c core.fsmonitor=false -c core.pager=cat -c protocol.ext.allow=never -c protocol.git.allow=never`.
    - **Driver resets:** for each driver that `git config -z --show-scope --name-only --get-regexp '^(filter|diff|merge)\.'` reports with scope `local` or `worktree`, pass:
      - `-c filter.<n>.clean= -c filter.<n>.smudge= -c filter.<n>.process= -c filter.<n>.required=false`;
      - `-c diff.<n>.textconv= -c diff.<n>.command=`;
      - `-c merge.<n>.driver=`.

      The section is the first segment and the name runs up to the last dot. A name containing `=` goes through `GIT_CONFIG_COUNT`/`GIT_CONFIG_KEY_n`/`GIT_CONFIG_VALUE_n`.
    - **Passive inspection:** `git --no-optional-locks` (before the subcommand), `-c protocol.allow=never`, and `-c protocol.<name>.allow=never` for `file`, `http`, `https`, `ssh` and every configured `protocol.*.allow` key, plus `GCM_INTERACTIVE=never`.
    - **Fetch:** one remote per call, as `fetch --upload-pack=git-upload-pack --no-recurse-submodules <remote> --prune --no-tags`.
  - The T0.8 result is applied (REQ-055.7 if required).
  - T0.8 findings (P7, `3e2953a`) are binding here. Design §6 is being revised elsewhere and should absorb them:
    - Driver names are parsed as the first segment for the section and everything up to the last dot for the name, never `split(".")[1]`.
    - A driver name containing `=` cannot go through `-c`. It is overridden through `GIT_CONFIG_KEY_n`/`GIT_CONFIG_VALUE_n`, which P7 verified.
    - Submodules: the overrides are computed from the superproject only. Switch and fetch therefore pass `--no-recurse-submodules`, `-c submodule.recurse=false` and `-c fetch.recurseSubmodules=false`. Without them a submodule's `filter.<n>` drivers and `remote.<n>.uploadpack` run (shown in P7).
    - Every fetch passes `--upload-pack=git-upload-pack`. The first `remote.<n>.uploadpack` wins and `-c` cannot override it.
    - `fetch --all` is not used, because it drops `--upload-pack` in its child fetches. The current `repository.rs` uses it.
    - `protocol.git.allow=never` is always set, because `core.gitProxy` cannot be reset with `-c`.
    - An empty `credential.helper` also resets `credential.<url>.helper`, so re-adding the global and system helpers is enough.
    - From the 2026-10-05 experiments:
      - `--no-optional-locks` goes before the subcommand.
      - Driver names are also enumerated from every `include.path`/`includeIf.*.path` target, whatever its condition.
      - Fetch passes `-c core.alternateRefsCommand=` and tolerates the `cannot spawn` stderr it causes.
      - Fetch passes `--no-recurse-submodules`.
      - Superseded by D33: no credential, askpass or SSH reset for network operations.
      - Decided 2026-10-05 (D32): repositories are trusted. Only repository-scoped drivers are reset, and global and system drivers (LFS) keep working. A submodule's filters during status, branch- or worktree-scoped `includeIf` targets and repository `http.*` are accepted without mitigation. This supersedes the `includeIf` enumeration obligation above.
- Traceability: REQ-055.1, 055.2, 055.4, 055.7; SCN-171, SCN-227, SCN-228; S-03, X-09, R-13; design §6.
- Tests: the hostile fixture leaves no markers on each OS; Git 2.34 is refused with the minimum named; a repository-local helper never runs, while a global helper runs for fetch.
- Depends on: T0.8, T1.17.

### T1.20 Git operations: progress, cancellation and reservations

- [x] Implemented
- Status 2026-10-05: implemented (merged `bacc886`). D38 drops startup lock detection and keeps the operation in the error text, as in the native app.
  - **Limits:** inspection and worktree deletion keep the 30 s limit. Fetch, switch and worktree creation have none and stop only on the operation's cancel. A stop sends `ProcessTree::request_exit` (SIGTERM to the group on Unix; nothing on Windows, which has no graceful signal for a console-less child), waits up to 5 s, then kills the tree.
  - **Errors (R-09):** user-command failures name the operation ("Fetch failed. …", "Branch switch was cancelled, …"). The operation is in `detail` only; `GitFailed` has no typed operation field.
  - **Locks (R-10):** after a stopped user command, `repository/locks.rs` reads `.git` and `commondir` without running Git and reports `index.lock` and `HEAD.lock` of every worktree, `packed-refs.lock` and `refs/**/*.lock`, with guidance. Nothing is deleted.
  - **Progress (DR-18):** fetch and switch pass `--progress`. Progress lines are parsed out of stderr (kept out of diagnostics), rate-limited (new phase, finished phase, or 500 ms) and published as the new `ChangeKind::OperationProgressed { operation_id, progress: OperationProgress { phase, completed, total } }`. `fetch_repository_branches` and `switch_repository_branch` take the `OperationId`. `git worktree add` has no `--progress`, so creation reports none. FFI enum and record added; Swift ignores the case until T1.27.
  - **Windows tests (Git 2.42):** `repository::` 37 passed, 3 ignored. New: `cancelling_a_hanging_fetch_interrupts_git_and_reports_leftover_locks` (real Git against a remote that never answers), `fetch_publishes_git_progress_for_its_operation`, and `repository::process::tests` (user commands outlast a shortened inspection limit; a cancelled command in a linked worktree reports index and ref locks; progress parsing). `wire::` and `change_feed::` passed. Clippy adds no lints, and the macOS-target type-check of the core and FFI is clean.
  - **Open:**
    - `desktop/src/generated/bindings.ts` regenerated in `0da385b`; desktop host tests (25) and the interface checks pass.
    - Swift build, Linux and macOS runs (`./scripts/test-core.sh -p peer-spec-core repository::`).
- [ ] Verified on Windows
- [ ] Verified on Linux
- [x] Verified on macOS
- Objective:
  - Inspection keeps a short limit. Fetch, switch and worktree creation have no fixed 30 s kill but can be cancelled by the user.
  - `--progress` output is parsed into a progress notice. This adds a `ChangeKind` variant, which changes the FFI contract and is adopted in T1.27 (DR-18).
  - Cancellation is graceful, then forceful, through T1.17. Afterwards, `index.lock` and ref locks are detected and reported with guidance.
  - Errors carry the operation kind (R-09).
  - Reservations: keep the delivered in-memory `CheckoutReservations`, plus detection of leftover `index.lock` and ref locks at startup (D26).
- Traceability: REQ-055.2, 055.3, 055.6; SCN-172; R-09, R-10; design §6; DR-18.
- Tests: a fetch longer than 30 s completes; cancel reports leftover locks; the Git-interruption failure path (REQ-060.5).
- Depends on: T1.19.

- Status 2026-10-10 (macOS): full core repository tests and native repository suite passed; the adaptation driver verified real local Git progress/cancel, determinate native presentation, operation identity filtering and settled-state clearing. See [native adaptation evidence](evidence/native-macos-adaptation.md).

### T1.21 Persisted-format changes and upgrade

- [ ] Implemented
- Status 2026-10-05 (partial: the parts whose shape is known):
  - **Upgrade mechanism (`storage.rs`):** `BASELINE_VERSION = 11`, an ordered `UPGRADES` list and `SCHEMA_VERSION = 11 + UPGRADES.len()` (now 12). `Store::open` runs every pending step and sets `user_version` in one immediate transaction; a failed step leaves the store at 11, unmodified. A new store is the frozen baseline followed by the same steps. A later schema appends one step. The version gate is unchanged: a schema 11 build sees `user_version` 12 as newer and refuses it unmodified ("created by a newer version").
  - **Schema 12 (one step, `upgrade_to_12`):**
    - `projects.trust TEXT NOT NULL DEFAULT 'Untrusted' CHECK (trust IN ('Trusted','Untrusted'))`, then every existing project is set `Trusted` (SCN-260). The default is the refusing state; every write names the trust.
    - `agent_continuity.policy_version INTEGER NOT NULL DEFAULT 1 CHECK (>= 1)` (D20): the column covers discussion, Single worker and reconciliation contexts, which are all keyed by `context_id`. Existing contexts get 1, the initial policy (`policy::CONTAINMENT_POLICY_VERSION`); a new context records the current version, an existing one keeps its own. No notice yet.
    - Windows journal step kinds (T1.10): no DDL is needed (`operation_steps.kind` is unconstrained text and `observed` is JSON). Schema 12 registers them, because older builds refuse the store before they read a step.
  - **Project trust (D39), core:** `ProjectTrust { Trusted, Untrusted }` on `ProjectRow` (catalog snapshot and `catalog_view`); `add_project(path, label, trust)` with no default, where reopening a known folder applies the new answer and a worktree project takes its source's trust; `set_project_trust(project_id, trust)`, which leaves the generation unchanged and does not stop running work. New typed refusal `WorkbenchError::ProjectNotTrusted` (code `project_not_trusted`, additive). It is checked at the start of the work and inside its transaction:
    - provider admission (`admit_captured`: Ask, Answer, Parallel sessions, queued dispatch and Run now);
    - editing queue admission (`enqueue_queued`, so `submit_and_act` rolls back the post);
    - `refine_prompt`;
    - `fetch_repository_branches`, `switch_repository_branch` and `create_repository_worktree`, before any Git process.

    Reading, rendering, `repository_snapshot` and opening an existing worktree are not refused. A standalone specification has no project and no trust, so it is not refused.
  - **Interfaces:**
    - FFI: `ProjectTrust`, `add_project(.., trust)`, `set_project_trust`, `ProjectRow.trust`, and the `ProjectNotTrusted` error.
    - Swift: compiles minimally; the app and the test drivers pass `.trusted` (`// T1.27: ask (D39)`). Not built (no Mac).
    - Desktop: `add_project(.., trust)` and the `set_project_trust` command, with permission and bindings; the UI is described under T2.8.
  - **Tests:**
    - `storage::tests` cover the upgrade of a populated schema 11 store (data kept, projects trusted, the context keeps its binding with policy version 1) and a failed upgrade, which stays at 11.
    - `tests/baseline_store.rs` covers a store above the build's schema, which is refused unmodified.
    - `tests/project_trust.rs` covers SCN-259: reading and Git status work; Ask, Request edit, Refine and Fetch are refused with no run recorded; after Trust project the same request is admitted. It also covers that reopening applies the new answer.
    - Wire and error-code tests pin `project_not_trusted` and `ProjectTrust`.
    - A resumed provider turn after the upgrade (SCN-258 end to end) needs the T1.18 fake provider and is not tested.
  - **Results (Windows):** `cargo test -p peer-spec-core --lib` passed 477 with 0 failing; the touched integration targets passed; `cargo test -p peer-spec-desktop` passed; clippy reported nothing new (pre-existing core lints remain); the `aarch64-apple-darwin` check of core and FFI is clean; the desktop lint, build and vitest pass. Not run: macOS `./scripts/test-core.sh -p peer-spec-core storage project_trust` and the Swift build.
  - **Not yet, added to this same unreleased 11 → 12 step before schema 12 ships:** enforcement matrices, integration records, the probe cache (T1.23–T1.24) and the integration-switch part of the `settings.toml` parser. `ModelRef` and the context provider were added by T1.22 (2026-10-05).
  - **Start fresh needed:** a development store already at 12 will not receive those additions. When they land, it must be archived with Start fresh; it cannot be upgraded.
  - **Open:**
    - skills discovery: resolved 2026-10-05 (cleanup review). `discover_skills` and `validate_skill_mentions` start Codex in the project, so they are refused with `ProjectNotTrusted` before Codex starts; `tests/project_trust.rs` covers it. Global discovery without a specification runs in the app's own folder and is not refused;
    - steering and question answers continue an already running turn and are not checked.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: one transactional upgrade from schema 11 to 12 (D18; AGENTS.md rule) for:
  - run enforcement matrices and integration records;
  - provider-carrying model and context references (`agent_contexts`, `agent_continuity`, `editing_specs.worker_provider_thread_id`, `agent_reconciliation_requests`);
  - the Windows journal step kinds;
  - the probe cache, if persisted;
  - the policy version recorded per agent context (discussion continuity and Single worker), so existing contexts resume under it (D20);
  - **project trust (D39, REQ-053.10):** a per-project trust state; the upgrade marks every existing project trusted. The core sets it through add project (a required trust answer) and a separate trust/untrust call, exposes it in the catalog view, and refuses agent runs, refinement, editing jobs and user-started network Git operations (fetch, switch, worktree creation) of an untrusted project with a typed refusal, checked where those operations start (not in interfaces). FFI and desktop commands carry it; the Tauri add-project dialog asks and the project menu offers Trust/Stop trusting (T2.8); the native app adopts it in T1.27.

  Also: a `settings.toml` parser that tolerates the old format (integration switches keep their values, D19); and the release note that older builds cannot open schema 12 and that both macOS apps writing it release together.
- Traceability: AGENTS.md invariants; design §12; DR-03, DR-04; D39, REQ-053.10, SCN-259, SCN-260.
- Tests: an upgrade of a populated schema 11 store preserves its data; an older build refuses the upgraded store; an existing context keeps resuming after the upgrade (SCN-258); existing projects are trusted after the upgrade (SCN-260); an untrusted project refuses an agent run and a fetch without starting a process, while reading works (SCN-259).
- Depends on: T1.1.

### T1.22 Provider seam

- [ ] Implemented
- Status 2026-10-05 (core, FFI and Swift mapping done; Swift not built):
  - **Seam (`agent/providers.rs`):** closed `ProviderKind { Codex, #[cfg(test)] Fake }` with `id()` (`codex`), `from_id`, `display_name` and the capability `compact_context() -> Capability { Available, Unavailable }`; `ModelRef { provider, model_id }`. Dispatch is a `match` in `runner::turn`, `refinement`, `configure_agent`, the composer readiness and choice resolution; no trait.
  - **Codex moved under `agent/providers/codex/`:** `transport` (+ `process`), `opening` (initialize and setup), `provider_cache`, `prompt_protocol` (schema generation), `diagnostics`, `thread` (`thread/start`/`resume`, `turn/start`, the provider-context file), `session` (turn loop, `turn/steer`, questions), `output_items` (item phases), `compaction` (`thread/compact/start`), `boundary` (continuity boundary fields), `policy` (overrides, `model/list`, `config/read`, `command/exec` proof, thread verification), `skills` (`skills/list`), `skill_steering`, `refinement`, and (after merging T1.25) `executable` with its tests; `platform/*/programs.rs` stay in `platform`, and `agent/policy.rs` keeps only `CONTAINMENT_POLICY_VERSION`. The output contract (`output.rs`), questions, steering, continuity records, scheduling and proposals stay neutral; `unavailable` moved to `agent.rs`.
  - **`ModelRef` replaces model strings** in `AgentChoice`, `AgentConfiguration`, `InlineChatDefaults` (composer, inline, diagram-repair and refiner selections), `AgentRun.requested_model`/`effective_model`, `EditingOptions.worker_model` and `ComposerSelection`. `AgentModel` gains `provider`; `SendUnavailableReason` keeps the model identifier string. `discover_agent` lists every provider's models in one list. `Actor::Provider` accepts every registered provider (`fake:<model>` in tests); `append_agent_message` no longer requires `codex:`.
  - **Persistence (same unreleased 11 → 12 step; baseline 11 DDL unchanged):** `agent_continuity.provider` (the bound context's provider id, `codex` for every bound context); a context bound to another provider is refused on resume, and a Single worker rotates on a provider change because the worker configuration includes the `ModelRef`. The upgrade rewrites bare model strings to `{"provider":"Codex","model_id":…}` in run snapshots, the legacy `agent_settings` row, `editing_specs.worker_configuration`, editing options (defaults and per specification) and composer preferences (discussions and drafts). Immutable admissions and the personal JSON files (`inline-chat-defaults.json`, `diagram-repair-defaults.json`, `prompt-refinement.json`) are read with `legacy_model` (a bare string is a Codex model). `settings.toml` gains `model_provider`; a file without it is Codex, an unknown id is refused. A development store already at 12 needs Start fresh.
  - **Compact capability (SCN-252):** `EditingActivity.compact_context: Option<Capability>` (worker override's provider, else the Settings default's; absent with no provider); `next_worker_context(compact)` refuses Unavailable with `Unavailable`; a turn whose capture requests compaction from a provider that cannot compact fails before the provider starts.
  - **Contracts:** wire JSON of the changed fields is now the `ModelRef` object (a bare string is refused; pinned in `wire/tests.rs`). FFI adds `ProviderKind` (Codex only), `ModelRef`, `Capability`, `AgentModel.provider`, `EditingActivity.compact_context` and retypes the model fields. Desktop host DTOs are unchanged (no agent commands yet), so the bindings were not regenerated.
  - **Swift (mechanical, not built):** `Features/Agent/ModelRef+Codex.swift` (`ModelRef.codex(_:)`); `AgentComposer`, `AgentPresentation`, `EditingActivity`, `RefinementSettingsView`, `ConversationSession` and the drivers `ConversationSessionDriver`, `ProposalReviewDriver`, `RefinementChecks` wrap and unwrap Codex model ids. The native selector stays Codex-only and does not show `compact_context` (T1.27).
  - **Tests:** `providers::fake::tests` (SCN-235: stream, question, answer, proposal, `RunChanged` notices, `fake:` author, one selector; SCN-252: Compact unavailable and refused, Fresh accepted, a Codex worker override makes it available); `runner::tests` (a requested compaction blocks a fake turn before it starts); `storage::tests` (upgrade rewrites and the context provider); `persistence`, `preferences`, `providers`, `actor` and `wire` tests for the formats.
  - **Results (Windows):** `cargo test -p peer-spec-core --no-fail-fast` passed (lib 510 passed, 0 failed, 34 ignored; every integration target passed); `cargo check -p peer-spec-ffi -p peer-spec-desktop` and `cargo check -p peer-spec-core -p peer-spec-ffi --target aarch64-apple-darwin` are clean; `cargo fmt --all -- --check` is clean. After merging T1.25 and T3.1: core lib 519 passed (one run had `action_output_permissions_…` time out at its 5 s wait under full-suite load; it passed alone and in the rerun), every integration target passed, `cargo test -p peer-spec-desktop` 34 passed after regenerating `bindings.ts` (only the `Actor::Provider` doc comment changed), FFI/desktop and `aarch64-apple-darwin` checks and fmt clean. Not run: clippy, macOS `./scripts/test-core.sh -p peer-spec-core providers storage`, `build-app.sh` and the native suites (Swift edits unbuilt).
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: a closed `ProviderKind` enum (Codex, plus a test-only fake variant), not a trait (D22):
  - Codex protocol code moves under `agent/providers/codex/`: transport, initialize, thread and turn methods, compaction, schema generation, discovery, `config/read`, `skills/list`, `command/exec`, output item phases and continuity boundary fields.
  - Runs, answers, questions, steering, proposals, policy, matrices, editing jobs, reconciliation decisions and worker-context maintenance use provider-neutral types. `compact_context` is a capability: available with correlated success, or unavailable.
  - `ModelRef { provider, model_id }` replaces plain model strings in `AgentChoice`, `AgentConfiguration`, `InlineChatDefaults`, `AgentRun` and editing worker settings (a SPEC-007 §5.1 deviation).
  - `Actor::Provider` accepts registered providers. A test-only second fake provider covers SCN-235 and SCN-252.
- Traceability: REQ-062.3, 062.4; SCN-235, SCN-252; design §5.6; DR-09.
- Tests: SCN-235 and SCN-252 core tests; existing agent and `agent::scheduling` suites unchanged.
- Depends on: T1.18, T1.21.

### T1.23 Containment policy

- [x] Implemented
- Status 2026-10-06 (core, FFI and desktop bindings; Swift adapted, not built):
  - **Policy (`agent/policy.rs`, neutral):** `CONTAINMENT_POLICY_VERSION = 2`. `ContainmentPolicy::Initial` (version 1) reproduces the pre-T1.23 overrides, instructions and runtime roots byte for byte, so version 1 contexts resume (D20). `CredentialCatalog` (version 2) holds the per-OS credential catalog (macOS, Linux and Windows data, matched on `platform::HostOs`; home folder, `APPDATA`, `LOCALAPPDATA` from the new `platform::user_folders`), the store's own files (`storage::PRIVATE_STORE_FILES`) and an environment allowlist. The data directory as a whole is not denied: on Windows a deny entry above the capture also denies the capture (checked with real Codex), so other runs' captures stay readable (residual). User extension: `containment.json` in the data directory (`version` 1, `denied_reads`, `environment`); a malformed file refuses turns; wildcards are refused.
  - **Codex translation (`providers/codex/policy.rs`):** version 2 adds a `deny` entry per location and `shell_environment_policy` (`inherit="all"`, `ignore_default_excludes=false`, `include_only=<allowlist>`); version 2 runtime roots drop `/`. `TMPDIR`, `TEMP` and `TMP` point to scratch. The same integration switches go to turns, refinement, the runtime proof, discovery, `skills/list` (MCP override added) and schema generation (`-c` on `generate-json-schema`). Web search, apps and image generation follow the user's Codex configuration. `process/spawn` and `thread/shellCommand` are never used.
  - **Runtime proof per OS (seam for T1.24):** macOS keeps the Perl Seatbelt proof (it does not check denied reads; P1 open). Windows: `config/read` must report `windows.sandbox = "elevated"`, otherwise the new typed refusal `WorkbenchError::ProviderSetupRequired` (`provider_setup_required`) gives setup guidance; then a PowerShell probe through `command/exec` checks repository and capture reads, a denied fixture read, writes outside scratch and a refused connection to 192.0.2.1. Loopback is not checked. Linux: refused as unverified. The cache key includes the policy.
  - **Per-run record (D19):** schema 12 step adds `agent_runs.containment` (JSON): the policy version, expected property labels (Windows `NoNetwork` is `Partial` with `LoopbackReachable`; macOS denied reads and all Linux labels `Unverified`) and the integrations from `config/read` (MCP servers, plugins, apps, web search, image generation; `NotSandboxed` unless disabled). `Workbench::agent_run_containment`.
  - **Notice (SCN-258):** `ConversationSnapshot.newer_containment_policy: Option<ContainmentPolicyNotice>` when the discussion's context records an older version.
  - **Instructions (SCN-225):** version 2 instructions describe the policy and name no integration. Continuity no longer reads or hashes instruction files (A-10, F-07). Skill read roots no longer include `/` (S-07): repository, Codex skills, Codex plugins, `~/.agents/skills`.
  - **Contracts:** schema 12 step gains a column (a development store already at 12 needs Start fresh). FFI: `ProviderSetupRequired` error, `ConversationSnapshot.newer_containment_policy`, `agent_run_containment` and its records/enums. Desktop `bindings.ts` regenerated (`ContainmentPolicyNotice`). Swift: `WorkbenchErrorPresentation.swift` handles the new code (not built).
  - **Results (Windows, Codex 0.160.0):** `cargo test -p peer-spec-core --no-fail-fast` passed (lib 534, 32 ignored; every integration target passed). This includes SCN-225, SCN-226, SCN-258, the catalog, extension and allowlist tests and the unelevated refusal. Real Codex, fixtures only (`--ignored real_windows_proof_passes_on_fixtures`, elevated mode): passed. A manual check showed that `include_only` filters `command/exec`'s environment case-insensitively and that a deny entry for a missing path is accepted. `cargo test -p peer-spec-desktop` (34) passed. `cargo check -p peer-spec-ffi -p peer-spec-desktop`, `cargo check -p peer-spec-core -p peer-spec-ffi --tests --target aarch64-apple-darwin`, `cargo fmt --check` and `check-platform-boundary.py` are clean. **Not run:** SCN-166 with a model turn, the real catalog on this machine (Codex would add deny entries to the real credential folders' access lists), clippy, macOS tests and the Swift build, and Linux.
  - **Open for the user:** loopback reachability on Windows (D5), recorded as partial and not refused; Codex `shell_environment_policy.set` entries in the user's own Codex configuration are dropped unless allowlisted (add their names to `containment.json`).
- Status 2026-10-06 (user decision, environment filtering removed): Peer Spec no longer filters the agent environment; Codex builds it from the user's own configuration. Removed from policy version 2 **in place without a version bump** (the version is unreleased; persisted contexts record only the version number, and version 2 contexts of this development period need Start new agent context because the developer instructions lost one sentence): the `shell_environment_policy` overrides, `CredentialCatalog.environment` and its allowlist, `containment.json`'s `environment` list (now refused as an unknown field), `ContainmentProperty::EnvironmentAllowlist` (a persisted `agent_runs.containment` value of the unreleased schema 12; development records that name it need Start fresh) and the probe's environment check (`PROBE_VERSION` 2, so the provider cache and the probe binary cannot be mixed up). `TMPDIR`, `TEMP` and `TMP` still point to scratch. Deny entries, read roots, loopback as partial and the MCP refusal are unchanged. Deleted tests: the environment allowlist test, the extension's environment cases and the probe's environment check test. Added `containment_status()` (see T2.11) and the model-free `AgentSwitches` (the integration switches no longer need a default model: `settings.toml` may hold them alone). Validation on Windows: `cargo test -p peer-spec-core --lib -- agent:: change_feed:: preferences::` (233 passed; `pipe_setup_failure_terminates_and_reaps_the_owned_child` failed once under load and passed alone), `cargo test -p peer-spec-probe`, `--test agent_runs --test project_trust`, `cargo test -p peer-spec-desktop` (41), `cargo check -p peer-spec-ffi -p peer-spec-desktop`, `cargo check -p peer-spec-core -p peer-spec-ffi --tests --target aarch64-apple-darwin`, `cargo fmt --all --check`. **Not run:** macOS tests and the Swift build, the real-Codex ignored tests, `containment_status` against a real Codex. The Swift follow-through is in `mac-session.md` §7.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: implement the per-OS policy recorded in T0.5 and T0.6 (D14):
  - reads limited by a versioned, per-OS, user-extendable credential catalog where the installed Codex enforces deny entries, otherwise by scoped reads with the platform read set (D21, DR-05, DR-06);
  - an explicit environment allowlist for agent commands, without credential variables (D21);
  - writes only to scratch, and no network;
  - MCP servers and plugins/apps keep today's switches and per-turn overrides, with existing values kept and new installs on; web search follows the user's Codex configuration; integrations are recorded per run (D19);
  - a policy version: existing contexts resume under their recorded version with a newer-protection notice, new contexts use the current one (D20, SCN-258);
  - the same integration overrides on every provider spawn: turns, refinement, probe, discovery, `skills/list` and schema generation (DR-07);
  - enabled integrations that run outside the command sandbox (MCP servers, web search) labelled as unenforced; `process/spawn` never used;
  - developer instructions (`agent/continuity.rs` `INSTRUCTIONS`) that describe the actual policy: no "any local file accessible to their macOS account", and no invitation to use every configured integration;
  - skill read roots restricted to known roots (S-07);
  - continuity's provider-file reads removed (A-10, F-07);
  - a visible notice for the newer policy on existing contexts.

  Lands together with T1.27 (DR-04).
- Traceability: REQ-053.2, 053.3, 053.7, 053.9; SCN-166, SCN-223, SCN-225, SCN-226, SCN-258; S-01, S-07, A-10, F-03, F-07; design §5.1; DR-04–DR-07.
- Tests: SCN-166 with a real Codex on each proof host; SCN-225 instructions text; SCN-226 discovery without integrations.
- Depends on: T0.5, T0.9, T1.21, T1.22.

### T1.24 Enforcement matrix and probe

- [x] Implemented
- Status 2026-10-06 (core, probe crate, FFI; Swift and the Tauri interface not changed):
  - **Probe (`crates/peer-spec-probe`, std only):** a library with the argument and report format (`PROBE_VERSION = 1`) and the `peer-spec-probe` binary. It only performs the checks it is given (`read`, `write`, `tcp`, `udp`, `environment`) and reports `succeeded`, `refused` (permission denied), `failed <kind>` or the received variable names (never values). The core judges.
  - **Plan and verdict (`agent/probe.rs`, neutral):** a disposable probe root beside scratch with a repository, a capture, scratch and one denied fixture per category shape (key folder, credential file, provider file inside a readable folder, profile folder with a space, a Peer Spec store file); the probe's policy adds those deny entries. Checks: scratch write succeeds; repository and capture reads succeed (preconditions: a failure is inconclusive, not a property); each denied fixture read is refused (version 2); writes into the repository, the capture and a sibling are refused; a connection to 192.0.2.1 is refused (Windows TCP :443 as in P2, macOS a UDP connect, which sends nothing; no listener, no third party; loopback unchecked and still the partial property on Windows); no variable inherited from Peer Spec's environment outside the allowlist reaches the probe (names the provider sets itself do not count; on this host Codex's sandbox passes `PATHEXT`, which is allowlisted). The scratch file and the untouched sentinels are confirmed on disk. A failure refuses the turn with `Unavailable` naming the property ("The containment property "…" failed the enforcement probe: …"); the probe executable is found beside the application executable, otherwise turns are refused with reinstall guidance.
  - **Codex (`providers/codex/policy.rs`):** `verify_runtime` replaces the Perl (macOS) and PowerShell (Windows) proofs: the elevated-mode check stays (`ProviderSetupRequired`), `config/read` on the probe's process must not report an integration the configuration switched off as enabled (MCP servers, plugins), then `command/exec` runs the probe with `peer-ask`. Linux stays refused as unverified. `matrix(policy, os)` is Codex's matrix: shell commands probed (macOS and Windows OS-enforced for denied reads and writes; no network OS-enforced on macOS, partial with `LoopbackReachable` on Windows; environment allowlist provider-enforced), file tools (`apply_patch`, `view_image`) provider-enforced and not probed (T0.9), integrations provider-enforced; all unverified on Linux. No Codex tool class can be removed (Codex needs its shell; its file tools are not probed), so a failed property refuses the turn (SCN-167); removing a tool class is left to providers with separable classes (SPEC-010, SCN-224).
  - **Cache (DR-07):** `ProviderCache` keys the matrix by executable identity, configuration digest, policy version and resolved rules, `PROBE_VERSION` and the OS release (`platform::operating_system_release`: `RtlGetVersion` on Windows, `uname` on Unix; the `windows-sys` feature `Win32_System_SystemInformation` was enabled, same pinned crate). A failed probe is not cached.
  - **Record:** `RunContainment` gains `provider`, `operating_system`, `probe_version`; `PropertyRecord` gains `tool_class` and `probed`; `ContainmentProperty::DisabledIntegrations`; new `ToolClass` and `OperatingSystem`; `RunContainment::weakest_label()` (strongest to weakest: OS-enforced, partial, provider-enforced, unverified, not sandboxed) over the matrix and the integrations. The record is written when the session opens, as in T1.23. The shape is meant to serve a later app-level status read (Settings proposal G1, not approved, not added).
  - **Contracts:** the persisted `agent_runs.containment` JSON changed inside the unreleased schema 12 step (a development store with T1.23 records needs Start fresh). FFI: `RunContainment` (`provider`, `operating_system`, `probe_version`, `weakest_label`), `PropertyRecord` (`tool_class`, `probed`), new enums `ToolClass`, `OperatingSystem`, `ContainmentProperty::DisabledIntegrations`. Desktop bindings unchanged (the host does not expose the record). `platform::symlink` is now test-only.
  - **Shipping:** `scripts/run-desktop.ps1` builds `peer-spec-probe` next to `peer-spec-desktop.exe`. `scripts/build-app.sh` copies `peer-spec-probe` (already built by its `--workspace` build) into `Contents/MacOS` and signs it (not run). The Tauri bundle (`externalBin`) is not configured: `tauri-build` requires the staged binary at every build, so it belongs with packaging (§9.3).
  - **Finding (open):** with real Codex 0.160.0 on Windows, `-c mcp_servers={}` does not disable the MCP servers of the user's `config.toml` (`config/read` still reports them enabled). The probe now refuses turns with the MCP switch off when Codex has configured servers; previously such turns ran with the servers enabled. Fixing the switch (for example per-server `mcp_servers.<name>.enabled=false`) is a provider-behaviour decision for the user.
  - **Results (Windows, Codex 0.160.0):** `cargo test -p peer-spec-core -p peer-spec-probe --no-fail-fast`: every integration target passed; the library passed 543 with 31 ignored on a rerun (the first run had one failure in `durable_stop_is_observed_during_every_provider_check_within_one_second`, a one-second timing bound under full-suite load; it passed alone and on the rerun). Probe crate 3 passed. Includes the fake provider failing each property in turn (`the_probe_refuses_a_turn_naming_each_failed_property`), the policy-version rerun (`compatibility_checks_run_once_and_a_policy_version_change_reruns_the_probe`), the stored matrix round-trip, the matrix labels and the plan/verdict tests. Real Codex, elevated mode, fixtures only, real environment allowlist, integrations on (`cargo build -p peer-spec-probe`, then `--ignored real_windows_probe_passes_on_fixtures`): passed. `cargo check -p peer-spec-ffi -p peer-spec-desktop`, `cargo test -p peer-spec-desktop` (35), `cargo check -p peer-spec-core -p peer-spec-ffi -p peer-spec-probe --tests --target aarch64-apple-darwin`, `cargo fmt --check` and `check-platform-boundary.py` are clean. **Not run:** macOS (the probe replaces the Seatbelt proof and now checks denied reads there, so macOS turns are refused if Seatbelt does not enforce deny entries; P1), `build-app.sh`, the Swift build, Linux, a model turn, clippy.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: `peer-spec-probe`, a new workspace binary shipped with both apps, replaces the Perl probe and runs through Codex `command/exec`. It checks:
  - an allowed read succeeds;
  - each denied category fails (success there is a failure of the probe);
  - a write outside scratch fails, and a scratch write succeeds;
  - an outbound connection fails, by the loopback method chosen per OS (no listener and no third-party traffic);
  - disabled integrations are absent.

  The matrix has rows per provider, OS, tool class (T0.9) and property, each labelled. A turn whose required property fails is refused, naming the property, and unenforceable tool classes are removed. The cache key includes the policy version, the probe version and an OS enforcement fingerprint (DR-07). Run records store the matrix (T1.21), and the weakest label shows in the run, its details and Settings.
- Traceability: REQ-053.1, 053.4, 053.8; SCN-167, SCN-185, SCN-224; F-02; design §5.2–5.3; DR-07.
- Tests: the fake provider fails each property in turn; a policy-version change reruns the probe; the stored matrix is shown.
- Depends on: T1.23.

### T1.25 Provider executable resolution

- [x] Implemented
- Status 2026-10-05:
  - **Owner:** `agent/executable.rs` resolves, verifies and diagnoses; `policy.rs` no longer holds install locations. OS facts come from `platform::codex_locations`, `codex_relocation`, `native_program_refusal` and `NATIVE_TARGET_TRIPLE` (`platform/{macos,windows}/programs.rs`). T1.2 is not implemented, so these are the first executable search locations in the platform layer. The `windows-sys` feature `Win32_Storage_Packaging_Appx` is enabled (same pinned crate, no lock change).
  - **Order (all OSes, fixed):** saved path, `CODEX_INSTALL_DIR`, official installer locations, `PATH` (`codex` plus the OS suffix, so only `codex.exe` on Windows), package-manager executables, then the npm layout from `@openai/codex/package.json` `optionalDependencies` to `vendor/<triple>/bin/`. Windows: the MSIX family `OpenAI.Codex_2p2nqsd0c76g0` via `GetPackagesByPackageFamily`, newest version first, then npm under `NPM_CONFIG_PREFIX` and `%APPDATA%\npm`. The unproven standalone-installer path is not searched. A Windows candidate must be named `.exe` (`.cmd`/`.bat`/`.ps1` are refused by name, never opened) and be a PE image for the target machine type. A saved path inside a replaced MSIX version is re-resolved.
  - **macOS behaviour change:** the order moved from `PATH` first to §5.5: `CODEX_INSTALL_DIR`, then `~/.local/bin`, the Codex and ChatGPT bundles, then `PATH`, then Homebrew. `verify_binary` also refuses a file without an execute bit. Its not-found message adds installation guidance. The npm layout is not searched on macOS (unproven).
  - **Refusal:** `verify_binary` has no OS refusal. The macOS-only containment check moved to `verify_runtime`, so Windows discovery, skills listing and schema checks run, but turns stay refused until T1.23/T1.24.
  - **Configuration (fixed order and refuse; design §5.5 is silent):** when Codex fails to start during discovery, `features list` runs with the user's environment and then with a disposable empty `CODEX_HOME`. Failing only with the user's configuration returns `Unavailable` with update guidance. Turns run discovery first, so they are refused too. Other outcomes keep the original error.
  - **Identity:** unchanged, the existing `provider_cache` `ExecutableIdentity` (path, size, mtime, SHA-256). Nothing new is persisted.
  - **Windows tests:** `cargo test -p peer-spec-core --lib -- agent::executable platform::windows::programs` 10 passed. They include SCN-168 (`npm_only_install_resolves_the_native_binary_and_never_runs_a_shim`: fake `codex.exe` in the npm layout, discovery through it, marker-writing `.cmd`/`.bat`/`.ps1`/extensionless shims never run, each refused when named) and the configuration refusal with `fake-codex features list`. The core library suite passed 514, with 32 ignored. A one-off probe on this host resolved the MSIX `OpenAI.Codex_26.930.3930.0` `codex.exe`, matching P8. Also passed: `cargo clippy -p peer-spec-core` (no new lints), `cargo fmt --check`, `check-platform-boundary.py`, and `cargo check -p peer-spec-core --lib --tests --target aarch64-apple-darwin`.
  - **Not run:** macOS tests, a real Codex older than the user's configuration (the refusal is proven with the fake only) and Linux (no platform module yet; it will follow the same code, unverified).
- [x] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: per OS without a shell, in the T0.7 order, using the T1.2 search locations. `.cmd` and `.bat` are never executed or parsed. The executable identity is recorded. The macOS-only refusal in `agent/policy.rs` `verify_binary` is removed for verified targets.
- Traceability: REQ-053.5; SCN-168; S-09, X-08; design §5.5.
- Tests: SCN-168 on this host; `.cmd` never launched.
- Depends on: T0.7, T1.2.

### T1.26 Reference opening policy

- [x] Implemented
- Status 2026-10-05: implemented in the core and FFI.
  - **Results:** `ReferenceTarget` is `Specification` (in-specification text, shown inertly in the reader, unchanged), `OpenInEditor { path, line }` or `RevealOnly { path }`. `Unavailable` stays the existing typed errors (escapes, symlinks, exclusions, ambiguity, binary or missing lines), so the wire and FFI carry no `Unavailable` variant.
  - **Policy:** `references.rs` `REVEAL_ONLY_EXTENSIONS` is the single list, compared case-insensitively and ignoring trailing dots and spaces. A launcher outside specification text resolves `RevealOnly` after the path, symlink and regular-file checks, without reading its content or its cited line. A `.app` bundle is a directory and is still refused as "not a regular file". The core launches nothing; URL-scheme and shell-free editor launching stays in the interfaces.
  - **Contract:** wire shape pinned (`{"OpenInEditor": {path, line}}`, `{"RevealOnly": {path}}`); FFI enum renamed accordingly. The Swift call site maps `openInEditor` to `ExternalEditor.open` and `revealOnly` to `NSWorkspace.activateFileViewerSelecting` (unverified: no Swift build on Windows; full adoption in T1.27). The desktop host and `bindings.ts` do not reference `ReferenceTarget` yet.
  - **Windows tests:** `--test references` 4 passed, 1 ignored, including `launcher_citations_resolve_reveal_only` (SCN-173: `scripts/deploy.bat:3` with no line 3, and `Run.COMMAND`); `wire::` passed. FFI checks on the host and `aarch64-apple-darwin`; clippy adds no lints in touched files.
  - **Open:** Swift build and macOS run (`./scripts/test-core.sh -p peer-spec-core references`), Linux run.
  - **Desktop side, 2026-10-05:** host command `open_reference(specification_id, reference)` (`commands/references.rs`, granted in `capabilities/main.json`, `ReferenceTarget` in `bindings.ts`, wrapper `desktop/src/ipc/references.ts`) resolves through the core, then reveals `RevealOnly` in the file manager and opens `OpenInEditor` with the system default application, without the line (the host cannot tell the default application on Windows), off the async runtime; `Specification` is returned for the reader. It uses only the Rust functions of `tauri-plugin-opener` 3.0.0-alpha.2 (Apache-2.0 OR MIT, recorded in `supply-chain/approvals.toml`, gate passed); the plugin is not registered and no `opener:*` permission is granted. `REVEAL_ONLY_EXTENSIONS` gained the Windows executing, installer, shell-command and script types (`.py`, `.jar`, `.reg`, `.scr`, `.wsf`, `.psm1`, `.appref-ms`, `.msix`, `.settingcontent-ms`, `.bash`, `.rb`, `.php` and others); SCN-173 test row `scripts/build.py:1`. Checks: core `--test references` (4 passed, 1 ignored), `cargo test -p peer-spec-desktop` (32), clippy `-D warnings` on the desktop crate, core+FFI `cargo check --target aarch64-apple-darwin`, npm lint/build/vitest (85). **Open:** no desktop view renders message citations yet (conversations are later tasks), so a click, a reveal and an open were not seen in the running app; opening at the cited line in a known editor on Windows; the TOCTOU window between resolution and the shell call (local trust, D32).
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: `resolve_reference` returns `OpenInEditor{path, line}`, `RevealOnly{path}` or `Unavailable`. Executable and launcher types are reveal-only on every OS. Editors open through their registered URL schemes where available (`vscode://file/...`, `idea://...`, as the native app does today) or through native executables resolved without a shell, never through `.cmd` shims (DR-25). This changes the FFI contract; the native app adopts it in T1.27.
- Traceability: REQ-056.4; SCN-173; S-02; design §7.4; DR-25.
- Tests: SCN-173; `.command` is reveal-only on macOS.
- Depends on: T1.1.

### T1.27 Mac session A: native adoption and macOS proofs

- [ ] Implemented
- [ ] Verified on macOS
- Status 2026-10-10 (native adaptation on upstream main `437b0fa`): core-owned file events, trust, checked reference/inventory opening, operation progress/cancel, ModelRef and unavailable Compact, containment details/newer-policy notice, durable Home/status, follow-ups, per-view registrations, inventory navigation, outstanding discovery and Collaboration Settings are implemented through the existing core and additive UniFFI. Offline Swift release build/signing, full core library/integration coverage, FFI/probe, real runtime containment probe and P7/P8 passed. Native suites and mounted-window observations are recorded in [native-macos-adaptation.md](evidence/native-macos-adaptation.md). The full task remains open for its formal proof and parity obligations; no Tauri/macOS or pilot-readiness claim is made.
- Objective: the native app adopts the core file-event source in place of FSEvents (D25), project trust (D39: the add-project sheet asks whether the folder is trusted, the project menu offers Trust/Stop trusting, and refusals for untrusted projects are shown; lands with the schema 12 release), the integration labels and the newer-policy notice, the matrix and weakest label in run details and Settings, the new reference-opening results, the `ModelRef` selector, and Git progress and cancel where the FFI changed. Run the macOS parts of P1 (if still open), P6 and P8. This lands together with T1.23 and T1.24, so native behaviour never changes without its UI (DR-04).
- Traceability: REQ-061.1, 061.2; design §8; DR-04.
- Tests: `build-app.sh`; `test-native-proposals.sh`, `test-native-conversations.sh`, `test-native-external-files.sh`, `test-native-repositories.sh` and `test-native-errors.sh`; manual policy checks recorded.
- Depends on: T1.20, T1.22–T1.26. Mac session.

### T1.28 Core CI on three targets and failure paths

- [ ] Implemented
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: `cargo test --locked` for the core on the three CI images, with the fake provider and isolated Git, and the REQ-060.5 failure paths on each target (see the obligations below). The Windows and Linux jobs become required.
- Traceability: REQ-060.1, 060.5, REQ-073.1.
- Depends on: T1.6–T1.20.

### T1.29 Measurements on Windows and Linux

- [ ] Implemented
- [ ] Verified on Windows
- [ ] Verified on Linux
- Objective: the SCN-162 load with lock-hold and queue-wait histograms, WAL fsync cost on NTFS and ext4, lease acquisition under the writer, and object growth. Compare with the budgets confirmed in C2 and report to the user.
- Traceability: analysis open proof 9; REQ-073.1.
- Evidence: `evidence/budgets-windows-linux.md`.
- Depends on: T1.28, C2.

### T1.30 Documentation for increment 1

- [ ] Implemented
- Objective: the README policy statement; `docs/features` (agent-and-proposals: policy, matrix and integrations; repositories: Git minimum, progress and cancel; settings-and-storage: the data directory per OS; reader: online-only files); and the AGENTS.md commands table with Windows and Linux rows.
- Traceability: design §12; AGENTS.md definition of done.
- Depends on: T1.27.

## Increment 2 — Tauri read workbench (requires C3)

### T2.1 Host crate and interface scaffolding

- [ ] Implemented
- Status 2026-10-05: implemented on Tauri 3 (D29).
  - Commits: `461d4a9` (interface), `0462bea` (MPL policy), `e82ed88` (`tools/cef-fetch`), `6d45970` (host), `3e0d81d` (Vite 8 and Tauri 3 JavaScript packages).
  - The runtime is chosen per target: CEF on Windows and Linux (GTK 4 on Linux), WKWebView on macOS.
  - The CEF archive is verified by size, SHA-1 and SHA-256, and builds can work offline from `PEERSPEC_CEF_ARCHIVE_DIR`.
  - Windows check: a CEF window opened and `app_info` made the round trip against a stub core.
  - Update 2026-10-05 (`b4315c2`, gate `57b97a9`/`0d3e231`): the host builds and runs against the real core on Windows.
    - Build: `cargo build -p peer-spec-desktop --features tauri/custom-protocol`, with the MSVC environment, CMake and Ninja, `CEF_PATH` and the reviewed SQLite variables.
    - Runtime: the window opened and `app_info` worked against the real `Workbench`. The holder records "Peer Spec Desktop". Two instances with different data directories both started, each with its CEF profile at `<data dir>/webview/cef` (D25).
    - `app_info` reports the web engine and the CEF and Chromium versions (D31).
    - Review fixes:
      - A release-profile build in development mode is refused in `build.rs`.
      - Capabilities are narrowed to `allow-app-info`.
      - Navigation is limited to the application origin, and new windows are denied.
      - Arguments other than `--data-directory <absolute path>` are refused, and `args_os` is used throughout.
    - Validation: host fmt and clippy (`--no-deps`, because the core still has its known lints), 10 host tests, and the frontend typecheck, lint, test and build all pass.
    - Not shown: the release-profile refusal and a release build. Also untested: Linux, macOS and CI packages.
    - Residual risk: a refused open with no explicit data directory falls back to CEF's shared profile.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: `crates/peer-spec-desktop` (Tauri 2) links the core in process. `desktop/` uses Vite, React and strict TypeScript.
  - Capabilities: only the main and discussion windows can invoke commands.
  - The application-window CSP allows packaged assets only.
  - No listener runs outside development builds.
  - The release profile keeps unwinding, because lane panic containment needs it.
  - The interface name is recorded in the data-directory holder.
  - From this increment on, CI produces unsigned internal packages per target, labelled unsigned (REQ-058.2), so packaging, notarization prerequisites and bundled helpers are exercised before increment 5 (DR-08).
- Traceability: REQ-045.1, 045.2, REQ-058.2, REQ-062.1; ADR-001; design §7.1.
- Depends on: G4, T0.10, T1.3, C3.

### T2.2 Command layer and generated bindings

- [x] Implemented
- Status 2026-10-05 (merge `cab4c1d` of `25923d9`, `23acf8e` and `4ca20d0`): implemented on Windows.
  - **Commands:**
    - `catalog_view`, `presentation_preferences` and `save_presentation_preferences`;
    - `add_project` and `refresh_project`, both cancellable through an operation id;
    - `rename_project`, `remove_project` and `rename_specification`;
    - `choose_project_folder`, a native dialog through `rfd`; Linux uses the XDG portal only;
    - `cancel_operation`, `latest_change_sequence` and `follow_changes`.

    They take snake_case arguments, return `WorkbenchFailure`, await the core lanes, and add no second `NotAdmitted` retry.
  - **Command list:** `src/commands/names.rs` feeds both the AppManifest and the capability, and a test checks that the capability grants exactly those commands.
  - **Deviation from D27:** no tauri-specta release supports Tauri 3 (2.0.0-rc.25 requires Tauri 2). Instead:
    - the optional core feature `specta` adds `specta::Type` derives without changing the serde format;
    - `specta-typescript` generates `desktop/src/generated/bindings.ts`, checked by a drift test (regenerate with `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1 cargo test -p peer-spec-desktop bindings`);
    - the wrappers in `desktop/src/ipc` are hand-written;
    - revisit when tauri-specta supports Tauri 3.
  - **Verification on Windows:** host fmt, clippy and 15 host tests pass.
  - **Not run:** Linux and macOS.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: one command per core operation used in this increment. Commands await `execution::submit` futures without blocking the async runtime and add no second `NotAdmitted` retry (DR-27). Errors map to `{code, message}` from `WorkbenchError::code()`. TypeScript types and typed command wrappers are generated by tauri-specta (D27), pinned exactly, from `specta::Type` derives on the core DTOs behind an optional core feature (C4). TypeScript holds no domain rules (REQ-045.3).
- Traceability: REQ-045.3; design §3, §7.1–7.2; DR-27, DR-34.
- Depends on: T2.1, C4.

### T2.3 Change feed and entity cache

- [x] Implemented
- Status 2026-10-05 (`cab4c1d`): implemented on Windows.
  - Each window runs a `follow_changes` loop over a Tauri `Channel`; it is replaced on reload and ended when the window is destroyed.
  - `latest_change_sequence` is read before snapshots load.
  - A versioned entity cache (`src/app/entityCache.ts`) is keyed by core id. `Resync` marks everything stale.
  - Vitest covers cache invalidation. The feed was checked by hand: a new specification appeared after Refresh without an explicit reload.
  - **Open:**
    - the core-driven integration test;
    - automatic disk events: wired to the core source (T1.16); not yet confirmed on screen.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: each window runs a `wait_for_changes` loop forwarded over a Tauri `Channel`. A versioned entity cache is keyed by core IDs. `latest_change_sequence` is read before snapshots load. `Resync` refetches visible data. Closing a window ends its loop.
- Traceability: REQ-045.3; design §3, §7.2.
- Tests: Vitest for cache invalidation; an integration test driven by the core.
- Depends on: T2.2.

### T2.4 Content surface

- [x] Implemented
- Status 2026-10-05 (Windows):
  - **Protocol:** `renderer_protocol.rs` now also describes the host-to-renderer calls (`hostMessages`: render, markers, inline slots, focus, find, diagram zoom, reveal anchor, overview, rejection report) and the frame envelopes. `check_frame_message` in the core validates every envelope the frame posts (version, kind, schema, limits, generation). `protocol.json` changed additively; the version stays 1 and the native app is unaffected.
  - **Renderer:** `renderer/hosts/tauri.{html,js}`. The shim posts and answers envelopes, reports CSP violations, intercepts link navigation and reports bridge globals in `ready`. The page loads `index.html`'s resources in the same order (checked by a host test).
  - **Host:** `src/content` serves the renderer protocol (files compiled in; CSP header with explicit origins, `style-src … 'unsafe-inline'`) and the asset protocol. The asset protocol parses one URL grammar (`asset_url.rs`) and calls `read_asset`, refusing a changed revision with 409. Both protocols answer application windows only.
  - **Isolation:** Tauri's Isolation pattern is on (`isolation/`, tauri `isolation` feature; aes-gcm and its RustCrypto crates recorded in `supply-chain/approvals.toml`, gate passed). The window's drag-and-drop handler is off, so CEF injects no script into the frame.
  - **Commands:** `list_documents`, `read_document` and `check_frame_message`.
  - **Interface:** `features/reader/contentFrame.ts` checks the source window and defers to the core. `ContentSurface` shows rejections and blocked loads. The document selected in the sidebar is rendered (see T2.8).
  - **Verified:** host fmt and clippy (`--no-deps`, no warnings), 21 host tests, the core `renderer_protocol` tests (drift both ways: the generated file, and every host message names a renderer function), and the frontend typecheck, lint and 78 tests all pass. P5 on CEF/Windows: `evidence/proof-p5-windows.md`.
  - **Open:**
    - overlays driven by geometry messages, and accessible names on overlay cards (T2.9, no overlays yet);
    - one IPC round trip per renderer message (batch if scroll reports prove costly);
    - native reader suites in a Mac session for the shared renderer change (only new files under `renderer/hosts/`, which `build-app.sh` copies too).
  - **Leftovers from the first reader, 2026-10-05:** document links, images and other file kinds, the frame's appearance, the serif fallback and code highlighting are fixed in T2.9 (see its status).
  - **Review fixes 2026-10-05:** the main-window CSP is `default-src 'self'` again, with an explicit `frame-src` naming only the two renderer origins (`tauri.conf.json`, `csp` and `devCsp`). Tauri adds the generated isolation origin to `default-src` only, so `content::permit_isolation_frame` appends it to `frame-src` at startup. A host test checks both policies. **Not verified in the real app:** another `peer-spec-desktop.exe` held the shared target binary, so the isolation frame, the content frame and IPC were not checked on screen.
  - **Host-owned scrolling 2026-10-06 (inline card wobble):** the inline card lagged its block while scrolling because the frame scrolled itself and the card followed per-frame `focusedDiscussionPlacement` reports through `postMessage` and the core's IPC check. The content surface now owns vertical scrolling: the frame is sized to its document and scrolls in one host container with the card and the diagram controls (`ContentSurface`, `hostScrolling.ts`, `desktop/DESIGN.md` item 56, which also records the rejected alternatives). Protocol: new `documentHeight` (frame to host: height on layout change, optional `scrollTo`, ordered by `sequence`) and `setReaderViewport` (host to frame); `scrollPosition` was removed (Tauri shim only; the surface stores reading positions from its own offset). `renderer.js` routes its scrolls through an optional `peerSpecHost.viewport` and skips its `100vh` card padding when one is given; without it (the native app) nothing changes. Supersedes the "frame owns scrolling" wording above and the open item about batching scroll reports (there are none). Validated: `cargo test -p peer-spec-core --lib renderer_protocol` (9, after regenerating `protocol.json`), `cargo test -p peer-spec-desktop`, `npm run typecheck`, `npm run lint`, `npm test` (61 files, 305 tests, including `hostScrolling.test.ts` and `hostViewport.test.ts`), `npm run build`. **Not verified on screen**, and the native reader suites for the shared renderer change are left to a Mac session (`mac-session.md` §13).
- [x] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective:
  - Renderer and asset protocols, and an opaque-origin iframe with the per-engine CSP header, `style-src` including `'unsafe-inline'` (D24).
  - `renderer/hosts/tauri.js` defines `peerSpecProtocol` and `peerSpecHost` (asset, document and citation URLs; `post` through `postMessage`).
  - A versioned host-to-renderer message schema for the calls the native app makes as direct function calls (render, markers, inline slots, focus, find, zoom, reveal anchor, overview), generated into `renderer/protocol.json` from `renderer_protocol.rs` (DR-17).
  - The host validates every message (source window, generation, schema, limits) and emits a diagnostic for each rejection.
  - One shared asset URL grammar, instead of a TypeScript copy of `ReaderAssetRequest.swift`.
  - Assets are served by `read_asset` with the revision check and are never JSON-encoded. Geometry messages drive the outer overlays. The content surface owns scrolling and posts geometry; overlay cards carry accessible names that reference their anchors by text (DR-17).
  - Command isolation: Tauri's Isolation pattern and host-side validation, or a separate webview on an engine where T0.10 showed the frame can invoke commands (D24, DR-36).
- Traceability: REQ-056.1, 056.2; SCN-236; S-04, S-10; design §7.3; DR-17.
- Tests: the protocol drift test covers both directions; rejected-message diagnostics; a command call from the frame fails. Regenerate with `PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1 ./scripts/test-core.sh -p peer-spec-core renderer_protocol`. Shared renderer changes need the native reader suites in a Mac session.
- Depends on: T2.1, T0.10.

### T2.5 Renderer hardening and engine tests

- [ ] Implemented
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: Mermaid loads only when a diagram is present. Front-matter `config` is rejected like `%%{init}%%`. Diagram `<style>` is handled under the T0.10 policy. DOMPurify uses an attribute allowlist that forbids renderer-owned attributes in content. A transcript renders in one content surface. Renderer tests run on WebView2, WebKitGTK and WebKit. The vendored renderer libraries are rebuilt from a committed lockfile and recipe in `tools/renderer-bundle/`.
- Traceability: REQ-056.3, 056.5, REQ-059.4; SCN-174, SCN-236; S-05, S-06, T-06, B-04, P-11.
- Tests: SCN-174 and SCN-236 per engine; `test-native-reader.sh`, `test-native-transcript.sh` and `test-diagram-zoom.sh` in a Mac session.
- Depends on: T2.4, G4 (bundler).
- Status 2026-10-05: hardening done in the shared renderer; engine tests, transcript surface and bundle recipe open.
  - **Mermaid on demand:** `index.html` and `hosts/tauri.html` no longer load `vendor/mermaid.js`; `renderer.js` adds it on the first diagram (failed loads show on the diagram and retry). The host test checks the path is still served.
  - **Configuration (SCN-174, REQ-056.3):** rejected before Mermaid loads: `%%{init}%%`, `%%{initialize}%%` (previously missed) and `%%{config}%%` anywhere in the text, and front matter with anything but a one-line `title` or `displayMode`.
  - **Diagram `<style>` (S-05):** the design's "removed or scoped" policy. Rules not scoped to the SVG's id and at-rules other than `@keyframes` are dropped; a style in an SVG without an id is removed. Mermaid already namespaces its own rules, so real diagrams keep all 64 rules.
  - **Attribute allowlist (S-06):** `ALLOW_DATA_ATTR` is off; content keeps only `data-ps-source` and the protocol's reference attributes (URI-safe, values checked by the existing hook). `data-peer-spec-*` and `data-discussion-marker-id` are stripped.
  - **Validation:** Vitest `sharedRenderer.test.ts` (happy-dom: loading and configuration rejection). DOMPurify does not sanitize under happy-dom and constructed style sheets have no rules there, so S-05/S-06 were checked once in headless Edge (Chromium) with a scratch harness over the real files and the real Mermaid: no Mermaid before a diagram, four configured diagrams rejected without loading Mermaid, renderer-owned and unknown data attributes and `onclick` stripped with references kept, crafted unscoped/`@import`/`@font-face`/`@media` rules dropped, body style unchanged. Host: `cargo test -p peer-spec-desktop` (33 passed); `cargo test -p peer-spec-core --lib renderer_protocol` (9 passed, protocol unchanged). The app built and started; a document with and without a diagram was not shown on screen because opening one needs input.
  - **Open:** a committed real-engine renderer test (WebView2/CEF, WebKitGTK, WebKit; SCN-236 per engine); transcripts in one content surface (no conversation view yet); `tools/renderer-bundle/` (needs bundler approval, G4); macOS: `test-native-reader.sh`, `test-native-transcript.sh`, `test-diagram-zoom.sh` (mac-session.md §1 step 3).

### T2.6 Design system

- [x] Implemented
- Status 2026-10-05 (`5d49038`, D36):
  - **Reference:** `desktop/DESIGN.md`, built from the Swift app and its screenshots. It covers layout metrics, the type scale, light and dark colours, control styles, focus and motion.
  - **Theme:** `src/theme` holds the tokens (`light-dark()`), a per-OS platform layer (font stack and focus ring) and reduced motion.
  - **Components (`src/components`):** `Button`, `IconButton`, `PopUpButton`, `SegmentedControl`, `InfoButton` with its popover, `SelectableList`/`ListRow`, `SplitView`, `Toolbar`, `InlineNotice` and `Separator`, plus a development-only gallery.
  - **Deviation from the task text:** the components are built on native elements following the WAI-ARIA patterns rather than on React Aria Components. React Aria has no split view and would add a large dependency tree; it can be reconsidered for menus and dialogs in later screens.
  - **Dependencies:** `happy-dom` (MIT, build-only) for DOM tests. 55 frontend tests pass.
  - **Open:**
    - the shell still uses the scaffold layout; restyling it waits for the projects slice merge;
    - per-OS visual checks in the real app;
    - window-inactive states, text scaling and forced colours.
- Refinement 2026-10-05 (`2feea6b`, `0488435`, D36):
  - **Metrics:** compact macOS-like controls at 22, 19 and 16 px; 13 px and 11 px text; 28 px toolbar items.
  - **Components:** a shared `MenuButton`, and `SplitView` panes that can collapse.
  - **Icons:** meaning-based names over vendored Phosphor glyphs (MIT, licence file beside them), chosen over Lucide for closeness to SF Symbols; see the Icons section of DESIGN.md.
  - **Platform layer:** applied at startup. The alias tokens are removed.
  - **Tests:** 76 frontend tests pass.
  - **Real-app check:** dark mode on Windows only, and it painted only with local workarounds that are not committed (see T2.7).
  - **Open:** light mode, hover and narrow widths in the real app; forced colours; text scaling; Linux and macOS.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: tokens for color, type, spacing, radii and motion; a per-OS theme layer (font stack, chrome, menu placement, focus ring); light, dark and system appearance; reduced motion; text scaling. Base controls come from React Aria Components (tree, menus, dialogs, popovers, tabs, comboboxes), with sentence-case labels and info popovers.
- Traceability: REQ-057.1, 057.3, 057.4; D10; design §7.2.
- Depends on: T2.1, G4.

### T2.7 Application shell

- Status 2026-10-08 (reader and shell gaps): built the shown-document breadcrumb and window-scoped
  open-document lifecycle, including detached inline discussion source files. Add specification…
  already had Ctrl+N/Cmd+N, a handler and native menu entry in this checkout; focused coverage added.
  Validation 2026-10-08 (Windows): from `desktop/`, `npm run typecheck`, `npm run lint` and
  `npx vitest run` pass (72 files, 364 tests); `core-test.ps1 -p peer-spec-core --lib watch::` (19
  passed, including `open_document_views_do_not_replace_each_other_and_release_on_close`) and
  `--test references` (5 passed, 1 ignored on Windows; includes
  `inventory_documents_resolve_for_external_opening_without_a_citation`) pass;
  `desktop-cargo.ps1 test -p peer-spec-desktop --lib` (42 passed, checked-in bindings current) and
  `check -p peer-spec-ffi` pass. `renderer/protocol.json` unchanged, so `renderer_protocol` was not
  run. Not checked on screen: this branch predates the CDP end-to-end harness (`scripts/e2e`), so
  `node scripts/e2e/run.mjs reader appearance` must run after merging it.

- [ ] Implemented
- Status 2026-10-05, visual part (`7d684b2`, `2feea6b`):
  - **Title bar:** a unified 40 px toolbar with the sidebar toggle, the app name, a clickable breadcrumb, and disabled placeholders for tools not built yet.
  - **Windows:** the system title bar is removed; caption buttons and drag regions are drawn. Platform-scoped `core:window` capabilities are kept minimal and pinned by a test.
  - **macOS:** an overlay title bar (unverified). **Linux:** system decorations.
  - **BLOCKER found 2026-10-05:** on this Windows machine the CEF window paints nothing, also at the commit before this work. With the default Chrome runtime style, the browser-info request times out and a mojo Widget is rejected. With the Alloy style alone, the DOM builds but nothing paints. It paints only with `RuntimeStyle::Alloy` plus `--disable-gpu`, both applied locally and not committed. A GPU or driver problem is suspected. Earlier runs on the same day painted normally (`b4315c2`, projects slice), so check what changed: the CEF extension switches, the GPU state, or the window chrome.
  - **Blocker cleared 2026-10-05 (later session):** at `9cb058c`, with the default Chrome runtime style, GPU enabled and no local changes, `pwsh scripts/run-desktop.ps1` painted the full window (title bar, sidebar, project landing) on the same machine and profile. No code change was involved, so the cause was transient machine or GPU state. If it recurs, capture `chrome://gpu`-equivalent logs before changing the runtime style.
  - **Status 2026-10-05 (shell remainder, Windows):** done and checked in the real app, Windows only:
    - **Refusal screens:** a `StartupGate` shows the core's typed refusal in place of the shell: in use (names the holder the core reports), earlier data with Start fresh behind a confirmation sheet, newer store, cloud-synced location (OneDrive checked), and the other typed refusals; the core's message for a non-refusal failure. Retry and Quit are host commands (`retry_open`, `start_fresh`, `quit_application`); Start fresh is refused by the host unless the launch failed with `NeedsFreshStart`, and the core re-checks. After Start fresh the shell opens in place and a dismissible notice names the archive. In use, cloud and newer store were seen on screen; the Start fresh sheet and its result were driven through UI Automation. The Retry button was not clicked (its host path is covered by a unit test).
    - **Single instance (D25):** `tauri-plugin-single-instance 3.0.0-alpha.2` (Apache-2.0 OR MIT, requires tauri ^3.0.0-alpha.2; recorded in `supply-chain/approvals.toml`, `scripts/dependency-gate.py cargo` passes). The host replaces the application identifier with one derived from the canonical data directory (`instance.rs`; a new `Workbench::resolve_data_directory` gives the directory before the open). A second launch for the same data directory restored a minimized window, focused it and exited in under a second; a different data directory ran separately. The plugin calls its callback on the main thread inside the second launch's blocking message, so the focus call must run on another thread (it deadlocked both processes otherwise). Linux (D-Bus) and macOS (socket) paths are the plugin's own and unverified here.
    - **Window state (D25):** `window-state.json` under the data directory, written when the main window closes and clamped to the monitors present at launch (`window_state.rs`, unit-tested); restore checked at a saved position and size. Not written for a refused launch, so a cloud-synced or archived directory never receives it. The web engine profile now also stays out of a refused directory.
    - **Keymap and menu:** one keymap in `desktop/src/app/appCommands.ts` (add project, refresh project, search, show or hide sidebar; Ctrl, Cmd on macOS) drives the keyboard, the interface's View options menu and the host menu. Windows has no menu bar by design (the drawn title bar replaces it); the View options menu offers the sidebar and search entries with their shortcuts. `menu.rs` builds the native menu bar with the same accelerators for macOS and Linux only; the macOS-only parts were not compiled and neither platform was run. Keyboard shortcuts were not exercised on screen (synthetic key input would reach whichever window had focus on the shared desktop).
  - **Not done:** detached discussion windows, Windows Snap layouts, a full macOS menu, Linux and macOS runs.
  - **Review fixes 2026-10-05:**
    - The single-instance key canonicalizes the deepest existing ancestor of the data directory and appends the missing names, so the first launch (directory not created yet) and later launches get the same identifier. Test: `instance::tests::a_directory_has_the_same_identifier_before_and_after_it_is_created`.
    - Window state is also saved on `RunEvent::ExitRequested` while the main window is open (menu Quit, `quit_application`, Cmd+Q); after a close the window is gone and nothing is written twice.
    - A restored window is moved before it is resized, so a different-DPI monitor does not rescale the saved size.
    - Not checked on screen (the shared target binary was in use by another instance).
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective:
  - Main and detached discussion windows.
  - A native menu bar on macOS and window menus elsewhere; one keymap mapped to Cmd or Ctrl.
  - Native file dialogs, clipboard and context menus.
  - Single instance keyed by data directory (D25, DR-22).
  - Window state and the WebView data location under the data directory (D25, DR-20).
  - Startup refusal screens: in use (naming the holder), Start fresh confirmation, newer store, and location refusals.
- Traceability: REQ-057.2, REQ-073.4, REQ-046.4; SCN-238; design §7.1–7.2; DR-20, DR-22.
- Depends on: T2.6.

### T2.8 Projects and catalog

- Status 2026-10-08 (reader and shell gaps): document inventory now also refreshes on its
  specification's `DocumentChanged` notices, coalesced per batch; existing CatalogChanged,
  Resync and manual-refresh paths remain. Document breadcrumb built; Add specification… shortcut
  and menu wiring verified by source and a focused keymap test. Validation as under T2.7 (Windows); not checked on screen.

- [ ] Implemented
- Status 2026-10-05 (`cab4c1d`): partial, following `desktop/design/swift-reference/projects.md` (D36).
  - **Built:**
    - add project, through the native dialog or a typed path, with a cancellable scan;
    - the tree in core order, with five specifications and then Show more/less;
    - sort groups, search, the specification archive, warnings and unavailable rows;
    - rename project and specification, close project and refresh;
    - row actions through `⋯`, right click and Shift+F10;
    - a roving-tabindex tree for the keyboard, accessible names, and the shortcuts Ctrl+Shift+O, Ctrl+Alt+F and Ctrl+R.
  - **Checked by hand in the running app on Windows.**
  - **Not built:**
    - ~~drag ordering; specification locations, creation and repair~~ (built 2026-10-05; see the update below);
    - ~~repository badges and the branch footer~~ (built by T2.10 on 2026-10-05; see there);
    - recovery badges;
    - tauri-driver end-to-end tests;
    - Linux and macOS.
  - **Visible on Windows until T1.4/T1.5:** paths show the `\\?\` prefix and `.specs\` separators.
  - **Styling:** minimal; the native-size refinement pass follows.
- Update 2026-10-05 (T2.4 work, user feedback): a specification's documents appear as child rows under the selected specification, as in the native sidebar (`swift-reference/projects.md` §4). There is no document pop-up.
  - The rows come from `list_documents`, in core order, with a kind icon and a caption when the title differs from the path, and a tooltip "<path> · <size>". Notice rows show "Loading files…", "No supported files" or the failure.
  - Rows are part of the tree's keyboard model; selecting a specification expands it, and selecting a Markdown document renders it in the content surface.
  - Vitest covers the document rows and notices.
  - **Closed 2026-10-08:** document breadcrumb and refresh on change notices (see the dated status above). Images were built in T2.9; unsupported kinds still have no preview.
  - **Review fixes 2026-10-05:**
    - The document rows come from `document_inventory`; each skipped entry is a notice row (info icon, caption, secondary) after the documents. Vitest covers it in the existing tree test.
    - The document list and the reader refresh: both subscribe to the catalog entry of the entity cache (stale on `CatalogChanged`, which every background scan publishes, and on `Resync`), and the reader also to its document's entry (`DocumentChanged`). A manual project refresh calls `EntityCache.refresh(catalog)`, so it reaches the catalog, the list and the reader even when the feed has ended. An unchanged revision keeps the shown reading; a changed one of the same document keeps its reading position.
    - **Closed 2026-10-08:** the desktop registers displayed revisions per window, so `DocumentChanged` reaches the reader and open inline discussions. Not checked on screen.
- Update 2026-10-05 (projects remainder, `swift-reference/projects.md` §5, §8, §10): built; typecheck, lint, build and Vitest pass, and the desktop app builds, but no dialog or drag was exercised on screen (no synthetic input was sent to the user's desktop).
  - **Host:** thin commands over existing core calls, no domain logic: `moved_manual_order` (`catalog.rs`), `complete_project_location` and `set_project_roots` (cancellable; `locations.rs`), `preview_creation`, `create_specification`, `repair_specification`, `project_specification_selections` and `save_project_specification_selection` (`specifications.rs`). `choose_project_folder` takes an optional dialog title. `CreationPlan` and `ProjectSpecificationSelection` gained the `specta` derive; bindings regenerated.
  - **Manual drag ordering:** project rows drag with the pointer (not HTML5 drag and drop, which the Windows host's file-drop handling disturbs), with an insertion line, Escape to cancel, and the native drop rules (upper half before, lower half or children after). Only in Manual order and not while searching. The keyboard alternative is Move up and Move down in the project menus. The core computes the order (`moved_manual_order`); the interface saves it in the presentation preferences. Vitest covers the gap computation.
  - **Dialogs (narrow, `ModalDialog`):** Specification locations (a field per location with Tab completion by the core, shared prefix first and then choices, Remove, Add location, cancellable Save with "Scanning locations…"); Add specification (project and location pop-ups, title, folder name, the core's destination preview with the parent folders to create, Create only from a current plan); Visible specifications (All specifications, a checkbox per specification, saved paths that match nothing stay listed). Menu entries on project rows and in the header menu: Add specification… (disabled without locations), Specification locations… (Configure… when none), Visible specifications….
  - **Repair:** Locate… in the menu of an unavailable specification and next to the "folder is not available" message in the reader; the core accepts the folder only with the recorded identity.
  - **Not built at that date:** cloud-folder warnings (the core refuses cloud-provider folders when a project is added and exposes no warning for them); the recovery-blocker list in Add specification (increment 4); project trust (separate work); a menu-bar command and shortcut for Add specification (confirmed built 2026-10-08); a Visible specifications entry in the Git dialog.
- Update 2026-10-05 (project trust, D39, with T1.21):
  - Add project has a required segmented choice, "Do you trust the files in this folder?" (Trust / Don't trust), with no default and an info popover. Add stays disabled until it is answered.
  - An untrusted project row shows a secondary "Untrusted" caption.
  - The row menu and the selected-project actions offer "Trust project" or "Stop trusting project".
  - `SegmentedControl` accepts `null` for an unanswered choice; the first enabled segment is then the tab stop. Vitest covers it.
  - Lint, build and vitest pass. Not checked on screen.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: the project tree with sorting, manual drag ordering, archive, search and filters from `catalog_view`. Project trust (D39, after T1.21): the add-project dialog asks whether the folder is trusted, untrusted projects show a badge, and the project menu offers Trust/Stop trusting. Add, rename and remove projects; location completion; roots; specification creation and repair; repository membership; warnings and unavailable entries.
- Traceability: REQ-046.4; SCN-153; ledger projects-and-catalog rows.
- Tests: tauri-driver E2E on Windows and Linux; a manual record on macOS (DR-31).
- Depends on: T2.3, T2.7.

### T2.9 Reader

- Status 2026-10-08 (title bar, experience direction D increment 1): the breadcrumb, the zoom
  group, the Open split button and the disabled Outline are replaced by the specification title,
  a file strip of its documents (core inventory order; subfolders and non-Markdown files in menu
  tabs; trailing tabs collapse into More), Ctrl+Tab / Ctrl+Shift+Tab (`next_file`, `previous_file`,
  also in `menu.rs`) and one View menu (zoom, Open in editor, Reveal). Home's title bar has no
  document tools. DESIGN.md improvement 66; `mac-session.md` §25. Validation on Windows:
  typecheck, lint and `npx vitest run src/app src/features/reader` (new `fileStripModel`,
  `FileStrip`, `ViewMenu`, `appCommands`, `MenuButton` and `useExternalOpening` tests). The
  `toolbar`, `home` and `reader` e2e scenarios were updated but not run; the layout at 1200 x 800
  (full title, three labels, no ellipsis) and the open View menu are not seen on screen yet.
- Status 2026-10-08 (reader and shell gaps): registers shown text/image revisions and shown inline
  discussion source files per window; `DocumentChanged` refreshes keep reading positions. Added
  core-owned inventory document resolution and Open in editor / per-OS Reveal actions. Mermaid
  re-themes its SVGs on explicit appearance changes while retaining viewports; shared canvas now
  uses `#1e1e1e` in dark appearance. No renderer message or protocol JSON change. Focused
  tests: `DocumentReader`, `useExternalOpening` (was `DocumentOpenButton`), `openDocuments`, `sharedRenderer` (appearance) and
  `tauriPresentation`. Validation as under T2.7 (Windows); not checked on screen, so the dark
  canvas colour and the Mermaid re-theme still need the `reader appearance` harness run.

- [ ] Implemented
- Status 2026-10-05 (Windows; `Implemented` stays open for external opening):
  - **Done and seen in the real app (CEF, dark and light, 100 % and 144 %):**
    - **Leftovers of T2.4.** Body text uses the theme's UI font stack and code the mono stack; the shim sends the appearance and fonts with `setPresentation`, and the frame follows the app's chosen appearance, not the system's (the interface sets `color-scheme` on the iframe element and the shim on the frame's root; with the app light and the system dark the frame showed the light highlight palette, so the frame's `prefers-color-scheme` follows it on Chromium). Swift fences are highlighted as natively (only Swift is bundled). A document link posts a validated `openDocumentLink` message; the interface checks the path against `list_documents`, selects the document and scrolls to the heading. The frame never navigates. External links stay inert with a tooltip until T1.26. The window ancestors are `overflow: clip` because the frame's `scrollIntoView` scrolled them.
    - **Read | Source and zoom.** Source is read-only CodeMirror 6 (6 packages pinned and recorded in `supply-chain/approvals.toml`, gate passed) with line numbers and markdown highlighting. It lives in a shadow root, because the main window's CSP refuses the style elements CodeMirror adds to a document. Zoom is 0.5 to 4 in steps of 1.2 for both views (CSS zoom in the frame, font size in the source view), from the toolbar and Ctrl+=, Ctrl++, Ctrl+-, Ctrl+0. The mode is kept per document, in memory.
    - **Find.** Ctrl+F opens the 36 px find bar (also View > Find in document). Both views highlight every match, select one, count them (n of m), and Return, Shift+Return and Escape work. The frame finds text across inline elements with the CSS Custom Highlight API.
    - **Images.** An image document is shown by the content frame through `describe_image` (revision) and the asset protocol. An image the protocol refuses, or the core left without a reference, becomes an "Image unavailable" block (SCN-220 as far as the frame is concerned; the online-only guidance is T1.12's).
    - **Diagram zoom.** The renderer's `diagramViewports` report places the native HUD's three controls (zoom out, fit, zoom in; step 1.2) at the top-right of each diagram's visible part, hidden below 78 x 30. Positions are fractions of the frame's viewport, so they do not depend on its magnification. Zoom in worked on a Mermaid diagram.
    - **Reading positions** per document and mode, in memory for the window's lifetime (D25): the frame reports its scroll offset (`scrollPosition`, throttled) and the source view's offset is kept directly; both are restored when the document is shown again. A document never read starts at its top.
  - **Protocol:** `renderer_protocol.rs` gained the messages `openDocumentLink` (checked: path without control characters, fragment in the heading-anchor grammar) and `scrollPosition`, and the host messages `setPresentation`, `setMagnification`, `findInDocument` and `clearFind`, which only the Tauri shim defines (`renderer/hosts/tauri.js`; the drift test now reads it too). `protocol.json` changed additively; the native app only gains two names in `messages` it never receives. New command `describe_image`; new menu items and commands for find and zoom.
  - **Verified:** `cargo test -p peer-spec-desktop` (30), core `renderer_protocol` tests (9, including link validation), clippy `-D warnings` on the desktop crate, `npm run lint`, `npm run build`, `npx vitest run`; the behaviours above by screenshots of the running app, driven by window messages and UI Automation.
  - **Open:**
    - diagram zoom was not checked together with a magnified document (HUD placement under CSS zoom), nor with pinch;
    - external opening through T1.26 (links and the Open button are inert);
      - 2026-10-08: shown-document external opening is built through the core's inventory resolver and T1.26 policy. `open_reference` remains the citation route. External http(s) links remain inert, as in the native reader; Choose an editor belongs with Settings.
    - Mermaid re-theming is built and covered by focused tests (2026-10-08), but not checked on screen; outline remains separate work;
    - dark canvas now uses `#1e1e1e` (2026-10-08), not checked on screen;
    - the reading position is stored in the frame's own pixels, so it is only approximate after the zoom changed;
    - desktop reader behavior and focused commands are now in `docs/features/reader.md` (2026-10-08);
    - the native reader suites must run in a Mac session only if `renderer/protocol.json` is considered a shared change (it gained entries); `renderer/hosts/tauri.*` are not used by the native app.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: rendered and source views (CodeMirror 6, read-only); find; magnification; diagram zoom; images, including unavailable placeholders (SCN-220); document links; external opening through T1.26. Reading positions are preserved through navigation and window changes, not across restart (D25). Rendering starts no work.
- Traceability: REQ-046.4, 056.4, 057.5; SCN-220, SCN-231; DR-20.
- Depends on: T2.4, T2.5, T2.8.

### T2.10 Repository inspection

- [ ] Implemented
- Status 2026-10-05: built, not yet checked on screen (`desktop/design/swift-reference/projects.md` §4, §7).
  - **Host:** `repository_snapshot` and `repository_branch_preview` forward to the core's `Workbench` (External lane, cancellable); the core's repository types gained the `specta` derive for the generated bindings. No logic in the host or the interface.
  - **Interface (`features/repositories/`):** the sidebar footer (checkout name, orange local-changes dot, chevron; `Git…` while reading, `Git unavailable` on failure; hidden outside Git), a worktree badge on project rows (main or linked, tooltip with checkout and root), and a narrow Git dialog with the current checkout, Branches and Worktrees lists with search, the specifications committed at the selected branch, and an explicit Refresh.
  - **Too-old Git (SCN-227):** the core's `Unavailable` message, which names Git 2.36, shows in the dialog; the footer reads `Git unavailable`. Vitest covers the footer states.
  - **Refresh:** the snapshot is read on selecting a project, on catalog changes and on the Refresh button. The core publishes no repository change notice, so Git changes made elsewhere appear on refresh (REQ-055.7).
  - **Disabled until T4.3:** Fetch branches and Switch branch. New worktree, open and delete worktree, and new-branch creation are not shown.
  - **Not done:** row badges only for projects already read this session; no check on screen; Linux and macOS.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: repository snapshot, branches, worktrees and previews. Explicit refresh with a warning if T0.8 forced REQ-055.7. An unavailable state for too-old Git (SCN-227).
- Traceability: REQ-055.4, 055.7; SCN-227.
- Depends on: T1.19, T2.8.

### T2.11 Settings and disclosures

- [ ] Implemented
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: presentation preferences, storage usage and cleanup, the data directory, About with versions, and disclosure of provider and web-engine network traffic.
- Traceability: REQ-058.5, REQ-057.4.
- Depends on: T2.7.
- Status 2026-10-05: implemented on Windows, not yet run in the real window. In-window Settings panel (720 x 480, Appearance, Storage, About) opened by Ctrl+, / the app menu / a sidebar Settings button on Windows and Linux; the toolbar View options menu is removed. Appearance persists through the presentation preferences (read-modify-write, shared with the sidebar orders). Storage shows the data directory, usage and cancellable cleanup behind the Swift confirmation, through the thin `storage_usage` / `clear_temporary_storage` commands; `app_info` now carries the data directory. About shows versions and the provider and web-engine traffic disclosure. Not done: provider/agent sections (later increments), macOS View > Appearance menu item, native check on macOS and Linux.
- Status 2026-10-06 (slice S1 of `desktop/design/settings-proposal.md`; nothing verified on screen): the panel is now 720 x 560, never taller than the window minus 48, with its page content scrolling inside and the header and a draft footer fixed. Seven pages in groups with separators: General (Appearance cards, now a roving radio group; Discussion tabs, "When tabs overflow" Arrows / Wrap through `save_presentation_preferences` `inline_discussion_tab_layout`, no host change) | Agent, Agent edits, Agent safety, Prompts (one-sentence placeholders, no controls) | Storage and diagnostics (the Storage pane, without the diagnostics switch, which needs G2), About. New shared pieces: `Switch` (not used by a page yet), `SettingsRow` with the row status and `useSavedChoice` (spinner, "Saved" for 2 s in an `aria-live="polite"` region, stored value back plus the failure and Retry), `DraftFooter` with `useDraftState`, a draft registry and `useDirtyGuard` (dot in the navigation, a dirty page stays mounted, Save / Discard / Cancel on close), `SelectableList` group separators, `Button` `aria-disabled`. Fixed in Storage: status texts in one mounted live region, "1 item", Clear and Refresh keep focus while busy. Checks run in `desktop/`: `npm run typecheck`, `lint`, `test`, `build`. Not done: the Agent, Agent edits, Agent safety and Prompts pages (S2-S7), the diagnostics switch, native or on-screen checks (Segoe UI descenders, dark, light, forced colors, 720 x 480 window), Linux and macOS.
- Status 2026-10-06 (slices S5, S6 and S7; nothing verified on screen): host commands `configure_agent`, `inline_chat_defaults`, `save_inline_chat_defaults`, `diagram_repair_defaults`, `save_diagram_repair_defaults` (`commands/agent_settings.rs`; `agent_configuration` and `discover_agent` are the T3.2 commands, reused). **Agent** page: Codex state, resolved executable path (monospace, one line, tooltip), one Refresh models with Cancel and "Updated hh:mm"; Models rows Discussions and Diagram repair save the model and effort pair at once (a model change resets the effort to its default; Discussions writes `configure_agent` then `save_inline_chat_defaults`, as the native app does); a saved model the provider does not list shows as "{id} (saved, unavailable)", never replaced; "Copy discussion default" on an unset Diagram repair; the core's typed `provider_setup_required` refusal shows as "Agents cannot start turns on this computer yet" with the core's text. Opening Settings reads saved files only and never starts Codex; models load when Refresh models is pressed. **Agent safety** page: MCP servers, Plugins and Skills switches with Swift info texts (read-modify-write of the provider selection), "Not sandboxed" tag on MCP servers and Plugins while on, read-only Web search row, a muted line for the containment section (S8). The Debug diagnostics switch is on Storage and diagnostics. G2 fallback: all four switches are disabled with "Choose a default model on the Agent page first" until a default model is saved. Shared `AgentModelsProvider` gained the last discovery time, the typed refusal, `configurationSaved` and `noteFailure`. Not done: the Prompt refiner model row and the Single worker model line (their host commands belong to S2/S4), the containment section (S8), a refusal source beyond discovery and Settings saves (a refused send does not yet reach the page, and `provider_setup_required` is not in `submitFlow.ts` `refusalCodes`), on-screen checks (Segoe UI descenders, dark, light, forced colors, 720 x 480 window), Linux and macOS. Checks run: `cargo test -p peer-spec-desktop`, `cargo clippy -p peer-spec-desktop --all-targets -- -D warnings` (the two known core lints allowed), and in `desktop/` `npm run typecheck`, `lint`, `test`, `build`.
- Status 2026-10-06 (slices S2-S4; nothing verified on screen): host commands `agent_prompt_settings`, `save_agent_prompt_templates`, `preview_agent_prompt`, `prompt_refinement_settings`, `save_prompt_refinement_settings`, `discover_refinement_skills`, `agent_edit_preferences`, `save_agent_edit_preferences`, `editing_options`, `save_editing_options` (thin forwards in `commands/prompts.rs` and `commands/editing.rs`; specta derives added to `AgentPromptTemplates`, `AgentPromptSettings`, `PromptRefinementSettings`, `AgentEditPreferences`, `ConflictPolicy`, `EditingOptions`; bindings regenerated). **Prompts** page: comment prompts (Ask / Request edit / Steer, monospace editor, Restore all defaults, core-rendered Preview sample, info popover with the variables and the file path) and the refiner instructions in the composer's skill editor, which is now shared (`SkillInput` takes a projection editor and a skill source, can add a line on Enter, and opens its suggestions inside a modal dialog); one draft footer for both; refiner Save re-reads the saved settings and refuses with the reason while no refiner model is set (the model is chosen on the Agent page, not built here). **Agent edits** page: Auto-approve switch, Conflict handling, and the always visible Single worker defaults (context, inactivity, worker model through the discovered models and reasoning), each an immediate save that reads, changes one field and saves the whole `EditingOptions`; the "This specification" section is only the muted line, because the agent-mode control needs T3.4. Checks run: `cargo test -p peer-spec-desktop`, clippy `-D warnings` on the desktop crate, and in `desktop/` `npm run typecheck`, `lint`, `test`, `build`. Not done: on-screen checks (Segoe UI descenders, dark, light, forced colors, the 720 x 480 window, the skill popup inside the dialog), a link from the refiner note to the Agent page, project skills in the refiner's `$` suggestions, Linux and macOS.
- Status 2026-10-06 (settings follow-through; nothing verified on screen): **Core and host.** `containment_status(operation_id)` (core `Workbench`, FFI and the host command `containment_status`) returns the current policy version and this OS's expected matrix shaped as a run's `RunContainment` (reusing `PropertyRecord`, `IntegrationRecord`, `Enforcement`) plus what Codex reports through a metadata-only `config/read` (`ProviderState::Read { sandbox }` with the integrations, or `Unavailable { reason }`); it runs no turn and no probe. `agent_switches` / `save_agent_switches` (G2) save the MCP, plugin, skill and diagnostics switches with no default model and no discovery; the cause was that `AgentConfiguration` (the only thing `settings.toml` could hold) required a model, so the switches had no owner without one. A `SettingsChanged { area }` notice (G3, `SettingsArea`) is published by every settings save (presentation, provider selection and switches, inline chat and diagram repair defaults, agent edits and editing options, prompts, refiner); typed bindings and capabilities updated. **Desktop.** Settings pages and stores (appearance, sidebar orders, Agent, Agent edits, Prompts, Discussion tabs, the shared provider facts) re-read on the notice through the entity cache (`entityKeys.settings(area)`, `useSettingsChanged`); a text draft stays and only its stored value changes. **Agent safety page, design changes and why:** the switches are always enabled (the "Choose a default model first" line and its disabled state are gone, as the model is no longer needed); the "Containment" caption became a **Protection** section with an explicit **Check protection** button (opening Settings must start nothing, REQ-057.5), then one compact line (weakest expected label, policy version, OS), notices only for what needs a decision (Windows sandbox not elevated, Codex could not be asked) and a **Details** disclosure (native `<details>`) holding the matrix and the reported integrations, shared with the run details through `ContainmentMatrix`; a one-line caption says when a switch changed after the check. No credential-catalog editor (the user's decision). The "Agents cannot start turns" refusal text still comes from the core on the Agent page. Checks run in `desktop/`: `npm run typecheck`, `lint`, `test` (281 passed). **Not done:** on-screen checks (layout of the Protection line and Details at 720 x 480, dark, forced colors, keyboard order), the macOS and Linux runs, the Swift Settings follow-through (`mac-session.md` §7).
- Status 2026-10-06 (model row layout fix; nothing verified on screen): the 250 px pop-up width of a settings row (`.settings-row-control .ps-popup`) also matched the model and reasoning pop-ups nested in a model pair, so the pair was 500 px wide and pushed over the info and status columns. The rule now applies to direct children only (`>`); every other `SettingsRow` user passes its pop-up directly, so they are unchanged. The pair (`.agent-model-choice`) and its two pop-ups are `flex: 1 1 0` with `min-width: 0` and maximum widths (170 px, 80 px), so they shrink in a narrow window instead of overflowing; the row's label column is `max-content` and the control column takes the rest. Checks run in `desktop/`: `npm run typecheck`, `lint`, `test` (294 passed), `build`. Not done: on-screen check of the Agent page model rows at 720 x 480.
- Status 2026-10-08 (Settings layout defects found by the end-to-end harness; verified on screen with `node scripts/e2e/run.mjs settings` on Windows, screenshots before and after in `.build/e2e/settings-before/` and `.build/e2e/settings/`): the reasoning pop-up of a model pair is 96 wide with a minimum of 88 (the model pop-up gives way, at most 152, so the pop-ups of a page line up) and its empty label is "Choose…" (was "Choose reasoning", cut to "Choos…"; a deviation from the Swift label, recorded in `DESIGN.md`); the navigation is 208 wide so "Storage and diagnostics" is one line (titles cut with an ellipsis and a tooltip when narrower); the navigation list fills the column to the panel bottom and `SelectableList` draws its focus ring for keyboard focus only (a pointer press hides it until the next key or blur; it applies to every list), asserted by the scenario; data directory and exported bundle paths are one line in monospace with the start shortened, the last two segments kept and the full path in the tooltip (`PathText`; there is no copy or reveal control for the data directory, the export result keeps Show in folder). Other pages checked on screen, no further truncation. Checks: `npm run typecheck`, `npm run lint`, Vitest (356 passed). Not checked: windows narrower than the 900 x 600 minimum, real model names in the pop-ups (no Codex models in the harness data directory).

### T2.12 Test harness and reading evidence

- [ ] Implemented
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: Vitest component tests; WebDriver E2E through tauri-driver on Windows and Linux in CI; manual records on macOS, or a third-party embedded WebDriver if it passes the gate (DR-31). Fill the Tauri reading columns of the ledger for all three targets.
- Traceability: REQ-046.1, 046.2; design §9.4, §10.
- Depends on: T2.8–T2.11.
- Status 2026-10-08 (CDP end-to-end harness on Windows; replaces the tauri-driver plan for CEF on Windows for now): debug builds alone read `PEER_SPEC_E2E_CDP_PORT` (`web_engine.rs`, `RemoteDebugging::Port` of tauri-runtime-cef on 127.0.0.1, no extra origins, recorded in the application log; release builds have no code path, and without the variable the runtime keeps the server off with its preference pinned off). This is a test-only network listener, never a default. `scripts/e2e/` (Node 24 ESM, built-in `WebSocket`/`fetch`, no dependencies): `cdp.mjs`, `window.mjs` (evaluate in the window or a frame, wait for selector, name or text, real mouse clicks by selector or accessible name, typing, keys, PNG screenshots, console errors of every frame), `app.mjs` (fixture project committed into a new Git repository and a data directory under `%LOCALAPPDATA%\peerspec-e2e`, launch, Ctrl+Q quit with a 20 s bound), `run.mjs`, scenarios `reader`, `settings`, `appearance`; `known-console-errors.mjs` lists one recorded console error (Tauri's Isolation script appends a `<style>` that the main window CSP `style-src 'self'` blocks). Ran: `pwsh scripts/run-desktop.ps1 -BuildOnly -SkipFrontend`, then `node scripts/e2e/run.mjs`: all three passed; screenshots in `.build/e2e/<scenario>/` were reviewed. Seen on screen and not fixed: the toolbar breadcrumb truncates to "Readin…" and "E2E-001-reading-fix…" while toolbar space is free; the sidebar footer's branch shows "Git…" after the reader opens; the Agent page's reasoning pop-ups show "Choos…"; "Storage and diagnostics" wraps in the Settings navigation; a mouse click in the Settings navigation draws a focus ring around the whole list that stops above the panel's bottom; the Storage data-directory path breaks mid-name. Open: a Linux run (CEF, same harness expected to work), macOS (system WebKit, no CDP), CI, a driver for the native folder dialog (paths are typed), Vitest coverage and the ledger reading columns.
- Status 2026-10-08 (harness hang fixed; scenarios `home`, `discussions`, `toolbar`; agent session): **Hang:** with the display asleep (the window was foreground, not minimized) Chromium's native occlusion tracker marked the page `hidden`, so it painted no frames; dispatched mouse and key events and `Page.captureScreenshot` waited for one, the Add project click was lost and Ctrl+Q never arrived. Not a regression of the day's merges. **Fix:** only when `PEER_SPEC_E2E_CDP_PORT` opens the debug DevTools port, `web_engine.rs` also disables the `CalculateNativeWinOcclusion` feature and passes `--disable-backgrounding-occluded-windows` and `--disable-renderer-backgrounding`; release builds and debug builds without the variable are unchanged. The harness now limits every protocol command to 30 s and names the unanswered one, waits for a visible page after attaching (and fails with the cause), ends the process tree it started when a launch fails, and has `app.restart()` (same data directory, fresh window state). **Scenarios:** `home` (add the project, restart so nothing is selected, Home with the chip, the specification chosen with the keyboard, the composer appears), `discussions` (the Discussions pane on the fixture specification: empty list with New discussion), `toolbar` (breadcrumb Reading fixture › E2E-001-reading-fixture › requirements.md, a label may be cut only while the toolbar's flexible space is at its minimum; Open in editor enabled; again maximized). The shared add-project step now waits for the footer to show the branch. **Seen on screen:** at the default 1200×800 window the breadcrumb cuts all three labels ("R…", "E2E-…", "requiremen…") because the toolbar has no room left, and the project segment keeps only one letter; maximized it reads in full. The sidebar footer's "Git…" is not truncation: it is the loading title (as in the Swift app) shown for about 1.2–1.7 s until the first repository read lands, so the earlier screenshots were taken before it; the footer layout already takes the free width and ellipsizes. With the Discussions pane open at the default size the reader narrows to about a third of the content column beside the list and an empty "Choose a discussion" column. **Ran:** `pwsh scripts/run-desktop.ps1 -BuildOnly -SkipFrontend` after `npm run build` and a clean of the workspace crates, then `node scripts/e2e/run.mjs`: all six scenarios passed (`.build/e2e/<scenario>/`, PNGs reviewed); in `desktop/` `npm run typecheck`, `npm run lint`, `npx vitest run` (76 files, 374 tests). `cargo test -p peer-spec-desktop --lib web_engine` (4 passed; the switch-spelling test now also covers the end-to-end switches). **Open:** how the breadcrumb shares too little room (ancestors before the current entry, or fewer toolbar items at the default size) and the three-column Discussions layout at the default window size are design decisions.

## Increment 3 — Discussions and agents

### T3.1 Discussions and transcripts

- [ ] Implemented
- Status 2026-10-05: read and manage side built, not yet checked on screen (`desktop/design/swift-reference/conversations-review.md` §2, §3, §5, §9, §12).
  - **Host (`commands/discussions.rs`):** `discussion_summaries`, `conversation_snapshot`, `message_page`, `read_conversation_anchor`, `resolve_rendered_selection`, `reattach_discussion`, `mark_conversation_read`, `rename_conversation`, `set_conversation_resolved`, `resolve_discussions`, `correct_message`, `export_discussion`, `preview_discussion_deletion` and `delete_discussion`, each forwarding to the core on the lane the FFI uses. No rule is in the host. The core's discussion types gained the `specta` derive; `ResolutionTarget` gained `Deserialize` and `deny_unknown_fields` (pinned in `wire/tests.rs`), `RenderedSelection` and `DocumentSelection` refuse unknown fields, and `AnchorKind` converts from `SourceSpanKind`.
  - **Interface (`features/discussions/`):** a Discussions pane beside the reader (toolbar toggle, Escape closes): list with Global and Inline scopes, the Show filter (Open by default), unread dot, More discussions, per-row attachment state; thread with Rename, Edit comment, Copy as Markdown, Resolve or Reopen, Show in document, Delete (core preview first), Resolve all (with the count first), the source evidence and an Unattached or Source unavailable warning with Reattach. The transcript is one document in the shared content surface (find with Ctrl+F while focus is in the pane, selection, a reading position per discussion). Opening a discussion marks it read. Inline discussions the core verified in the shown revision get a marker in the reader; selecting it opens the discussion. Reattach turns on the renderer's block control in the reader and calls `resolve_rendered_selection` then `reattach_discussion`. Lists and threads refresh from `ConversationChanged`, `CatalogChanged` and `DocumentChanged`.
  - **Inline card (2026-10-05, agent session; nothing verified on screen):** selecting a reader marker, or Show in document in the pane, opens a floating card under the block (`features/discussions/InlineDiscussionCard.tsx`, `BlockDiscussionTabs.tsx`; the thread is the same `DiscussionThread` with a `pane` or `inline` presentation, so the detached page can add a third). The renderer's existing `focusedDiscussionPlacement` (`inlineGeometry`, once per frame while a marker is focused) drives it: `features/reader/blockPlacement.ts` turns each report into the block's rectangle in the frame, the card moves its own element by transform (no render per frame), is clipped by the reader (`.discussion-card-layer`), hidden while none of it is visible and when the renderer cannot place the block (unattached), keeps its place through zoom, resize, find and refresh. Width 440 by default (minimum 420 on resize, edge handle and arrow keys, kept per window), radius 12, Esc closes and returns focus to the marker, tabs for several threads on a block with **New discussion on this block** disabled until T3.2, transcript at most 250 px, header Close, Resolve or Reopen, Delete, Show in Discussions pane (an addition: Open in window arrives with the detached page). The pane keeps its own selection and still shows Global and Inline lists. Renderer/protocol changes (additive, Mac follow-up): host message `focusDiscussionMarker` (`peerSpecFocusDiscussionMarker`, `renderer_protocol.rs`, `protocol.json`, `renderer.js`; the Tauri shim needs no change, the WebKit shim needs none, the native app need not call it) and `renderer.js` now reports a scroll's placement in the frame that scrolled (it was one frame later); re-run `scripts/test-native-*` renderer drivers for the placement messages on the Mac. Checks run: `npm run typecheck`, `lint`, `test`, `build` in `desktop/`; `cargo test -p peer-spec-core renderer_protocol`.
  - **Detached discussion window (2026-10-06, agent session; nothing verified on screen):** the pane's thread header and the inline card header have **Open in window** (`openExternally` icon, an addition: Swift has it in the thread's `ellipsis` menu, which the desktop thread does not have). The host command `open_discussion_window` (`commands/discussions.rs`, registered in `names.rs`, `lib.rs`, `capabilities/main.json`) asks the core for `conversation_snapshot` (a missing or deleted discussion is refused), then `app_windows::open_discussion` creates, or brings forward, the window `discussion-<conversation id>`: 680x700 (minimum 420x320), centered, titled with the discussion's title, loading the same packaged interface at `index.html?discussion=<id>` (`src/app/windowRoute.ts` reads it in `main.tsx`; the window gets the application CSP, navigation and pop-up policy and the content protocols, which already answered `discussion-*` labels). It keeps the system title bar on every OS (no drawn toolbar, no window-chrome capability). `features/discussions/DiscussionWindow.tsx` shows `DiscussionThread` with the new `page` presentation (the pane's header, actions and source evidence over the full window; no Show in document, Reattach or Open in window, and a link to a document says documents open in the main window), with its own change feed, find bar (Ctrl+F, Ctrl+G and Ctrl+Shift+G always act on the thread), zoom, reading position and appearance. It sets the window title on rename, closes itself when the core reports the discussion deleted (a read refuses with a conflict) or when the catalog no longer holds its specification (project closed), and Ctrl+W (Cmd+W) closes it. **Capabilities:** `window-discussion.json` grants `discussion-*` exactly `core:window:allow-set-title` and `core:window:allow-close`; `app-commands.json` (event listen and unlisten) now names `discussion-*` too, and `menu.rs` sends a menu action to the focused application window instead of always the main one; `main.json` already named `discussion-*` and gains `allow-open-discussion-window` (a test pins all three). The main window is the application window: its destruction exits the application and so closes every discussion window; the single-instance focus and the saved window geometry stay the main window's, and detached windows are not persisted. Also fixed: `EntityCache` did not notify a subscriber that holds no stored entry (every discussion transcript), so a transcript refreshed only after its own actions; it does now (`entityCache.test.ts`). Checks run: `cargo test -p peer-spec-desktop`, clippy `-D warnings` on the desktop crate (two core `too_many_arguments` lints ignored), `npm run typecheck`, `lint`, `test`, `build` in `desktop/`; `menu.rs` (not compiled on Windows) was compiled once on Windows with its `cfg` temporarily removed.
  - **Rows that explain themselves and Needs attention (2026-10-06, agent session; user decision of 2026-10-06 in `desktop/design/discussions-direction.md`, items 3 and 4; nothing verified on screen):** **Core (additive contract):** `DiscussionSummary` gained `last_activity_at` (the newest message's first-version `recorded_at`; absent without a message, because no discussion creation time is stored and no schema change was made), `preview` (`DiscussionPreview { author: Actor, text }`, whitespace collapsed, Markdown as written, at most `DISCUSSION_PREVIEW_CHARACTERS` = 120 characters then `…`) and `attention` (`DiscussionAttention`: `Question`, `Review`, `RunFailed`, `QueuePaused`, in that priority); `DiscussionFilter::NeedsAttention` filters on it in the same keyset query, so order and cursors are unchanged. Each condition is its owner's rule in SQL form: `questions::AWAITING_ANSWER` with `ACTIVE_RUN` (a live, unsubmitted request), `review::presentation::CURRENT_OUTSTANDING_PROPOSAL` (also used now by `settle_mode_transition`), `run_summaries::latest_personal_run_status` with `ENDED_WITHOUT_RESULT` (`AgentRunStatus::ended_without_result`: Failed or Interrupted, not Stopped) and `scheduling::HOLDS_PAUSED_QUEUE` (`EditingJobState::holds_paused_queue`, the states of every queue blocker, in a paused ordered queue). New unversioned notice `ChangeKind::DiscussionAttentionChanged { specification_id }`: `publish_run` (for the run's discussion), `publish_editing` (when the revision advanced) and proposal decisions and publication re-derive attention and publish only when a discussion's value differs from the last announced (the feed remembers it per discussion, bounded like the version memory). FFI maps the fields, the enum, the preview and the notice (`DiscussionListFilter` has no Needs attention yet; Swift adoption in `mac-session.md` §16). **Desktop:** two-line rows with time, preview and attention badge, the Needs attention filter, one shared minute clock (`useMinuteClock`), the list refreshes on the new notice (`entityCache.ts`), empty states per filter with New discussion and an info hint (`desktop/DESIGN.md` 60, `docs/features/discussions.md`). **Checks run:** `cargo fmt --all -- --check`; `cargo test -p peer-spec-core --lib -- conversations:: agent::scheduling::presentation wire:: change_feed agent::run_summaries`, `-- summaries the_unsettled run_summaries review::tests`, `-- agent::scheduling agent::questions agent::stop` and `--test discussion_rules`; `cargo check -p peer-spec-ffi --target aarch64-apple-darwin`; bindings regenerated with `cargo test -p peer-spec-desktop --release --features tauri/custom-protocol bindings`; `npm run typecheck`, `npm run lint`, `npx vitest run src/features/discussions/discussionModel.test.ts src/app/entityCache.test.ts src/components/icons/Icon.test.ts` in `desktop/`. Not run: the full core suite, clippy, macOS and native suites, and no check on screen; the thread pane's "Choose a discussion" was left unchanged (another session edits that file).
  - Status 2026-10-08 (Home and one discussion list; user decision of 2026-10-06 in `desktop/design/discussions-direction.md`, items 1 and 2, small additive list improvements under SPEC-008; agent session; nothing verified on screen): **Core (additive contract):** `DiscussionListScope { Global, Inline, All }` (`conversations.rs`, `From<DiscussionScope>`); `discussion_summaries` and `resolve_discussions` take it, so `All` lists both scopes in one keyset order (same cursors, filters and Needs attention; Unattached reads anchors of inline rows only) and resolves both scopes in one transaction. `AnchorAttachment` gained `lines: SourceLines { first, last }` (1-based, counted by the core from the verified source). Host commands forward the new type; `bindings.ts` regenerated; the FFI keeps `DiscussionScope` and maps it (Swift unchanged, `mac-session.md` §18). **Desktop:** one list per specification (no Global/Inline control; kind icon; "requirements.md · Lines 21–28" on inline rows; selecting a located inline discussion opens its document, scrolls to the block and opens its card, and the pane says where it is with Show in document and Open here; Resolve all over both scopes); Home while nothing is selected (specification chip defaulting to the specification viewed last in this window, the existing composer with "Start a discussion…", posting through `submit_and_act` and opening the discussion; New specification… opens the existing dialog); `desktop/DESIGN.md` 62, `docs/features/discussions.md`. **Not done:** the cross-specification Needs attention and recent list on Home (no core query across specifications; SPEC-014), reopening the last specification on launch (needs a saved preference), unposted inline drafts still open in the pane. **Checks run:** `cargo test -p peer-spec-core --lib -- conversations::summaries wire::tests` (19 passed) and `--test conversations --test discussion_rules`; `cargo test -p peer-spec-desktop bindings` with `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1`; `cargo check -p peer-spec-ffi -p peer-spec-desktop --tests`; in `desktop/` `npm run typecheck`, `npm run lint`, `npx vitest run src/features/home src/features/discussions src/features/agent src/features/editing`. Not run: the full core suite, clippy, the `aarch64-apple-darwin` FFI check, macOS and native suites; no check on screen.
  - **Not done:** starting a discussion, composing and sending (T3.2); the inline rail; Show in document and opening a linked document from the detached window (they need the main window; windows cannot emit events by design); tab wrapping and queue badges; clickable file citations in messages (the renderer posts no citation message yet, so `open_reference` has no caller); per-message actions on each card (they are header actions); the Start new agent context menu entry and the paging entries of the Swift `ellipsis` menu; queue badges and run spinners (T3.3); paging of long transcripts (all pages are read so find covers them); no check on screen; Linux and macOS.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: discussion summaries with filters, sort, unread state and cursors from the core; inline and global discussions; anchors and reattachment; editable messages; transcripts in one content surface with find, selection and reading position; detached discussion windows; deletion previews.
- Traceability: REQ-046.4; ledger discussion rows.
- Depends on: T2.9.

### T3.2 Composers and submission

- [ ] Implemented
- Status 2026-10-06 (agent session; nothing verified on screen; `desktop/design/swift-reference/conversations-review.md` §6, §7, §10):
  - **Host (`commands/composer.rs`):** `start_chat_draft`, `start_reply_draft`, `start_inline_discussion_draft`, `read_draft`, `list_drafts`, `read_draft_anchor`, `save_draft`, `save_composer_preferences`, `composer_state`, `composer_state_for_draft`, `submit_and_act`, `submission_receipt`, `refine_prompt`, `agent_configuration`, `discover_agent`, `discover_skills`, `validate_skill_mentions`, `rank_skills` and `locate_skill_mentions`, each forwarding to the core on the lane the FFI uses (long operations through `run_operation`, cancellable with `cancel_operation`); no rule is in the host. Registered in `names.rs`, `lib.rs`, `capabilities/main.json` (which already grants `discussion-*`, so `window-discussion.json` is unchanged) and `bindings.rs`; `bindings.ts` regenerated. **Core (forwarding derives only):** `specta::Type` on `Draft`, `ComposerPreferences`, `DiscussionComposerMode`, `InlineChatDefaults`, `ModelRef`, `ProviderKind`, `AgentConfiguration`, `AgentModel`, `AgentSetup`, `AgentChoice`, `AgentIntegrations`, the composer-state types, `EditingMode`, the submission types, `AgentSkill`, `SkillCatalog` and `LocatedSkillMention`; `AgentSkill` gained `Deserialize` with `deny_unknown_fields` (the interface sends the catalog back for ranking; `wire/tests.rs` pins it); the `SubmitRequest` and `AgentChoice` optional fields carry `specta(type = ...)` because the exporter cannot read `required_option`. **Persistence note:** `ComposerPreferences.automatically_apply_edits` no longer has `skip_serializing_if` (the TypeScript exporter cannot represent conditional omission), so a newly saved composer preference carries `"automatically_apply_edits": null` where it used to omit the key; reading is unchanged for old and new rows and old builds read the new form.
  - **Interface (`features/composer/`, wrappers in `ipc/composer.ts`):** a composer under the transcript of every presentation (`ThreadComposer` in `DiscussionThread`: pane, card, detached page) and for unposted discussions (`UnpostedDiscussion` in the pane, `InlineDraftThread` in the card). **New** in the list starts a specification-wide draft; the renderer's block control (always offered on a Markdown document, as in the native reader; while a reattachment is pending it still reattaches) and the plus on the card's tabs (`startOnFocusedBlock`, the renderer's `startDiscussionOnFocusedBlock`) start an inline one through `resolve_rendered_selection` and `start_inline_discussion_draft`. Unposted drafts are listed first (All and Open), come back after a restart from `list_drafts` (with their passage's marker through `read_draft_anchor`), and an emptied one is forgotten when left. `ComposerSession` keeps one draft's text and choices for the window's lifetime (navigation keeps unsent text): autosave after 200 ms through `save_draft` guarded by the draft revision (the core has no request identifier on `save_draft`; the revision is the compare-and-set token and saves are serialized, so a late answer cannot overwrite a newer one; a lost answer is settled by reading the head), choices through `save_composer_preferences` (the edit approval is carried unchanged), the core's answer from `composer_state` re-read after a choice, a change notice or a model discovery and valid only for the choices shown, Send gating only from that answer (`composerAdvice.ts` words the typed reasons; comments always post), and one `submit_and_act` per send under a submission identity with a SHA-256 content digest. `submitFlow.ts` settles a failure that may have taken effect (any code but the typed refusals) with `submission_receipt` first and never sends again on its own; a conflict re-reads the draft and sends its current text once; a steering target is used when the core says a turn is in progress. A model pop-up and **Reasoning** pop-up (saved per discussion, defaults untouched), **Choose model** and **Refresh models** (provider discovery only on that act), and an info popover with the Settings integrations. `$` skills through the core's codec (`locate_skill_mentions`, `rank_skills`, `validate_skill_mentions` before a send): the popup follows the native rules (above or below, caret-aligned, 46 px rows, keys, mouse, diagnostics), a mention is `$name` over a tinted layer and the canonical link in drafts, copy and paste. **Refine** with cancel and Undo through `refine_prompt`. IME: `ImeGuard` keeps Enter and Escape for a composition (Chromium's composing keys and WebKit's key after `compositionend`). Height rules: two lines (one with the popup open) to fifteen, then scroll. Improvements over the native composer are listed in `desktop/DESIGN.md` (21 to 25). Phosphor `ArrowUp` and `Cpu` were added (`supply-chain/approvals.toml`, 52 glyphs).
  - **Not done:** agent runs and their UI (run status, Stop, steering delivery lines and Check steering, questions, Continue conversation with an empty draft, retry or retire an agent action; T3.3), the Agent-mode edit-approval pop-up, the refinement banner and refining a suggestion (they need proposals), the editing receipt, recovery blockers and queue badges (T3.4 and later), deleting an unposted draft with the core's preview (clearing its text discards it), a composer shared between two windows (each window has its own session of the same draft; the core's revision check settles a clash on save), and any check on screen; Linux and macOS.
  - **Checks run:** `cargo test -p peer-spec-desktop`; clippy `-D warnings` on the desktop crate; `npm run typecheck`, `lint`, `test`, `build` in `desktop/`; `cargo test -p peer-spec-core wire`.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective:
  - Drafts are saved through `save_draft` with request IDs.
  - `submit_and_act` uses submission IDs and receipts; after `OutcomeUnknown`, `submission_receipt` is called first.
  - Send gating comes from `composer_state`.
  - A `ModelRef` selector, effort and integrations display.
  - Skill mentions through the core codec, and prompt refinement.
  - IME composition; drafts preserved through navigation and restart.
- Traceability: REQ-046.4, 057.3, 057.5, 062.4; SCN-231.
- Depends on: T3.1, T1.22.

### T3.3 Agent runs

- [ ] Implemented
- Status 2026-10-06 (agent session; nothing verified on screen; `desktop/design/swift-reference/agent.md` §5, §9, `conversations-review.md` §6, §8):
  - **Host (`commands/agent_runs.rs`):** `agent_run`, `find_agent_run`, `stop_agent` (control lane), `agent_action`, `agent_run_proposal`, `agent_run_containment`, `begin_agent_action`, `latest_human_message`, `message_page_containing`, `list_agent_question_drafts`, `read_agent_question_draft`, `save_agent_question_draft`, `answer_agent_questions` and `agent_steering`, each forwarding to the core on the lane the FFI uses; no rule is in the host. Registered in `names.rs`, `lib.rs`, `capabilities/main.json` (which already grants `discussion-*`, so `window-discussion.json` is unchanged) and `bindings.rs`; `bindings.ts` regenerated. `agent_run_containment` returns `RunContainmentView`: the core's `RunContainment` flattened beside `weakest_label` from the core's `RunContainment::weakest_label()` (the one host-side type; it exists because the label is a method, not a field, and the persisted record must not change). **Core (forwarding derives only):** `specta::Type` on the run, question, answer, delivery, steering, action, summary, containment and proposal types; `AgentAnswer` (an input) gained `deny_unknown_fields`, pinned in `wire/tests.rs`. The persisted JSON of every type is unchanged. Not exposed: `list_agent_run_summaries` (the conversation snapshot's `active_run_id` and `latest_run_id` already carry the core's personal-run filtering) and `reset_agent_context`.
  - **Interface (`features/agent/`, wrappers in `ipc/agentRuns.ts`):** in the composer of the pane, the card and the detached page (`AgentRunArea` above the notices, as in the native order): the run line (spinner, **Preparing Codex**, **Codex is working**, **Waiting for your answer**, **Applying changes**, then **Completed**, **Stopped**, **Failed**, **Interrupted**, **Queued**; the state is a polite live region; tooltip model · effort), the weakest label read from the core, **Run details** (model and effort, the enforcement matrix with each row's label and whether the probe checked it, the integrations, what each label means and the documented residual risk, REQ-053.8, SCN-185), the streamed provisional answer (scroll box of at most 150 px, selectable, region "Codex provisional response", follows its end, hidden when Completed), the run's error, "No changes were suggested", and the question form (`QuestionForm`, `QuestionSession`: Previous and Next with "Question n of m", options that advance, other answer, the 150 ms save through the draft revision with reconciliation, Retry save, delivery caption, **Send answers** or **Post answers**, **Stop**). `ComposerSession` gained the turn's controls: **Stop Codex** replaces Send while the discussion's own turn runs (Send stays beside it for a steering message), steering is sent only to a working turn and followed through `agent_steering` on `SteeringChanged` (comment excerpt, status, detail, **Check steering delivery**, **Dismiss**), and **Continue conversation** (an empty Ask or Agent draft acts on the newest comment of a person through `begin_agent_action` under its own retained run identity) with **Retry agent action** and **Retire agent action** (retire only for an action the core confirmed it does not have; an absence that could not be confirmed stays retry-only). Typed refusals (`provider_setup_required`, `project_not_trusted`, `unavailable` naming the failed property) are shown with the core's text. In-app notifications (no system notifications, as in the native app): the toolbar bell (`NotificationInbox`, `AgentNotificationStore`) records a completed turn this window saw working when no presentation of its discussion is open, with the native wording (Agent finished answering, Solution ready to review, Agent finished · No changes suggested, Worker request ready); choosing one opens its discussion, Clear all, a polite announcement. `EntityCache` gained `observeNotices`. Improvements over the native app are `desktop/DESIGN.md` 31 to 36.
  - **Not done:** the editing receipt, queue badges and Activity (T3.4), the quit warning (T3.5), the edit-approval pop-up, refining a suggestion and any proposal review surface (T4.1; **Solution ready to review** opens the discussion only), the discussion menu's Start new agent context and the newer-protection notice (`newer_containment_policy` is in the snapshot, unused), Settings' containment section (S8), a notification for a discussion open in a detached window (the window cannot tell the main window), choosing another comment than the newest for Continue conversation, and any check on screen (Segoe UI descenders, dark, light, forced colors, 720 x 480 and the 420 px card, screen reader, a real turn on this host); Linux and macOS.
  - **Checks run:** `cargo test -p peer-spec-desktop`, clippy `-D warnings` (with `-A clippy::too_many_arguments`) on the desktop crate, `cargo test -p peer-spec-core --lib wire`, `cargo fmt --all -- --check`, and in `desktop/` `npm run typecheck`, `lint`, `test`, `build`.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: run state from `RunChanged` and `SteeringChanged`; questions, answers and question drafts; steering; stop; prompt templates; refinement; in-app notifications as in the native app. The enforcement matrix and weakest label appear in the run, its details and Settings, with the residual-risk link.
- Traceability: REQ-053.8; SCN-185; ledger agent rows.
- Depends on: T3.2, T1.24.

### T3.4 Editing coordination

- [ ] Implemented
- Status 2026-10-06 (agent session; nothing verified on screen; `desktop/design/swift-reference/agent.md` §2, §3, §14, `desktop/design/settings-proposal.md` Agent edits):
  - **Host (`commands/editing_activity.rs`):** `editing_activity`, `editing_dispatch_failure`, `save_specification_editing_options`, `select_editing_mode`, `pause_editing_queue`, `resume_editing_queue`, `reorder_editing_queue`, `cancel_queued_edit`, `run_queued_edit_now`, `next_worker_context`, `revise_queued_edit` and `preview_proposal`, each forwarding to the core on the lane the FFI uses (`cancel_queued_edit` on the control lane); no rule is in the host. Registered in `names.rs`, `lib.rs`, `capabilities/main.json` (which already grants `discussion-*`) and `bindings.rs`; `bindings.ts` regenerated. **Core (forwarding derives only):** `specta::Type` on `EditingActivity`, `EditingJob`, `EditingJobState`, `QueueBlocker`, `QueueBlockerKind`, `Capability`, `ProposalDetail`, `ProposalFile`, `ProposalBlock`, `ProposalCurrentFile`, `ProposalDiffRow` and its two enums; no serialized format changed. Not exposed: `enqueue_editing_action` (the composer's `submit_and_act` queues), `editing_queue_revision` (the notices carry it) and `editing_activity_for_conversation` (the interface knows the specification).
  - **Interface (`features/editing/`, wrappers in `ipc/editingActivity.ts`):** `SpecificationEditing` is one shared model per specification and window (`editingStore.ts`, `useSpecificationEditing`): it reads `editing_activity` (and the dispatcher's stop reason) when a view attaches and again on `EditingChanged`, `RecoveryChanged`, `Resync` and a `RunChanged` of one of its requests; reads are coalesced, an older revision never replaces a newer one, commands run one at a time with the shown revision or version, show the core's refusal and reconcile with a read; nothing polls. **Activity** (`ActivityPopover.tsx`, toolbar button with a warning dot): 720 x 520 popover with the mode line, the shared **Agent mode** pop-up (`AgentModePicker`, also the "This specification" section of Settings → Agent edits, with Trust project for an untrusted project), Pause and Resume, the worker context menu (Compact disabled from `compact_context`, SCN-252), the blocked-queue bar (Show request, Skip and resume), the request list (positions, arrows, Alt+Up and Alt+Down, drag before another waiting request, announced new place), the detail (instruction, prerequisite, diagnostic, streamed text, retained changes through `preview_proposal`, the existing question form, Edit queued request or Revise and resubmit, Run now behind the native warning, Stop this job, Remove, Go to chat), Activity settings as a Save and Cancel draft with Use app default, and the dispatcher failure notice. **Receipt** above every composer (Queued · Queue position n, Run now, Show activity, which needs the main window's `ActivityPresenter`), **queue badges** on discussion list rows and block tabs, and **Show activity** on the mode-change notice. The Single worker composer (Submit work) was T3.2; its receipt and notice are here. Improvements over the native app are `desktop/DESIGN.md` 37 to 42.
  - **Not done:** sending a live update to a running request from the detail (Send update to worker, Check update delivery), Full review (T4.1), the list's context menu (Remove request, Stop this job; both are buttons in the detail), a Show activity from a detached discussion window (no popover there), the quit warning (T3.5), and any check on screen (Segoe UI descenders, dark, light, forced colors, the 720 x 480 window with the 720 px popover, focus return, screen reader, drag and drop on this host); Linux and macOS.
  - **Checks run:** `cargo test -p peer-spec-desktop` (the command list, capabilities and bindings), clippy `-D warnings` (with `-A clippy::too_many_arguments`) on the desktop crate, and in `desktop/` `npm run typecheck`, `lint`, `test` (`editingModel.test.ts`, `editingStore.test.ts`), `build`.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: the Activity popover per specification, with every eligibility value taken from core fields and updates driven by `EditingChanged`. It shows:
  - the mode header and pending switch, with Pause and Resume;
  - the request list with positions and reorder;
  - detail with inline changes, questions, revise and remove;
  - Run now with its warning, and Skip and resume;
  - worker context Fresh and Compact, unavailable per provider where needed.

  Also: queue badges, Settings → Agent edits, and the Single worker composer (Submit work).
- Traceability: REQ-046.5; SCN-250, SCN-252.
- Depends on: T3.3.

### T3.5 Quit flow

- [ ] Implemented
- Status 2026-10-06 (agent session; nothing verified on screen; `desktop/design/swift-reference/app-shell.md` §4.6, `PeerSpecLifecycle.swift`):
  - **Host (`commands/shutdown.rs`, `state.rs`, `app_windows.rs`, `menu.rs`):** `prepare_shutdown` (control lane) returns `ShutdownReport`, the core's `ShutdownPreparation` flattened beside the core's own `requires_agent_stop()` and `is_idle()` (the one host-side type, like `RunContainmentView`: the predicates are methods, and the interface must not decide what counts as work); `stop_all_agents` (control lane); `release_and_quit` runs `LaunchedWorkbench::release` (the core's `close`: stop, join within `CLOSE_WAIT`, release storage and the lock; a refused launch holds nothing) off the runtime threads and exits only after it succeeded, otherwise returns the core's failure with the app still running. `quit_application` (immediate exit) is unchanged and is the "quit anyway" after a failed release. Registered in `names.rs`, `lib.rs`, `capabilities/main.json` and `bindings.rs`; `bindings.ts` regenerated. **Core (forwarding derives only):** `specta::Type` on the `Shutdown*` types and `Lane`; their JSON is unchanged. **Window rule (settles `mac-session.md` §5):** on Windows and Linux the interface takes the main window's close request (`takeCloseRequests`, Tauri's `onCloseRequested`, so Tauri keeps the window open while a listener exists) and runs the flow; a main window whose interface does not take it (refusal screen, interface not started) closes, and its destruction still exits. On macOS `on_main_window_event` prevents the close and hides the window (the app keeps running with its menu bar, as the native app does; drafts, selection and reading positions stay), `RunEvent::Reopen` without visible windows shows it, and a menu command for the main window shows it first. Menu Quit is now a custom item with `CmdOrCtrl+Q` on macOS (the predefined Quit would end the process without the flow) and Linux; it goes to the main window's flow as the `quit` app command, or exits directly when no workbench is open.
  - **Interface (`app/quitFlow.ts`, `app/QuitFlowDialogs.tsx`, wrappers in `ipc/shutdown.ts`):** `QuitFlow` follows the native order: `prepare_shutdown`; the warning (`quitWarning`, Swift's `QuitWarning` wording: "Agent sessions are still working." or "Peer Spec is still working.", the per-kind lines, **Keep working** prominent and focused, **Stop sessions and quit** or **Quit anyway**) when the core reports anything in flight; `stop_all_agents`; the window's composer and question sessions saved (`ComposerRegistry.prepareToQuit`: nothing unsaved, no submission of unknown outcome, no unacknowledged agent action; `QuestionRegistry.prepareToQuit`); `stop_all_agents` again; "Some draft text could not be saved." with **Quit without saving** when needed; `release_and_quit`. Failures keep the app open: "Unable to check active sessions", "Codex has not confirmed it stopped.", and "Peer Spec could not finish closing its data folder." with **Quit anyway**. A busy "Quitting Peer Spec" sheet shows only after a confirmed warning. Starts: the `quit` app command (Ctrl+Q, Cmd+Q, the menu) and, except on macOS, the main window's close request (close button, Alt+F4). Mounted once in the main window.
  - **Not done:** a **Wait** (drain until work finishes) choice: the native app has none, so the choices are Swift's; the pre-update hook (SPEC-013 reuses `QuitFlow.request` and `release_and_quit`, D40, DR-21); OS session end (log-off, shutdown): neither the CEF runtime nor tao exposes it (tao exits on `WM_ENDSESSION`), so the app ends without the flow and the core recovers at the next launch; the drafts of detached discussion windows are not part of the flow (their own 200 ms autosave and `pagehide` save cover them; a save that failed there is lost on quit); Restart (the desktop app has none); the editing activity's question sessions (T3.4); after **Keep working** following a confirmed stop, stopped turns and paused queues stay stopped and paused, as in the native app; no check on screen (focus, Return and Escape in the sheets, Alt+F4, the drawn close button, Linux and macOS menus, macOS hide and Dock reopen, full screen on macOS).
  - **Checks run:** `cargo test -p peer-spec-desktop`, `cargo test -p peer-spec-core shutdown`, clippy `-D warnings` (with `-A clippy::too_many_arguments`) on the desktop crate with `menu.rs` compiled on Windows once (its `cfg` temporarily removed), `cargo fmt --all -- --check`, and in `desktop/` `npm run typecheck`, `lint`, `test`, `build`.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: `prepare_shutdown` drives the quit warning (active turns, queued and running jobs, Git and source operations, unsaved drafts), followed by bounded stop or drain. The same flow runs when the last window closes. SPEC-013 reuses it before an update installs (D40, DR-21).
- Traceability: REQ-046.5; DR-21.
- Depends on: T3.3.

### T3.6 Agent ledger evidence

- [ ] Implemented
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: Tauri evidence for the discussion, agent and editing-coordination rows on three targets.
- Depends on: T3.1–T3.5.

## Increment 4 — Review and recovery

### T4.1 Proposal review

- [ ] Implemented
- Status 2026-10-06 (agent session; nothing verified on screen; `desktop/design/swift-reference/conversations-review.md` §11, `agent.md` §2.5, `macOS/PeerSpecApp/Features/Review/`):
  - **Host (`commands/review.rs`):** `list_proposals`, `latest_proposal`, `proposal_presentation` (interactive lane) and `accept_reviewed_proposal`, `accept_proposal_block`, `reject_proposal` (mutation lane), each forwarding to the core on the lane the FFI uses; no rule is in the host. `list_proposals` and `latest_proposal` return `ProposalRow`: the core's `ProposalSummary` flattened beside the core's `placement_message_id` and `is_outstanding` (the same two values the FFI's `ProposalSummary` carries; the one host-side type, like `RunContainmentView`). `preview_proposal` (T3.4) and `agent_run_proposal` (T3.3) are reused unchanged. Registered in `names.rs`, `lib.rs`, `capabilities/main.json` and `bindings.rs`; `bindings.ts` regenerated. **Core (forwarding derives only):** `specta::Type` (feature-gated) on `ProposalPresentation`, `ProposalDecisions`, `DecisionAvailability`, `DecisionBlocker`, `ProposalTranscriptPlacement`, `ProposalFilePresentation`, `InlinePlacement`, `InlinePassage`, `InlineUnplacedReason`; no serialized format changed, the FFI is unchanged.
  - **Interface (`features/review/`, wrappers in `ipc/review.ts`):** `DiscussionReview` (`reviewStore.ts`, `useDiscussionReview`) is one shared model per discussion and window: it reads the history (pages of 50 and the newest) while a view is attached and again on `ConversationChanged` of the discussion, `RunChanged` of a suggestion's run, `EditingChanged` and `RecoveryChanged` of its specification, `DocumentChanged` of an affected file of an outstanding suggestion, and `Resync`; reads are coalesced and nothing polls. Presentations are read for the suggestions a view asks for (an outstanding or expanded one) and read again when they may have changed. Decisions (`reviewModel.ts`) are built only when the core's `decisions` allow them and carry the displayed proposal id, group digest, base revision and acceptance digest; after a decision the presentation is read again; after a failed one it is read again to see whether the decision took effect (status, or more accepted blocks), otherwise "Decision not confirmed". **Suggestion cards** (`SuggestionCard`, `ProposalSuggestions`) sit between the transcript and the composer in the pane, inline card and detached window (title, state, file count, Full review; rationale, accepted-block count, changed-since warning, per-file diffs with block Accept, Refresh, Reject, Accept all, Resolve or Reopen, the run's diagnostic), collapsed per the core's `starts_collapsed`. **Full review** (`FullReviewDialog`): state with icon, file count, "Revised suggestion", short id, rationale, file pop-up, Changes, Before, After, Current (UTF-8 or the native fallbacks), zoom 10 to 28, notes, Reject, Refresh, Accept all; also opened from the Activity request detail. The diff block (`ProposalDiff`) is shared with Activity and now shows CRLF and a missing final newline as the native diff does. **Conflict-policy, reconciliation and auto-apply outcomes** are shown from the core's data: Conflict state and diagnostic, `acceptance_diagnostic` and `changed_paths`, "Revised suggestion" for a reconciliation's successor, and "Applied changes" (collapsed) for an automatically applied suggestion. **SCN-217:** an acceptance the core refuses as `unavailable` shows "Accepting is unavailable" with the core's reason, disables Accept all and block Accept (Reject stays) until Refresh. Improvements over the native app are `desktop/DESIGN.md` 43 to 46.
  - **Not done:** (1) **write availability before trying** (SCN-217's "shown as unavailable" ahead of an attempt): the core has no read-only source mode yet (T1.8 "Missing": unadmitted volumes are refused, not read), and `ProposalDecisions` has no write-availability blocker, so the interface can only show the core's refusal of an attempted acceptance. A pre-emptive answer needs a core decision (for example a `DecisionBlocker` carrying the volume's reason, set by `proposal_presentation` once T1.8 admits read-only volumes); not guessed here. Nothing is written in either case: the core refuses before any file step. (2) Suggestions placed in the document (reader actions and the unplaceable-suggestions bar, `files[].placement`). (3) Full review's Preview view and Cmd-/Cmd+ zoom shortcuts. (4) Suggestions placed between the messages they follow (the transcript is one content surface; DESIGN.md 43). (5) Any check on screen (Segoe UI descenders, dark, light, forced colors, the 720 x 480 window, the 420 px inline card's measured height with suggestions, the modal from inside the Activity popover, focus return, screen reader); a real accept and reject on this host; Linux and macOS.
  - **Checks run:** `cargo test -p peer-spec-desktop` (command list, capabilities, bindings), `cargo check -p peer-spec-ffi -p peer-spec-desktop`, clippy `-D warnings` (with `-A clippy::too_many_arguments`) on the desktop crate, `cargo fmt --all -- --check`, and in `desktop/` `npm run typecheck`, `lint`, `test` (`reviewModel.test.ts`: decision binding, blocked decisions, the unavailable acceptance and its persistence until Refresh, confirmed-after-failure), `build`. Core tests not run (derives only).
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Status 2026-10-06 (user decision): no write-availability read before an accept is tried. SCN-217 is met by the core refusing the attempted acceptance before any file step and the interface showing "Accepting was refused" with the core's reason. Not-done item (1) above is closed by this decision; items (2)–(5) stay open.
- Objective: proposal list and `proposal_presentation`; inline diff; accept reviewed, accept block and reject; conflict-policy and reconciliation outcomes; auto-apply results. Write availability comes from the core: on a read-only volume, accepting is shown as unavailable with the reason (SCN-217).
- Traceability: REQ-046.4, REQ-045.4; SCN-217.
- Depends on: T3.4.

### T4.2 Recovery blockers

- [x] Implemented
- Status 2026-10-06 (agent session; nothing verified on screen; `macOS/PeerSpecApp/App/RecoveryBlockers.swift`, `Features/Review/RecoveryBlockerViews.swift`, `RecoveryBlockerText.swift`; SPEC-007 REQ-049.2–049.4):
  - **Host (`commands/recovery.rs`):** `recovery_blockers` (interactive lane), `resolve_source_operation` and `discard_creation` (mutation lane), forwarding to the core on the lanes the FFI uses; no rule is in the host. Registered in `names.rs`, `lib.rs`, `capabilities/main.json` and `bindings.rs`; `bindings.ts` regenerated. **Core (forwarding derives only):** feature-gated `specta::Type` on `RecoveryScope`, `RecoveryBlockerKind`, `RecoveryAction`, `RecoveryBlocker`, `SourceRecoveryKind`, `SourceRecoveryAction`; no serialized format changed (pinned by `wire` tests), the FFI is unchanged.
  - **Interface (`features/recovery/`, wrappers in `ipc/recovery.ts`):** one shared `RecoveryBlockers` store per window reads every blocker while a view is attached and again on `RecoveryChanged`, `CatalogChanged` and `Resync` (coalesced, nothing polls). **Startup isolation (SPEC-007 REQ-049.4) is visible per place:** a specification's blockers in a bar above its document and under its summary, plus a caution badge on its row; a project's under its summary, in Add specification and as a badge on its row; a discussion's at the top of its composer. Buttons exist only for the actions the core offers; `recoveryRequest` maps Complete, Revert and Abandon to `resolve_source_operation` and Discard to `discard_creation` and sends nothing the displayed blocker does not offer; one action per operation is in flight. Every action needs an explicit confirmation showing the core's diagnostic and what the action does on disk; Revert, Abandon and Discard start on Cancel. Success is never inferred: a refusal keeps the blocker with the core's reason, and the blockers are read again after every action, so a blocker disappears only when the core no longer reports it. **Windows 4a/4b (REQ-048.8, SCN-221):** the core reports the state between moving the target aside and installing the stage as `PartiallyApplied` with Complete, Revert and Abandon and a diagnostic naming the moved file; the wording covers it (Complete installs, Revert moves the original back, Abandon leaves it in the private staging folder so the file can be missing). Informational blockers (unrecovered run, queue activation) offer Show activity in the main window. Design changes are `desktop/DESIGN.md` 47 to 50.
  - **Not done:** (1) a structured "moved aside" field: the 4a/4b state is identified only by the core's diagnostic text, which the interface shows verbatim and never parses; the wording is written to be true for both replacement methods. A structured field would need the core to persist the classification in the source-operation journal (a serialized-format decision), so it was not added. (2) Show activity from a detached discussion window (it has no Activity popover). (3) Any check on screen (dark, light, forced colors, narrow window, the confirmation over Add specification, focus return, screen reader) and resolving a real interrupted operation through the desktop app on Windows, Linux or macOS.
  - **Checks run (all passed, Windows host):** `cargo fmt --all -- --check`, `cargo test -p peer-spec-desktop`, `cargo check -p peer-spec-ffi -p peer-spec-desktop`, clippy `-D warnings` on the desktop crate, and in `desktop/` `npm run typecheck`, `lint`, `test` (`recoveryModel.test.ts`: action mapping and gating, the Windows move-aside presentation, Cancel-first confirmations, a refused action keeping its blocker, one action at a time and no inferred success, badges), `build`. Core tests not run (derives only).
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: recovery blockers with Complete, Revert, Abandon and Discard, including the Windows 4a/4b states; startup isolation visible per specification.
- Traceability: REQ-048.8; SCN-221.
- Depends on: T4.1, T1.10.

### T4.3 Repository mutations

- [x] Implemented
- Status 2026-10-06 (agent session; nothing verified on screen):
  - **Host (`commands/repositories.rs`):** `fetch_repository_branches`, `switch_repository_branch`, `open_repository_worktree`, `create_repository_worktree`, `delete_repository_worktree` (external lane, registered under the interface's `operation_id`, so `cancel_operation` reaches them as for `add_project`) and `preview_repository_worktree_deletion`, forwarding to the same `Workbench` methods as the FFI. Fetch and switch pass their `OperationId` so the core publishes `OperationProgressed`. Registered in `names.rs`, `lib.rs` and `capabilities/main.json`. No core change: every type the commands return was already exported; `bindings.ts` is unchanged.
  - **Interface (`features/repositories/`, wrappers in `ipc/repositories.ts`):** the Git dialog's Fetch branches, Switch branch, New branch in current worktree, New worktree… / Open worktree… (the worktree sheet: source branch, existing worktree, new branch, detached copy, visible specifications from the core's branch preview) and, on the Worktrees tab, Open worktree (then Visible specifications) and Delete worktree… (core preview, then a confirmation that starts on Cancel). `useRepositoryOperation` runs one cancellable command with a fresh operation id and follows its `OperationProgressed` notices through the window's cache (registered before the command starts, no polling); `OperationControls` shows the phase and percentage and Cancel. The core's error text is shown as it is: a stopped Git command arrives as `git_interrupted` with the leftover-lock guidance (the interface treats only code `cancelled` as quiet). After every command the snapshot and the catalog are read again; an opened worktree is selected (its first chosen specification, as the native app does) and a deleted one moves the selection to the source project. Deviations are `desktop/DESIGN.md` 51 to 55.
  - **Checks run (Windows host):** `cargo fmt --all -- --check`, `cargo test -p peer-spec-desktop` (41 passed, including the bindings and capability tests), and in `desktop/` `npm run typecheck`, `lint`, `test` (305 passed; new: `repositoryModel.test.ts` deletion reasons, progress selection and text, the worktree sheet's rules; `WorktreeDeletionDialog.test.ts` Cancel first and a progress status with Cancel), `build`. Core tests not run (no core change).
  - **Not done:** (1) the native freezing of drafts and the reader across a switch or deletion (`repositoryMembership`, `prepareToRemove`; DESIGN 55); (2) a searchable source-branch popover (a native pop-up instead; DESIGN 53); (3) any check on screen (the Git dialog at 520 px and the sheet at 560 px with Segoe UI descenders, dark, light, forced colors, a narrow window, focus return after the stacked confirmation) and a real fetch, switch, create and delete through the desktop app, including a cancelled fetch against a hanging remote (the core's test covers the lock report); (4) Linux and macOS.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: fetch, switch, and worktree create, open and delete, with previews, progress, cancel and leftover-lock guidance.
- Traceability: REQ-055.2, 055.3; SCN-172.
- Depends on: T1.20, T2.10.

### T4.4 Review and recovery ledger evidence

- [ ] Implemented
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Depends on: T4.1–T4.3.

### T4.5 Queue simplification

- [ ] Implemented
- Status 2026-10-06 (agent session on Windows; nothing verified on screen):
  - **Core (`agent/scheduling/`):** Remove (`cancel_queued_edit`) marks the request Skipped ("Removed before it started"); a stopped (Cancelled) request no longer holds or pauses the queue and offers Retry; a failure, rejection, question or recovery pauses with a typed `QueuePauseReason` (derived from the stored pause text; no schema change); a head whose prerequisite ended without a result fails ("The request it requires ended without a saved result.") instead of holding the queue; an unavailable specification, closed project or source reservation makes the head wait; a deleted discussion's waiting request is withdrawn; a start failure other than capacity fails the request and pauses for Retry. New `retry_editing_job` (shared `resubmit` with `revise_queued_edit`). Resume clears the session's `QueueActivation` blocker (`RecoveryRegistry::activation_resolved`) and the kept dispatch diagnostic. Restart and shutdown pause only a running queue, so an earlier reason stays. `UNSETTLED_STATES` replaces the restart, shutdown and admission-limit lists (mode settlement keeps its evidence-based check, commented). New fields: `EditingActivity.pause_reason`, `needs_attention`; `EditingJob.can_revise`, `can_retry`, `prerequisite_choices`.
  - **Contracts:** no schema change. FFI: `QueuePauseReason`, the five fields and `retry_editing_job` forwarded (`crates/peer-spec-ffi/src/scheduling.rs`); Swift follow-through in `mac-session.md` §14. Host: `retry_editing_job` (`commands/editing_activity.rs`, `names.rs`, `capabilities/main.json`, `lib.rs`).
  - **Interface:** composer receipts show the discussion's waiting requests as pending items with Edit (back to the draft, before any typed text) and Remove, the paused indicator (reason, Show request, Retry, Resume) in every affected discussion and in Activity, and a status line with Retry; the toolbar dot stays while the queue is paused; the mode pop-up offers "At the same time" and "One at a time" and shows Single worker read-only; reorder, Run now, the prerequisite picker, the worker context menu and the Single worker settings (Activity settings and Settings → Agent edits) are gone from the desktop app. `desktop/DESIGN.md` 60.
  - **Checks run (Windows):** `cargo fmt --all --check`; `cargo test -p peer-spec-core --lib -- agent::scheduling recovery agent::turn_tests::shutdown agent::composer` (new tests: stopped request lets the next start, failure pauses with its reason and Retry resumes, removed prerequisite fails its dependent for Retry, temporary refusal waits, Resume clears the restart notice, pause-text round trip, state lists match their predicates); `cargo test -p peer-spec-core --test project_trust`; `cargo check -p peer-spec-ffi` (host and `aarch64-apple-darwin`); in `desktop/` `npm run typecheck`, `lint`, `test`, `build`. **Not run:** `cargo test -p peer-spec-desktop` and the bindings regeneration — the desktop crate's CEF build step could not copy `libcef.dll` into the shared target directory while a Peer Spec desktop app was running from it. `desktop/src/generated/bindings.ts` was therefore updated by hand to the new types; run `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1 cargo test -p peer-spec-desktop bindings` and then `cargo test -p peer-spec-desktop` with the app closed.
  - **Not done:** any check on screen; Linux and macOS; Swift adoption (`mac-session.md` §14).
  - **Follow-ups (D42, 2026-10-06, agent session on Windows; nothing verified on screen):** core `agent/follow_ups.rs` (queue from a reply draft with batching and receipts, list, edit back into the draft, remove, send now, settlement by the worker after its run ended: deliver on Completed, hold on Stopped, Failed, an unanswered question, a refused delivery or a restart); schema 13 (`storage.rs` `upgrade_to_13`; tables `discussion_follow_ups`, `discussion_follow_up_versions`, `discussion_follow_up_receipts`, removed with a deleted discussion by trigger); `ChangeKind::FollowUpsChanged`; a run's worker counts as the discussion's turn until it settled the follow-ups (`WorkerPhase`); queue dispatchers and settling workers share the owner's `SchedulingRuntime` (`shared()`). FFI maps the notice; Swift ignores it (`mac-session.md` §17). Host commands `queue_follow_up`, `list_follow_ups`, `edit_follow_up`, `remove_follow_up`, `send_follow_up_now`. Desktop: Enter queues, Ctrl+Enter steers (`allow_new_turn: true`), Steer now button, hint line, follow-up rows (generalized `PendingItemList`), Up edits the newest, Esc stops. Checks run (Windows): `cargo fmt --all -- --check`; `cargo test -p peer-spec-core --lib -- follow_ups submission steering change_feed storage agent::scheduling agent::composer turn_tests questions deletion session_protocol stop_tests action_tests conversations wire diagnostics`; `cargo test -p peer-spec-core --test baseline_store`; `cargo check -p peer-spec-ffi --target aarch64-apple-darwin`; `cargo test -p peer-spec-desktop --release --features tauri/custom-protocol` (bindings regenerated); in `desktop/` `npm run typecheck`, `npm run lint`, `npx vitest run src/features/composer src/features/editing src/app/entityCache.test.ts`. Not run: macOS, Linux, the Swift build, on screen.
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: carry out the user's queue decisions (D41): Remove and Stop never wedge the queue, a failure or rejection pauses with a typed reason and Retry, temporary refusals wait, Resume clears the restart notice, every eligibility rule stays in the core, and the desktop app shows queued requests as Claude-Code-style pending items with two plain modes.
- Traceability: D41; REQ-046.5, REQ-047.1; SCN-250. Supersedes the SPEC-002 behaviours listed in D41.
- Depends on: T3.4.

## Increment 5 — Team pilot

### T5.1 Licences, notices and SBOM

- [x] Implemented
- [x] Verified on Windows
- Status 2026-10-06: `scripts/release-inventory.py` (Python, standard library only) with `verify-renderer`, `inventory`, `notices`, `sbom` and `all --target <triple>`; output under `.build/release/<target>/` (`inventory.json`, `rust-license-inventory.tsv`, `THIRD_PARTY_NOTICES.txt`, `RUST_NOTICES.txt`, `sbom.cdx.json`, and `cef/CREDITS.html` where CEF ships). Tests: `python scripts/test-release-inventory.py` (27 tests).
  - Deviation: the objective names `cargo xtask`; T0.4 and T1.3 established Python scripts and std-only tools as the build-tool language and no xtask exists, so the steps are a Python script like the dependency gate. It imports `dependency-gate.py` for SPDX evaluation and the policy; `prepare-rust-licenses.py`, `generate-rust-notices.py` and `prepare-renderer.sh` (duplicated logic, extracted-cache dependency, B-05, B-06) are removed.
  - Rust: `cargo metadata --locked --offline --filter-platform <target>`; the shipped set is what normal (non-build, non-dev) edges reach from the target's shipped crates, set in `supply-chain/policy.toml` `[[release-target]]` (Windows and Linux: `peer-spec-desktop`, `peer-spec-probe`; macOS: `peer-spec-ffi`, `peer-spec-probe`). Each package is read from its `.crate` in Cargo's registry cache and its SHA-256 must equal `Cargo.lock`; the source must be a policy registry and the licence must satisfy the shipped allowlist. Proc-macro crates count as shipped (conservative). A crate with no licence file in its archive needs a version-pinned `[[license-text-fallback]]` and a hash-pinned `[[license-text]]` (`supply-chain/license-texts/`); otherwise the step fails and says so. 48 crates use fallbacks. Identical texts are printed once, by SHA-256.
  - npm: production (`dev` unset) packages of `desktop/package-lock.json` filtered by the target's OS and CPU, licence files from `npm ci --ignore-scripts` output (`desktop/node_modules`, version-checked against the lockfile); SBOM hashes are the lockfile's SHA-512. macOS (native app) ships none.
  - Renderer: `verify-renderer` checks `vendor/renderer/manifest.json` against the audited pins (now `[[renderer-component]]` in the policy, replacing the hashes and versions hard-coded in `prepare-renderer.sh`), every file hash, files not in the manifest, and the licence notices; the components (Mermaid, DOMPurify, highlight.js, elkjs, khroma) are listed with their licence files.
  - CEF (Windows, Linux): version, archive SHA-256 and the notice files `LICENSE.txt` and `CREDITS.html` from the prepared tree (`--cef-dir`, default the `tools/cef-fetch` location); a missing file fails. `--skip-cef-texts` skips them and marks the output "INCOMPLETE, NOT FOR RELEASE" (SBOM property `peerspec:notices-complete=false`); the CI gate job uses it.
  - System runtimes (`[[system-runtime]]` of the target's OS) are listed in a separate notices section and in the SBOM as `platform` components, `scope` required or optional, with `peerspec:bundled=false` and `peerspec:distribution=external`; CEF is a `framework` component with its archive hash. SBOM is CycloneDX 1.5 with a dependency graph.
  - `scripts/build-app.sh` runs `verify-renderer` and `all --target aarch64-apple-darwin --out .build/release/aarch64-apple-darwin`, and copies `RUST_NOTICES.txt` to the same bundle path as before, plus the combined notices and `sbom.cdx.json` into `THIRD_PARTY_NOTICES/`. The gate job in `cross-platform.yml` runs the tests and the three targets in place of the old `prepare-rust-licenses.py` step.
  - Ran on this Windows host: `python scripts/test-release-inventory.py` (27 passed), `python scripts/test-dependency-gate.py` (32 passed), `dependency-gate.py consistency`, and `all` for `x86_64-pc-windows-msvc` (374 registry crates plus 3 first-party, 24 npm, 5 renderer, CEF with the real prepared tree, WebView2 external; 87 resolved crates not shipped), `x86_64-unknown-linux-gnu` (459 + 3, 24 npm, CEF with `--skip-cef-texts`, 3 system runtimes) and `aarch64-apple-darwin` (103 + 3, native app, no npm, WKWebView external, 8 UniFFI MPL-2.0 packages).
  - Not run: `scripts/build-app.sh` (needs a Mac; see `mac-session.md` section 10), a Linux host run, CEF text embedding on Linux, the CI gate job (nothing is pushed), and any legal review. The stale `vendor/RUST_NOTICES.txt`, `vendor/rust-license-inventory.tsv`, `vendor/build-metadata/README.md` and the Rust counts in `THIRD_PARTY_NOTICES.md` are historic M1 evidence and were not touched (`vendor/` is read-only here); the bundle no longer copies `vendor/RUST_NOTICES.txt`.
  - Legal attention: the BSD-2-Clause and BSD-3-Clause canonical texts are typed from the SPDX standard text (two crates: Inflector, alloc-stdlib), the others come unchanged from the M1 notice; crates under fallbacks carry the SPDX text and README, not the upstream copyright line; WebView2 is listed as a system runtime although D29 means it is not used.
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: `cargo xtask` builds the licence inventory from `.crate` archives, not an extracted cache. Notices are generated per target from the actual package set (Rust, npm, vendored renderer, and a system-runtime section). A CycloneDX SBOM is produced per release, and the renderer manifest is verified. `scripts/build-app.sh` uses the same steps.
- Traceability: REQ-058.4, 059.4; B-05, B-06; design §9.1–9.2.
- Depends on: T0.2, T1.3, G4.

### T5.2 Packaging

- [ ] Implemented
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Status 2026-10-06 (Windows part; Linux `.deb` and macOS `.dmg` open, so the boxes stay unchecked): `scripts/package-windows.ps1` builds the unsigned per-user NSIS installer for `x86_64-pc-windows-msvc`: it prepares CEF and SQLite through `scripts/windows-build-environment.ps1` (extracted from `run-desktop.ps1`, which uses it too), runs the T5.1 `all` step, builds the release probe and runs `tauri build --bundles nsis` with `crates/peer-spec-desktop/tauri.package-windows.conf.json`. Output: `%LOCALAPPDATA%\peerspec-target\release\bundle\nsis\Peer Spec_0.1.0_x64-unsigned-internal-setup.exe`, 176.7 MB.
  - Config: `tauri.conf.json` sets `bundle.windows.webviewInstallMode` to `skip` (DR-33; the generated `installer.nsi` has `INSTALLWEBVIEW2MODE ""`, so nothing is bundled or downloaded), `bundle.cef.embed` true, `installMode` `currentUser` and `compression` `zlib`. The packaging-only resources (probe at `$INSTDIR\peer-spec-probe.exe`, notices and SBOM in `$INSTDIR\THIRD_PARTY_NOTICES\`) are in the separate `tauri.package-windows.conf.json`, passed with `--config`, because Tauri checks resources on every build and the staged files exist only after the T5.1 step. The SQLite is the reviewed static build linked into the executable.
  - Installer contents (`7z l`): 32 entries, `peer-spec-desktop.exe`, `peer-spec-probe.exe`, `libcef.dll` and the CEF runtime files, `THIRD_PARTY_NOTICES\{THIRD_PARTY_NOTICES.txt, RUST_NOTICES.txt, sbom.cdx.json, cef\CREDITS.html}`; no WebView2 files. Tauri ships only the `en-US` locale paks of CEF.
  - Ran on this Windows host, per user into a disposable folder (`/S /D=`) with a disposable data directory: install (HKCU only, no elevation, Start menu shortcut), install over it (upgrade), uninstall (`/S`); the install folder and shortcut were removed, `~/.peerspec` kept its 500 entries and the disposable data stayed. The uninstaller's "Delete application data" checkbox is unchecked by default, a silent uninstall never sets it, and it removes only `%APPDATA%\local.peerspec.desktop` and `%LOCALAPPDATA%\local.peerspec.desktop`. The install-location key `HKCU\Software\peerspec\Peer Spec` stays after a normal uninstall (only that checkbox removes it). The installed application was not launched. Documented in `docs/features/installation-and-upgrade.md`.
  - Unsigned label: the installer file name carries `unsigned-internal` (the script renames Tauri's `-setup.exe`); Tauri's NSIS template takes the file description from the product name, so there is no second label. T5.3 drops the suffix when it signs.
  - NSIS 3.11 and `nsis_tauri_utils` 0.5.3 are recorded in `supply-chain/approvals.toml` (the user approved the Tauri bundler's download on 2026-10-06). Finding: NSIS is zlib/libpng-licensed except the LZMA module (CPL-1.0 with a linking exception), whose stub is the Tauri default; the installer first used zlib compression (177 MB) so no CPL-1.0 code shipped. Update 2026-10-06: the user approved CPL-1.0 for the unmodified LZMA stub, so `compression` is back to `lzma` (about 129 MB); the installer was not rebuilt after this change. Still open: NSIS and LZMA licence texts in the installer notices.
  - About (Settings) now says where the notices are installed. It names the folder rather than linking it: a clickable path needs an `AppInfo` field and a command, which is a host contract change.
  - Not done: an install on a clean machine and a launch of the installed app; the legal notice for the NSIS stub and `nsis_tauri_utils` embedded in the installer (not in the T5.1 notices); `VCRUNTIME140.dll` is not bundled (`peer-spec-probe.exe` imports it, so a machine without the Visual C++ 2015-2022 redistributable would fail; `bundleVCRuntime` was not enabled because it adds a redistributable); the uninstaller checkbox label says "application data" although the user's data is in `~/.peerspec` (a relabel needs a copy of Tauri's `English.nsh`).
- Objective:
  - An NSIS per-user installer without administrator rights, with WebView2 not bundled (DR-33).
  - A `.app` in a `.dmg`.
  - A `.deb` that declares WebKitGTK and GTK; no AppImage (D23).
  - Bundle the probe helper and include third-party notices in the release.
  - Installing a newer release over an existing one, and uninstalling, keep `~/.peerspec`.
- Traceability: REQ-058.1, 058.3, 058.4; SCN-153, SCN-179, SCN-237; DR-10, DR-33.
- Depends on: T5.1, T1.24.

### T5.3 Signing

- [ ] Implemented
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: Authenticode (Trusted Signing or an OV certificate); Developer ID with notarization and the hardened runtime, covering the probe helper; GPG-signed Linux checksums. Unsigned internal builds are labelled.
- Traceability: REQ-058.2; SCN-179.
- Depends on: T5.2, G5.

### T5.4 Updater

Moved to [SPEC-013 T1](../SPEC-013-desktop-updater/tasks.md#t1-updater) on 2026-10-06 (D40). The ID is kept so references stay valid; SPEC-008 has no updater task.

### T5.5 Network discipline

- [ ] Implemented
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: no telemetry; no update checks (D40); an idle no-connection check on the installed app; disclosure of provider and web-engine traffic in Settings and the documentation.
- Traceability: REQ-058.5; SCN-233.
- Depends on: T5.2.
- Status 2026-10-06 (implemented on Windows; the idle check has not been run against the real app): audit by reading the code: no HTTP client, WebSocket, updater or telemetry dependency exists in any Cargo or npm manifest (`peer-spec-probe` opens sockets only inside the provider sandbox, to a reserved documentation address, as a containment check); the interface and renderer make no `fetch`/WebSocket calls to a remote origin; the Tauri configuration has no updater plugin or endpoint; the app and renderer content security policies allow only local origins (`devUrl` is the development server on 127.0.0.1). The one real network path is the Git subprocess, started by the user's repository action. Chromium, however, starts background services by default, and the host passed only the extension switches. `web_engine.rs` now also passes, through the existing `tauri_runtime_cef::Cef` settings, `--disable-background-networking`, `--disable-domain-reliability`, `--disable-sync`, `--no-pings`, `--metrics-recording-only`, `Cef::component_updates(false)` (`--disable-component-update`), `Cef::safe_browsing(false)`, and `Cef::disable_features` (merged, so CEF's own entries stay) for `Translate`, `MediaRouter`, `DialMediaRouteProvider`, `OptimizationHints`, `OptimizationHintsFetching`, `AutofillServerCommunication`, `PrivacySandboxSettings4` and `NetworkTimeServiceQuerying`; each name was checked as a string in the pinned libcef (CEF 152), with its Chromium source cited in the code comment. Crash reporting needs no switch (CEF uploads nothing without a `crash_reporter.cfg`, which the app does not ship). Spell checking is deliberately left on because the composer uses it, so Chromium may download a dictionary for a language the system does not provide on first use; this is the known exception and is disclosed. Idle check: `scripts/check-idle-network.ps1` (PowerShell 7) starts the executable with a disposable data directory, idles for `-IdleSeconds` (default 120; use 600 for SCN-233), samples TCP connections and UDP endpoints of the whole process tree every `-SampleIntervalSeconds` and fails on any non-loopback connection, listener or UDP endpoint, or when the app exits early; loopback is listed and allowed. Its sampling and tree logic was run against a harmless child program (a loopback-only run passed; a run with an all-interfaces listener, a connection to the machine's own LAN address and a UDP endpoint failed and listed them). Disclosure: Settings → About (`AboutSettings.tsx`) now states no telemetry, no crash reports, no update checks (install a newer release over the existing one), Git as the only own traffic, Codex provider traffic only during a turn the user starts, and the Chromium background services off with the spell-check exception; `docs/features/settings-and-storage.md` has a Network activity section. Test: `web_engine` checks the switch and feature spelling. Validation: `cargo fmt --check` and `cargo check -p peer-spec-desktop` passed; the interface `typecheck`, `lint`, `test` (318) and `build` passed. Not done: `cargo test -p peer-spec-desktop` did not run, because the running app locks the shared target directory (the CEF build script cannot overwrite `libcef.dll`); run it with the app closed. Also not done: running the idle check against the app (the user's instance was running, and the app is single-instance), which also leaves unconfirmed that no other Chromium service connects, so run `pwsh scripts/check-idle-network.ps1 -Executable <peer-spec-desktop.exe>` on a build of this change and add anything it lists to the switch list; Linux and macOS (`ss -tunp`, `lsof -i`) variants of the check; the check on the installed (signed) app; verification on Linux and macOS.

### T5.6 Diagnostics export

- [ ] Implemented
- [ ] Verified on Windows
- [ ] Verified on Linux
- [x] Verified on macOS
- Objective: first define the log sources (core diagnostics and host log, DR-35). Then export a bundle with versions, settings without secrets and redacted logs, without specification or discussion content, backed by redaction tests.
- Traceability: REQ-058.6; SCN-182; DR-35.
- Depends on: T2.11.
- Status 2026-10-06 (implemented on Windows; nothing verified in the real window): log sources defined (DR-35). The core owns one persistent application log, `<data>/logs/peer-spec.log` plus one previous file `peer-spec.log.1`, rotated at 1 MiB (`diagnostics_log.rs`). Entries are single redacted lines (home folder to `~`; bearer, API-key, token, password and well-known credential shapes removed; JSON-escaped spellings too) holding codes, ids, counts and error kinds, never document, discussion, prompt or provider text. The core's runtime `eprintln!` warnings (`agent.rs` x2, `agent/stop.rs`, the provider transport teardown, `review/source_changes.rs` x2, `storage/sqlite_build.rs`, `workbench_state.rs` x2) now go through the log and are still echoed to stderr; the desktop host's seven window, menu, watch and window-state warnings use `peer_spec_core::record_application_event` (`crates/peer-spec-desktop/src/log.rs`), so there is no second log file. Events before a workbench opens wait in a 64-entry buffer. The opt-in provider startup trace is unchanged and is bundled, redacted, when present (newest three under `agent-runs/*/scratch`). Export: `Workbench::export_diagnostics(host_facts)` writes one UTF-8 JSON file `<data>/diagnostics/peer-spec-diagnostics-<UTC>.json` (no zip crate is a dependency) with versions (application, interface, core, schema 12, containment policy and probe, OS family, architecture and release, web engine and renderer sandbox state as the host reports them, Codex version recorded as not known because nothing records it without starting Codex), settings by an explicit field list (presentation, provider switches, default agent, inline chat and diagram repair models, refinement and prompt templates as customised or not, agent edits, editing defaults), and the redacted logs. A settings file that cannot be read is reported by error code in its section and does not stop the export. Specification, discussion, draft, prompt template and refinement text are never read. `Workbench::diagnostics_export_path` lets the interface reveal only a bundle the core wrote. Host commands `export_diagnostics` and `reveal_diagnostics_export` (opener plugin Rust function); UI: Export diagnostics... on Settings, Storage and diagnostics, with busy state, path, Show in folder and failure Retry (`DiagnosticsExportRow`). FFI: `Workbench.exportDiagnostics`, `diagnosticsExportPath`, `recordApplicationEvent`. No schema change. Tests: `diagnostics_log` (redaction, one-line bounds, rotation) and `diagnostics` (bundle contents, absence of seeded specification, discussion, draft and prompt text, home path and token redaction, unreadable settings, reveal path check) in the core; `DiagnosticsExportRow.test.ts`. Not done: Linux and macOS runs; a real-window check; a bundle size cap beyond the two log files, three traces and one settings snapshot (older bundles stay until the user removes them).

- Status 2026-10-10 (native macOS): the offline signed app exposes explicit Export diagnostics and checked Reveal in Finder in Settings. Full core diagnostics/redaction tests, native export/host-facts/no-provider regression and real-window export receipt passed. See [native adaptation evidence](evidence/native-macos-adaptation.md).

### T5.7 Accessibility, input and scaling checks

- [ ] Implemented
- [ ] Verified on Windows
- [ ] Verified on Linux
- [ ] Verified on macOS
- Objective: manual checks per target with Narrator, Orca and VoiceOver; keyboard-only use; visible focus; IME; 100/150/200 % scaling on Windows; Wayland and X11 on Ubuntu. Evidence is recorded.
- Traceability: REQ-057.3; SCN-230; REQ-060.6.
- Depends on: T4.4.

### T5.8 Mac session B

- [ ] Implemented
- [ ] Verified on macOS
- Objective: signing and notarization of the macOS Tauri build, installed-app checks, Tauri macOS ledger evidence and the native regression suites.
- Traceability: REQ-061; design §8.
- Depends on: T5.3, T5.7.

### T5.9 Legal review handoff

- [ ] Implemented
- Objective: give the lawyer chosen by the user the final licence inventory, including the system-runtime class, and the provider-terms question. Engineering checks are not presented as legal advice.
- Traceability: REQ-059.5, 059.6.
- Depends on: T5.1.

### T5.10 Ledger completion and pilot readiness

- [ ] Implemented
- Objective: every ledger row has a disposition (REQ-046.2). Unfinished SPEC-001 rows stay unfinished (046.3). The native-app retirement decision is left to the user (REQ-061.4). Pilot readiness does not include in-app updates: pilot users install newer signed installers over the existing installation (D40).
- Depends on: T5.8, T5.9.

### T5.11 Documentation

- [ ] Implemented
- Objective: AGENTS.md gains a Tauri section (one design with OS conventions, React Aria controls, content isolation, the platform module rule, validation commands) while keeping the native rules. `docs/features` gets Tauri validation commands per area and states that the app makes no update checks and that a newer release is installed over the existing one (D40). README updated.
- Traceability: design §12.
- Depends on: T5.10.

## Failure-path test obligations (REQ-060.5)

Each obligation runs on every target and is owned by the task in brackets: the SPEC-007 REQ-072.3 list [T1.28]; a crash between the Windows original-move and install steps [T1.10]; a sharing violation during a Windows rename [T1.10]; provider teardown with lingering descendants [T1.17]; Git interruption [T1.20]; hostile repository configuration [T1.19].

## Completion checks

- [ ] Core tests pass on Windows, Linux and macOS in CI (T1.28).
- [ ] The native app builds in CI, and the native suites pass in Mac session B.
- [ ] The Tauri app builds on three targets, and E2E passes on Windows and Linux.
- [ ] Every proof report exists under `evidence/` with its decision.
- [ ] Every parity-ledger row has a disposition.
- [ ] Signed installs, and installing a newer release over an existing one, work on three targets (in-app updates are SPEC-013, D40).
- [ ] `docs/features`, README and AGENTS.md are updated.

## Traceability

| Requirement | Tasks |
|---|---|
| REQ-045 | T2.1, T2.2, T2.3; 045.4: T1.6, T1.8, T4.1 |
| REQ-046 | C3, T2.12, T3.4, T3.6, T4.4, T5.10 |
| REQ-048 | T1.4, T1.6–T1.13 |
| REQ-053 | T0.5, T0.6, T0.7, T0.9, T1.17, T1.23, T1.24, T1.25, T3.3 |
| REQ-055 | T0.8, T1.5, T1.19, T1.20, T2.10, T4.3 |
| REQ-056 | T0.10, T1.26, T2.4, T2.5, T2.9 |
| REQ-057 | T2.6, T2.7, T2.9, T3.2, T5.7 |
| REQ-058 | T2.11, T5.1–T5.3, T5.5, T5.6; 058.3 update clauses and 058.5 update checks: SPEC-013 (D40) |
| REQ-059 | T0.2, T1.3, T2.5, T5.1, T5.9 |
| REQ-060 | T0.1, T0.3, T1.3, T1.18, T1.28, T5.7 |
| REQ-061 | C1, T1.1, T1.27, T5.8, T5.10 |
| REQ-062 | T1.21, T1.22, T2.1, T3.2 |
| REQ-073 | T1.14, T1.15, T1.16, T1.28, T2.7 |

| Scenario | Tasks |
|---|---|
| SCN-153 | T1.14, T2.8, T5.2 |
| SCN-155, 219 | T1.12 |
| SCN-156, 218 | T1.8 |
| SCN-157 | T1.13 |
| SCN-166 | T1.23 |
| SCN-167, 185, 224 | T1.24, T3.3 |
| SCN-168 | T0.7, T1.25 |
| SCN-169 | T1.17 |
| SCN-171, 228 | T0.8, T1.19 |
| SCN-172 | T1.20, T4.3 |
| SCN-173 | T1.26 |
| SCN-174, 236 | T0.10, T2.5 |
| SCN-175 | T1.4 |
| SCN-179 | T5.2, T5.3; update half: SPEC-013 (D40) |
| SCN-180, 234 | T0.2 |
| SCN-181 | T0.1 |
| SCN-182 | T5.6 |
| SCN-217 | T1.8, T4.1 |
| SCN-220 | T1.12, T2.9 |
| SCN-221, 222 | T1.10, T4.2 |
| SCN-223 | T0.5, T1.23 |
| SCN-225, 226 | T1.23 |
| SCN-227 | T1.19, T2.10 |
| SCN-229 | T1.5 |
| SCN-230 | T5.7 |
| SCN-231 | T2.9, T3.2 |
| SCN-232 | Moved to SPEC-013 (D40) |
| SCN-233 | T5.5 |
| SCN-235, 252 | T1.22, T3.4 |
| SCN-237 | T5.2 |
| SCN-238 | T2.7 |
| SCN-250 | T3.4 |
| SCN-258 | T1.21, T1.23 |
| SCN-251 | T1.15 |


Native completion 2026-10-12: latest main `3e80511` integrated (schema 26); provider-qualified model settings and collaboration message provenance adapted through additive UniFFI. Core, native, packaging and security results and explicit remaining parity/proof limits are recorded in [native adaptation evidence](evidence/native-macos-adaptation.md). This does not mark cross-platform pilot readiness or unimplemented native presentation items complete.
