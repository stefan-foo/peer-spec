# Peer Spec M0 CLI app-bundle proof

Date: 2026-09-13 (Europe/Belgrade)

Scope: disposable SwiftPM/AppKit packaging proof using only platform tools and frameworks. No Peer Spec repository files, third-party dependencies, or production skeleton were changed.

## Result

The installed Swift 6.0.3 Command Line Tools can perform this complete local CLI flow:

1. Compile an arm64 native executable with SwiftPM.
2. Assemble a standard macOS `.app` with `Contents/Info.plist`, `Contents/MacOS`, and `Contents/Resources`.
3. Package a nested resource bundle under `Contents/Resources`.
4. Apply an ad-hoc signature with `codesign --sign -`.
5. Pass `codesign --verify --deep --strict` and plist validation.
6. Launch the signed app through Launch Services with `open -W -n`.
7. Load an actual packaged text file through the module's `Bundle.module` accessor, rejecting build-directory fallback.
8. Create and close a native accessory window, write runtime evidence, and terminate without leaving the owned app process.

The passing app is:

```text
/private/tmp/peer-spec-m0-app-bundle/final-package/output/PeerSpecBundleProbe.app
```

## Passing source and assembly

Principal files:

- `final-package/Package.swift`: dependency-free SwiftPM executable package.
- `final-package/Sources/PeerSpecBundleProbe/App.swift`: native app and module-owned `Bundle.module` resource accessor.
- `final-package/Packaging/Info.plist`: application bundle metadata.
- `final-package/Packaging/ResourceInfo.plist`: nested resource bundle metadata.
- `final-package/Packaging/probe.txt`: packaged fixture.
- `final-package/assemble-app.sh`: exact build, layout, sign, and verification flow.

The assembly script uses isolated SwiftPM cache, configuration, security, scratch, and Clang module-cache paths under the probe directory. It does not change user-global configuration.

Core assembly operations:

```sh
CLANG_MODULE_CACHE_PATH="$probe_root/module-cache" swift build \
  --cache-path "$probe_root/spm-cache" \
  --config-path "$probe_root/spm-config" \
  --security-path "$probe_root/spm-security" \
  --scratch-path "$probe_root/.build" \
  --manifest-cache local \
  --disable-keychain --disable-netrc \
  -Xswiftc -module-cache-path -Xswiftc "$probe_root/module-cache" \
  -Xswiftc -parse-as-library -c debug

mkdir -p \
  "$application/Contents/MacOS" \
  "$resource_bundle/Contents/Resources"
cp Packaging/Info.plist "$application/Contents/Info.plist"
cp "$executable" "$application/Contents/MacOS/PeerSpecBundleProbe"
cp Packaging/ResourceInfo.plist "$resource_bundle/Contents/Info.plist"
cp Packaging/probe.txt "$resource_bundle/Contents/Resources/probe.txt"

codesign --force --sign - --timestamp=none "$application"
codesign --verify --deep --strict --verbose=4 "$application"
plutil -lint "$application/Contents/Info.plist"
plutil -lint "$resource_bundle/Contents/Info.plist"
```

The `-parse-as-library` argument supports the disposable target's explicit `@main` entry point. It is not a general production packaging requirement.

## Bundle and signature evidence

Final layout:

```text
PeerSpecBundleProbe.app/
└── Contents/
    ├── Info.plist
    ├── MacOS/
    │   └── PeerSpecBundleProbe
    ├── Resources/
    │   └── PeerSpecBundleProbeResources.bundle/
    │       └── Contents/
    │           ├── Info.plist
    │           └── Resources/
    │               └── probe.txt
    └── _CodeSignature/
        └── CodeResources
```

`file` identifies the executable as a Mach-O 64-bit arm64 executable. Signature inspection reports:

```text
Identifier=local.peerspec.m0.bundle-probe
Format=app bundle with Mach-O thin (arm64)
flags=0x2(adhoc)
Hash type=sha256
Signature=adhoc
TeamIdentifier=not set
Sealed Resources version=2 rules=13 files=2
```

Strict verification output:

```text
PeerSpecBundleProbe.app: valid on disk
PeerSpecBundleProbe.app: satisfies its Designated Requirement
```

Both application and nested resource `Info.plist` files passed `plutil -lint`.

## Launch and resource evidence

Launch command:

```sh
open -W -n \
  /private/tmp/peer-spec-m0-app-bundle/final-package/output/PeerSpecBundleProbe.app \
  --args --proof-output \
  /private/tmp/peer-spec-m0-app-bundle/final-package/launch-results.txt
```

Launch Services returned successfully after the app terminated. The actual running app recorded:

```text
executable=/tmp/peer-spec-m0-app-bundle/final-package/output/PeerSpecBundleProbe.app/Contents/MacOS/PeerSpecBundleProbe
mainBundle=/tmp/peer-spec-m0-app-bundle/final-package/output/PeerSpecBundleProbe.app
moduleBundle=/tmp/peer-spec-m0-app-bundle/final-package/output/PeerSpecBundleProbe.app/Contents/Resources/PeerSpecBundleProbeResources.bundle
resource=/tmp/peer-spec-m0-app-bundle/final-package/output/PeerSpecBundleProbe.app/Contents/Resources/PeerSpecBundleProbeResources.bundle/Contents/Resources/probe.txt
resourceInsideContentsResources=true
payload=Peer Spec bundled resource loaded through Bundle.module.
nativeWindowCreated=true
shutdownRequested=true
```

macOS normalizes `/private/tmp` to `/tmp` in those Foundation URLs; both identify the same app bundle. The app validates that the resolved resource path begins with its running `Bundle.main` path plus `/Contents/Resources/`. A source-tree or `.build` resource therefore cannot produce this success result.

After `open -W` returned, a process-table check found no `PeerSpecBundleProbe.app/Contents/MacOS/PeerSpecBundleProbe` process.

## Synthesized SwiftPM resource-accessor finding

The initial package used SwiftPM's synthesized `Bundle.module` by declaring a target resource. Its generated accessor was:

```swift
let mainPath = Bundle.main.bundleURL
    .appendingPathComponent("PeerSpecBundleProbe_PeerSpecBundleProbe.bundle").path
let buildPath = "/private/tmp/.../.build/.../PeerSpecBundleProbe_PeerSpecBundleProbe.bundle"
let preferredBundle = Bundle(path: mainPath)
let bundle = preferredBundle ?? Bundle(path: buildPath)
```

For a macOS `.app`, `Bundle.main.bundleURL` is the app root, while standard resources reside under `Contents/Resources`. Consequences proved by the disposable attempts:

- Copying only to `Contents/Resources` made the synthesized accessor fall back to `.build`; the app rejected that resource and emitted no success record.
- Adding an app-root symlink to the standard resource location allowed lookup, but `codesign --verify --deep --strict` rejected the app with `unsealed contents present in the bundle root`.

The passing package therefore does not use SwiftPM's synthesized accessor. It defines a module-owned `Bundle.module` that opens `PeerSpecBundleProbeResources.bundle` under `Bundle.main.resourceURL`. The call site still reads through `Bundle.module`, while the packaging script owns the standard app/resource-bundle layout and has no build-path fallback.

This is a material production design input. A future package should keep this explicit resource boundary or adopt a proven app-bundling tool that generates a correct resource accessor. It should not copy SwiftPM's synthesized bundle to the app root or retain an absolute `.build` fallback.

## Hashes

```text
Package.swift                                      8daf1e8eba19108ddde8d257ee705c1122ce17949412f4c79e9a3b22adf0789e
Sources/PeerSpecBundleProbe/App.swift              64425a9f22701e162664c025d60a6693a03096b85277f091335399ab917ae27c
Packaging/Info.plist                               9081fd7f32b8a212538bc701ce37a55124ec6c69a3be8dde1cc7882354f53c37
Packaging/ResourceInfo.plist                       5341d690ef6433981db87801ba7869fbc81757b007e419cb4a88b8ba19c8552d
Packaging/probe.txt                                865b81e27c8205c52711da6943ab52d39f704807708d49f2322367ea3cba31b6
assemble-app.sh                                    dd8689ad6d2e2a00b4755179ffd9ce21c611fb658a07fa3f2e6a55f537c4d541
Contents/MacOS/PeerSpecBundleProbe                 69168037c93a2c915e4804174e1759e7ddb89eff120bc916783101a467f4a0cb
launch-results.txt                                 104c8385d809969eecc0c7fc88e7720dda5e59cd6b3e6dd1f6581cd502135d13
```

## Limits

- Ad-hoc signing proves local code signing and sealed-resource integrity. It does not prove Developer ID signing, hardened runtime, entitlements, notarization, Gatekeeper distribution, update delivery, or App Store packaging.
- The accessory window proves native AppKit startup/render lifecycle only. It is not a UI behavior, accessibility, keyboard, focus, or performance test.
- This does not compile or link a Rust core, universal binary, dynamic library, static archive, C ABI, or generated bindings. It establishes the Swift app shell and bundle boundary that later Rust-linking work must preserve.
- No icon, localization, privacy manifest, document type, URL scheme, login item, helper process, or installer was packaged.
- These results are bounded M0 evidence, not production completion.
