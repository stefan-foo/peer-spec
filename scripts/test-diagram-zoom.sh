#!/bin/bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
build_root="$repo_root/.build"
renderer="$build_root/Peer Spec.app/Contents/Resources/Renderer"
test -f "$renderer/index.html" || { printf 'Run scripts/build-app.sh first.\n' >&2; exit 2; }

python3 -B "$script_dir/build-native-test.py" -O -parse-as-library -swift-version 6 -strict-concurrency=complete \
  -module-cache-path "$build_root/swift-module-cache" \
  -framework AppKit -framework WebKit \
  "$repo_root/macOS/PeerSpecAppTests/DiagramZoomDriver.swift" \
  -o "$build_root/diagram-zoom-driver"
"$build_root/diagram-zoom-driver" --renderer-directory "$renderer"
