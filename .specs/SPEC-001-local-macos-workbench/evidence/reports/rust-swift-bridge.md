# Peer Spec M0 Rust / UniFFI / Swift bridge probe

Date: 2026-09-13

This is a disposable compatibility proof under `/private/tmp`. It does not claim that the Peer Spec application, UI behavior, release packaging, or production integration is complete.

## Result

The selected CLI architecture is feasible on this host: a pure Rust core and a narrow UniFFI adapter compiled as an arm64 macOS dynamic library; UniFFI generated matching Swift bindings; and Apple Swift 6.0.3 from Command Line Tools compiled and ran a real client across that library. A full Xcode IDE was not needed for this bridge proof.

The final integrated run used the separately reviewed official SQLite 3.53.4 static archive. Its output is `swift-client/run-output-sqlite-3.53.4.txt`:

```text
bridge=ok
heading=Café 🚀
spans=heading:0..<13,table:14..<61,code:swift:62..<96,code:mermaid:98..<128
comparison=stale first_difference_utf8=54 expected_bytes=128 current_bytes=129
typed_error=emptySource
sqlite_version=3.53.4
sqlite_source_id=2026-07-24 19:02:57 bf7c7f30031888f4e796e429ab3978879485813aaca6f641c7b33e4e09459bcc
storage=journal_mode:wal,synchronous:2,foreign_keys:1,auto_vacuum:2,rolled_back_parent_count:0,reopened_parent_count:1,reopened_child_count:1
cancellation=swift-task-handler-called-rust-object,rust-future-cancelled
```

The client checked the values rather than only printing them. It failed with a nonzero exit code on a missing Markdown node/span, a split or out-of-bounds UTF-8 range, a wrong comparison result, an untyped validation outcome, a storage invariant failure, or a cancellation path that did not wake the Rust future.

## Boundaries exercised

- `peer-spec-core` has no UniFFI dependency. It owns Markdown parsing and UTF-8 byte spans, source comparison, and SQLite transactions.
- `peer-spec-ffi` is the adapter. It maps core records and errors into UniFFI records/enums/errors and exposes the minimum functions used by the Swift client.
- The Swift client passed a Unicode Markdown document through generated bindings. The Rust parser returned heading, table, fenced Swift, and fenced Mermaid source byte ranges. This establishes source-span transport and parser recognition; it does not establish Markdown HTML rendering or Mermaid JavaScript rendering.
- Rust returned the typed `EmptySource` validation error, which the generated Swift API exposed as `BridgeError.EmptySource` and the client matched as that case.
- Rust created the database, enabled incremental auto-vacuum and WAL, applied `synchronous=FULL` and foreign keys, rolled back a parent after a child foreign-key failure, committed a valid parent/child pair, closed the connection, reopened it, reapplied connection-local pragmas, and queried persisted state.
- The final build linked the reviewed SQLite 3.53.4 archive statically. `cargo-build-sqlite-3.53.4.log` contains `cargo:rustc-link-lib=static=sqlite3` and the private prefix search path. `otool -L target-sqlite-3.53.4/debug/libpeer_spec_ffi.dylib` lists only its own install name and `/usr/lib/libSystem.B.dylib`; it does not link Apple's `libsqlite3.dylib`.
- UniFFI 0.32.1's generated Swift async helper does not automatically observe `Task.cancel()`. The proven pattern uses Swift `withTaskCancellationHandler`, calls `CancellationProbe.cancel()` across UniFFI, and wakes the pending Rust future through the Rust-owned object state. The future returned `cancelled` and wrote `rust-future-cancelled` from Rust.

## Toolchains and locked inputs

```text
macOS 15.1 (24B2083), arm64
rustc 1.98.1 (48a229cea 2026-09-01), aarch64-apple-darwin
cargo 1.98.1 (797e8a9bc 2026-08-05)
Apple Swift 6.0.3 (swiftlang-6.0.3.1.10, clang-1600.0.30.1)
Apple clang 16.0.0 (clang-1600.0.26.6)
```

The main lock is `Cargo.lock`, SHA-256 `6756d3abf9ad5eaff814b83db789e2c28202f72a60e2be84755440b1e11b2d5c`. Its direct registry inputs are exact `pulldown-cmark 0.13.4` (MIT), `rusqlite 0.40.2` (MIT, bundled feature), and `uniffi 0.32.1` (MPL-2.0). It resolves `libsqlite3-sys 0.38.2` (MIT). The complete metadata and license expression list are `cargo-metadata.json` and `license-inventory.tsv`: 100 registry packages plus two disposable local crates, with no missing registry license expressions.

The standalone generator lock is `tools/uniffi-cli/Cargo.lock`, SHA-256 `e25b9d7256fe37a4532458ab36c32f2e6d6a8a8775f53c4a8bfa37d6e46abf80`. Its metadata and inventory are beside it: 80 registry packages plus one disposable local tool, with no missing registry license expressions. The independent audit is `/private/tmp/peer-spec-m0-rust-audit/report.md`: all exact registry versions had matching crates.io checksums, none was yanked, and the OSV exact-version batches returned no known advisory IDs. It also records the notice and MPL file-level obligations. The repository LICENSE covers the local probe crates.

The reviewed SQLite prefix is `/private/tmp/peer-spec-m0-sqlite-current/prefix`. The wrapper audit and SQLite release/source review are in `/private/tmp/peer-spec-m0-rust-audit/report.md`. The first bridge run against rusqlite's locked bundled amalgamation also passed and reported SQLite 3.53.2; its output is `swift-client/run-output.txt`. The final run proves the same bridge and storage behavior after substituting reviewed 3.53.4 without changing either Cargo lock or any registry crate source.

## Reproduction commands

The complete ordinary locked 3.53.2 build/generation/Swift compile/run is captured in `run-bridge-proof.sh`. The final reviewed SQLite build is captured in `run-bridge-proof-sqlite-3.53.4.sh`. Both use the isolated Cargo home and target directories under this probe.

The SQLite override must include all four variables below. With rusqlite's `bundled` feature, `SQLITE3_LIB_DIR`, `SQLITE3_INCLUDE_DIR`, and `SQLITE3_STATIC` alone are ignored because `libsqlite3-sys` selects its bundled branch. `LIBSQLITE3_SYS_USE_PKG_CONFIG=1` is the documented build-script switch that selects its linked-library branch while preserving the lock and crate sources.

```bash
PATH=$HOME/.cargo/bin:/usr/bin:/bin:/usr/sbin:/sbin \
CARGO_HOME=/private/tmp/peer-spec-m0-rust/final/cargo-home \
CARGO_TARGET_DIR=/private/tmp/peer-spec-m0-rust/final/target-sqlite-3.53.4 \
LIBSQLITE3_SYS_USE_PKG_CONFIG=1 \
SQLITE3_LIB_DIR=/private/tmp/peer-spec-m0-sqlite-current/prefix/lib \
SQLITE3_INCLUDE_DIR=/private/tmp/peer-spec-m0-sqlite-current/prefix/include \
SQLITE3_STATIC=1 \
cargo build --workspace --locked --offline
```

```bash
PATH=$HOME/.cargo/bin:/usr/bin:/bin:/usr/sbin:/sbin \
CARGO_HOME=/private/tmp/peer-spec-m0-rust/final/cargo-home \
CARGO_TARGET_DIR=/private/tmp/peer-spec-m0-rust/final/target-sqlite-3.53.4 \
./tools/uniffi-cli/target/debug/peer-spec-uniffi-bindgen generate \
  --language swift --out-dir generated-swift-sqlite-3.53.4 --no-format \
  target-sqlite-3.53.4/debug/libpeer_spec_ffi.dylib
```

```bash
CLANG_MODULE_CACHE_PATH=/private/tmp/peer-spec-m0-rust/final/swift-client/module-cache-3.53.4 \
SWIFT_MODULECACHE_PATH=/private/tmp/peer-spec-m0-rust/final/swift-client/module-cache-3.53.4 \
/Library/Developer/CommandLineTools/usr/bin/swiftc \
  -parse-as-library -swift-version 6 \
  -sdk /Library/Developer/CommandLineTools/SDKs/MacOSX15.2.sdk \
  -I generated-swift-sqlite-3.53.4 \
  -Xcc -fmodule-map-file=generated-swift-sqlite-3.53.4/peer_spec_ffiFFI.modulemap \
  -L target-sqlite-3.53.4/debug -lpeer_spec_ffi \
  generated-swift-sqlite-3.53.4/peer_spec_ffi.swift swift-client/main.swift \
  -o swift-client/peer-spec-bridge-probe-sqlite-3.53.4

DYLD_LIBRARY_PATH=/private/tmp/peer-spec-m0-rust/final/target-sqlite-3.53.4/debug \
  ./swift-client/peer-spec-bridge-probe-sqlite-3.53.4
```

The explicit Clang/Swift module-cache paths keep generated modules inside the disposable probe. The generated UniFFI module map is not auto-discovered from its generated filename by raw `swiftc`, so the compile passes it explicitly with `-Xcc -fmodule-map-file=...`.

## Limits before production

This proof is arm64 and debug-profile only. It does not prove universal binaries, optimized release builds, Rust library placement/signing in the final `.app`, hardened runtime/notarization, upgrade/migration behavior, corrupted-database recovery, concurrent production workloads, or real app shutdown while work is active. It also does not prove end-to-end SwiftUI actions, accessibility, keyboard navigation, WebKit/Markdown rendering, or Mermaid rendering. Those require the production skeleton and its actual view/data paths; the separate CLI native/app-bundle probes cover only their bounded M0 questions.

Production should make the reviewed SQLite source/prefix build deterministic and verify `sqlite_source_id()` in CI or release evidence. It should also preserve third-party notices, decide the local crate license, and make the explicit cancellation handler/object pattern part of the Swift integration rather than assuming generated async calls propagate Swift task cancellation.
