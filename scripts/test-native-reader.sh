#!/bin/bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
build_root="$repo_root/.build"
renderer="$build_root/Peer Spec.app/Contents/Resources/Renderer"
test -f "$renderer/index.html" || { printf 'Run scripts/build-app.sh first.\n' >&2; exit 2; }

python3 -B "$script_dir/build-native-test.py" -O -parse-as-library -swift-version 6 -strict-concurrency=complete \
  -module-cache-path "$build_root/swift-module-cache" \
  -I "$repo_root/macOS/PeerSpecApp/GeneratedFFI" \
  -L "$build_root/cargo/aarch64-apple-darwin/release" \
  -lpeer_spec_ffi \
  -Xlinker -rpath -Xlinker "$build_root/cargo/aarch64-apple-darwin/release" \
  -framework SwiftUI -framework AppKit \
  "$repo_root/macOS/PeerSpecApp/Generated/peer_spec_ffi.swift" \
  "$repo_root/macOS/PeerSpecApp/App/WorkbenchErrorPresentation.swift" \
  "$repo_root/macOS/PeerSpecApp/Features/Review/ProposalDiff.swift" \
  "$repo_root/macOS/PeerSpecApp/Features/Review/ProposalFlowContent.swift" \
  "$repo_root/macOS/PeerSpecAppTests/ProposalDiffDriver.swift" \
  -o "$build_root/proposal-diff-driver"
"$build_root/proposal-diff-driver"

python3 -B "$script_dir/build-native-test.py" -O -parse-as-library -swift-version 6 -strict-concurrency=complete \
  -module-cache-path "$build_root/swift-module-cache" \
  -framework AppKit -framework WebKit \
  "$repo_root/macOS/PeerSpecAppTests/RendererCallbackDriver.swift" \
  -o "$build_root/renderer-callback-driver"
"$build_root/renderer-callback-driver" --renderer-directory "$renderer"

python3 -B "$script_dir/build-native-test.py" -O -parse-as-library -swift-version 6 -strict-concurrency=complete \
  -module-cache-path "$build_root/swift-module-cache" \
  "$repo_root/macOS/PeerSpecApp/Features/Reader/ReaderAssetRequest.swift" \
  "$repo_root/macOS/PeerSpecAppTests/ReaderAssetRequestDriver.swift" \
  -o "$build_root/reader-asset-request-driver"
"$build_root/reader-asset-request-driver"
