#!/bin/bash
set -euo pipefail
script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
app="$repo_root/.build/Inline Review Study.app"
mkdir -p "$app/Contents/MacOS"
swiftc -O -parse-as-library -swift-version 6 -strict-concurrency=complete \
  -module-cache-path "$repo_root/.build/swift-module-cache" \
  -framework SwiftUI -framework AppKit \
  "$repo_root/.specs/SPEC-001-local-macos-workbench/evidence/prototypes/InlineReviewStudy.swift" \
  -o "$app/Contents/MacOS/InlineReviewStudy"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>InlineReviewStudy</string>
<key>CFBundleIdentifier</key><string>local.peerspec.inline-review-study</string>
<key>CFBundleName</key><string>Inline Review Study</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>LSMinimumSystemVersion</key><string>14.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - "$app"
codesign --verify --strict "$app"
printf 'Built %s\n' "$app"
