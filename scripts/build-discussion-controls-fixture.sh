#!/bin/bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
build_root="$repo_root/.build"
variant=${PEER_SPEC_FIXTURE_VARIANT:-discussion-controls}
if [[ ! "$variant" =~ ^[a-z][a-z0-9-]*$ ]]; then
  printf 'Fixture variant must contain lowercase letters, digits or hyphens.\n' >&2
  exit 2
fi
app="$build_root/Peer Spec $variant Test.app"
if test "$variant" = discussion-controls; then
  app="$build_root/Discussion Controls Test.app"
fi
library="$build_root/Peer Spec.app/Contents/Frameworks"

if ! test -f "$library/libpeer_spec_ffi.dylib"; then
  printf 'Run scripts/build-app.sh first.\n' >&2
  exit 2
fi

sources=("$repo_root/macOS/PeerSpecApp/Generated/peer_spec_ffi.swift")
while IFS= read -r source; do
  sources+=("$source")
done < <(rg --files --hidden -g '!.git' -g '*.swift' -g '!PeerSpecApp.swift' "$repo_root/macOS/PeerSpecApp" | sort)
sources+=("$repo_root/macOS/PeerSpecAppTests/DiscussionControlsApp.swift")

# A distinct bundle and a fixed app-owned fixture directory avoid the user's application data.
ditto "$build_root/Peer Spec.app" "$app"
# Fixture controls and renderer must come from the same working tree.
cp -R "$repo_root/macOS/PeerSpecApp/Features/Reader/Resources/Renderer/." "$app/Contents/Resources/Renderer/"
/usr/libexec/PlistBuddy -c "Set :CFBundleIdentifier local.peerspec.$variant-test" "$app/Contents/Info.plist"
/usr/libexec/PlistBuddy -c 'Set :CFBundleName Discussion Controls Test' "$app/Contents/Info.plist"
/usr/libexec/PlistBuddy -c 'Set :CFBundleDisplayName Discussion Controls Test' "$app/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Add :PeerSpecFixtureDirectory string $variant-fixture" "$app/Contents/Info.plist"
if test -n "${PEER_SPEC_NATIVE_REVIEW_ROOT:-}"; then
  /usr/libexec/PlistBuddy -c "Add :PeerSpecReviewFixtureRoot string $PEER_SPEC_NATIVE_REVIEW_ROOT" "$app/Contents/Info.plist"
fi
swiftc -O -swift-version 6 -strict-concurrency=complete \
  -module-cache-path "$build_root/swift-module-cache" \
  -I "$repo_root/macOS/PeerSpecApp/GeneratedFFI" \
  -L "$library" -lpeer_spec_ffi \
  -Xlinker -rpath -Xlinker '@executable_path/../Frameworks' \
  -framework SwiftUI -framework AppKit -framework WebKit -framework CoreServices \
  "${sources[@]}" -o "$app/Contents/MacOS/PeerSpecApp"
codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app"
printf 'Built %s\n' "$app"
