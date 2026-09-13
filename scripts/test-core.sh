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

if ! test -f "$sqlite_prefix/lib/libsqlite3.a" || ! test -f "$sqlite_prefix/include/sqlite3.h"; then
  "$script_dir/prepare-sqlite.sh" "$sqlite_prefix"
fi

export LIBSQLITE3_SYS_USE_PKG_CONFIG=1
export SQLITE3_LIB_DIR="$sqlite_prefix/lib"
export SQLITE3_INCLUDE_DIR="$sqlite_prefix/include"
export SQLITE3_STATIC=1
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$build_root/cargo-tests}"
export RUSTFLAGS="${RUSTFLAGS:-} -C strip=none"

"$cargo_bin" test \
  --manifest-path "$repo_root/Cargo.toml" \
  --workspace --locked --offline --target aarch64-apple-darwin \
  -- --test-threads=1
