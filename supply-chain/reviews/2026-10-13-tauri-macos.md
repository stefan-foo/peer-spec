# Tauri macOS dependency review — 2026-10-13

Reviewed `upstream/main` at `85b22f2fa85d2f2ac31813302f6acc2d53549f21` before installing frontend packages or compiling dependency code. Work is isolated on `feature/tauri-macos`; native Swift app files and existing native app data were not changed.

## Result and limits

The live OSV scan returned no known malicious-package or critical-vulnerability matches. This is a known-advisory, source-integrity and provenance review, not an antivirus certification or proof that every package is free from undisclosed malicious code. It does not establish every transitive maintainer's trustworthiness. Tauri is an established project, but its pinned 3.0 alpha releases and Specta's release candidate are prereleases; they cannot be described as mature stable versions.

The [per-version inventory](2026-10-13-tauri-macos-dependencies.tsv) records 740 Cargo and 244 npm versions from all three Cargo locks, the frontend lock and declared renderer versions. An additional row records DOMPurify 3.4.12 embedded in Mermaid. SQLite and non-macOS binary distributions are covered below. Bundled code without an identifiable version, including the renderer's ELK notice, cannot receive a precise version-based advisory conclusion; the entire Mermaid bundle was instead matched to its signed registry archive.

## Checks completed

- Queried OSV `/v1/querybatch` for all 984 initial versions; every query returned a result and none required pagination. Queried embedded DOMPurify 3.4.12 separately. `npm audit --package-lock-only --ignore-scripts` reported zero frontend advisories; its lock does not include the vendored renderer.
- Checked each Cargo registry checksum and yanked status against crates.io. Completed 136 rate-limited metadata requests against the official sparse index. All 740 checksums matched and no locked version was yanked. Checked npm source URLs, version metadata, SHA-512 integrity and lifecycle scripts; zero lock/registry checksum mismatches or deprecations.
- Cryptographically verified all 244 npm version signatures against keys fetched from `https://registry.npmjs.org/-/npm/v1/keys`, using Node's ECDSA verification over `name@version:dist.integrity`. `npm audit signatures` failed with `EMISSINGSIGNATUREKEY`; that command did **not** pass. Direct verification using the published matching key passed. Sigstore attestations were not independently verified.
- Resolved the macOS desktop normal/build closure with `cargo metadata --offline --locked --filter-platform aarch64-apple-darwin`: 388 external crates, 391 including local packages. Every cached `.crate` archive's SHA-256 matched its lock entry, and each archived source file matched the corresponding extracted cached file byte-for-byte. Reviewed build-script command/network references; macOS selects no CEF fetcher. This was not a line-by-line audit of all dependency code.
- Verified the renderer manifest's four file hashes. Downloaded official Mermaid 11.17.2 and DOMPurify 3.4.15 registry archives, verified their signed SHA-512 integrity, and confirmed the vendored JavaScript files exactly match the published files. The custom highlight.js bundle is covered by its checked-in hash, not a reproducible-build claim.
- Downloaded SQLite's official 3.53.4 amalgamation, verified its recorded archive SHA-256, and matched `sqlite3.c`, `sqlite3.h` and `sqlite3ext.h` byte-for-byte. The app links the reviewed local build, with extension loading omitted.
- Repository policy consistency, npm dependency gate and renderer verification passed. The macOS bundle passed the system-runtime exclusion gate and strict recursive code-signature verification.

## Advisory findings

| Dependency | Finding | macOS relevance |
|---|---|---|
| `fxhash 0.2.1` | [RUSTSEC-2025-0057](https://rustsec.org/advisories/RUSTSEC-2025-0057.html): unmaintained | Reached through Tauri's selectors dependency. Existing documented exception; maintenance risk, not a malware advisory. |
| `proc-macro-error 1.0.4` | [RUSTSEC-2024-0370](https://rustsec.org/advisories/RUSTSEC-2024-0370.html): unmaintained | Not in the resolved macOS desktop normal/build closure. |
| `glib 0.18.5` | [RUSTSEC-2024-0429](https://rustsec.org/advisories/RUSTSEC-2024-0429.html): iterator unsoundness | Not in the resolved macOS desktop normal/build closure. |
| `rand 0.7.3` | [RUSTSEC-2026-0097](https://rustsec.org/advisories/RUSTSEC-2026-0097.html): custom logger reentrancy unsoundness | Build dependency through `phf_generator 0.8.0`; its resolved features exclude `log`, required by the advisory. |
| `dompurify 3.4.15` | [GHSA-6688-9rhm-gjv2](https://github.com/cure53/DOMPurify/security/advisories/GHSA-6688-9rhm-gjv2), [GHSA-p98j-92pf-mc4p](https://github.com/cure53/DOMPurify/security/advisories/GHSA-p98j-92pf-mc4p): IN_PLACE issues | Maintainer severity Low. Reviewed application calls use markup strings and do not enable IN_PLACE. Upstream identifies 3.4.16 as the fix; no vendored dependency was replaced. |
| Mermaid's embedded `dompurify 3.4.12` | [GHSA-55q2-fjhq-7xh7](https://github.com/cure53/DOMPurify/security/advisories/GHSA-55q2-fjhq-7xh7) and GHSA-6688-9rhm-gjv2 | OSV severity Moderate/Low. The IN_PLACE precondition applies. No complete dynamic exploit assessment is claimed. |

The recent [Tauri channel ACL advisory](https://github.com/tauri-apps/tauri/security/advisories/GHSA-w28w-mhc8-qvjv) lists affected Tauri 2.0.0–2.11.5, not this Tauri 3 alpha pin. Advisory-range exclusion does not prove that an alpha release has no undisclosed related defect.

## Maintenance and execution exposure

Direct dependencies retain exact approved pins. The recorded publishers include Meta (React/React DOM), Microsoft (TypeScript and windows-sys), ESLint, Prettier, Vite/Vitest, CodeMirror/Lezer, Tauri/wry and official plugins, Serde, rusqlite/SQLite, rustls/rcgen, RustCrypto (sha2/zeroize), notify, pulldown-cmark, uuid and UniFFI. `ring` is in security-only maintenance; `mdns-sd`, Specta and some smaller Unicode/diff crates have smaller maintainer communities. The inventory records repository identities for individual examination; popularity alone is not a safety guarantee.

Only `fsevents 2.3.3` declares an npm installation lifecycle script (`node-gyp rebuild`). Every `npm ci` used `--ignore-scripts`. Native optional packages for Tauri CLI, Rolldown and Lightning CSS belong to the signed lockfile set. Rust builds used `--locked --offline` and the already-installed Rust 1.98.1 toolchain. The host's Node 23.10.0 falls outside locked tool engine support; validation used the already-bundled Node 24.19.0 through `NODE_BIN`, without installing a toolchain.

macOS uses Apple's system WebKit. CEF 152.0.6 / Chromium 152.0.7977.83 and NSIS are Windows/Linux inputs and were not downloaded or executed. Their provenance records were inspected, but this is not a current vulnerability review of every Chromium component or Windows installer binary. Vendored Phosphor glyph geometry is static vector data, not an installed executable package. No system security setting, global dependency version, Gatekeeper setting or quarantine attribute was changed.

## Evidence and product validation

Raw OSV responses, registry metadata, signature-verification results, cache/source checks, vendored provenance and validation logs are preserved in `.build/tauri-macos-validation/` (ignored local evidence). This report and its TSV preserve the conclusion and inventory in source. No dependency version, lockfile or approval exception was changed.

The Tauri app builds and bundles as an ad-hoc signed debug `.app`, including `peer-spec-probe` in `Contents/MacOS`. Its existing renderer failed to load because WebKit sends iframe navigations through the application's navigation guard. The fix allows only the packaged renderer document on macOS; the sandbox, content CSP, Tauri isolation pattern and command capabilities are retained. No Swift app, FFI or persistence contract changed.

Checks that ran:

- `CARGO_BIN="$HOME"/.cargo/bin/cargo NODE_BIN="$HOME"/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/bin/node ./scripts/run-desktop.sh --build-only` (first invocation revealed CLI argument forwarding; corrected final build reused frontend with `--skip-frontend`). Frontend typecheck and Vite build passed.
- `./scripts/test-core.sh -p peer-spec-desktop --features tauri/custom-protocol app_windows::tests` with Rust on PATH and the desktop target cache: 6 passed, including the renderer navigation regression and refused URLs.
- `./scripts/test-core.sh -p peer-spec-desktop --features tauri/custom-protocol content::` with the same environment: 7 passed, including content CSP and protocol restrictions.
- From `desktop/`, `npm test -- src/features/reader/tauriKeyboard.test.ts src/features/reader/tauriPresentation.test.ts src/app/appCommands.test.ts` using Node 24: 11 passed.
- `bash -n scripts/run-desktop.sh`, help and missing data-directory argument checks; `git diff --check`.
- Real bundled Tauri app with explicit disposable `.build/tauri-macos-data`: untrusted fixture project, rendered Design document, Mermaid diagram, highlighted code, Read/Source switch, Cmd+F search with one matching result, Cmd+, settings, clean Cmd+Q quit and reopening with the selected document retained.

Not validated: real provider/model calls, LAN collaboration, detached discussion windows, exhaustive window sizes/appearances, release optimization, Intel macOS, notarization/DMG distribution, all core behavior or Swift suites. The local debug bundle is not a notarized release.
