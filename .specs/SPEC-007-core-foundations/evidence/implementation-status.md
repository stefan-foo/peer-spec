# SPEC-007 implementation status — 2026-10-05

Branch `spec-007-core-foundations`, based on `main` at `d51e961`. Implemented on a Windows host by delegated workers and reviewed by the orchestrating session.

## What ran

| Check | Result |
|---|---|
| `cargo check --workspace --all-targets --target aarch64-apple-darwin --locked` (core and FFI, tests included; SQLite linking skipped) | Pass after every increment and merge |
| `cargo clippy` (same target) | No new warnings (core lib 9, lib tests 11, FFI 1 at the end; baseline at start was higher) |
| `cargo fmt --all -- --check` | Pass |
| `node --check` on renderer JavaScript | Pass |
| `bash -n` on edited scripts | Pass |

## What did not run

- No Rust test. The core targets Darwin APIs and links the vendored SQLite, so tests need a Mac.
- No Swift compilation. Swift code was written against UniFFI naming conventions; generated names are assumptions until `build-app.sh` regenerates bindings.
- No native suite, mounted UI check or CI run. The CI workflow (`.github/workflows/macos.yml`) has not run because the branch is not pushed.

Every task's **Verified on macOS** box was therefore unchecked at the end of the Windows implementation session.

## Not implemented here

- T2.10: REQ-050.9 budget measurement (Mac session only).
- T6.3: parity ledger baseline (Mac session only, after increments 1–5 are verified).

## macOS validation order

1. `./scripts/test-core.sh -p peer-spec-core` (expect fixes; start with focused filters per task in `tasks.md`).
2. `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh` (Swift compile; expect fixes to generated-name assumptions).
3. Native suites listed per task in `tasks.md`.
4. Manual checks: second instance on one data directory, Start fresh on an older store, recovery blocker actions, quit warning.
5. T2.10 measurements, then T6.3.

## Decisions taken during implementation

- §2.4 schema additions land in the baseline creation SQL with the task that first writes them (no migration; baseline unreleased).
- `.DS_Store` in an otherwise empty data directory does not force Start fresh.
- Git runs with `LC_ALL=C` so failure classification is locale-independent.
- "Continue conversation" (acting on an already-posted message) keeps `begin_agent_action`; `submit_and_act` covers draft submissions.
- `prepare_shutdown` lists only drafts with unsaved text.
- The reader rail's resolved filter stays in Swift (a stored-flag filter, not a domain rule).
- One process owns a data directory, so REQ-054.3's "another instance" stop cannot occur on one store; the durable flag is still checked in every setup phase.

## macOS native adoption follow-up

The Swift adoption was built and checked on macOS on `codex/swift-native-adoption-of-common-core`, based on `upstream/main` at `078dc87`. See [native adoption evidence](native-adoption-macos.md) for repairs, actual verification and the remaining core test failures. The earlier “What did not run” section describes the Windows implementation session, not the later macOS results.

The authorized `codex/v1` integration and subsequent fixes supersede the earlier failure list. See [combined native integration evidence](native-integration-macos.md) for the schema compatibility changes and final core/native verification.
