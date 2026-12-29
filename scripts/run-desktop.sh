#!/bin/bash
# Build the Tauri macOS app with packaged assets and the normal application data directory.
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
build_only=false
profile=debug
skip_frontend=false
data_directory="${PEERSPEC_HOME:-$HOME/.peerspec}"
usage() {
  printf 'Usage: %s [--build-only] [--release] [--skip-frontend] [--data-directory PATH]\n' "$0"
}
while test "$#" -gt 0; do
  case "$1" in
    --build-only) build_only=true; shift ;;
    --release) profile=release; shift ;;
    --skip-frontend) skip_frontend=true; shift ;;
    --data-directory)
      if test "$#" -lt 2 || test -z "$2"; then
        printf '%s\n' '--data-directory requires a non-empty path.' >&2
        exit 2
      fi
      data_directory=$2
      shift 2
      ;;
    --help|-h) usage; exit 0 ;;
    *) usage >&2; printf 'Unknown option: %s\n' "$1" >&2; exit 2 ;;
  esac
done
if test "$(uname -s)" != Darwin || test "$(uname -m)" != arm64; then
  printf 'This script requires an Apple Silicon Mac.\n' >&2
  exit 2
fi

cargo_bin=${CARGO_BIN:-$(command -v cargo || true)}
node_bin=${NODE_BIN:-$(command -v node || true)}
for executable in "$cargo_bin" "$node_bin"; do
  if test -z "$executable" || ! test -x "$executable"; then
    printf 'Cargo and Node.js are required; put them on PATH or set CARGO_BIN and NODE_BIN.\n' >&2
    exit 2
  fi
done
case $("$cargo_bin" --version) in
  'cargo 1.98.1 '*) ;;
  *) printf 'Rust 1.98.1 from rust-toolchain.toml is required.\n' >&2; exit 2 ;;
esac
# The locked Vitest and ESLint versions exclude odd-numbered Node 23/25 releases.
"$node_bin" -e 'const [major, minor] = process.versions.node.split(".").map(Number); if (!(major === 22 && minor >= 13 || major === 24 || major >= 26)) { console.error("Node.js 22.13+, 24.x or 26+ is required; found " + process.versions.node); process.exit(2); }'
export PATH="$(dirname -- "$node_bin"):$(dirname -- "$cargo_bin"):$PATH"
command -v npm >/dev/null || { printf 'npm is required.\n' >&2; exit 2; }

cd "$repo_root"
export PYTHONDONTWRITEBYTECODE=1
python3 scripts/dependency-gate.py consistency
python3 scripts/dependency-gate.py npm desktop/package-lock.json
python3 scripts/release-inventory.py verify-renderer
if "$skip_frontend"; then
  test -f desktop/dist/index.html || { printf 'No built frontend; run without --skip-frontend first.\n' >&2; exit 2; }
else
  # Without the earlier build, an npm that does nothing cannot pass it off as a new one.
  rm -rf desktop/dist
  (cd desktop && npm ci --ignore-scripts --no-fund --no-audit && npm run build)
  test -f desktop/dist/index.html || { printf 'The frontend build left no desktop/dist; check %s.\n' "$(command -v npm)" >&2; exit 2; }
fi

target=aarch64-apple-darwin
# All generated files stay in this checkout; native app caches and data are separate.
export CARGO_TARGET_DIR="$repo_root/.build/cargo-desktop-macos"
sqlite_prefix="$repo_root/.build/sqlite-prefix"
"$script_dir/prepare-sqlite.sh" "$sqlite_prefix"
export LIBSQLITE3_SYS_USE_PKG_CONFIG=1
export SQLITE3_LIB_DIR="$sqlite_prefix/lib"
export SQLITE3_INCLUDE_DIR="$sqlite_prefix/include"
export SQLITE3_STATIC=1
PEERSPEC_SQLITE_SOURCE_ID=$(awk -F= '$1 == "SQLITE_SOURCE_ID" { print substr($0, index($0, "=") + 1); exit }' "$sqlite_prefix/BUILD-MANIFEST.txt")
test -n "$PEERSPEC_SQLITE_SOURCE_ID" || { printf 'The reviewed SQLite build has no source ID.\n' >&2; exit 2; }
export PEERSPEC_SQLITE_SOURCE_ID

# The probe and the app must be packaged from the same profile.
if test "$profile" = release; then
  set --
  "$cargo_bin" build --locked --offline --release --target "$target" -p peer-spec-probe
else
  set -- --debug
  "$cargo_bin" build --locked --offline --target "$target" -p peer-spec-probe
fi
stage="$repo_root/.build/desktop-macos/stage"
mkdir -p "$stage"
cp "$CARGO_TARGET_DIR/$target/$profile/peer-spec-probe" "$stage/peer-spec-probe-$target"
# Tauri's bundler includes and ad-hoc signs the probe beside the main executable.
(cd crates/peer-spec-desktop && "$node_bin" "$repo_root/desktop/node_modules/@tauri-apps/cli/tauri.js" \
  build "$@" --bundles app --ci --target "$target" --config tauri.package-macos.conf.json -- --locked --offline)
app="$CARGO_TARGET_DIR/$target/$profile/bundle/macos/PeerSpec.app"
test -x "$app/Contents/MacOS/peer-spec-desktop" || { printf 'Missing app executable: %s\n' "$app" >&2; exit 2; }
test -x "$app/Contents/MacOS/peer-spec-probe" || { printf 'Missing bundled containment probe.\n' >&2; exit 2; }
/usr/bin/codesign --verify --deep --strict "$app"
python3 - "$app/Contents/Info.plist" crates/peer-spec-desktop/local-network.plist <<'PY'
import plistlib
import sys

with open(sys.argv[1], "rb") as bundled, open(sys.argv[2], "rb") as source:
    info = plistlib.load(bundled)
    for key, value in plistlib.load(source).items():
        if info.get(key) != value:
            sys.exit(f"The macOS bundle is missing the configured {key} value.")
PY
python3 scripts/dependency-gate.py bundle "$app"
printf 'Built %s\n' "$app"
if "$build_only"; then exit 0; fi

data_directory=$(python3 - "$data_directory" <<'PY'
from pathlib import Path
import sys
print(Path(sys.argv[1]).resolve())
PY
)
mkdir -p "$data_directory"
printf 'Launching with data directory %s\n' "$data_directory"
open -n "$app" --args --data-directory "$data_directory"
