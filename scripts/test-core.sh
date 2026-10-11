#!/bin/bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
build_root="$repo_root/.build"
sqlite_prefix=${SQLITE_PREFIX:-"$build_root/sqlite-prefix"}

cargo_bin=${CARGO_BIN:-}
if test -z "$cargo_bin"; then
  cargo_bin=$(command -v cargo || true)
fi
if test -z "$cargo_bin" || ! test -x "$cargo_bin"; then
  printf 'cargo is unavailable. Put Rust 1.98.1 on PATH or set CARGO_BIN explicitly.\n' >&2
  exit 2
fi
rustc_bin=${RUSTC_BIN:-}
if test -z "$rustc_bin"; then
  rustc_bin=$(command -v rustc || true)
fi
if test -z "$rustc_bin" || ! test -x "$rustc_bin"; then
  printf 'rustc is unavailable. Put Rust 1.98.1 on PATH or set RUSTC_BIN explicitly.\n' >&2
  exit 2
fi
case $("$cargo_bin" --version) in
  'cargo 1.98.1 '*) ;;
  *) printf 'Rust cargo 1.98.1 is required; got %s\n' "$($cargo_bin --version)" >&2; exit 2 ;;
esac
case $("$rustc_bin" --version) in
  'rustc 1.98.1 '*) ;;
  *) printf 'Rust compiler 1.98.1 is required; got %s\n' "$($rustc_bin --version)" >&2; exit 2 ;;
esac

"$script_dir/prepare-sqlite.sh" "$sqlite_prefix"

export LIBSQLITE3_SYS_USE_PKG_CONFIG=1
export SQLITE3_LIB_DIR="$sqlite_prefix/lib"
export SQLITE3_INCLUDE_DIR="$sqlite_prefix/include"
export SQLITE3_STATIC=1
# libsqlite3-sys searches lib/pkgconfig; exclude system/Homebrew fallback paths.
export PKG_CONFIG_PATH="$sqlite_prefix/lib/pkgconfig"
export PKG_CONFIG_LIBDIR="$sqlite_prefix/lib/pkgconfig"
export PKG_CONFIG_PATH_aarch64_apple_darwin="$PKG_CONFIG_PATH"
export PKG_CONFIG_LIBDIR_aarch64_apple_darwin="$PKG_CONFIG_LIBDIR"
# Storage refuses an SQLite library other than this reviewed build (REQ-072.2).
PEERSPEC_SQLITE_SOURCE_ID=$(awk -F= '$1 == "SQLITE_SOURCE_ID" { print substr($0, index($0, "=") + 1); exit }' "$sqlite_prefix/BUILD-MANIFEST.txt")
test -n "$PEERSPEC_SQLITE_SOURCE_ID" || { printf 'The SQLite build manifest has no SQLITE_SOURCE_ID: %s\n' "$sqlite_prefix/BUILD-MANIFEST.txt" >&2; exit 2; }
export PEERSPEC_SQLITE_SOURCE_ID
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$build_root/cargo-tests}"
export RUSTFLAGS="${RUSTFLAGS:-} -C strip=none"

# Arguments follow cargo test syntax, including an optional -- for harness flags.
# Retain serial execution by default until process-global test state is audited.
select_native_packages=true
for argument in "$@"; do
  case "$argument" in
    --) break ;;
    -p|--package|--package=*|-p?*) select_native_packages=false ;;
  esac
done
export RUST_TEST_THREADS="${RUST_TEST_THREADS:-1}"
cargo_args=(test --manifest-path "$repo_root/Cargo.toml" --locked --offline --target aarch64-apple-darwin)
if "$select_native_packages"; then
  cargo_args+=(-p peer-spec-core -p peer-spec-ffi -p peer-spec-probe)
fi
"$cargo_bin" "${cargo_args[@]}" "$@"
