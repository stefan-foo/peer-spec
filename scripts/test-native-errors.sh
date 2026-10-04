#!/bin/bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
build_root="$repo_root/.build"
rust_library="$build_root/cargo/aarch64-apple-darwin/release"
generated="$repo_root/macOS/PeerSpecApp/Generated/peer_spec_ffi.swift"
test -f "$generated" && test -f "$rust_library/libpeer_spec_ffi.dylib" || {
  printf 'Run scripts/build-app.sh first.\n' >&2
  exit 2
}

sources=("$generated")
while IFS= read -r source; do sources+=("$source"); done < <(rg --files --hidden -g '!.git' -g '*.swift' -g '!PeerSpecApp.swift' "$repo_root/macOS/PeerSpecApp" | sort)
sources+=("$repo_root/macOS/PeerSpecAppTests/ErrorPresentationDriver.swift")

snapshot_root="$build_root/error-test-sources"
snapshot_sources=()
for source in "${sources[@]}"; do
  destination="$snapshot_root/${source#"$repo_root/"}"
  mkdir -p "$(dirname -- "$destination")"
  if ! cmp -s "$source" "$destination"; then cp -p "$source" "$destination"; fi
  snapshot_sources+=("$destination")
done
snapshot_ffi="$snapshot_root/macOS/PeerSpecApp/GeneratedFFI"
mkdir -p "$snapshot_ffi"
cp "$repo_root/macOS/PeerSpecApp/GeneratedFFI/peer_spec_ffiFFI.h" "$snapshot_ffi/"
cp "$repo_root/macOS/PeerSpecApp/GeneratedFFI/module.modulemap" "$snapshot_ffi/"

python3 -B "$script_dir/build-native-test.py" -O -swift-version 6 -strict-concurrency=complete \
  -module-cache-path "$build_root/swift-module-cache" -I "$snapshot_ffi" \
  -L "$rust_library" -lpeer_spec_ffi -Xlinker -rpath -Xlinker "$rust_library" \
  -framework SwiftUI -framework AppKit -framework WebKit -framework CoreServices \
  "${snapshot_sources[@]}" -o "$build_root/error-presentation-driver"

test_bundle="$build_root/Error Presentation Tests.app"
mkdir -p "$test_bundle/Contents/MacOS" "$test_bundle/Contents/Resources"
cp "$build_root/error-presentation-driver" "$test_bundle/Contents/MacOS/ErrorPresentationTests.next"
mv -f "$test_bundle/Contents/MacOS/ErrorPresentationTests.next" "$test_bundle/Contents/MacOS/ErrorPresentationTests"
rsync -a "$build_root/Peer Spec.app/Contents/Resources/Renderer/" "$test_bundle/Contents/Resources/Renderer/"
cat > "$test_bundle/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>local.peerspec.error-presentation-tests</string>
<key>CFBundleExecutable</key><string>ErrorPresentationTests</string>
<key>CFBundleName</key><string>Error Presentation Tests</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
PLIST
fixture_root=$(mktemp -d "$build_root/error-fixtures.XXXXXX")
trap 'rm -rf "$fixture_root"' EXIT
"$test_bundle/Contents/MacOS/ErrorPresentationTests" "$fixture_root"
