# sqlite-build

Builds the vendored, reviewed SQLite (`vendor/sqlite`) as a static library for one target and prints the environment that core tests and Tauri builds need (SPEC-008 T1.3). Release builds of the core refuse storage without it (`crates/peer-spec-core/src/storage/sqlite_build.rs`).

It is a standalone, std-only Cargo workspace (no dependencies, own `Cargo.lock`), like `tools/uniffi-cli`. It calls the platform toolchain directly:

| Target | Toolchain | Archive |
|---|---|---|
| `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc` | `cl.exe` / `lib.exe` (active developer prompt, or found through `vswhere` + `vcvarsall.bat`) | `lib/sqlite3.lib` |
| `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` | `gcc` / `ar` (`CC`, `AR` override; required for cross builds) | `lib/libsqlite3.a` |
| `aarch64-apple-darwin`, `x86_64-apple-darwin` | `clang -arch` / `ar` / `ranlib` | `lib/libsqlite3.a` |

## Usage

```sh
# Verify the sources, build for the host, print the env (default prefix: .build/sqlite/<target>)
cargo run --release --locked --manifest-path tools/sqlite-build/Cargo.toml -- build

# CI: append the env for later steps
cargo run --release --locked --manifest-path tools/sqlite-build/Cargo.toml -- build --format github-env >> "$GITHUB_ENV"

# Re-print the env of an existing build (re-checks the sources, options and archive SHA-256)
cargo run --release --locked --manifest-path tools/sqlite-build/Cargo.toml -- env --format shell

# Check the sources and the option list only
cargo run --release --locked --manifest-path tools/sqlite-build/Cargo.toml -- verify
```

PowerShell: `... -- build | Invoke-Expression`. Run `sqlite-build` without arguments for all options (`--target`, `--out`, `--repo`, `--crt-static`, `--format shell|powershell|github-env`). Every failure exits with status 2. Diagnostics go to stderr and the environment to stdout.

Printed variables: `PEERSPEC_SQLITE_SOURCE_ID`, `SQLITE3_LIB_DIR`, `SQLITE3_INCLUDE_DIR`, `SQLITE3_STATIC=1`, `LIBSQLITE3_SYS_USE_PKG_CONFIG=1`.

MSVC builds capture the `vcvarsall.bat` environment as UTF-16 (`cmd /u`), so non-ASCII paths survive, and refuse text that is not valid UTF-16. They use `/MD`, the Rust default. Pass `--crt-static` (`/MT`) only for Rust builds with `+crt-static`.

## What it checks

- Before compiling, it checks `sqlite3.c`, `sqlite3.h` and `sqlite3ext.h` against the SHA-256 values in `vendor/sqlite/SOURCE-MANIFEST.txt`. It also checks the SHA3-256 of `sqlite3.c`, the version number in the header and the source ID. Any mismatch stops the build before it compiles anything. The verified bytes are kept in memory and written to `<out>/obj/sqlite3.c` and `<out>/include/sqlite3.h` / `sqlite3ext.h`; the compiler reads those copies (include path: `<out>/include`), so it compiles exactly the bytes that were hashed, not a second read of `vendor/sqlite`.
- `reviewed-options.txt` must contain `SQLITE_OMIT_LOAD_EXTENSION=1`, `SQLITE_DEFAULT_DEFENSIVE=1` and `SQLITE_TRUSTED_SCHEMA=0`. It must also list exactly the same definitions as the `flags=( ... )` block in `scripts/compile-sqlite.sh` (see below).
- The archive must not contain the byte strings `sqlite3_load_extension` or `sqlite3_enable_load_extension`. This is a substring search of the whole archive, stricter than an export check (a mention in a string or debug record also fails); it fails closed.
- `env` verifies the vendored sources and the option list again and stops (exit 2, "rebuild with `sqlite-build build`") if the prefix was built for another target, or if `BUILD-MANIFEST.txt` records a different `SQLITE_SOURCE_ID`, `SQLITE3_C_SHA3_256` or option list (`SQLITE3_OPTIONS`) than the current reviewed inputs, or if its archive's SHA-256 does not match. The printed `SQLITE3_LIB_DIR` and `SQLITE3_INCLUDE_DIR` are derived from `--out`, the prefix that was actually checked; `env` refuses if the manifest records different directories (for example after the prefix was moved).
- The output prefix must not contain whitespace: `lib/pkgconfig/sqlite3.pc` cannot quote it, so `build` refuses such an `--out` before writing anything.

## Compile options

`reviewed-options.txt` holds the reviewed `-D` definitions, one per line, and is the single source of truth for this tool. Each toolchain sets the optimization level and target flags itself.

Until a Mac session switches the macOS app build to this tool, `scripts/compile-sqlite.sh` keeps its own copy of the list. Change both in the same commit. Otherwise the tool stops with a message that shows both lists.

## Updating SQLite

1. Download the official amalgamation zip and check its SHA-256 against the value published on sqlite.org.
2. Replace `vendor/sqlite/sqlite3.c`, `sqlite3.h` and `sqlite3ext.h` with the files from the zip, byte for byte. `vendor/**` is `-text` in `.gitattributes`, so line endings are kept.
3. Update `vendor/sqlite/SOURCE-MANIFEST.txt`: version, version number, source ID (`SQLITE_SOURCE_ID` in `sqlite3.h`), archive URL and SHA-256, and the SHA-256 of each file plus the SHA3-256 of `sqlite3.c`. For example, use `sha256sum` and `openssl dgst -sha3-256`, or `Get-FileHash` on Windows.
4. Run `sqlite-build verify`, then `build` on each target.
5. Run the core tests in release mode, so the startup assertion checks the linked library.
6. Update the dependency and licence records the repository keeps for vendored inputs.
