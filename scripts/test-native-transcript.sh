#!/bin/bash
set -euo pipefail
script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
build_root="$repo_root/.build"
app="$build_root/Transcript Scrolling Test.app"
sources=("$repo_root/macOS/PeerSpecApp/Generated/peer_spec_ffi.swift")
while IFS= read -r source; do
  sources+=("$source")
done < <(rg --files --hidden -g '!.git' -g '*.swift' -g '!PeerSpecApp.swift' -g '!peer_spec_ffi.swift' "$repo_root/macOS/PeerSpecApp" | sort)
sources+=("$repo_root/macOS/PeerSpecAppTests/ConversationFindChecks.swift" "$repo_root/macOS/PeerSpecAppTests/NavigationControlsChecks.swift" "$repo_root/macOS/PeerSpecAppTests/TranscriptScrollingDriver.swift")
ditto "${PEER_SPEC_TEST_BASE_APP:-$build_root/Peer Spec.app}" "$app"
/usr/libexec/PlistBuddy -c 'Set :CFBundleIdentifier local.peerspec.transcript-scrolling-test' "$app/Contents/Info.plist"
/usr/libexec/PlistBuddy -c 'Set :CFBundleName Transcript Scrolling Test' "$app/Contents/Info.plist"
python3 -B "$script_dir/build-native-test.py" -O -swift-version 6 -strict-concurrency=complete \
  -module-cache-path "$build_root/swift-module-cache" \
  -I "$repo_root/macOS/PeerSpecApp/GeneratedFFI" \
  -L "$app/Contents/Frameworks" -lpeer_spec_ffi \
  -Xlinker -rpath -Xlinker '@executable_path/../Frameworks' \
  -framework SwiftUI -framework AppKit -framework WebKit -framework CoreServices \
  "${sources[@]}" -o "$build_root/transcript-scrolling-driver"
cp "$build_root/transcript-scrolling-driver" "$app/Contents/MacOS/PeerSpecApp"
codesign --force --deep --sign - "$app"
"$app/Contents/MacOS/PeerSpecApp" "$@"
