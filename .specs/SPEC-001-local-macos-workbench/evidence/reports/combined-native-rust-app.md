# Peer Spec M0 combined signed app proof

Date: 2026-09-13

Status: **pass for the bounded combined CLI packaging/runtime check**. This disposable arm64 app closes the gap between the earlier standalone `.app` proof and the earlier Rust/UniFFI client that required `DYLD_LIBRARY_PATH`. It is not a production application, distribution build, or UI pilot.

## Built artifact

```text
/private/tmp/peer-spec-m0-combined-app/dist/Peer Spec Combined M0 Probe.app
```

The standard bundle layout is:

```text
Contents/Info.plist
Contents/MacOS/PeerSpecCombinedProbe
Contents/Frameworks/libpeer_spec_ffi.dylib
Contents/Resources/fixture.md
Contents/_CodeSignature/CodeResources
```

The generated Swift binding/header/module map were byte-identical copies of the already audited 3.53.4 bridge outputs in `/private/tmp/peer-spec-m0-rust/final/generated-swift-sqlite-3.53.4`. The Rust library came from `/private/tmp/peer-spec-m0-rust/final/target-sqlite-3.53.4/debug/libpeer_spec_ffi.dylib`; that prior build used the unchanged audited Cargo lock and reviewed SQLite 3.53.4 static archive.

The packaging copy was changed only as required for bundle loading: `install_name_tool -id @rpath/libpeer_spec_ffi.dylib` replaced its temporary absolute build-path ID. It was then ad-hoc signed. The different source and packaged hashes are expected because install-name rewriting and code signing mutate Mach-O bytes:

```text
source dylib SHA-256:   cfaeb306dcad052f32609902976aea6b21b4b7e856630c893ccf1a116247171f
packaged dylib SHA-256: a380cb907e0a6e0a1571cde2b1f5680b85977a9e04edadb12a3351a057eee7f3
```

## Build, linkage and signing

The exact assembly/compile/sign sequence is in `build-app.sh`. The Swift 6.0.3 compile uses the generated module map and embeds this runtime search path:

```text
LC_RPATH @executable_path/../Frameworks
```

`otool -L` reports the executable dependency as:

```text
@rpath/libpeer_spec_ffi.dylib
```

`otool -D` reports the packaged library ID as the same `@rpath/libpeer_spec_ffi.dylib`. Its other only dynamic dependency is `/usr/lib/libSystem.B.dylib`; there is no system SQLite dependency. Full recorded outputs are:

- `runtime/dylib-id.txt`
- `runtime/dylib-linkage.txt`
- `runtime/executable-linkage.txt`
- `runtime/executable-load-commands.txt`

Signing order was embedded dylib, main executable, then outer `.app`:

```bash
codesign --force --sign - --timestamp=none "$dylib"
codesign --force --sign - --timestamp=none "$executable"
codesign --force --sign - --timestamp=none "$app"
```

Strict verification passed for the embedded dylib and executable. Deep/strict verification passed for the outer bundle before launch and again after launch. Recorded signatures show arm64 thin Mach-O and ad-hoc SHA-256 signatures. The outer application seal includes two resource/code entries. Evidence is in `runtime/{dylib,executable,app}-signature.txt`.

## Launch and runtime result

The actual bundle launched once through Launch Services with both dynamic-library environment overrides explicitly absent:

```bash
env -u DYLD_LIBRARY_PATH -u DYLD_FALLBACK_LIBRARY_PATH \
  /usr/bin/open -n -W \
  '/private/tmp/peer-spec-m0-combined-app/dist/Peer Spec Combined M0 Probe.app' \
  --args \
  --proof-output /private/tmp/peer-spec-m0-combined-app/runtime/launch-result.txt \
  --database /private/tmp/peer-spec-m0-combined-app/runtime/combined.sqlite
```

The process returned exit 0. The app loaded `fixture.md` through `Bundle.main` and rejected any resource path outside its own `Contents/Resources`; no SwiftPM `.build` fallback or resource symlink exists in the bundle. It passed the bundled Unicode Markdown to the Rust parser through generated UniFFI bindings, verified the returned heading/span, then invoked the Rust storage probe through the packaged dylib. Exact app-written output:

```text
combined_app=ok
executable=/tmp/peer-spec-m0-combined-app/dist/Peer Spec Combined M0 Probe.app/Contents/MacOS/PeerSpecCombinedProbe
main_bundle=/tmp/peer-spec-m0-combined-app/dist/Peer Spec Combined M0 Probe.app
resource=/tmp/peer-spec-m0-combined-app/dist/Peer Spec Combined M0 Probe.app/Contents/Resources/fixture.md
resource_inside_contents_resources=true
heading=Bundled Café 🚀
heading_span_utf8=0..<21
sqlite_version=3.53.4
sqlite_source_id=2026-07-24 19:02:57 bf7c7f30031888f4e796e429ab3978879485813aaca6f641c7b33e4e09459bcc
storage=journal_mode:wal,synchronous:2,foreign_keys:1,auto_vacuum:2,rolled_back_parent_count:0,reopened_parent_count:1,reopened_child_count:1
native_window_created=true
shutdown_requested=true
```

macOS canonicalized `/private/tmp` as `/tmp` in the process-reported paths; both identify the same owned bundle. A post-launch process-table check recorded `owned_processes_remaining=0` in `runtime/process-check.txt`.

## Limits

This proves that the audited Rust/UniFFI library with statically included reviewed SQLite 3.53.4 can be embedded, found through an executable-relative rpath, signed in the correct nested order, launched as a native `.app`, called from Swift, and shut down without a build-directory library/resource fallback or `DYLD_LIBRARY_PATH`.

It does not prove release optimization, universal binaries, Developer ID signing, hardened runtime, notarization, Gatekeeper/update delivery, the complete production build script, full application lifecycle recovery, native interaction/accessibility, or M1-M5 behavior. No dependency, Cargo lock, repository file, primitive test matrix, or UI-pilot scope was changed or repeated.
