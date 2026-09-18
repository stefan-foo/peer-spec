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

swiftc -O -swift-version 6 -strict-concurrency=complete \
  -module-cache-path "$build_root/swift-module-cache" \
  -I "$repo_root/macOS/PeerSpecApp/GeneratedFFI" \
  -L "$rust_library" -lpeer_spec_ffi \
  -Xlinker -rpath -Xlinker "$rust_library" \
  -framework SwiftUI -framework AppKit -framework WebKit -framework CoreServices \
  "${sources[@]}" -o "$build_root/proposal-review-driver"

if test "$#" -eq 0; then
  cargo_bin=${CARGO_BIN:-$(command -v cargo)}
  fixture_root=$(mktemp -d "$build_root/proposal-fixtures.XXXXXX")
  trap 'rm -rf "$fixture_root"' EXIT
  fixtures=()
  for fixture_test in seed_native_proposal_fixture seed_native_proposal_fixture seed_native_proposal_history_fixture; do
    log="$fixture_root/seed-${#fixtures[@]}.log"
    TMPDIR="$fixture_root" "$cargo_bin" test --manifest-path "$repo_root/Cargo.toml" \
      --locked --offline -p peer-spec-core --lib "review::tests::$fixture_test" \
      -- --exact --ignored --nocapture >"$log"
    fixture=$(sed -n 's/^NATIVE_PROPOSAL_FIXTURE=//p' "$log")
    test -d "$fixture" || { cat "$log" >&2; exit 1; }
    fixtures+=("$fixture")
  done
  "$build_root/proposal-review-driver" "${fixtures[@]}"
else
  "$build_root/proposal-review-driver" "$@"
fi
