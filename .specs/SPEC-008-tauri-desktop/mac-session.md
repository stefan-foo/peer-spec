# Mac session checklist — SPEC-008

Everything on branch `feature/SPEC-004-tauri-desktop` that needs a Mac. It collects the macOS work spread across [tasks.md](tasks.md); tasks.md stays the authoritative record, so tick boxes and add dated status bullets there, and write evidence under `evidence/`.

Written 2026-10-05 on the Windows host. Since the SPEC-008 baseline `078dc87`, the core changed in 124 files (+11k lines). The FFI surface changed in three places: additively for `ChangeKind::OperationProgressed` and the `OperationProgress` record (Swift ignores the case in `App/WorkbenchChanges.swift`); `ReferenceTarget` is now `Specification`, `OpenInEditor { path, line }` or `RevealOnly { path }` (T1.26); project trust: `ProjectTrust`, `add_project(.., trust)`, `set_project_trust`, `ProjectRow.trust`, `ProjectNotTrusted` (T1.21, D39). The Swift call sites were adapted mechanically and never compiled; see §3. The core and FFI were type-checked for `aarch64-apple-darwin` from Windows, but no core test, Swift build or native suite has run on macOS since `078dc87`.

## 0. Setup

- Apple Silicon Mac, Rust from `rust-toolchain.toml`, Swift 6, Python 3.11+, Command Line Tools, Git 2.36 or newer on `PATH` (T1.19 resolves Git from `PATH` now, not `/usr/bin/git`).
- Check out `feature/SPEC-004-tauri-desktop`. Commands below run from the repository root.

## 1. Verify what exists (do first)

This is C1 plus the macOS boxes of the increment-1 tasks. Fix regressions under SPEC-008 with a focused test each.

1. Build the native app (rustfmt check, UniFFI bindings, Swift build, bundle):
   `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh`
   - Regenerated `macOS/PeerSpecApp/Generated*/` must compile. Expected FFI differences: `OperationProgressed`, the `ReferenceTarget` variants, the trust calls and fields (see the intro). Fix any Swift compile errors in the call sites listed in §3 first.
   - T1.3: `scripts/compile-sqlite.sh` still compiles its own option list; switch it to read `tools/sqlite-build/reviewed-options.txt`. Check that the build cannot pick up a Homebrew SQLite through pkg-config (the script writes `sqlite3.pc` only in `lib/`).
2. Full core tests: `./scripts/test-core.sh`. Areas changed on Windows and never run on macOS:
   - T1.1 platform extraction (`platform/unix`, `platform/macos`): process groups, `flock` via std `try_lock`, identities.
   - T1.4/T1.5 `SpecPath` and path normalization: `./scripts/test-core.sh -p peer-spec-core files::`
   - T1.13 inventory warnings, including the Unix-only tests (backslash name, Latin-1 name; APFS refuses the latter, so it returns early): `./scripts/test-core.sh -p peer-spec-core inventory_tests`
   - T1.16 `notify` file events (FSEvents backend): `./scripts/test-core.sh -p peer-spec-core watch::`
   - T1.19/T1.20 Git policy, limits, SIGTERM-then-kill cancellation (only type-checked on Unix), progress, lock reports: `./scripts/test-core.sh -p peer-spec-core repository::`
   - C4 wire format: `./scripts/test-core.sh -p peer-spec-core wire::`
   - Renderer protocol (new host and frame messages): `./scripts/test-core.sh -p peer-spec-core renderer_protocol`
   - Known suspects: `change_feed::tests::versioned_notices_skip_versions_already_published` (failed once on Windows, later passed), `review::presentation::tests::a_person_message_after_the_suggestion_collapses_it_in_the_presentation` (re-gated; fails on every OS).
3. Native suites (need step 1):
   - `./scripts/test-native-projects.sh`, `test-native-project-ordering.sh`, `test-native-storage.sh`
   - `test-native-reader.sh`, `test-native-reader-rail.sh`, `test-native-transcript.sh`, `test-diagram-zoom.sh` — `renderer/protocol.json` gained entries (T2.4, T2.9) and `build-app.sh` now also copies the unused `renderer/hosts/tauri.*`. T2.5 changed the shared renderer: `index.html` no longer loads Mermaid (the renderer adds `vendor/mermaid.js` on the first diagram, so check that a diagram renders under the `file:` CSP and that `RendererCallbackDriver`'s `mermaid.render` patches still apply), `%%{initialize}%%` and front-matter `config` are rejected like `%%{init}%%`, unscoped rules are dropped from diagram `<style>`, and the content sanitizer keeps only `data-ps-source` and the protocol's reference attributes.
   - Discussion rendering for the desktop inline card (T3.1): `renderer.js` now posts `focusedDiscussionPlacement` in the same frame as a scroll (before, one frame later), and a new host message `focusDiscussionMarker` (`peerSpecFocusDiscussionMarker`) exists in `renderer_protocol.rs`/`protocol.json`. `webkit.js` needs no change and the native app never has to send it (optionally call it when the native inline card closes, to return focus to the marker). Re-run the renderer callback drivers that cover `focusedDiscussionPlacement` (`test-native-reader-rail.sh`, `test-native-conversations.sh`) and check the native inline card still tracks scrolling.
   - `test-native-repositories.sh`, `test-native-errors.sh` — Git changes (T1.19, T1.20).
   - `test-native-proposals.sh`, `test-native-conversations.sh`, `test-native-external-files.sh`
4. The macOS CI workflow on the branch (after the user pushes).
5. Record results in `evidence/spec-007-verification.md` (C1) and tick the macOS boxes of T1.1, T1.3, T1.4, T1.5, T1.13, T1.16, T1.19, T1.20 and C4 that passed.

## 2. Carried SPEC-007 items

- **C2:** SCN-162 load with lock-hold and queue-wait instrumentation → `evidence/budgets-macos.md`; ask the user to confirm the budgets.
- **C3:** parity ledger baseline `.specs/PARITY-LEDGER.md` with native evidence. Required before more increment 2–4 work counts as done (REQ-046.1).

## 3. Native adoption (T1.27)

Already adapted on Windows, uncompiled (check first):
- **References (T1.26):** the reader's reference click maps `.openInEditor` to `ExternalEditor.open` and `.revealOnly` to `NSWorkspace.activateFileViewerSelecting`. Verify with `./scripts/test-core.sh -p peer-spec-core references` and by hand: a cited `scripts/deploy.command` or `.sh` reveals in Finder and never launches; a `.md`/`.rs` citation opens the editor at the line.
- **Trust (T1.21):** the app and test drivers pass `.trusted` to `add_project` at sites marked `// T1.27: ask (D39)`. Replace them with the real prompt below.
- **Schema 12:** the native app opens and upgrades a schema-11 store (existing projects become trusted). Older builds then refuse the store. Check: `./scripts/test-core.sh -p peer-spec-core storage project_trust`.

- **Codex resolution (T1.25, only type-checked on macOS):** run `./scripts/test-core.sh -p peer-spec-core agent::executable policy provider_cache skills composer`. Confirm on the Mac:
  - the new order `CODEX_INSTALL_DIR`, `~/.local/bin` (assumed standalone-installer default), the Codex then ChatGPT app bundles, `PATH`, Homebrew (previously `PATH` came first);
  - `verify_binary` refuses a file without the execute bit, and the new not-found text with install guidance reads well in Swift Settings;
  - `codex features list` exists in the Mac Codex build (the "update Codex: it cannot load your configuration" diagnosis depends on it);
  - the macOS-only containment check moved from `verify_binary` to `verify_runtime`: Mac turns, discovery and skills listing still run;
  - the npm layout is not searched on macOS; decide whether it should be (needs a proven layout in `platform/macos/programs.rs`).

- **Provider seam and `ModelRef` (T1.22):** the FFI model fields are now `ModelRef { provider, modelId }`: `AgentChoice.model`, `AgentConfiguration.model`, `InlineChatDefaults.model`, `AgentRun.requestedModel`/`effectiveModel`, `EditingOptions.workerModel`, `ComposerSelection.model`. New: `ProviderKind` (Codex only in release), `Capability`, `AgentModel.provider`, `EditingActivity.compactContext`. Unbuilt Swift edits wrap ids with `.codex(id)` and unwrap with `.modelId`: new `Features/Agent/ModelRef+Codex.swift`; `AgentComposer`, `AgentPresentation`, `EditingActivity`, `RefinementSettingsView`, `ConversationSession`; drivers `ConversationSessionDriver`, `ProposalReviewDriver`, `RefinementChecks`. Still to do natively: show Compact disabled when `compactContext` is `.unavailable`. The schema-12 step rewrites stored model strings to `ModelRef` JSON and adds `agent_continuity.provider`; `settings.toml` gains `model_provider` (absent means Codex). Run `./scripts/test-core.sh -p peer-spec-core providers storage persistence`, then `test-native-conversations.sh`, `test-native-proposals.sh` and the refinement checks. On a real upgraded schema-11 store, check that an unchanged worker configuration does not rotate the worker context (the upgrade compares `worker_configuration` as text after `json_set`).
- **Core wire hygiene from the desktop discussions work (T3.1):** `ResolutionTarget`, `RenderedSelection` and `DocumentSelection` now refuse unknown JSON fields. The Swift app passes these through FFI records, so nothing should change; `./scripts/test-core.sh -p peer-spec-core wire::` covers it.

- **Containment policy (T1.23, high priority on the Mac):** policy version 2 is now current on every OS, including macOS, **without a macOS P1 proof**: new `deny` entries from the macOS credential catalog, a `shell_environment_policy` allowlist (entries in the user's own Codex `shell_environment_policy.set` are dropped unless named in `containment.json`), `/` removed from the runtime read roots, and rewritten developer instructions. Version 1 contexts resume unchanged. Check, in this order:
  - `./scripts/test-core.sh -p peer-spec-core agent::policy agent::continuity providers::codex`, plus the ignored `real_profile_allows_external_reads_and_denies_writes` with real Codex: Seatbelt accepts version 2's deny entries and `shell_environment_policy`, and dropping `/` from the runtime roots breaks no ordinary shell command.
  - Run P1 (T0.5) to decide whether macOS denied reads may be labelled OS-enforced (today: unverified).
  - A real native turn reads the version 2 instructions correctly; a version 1 discussion still resumes.
  - Swift: build the `providerSetupRequired` case in `WorkbenchErrorPresentation.swift`; show `ConversationSnapshot.newerContainmentPolicy` beside Start new agent context, and `agentRunContainment` (labels, not-sandboxed integrations) in run details.
  - If any check fails, the native app must not ship version 2 on macOS until fixed (the core's `ContainmentPolicy::Initial` reproduces version 1 byte for byte).

- **Enforcement probe (T1.24):** `peer-spec-probe` replaces the Perl proof on every OS and runs before each provider context through `command/exec`; every failed property refuses the turn naming it. On the Mac:
  - `build-app.sh` now copies and signs `peer-spec-probe` into `Contents/MacOS` (edit unverified); native test drivers need the probe next to their executable.
  - The probe now checks **denied reads** on macOS. If Seatbelt does not enforce the version 2 deny entries (P1), every macOS turn is refused naming "denied reads": run P1 and the ignored `real_profile_allows_external_reads_and_denies_writes` test (it uses the built probe) before shipping.
  - Confirm the UDP connect to 192.0.2.1 is refused (EPERM) under Seatbelt (the macOS no-network check).
  - New FFI fields (`RunContainment.provider`, `operatingSystem`, `probeVersion`, `weakestLabel`, `PropertyRecord.toolClass`/`probed`, `ToolClass`, `OperatingSystem`) are generated; no Swift code uses them yet (run details and Settings, T1.27).
- **MCP switch never worked (found by the T1.24 real run, Codex 0.160.0):** `-c mcp_servers={}` does not disable MCP servers from the user's `~/.codex/config.toml`. The native app used the same override, so on macOS the "MCP servers" switch off has likely never removed configured servers. With T1.24, a turn with the switch off is refused while Codex has servers configured. A fix (per-server `mcp_servers.<name>.enabled=false`) is a pending user decision; verify the native behaviour on the Mac with a configured MCP server.

Ready now:
- Replace FSEvents (`App/FileEventStream.swift`) with the core source: call `Workbench::start_file_events()` after open (needs an FFI method), stop calling `note_file_events`, delete the FSEvents watch set. The desktop host does the same in `crates/peer-spec-desktop/src/state.rs`.
- Git progress and cancel: show `OperationProgressed` for fetch and switch (no progress for worktree creation), and make fetch/switch/worktree creation cancellable; they no longer stop after 30 s. Cancelled commands report leftover lock files in the error text (D38: no startup lock scan).
- Inventory warnings (T1.13): unreadable or badly named files are now warnings; expose them in the sidebar if the FFI carries them by then.

Project trust (D39, REQ-053.10, SCN-259/260; waits for T1.21's schema 12): the add-project sheet asks "Do you trust the files in this folder?"; untrusted projects show a badge and the project menu offers Trust/Stop trusting; the core's typed refusal for agent runs, refinement, editing jobs and fetch/switch/worktree creation in an untrusted project is shown with how to trust it. Existing projects arrive trusted after the upgrade. Ships in the same release as schema 12 (D18), so the macOS app never runs against a store whose trust it ignores.

Waits for core tasks (T1.22–T1.26): integration labels and the newer-policy notice, the enforcement matrix and weakest label in run details and Settings, the new reference-opening results, the `ModelRef` selector. These land together with T1.23/T1.24 (DR-04).

Suites: `build-app.sh`, `test-native-proposals.sh`, `test-native-conversations.sh`, `test-native-external-files.sh`, `test-native-repositories.sh`, `test-native-errors.sh`; record manual policy checks.

## 4. Proofs on macOS

- **P1 (T0.5):** deny-within-broad-read and the scoped-read set → `evidence/proof-p1-macos.md`. `scripts/proof.py` has no `p1` command yet (T0.5 not implemented); the Linux run comes first.
- **P5 (T0.10):** WKWebView content frame under D37 — no usable Tauri bridge in the frame, Isolation pattern on, CSP blocks inline script and remote loads, Mermaid works.
- **P6 (T1.12):** iCloud Drive placeholders; dataless I/O policy and `SF_DATALESS` check.
- **P7 (T0.8):** Git neutralisation (`python scripts/proof.py p7`).
- **P8 (T0.7):** provider executable resolution (`python scripts/proof.py p8`).
- APFS remount identity check only if deliberately chosen: `python3 scripts/test-identity-remount.py`.

## 5. Tauri desktop app on macOS (WKWebView, D29)

Never built on macOS. Code exists but is untested:
- `menu.rs` native menu bar (Quit, View items, accelerators `CmdOrCtrl+=`, `-`, `0`, Find); the overlay title bar (T2.7).
- Single instance through the plugin's macOS path; window-state restore; the data-directory key (`/var` vs `/private/var`, see the review fixes).
- The renderer and asset custom protocols, CSP and Isolation pattern on WKWebView (T2.4); the reader (T2.9): Source view, find, zoom, links, images, diagram zoom.
- Shortcut handling: `desktop/src/app/appCommands.ts` de-duplicates a keydown and the native menu accelerator within 120 ms; check that no command runs twice (review finding 7, deferred to a Mac).
- Detached discussion windows (T3.1): they use the system title bar (no Overlay style, no drag region); check that `index.html?discussion=<id>` survives on the `tauri://` origin and the content frame loads in the second window. `menu.rs` now sends menu actions to the focused application window (compiled on Windows only with its `cfg` removed once); check Cmd+F/Cmd+G in a discussion window.
- Quit flow and window close (T3.5, compiled on Windows only): closing the main window now hides it and the app keeps running with its menu bar, as the native app does (`app_windows::on_main_window_event`); the Dock icon (`RunEvent::Reopen` without visible windows) and any menu command for the main window show it again. Quit is a custom menu item with Cmd+Q (not the predefined one, which would end the process without the flow) that runs the main window's quit flow. Check: closing and reopening keeps the selection and drafts; closing while in full screen; Cmd+Q from a detached discussion window brings the main window forward with the warning; Cmd+Q is not handled twice (menu and keydown, `appCommands.ts`); log-off or shutdown with work in flight (no flow: tao gives no hook; the core should recover at the next launch).
- Build: no macOS script exists yet; `scripts/run-desktop.ps1` is Windows-only. Add a macOS run script as part of this work.

## 6. Later (increment 5)

- **T5.8 Mac session B:** signing and notarization of the macOS Tauri build, installed-app checks, Tauri macOS ledger evidence and the native regression suites.
- Per-task macOS boxes of T1.21 (schema 12 upgrade: both macOS apps writing schema 12 release together, D18), T1.22–T1.26, T2.x and T5.x. T5.4 (updater) moved to SPEC-013 (D40) and has no macOS box here.

## 7. T4.1 Proposal review (added 2026-10-06)

- **FFI:** unchanged. The core change is feature-gated `specta::Type` derives on the `review::presentation` types (for the desktop bindings); the UniFFI mapping in `crates/peer-spec-ffi/src/proposal_presentation.rs` and `review.rs` needs no edit. Swift needs no change to compile.
- **Parity notes (desktop vs native):** the desktop shows a discussion's suggestions in one region between transcript and composer (the native rows sit after the message they follow); Full review is a modal panel (native: a separate 880 x 680 window) without the Preview view; the Activity request detail opens Full review as the native one does. Wording and blocker texts are the native ones (`ProposalPresentationText.swift`).
- **SCN-217 gap affecting Swift later:** when the core gains a read-only volume mode (T1.8) and reports write availability in `ProposalDecisions` (for example a new `DecisionBlocker` with the volume's reason), `ProposalPresentationText.swift` must map the new case (the generated enum gains a variant, so the Swift `switch` stops compiling until it does). Until then both apps only show the core's `unavailable` refusal of an attempted acceptance; the desktop keeps accepting disabled with that reason until Refresh (DESIGN.md 45), the native app shows "Decision not confirmed".
- **Checks on the Mac:** `./scripts/test-core.sh -p peer-spec-core review` (nothing behavioural changed; confirms the derives compile without the `specta` feature), `build-app.sh`, `test-native-proposals.sh`. For the Tauri app on macOS (section 5): accept a block, accept all and reject in the pane and in Full review, Full review from Activity, and an auto-applied suggestion showing "Applied changes".

## 8. T4.2 Recovery blockers (added 2026-10-06)

- **FFI:** unchanged. The core change is feature-gated `specta::Type` derives on `RecoveryScope`, `RecoveryBlockerKind`, `RecoveryAction`, `RecoveryBlocker` (`recovery.rs`) and `SourceRecoveryKind`, `SourceRecoveryAction` (`review/types.rs`); their serde format is the one `wire::tests::recovery_blockers_have_a_pinned_shape` pins. `crates/peer-spec-ffi/src/recovery.rs` needs no edit; Swift needs no change to compile.
- **Behaviour Swift should adopt (wording only, `RecoveryBlockerText.swift`):** the Windows move-aside path (REQ-048.8, SCN-221) is reported by the core as a `PartiallyApplied` blocker whose diagnostic names "Moved aside and not installed (the original is kept in the private staging folder)". The native guidance "Some files of an accepted change were installed before it was interrupted" is untrue there (an original may only have been moved), and its Abandon text ("including files the interrupted change already replaced") does not say that a moved original stays in `.peer-spec/<operation>/` and its file can be missing. The desktop texts (`desktop/src/features/recovery/recoveryModel.ts`) cover both replacement methods; the native app runs only the exchange path today, so this matters for Swift only if it ever runs on a move-aside platform, but aligning the wording keeps both apps identical.
- **Parity notes (desktop vs native):** the desktop confirmation also shows the core's diagnostic ("What Peer Spec found"), starts Revert, Abandon and Discard on Cancel (native: Abandon is not destructive-role), and stays open until the core answered (native: closes and shows a spinner on the notice); a failure to read the blockers shows in the reader rather than as an alert (DESIGN.md 47 to 50). Placement matches the native app: reader top bar (and the specification summary), project summary and Add specification, the discussion's composer, caution badges on project and specification rows.
- **Checks on the Mac:** `./scripts/test-core.sh -p peer-spec-core recovery` (derives only; confirms they compile without the `specta` feature), `build-app.sh`, `test-native-proposals.sh` and `test-native-projects.sh` (unchanged native recovery surfaces). For the Tauri app on macOS (section 5): an interrupted acceptance (fault hook or killed process) shows the blocker on the specification and its row; Complete, Revert and Abandon each ask for confirmation and settle; a failed creation's Discard from the project summary and from Add specification; the window opens with other specifications usable while one has a blocker.

## 9. 2026-10-06: Settings and containment follow-through (T1.23, T2.11)

Written on the Windows host; nothing here was built or run on macOS. This block supersedes the environment-allowlist parts of §3 ("Containment policy" and "Enforcement probe").

**Core changes the Swift app inherits (decided by the user)**
- **No environment filtering.** Peer Spec drives the installed `codex app-server`; commands get the environment Codex builds from the user's own Codex configuration. Containment policy version 2 was edited in place (unreleased; version stays 2): no `shell_environment_policy` overrides, no environment allowlist in the credential catalog, no `environment` list in `containment.json` (a file that still has one is refused as a malformed file, so delete the key), no `ContainmentProperty.environmentAllowlist`, no environment check in the probe. `TMPDIR`, `TEMP` and `TMP` still point to scratch. The version 2 developer instructions lost the sentence about a reduced environment, so a development context created under the earlier text needs Start new agent context. A development store with run records that name `EnvironmentAllowlist` cannot decode them (Start fresh), as for the earlier unreleased changes to the same record.
- **Probe version 2** (`peer_spec_probe::PROBE_VERSION`): the `environment` check and `Observation.Names` are gone. Rebuild and re-sign `peer-spec-probe` in `build-app.sh`; a version 1 probe next to a version 2 core is refused with a clear report error.
- Keep unchanged: deny entries, read roots, loopback as partial, the MCP refusal (MCP switch off while Codex has servers configured still refuses the turn; the per-server fix is still a pending user decision).

**New FFI surface (additive; regenerate the bindings with `build-app.sh`)**
- `AgentSwitches` record (`mcpServersEnabled`, `pluginsEnabled`, `skillsEnabled`, `debugDiagnostics`); `Workbench.agentSwitches()`, `Workbench.saveAgentSwitches(switches:)`.
- `Workbench.containmentStatus(operationId:)` returns `ContainmentStatus { expected: RunContainment, provider: ProviderState }` with `ProviderState.read(sandbox:)` / `.unavailable(reason:)` and `SandboxState` (`elevated`, `notElevated`, `notApplicable`). `expected` is the policy version, this OS's expected matrix and, when Codex answered `config/read`, its integrations; no turn and no probe runs. Cancellable like `discoverAgent`.
- `ChangeKind.settingsChanged(area: SettingsArea)` with `SettingsArea` (`presentation`, `agent`, `inlineChatDefaults`, `diagramRepairDefaults`, `agentEdits`, `prompts`, `promptRefinement`). Every settings save publishes one. `App/WorkbenchChanges.swift` got a `case .settingsChanged: break` so the switch stays exhaustive (uncompiled); no Swift view reacts to it yet.

**Behaviour change in `settings.toml` (Swift Settings must follow)**
- The file can now hold the switches alone, before any default model exists; `agentConfiguration()` stays `nil` until a model is saved. The switches (MCP servers, Plugins, Skills, Debug diagnostics) no longer need a default model: the Swift Capabilities and Diagnostics rows should call `saveAgentSwitches` (read the current value with `agentSwitches()`, change one field, save) and drop the "Save a default model... in Inline chat" refusal and the disabled state it caused.
- `configureAgent(configuration)` (Inline chat Save) writes the model selection only: once settings exist (a file or a legacy row) the saved switches are kept and the configuration's four switch fields are ignored for the save (they still drive its discovery), so a switch saved while discovery ran is not overwritten. Only the first save, with no settings at all, takes the configuration's switches; build that one from `agentSwitches()` and not from defaults.
- A run that startup or dispatch recovery interrupts clears its recovery blocker with a `RecoveryChanged` notice (or `Resync` without a specification), like the paths that create one; native observers of recovery state can rely on it.
- Discovery, skill listing and schema checks now use the saved switches even without a model, so the Prompt refiner's skill list follows the Skills switch before a model is chosen.

**Settings parity and UX (desktop decisions Swift may adopt)**
- Agent safety page of the desktop app: switches are always enabled; the "Containment" caption became a **Protection** section with a **Check protection** button (the core call runs only on the person's action, never when Settings opens), then the weakest expected label with the policy version and OS, a warning when Codex's Windows sandbox is not elevated, a warning when Codex could not be asked, and a **Details** disclosure with the matrix and the integrations Codex reports. A "Settings changed since this check" caption appears after a switch changes. The matrix view is shared with the run details. Native follow-through: show `containmentStatus` in Settings and run details the same way, build `providerSetupRequired` and the newer-policy notice as listed in §3.
- Settings pages reload their stored values on `settingsChanged` (a text draft in progress stays); the Swift Settings window and any open composer could do the same.

**Check on the Mac**
`./scripts/test-core.sh -p peer-spec-core agent::policy agent::probe providers::codex persistence change_feed`, then `./scripts/test-core.sh -p peer-spec-probe`; the ignored real-profile test (`real_profile_allows_external_reads_and_denies_writes`) to confirm Seatbelt accepts the deny entries without the environment overrides; then build the app and exercise the switches with no default model saved.

## 10. T5.1 Notices and SBOM in `build-app.sh` (added 2026-10-06)

Written on the Windows host; `build-app.sh` was not run there. It no longer calls `prepare-renderer.sh` or `prepare-rust-licenses.py` (both removed). It now runs `python3 scripts/release-inventory.py verify-renderer` and `all --target aarch64-apple-darwin --cargo "$cargo_bin" --out .build/release/aarch64-apple-darwin`, then copies `RUST_NOTICES.txt` to the same bundle path as before and adds `third-party-notices.txt` and `sbom.cdx.json` under `Resources/THIRD_PARTY_NOTICES/`.
- Before the build: `cargo fetch --locked` (the step reads the locked crates' `.crate` archives from `~/.cargo/registry/cache`; it never needs an extracted source cache). `cargo metadata --offline` also needs the registry index that `cargo fetch` caches.
- Check: `python3 scripts/test-release-inventory.py`, then `python3 scripts/release-inventory.py all --target aarch64-apple-darwin` alone (about 103 registry crates plus 3 first-party, no npm, WKWebView listed as external, eight UniFFI MPL-2.0 packages) before the full build. Expected Windows-side numbers are in the T5.1 status note.
- After `build-app.sh`: the bundle holds `Contents/Resources/THIRD_PARTY_NOTICES/rust/RUST_NOTICES.txt`, `third-party-notices.txt` and `sbom.cdx.json`; `.build/release/aarch64-apple-darwin/` holds `inventory.json` too. Confirm the macOS bundle contains no `peer-spec-desktop` entry in the SBOM (the native app ships `peer-spec-ffi` and `peer-spec-probe`); if a macOS desktop package ships later, change its `[[release-target]]` in `supply-chain/policy.toml`.
- Tick the macOS box of T5.1 when both pass.

## 11. 2026-10-06: Diagnostics export and the application log (T5.6)

Written on the Windows host; nothing here was built or run on macOS (`cargo check -p peer-spec-core -p peer-spec-ffi --target aarch64-apple-darwin` passes).

**New FFI surface (additive; regenerate the bindings with `build-app.sh`)**
- `Workbench.exportDiagnostics(host: HostDiagnosticFacts)` returns `DiagnosticsExport { path, fileName, sizeBytes, generatedAt }`; `HostDiagnosticFacts` has `applicationVersion`, `interface`, `webEngine` (use `WebKit`) and `rendererSandbox` (the system WebKit sandbox; free text). `Workbench.diagnosticsExportPath(path:)` returns the path to reveal (`NSWorkspace.activateFileViewerSelecting`) and refuses any file that is not a bundle the core wrote. A Swift Settings page can offer the same Export diagnostics... button; the bundle is `<data directory>/diagnostics/peer-spec-diagnostics-<UTC>.json`.
- Free function `recordApplicationEvent(level:component:message:)` (`LogLevel.warning` / `.error`): the Swift app should send its own non-fatal failures there instead of `print` or `NSLog`, with codes and error kinds only, never document or discussion text.

**Effects of the `eprintln!` replacement (core, inherited by Swift)**
- The core's runtime warnings (provider teardown detached, stop request unreadable, provider workers detached at drop, source-operation recovery notes, unreviewed SQLite build in debug builds, shutdown checkpoint) are now also written to `<data directory>/logs/peer-spec.log` (1 MiB, one previous file, redacted). Standard error still gets each one as `Peer Spec (<component>): <message>`; the wording changed slightly (no `Warning:` prefix), so any native check that matched the old stderr text needs the new text. The log folder is created on first use, owner-only; a data directory without it is normal.
- **Checks on the Mac:** `./scripts/test-core.sh -p peer-spec-core diagnostics` (log redaction and rotation, bundle contents and the absence of seeded specification, discussion and prompt text), then `build-app.sh` to regenerate the bindings.

## 12. T4.3 Repository mutations (added 2026-10-06)

Written on the Windows host; no core or FFI change, nothing was built on macOS.

- **Progress (T1.27):** the desktop dialog shows Git's phase and percentage for fetch and branch switch from `ChangeKind.operationProgressed(operationId:progress:)`, matching the operation id it passed. `RepositoryBrowserSheet` only shows an indeterminate spinner; adopting the notice (a determinate bar and the phase text next to Cancel) is the same item as the T1.27 case that Swift currently ignores.
- **Parity notes (desktop vs native):** a stopped fetch, switch or create comes back as `git_interrupted` with the leftover-lock text; the desktop shows it as the failure it is (native `WorkbenchErrorPresentation` does the same). The desktop does not yet freeze drafts and readers across a switch or deletion (`RepositoryWorkspace.switchBranch` / `deleteWorktree`), and its source-branch control is a pop-up, not the searchable popover.
- **Check on the Mac:** none needed for this task; `scripts/test-native-repositories.sh` still covers the native flows.

## 13. 2026-10-06: Host-owned scrolling in the content frame (T2.4, inline card wobble)

Written on the Windows host; nothing here was built or run on macOS.

- **Shared renderer change (`renderer/renderer.js`, `renderer/host-bridge.js`):** the renderer routes every scroll it makes (restoring a saved or refreshed position, `peerSpecRevealAnchor`, `peerSpecFocusDiscussion` with reveal, selection-edge scrolling) through an optional `peerSpecHost.viewport` (`offset()`, `height()`, `scrollTo(x, y)`), and skips its `100vh` discussion padding when one is given. `hosts/webkit.js` supplies none, so the native reader takes the same window-scrolling paths as before (`scrollIntoView` for reveals, `window.scrollTo` for restores, the same edge arithmetic). Run `build-app.sh`, then `test-native-reader.sh`, `test-native-reader-rail.sh` and `scripts/test-diagram-zoom.sh`, and the renderer callback driver (`RendererCallbackDriver.swift`, selection scrolling and focused-marker placement) to confirm nothing changed.
- **Protocol (`protocol.json`):** added `documentHeight` (frame to host) and `setReaderViewport` (host to frame), both used by the Tauri shim only; removed the Tauri-only `scrollPosition`. The Swift app registers neither and is unaffected.
- **Behaviour Swift may compare against:** the Tauri reader keeps the inline card locked to its block by scrolling frame and card in one container. The native app's card follows `focusedDiscussionPlacement` reports from WebKit (`ReaderDiscussionOverlay`), as before; if it shows the same lag under fast scrolling, the equivalent fix is to let the enclosing `NSScrollView` own scrolling (`ReaderVerticalScrollOwner.enclosingScrollView` already exists for transcripts) with the overlay as a sibling of the web view in its document view. Not needed unless observed.
- **Tauri on macOS (section 5):** open a specification, open an inline discussion and scroll with the trackpad (momentum), the keyboard (with focus in the document: arrows, Page Up/Down, Space, Home, End) and the scroll bar; the card should not move against its block. Also check reading-position restore across documents, Show in document, find, zoom and a tall diagram's controls.
## 14. 2026-10-06: Queue simplification (T4.5, D41)

Written on the Windows host; nothing here was built or run on macOS. The core changes apply to the Swift app too (they are core rules); the desktop-only interface choices (two mode names, no Single worker, no reorder, Run now or prerequisite picker) do not bind the Swift app.

**Behaviour the Swift app inherits from the core**
- **Remove** (`cancelQueuedEdit`) now marks the request `skipped` with the diagnostic "Removed before it started" (was `cancelled`), and nothing pauses. A stopped or Quit-interrupted request (`cancelled`) no longer holds or pauses the queue; the next request starts. `QueueBlockerKind.needsAttention` therefore never lists a `cancelled` job: drop the "A cancelled request blocks the queue" wording in `EditingActivity.swift` (`blockedQueueDescription`) and consider labelling `cancelled` "Stopped".
- A head whose prerequisite ended without a result is marked `failed` ("The request it requires ended without a saved result.") and pauses the queue with a `needsAttention` blocker, so **Skip and resume** and the new Retry apply (the old "A required predecessor result is not fulfilled" pause without an action is gone). A prerequisite that is still unsettled (for example a bypassed request in review) makes the dependent wait without pausing.
- An unavailable specification, a closed project or a source reservation no longer pauses the queue with the error text; the head waits. A deleted discussion's waiting request is withdrawn (`skipped`).
- A request that fails to start (other than capacity) is `failed` with the error as its diagnostic and the queue pauses with `requestFailed` (it used to pause with the error text as `reason`).
- Restart and shutdown pause only a queue that is running, so a failure or a Pause keeps its reason across a relaunch. The existing pause texts are unchanged; `reason` may now also read "A request failed", "A request's result was rejected", "A request needs clarification" or "A request needs source recovery".
- **Resume** clears the session's `QueueActivation` recovery blocker for that specification and publishes `recoveryChanged`, so "The editing queue could not be restored" disappears.

**New FFI surface (additive; regenerate the bindings with `build-app.sh`)**
- `QueuePauseReason` enum (`user`, `restart`, `restoreFailed`, `requestFailed`, `resultRejected`, `needsClarification`, `recoveryRequired`, `needsResubmission`, `dispatchFailed`); `EditingActivity.pauseReason: QueuePauseReason?` and `EditingActivity.needsAttention: Bool` (a request needs attention, or the queue is paused for a reason other than Pause).
- `EditingJob.canRevise`, `EditingJob.canRetry`, `EditingJob.prerequisiteChoices: [String]`.
- `Workbench.retryEditingJob(jobId:version:newId:) -> EditingActivity`: runs an ended request (`canRetry`) again with the same input at the same queue position, and resumes the queue when nothing else holds it and it was not paused by Pause.
- No Swift `switch` breaks: the enum is new, the records only gained fields, and the app constructs none of these records (checked by search, not compiled).

**Follow-through to adopt (Swift)**
- Use `job.canRevise` and `job.prerequisiteChoices` instead of the local revisable-state list and prerequisite derivation in `EditingActivity.swift`; offer **Retry** where `job.canRetry`.
- Word the pause from `pauseReason` (and `blocker`) rather than `reason`, and use `activity.needsAttention` for the toolbar warning so a paused queue stays visible.

**Check on the Mac**
`./scripts/test-core.sh -p peer-spec-core agent::scheduling` and `./scripts/test-core.sh -p peer-spec-core recovery`, then `build-app.sh` and `scripts/test-native-proposals.sh --sequential-run-now-only` (Run now and the blocked-queue bar; any expectation that a removed request blocks the queue no longer holds).

## 15. 2026-10-06: Large documents in the shared renderer (desktop/DESIGN.md item 59)

Written on the Windows host; measured in headless Chrome only, nothing built or run on macOS. The changes are in the shared renderer (`renderer/renderer.js`, `renderer/diagram-viewport.js`), so the native reader gets them too. They keep its behaviour (same DOM, same positions, same messages) and only remove repeated work:

- **Span lookups are indexed.** `sourceElementForSpan` used a document-wide `querySelectorAll` per call; positioning the start controls called it once per block on every layout change, which is quadratic (a 2 MB specification with the start controls on took 134 s per layout change in Chrome). It now uses an index rebuilt after the document's content changes, and validated on every hit.
- **Gutter controls are positioned with batched reads and writes** (one or two layouts instead of one or two per block), and inserted with one fragment.
- **Diagram viewports are sized together** (`peerSpecDiagramViewports.installAll`): one layout for all a document's diagrams instead of one per diagram.
- **Rendered diagrams are cached** (64 entries, by appearance and definition, document renders only): a refresh or a return to a document copies the SVG instead of running Mermaid. `RendererCallbackDriver.swift` (the refresh test around line 960 that gates `mermaid.render`) renders the same definition twice, so its second render now takes the copy and never reaches the gate; it still passes by its checks as written (the swap happens a microtask later, after its scroll), but it no longer exercises waiting for Mermaid. Change the second diagram's definition (for example `A-->C`) to keep that coverage.

**Check on the Mac:** `build-app.sh`, then `test-native-reader.sh`, `test-native-reader-rail.sh`, `scripts/test-diagram-zoom.sh` and the renderer callback driver. On screen: open a long specification, hover and use the gutter start control and a discussion marker on the same block (the control moves below the marker), resize the window, zoom a diagram, switch appearance, and refresh a document with diagrams (diagrams appear at once, the reading position holds).

## 16. 2026-10-06: Discussion rows that explain themselves, and Needs attention (T3.1)

Written on the Windows host; `cargo check -p peer-spec-ffi --target aarch64-apple-darwin` passed, nothing was built or run on macOS. The Swift app need not show any of this yet.

**New FFI surface (additive; regenerate the bindings with `build-app.sh`)**
- `DiscussionSummary.lastActivityAt: String?` (UTC ISO 8601 first-commit time of the newest message; nil without a message), `DiscussionSummary.preview: DiscussionPreview?` (`author: MessageActor`, `text`: one line, at most 120 characters plus `…`, Markdown as written) and `DiscussionSummary.attention: DiscussionAttention?` (`question`, `review`, `runFailed`, `queuePaused`, most urgent first; derived by the core).
- `ChangeKind.discussionAttentionChanged(specificationId:)`: what discussions of a specification need changed without a discussion change (a run, question, proposal or queued request); re-read that specification's discussion lists. `WorkbenchChanges.swift` gained an empty `case` for it so the `switch` stays exhaustive (not compiled).
- The core's `DiscussionFilter::NeedsAttention` is not in `DiscussionListFilter` yet, so the navigator's `switch`es are untouched.

**Follow-through to adopt (Swift)**
- Show `attention` on `DiscussionRow` (it currently derives activity from `AgentRunPresentation` and `EditingActivityPresentation` per row; the core value can replace the per-row run observation for this purpose), and a relative time and preview if the native list wants them.
- Add `.needsAttention` to `DiscussionListFilter` (FFI) and to `navigatorChoices`, `title` and `ConversationWorkspace.isComposerEntry` (a composer never needs attention), and reload the list on `discussionAttentionChanged`.

**Check on the Mac**
`./scripts/test-core.sh -p peer-spec-core conversations::summaries`, then `build-app.sh` (the Swift `case` above) and `scripts/test-native-conversations.sh` if the list is adopted.

## 17. 2026-10-06: Follow-ups, "send after this turn" (D42)

Written on the Windows host; nothing here was built or run on macOS.

**Behaviour the Swift app inherits from the core**
- Schema 13: a store opened by this build cannot be opened by an older one. The upgrade only adds the follow-up tables.
- The core settles follow-ups when a run's worker finishes. The Swift app creates none, so nothing changes for it unless another interface (the desktop app on the same data directory) queued some; those are delivered or held by the core whichever app runs the turn.
- A finished worker that only settles follow-ups no longer counts against the four provider slots or as the discussion's active turn in admission (`WorkerPhase`), so a send right after a turn ends is no longer refused with "already has an active agent turn" while the worker winds down.

**New FFI surface**
- `ChangeKind.followUpsChanged(conversationId:version:)`. `WorkbenchChanges.swift` ignores it (a `case` was added so the `switch` stays exhaustive; not compiled here).
- The follow-up commands are not forwarded by `peer-spec-ffi` yet.

**Follow-through to adopt (Swift)**
- Forward `queueFollowUp(request:)`, `listFollowUps(conversationId:)`, `editFollowUp(followUpId:expectedVersion:draftId:expectedDraftRevision:)`, `removeFollowUp(followUpId:expectedVersion:)` and `sendFollowUpNow(followUpId:expectedVersion:)` with the `FollowUp`, `FollowUpList`, `FollowUpMode`, `FollowUpState`, `FollowUpHoldReason`, `FollowUpRequest`, `FollowUpReceipt` and `FollowUpDelivery` records.
- In the composer, while the discussion's own turn runs: Return queues (`queueFollowUp`), ⌘Return steers with `allowNewTurn: true`; show follow-ups as rows above the text view (Edit, Steer now or Send now, Remove, a Held badge with the reason), Up in the empty text view edits the newest, Escape in the empty text view stops the turn; observe `followUpsChanged`.

**Check on the Mac**
`./scripts/test-core.sh -p peer-spec-core follow_ups` and `./scripts/test-core.sh -p peer-spec-core storage`, then `build-app.sh` (the Swift `switch` over `ChangeKind`).

## 18. 2026-10-08: One discussion list, line locations and Home (T3.1)

Written on the Windows host; `cargo check -p peer-spec-ffi` passed (Windows target), nothing was built or run on macOS. The Swift app compiles unchanged: its FFI keeps `DiscussionScope`.

**Core changes the Swift app inherits**
- `Workbench::discussion_summaries` and `resolve_discussions` take `Option<DiscussionScope>` (`Some(Global)`, `Some(Inline)`, or `None` for both). The FFI keeps its own `DiscussionScope` enum and maps it with `Some(scope.into())`, so the native toggle behaves as before and its public signatures stay unchanged. `None` lists global and inline discussions in one order with the same filters and cursors, and resolves both scopes in one transaction; the desktop wire value is `DiscussionScope | null`.
- `AnchorAttachment::lines()` returns `SourceLines { first, last }` (1-based, inclusive; a selection ending with its line break stays on its line). Not mapped to the FFI yet.

**Follow-through to adopt (Swift)**
- One list: forward an optional FFI scope (`nil` for both); drop the Global/Inline segmented control in `DiscussionNavigator`; show the kind as the row icon and, for an inline row, "file · Lines a–b" from a mapped `lines`; selecting a located inline discussion reveals it in the reader with its overlay instead of opening the thread; Resolve all with `nil`.
- Home: when no specification is selected, show a composer with a specification pop-up (default: the last viewed specification) that posts a new global discussion through the usual submission and opens it, and a New specification button for the existing sheet. The cross-specification "Needs attention" list waits for a core query (SPEC-014).

**Check on the Mac**
`./scripts/test-core.sh -p peer-spec-core conversations::summaries` and `./scripts/test-core.sh -p peer-spec-core --test conversations --test discussion_rules`, then `build-app.sh` (FFI regeneration) and `scripts/test-native-conversations.sh` once the list is adopted.

## 19. 2026-10-08: Open documents in multiple windows (T2.7–T2.9)

Written on Windows; nothing built or run on macOS. No persistence or existing FFI shape changed.

- **Core:** `set_open_documents_for_view(view_id, documents)` retains each view's displayed saved
  revisions independently. An empty list releases that view. The combined registrations are
  bounded to 64; duplicate paths within one view are refused. The existing `set_open_documents`
  remains the native app's default view. A scan publishes at most one DocumentChanged per file,
  even when several windows display it, and advances only the registrations it compared.
- **Swift adoption:** forward the additive method through FFI when native windows register their
  own documents. Keep a stable view id, update the displayed revision on load/navigation, and
  release it on close. A shown inline discussion registers its attached source file too; avoid
  replacing the reader's registration. The desktop automatically reloads changed saved bytes
  while preserving reading position; Swift may retain its Reload decision or adopt that UX.
- **Verify:** `./scripts/test-core.sh -p peer-spec-core watch::tests`, then `build-app.sh` after
  forwarding, `scripts/test-native-reader.sh` and `scripts/test-native-reader-rail.sh`. Open the
  same source in a reader and detached discussion, edit it externally, navigate and close each
  independently; check notices, attachments and reading positions.

## 20. 2026-10-08: External opening of inventory documents (T2.9)

Written on Windows; nothing built or run on macOS. Additive core method, no FFI change yet.

- **Core:** `resolve_document_reference(specification_id, relative_path, cancellation)` checks
  the recorded specification identity, inventory membership, links and exclusions. T1.26's
  existing launcher list determines RevealOnly even for specification source. Other text must
  pass the existing bounded UTF-8/binary checks; no cited line is required, so empty files work.
  Supported images need no text read. OpenInEditor uses line 1; the core never launches anything.
- **Swift adoption:** forward the method through FFI and use its result in the selected-file
  external-open control; OpenInEditor goes to ExternalEditor, RevealOnly only to Finder. This
  brings the toolbar under the same core policy as citations. The desktop uses the system
  association without a line argument; editor preferences remain separate work.
- **Verify:** `./scripts/test-core.sh -p peer-spec-core --test references`, then `build-app.sh`
  after forwarding. Check empty text, images, a Python/command launcher, missing files, symlinks
  and excluded paths. A launcher must never execute from the toolbar.

## 21. 2026-10-08: Shared diagram appearance and canvas (T2.9)

Written on Windows; renderer behavior tested under happy-dom only, not checked on screen.

- **Shared renderer:** explicit `data-appearance` takes precedence over the media query. The
  existing Tauri `setPresentation` calls `peerSpecRefreshAppearance`; SVGs are re-rendered for
  the new theme without replacing their viewports or pan/zoom transforms. WebKit keeps its
  media-query path. Shared root/body canvas uses white / `#1e1e1e`; native message surfaces keep
  their transparent overrides. No protocol messages changed and `protocol.json` is untouched.
- **Swift adoption:** no new message handler. Copy the renderer through `build-app.sh`; check
  both system and app-selected appearance. If Swift sets an explicit renderer appearance, call
  `peerSpecRefreshAppearance` after it, matching the Tauri shim.
- **Verify:** `scripts/test-native-reader.sh`, `scripts/test-native-reader-rail.sh` and
  `scripts/test-diagram-zoom.sh`. Change appearance with a zoomed/panned diagram, during a slow
  render, in a transcript, and with an inline card open. Verify theme, canvas, viewport and scroll.

## 22. 2026-10-08: Cloud placeholders and the cloud-folder warning (T1.12)

Written on Windows; nothing built or run on macOS. The Windows platform module and the shared
domain code are done; macOS still reports every entry as local.

- **Core, macOS platform module:** `unix::fs::DirectoryEntries::next_entry` returns
  `Residency::Local` for every entry. Implement the design §4.3 macOS row in
  `platform/macos/`: set the process I/O policy `IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES` to
  `IOPOL_MATERIALIZE_DATALESS_FILES_OFF` once at workbench start (document the `unsafe`
  contract), classify an entry as `Residency::OnlineOnly` when `SF_DATALESS` is set in its
  `st_flags` (an `fstatat` with `AT_SYMLINK_NOFOLLOW` relative to the held directory, no data
  open), and in `open_child` check `fstat` `st_flags` on the opened descriptor before returning it
  (`OpenRefusal::OnlineOnly`). A dataless read that still fails under the policy (check the errno it
  returns) must map to the same refusal. The domain (`files`, `reader`, `WorkbenchError::Unavailable` with the
  guidance) needs no change; `fixtures::make_online_only` returns `false` on Unix and can stay so.
- **Swift adoption:** `ProjectRow.cloud_synced` and `SpecificationRow.cloud_synced` (`Option<bool>`,
  additive) are not forwarded by the FFI yet. Add them to the UniFFI records in
  `crates/peer-spec-ffi/src/lib.rs` and show a small warning glyph with the tooltip "This folder is
  synced by OneDrive or another cloud service. Files that are online only are not read; Git and
  agent commands are not blocked." on project rows and standalone specification rows (macOS rule:
  `~/Library/CloudStorage` and `~/Library/Mobile Documents`, the same rule as the data-directory
  refusal). Online-only inventory entries arrive as the existing per-entry warnings.
- **Verify:** `./scripts/test-core.sh -p peer-spec-core files:: reader:: platform:: catalog`, then
  a macOS P6: in an iCloud Drive or File Provider folder, evict a file (`brctl evict`), confirm
  the inventory lists it as online only, a read is refused, and `SF_DATALESS` is still set
  afterwards (`ls -lO`). Record it as `evidence/proof-p6-macos.md`.

## 23. 2026-10-08: Home start page, waiting count and reopening the last specification (T3.1, SPEC-014)

Written on the Windows host; nothing was built or run on macOS. The Swift app compiles unchanged: no core or FFI contract changed, and Home is a new surface the Swift app does not have.

**What the Swift app must adopt (desktop/DESIGN.md item 65)**
- Home: while no specification is selected, show a calm start page instead of an empty reader: the title, New specification… (the existing sheet) and **Waiting for you**. There is no composer on Home: a specification-wide discussion is started inside a selected specification. The strip lists up to five open discussions that need the person across the catalog (rows: kind, title, attention badge or unread dot, specification name, relative time), **Show all N** expands it in place, and it is absent when nothing waits. Selecting a row opens the discussion in its specification (a block discussion at its passage).
- Sidebar: a Home row above the Projects header, selected while no specification is selected, with the waiting count and the tooltip "Waiting for you"; choosing it clears the selection.
- Launch: reopen the specification last selected in the window if the catalog still lists it and it is available, else show Home. Store the id as a view preference of the window, not in the core.
- Core: the waiting list is `Workbench::waiting_discussions(limit)` (open discussions with attention or unread messages across the open catalog, attention first, plus `total_count`). It is not forwarded by the FFI yet; map it (read lane, no source reads) and subscribe to the same change notices as the discussion lists. A paged core inbox is being built to replace it; adopt that instead once it lands.

**Check on the Mac**
`./scripts/test-core.sh -p peer-spec-core conversations::summaries`, then `build-app.sh` once the FFI maps the waiting query, and the native conversations suite for the Home row and strip.

## 24. 2026-10-08: Command palette

Deliberate deviation: the desktop app gained a command palette (`desktop/src/features/palette/`,
`desktop/design/ux-ideas-2026-10-08.md` idea 1); the Swift app has none and needs an equivalent.
The behavior to match:

- **Chord:** Cmd+K opens it (Ctrl+K on Windows and Linux); the keymap command is `open_palette`
  in `appCommands.ts`. It is not in `menu.rs` yet; the Swift equivalent belongs in the View menu
  with the same chord. Nothing else binds Cmd+K in the Swift app or the composer.
- **Sources:** the keymap commands that a visible control handles now (never Quit), the catalog's
  specifications (title, with the project as the secondary text, unavailable ones marked), and the
  shown specification's discussions (title; resolved ones marked). It reads state the window already
  holds and starts no scan, agent or network access.
- **Matching:** every space-separated word must match; accents and case are ignored. A word ranks an
  exact label, then a label prefix, then the start of a later word, then any substring, then letters
  in order within three times the word's length; the secondary text counts at 40 percent. Ties:
  shorter label, then source order. The group with the best match is listed first; a blank field
  lists 5 commands, 6 specifications and 4 discussions, then at most 8, 8 and 6 for a query.
- **Behavior:** a compact modal near the top; Up and Down wrap, Return runs or opens, Escape or a
  click outside closes, focus returns to the previous control, and a chosen command runs after the
  palette has closed. Use a native search/overlay style, announce the result count, and respect
  Reduce Motion.
- **Not done:** recent items, headings of the shown document (needs the outline of idea 2) and
  secondary actions (open in a new window, reveal).
- **Verify:** `desktop/` `npx vitest run src/features/palette src/app/appCommands.test.ts`; on Swift,
  a native check that Cmd+K opens the palette, filters, runs and restores focus.

## 25. 2026-10-08: Title bar file strip and View menu (experience direction D, increment 1)

Written on Windows; typechecked, linted and unit-tested under happy-dom, not seen on screen (the
`toolbar`, `home` and `reader` e2e scenarios were updated, not run). Deliberate deviation: DESIGN.md
improvement 66. Core and FFI are unchanged. The Swift app needs an equivalent of the following.

- **Title bar:** replace the breadcrumb (`repository > specification > document`) by the selected
  specification's title as one plain label (its folder as the tooltip) and a **file strip** of the
  specification's documents. Source: the document list the sidebar already reads
  (`Workbench.listDocuments`, core inventory order, today alphabetical by relative path). Each
  Markdown file is a tab labelled by its file stem in sentence case without the extension
  (`requirements.md` is "Requirements", `open-questions.md` is "Open questions"; a stem of four or
  more capitals is lowered, `README` is "Readme", shorter acronyms stay); the relative path is the
  tooltip. Markdown files in a subfolder are one menu tab named after the folder (`adrs` is spelled
  "ADRs", other folders in sentence case), its menu listing the files by their path below the
  folder. Files that are not Markdown are in a trailing "More" menu by file name. A tab that would
  not fit collapses into More from the end (measure; never truncate a label). The shown file is
  selected (a segmented/tab control, with the tab-list accessibility traits).
- **Keyboard:** Control+Tab and Control+Shift+Tab (the Control key, not Command, which is the system
  app switcher) select the next and previous file in the strip's order, wrapping. Add them to the
  View menu as "Next file" and "Previous file".
- **View menu:** one `ellipsis` toolbar button, tooltip "View", replacing the zoom group and the
  Open split button: the current zoom value, Zoom out, Zoom in and Actual size (the menu stays open
  while stepping; shortcuts shown), then Open in editor and Reveal in Finder. Drawn only while a
  document is shown, with Read | Source. Remove any disabled placeholder tool (the Outline button
  stays out until it works).
- **Home:** with no specification selected the toolbar shows only the app name and the panel tools
  (and, on Windows, the caption buttons); no document tools.
- **Not changed:** the sidebar still lists the files (they leave with the discussions-in-navigator
  increment); Read | Source stays where it is.
- **Verify:** `desktop/` `npx vitest run src/app/fileStripModel.test.ts src/app/FileStrip.test.ts
  src/app/ViewMenu.test.ts src/app/appCommands.test.ts`; on Swift, a native check at the default
  window size that the full title and every tab label show without truncation, a narrow window
  collapses the last tabs into More, and Control+Tab moves between files.

**Amendment 2026-10-08 (same day, after review): the file strip is a document switcher.** A tab per
Markdown file assumed every specification has Requirements, Design and Tasks; specifications come
from other skills and formats with many files, and the alphabetical tabs plus "More" showed an
arbitrary subset. The Swift app should instead offer, after the title: quick tabs for those of
top-level `requirements.md`, `design.md` and `tasks.md` that exist (in that order, labelled
"Requirements", "Design", "Tasks"; a presentation default, nothing assumed when absent); then one
pop-up button listing every document of the inventory, as the real file names, grouped as top-level
Markdown (conventional ones first), one labelled section per folder, and "Other files", the shown one
checked and named on the button when no quick tab shows it (relative path inside a folder, full path as
the tooltip), with a filter field above eight documents. No stem prettifying, no overflow collapsing.
The trailing Discussions tab, Control+Tab (now in the pop-up's order) and the View menu are unchanged.
Verify: `npx vitest run src/app/fileStripModel.test.ts src/app/FileStrip.test.ts
src/components/MenuButton.test.ts`.

## 26. 2026-10-08: Cloud restrictions removed (D43)

Written on Windows; nothing built or run on macOS. Supersedes §22.

- **Core:** cloud-synced folders are ordinary folders on every OS. `StoreRefusal::CloudProviderRoot`
  is removed from the core and from the UniFFI enum in `crates/peer-spec-ffi/src/lib.rs`, so a data
  directory in iCloud Drive, `~/Library/CloudStorage` or `~/Library/Mobile Documents` is accepted.
  `platform::is_cloud_synced`, `OpenRefusal::OnlineOnly`, `platform::Residency` and
  `ListedEntry` are gone; `unix::fs::DirectoryEntries::next_name` is public again. The §22
  macOS work (`IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES`, `SF_DATALESS`, macOS P6) is dropped:
  a dataless file is materialized by macOS when the core reads it.
- **Swift adoption:** remove the `.cloudProviderRoot` cases from
  `macOS/PeerSpecApp/Features/Projects/StoreRefusalView.swift` (title, explanation, path and the
  retry and Start fresh switches); the regenerated bindings no longer have the case, so the app
  does not compile until it is removed. `ProjectRow.cloud_synced` and
  `SpecificationRow.cloud_synced` no longer exist; do not add the §22 warning glyph.
- **Verify:** `./scripts/test-core.sh -p peer-spec-core data_directory files:: reader:: catalog`,
  then `build-app.sh` and `scripts/test-native-storage.sh`. Open a specification in an iCloud
  Drive folder with an evicted file (`brctl evict`): it is listed and opens after download.

## 27. 2026-10-08: Core discussion inbox groups (SPEC-014 REQ-077, REQ-078.1)

Written on Windows; scoped core tests, 43 host library tests (including binding regeneration),
the FFI compile check, TypeScript typecheck/lint and 26 tests in the three changed interface test
files passed. No native app or desktop window was started. Swift adoption is deferred.

- **Core:** `DiscussionSummary.group: Option<DiscussionGroup>` derives exactly one open group:
  NeedsInput, ReadyForReview, Working, Unread, Recent. Resolved/deleted discussions have none.
  Attention keeps its existing precedence and explains the cause; grouping checks needs-input
  causes before review. Working follows durable active runs, queued/running editing jobs and
  waiting (not held) follow-ups. No time-based inference or stored group field.
- **Inbox:** `Workbench::discussion_inbox(project_id: Option<&str>, filter:
  DiscussionInboxFilter, cursor: Option<&DiscussionInboxCursor>) -> Result<DiscussionInboxPage,
  WorkbenchError>` returns rows and all open-group counts in one SQLite statement/snapshot over
  published catalog membership, including unavailable and standalone specifications. Open is the
  default; Resolved rows have no group. Order is group rank, newest message activity, then newest
  creation. The opaque versioned cursor rejects another filter/project. Rows carry optional
  project/specification identities and titles; no project discussions or unposted drafts are built.
  `waiting_for_you_count` is derived in the core as `counts.needs_input + counts.ready_for_review`.
- **Store:** schema 13 → 14 adds `editing_jobs(specification_id,conversation_id,state)` and
  `editing_jobs(reconciliation_run_id)` indexes transactionally, on existing stores and after
  baseline creation. No existing row or evidence is rewritten. The 301-discussion/300-job plan
  had correlated full job scans without these indexes; focused plan and upgrade/rollback tests
  cover them. Older builds refuse the upgraded store; no downgrade is provided.
- **FFI:** map `DiscussionSummary.group` and replace `discussionAttentionChanged` with
  `discussionGroupChanged(projectId: String?, specificationId: String?)`. It invalidates inbox
  rows/counts and destination lists when either group or attention changes, including run,
  question, review, editing job, follow-up and discussion read/resolution commits. Regenerate
  bindings with `build-app.sh`; the Swift switch must adopt the new case before it compiles.
- **Swift adoption:** use the core group on list rows rather than local run/queue classification;
  forward the inbox filter/cursor/row/count/page types and method through UniFFI when building
  Home and the bell. Re-read those and affected specification lists on the generalized notice.
  Standalone rows have no project; optional specification anticipates later project discussions.
- **Verify on the Mac:** `./scripts/test-core.sh -p peer-spec-core conversations::summaries`,
  `./scripts/test-core.sh -p peer-spec-core conversations::inbox`,
  `./scripts/test-core.sh -p peer-spec-core change_feed` and
  `./scripts/test-core.sh -p peer-spec-core wire` and
  `./scripts/test-core.sh -p peer-spec-core storage::tests`, then `CARGO_BIN="$(command -v cargo)"
  ./scripts/build-app.sh` after the Swift switch update, and
  `scripts/test-native-conversations.sh` after adopting the list. Check group moves without a
  manual refresh, cursor paging, project closure, resolution and Waiting for you counts.

## 28. 2026-10-08: Document and Discussions views instead of the per-file rail (SPEC-014 T2.2, increment 1)

Written on Windows; typechecked, linted and unit-tested under happy-dom, not seen on screen (the
`discussions` e2e scenario was rewritten for the acceptance checks, not run). Deliberate deviation:
DESIGN.md improvement 67, from `desktop/design/discussions-layout-2026-10-08.md` (Option 1). Core
and FFI are unchanged: the view uses `discussion_summaries` with the `NeedsAttention`, `Open` and
`Resolved` filters and both scopes. The Swift app keeps its rail until it adopts this (SPEC-014 D4);
when it does:

- **Replace the rail** (`ReaderDiscussionRail.swift`: the floating or docked list of the *shown
  file's* discussions beside the text) with two views of a selected specification in the detail
  column: **Document** (the reader at full width, block markers and the inline overlay) and
  **Discussions** (replaces the reader: one list of every discussion of the specification, block
  and specification-wide, every file, beside one thread). Switch with a trailing **Discussions**
  item after the file strip of §25 (with a count of the `NeedsAttention` rows) and ⇧⌘D; each
  specification keeps the view it was left in, and both views keep their state (reading position,
  selection, list scroll) while the other is shown. Read | Source and the View menu belong to
  Document. The navigator never collapses for discussions; below 760 pt of detail width the view
  is one column (list, then thread with Back).
- **List:** a start field "Start a discussion about this specification…" at the top (the only place
  a specification-wide discussion starts, D8), then **Needs you**, **Open** (unposted composers,
  then `Open` minus the ids already listed) and **Resolved** behind a Show pop-up ("Open", "Open
  and resolved"); rows as today's list rows. Select the first row when nothing is selected; ↑/↓
  select without moving the document, Return moves to the composer.
- **Thread:** a block discussion's thread starts with the quoted `selected_source` (three lines,
  then a fade), its location and **Show in document** (⌥Return), which switches to Document,
  scrolls to the block and opens its overlay. The overlay's action to the list is named **Open in
  Discussions**. A reply streams in place and never switches views or takes focus.
- **Keep the scroll-bar marks.** `ReaderScrollOverview.swift` and the overview of verified passage
  extents beside the scroller (`ReaderDiscussionOverview`) stay in Document: they are the "where
  are people talking" signal for SPEC-009. The desktop app adds the same track in increment 2 from
  the renderer's `scrollOverview.markers`; when the rail goes, keep the track and its click (scroll
  to the block, open the overlay).
- **Entries:** the bell, Activity and Home's "Waiting for you" open the Discussions view with the
  discussion selected; a located block discussion from Home still opens at its overlay in Document.
- **Verify:** `desktop/` `npx vitest run src/features/discussions src/app/FileStrip.test.ts`; on
  Swift, a native check at 1200 x 800 that Discussions fills the detail column with the navigator
  visible, ⇧⌘D twice returns to the same reading position, and Show in document opens the overlay.

## 29. 2026-10-08: Suggestions in the document and the review bar (T4.1)

The desktop now uses the core's `InlinePlacement` and the shared renderer's slots, as Swift does.
It adds a specification-wide review bar and replaces expanded thread diffs with publication records.
Swift should adopt:

- **Review bar:** pinned above the reader while the specification has outstanding suggestions;
  counts from the core preview blocks, grouped by inventory file. Accept all names the changes and
  files in its scope; Reject all names the specification's outstanding suggestions. Both use exact
  displayed evidence, stop on a refusal and leave the error visible. Unplaceable passages keep
  “Review exact source”; Source hides slots and offers “Show in Read”.
- **Previous/Next:** core span order within document inventory order, opening another document
  through existing navigation. Brackets step while focus is in the host reader, excluding text
  fields. Swift can handle the chord natively; the desktop's sandboxed frame cannot forward it
  under today's protocol. No automatic navigation follows arrivals or refused decisions.
- **Thread record:** “Suggested 4 changes in 2 files · Show in document”, scrolling to the first
  slot even when the document first needs opening; “Review exact source” retains full review.
  In discussion on a slot opens and focuses that record. Detached desktop threads retain exact
  review; opening a document in another window needs a future navigation contract.
- **Position and actions:** slot insertion/removal uses the shared renderer's existing live-refresh
  anchor. Slot controls are native host buttons at reported rectangles, at 22 px regardless of reader
  zoom. Core availability chooses block acceptance or proposal acceptance. The core has no block
  rejection, so Reject is explicitly a whole-suggestion action.
- **Verify:** from `desktop/`, `npm run typecheck`, `npm run lint`,
  `npx vitest run src/features/review src/features/reader src/features/discussions`. Tests cover
  collection/change-feed refresh, revision drop, ordering, scope labels, exact evidence, stopping on
  refusal, slot wiring and insertion/removal anchoring. On Windows, typecheck and lint passed;
  the focused suite passed 20 files and 86 tests before the lint/type corrections (only failed
  checks were repeated). The e2e scenario also passed `node --check`. No app or e2e harness was run; mounted
  light/dark, resizing, focus, accessibility and reading-position checks remain required.

## 30. 2026-10-08: Outstanding proposals read, file-strip change dots and overview marks (experience direction increment 5, SPEC-014 T2.2 increment 2)

The core gained `Workbench::outstanding_proposals(specification_id) -> OutstandingProposals`
(`proposals`: current Pending or Conflicted versions in creation order, resolved discussions
included, superseded versions and deleted discussions excluded; `affected_paths`: the files they
still change, after partial block acceptance only the remaining ones; one read transaction, no
source read, no provider). The desktop uses it through the `outstanding_proposals` command; it is
not exposed through the FFI. Swift should adopt:

- **Discovery:** collect a specification's suggestions from this read instead of discussions whose
  attention is Review (expose it through `peer-spec-ffi`), so suggestions in resolved discussions
  are not missed.
- **File change dots:** wherever Swift lists the specification's files, mark those in
  `affected_paths` (folders and overflow menus too), refreshed on proposal and discussion notices.
- **Overview marks:** Swift's `ReaderScrollOverview` already draws discussion extents. Add a
  suggestion mark per placed inline slot (a distinct shape), a needs-you dot for discussions whose
  group is NeedsInput or ReadyForReview, accessible names per mark and a summary for the track.
- **Renderer:** unchanged. The desktop enables `setOverviewScrolling` with each passage's last
  span, as Swift does. Desktop fixes that touch only the desktop: inline slot ids are now built in
  the renderer's identifier alphabet (the earlier JSON ids were refused, so no slot was placed),
  and envelopes from frames that were removed after posting are ignored instead of shown as
  rejected messages.
- **Verify:** `./scripts/test-core.sh -p peer-spec-core outstanding_proposals` on macOS (not run;
  Windows ran the same tests). On Windows the `review` e2e scenario passed on screen.

## 31. 2026-10-08: Durable bell and one agent status (SPEC-014 T3, Direction C)

Written on Windows. Seen on screen only in its empty state (toolbar e2e screenshots); rows,
Stop and restart persistence not seen.
Validation results are recorded in SPEC-014 T3. No schema upgrade (schema 14 retained).

- **Core:** `DiscussionSummary.has_unread_agent_reply` is unread with the newest current
  message's author other than local-human. `Workbench::bell(limit: u32)` returns `BellPage`
  (`items: Vec<DiscussionInboxRow>`, `attention_count: u64`) in one read transaction over
  the inbox catalog membership: NeedsInput, ReadyForReview, then unread agent replies,
  each newest first, without duplicates or resolved/deleted rows. No source reads.
  `mark_discussions_read(Vec<ReadTarget>)` acknowledges observed message versions atomically;
  later messages stay unread. Unknown/deleted targets return NotFound and roll back the call.
  Changed rows publish ConversationChanged and the existing derived group notice.
- **Desktop:** the bell and Activity button, their warning dot and session-only completions
  are removed. One Agent Status item shows idle, Working (inbox count) or N need you
  (the inbox's Waiting for you count, shared with Home). Popover sections use the shared Home rows;
  working rows offer Stop on active runs and Mark replies read sends observed versions.
  Replies never navigate or focus by themselves. Reduce Motion uses a static glyph.
  The selected specification's footer and Settings offer mode and Pause / Resume;
  Edit history… opens the existing queue/history/job-detail/Options content in a dialog.
- **FFI and Swift adoption:** only the new unread flag is mapped into the FFI summary record;
  bell and bulk read are intentionally not exposed through UniFFI in T3. Regenerate the
  Swift bindings with build-app.sh; Swift can ignore the field until adopting the durable
  status. A later native increment must forward BellPage / ReadTarget and the two methods,
  replace the bell and Activity together, share row wording/counts with Home, retain the
  queue/history and paused controls, and preserve explicit navigation and Reduce Motion.
  Do not hand-edit generated Swift sources.
- **Verify on Mac:** `./scripts/test-core.sh -p peer-spec-core conversations::summaries`,
  `./scripts/test-core.sh -p peer-spec-core conversations::inbox`,
  `./scripts/test-core.sh -p peer-spec-core change_feed`,
  `./scripts/test-core.sh -p peer-spec-core wire`, then
  `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh` and
  `./scripts/test-native-conversations.sh` after native adoption. Restart with the same
  data directory: a pending proposal and an unread reply remain; rejection and read remove
  them, and a reply after the displayed version stays unread. Verify one status item,
  no automatic navigation/focus, Stop, mode/Pause/Resume, history, resized/light/dark windows
  and Reduce Motion. Desktop on-screen follow-up: `node scripts/e2e/run.mjs toolbar home`.

## 32. 2026-10-08: Project-owned discussions in the core, schema 15 (SPEC-014 T4a)

Written on Windows; focused core and host tests, the FFI tests and the interface checks passed. No
native build ran, so the Swift compile and the checks below are open.

- **Store:** schema 14 → 15 rebuilds `conversations`, `drafts` and `agent_reservations` with a
  nullable `specification_id`, a new `project_id` and a check that exactly one is set (a project
  discussion is `global`). One transaction with foreign keys off around it; rows, ordinals, rowids,
  the `conversations` high-water mark and every trigger are kept; `foreign_key_check` and
  `quick_check` run before commit. A native build from before schema 15 refuses an upgraded store as
  newer, unmodified; rebuild the app from this core.
- **FFI (DD-16):** no signature changed. `Draft`, `Conversation`, `DiscussionSummary`,
  `DiscussionPage`, `ConversationSnapshot`, both deletion previews and `ShutdownPreparation` (its
  `ShutdownDraft`s) keep `specification_id: String` and are converted with `TryFrom`: a project-owned
  value fails with `Unavailable` ("Project discussions are available in the desktop app."). Swift
  never creates one; a store shared with the desktop app may hold them, and Swift lists only
  specification-scoped data, so none should reach it. `AgentRun` and `ShutdownRun` are unchanged
  until project runs exist (T4b). Expected Swift edits: none.
- **Verify:** `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh` compiles with no Swift
  change; `./scripts/test-core.sh -p peer-spec-core storage conversations`; open a store upgraded
  by the desktop app that holds a project discussion and check that specification and block
  discussions list, open and delete as before, and that quitting with a live specification draft
  still asks.

## 33. 2026-10-08: Ask turns in project discussions (SPEC-014 T4b)

Written on Windows; focused core, host and FFI tests and the interface checks passed. No native
build ran, so the Swift compile and the checks below are open.

- **Core:** a project discussion's Ask turn runs from the repository root (Git root above the
  project folder, else the folder), requires a trusted, opened project and captures no source;
  Agent mode there is refused with `InvalidInput`. `AgentRun` has `specification_id: Option` and
  `project_id: Option` (`serde(default)`, older snapshots read unchanged); `ShutdownRun` likewise.
  `discover_skills`, `validate_skill_mentions`, `discover_refinement_skills` and
  `resolve_reference` take a `DiscussionOwner`. No schema change (still 15).
- **FFI (DD-16):** `AgentRun.specification_id` and `ShutdownRun.specification_id` are now
  `Option<String>` (`String?` in Swift); no `project_id` field was added to either record. The
  exported functions keep their specification signatures and wrap
  `DiscussionOwner::Specification` (`discover_skills`, `validate_skill_mentions`,
  `discover_refinement_skills` maps an optional specification, `resolve_reference`).
- **Swift edits:** none made. Expected to compile unchanged: `ConversationWorkspace.swift:109`
  compares `run.specificationId == session.saved.specificationId` (an optional against a
  non-optional `String`, which Swift promotes), and the test drivers'
  `AgentRun(... specificationId: "fixture" ...)` initializers pass a `String` where `String?` is
  expected. `PeerSpecLifecycle.swift` only counts `runningTurns`.
- **Verify:** `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh` compiles with no Swift
  change; `./scripts/test-core.sh -p peer-spec-core project_run_tests repository references`;
  `cargo check -p peer-spec-ffi --target aarch64-apple-darwin`; in the app, an Ask turn, a cited
  file in an answer and the `$` skill list still work in a specification discussion.

## 34. 2026-10-08: Creation proposals and the discussion move (SPEC-014 T6–T7)

Written on Windows; no native build or Swift edit ran. Rebuild from this core before sharing a
schema-16 data directory; the Mac checks below remain open (SPEC-014 T9).

- **Store:** schema 15 → 16 transactionally adds immutable creation proposals, receipt links and
  operation manifests/origin/specification links. Existing README creations get one-file manifests,
  preserving interrupted legacy recovery. A schema-15 build refuses this newer store unmodified.
- **Core/host:** project Agent turns return reviewed creation proposals, never auto-create even with
  auto-approve enabled. List/read/preview/reject keep immutable evidence. Explicit Create journals
  all folders/files, verifies them, publishes with an exclusive rename, then atomically registers
  the specification, marks the proposal Created and moves its discussion/drafts. Messages, earlier
  project-run snapshots, captures and provider context retain their identities and evidence.
  Later turns in that discussion use specification source and cwd; `specification_origin` exposes
  the first revisions. Review/navigation controls are desktop T8, not this increment.
- **FFI (DD-16):** mirrored `ChangeKind::CreationProposalChanged { conversation_id, proposal_id }`
  is additive. Regenerate UniFFI bindings with `build-app.sh`; add an exhaustive Swift switch case
  that ignores this notice until native adoption. Creation APIs/DTOs are intentionally not exported
  through UniFFI yet. The T4 `TryFrom` project-value refusals and optional run specification IDs
  remain; a moved discussion can contain earlier project runs whose `specificationId` is nil.
- **Swift follow-up:** preserve those older runs in the moved transcript; creation cards stay
  absent until native review is adopted. If adopting it, map the four proposal operations and
  `create_specification_from_proposal(proposal_id, folder, plan_id)` / `specification_origin(id)`;
  use the returned plan without synthesizing paths, and refetch on conversation/catalog/group
  notices. After Create, select the new specification, open `requirements.md` or the first Markdown
  file, and show the same discussion. Do not hand-edit generated Swift sources.
- **Verify on Mac:** `./scripts/test-core.sh -p peer-spec-core --lib -- creation recovery journal
  review::creation conversations`, `./scripts/test-core.sh -p peer-spec-core --test project_lifecycle
  --test workbench_flows --test baseline_store`, `cargo check -p peer-spec-ffi --target
  aarch64-apple-darwin`, then `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh`. Open a
  desktop-created schema-16 store: the moved discussion, drafts and prior project runs remain
  readable; a later Ask has specification cwd/source, and native specification/block discussions
  and quitting with live drafts still work. Run `./scripts/test-native-conversations.sh` after
  binding/switch adoption. Real Codex and on-screen checks remain deliberate follow-ups.

## 35. 2026-10-09: Optional Collaboration capability and schema 17 (SPEC-009 P1)

- Core exposes `Workbench::collaboration_state()` and `set_collaboration_enabled(bool)`;
  Disabled, EnabledIdle, Active, ShuttingDown and typed Failed snapshots require no provider.
  Enabling opens no network resources. Shutdown fences and stops registered resources before
  releasing storage. All session/discovery entry points require an enabled installation.
- Schema 16→17 transactionally adds the disabled capability/generation row, installation UUID,
  and bounded known people/hosts. Schema-16 builds refuse upgraded state. The UUID replaces the
  path-derived credential namespace: P0 credentials need one-time re-pairing. Directory copies
  and restored trust records do not establish resumable authority.
- FFI maps `CollaborationChanged` to the existing `Resync`, so no generated Swift enum changes
  are needed to compile. No files under `macOS/` were edited. Native capability APIs/Settings
  are deferred: export the two core operations and DTOs through UniFFI, regenerate bindings,
  add provider-independent Settings controls/help, and adopt the notice. Do not start resources
  while rendering or auto-resume on launch. Follow the core registration contract.
- Verify on Mac: `./scripts/test-core.sh -p peer-spec-core --lib -- storage collaboration
  change_feed wire`; `./scripts/test-core.sh -p peer-spec-core --test baseline_store`;
  `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh`. After native Settings adoption,
  check the real app with no Codex: toggle/help accessibility, local navigation/drafts, restart,
  disable while active, small windows and both appearances. Windows validation is recorded in
  SPEC-009 `tasks.md`; no Mac build, native Settings or mounted-app visual claim was made.

## 36. 2026-10-10: Merge of `feature/SPEC-004-tauri-desktop` into `main`, macOS follow-through

`main` carried nine native commits (2026-10-05/06, SPEC-002 revisions 2–3: originating-session
controls, active Activity on launch, cancellation advancement, pre-common schema refusal). The
merge keeps this branch's behavior where the two disagree, as the user decided; SPEC-002
revision 3 is superseded here, not edited. Swift was adapted only mechanically on Windows and
never compiled. Changes the Mac app must adopt or verify:

- **Kept from `main`:** session Stop/Continue (`stop_editing_session`, `resume_editing_session`,
  five-second `session_stop_until` window); Ask in a chat with scheduled Sequential work refuses
  until `dequeue_editing_session` removes it; Remove (`cancel_queued_edit`) wakes eligible later
  work; the pre-common schema-11 refusal.
- **Changed after the merge review:** `EditingJob.resume_available` is now `can_resume`
  (`canResume` in Swift; the three Swift uses were renamed mechanically). Continue reuses the
  branch's `resubmit` path. `dequeue_editing_session` withdraws only Sequential sessions jobs,
  matching the Ask refusal, so a Single worker chat's job stays Queued; a withdrawn queued job's
  run reads "Removed from queue to send in Ask." Stop no longer settles inline; the dispatcher
  does, and `settle_stops` publishes only when something changed.
- **Restored from this branch (supersedes SPEC-002 revision 3):** the Pause command
  (`pause_editing_queue`, FFI and the Activity Pause/Resume toggle are back in
  `EditingActivity.swift`); the restart pause ("Queue paused after restart") and the shutdown
  pause ("Queue paused during shutdown"), so retained queues wait for Resume after launch
  (SCN-248), with interrupted ordered jobs shown as RecoveryRequired (SCN-251); the Quit warning
  text in `PeerSpecLifecycle.swift` says queued requests are paused again.
- **Removed from `main`:** `start_editing_queues` (core and FFI; it only woke queues that the
  restart pause holds anyway). Its call in `WorkbenchViewModel` setup was deleted. The legacy
  cancellation-pause repair (`release_cancelled_pause`) is gone: this branch's typed reasons
  already read a stopped request as non-blocking, and legacy "Predecessor needs attention" texts
  read back as `RequestFailed`, which Retry or Skip and resume clears.
- **Schema:** the session-stop deadline is now upgrade step 17 → 18 (`scheduling::upgrade_to_18`)
  after this branch's 12–17, not `main`'s 11 → 12. A store that a `main` build upgraded to its
  schema 12 (deadline present, project trust absent) is refused unmodified with Start fresh,
  like the pre-common 11. Builds before 18 refuse upgraded stores as newer.
- **Behavior differences the Swift tests may still assume:** a Sequential job whose
  prerequisite was skipped after an expired Stop fails visibly (Retry available) instead of
  staying Queued; Activity lists stopped (Cancelled) requests with Retry instead of hiding them;
  `ConversationSessionDriver.swift` takes this branch's worker-override assertion.
- **Verify on Mac:** `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh` (regenerated
  bindings must compile: `EditingJob.canResume`, `pauseEditingQueue` present,
  `startEditingQueues` absent); `./scripts/test-core.sh -p peer-spec-core storage scheduling
  turn_tests submission_tests`; `./scripts/test-native-conversations.sh` and the Activity/Quit
  native checks that SPEC-002's session-controls and startup-activity reports list, updated for
  the restored Pause and restart pause. Windows ran the full `peer-spec-core` suite and the
  desktop bindings test; no Swift build or native suite ran.
