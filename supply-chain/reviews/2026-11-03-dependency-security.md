# Dependency security review and upgrades — 2026-11-03

Reviewed every dependency manifest revision in all 1,511 commits (all branches, including the Swift macOS app that existed from 2026-09-13 to 2026-10-24), then upgraded the dependencies with open advisories. Each new or changed version was checked before it was accepted.

## Result and limits

No version in the history or in the current locks has an OpenSSF malicious-package (MAL-) report, and no dependency was ever taken from a git repository, a path outside the workspace or a registry other than crates.io and registry.npmjs.org. The Swift app used Apple frameworks only, plus the Rust core over UniFFI.

This is a known-advisory, provenance and popularity review, not a line-by-line audit of dependency code and not proof that no package contains undisclosed malicious code.

## Upgrades

| Dependency | From | To | Released | Why |
| --- | --- | --- | --- | --- |
| zip | 9.0.1 | 9.0.5 | 2026-10-17 | GHSA-m665-v7pm-7grj (critical; not reachable, the core uses `ZipArchive` and checks names itself) |
| tokio | 1.53.2 | 1.53.3 | 2026-10-13 | RUSTSEC-2026-0386 |
| webpki-roots (build only, via download-cef) | 1.0.9 | 1.0.10 | 2026-10-19 | RUSTSEC-2026-0381 |
| async-executor (Linux, via zbus) | 1.14.0 (yanked) | 1.13.3 | 2025-08-27 | 1.14.0 was yanked; 1.14.1 is one day old |
| DOMPurify (vendored renderer) | 3.4.15 | 3.4.17 | 2026-10-12 | GHSA-cg2g-xh64-v4q7, GHSA-mrv2-3pqr-j5jr and three low advisories |
| happy-dom (tests only) | 20.14.5 | 21.0.4 | 2026-10-20 | GHSA-834v-8h66-3h79 (host code execution), GHSA-c8p4-j97h-3vg8 (SSRF) |
| zod (lint only, via eslint-plugin-react-hooks) | 4.6.5 | 4.6.7 | 2026-10-12 | GHSA-mrhx-c7xc-m3w5 |
| GitHub Actions | `@v4` / `@v5` tags | commit hashes of checkout v4.4.0, cache v4.3.0, setup-python v5.6.0 | — | A moved tag can no longer change what CI runs |

## CEF 154 and Tauri 3.0.0-alpha.5: not adopted

The first version of this review also moved CEF to 154.0.34 (Chromium 154.0.8037.98) through tauri-runtime-cef 3.0.0-alpha.6, Tauri 3.0.0-alpha.5 (tauri-build, tauri-runtime, tauri-utils, tauri-codegen, tauri-macros 3.0.0-alpha.4; tauri-runtime-wry 3.0.0-alpha.5), tauri-plugin-opener and tauri-plugin-single-instance 3.0.0-alpha.3, and @tauri-apps/cli 3.0.0-alpha.5 with @tauri-apps/api 3.0.0-alpha.3. That part was reverted the same day. The stack stays on:

| Dependency | Version |
| --- | --- |
| CEF minimal distribution (Windows, Linux) | 152.0.6+g708dc14+chromium-152.0.7977.83 |
| cef, cef-dll-sys | 152.3.0+152.0.6 |
| tauri | 3.0.0-alpha.4 |
| tauri-build | 3.0.0-alpha.3 |
| tauri-runtime-cef | 3.0.0-alpha.5 |
| tauri-runtime-wry | 3.0.0-alpha.4 |
| tauri-plugin-opener, tauri-plugin-single-instance | 3.0.0-alpha.2 |
| @tauri-apps/cli, @tauri-apps/api | 3.0.0-alpha.4, 3.0.0-alpha.2 |

Why: the Windows NSIS installer cannot be built with CEF 154. The bundler in the pinned Tauri CLI (tauri-bundler 3.0.0-alpha.4) copies `libEGL.dll` and `libGLESv2.dll` from the CEF distribution, and CEF 154 no longer ships them (CEF commit 12add0082f, issue #3974). The upstream fixes are open Tauri pull requests tauri-apps/tauri#16338 and #16441, not merged on 2026-11-03. Revisit when a fixed tauri-cli / @tauri-apps/cli is published and is at least two weeks old.

**Residual risk:** the Chromium 152 to 154 security update is deferred. The Windows and Linux app keeps running Chromium 152.0.7977.83 and does not get the Chromium security fixes released since 152, which is outside the D31 target (security updates within 14 days of a high or critical Chromium fix).

With the Tauri upgrade reverted, the lock keeps the `windows` 0.61 family and does not gain `static_vcruntime` 3.0.0 (which only tauri-build 3.0.0-alpha.4 needs).

## How each new version was checked

- Only releases at least two weeks old on 2026-11-03 were taken (zip, tokio, webpki-roots, DOMPurify, happy-dom, zod; also the reverted Tauri and CEF releases). The one-day-old async-executor 1.14.1 was avoided by moving back to 1.13.3.
- OSV: no advisory for any new version. crates.io: each lock checksum matches the registry, the publisher is the one that published the previous version (tauri-bot, Darksonn, ctz, Brendonovich, ChrisDenton) and none is yanked. npm: each `integrity` matches the registry, the publisher is the same GitHub Actions trusted publisher as before, and none declares an install script.
- CEF 154 (reverted): the archive names, sizes and SHA-1 values matched `https://cef-builds.spotifycdn.com/index.json`. `tools/cef-fetch/cef-archives.json` is back to the CEF 152.0.6 record of the 2026-10-13 review.
- DOMPurify: the npm archive's SHA-512 matches the registry `integrity`; `vendor/renderer/vendor/dompurify.js` is its `dist/purify.js` unchanged, and the licence files are identical to 3.4.15's. Upstream changed its bundler between 3.4.15 and 3.4.17, so the file diff is large.
- `python scripts/dependency-gate.py consistency`, `cargo` (both manifests), `npm desktop/package-lock.json` and `python scripts/release-inventory.py verify-renderer` pass.

## Kept, with reasons

| Dependency | Advisory | Why it stays |
| --- | --- | --- |
| Mermaid 11.17.2 and its bundled DOMPurify 3.4.12 | Five DOMPurify advisories | Every one needs `IN_PLACE`, `SAFE_FOR_TEMPLATES`, an XHTML parser type or a node-removing hook; Mermaid's own calls use none of them, and the renderer runs it with `securityLevel: "strict"` and sanitizes its SVG again. Mermaid 12.2.0 still bundles 3.4.12; 12.3.0 (the first to require 3.4.17) was released today and is a major version. Re-check after 2026-11-17. |
| pulldown-cmark 0.13.4 | RUSTSEC-2026-0414, RUSTSEC-2026-0433 | Need `ENABLE_WIKILINKS`, which the core never sets. 0.13.6 is four days old; upgrade on 2026-11-13 and remove the deny exception. |
| zvariant, zvariant_derive, zbus_names (Linux) | RUSTSEC-2026-0370 to 0372, unmaintained | Merged into zbus 6; tauri-plugin-opener and tauri-plugin-single-instance 3.0.0-alpha.2 still use zbus 5. |
| CEF 152.0.6 (Chromium 152.0.7977.83) and the Tauri 3.0.0-alpha.4 stack | Chromium security fixes released after 152 | CEF 154 breaks the Windows installer build with the pinned Tauri CLI; see "CEF 154 and Tauri 3.0.0-alpha.5: not adopted". |
| fxhash, proc-macro-error, glib 0.18, rand 0.7 | Unmaintained or unsoundness notices | Unchanged from the 2026-10-13 review. |
| minimatch 9.0.9 and 10.2.6, glob 10.5.0 (lint tooling) | GHSA-g3hv-75wg-m249, GHSA-3g3m-2fjr-6pw4 | Denial of service from crafted glob patterns; only the project's own patterns reach them. The fixes need breaking major versions of ESLint and glob. |

## Rarely used packages

Download counts were read for all 625 current crates and 374 npm packages. The least used shipped crates are Tauri's own new CEF and winit crates (tauri-runtime-cef, tauri-winit, tauri-winit-gtk4, tauri-winit-x11, cef, cef-dll-sys, download-cef): few downloads because they are new, published by tauri-bot from the tauri-apps organisation.

Small-community crates that the app does ship:

- `unicode-casefold` 0.2.0, a direct dependency of the core (`spec_path::folded_name`, `catalog`): its repository is archived (2 stars, last change 2017). It is case-folding tables only: no unsafe code, no build script, no I/O. Pinned, it cannot change. Replacing it would change the name-collision key and needs its own decision.
- `dioxus-debug-cell` 0.1.1 (through tauri-runtime-cef): 606 lines, last released 2023; its only process use is in its own tests.
- `socket-pktinfo` 0.4.1 (6 stars, through mdns-sd): socket FFI that handles LAN packets while discovery runs.
- `osakit` 0.3.1 (21 stars, macOS updater).

## Validation (Windows)

- `pwsh scripts/run-desktop.ps1 -BuildOnly` built the app against CEF 154.0.34 prepared by `cef_fetch.py` from the recorded archive, before the CEF and Tauri part was reverted; the NSIS installer cannot be built with it (see above). The revert to CEF 152.0.6 and Tauri 3.0.0-alpha.4 was checked only with `cargo metadata --offline --locked`, the dependency gate consistency check and its tests, and the release inventory tests; the app and installer were not rebuilt for it.
- `pwsh scripts/test-core.ps1 -p peer-spec-core plugins`: 42 passed (extension packages on zip 9.0.5).
- `npm run typecheck` and `npx vitest run` in `desktop/`: 1,238 tests passed. happy-dom 21 no longer loads iframe pages by default (its fix for the SSRF advisory), so `PluginViewerFrame.test.ts` and `DocumentReader.test.ts`, which mount the extension viewer frame, turn `enableIframePageLoading` on for themselves only.
- Real-window scenarios `reader` (Mermaid and DOMPurify), `extensions` (package import and viewer frame) and `design-hostile` (CEF sandbox) passed, on CEF 154 before the revert.
- `python scripts/test-release-inventory.py` and `python scripts/test-dependency-gate.py` passed.

## Not validated here

Linux and macOS builds were not run. Nothing was rebuilt or rerun on CEF 152.0.6 for this record; that stack is the one validated before 2026-11-03.
