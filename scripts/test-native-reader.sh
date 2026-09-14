#!/bin/bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
build_root="$repo_root/.build"
renderer="$build_root/Peer Spec.app/Contents/Resources/Renderer"
test -f "$renderer/index.html" || { printf 'Run scripts/build-app.sh first.\n' >&2; exit 2; }

swiftc -O -parse-as-library -swift-version 6 -strict-concurrency=complete \
  -module-cache-path "$build_root/swift-module-cache" \
  -framework SwiftUI -framework AppKit \
  "$repo_root/macOS/PeerSpecApp/Features/Review/ProposalDiff.swift" \
  "$repo_root/macOS/PeerSpecApp/Features/Review/ProposalFlowContent.swift" \
  "$repo_root/macOS/PeerSpecAppTests/ProposalDiffDriver.swift" \
  -o "$build_root/proposal-diff-driver"
"$build_root/proposal-diff-driver"

swiftc -O -parse-as-library -swift-version 6 -strict-concurrency=complete \
  -module-cache-path "$build_root/swift-module-cache" \
  -framework AppKit -framework WebKit \
  "$repo_root/macOS/PeerSpecAppTests/RendererCallbackDriver.swift" \
  -o "$build_root/renderer-callback-driver"
"$build_root/renderer-callback-driver" --renderer-directory "$renderer"
