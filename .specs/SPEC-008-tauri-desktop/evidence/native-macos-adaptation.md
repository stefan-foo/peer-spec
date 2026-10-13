# Native macOS adaptation — 2026-10-12

Reference: [mac-session.md](../mac-session.md). Upstream main: `3e80511` (initial adaptation based on `437b0fabde4bbccaecff4e7a9b609dd9d1c9c07a`); adaptation branch: `feature/spec-008-native-macos`. Host: Apple Silicon macOS 15.1, Rust 1.98.1, Swift 6.0.3. Disposable databases and source fixtures were used. No model request was sent and product validation did not open the existing user database.

## Implemented

- Additive UniFFI forwarding for core-owned file events, checked inventory opening, inventory warnings, outstanding proposals, durable discussion inbox/bell/versioned reads, follow-ups, Collaboration capability and per-view open documents. Generated bindings come from `build-app.sh`.
- Native trust choices/badges/actions; Git operation-scoped progress/cancel; core file-event ownership; independent detached-editor registrations; current macOS Codex bundle discovery.
- Follow-up queue/edit/remove/held reasons and frozen-submission reconciliation; newer-containment notice and enforcement details; typed editing failure/retry/pause presentation and unavailable Compact.
- Home and one durable Agent status; explicit inbox navigation; retained drafts and per-specification view choice; remembered last specification; native command palette; inventory file strip/pop-up/filter/cycling/warnings; checked View-menu external actions; authoritative outstanding-proposal discovery and file change dots; explicit local diagnostics export and checked reveal.
- Native build selection, UniFFI offline metadata, shared reviewed SQLite options and isolation from system pkg-config paths; probe placement beside native drivers; build/workflow regression coverage and license inventory correction.

No shared production API, schema or containment policy changed. [Root compatibility notes](../../../SHARED-CORE-MACOS-ADAPTATION.md) explain the macOS-only discovery change, additive bridge and stale Rust test-fixture corrections, including Windows/Tauri implications.

## Core and packaging validation

Run with `RUSTUP_TOOLCHAIN=1.98.1` and `$HOME/.cargo/bin` on `PATH`.

| Check | Result |
|---|---|
| `CARGO_BIN="$HOME"/.cargo/bin/cargo ./scripts/build-app.sh` | Passed: reviewed SQLite, rustfmt, release Rust, regenerated UniFFI, Swift 6 strict concurrency, notices/SBOM, packaging and ad-hoc signature verification. Repeated after native fixes. |
| `./scripts/test-core.sh -p peer-spec-core` | 792 library tests passed, 17 deliberately ignored. Integration suites before `references` passed (60 tests; 6 real-provider scenarios ignored). The stale `/var` versus `/private/var` assertion in `references` was corrected and rerun as below. |
| `./scripts/test-core.sh -p peer-spec-core --test references --test workbench_flows` | 22 passed. This completes the core integration suites after the path assertion correction. |
| `./scripts/test-core.sh -p peer-spec-ffi -p peer-spec-probe` | 2 FFI and 3 probe tests passed; doc tests passed. |
| `./scripts/test-core.sh -p peer-spec-core providers::codex::executable` and `platform::macos::programs` | 7 executable-resolution tests and 1 new macOS bundle-discovery regression passed; `.build/spec-008-codex-resolution.log`. |
| Ignored `agent::providers::codex::policy::tests::real_profile_allows_external_reads_and_denies_writes` | Passed with installed Codex and the built probe. Real Seatbelt/runtime probe, no model request. |
| `python3 -B scripts/proof.py p7 --out .build/spec-008-proofs` | Passed; local Git neutralization fixtures. |
| `python3 -B scripts/proof.py p8 --out .build/spec-008-proofs` | Passed after correcting the harness's obsolete macOS bundle enumeration; current native ChatGPT executable loads configuration. The older Homebrew Codex cannot parse the current configuration and is recorded as such. |

Logs: `.build/spec-008-{build,core-final,core-integration-final,ffi-probe,policy-probe,codex-resolution,proof-p7,proof-p8}.log`. The initial sandboxed core attempt could not use local sockets/FSEvents; the recorded passing run used ordinary host access. The two corrected assertions change no production rule.

## Native and real-window checks

Logs are retained under `.build/spec-008-native-logs/`, with `.build/spec-008-native-results.tsv` (including initial failures) and `.build/spec-008-native-adaptation{,-final}.log`.

| Native check | Result |
|---|---|
| `test-native-projects.sh`, `--trust-only`, `test-native-project-ordering.sh` | Passed: lifecycle/order, explicit trust, refusal and persistence. |
| `test-native-storage.sh`, `--collaboration-only` | Passed: refusal/maintenance and provider-independent capability, help, resync and restart. |
| `test-native-conversations.sh`, `--follow-ups-only`, `--open-document-views-only` | Passed: sessions/queue controls, follow-up reconciliation and independent detached-view registrations. |
| `test-native-proposals.sh` | Passed: unopened completions, containment/recovery presentation, review/acceptance, relocation and retained history. Final log: `proposals-final.log`. |
| `test-native-external-files.sh`, `test-native-repositories.sh` | Passed: checked opening/reveal/refusal and repository flows. |
| `test-native-reader.sh`, `test-native-reader-rail.sh`, `test-diagram-zoom.sh` | Passed: renderer callbacks, selection/scrolling, slots, refresh, rail geometry and diagram controls. |
| `test-native-transcript.sh` | Passed: title/right alignment, catalog/find, discussion sizing/Escape/draft preservation, first submission and transcript restoration. Final toolbar follow-up is recorded in `transcript-final.log`. |
| `test-native-errors.sh` | Passed: mounted actionable errors in light/dark and narrow layout. |
| `test-native-adaptation.sh` and `--without-palette-focus` | Both passed in the 2026-10-12 completion run: palette focus/ranking/wrap/dismissal, actual 900-point conventional/nonconventional controls, Home/inbox/versioned reads, retained drafts, owner refusal, Git progress/cancel and production Settings export. Logs: `.build/spec-008-native-adaptation{,-palette}-final.log`. |

Stale fixtures were corrected without weakening product rules: core-owned file events announce changed captured source until explicit reload; a person's own posted message stays read; canonical path aliases compare by identity; SQL-seeded proposals publish a real core conversation notice before asserting discovery; the toolbar asserts the selected specification title instead of the removed path breadcrumb. A SQL-only project-owned inbox fixture requests a read explicitly because DD-16 intentionally refuses native conversation editing for that owner. GUI suites run serially to avoid competing key-window activation. The default adaptation driver launches through Launch Services and requires an explicit completion receipt because `open` does not propagate the app's exit status. The explicit mode that skips palette focus uses direct executable launch, like the other native drivers. Launch Services does not guarantee foreground activation. Hosted CI explicitly uses `--without-palette-focus`, reports that check as skipped, and runs the other checks. Run the default command on an active desktop to complete the final keyboard-focus regression. Its Settings fixture mounts production Settings, and compact checks assert actual window/content width before checking controls.

The rebuilt application was checked through a separate validation bundle identity with the same executable/resources and production window/toolbar configuration, using `.build/spec-008-ui-state`. This avoided selecting the already-running user app with the same bundle identifier. Real-window checks covered Home, default-untrusted add-project choices/badge, long-title catalog/reader, grouped inventory with accent-insensitive filtering and no missing Design placeholder, View zoom and Read/Source switching, palette typing/filter/Return/Escape and restored focus, diagnostics export receipt, and Collaboration help/toggle/status in light and dark. The final compact window was approximately 900 × 650 points; the default window was 1280 × 820. Palette checks exposed zero-size panel and missing initial text focus; explicit AppKit content sizing and attachment-time focus fix these regressions. Compact-window checks exposed a toolbar group whose overflow dropped popover controls; separate toolbar items, bounded labels, an icon for nonconventional documents in compact windows and Read/Source inside View preserve usable document/View controls. The final rebuilt executable was rechecked at approximately 900 × 650 points: the nonconventional document remained readable, All documents and View stayed visible, View opened, and palette typing/filter/Return/Escape restored catalog-search focus. The test bitmap's clipped palette footer was not reproduced in the real app. Native snapshots remain under `.build/adaptation-*.png` and `.build/*-layout.png`; computer-use observations are in this session.

## Workflows and dependencies

- Build script regressions: 5 passed. Build-cache regressions: 4 passed. Release inventory: 27 passed. Platform-boundary checker: 27 tests passed and repository check passed (25 allowlisted fixture lines, 10 Unix test gates). Dependency-gate tests: 32 passed with 3 cargo-deny cases skipped. Policy consistency passed. Reviewed SQLite tool: 11 tests and clippy passed. Modified shell scripts passed syntax checks; both workflow files parsed as YAML.
- Native workflow fetches the three exact lockfiles before offline steps, builds core/FFI/probe without pulling Tauri into the Swift build, and runs existing native suites plus new focused trust, follow-up, per-view and Collaboration checks. No hosted CI run or Windows/Linux run was performed in this session.
- No dependency or lockfile version was added or changed. Restored registry access was used only to fetch missing, already-pinned archives. Native inventory is 143 registry Rust packages plus 3 first-party packages, 5 renderer packages, no npm or bundled binary distributions, and one external system runtime; 274 resolved crates are not shipped in this native artifact. Notices and CycloneDX SBOM are in `.build/release/aarch64-apple-darwin/`.
- Imported native paths were reviewed for crates.io provenance, checked lockfile hashes, archive licenses and successful Apple Silicon compilation. Notable pins: notify 8.2.0 (CC0-1.0), fsevent-sys 4.1.0 (MIT), mdns-sd 0.21.4 (MIT/Apache-2.0), rustls 0.23.45 (Apache-2.0/ISC/MIT), ring 0.17.14 (Apache-2.0 AND ISC), rcgen 0.14.10 and zeroize 1.9.0 (MIT/Apache-2.0). Optional specta derives remain disabled for native production. Tauri-only packages are excluded by the release inventory.
- `asn1-rs-impl@0.2.0` declares MIT/Apache-2.0 but omits a license file from its published archive. The exact-version policy fallback uses the existing hash-pinned Apache text, corroborated by [the archive's upstream revision](https://github.com/rusticata/asn1-rs/blob/a20e5f7319c896737ad0f2557037817b91ad854f/LICENSE-APACHE). The license gate stays enabled.
- Manual primary-source advisory review: rustls 0.23.45 includes the fix for [RUSTSEC-2026-0285](https://rustsec.org/advisories/RUSTSEC-2026-0285.html); ring 0.17.14 is above the [0.17.12 fix](https://rustsec.org/advisories/RUSTSEC-2025-0009.html); rustls-webpki 0.103.15 is above the patched versions for [0104](https://rustsec.org/advisories/RUSTSEC-2026-0104.html), [0098](https://rustsec.org/advisories/RUSTSEC-2026-0098.html), [0099](https://rustsec.org/advisories/RUSTSEC-2026-0099.html) and [0049](https://rustsec.org/advisories/RUSTSEC-2026-0049.html). This is a targeted review, not a complete advisory scan.
- **Completed security gate, 2026-10-12:** the user approved installing the existing CI pin `cargo-deny 0.20.2` from crates.io with its published lockfile. The root workspace, UniFFI tool and SQLite tool gates passed advisories, bans, licences and sources. Existing allowed duplicate-version and unused-exception warnings remain. No application dependency, lockfile or policy changed.

## Remaining compatibility and proof limits

- DD-16's specification-only native discussion API is retained. Project-owned inbox rows preserve ownership and explicitly explain that their editor is unavailable. Native project Ask/creation-proposal cards and Create/navigation remain unavailable; earlier project runs in moved discussions retain optional specification IDs.
- Native keeps its existing discussion rail and exact suggestion review. A wholesale unified Document/Discussions layout, specification-wide bulk review bar, cross-document suggestion stepping and new overview suggestion/needs-you marks remain future native presentation work. Authoritative outstanding discovery and change dots are adopted now.
- Collaboration Settings exposes the capability only. Sharing/joining/session UI is not implemented. Unsupported binary inventory files retain the core's explicit opening refusal.
- The real runtime probe passed, but the formal P1 matrix/harness, real model turns, configured MCP/plugin integration checks and deliberate APFS remount checks were not run. P6 cloud-placeholder restrictions were superseded by D43 (§26 of the session reference); no iCloud materialization check was run. No stronger enforcement label is inferred from the probe. Existing deny-by-default runtime checks remain active.
- SCN-162 histogram/budget confirmation and a complete cross-platform parity ledger remain open. This adaptation is not evidence of SPEC-008 pilot readiness.
- Tauri-on-macOS building, content-frame P5, notarization and hosted CI are outside the native app verification performed here. Ad-hoc signing is the only signing claim.

The final inventory fixture correction uses the core-provided path spelling on APFS. Swift string equality treats composed/decomposed accents as equal, while the core inventory API intentionally requires the exact bytes. Production already sends the inventory entry; the fixture now does too. Final transcript/navigation/layout checks also passed on 2026-10-12.


## Latest-main completion — 2026-10-12

Upstream advanced by 62 commits after the first adaptation. Main `3e80511` is merged, including upstream schema 26, collaboration provenance and independent Codex/Claude provider settings. Native pickers retain provider-qualified identity throughout defaults, conversations, diagram repair and worker overrides. Providers settings expose enablement, executable selection and explicit checks; disabled-provider menus refresh without starting discovery. Refinement remains explicitly Codex-only as required by the current core.

Message and inbox presentation now retain the core's person identity, remote-agent attribution and pending/rejected delivery status. Correction controls require the core's `isOwn` answer. Conversation notices reread the bounded visible page because delivery transitions do not advance message versions. Additive FFI wrappers implement these changes without changing shared production APIs or persistence.

Latest-main validation:

- The final offline app build and ad-hoc signature verification passed with regenerated bindings and unchanged lockfiles.
- Storage: 33 passed. Full library run: 893 passed, one stale historical-schema fixture failed, 17 deliberately ignored. The corrected exact case passed afterward. All 82 tracked integration tests passed; six real-model cases remained ignored. FFI: three passed; probe: three passed. Collaboration includes 188 passing tests and three opt-in mDNS cases ignored; Claude includes 13 fake-provider tests. No real model call was made.
- Historical-schema creation and baseline-store fixtures were corrected; production upgrades were unchanged. Full-library success is not inferred from the targeted rerun.
- All three complete cargo-deny gates passed. Latest upstream introduced no new application dependency or lockfile change.

