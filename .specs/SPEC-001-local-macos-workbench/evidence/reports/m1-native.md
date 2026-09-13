# M1 native implementation evidence

Date: 2026-09-13. Scope: production SwiftUI/AppKit UI, FSEvents adapter and contained WebKit reader under `macOS/PeerSpecApp`. These checks establish compilation, platform behavior and a real signed-bundle integration. Programmatic fixture selection and screenshots are rendering evidence; they are not native control interaction.

## Swift 6 build and bridge

`swiftc --version` reported Apple Swift 6.0.3 (`swiftlang-6.0.3.1.10`, clang `1600.0.30.1`) on arm64 macOS. The final UI and actual regenerated UniFFI binding, including the async `Workbench(dataDirectory:)` constructor, passed:

```sh
swiftc -typecheck -swift-version 6 -strict-concurrency=complete \
  -module-cache-path /private/tmp/peer-spec-ui/module-cache-final-2 \
  -I macOS/PeerSpecApp/GeneratedFFI \
  -framework SwiftUI -framework AppKit -framework WebKit -framework CoreServices \
  macOS/PeerSpecApp/Generated/peer_spec_ffi.swift \
  $(find macOS/PeerSpecApp -name '*.swift' -not -path '*/Generated/*' -print | sort)
```

Result: exit 0 with no diagnostics. The final optimized SwiftPM build used `-swift-version 6`, strict concurrency from `Package.swift`, the production Rust dylib and `@executable_path/../Frameworks`; result: `Build of product 'PeerSpecApp' complete! (5.62s)`.

An earlier optimized build exposed a Swift 6.0.3 IRGen crash in an actor-isolated `ReaderMode` method-reference reabstraction thunk. Explicit actor-isolated binding closures avoid that compiler trigger; repeated release `-O` builds pass. Startup path validation remains synchronous and cheap, while Rust construction, migration and recovery now occur in async `start()`. A constructor failure is retained in the native unavailable state and Try Again reruns startup.

## Native lifecycle and FSEvents

A disposable compiled driver used production `ProjectWatchSet`, registered missing root `missing/specs` under its nearest existing parent, then created the directory and a document in one burst:

```text
FSEVENTS_MISSING_PARENT_COALESCED=PASS callbacks=1
```

This verifies parent-watch selection and one callback after the 300 ms quiet period. Window state owns streams and cancellable per-project refresh tasks; changed roots cancel and replace the prior task/generation. Rust owns enumeration and atomic catalog publication.

Document presentation state is keyed by `DocumentKey`. Reader/source positions are separate. The formatted-reader teardown retains the original document-specific `Binding` and the exact `WKWebView` until its final JavaScript scroll read completes; `.id(key)` prevents SwiftUI from reusing a represented view with another document binding during fast navigation. Same-document revision updates retain identity and position.

## Contained renderer

A disposable accessory `WKWebView` loaded the production renderer host and audited packaged Mermaid 11.17.2, DOMPurify 3.4.15 and highlight.js 11.12.0 resources with a nonpersistent data store and only the `peerspec-asset` scheme handler. Native code passed hostile/generated HTML as a `callAsyncJavaScript` argument. Result:

```text
RENDERER_HOST=PASS asset_hits=1
unsafe=false; scriptCount=0; remoteHasHref=false; eventAttribute=false
localHref=peerspec-document:///%6E%65%78%74%2E%6D%64#h-2
highlighted=true; diagramCount=1; directiveRejected=1; handlers=0
```

The CSP denies network, connect, frame, object, media, worker and form capabilities. Sanitization removed source script/event behavior and external navigation, retained only typed document/asset URLs, loaded the captured asset once, highlighted Swift, rendered strict Mermaid and showed a rejected source configuration directive. There are no WebKit message handlers. Probe snapshot: `/private/tmp/peer-spec-ui/renderer-host-snapshot.png`.

## Relocated signed app and real fixture

A generated Swift client seeded isolated storage through the real async bridge with one project containing `.specs/Retry policy` and `specs/Accounts`. It reported:

```text
SEEDED_SPECIFICATIONS=2
SEEDED_READER=table:true mermaid:true outline:1
```

The app bundle was copied outside the checkout to `/private/tmp/peer-spec-ui/relocated-v3/Peer Spec.app`. Independent checks reported a valid strict/deep ad-hoc signature. `otool -L` showed only `@rpath/libpeer_spec_ffi.dylib`; `LC_RPATH` includes `@executable_path/../Frameworks`. No `DYLD_LIBRARY_PATH` or build-tree fallback was used. The build manifest records SQLite 3.53.4 with source ID `2026-07-24 19:02:57 bf7c7f30031888f4e796e429ab3978879485813aaca6f641c7b33e4e09459bcc`.

The relocated executable launched and exited successfully with:

```sh
'/private/tmp/peer-spec-ui/relocated-v3/Peer Spec.app/Contents/MacOS/PeerSpecApp' \
  --data-directory /private/tmp/peer-spec-ui/m1-real-data \
  --validation-specification-title 'Retry policy' \
  --validation-document-path README.md \
  --validation-snapshot /private/tmp/peer-spec-ui/m1-native-window-v3.png \
  --validation-reader-snapshot /private/tmp/peer-spec-ui/m1-reader-webkit.png \
  --validation-reader-dom /private/tmp/peer-spec-ui/m1-reader-dom.json \
  --quit-after-validation
```

Validation mode selected that real discovered specification through `WorkbenchViewModel.select`; ordinary startup still has no automatic selection. It does not synthesize native control events. The active full-window snapshot is 2560×1640 and shows the real project/specification tree, document list and outline. AppKit `cacheDisplay` does not capture WebKit's remote rendering surface, so its reader region is blank in that image. This was checked rather than treated as application output.

After the production `peerSpecRender` promise completed, the embedded web view exported its actual `#document` state and used `WKWebView.takeSnapshot`. `/private/tmp/peer-spec-ui/m1-reader-dom.json` contains the `Retry Policy 🚀` heading, table rows, Swift code and Mermaid labels, with `htmlLength=17258` and `svgCount=1`. `/private/tmp/peer-spec-ui/m1-reader-webkit.png` is the separate 960×1536 native WebKit snapshot. These two artifacts prove the in-app reader rendered; no composite image was created. The run wrote SQLite/object data only below the explicit temporary directory, and the default Peer Spec Application Support database remained absent.

## Remaining native acceptance

`AXIsProcessTrusted()` and `CGPreflightScreenCaptureAccess()` both returned `false` on this host. Therefore no Accessibility-driven click, typing, keyboard, focus or VoiceOver interaction is claimed. The remaining M1 native pilot must grant Accessibility to its CLI driver and exercise Add/Open/New, all search scopes, tree/document selection, Read/Source, outline, root changes and file-event add/rename/delete through public accessibility actions. It must also record keyboard/focus, VoiceOver, light/dark, narrow-window and text-size behavior. The app-owned full-window and WebKit snapshots are truthful rendering evidence, not a substitute for that pilot.
