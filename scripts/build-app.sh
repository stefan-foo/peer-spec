#!/bin/bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
build_root="$repo_root/.build"
sqlite_prefix="$build_root/sqlite-prefix"
rust_target="$build_root/cargo/aarch64-apple-darwin/release"
generator_target="$build_root/uniffi-cli"
swift_scratch="$build_root/swift"
swift_module_cache="$build_root/swift-module-cache"
app_output=${PEER_SPEC_APP_OUTPUT:-"$build_root/Peer Spec.app"}

for command_name in clang swift swiftc codesign install_name_tool otool openssl python3; do
  command -v "$command_name" >/dev/null 2>&1 || {
    printf '%s is required; install the macOS Command Line Tools.\n' "$command_name" >&2
    exit 2
  }
done

# Resolve parent traversals and symlinks before the later replacement of an
# existing app bundle. A lexical .build prefix does not establish containment.
app_output=$(python3 - "$build_root" "$app_output" <<'PY_OUTPUT'
from pathlib import Path
import sys

root = Path(sys.argv[1]).resolve()
output = Path(sys.argv[2]).resolve()
if output == root or root not in output.parents or output.suffix != ".app":
    raise SystemExit("App output must be an .app bundle inside .build: " + str(output))
print(output)
PY_OUTPUT
)

cargo_bin=${CARGO_BIN:-}
if test -z "$cargo_bin"; then
  cargo_bin=$(command -v cargo || true)
fi
if test -z "$cargo_bin"; then
  printf 'cargo is unavailable. Put Rust 1.98.1 on PATH or set CARGO_BIN explicitly.\n' >&2
  exit 2
fi
cargo_bin_dir=$(cd -- "$(dirname -- "$cargo_bin")" && pwd)
export PATH="$cargo_bin_dir:$PATH"
# UniFFI invokes Cargo metadata internally; preserve offline mode in child Cargo calls too.
export CARGO_NET_OFFLINE=true

"$script_dir/prepare-sqlite.sh" "$sqlite_prefix"
# Renderer manifest, licence inventory, notices and SBOM for this target (SPEC-008 T5.1). The
# inventory reads the locked crates' .crate archives from the offline Cargo cache
# (`cargo fetch --locked` fills it) and fails on a checksum or licence-text problem.
release_output="$build_root/release/aarch64-apple-darwin"
python3 "$script_dir/release-inventory.py" verify-renderer
python3 "$script_dir/release-inventory.py" all --target aarch64-apple-darwin --cargo "$cargo_bin" --out "$release_output"

export LIBSQLITE3_SYS_USE_PKG_CONFIG=1
export SQLITE3_LIB_DIR="$sqlite_prefix/lib"
export SQLITE3_INCLUDE_DIR="$sqlite_prefix/include"
export SQLITE3_STATIC=1
# libsqlite3-sys searches lib/pkgconfig; exclude system/Homebrew fallback paths.
export PKG_CONFIG_PATH="$sqlite_prefix/lib/pkgconfig"
export PKG_CONFIG_LIBDIR="$sqlite_prefix/lib/pkgconfig"
export PKG_CONFIG_PATH_aarch64_apple_darwin="$PKG_CONFIG_PATH"
export PKG_CONFIG_LIBDIR_aarch64_apple_darwin="$PKG_CONFIG_LIBDIR"
# Storage refuses an SQLite library other than this reviewed build (REQ-072.2).
PEERSPEC_SQLITE_SOURCE_ID=$(awk -F= '$1 == "SQLITE_SOURCE_ID" { print substr($0, index($0, "=") + 1); exit }' "$sqlite_prefix/BUILD-MANIFEST.txt")
test -n "$PEERSPEC_SQLITE_SOURCE_ID" || { printf 'The SQLite build manifest has no SQLITE_SOURCE_ID: %s\n' "$sqlite_prefix/BUILD-MANIFEST.txt" >&2; exit 2; }
export PEERSPEC_SQLITE_SOURCE_ID
export CARGO_TARGET_DIR="$build_root/cargo"
export RUSTFLAGS="${RUSTFLAGS:-} -C strip=none"

"$cargo_bin" build \
  --manifest-path "$repo_root/Cargo.toml" \
  -p peer-spec-ffi -p peer-spec-probe --locked --offline --release --target aarch64-apple-darwin

"$cargo_bin" fmt --manifest-path "$repo_root/Cargo.toml" --all -- --check

"$cargo_bin" build \
  --manifest-path "$repo_root/tools/uniffi-cli/Cargo.toml" \
  --locked --offline --release \
  --target-dir "$generator_target"
generator="$generator_target/release/peer-spec-uniffi-bindgen"
test -x "$generator" || { printf 'UniFFI generator was not built: %s\n' "$generator" >&2; exit 2; }

rust_dylib="$rust_target/libpeer_spec_ffi.dylib"
test -f "$rust_dylib" || { printf 'Rust FFI dylib was not built: %s\n' "$rust_dylib" >&2; exit 2; }
# The containment probe (SPEC-008 T1.24) ships beside the app executable, where the core finds it.
probe="$rust_target/peer-spec-probe"
test -x "$probe" || { printf 'Containment probe was not built: %s\n' "$probe" >&2; exit 2; }

staging="$build_root/generated-swift"
rm -rf "$staging"
mkdir -p "$staging"
"$generator" generate \
  --language swift \
  --out-dir "$staging" \
  --no-format \
  "$rust_dylib"

for generated in peer_spec_ffi.swift peer_spec_ffiFFI.h peer_spec_ffiFFI.modulemap; do
  test -f "$staging/$generated" || {
    printf 'UniFFI did not generate %s\n' "$generated" >&2
    exit 2
  }
done

generated_swift_dir="$repo_root/macOS/PeerSpecApp/Generated"
generated_ffi_dir="$repo_root/macOS/PeerSpecApp/GeneratedFFI"
mkdir -p "$generated_swift_dir" "$generated_ffi_dir"
# Preserve mtimes so identical generated bindings do not invalidate SwiftPM.
for mapping in "peer_spec_ffi.swift:$generated_swift_dir/peer_spec_ffi.swift" \
               "peer_spec_ffiFFI.h:$generated_ffi_dir/peer_spec_ffiFFI.h" \
               "peer_spec_ffiFFI.modulemap:$generated_ffi_dir/module.modulemap"; do
  source_name=${mapping%%:*}
  destination=${mapping#*:}
  if ! cmp -s "$staging/$source_name" "$destination"; then
    cp "$staging/$source_name" "$destination"
  fi
done

test -f "$repo_root/renderer/index.html" || {
  printf 'Native renderer host resource is missing: renderer/index.html\n' >&2
  exit 2
}
test -f "$repo_root/renderer/renderer.js" || {
  printf 'Native renderer host resource is missing: renderer/renderer.js\n' >&2
  exit 2
}
test -f "$repo_root/renderer/hosts/webkit.js" || {
  printf 'Native renderer host resource is missing: renderer/hosts/webkit.js\n' >&2
  exit 2
}
test -f "$repo_root/renderer/protocol.json" || {
  printf 'Renderer protocol is missing: renderer/protocol.json (regenerate with PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1 ./scripts/test-core.sh -p peer-spec-core renderer_protocol)\n' >&2
  exit 2
}

swift_args=(
  build
  --product PeerSpecApp
  --configuration release
  --scratch-path "$swift_scratch"
  --cache-path "$build_root/swift-cache"
  --config-path "$build_root/swift-config"
  --security-path "$build_root/swift-security"
  --manifest-cache local
  --disable-keychain
  --disable-netrc
  --disable-automatic-resolution
  --disable-sandbox
  -Xswiftc -swift-version
  -Xswiftc 6
  -Xswiftc -module-cache-path
  -Xswiftc "$swift_module_cache"
  -Xlinker "-L$rust_target"
  -Xlinker -lpeer_spec_ffi
  -Xlinker -rpath
  -Xlinker '@executable_path/../Frameworks'
)
mkdir -p "$swift_module_cache"
CLANG_MODULE_CACHE_PATH="$swift_module_cache" \
SWIFT_MODULECACHE_PATH="$swift_module_cache" \
swift "${swift_args[@]}"

swift_bin_path=$(CLANG_MODULE_CACHE_PATH="$swift_module_cache" SWIFT_MODULECACHE_PATH="$swift_module_cache" \
  swift build \
    --product PeerSpecApp \
    --configuration release \
    --scratch-path "$swift_scratch" \
    --cache-path "$build_root/swift-cache" \
    --config-path "$build_root/swift-config" \
    --security-path "$build_root/swift-security" \
    --manifest-cache local \
    --disable-keychain --disable-netrc --disable-automatic-resolution \
    --disable-sandbox --show-bin-path)
executable="$swift_bin_path/PeerSpecApp"
test -x "$executable" || { printf 'SwiftPM did not produce PeerSpecApp: %s\n' "$executable" >&2; exit 2; }

rm -rf "$app_output"
contents="$app_output/Contents"
mkdir -p "$contents/MacOS" "$contents/Frameworks" "$contents/Resources"
cp "$repo_root/scripts/PeerSpecInfo.plist" "$contents/Info.plist"
cp "$executable" "$contents/MacOS/PeerSpecApp"
cp "$probe" "$contents/MacOS/peer-spec-probe"
cp "$rust_dylib" "$contents/Frameworks/libpeer_spec_ffi.dylib"

install_name_tool -id '@rpath/libpeer_spec_ffi.dylib' "$contents/Frameworks/libpeer_spec_ffi.dylib"
# SwiftPM may record the exact release/deps path instead of the target root
# path. Relocate every absolute reference to this private dylib before signing;
# the bundle must not depend on the checkout or SwiftPM build tree.
while IFS= read -r linked_name; do
  case "$linked_name" in
    /*/libpeer_spec_ffi.dylib)
      install_name_tool -change "$linked_name" '@rpath/libpeer_spec_ffi.dylib' "$contents/MacOS/PeerSpecApp"
      ;;
  esac
done < <(otool -L "$contents/MacOS/PeerSpecApp" | sed -n '2,$s/^[[:space:]]*//p' | sed 's/ (.*$//')

if otool -L "$contents/MacOS/PeerSpecApp" | sed -n '2,$s/^[[:space:]]*//p' | sed 's/ (.*$//' | grep -E '^/.*libpeer_spec_ffi\.dylib$'; then
  printf 'Absolute libpeer_spec_ffi.dylib reference remains in the app executable.\n' >&2
  exit 2
fi
if otool -L "$contents/MacOS/PeerSpecApp" | sed -n '2,$p' | grep -Fq "$build_root"; then
  printf 'Build-tree dependency remains in the app executable.\n' >&2
  exit 2
fi
if ! otool -L "$contents/MacOS/PeerSpecApp" | grep -Fq '@rpath/libpeer_spec_ffi.dylib'; then
  printf 'Expected @rpath/libpeer_spec_ffi.dylib linkage is missing from the app executable.\n' >&2
  exit 2
fi

renderer_source="$repo_root/renderer"
mkdir -p "$contents/Resources/Renderer/vendor" "$contents/Resources/THIRD_PARTY_NOTICES/rust" "$contents/Resources/THIRD_PARTY_NOTICES/build-metadata"
cp -R "$renderer_source/." "$contents/Resources/Renderer/"
cp -R "$repo_root/vendor/renderer/vendor/." "$contents/Resources/Renderer/vendor/"
cp -R "$repo_root/vendor/renderer/licenses/." "$contents/Resources/THIRD_PARTY_NOTICES/"
cp "$release_output/RUST_NOTICES.txt" "$contents/Resources/THIRD_PARTY_NOTICES/rust/RUST_NOTICES.txt"
cp "$release_output/THIRD_PARTY_NOTICES.txt" "$contents/Resources/THIRD_PARTY_NOTICES/third-party-notices.txt"
cp "$release_output/sbom.cdx.json" "$contents/Resources/THIRD_PARTY_NOTICES/sbom.cdx.json"
cp -R "$repo_root/vendor/build-metadata/." "$contents/Resources/THIRD_PARTY_NOTICES/build-metadata/"
cp "$repo_root/THIRD_PARTY_NOTICES.md" "$contents/Resources/THIRD_PARTY_NOTICES/THIRD_PARTY_NOTICES.md"
cp "$repo_root/vendor/sqlite/NOTICE.md" "$contents/Resources/THIRD_PARTY_NOTICES/sqlite-NOTICE.md"
cp "$repo_root/vendor/sqlite/libsqlite3-sys-wrapper-LICENSE" "$contents/Resources/THIRD_PARTY_NOTICES/libsqlite3-sys-wrapper-LICENSE"

if find "$contents/Resources" -type l -print -quit | grep -q .; then
  printf 'Resource symlink detected; refusing to sign the bundle.\n' >&2
  exit 2
fi

codesign --force --sign - --timestamp=none "$contents/Frameworks/libpeer_spec_ffi.dylib"
codesign --force --sign - --timestamp=none "$contents/MacOS/peer-spec-probe"
codesign --force --sign - --timestamp=none "$contents/MacOS/PeerSpecApp"
codesign --force --sign - --timestamp=none "$app_output"
codesign --verify --strict --verbose=4 "$contents/Frameworks/libpeer_spec_ffi.dylib"
codesign --verify --strict --verbose=4 "$contents/MacOS/PeerSpecApp"
codesign --verify --deep --strict --verbose=4 "$app_output"
plutil -lint "$contents/Info.plist"

otool -L "$contents/MacOS/PeerSpecApp" > "$build_root/app-linkage.txt"
otool -L "$contents/Frameworks/libpeer_spec_ffi.dylib" > "$build_root/ffi-linkage.txt"
cat > "$build_root/app-build-manifest.txt" <<MANIFEST
APPLICATION=$app_output
RUST_TOOLCHAIN=1.98.1
UNIFFI=0.32.1
SWIFT_LANGUAGE=6
SQLITE_VERSION=$(awk -F= '$1 == "SQLITE_VERSION" { print substr($0, index($0, "=") + 1); exit }' "$sqlite_prefix/BUILD-MANIFEST.txt")
SQLITE_SOURCE_ID=$(awk -F= '$1 == "SQLITE_SOURCE_ID" { print substr($0, index($0, "=") + 1); exit }' "$sqlite_prefix/BUILD-MANIFEST.txt")
SQLITE_ARCHIVE_SHA256=$(awk -F= '$1 == "SQLITE3_ARCHIVE_SHA256" { print substr($0, index($0, "=") + 1); exit }' "$sqlite_prefix/BUILD-MANIFEST.txt")
RESOURCE_ROOT=$contents/Resources
DYLD_LIBRARY_PATH_REQUIRED=false
NETWORK_DOWNLOADS=false
NODE_SIDECAR=false
MANIFEST
printf 'Built and signed %s\n' "$app_output"
