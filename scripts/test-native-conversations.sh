#!/bin/bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
build_root="$repo_root/.build"
rust_library="$build_root/cargo/aarch64-apple-darwin/release"
generated="$repo_root/macOS/PeerSpecApp/Generated/peer_spec_ffi.swift"

if ! test -f "$generated" || ! test -f "$rust_library/libpeer_spec_ffi.dylib"; then
  printf 'Run scripts/build-app.sh first to generate the matched native bridge.\n' >&2
  exit 2
fi

sources=("$generated")
while IFS= read -r source; do
  sources+=("$source")
done < <(rg --files --hidden -g '!.git' -g '*.swift' -g '!PeerSpecApp.swift' "$repo_root/macOS/PeerSpecApp" | sort)
sources+=("$repo_root/macOS/PeerSpecAppTests/MessageProvenanceChecks.swift" "$repo_root/macOS/PeerSpecAppTests/ProviderSelectionChecks.swift" "$repo_root/macOS/PeerSpecAppTests/SkillCompletionScrollingChecks.swift" "$repo_root/macOS/PeerSpecAppTests/RefinementChecks.swift" "$repo_root/macOS/PeerSpecAppTests/DiscussionDeletionChecks.swift" "$repo_root/macOS/PeerSpecAppTests/InlineDiscussionTabChecks.swift" "$repo_root/macOS/PeerSpecAppTests/QueuedSessionBadgeChecks.swift" "$repo_root/macOS/PeerSpecAppTests/ConversationSessionDriver.swift")

python3 -B "$script_dir/build-native-test.py" -O -swift-version 6 -strict-concurrency=complete \
  -module-cache-path "$build_root/swift-module-cache" \
  -I "$repo_root/macOS/PeerSpecApp/GeneratedFFI" \
  -L "$rust_library" -lpeer_spec_ffi \
  -Xlinker -rpath -Xlinker "$rust_library" \
  -framework SwiftUI -framework AppKit -framework WebKit -framework CoreServices \
  "${sources[@]}" -o "$build_root/conversation-session-driver"
"$build_root/conversation-session-driver" "$@"
