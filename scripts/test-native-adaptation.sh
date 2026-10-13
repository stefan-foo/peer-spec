#!/bin/bash
set -euo pipefail
if [[ $# -gt 1 || ($# -eq 1 && "$1" != --without-palette-focus && "$1" != --activity-settings-only) ]]; then
  printf 'Usage: %s [--without-palette-focus | --activity-settings-only]\n' "$0" >&2
  exit 2
fi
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
while IFS= read -r source; do sources+=("$source"); done < <(
  rg --files --hidden -g '!.git' -g '*.swift' -g '!PeerSpecApp.swift' -g '!**/Generated/**' "$repo_root/macOS/PeerSpecApp" | sort
)
sources+=("$repo_root/macOS/PeerSpecAppTests/NativeAdaptationDriver.swift")
# Match the existing native test cache and stable-source workflow.
snapshot_root="$build_root/adaptation-test-sources"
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
  "${snapshot_sources[@]}" -o "$build_root/native-adaptation-driver"
# The real reader and thread windows load the renderer from Bundle.main.
test_bundle="$build_root/Native Adaptation Tests.app"
mkdir -p "$test_bundle/Contents/MacOS" "$test_bundle/Contents/Resources"
cp "$build_root/native-adaptation-driver" "$test_bundle/Contents/MacOS/NativeAdaptationTests.next"
mv -f "$test_bundle/Contents/MacOS/NativeAdaptationTests.next" "$test_bundle/Contents/MacOS/NativeAdaptationTests"
cp "$build_root/peer-spec-probe" "$test_bundle/Contents/MacOS/peer-spec-probe"
rsync -a "$build_root/Peer Spec.app/Contents/Resources/Renderer/" "$test_bundle/Contents/Resources/Renderer/"
cat > "$test_bundle/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>local.peerspec.native-adaptation-tests</string>
<key>CFBundleExecutable</key><string>NativeAdaptationTests</string>
<key>CFBundleName</key><string>Native Adaptation Tests</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
PLIST
codesign --force --deep --sign - "$test_bundle"
fixture_root=$(mktemp -d "$build_root/adaptation-fixtures.XXXXXX")
trap 'rm -rf "$fixture_root"' EXIT
log="$fixture_root/seed.log"
TMPDIR="$fixture_root" "$script_dir/test-core.sh" -p peer-spec-core --lib review::tests::seed_native_proposal_fixture \
  -- --exact --ignored --nocapture >"$log"
fixture=$(sed -n 's/.*NATIVE_PROPOSAL_FIXTURE=//p' "$log")
test -d "$fixture" || { cat "$log" >&2; exit 1; }
# Launch through Launch Services; the default mode requires foreground focus.
# Headless CI explicitly skips the palette check with --without-palette-focus.
# `open` does not propagate the application's exit status, so require its explicit
# completion receipt; a crash or thrown error cannot make this script pass.
native_output="$fixture_root/native-output.log"
native_error="$fixture_root/native-error.log"
if [[ "${1:-}" == --without-palette-focus || "${1:-}" == --activity-settings-only ]]; then
  "$test_bundle/Contents/MacOS/NativeAdaptationTests" "$fixture" "$build_root" "$@" >"$native_output" 2>"$native_error" || {
    cat "$native_output" "$native_error"
    exit 1
  }
else
  open -n -W --stdout "$native_output" --stderr "$native_error" "$test_bundle" --args "$fixture" "$build_root"
fi
cat "$native_output" "$native_error"
rg -q '^NATIVE_ADAPTATION_RESULT=PASS$' "$native_output"
