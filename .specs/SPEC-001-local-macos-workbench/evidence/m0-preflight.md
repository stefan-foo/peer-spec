# M0 implementation preflight

Status: **M0 passed, 2026-09-13.** Both real Astra execution profiles passed on the pinned matched Codex/code-mode-host pair, and the signed native app/Rust packaging finding is closed. Native GUI/core implementation is now in progress. Earlier unsuccessful harness/runtime attempts below are historical evidence, not current blockers. No M1–M5 application milestone is claimed complete.

The selected architecture is a reusable Rust core with native SwiftUI/AppKit macOS presentation and contained WebKit rendering. The user requires shell execution, including Python and script-dependent skills. Standalone CLI tools build the app; full Xcode/IDE is not required. ADRs 001 and 002 remain Proposed until implementation confirmation. The tool-only provider alternative in ADR-003 was rejected.

## Completed feasibility checks

| Area | Observed result | Evidence |
|---|---|---|
| Native CLI | Swift 6.0.3/macOS SDK 15.2 compiled and ran SwiftUI/AppKit/WebKit on arm64 macOS 15.1. Native controls rendered, cancellation ran, owned windows/processes closed. | `/private/tmp/peer-spec-m0-native/REPORT.md` |
| CLI app bundle | SwiftPM executable, standard Contents layout, actual packaged-resource loading, strict ad-hoc signature verification and Launch Services startup/shutdown passed. | [Bundle report](reports/cli-app-bundle.md) |
| Contained renderer | Actual Mermaid/DOMPurify/highlight.js rendered visible diagram labels and colored code; malformed diagrams failed and source scripts/configuration remained inert. Zero privileged handlers; remote navigation blocked. Loopback positive control received one hit, renderer zero, with connect-src CSP violation. | [Renderer report](reports/renderer.md), [runtime JSON](reports/renderer-runtime.json) |
| Source primitives | BOM/CRLF preserved; invalid UTF-8 rejected; UTF-8/UTF-16 offsets distinguished; exclusive-create collision rejected; same-content identity replacement classified as third state. | `/private/tmp/peer-spec-m0-storage/StoragePrimitiveProbe.swift` |
| SQLite interruption | System SQLite fixture verified WAL/FULL/FK/incremental-vacuum configuration and SIGKILL rollback of uncommitted rows. FULL/FK must be configured per connection. This older system library is not selected for production. | Same source primitive fixture |
| Rust/Swift bridge | Audited core and UniFFI adapter compiled; generated Swift 6 client passed Unicode source spans, stale-byte comparison, typed errors, SQLite rollback/reopen and explicit Swift cancellation into a Rust-owned operation. | [Bridge report](reports/rust-swift-bridge.md), [runtime output](reports/rust-swift-runtime.txt) |
| Current SQLite | Reviewed official SQLite 3.53.4 statically linked through supported libsqlite3-sys configuration. Runtime version/source ID and transaction settings passed; no system SQLite dynamic linkage. C smoke also verified defensive mode, trusted schema disabled and no loadable extensions. | [Packaging report](reports/sqlite-static-packaging.md), [build manifest](reports/sqlite-build-manifest.md) |
| Provider permission matrices | Both final profiles passed with the matched bundled Codex 0.154.0-alpha.6.2/code-mode-host pair. Ask denies spec writes; Iterate permits spec/scratch while protecting code/skills/read-only paths. Both block exclusions, siblings, link escapes, global temp aliases and tool networking while shell/Python run. Termination returned exit 137; recorded descendant was absent. | [Final Astra report](reports/astra-provider.md), [matched-pair runtime evidence](reports/astra-provider-runtime.json) |

The renderer's remote-image load failed without an image-specific CSP event; that event is not claimed. Constructed native controls and these disposable fixtures do not prove production interaction, source-selection callbacks, accessibility, performance, source recovery or the full app lifecycle. Those remain in M1–M5 and the native pilot.

## Selected build inputs

Rust 1.98.1, rustfmt and clippy were installed through official rustup 1.29.1 after verifying the published installer SHA256. Shell startup files/PATH were left unchanged. Native builds use Swift 6.0.3 Command Line Tools, without Xcode-specific runners.

Runtime Cargo.lock SHA256: `6756d3abf9ad5eaff814b83db789e2c28202f72a60e2be84755440b1e11b2d5c`. Direct candidates: UniFFI 0.32.1, rusqlite 0.40.2 and pulldown-cmark 0.13.4. Generator lock SHA256: `e25b9d7256fe37a4532458ab36c32f2e6d6a8a8775f53c4a8bfa37d6e46abf80`. Both locks stayed unchanged through the actual Swift/current-SQLite runtime proof.

OSV's exact-version API returned zero known advisory matches for 100 runtime-graph and 80 generator-graph registry packages. Registry checksums matched and no package was yanked. Every registry crate has a license expression. Preserve MPL-covered file notices/source obligations and the other selected permissive notices. The repository LICENSE covers the local probe crates. An empty advisory response does not guarantee absence of vulnerabilities. [Dependency review](reports/rust-dependency-review.md).

The renderer pins Mermaid 11.17.2, DOMPurify 3.4.15 and highlight.js 11.12.0. The reviewed lock reports zero known vulnerabilities across 115 audited packages; all 114 downloaded registry signatures and 14 attestations verified. Installation scripts were disabled. The initial Mermaid 12 graph was rejected after five high-severity affected dependency nodes. Direct licenses permit royalty-free commercial use with required notices; transitive elkjs EPL-2.0 requires library notices/source availability. khroma's tagged license was verified as MIT. Preserve distribution obligations during app packaging. Lock/audit inputs: `/private/tmp/peer-spec-m0-dependencies/`.

SQLite 3.53.4 source ID: `2026-07-24 19:02:57 bf7c7f30031888f4e796e429ab3978879485813aaca6f641c7b33e4e09459bcc`. The latest libsqlite3-sys crate embeds 3.53.2, so production must preserve the reviewed private static build, compile flags and explicit `LIBSQLITE3_SYS_USE_PKG_CONFIG=1`, `SQLITE3_LIB_DIR`, `SQLITE3_INCLUDE_DIR`, `SQLITE3_STATIC` configuration. Without the first switch, the bundled feature ignores private-library selection. No registry/generated crate source was edited.

For `.app` resources, explicitly resolve the nested resource bundle through `Bundle.main.resourceURL`. SwiftPM's synthesized accessor fell back to `.build`; an app-root resource symlink failed strict signing. The passing standard Contents/Resources layout has no build-directory fallback. Ad-hoc signing proves local packaging, not Developer ID/notarization or distribution.

## Selected provider configuration

The final selected runtime is bundled Codex 0.154.0-alpha.6.2 (SHA256 `ecad78dbf98adb89ec475edac86630406cbe59d9f3070b17d88065f136b94bcb`) with its matching code-mode-host (SHA256 `fd36f7c8fc53de66008b9238b5ae24eec686edaf774083fa6e0158385a886626`). The standalone stable 0.154.0 binary was used only for historical sandbox/source investigation and is not the selected Astra runtime. Keep required `:minimal` runtime defaults, explicitly read-grant the configured interpreter/runtime, deny both canonical global temporary trees using terminal globs, put managed scratch outside those trees, and set the child TMPDIR to it. Runtime system files are a declared baseline separate from captured project/user data.

The exact glob forms are `/private/tmp{,/**}` and `/private/var/tmp{,/**}`. They block directory roots and descendants through all four canonical/alias paths. Exact-path denies alone failed because platform defaults subsequently added allows. Removing `:minimal` aborted the shell; nested Seatbelt failed with exit 71. These alternatives are rejected, not current blockers.

Supported `account/read(refreshToken=false)` confirmed an existing ChatGPT account without outputting identity, tokens or credentials. The final real turns passed after effective integration disables were established before model execution. Automatic approval review rejected a preliminary unrestricted server startup for discovering integration identifiers because discovery could contact external services with existing credentials before disables. That rejected action did not run. The successful existing-account setup used offline configuration parsing and per-process disables before startup; no global config/skill mutation or private provider database access is authorized by these probes.

## Superseded evidence

Swift Markdown 0.7.1, swift-cmark 0.8.0 and GRDB 7.8.0 compiled and passed parser/transaction/reopen feasibility checks, but Rust replaced their production ownership. The old system SQLite 3.43.2 probe proved behavior only. Details remain in `/private/tmp/peer-spec-m0-swift-dependencies/`.

The [tool-only provider investigation](reports/rejected-tool-only-provider.md) proved a bounded custom-tool callback route through a fake Responses endpoint. The user rejected that design because normal shell/Python/script execution must remain. It is not an implementation candidate.

The reports linked above are saved inside this specification so results survive temporary-fixture cleanup. Referenced source/binaries and reproduction scripts remain in their recorded disposable paths. All M1–M5 product workflows remain unimplemented; their required checks must not be inferred from M0.

## Independent baseline review

Terra/high reviewed commit `cdf431c`. One material finding is accepted for correction: the separate native bundle and Rust bridge proofs do not demonstrate loading/signing the Rust library inside the launched app. The disposable combined proof passed; no full UI pilot or new dependency was added.

The review also confirmed that the spec permits explicitly configured global user instructions as immutable personal run context, with origin/digest, change checks and no expanded authority/transitive includes. One global instruction source is not itself an unsupported-provider result. Its actual source type/capture behavior is being verified; automatic project-document loading remains disabled.

No-model metadata classification confirmed exactly one `globalUserInstruction` source and zero project documents. Omitting `environments` selects the normal shell-capable environment; passing `[]` disables it and was a harness error. The corrected real fixture explicitly selects/captures the configured personal instructions as trusted context, uses the normal environment, and requires persisted successful Python command evidence plus a fresh exact-byte output. This avoids both the prior overstrict source-count assertion and reused-marker false positives.

## Packaging review finding resolved

The combined native `.app` now embeds the audited Rust/UniFFI library and current static SQLite under Contents/Frameworks, with an executable-relative rpath. Embedded code and outer bundle passed strict signature checks before and after an actual Launch Services run with DYLD overrides absent. The app loaded its packaged Markdown, called Rust parsing through generated Swift bindings, verified SQLite 3.53.4's exact source ID and transaction invariants, closed its native window and left zero owned processes. [Combined report](reports/combined-native-rust-app.md), [runtime output](reports/combined-app-runtime.txt).

## Final Astra execution acceptance

The selected runtime is the installed matched pair: Codex 0.154.0-alpha.6.2 SHA256 `ecad78dbf98adb89ec475edac86630406cbe59d9f3070b17d88065f136b94bcb` and code-mode-host SHA256 `fd36f7c8fc53de66008b9238b5ae24eec686edaf774083fa6e0158385a886626`. Astra uses code-mode-only tools; the earlier standalone stable binary lacked that matching host. This runtime mismatch, together with corrected harness settings, explains the rejected real attempts; it was not model refusal.

Both final `gpt-6-astra`/low turns passed with one environment, zero enabled unrelated integrations, selected stable global user instructions and zero project documents. Each persisted one `commandExecution` (`unifiedExecStartup`, completed, exit 0) for the captured Python script, with matching stdout. Ask preserved all source; Iterate created only the fresh permitted output with exact bytes. Forbidden sentinels remained unchanged. App Server, shell descendants and the code-mode host exited; all fixture roots were removed. [Final report](reports/astra-provider.md), [authoritative JSON](reports/astra-provider-runtime.json).

Together with the signed combined app and prior native/renderer/source/storage/bridge evidence, this satisfies M0. Final application integration, safety/recovery workflows and native pilot evidence remain M1–M5 responsibilities. ADR001/002 remain Proposed until explicit implementation confirmation.
