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
while IFS= read -r source; do
  sources+=("$source")
done < <(rg --files --hidden -g '!.git' -g '*.swift' -g '!PeerSpecApp.swift' "$repo_root/macOS/PeerSpecApp" | sort)
sources+=("$repo_root/macOS/PeerSpecAppTests/ProposalReviewDriver.swift")

# Compile a stable snapshot so concurrent authorized edits cannot interrupt swiftc.
snapshot_root="$build_root/proposal-test-sources"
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
  -module-cache-path "$build_root/swift-module-cache" \
  -I "$snapshot_ffi" \
  -L "$rust_library" -lpeer_spec_ffi \
  -Xlinker -rpath -Xlinker "$rust_library" \
  -framework SwiftUI -framework AppKit -framework WebKit -framework CoreServices \
  "${snapshot_sources[@]}" -o "$build_root/proposal-review-driver"

# The production reader resolves its inert renderer from Bundle.main.
test_bundle="$build_root/Proposal Review Tests.app"
mkdir -p "$test_bundle/Contents/MacOS" "$test_bundle/Contents/Resources"
# Replace the executable atomically; an older test may still have its inode mapped.
cp "$build_root/proposal-review-driver" "$test_bundle/Contents/MacOS/ProposalReviewTests.next"
mv -f "$test_bundle/Contents/MacOS/ProposalReviewTests.next" "$test_bundle/Contents/MacOS/ProposalReviewTests"
rsync -a "$build_root/Peer Spec.app/Contents/Resources/Renderer/" "$test_bundle/Contents/Resources/Renderer/"
cat > "$test_bundle/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>local.peerspec.proposal-review-tests</string>
<key>CFBundleExecutable</key><string>ProposalReviewTests</string>
<key>CFBundleName</key><string>Proposal Review Tests</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
PLIST
driver="$test_bundle/Contents/MacOS/ProposalReviewTests"

if test "${1:-}" = "--settings-feedback-only"; then
  fixture_root=$(mktemp -d "$build_root/settings-feedback.XXXXXX")
  trap 'rm -rf "$fixture_root"' EXIT
  "$driver" --settings-feedback-only "$fixture_root"
elif test "${1:-}" = "--editing-coordination-only" || test "${1:-}" = "--activity-startup-only"; then
  fixture_root=$(mktemp -d "$build_root/editing-fixtures.XXXXXX")
  trap 'rm -rf "$fixture_root"' EXIT
  log="$fixture_root/seed.log"
  TMPDIR="$fixture_root" "$script_dir/test-core.sh" -p peer-spec-core --lib agent::scheduling::tests::seed_native_editing_fixture \
    -- --exact --ignored --nocapture >"$log"
  fixture=$(sed -n 's/.*NATIVE_EDITING_FIXTURE=//p' "$log")
  test -d "$fixture" || { cat "$log" >&2; exit 1; }
  "$driver" "$1" "$fixture"
elif test "${1:-}" = "--activity-inline-only"; then
  fixture_root=$(mktemp -d "$build_root/activity-preview-fixtures.XXXXXX")
  trap 'rm -rf "$fixture_root"' EXIT
  log="$fixture_root/seed.log"
  TMPDIR="$fixture_root" "$script_dir/test-core.sh" -p peer-spec-core --lib agent::output::tests::seed_native_activity_preview_fixture \
    -- --exact --ignored --nocapture >"$log"
  fixture=$(sed -n 's/.*NATIVE_PROPOSAL_FIXTURE=//p' "$log")
  test -d "$fixture" || { cat "$log" >&2; exit 1; }
  "$driver" --activity-inline-only "$fixture"
elif test "${1:-}" = "--sequential-run-now-only"; then
  fixture_root=$(mktemp -d "$build_root/sequential-run-now.XXXXXX")
  trap 'rm -rf "$fixture_root"' EXIT
  log="$fixture_root/seed.log"
  TMPDIR="$fixture_root" "$script_dir/test-core.sh" -p peer-spec-core --lib agent::scheduling::tests::seed_native_sequential_run_now_fixture \
    -- --exact --ignored --nocapture >"$log"
  fixture=$(sed -n 's/.*NATIVE_EDITING_FIXTURE=//p' "$log")
  test -d "$fixture" || { cat "$log" >&2; exit 1; }
  "$driver" --sequential-run-now-only "$fixture"
elif test "${1:-}" = "--agent-edits-only"; then
  fixture_root=$(mktemp -d "$build_root/automatic-edit-fixtures.XXXXXX")
  trap 'rm -rf "$fixture_root"' EXIT
  log="$fixture_root/seed.log"
  TMPDIR="$fixture_root" "$script_dir/test-core.sh" -p peer-spec-core --lib agent::output::tests::seed_native_automatic_edit_fixture \
    -- --exact --ignored --nocapture >"$log"
  fixture=$(sed -n 's/.*NATIVE_PROPOSAL_FIXTURE=//p' "$log")
  test -d "$fixture" || { cat "$log" >&2; exit 1; }
  "$driver" --agent-edits-only "$fixture"
elif test "$#" -eq 0; then
  fixture_root=$(mktemp -d "$build_root/proposal-fixtures.XXXXXX")
  trap 'rm -rf "$fixture_root"' EXIT
  fixtures=()
  for fixture_test in seed_native_proposal_fixture seed_native_proposal_fixture seed_native_proposal_history_fixture seed_native_proposal_fixture; do
    log="$fixture_root/seed-${#fixtures[@]}.log"
    TMPDIR="$fixture_root" "$script_dir/test-core.sh" -p peer-spec-core --lib "review::tests::$fixture_test" \
      -- --exact --ignored --nocapture >"$log"
    fixture=$(sed -n 's/.*NATIVE_PROPOSAL_FIXTURE=//p' "$log")
    test -d "$fixture" || { cat "$log" >&2; exit 1; }
    fixtures+=("$fixture")
  done
  "$driver" "${fixtures[@]}"
else
  "$driver" "$@"
fi
