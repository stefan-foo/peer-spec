#!/bin/bash
set -euo pipefail
script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
build_root="$repo_root/.build"
app="$build_root/Project Ordering Test.app"
sources=("$repo_root/macOS/PeerSpecApp/Generated/peer_spec_ffi.swift")
while IFS= read -r source; do
  sources+=("$source")
done < <(rg --files --hidden -g '!.git' -g '*.swift' -g '!PeerSpecApp.swift' -g '!peer_spec_ffi.swift' "$repo_root/macOS/PeerSpecApp" | sort)
sources+=("$repo_root/macOS/PeerSpecAppTests/ProjectOrderingDriver.swift")
ditto "$build_root/Peer Spec.app" "$app"
/usr/libexec/PlistBuddy -c 'Set :CFBundleIdentifier local.peerspec.project-ordering-test' "$app/Contents/Info.plist"
/usr/libexec/PlistBuddy -c 'Set :CFBundleName Project Ordering Test' "$app/Contents/Info.plist"
python3 -B "$script_dir/build-native-test.py" -O -swift-version 6 -strict-concurrency=complete \
  -module-cache-path "$build_root/swift-module-cache" \
  -I "$repo_root/macOS/PeerSpecApp/GeneratedFFI" \
  -L "$app/Contents/Frameworks" -lpeer_spec_ffi \
  -Xlinker -rpath -Xlinker '@executable_path/../Frameworks' \
  -framework SwiftUI -framework AppKit -framework WebKit -framework CoreServices \
  "${sources[@]}" -o "$build_root/project-ordering-driver"
cp "$build_root/project-ordering-driver" "$app/Contents/MacOS/PeerSpecApp"
codesign --force --deep --sign - "$app"
"$app/Contents/MacOS/PeerSpecApp" "$@"
