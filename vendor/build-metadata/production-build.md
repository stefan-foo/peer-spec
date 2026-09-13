# Peer Spec M1 packaging evidence

Executed 2026-09-13 on macOS 15.1 (arm64). The package declares macOS 14 as
its minimum deployment target; macOS 15.1 is the validation host.

## Command

From the repository root, after the one-time locked cache setup:

```sh
CARGO_BIN="$HOME/.cargo/bin/cargo" ./scripts/build-app.sh
```

The script ran SQLite, renderer, and Rust notice checks offline, built the
application and isolated UniFFI generator with `--locked --offline`, generated
Swift bindings from the release dylib, built Swift 6 in release mode, staged
local resources and notices, and ad hoc signed the nested dylib, executable,
and app.

Tool versions: Rust/cargo 1.98.1 (`rustc 1.98.1 (48a229cea 2026-09-01)`),
UniFFI 0.32.1, Swift 6.0.3, Apple clang 16.0.0, Python 3.13.3, and OpenSSL
3.5.1.

## Results

- Bundle: `.build/Peer Spec.app`.
- Rust workspace release build, isolated UniFFI generator release build, Swift
  release build, and `cargo fmt --check` completed successfully.
- Nested and deep strict code-signature verification and `Info.plist` lint
  completed successfully.
- The executable links to exactly `@rpath/libpeer_spec_ffi.dylib`; no absolute
  Cargo/deps or `.build` dependency remains. The staged dylib has the same
  `@rpath` install name.
- Renderer resource hashes match `vendor/renderer/manifest.json`; the bundle
  contains no symlink or Node sidecar.
- `vendor/RUST_NOTICES.txt` is copied byte-for-byte: 118 registry packages,
  1,407,288 bytes, SHA-256
  `dbec4518c5dd6a8f703aef90422b36852c46e0aa52f85a2868a2802fbc763cd7`.
  Eleven archives without license files include their exact archived README
  alongside canonical SPDX text; the verifier checks those bytes against the
  offline cache.
- The embedded FFI dylib contains the reviewed SQLite 3.53.4 source ID
  `2026-07-24 19:02:57 bf7c7f30031888f4e796e429ab3978879485813aaca6f641c7b33e4e09459bcc`.
  The final local static archive hash was
  `00b9782c79b09acc48e82586ac7017eceed24e401452a945874daf1f783b3a6a`.
- Build manifest flags: `DYLD_LIBRARY_PATH_REQUIRED=false`,
  `NETWORK_DOWNLOADS=false`, and `NODE_SIDECAR=false`.

Lock evidence: application `Cargo.lock` SHA-256
`1f03731c0d36880cc29cefcf3597eb125e9c9035303f4d1bbbe65a2bcc88866f`;
isolated generator lock SHA-256
`de20a71e79dfdc4d594c89c073d708c697a5cfdf2504e75b923c19e52df63ed9`.
