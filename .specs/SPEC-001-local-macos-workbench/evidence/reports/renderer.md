# Peer Spec M0 renderer primitive feasibility

Date: 2026-09-13

This is a disposable M0 feasibility probe. It is not the production renderer,
production schema, or a completion claim for the application.

## Inputs and versions

- Swift compiler: Apple Swift 6.0.3 (`swift-driver 1.115.1`, target
  `arm64-apple-macosx15.0`).
- Node used to inspect the staged resources: v23.10.0.
- Mermaid: 11.17.2.
- DOMPurify: 3.4.15.
- highlight.js: 11.12.0.
- The three JavaScript packages came from the audited dependency tree at
  `/private/tmp/peer-spec-m0-dependencies/node_modules`; the parent recorded
  `npm ci --ignore-scripts` and `npm audit` with zero vulnerabilities. The
  probe includes license/notice resources, including Mermaid's ELK.js EPL-2.0
  notice and khroma's MIT notice.

## Execution

The native fixture was compiled with:

```text
swiftc -swift-version 6 -strict-concurrency=complete -parse-as-library \
  -module-cache-path /private/tmp/peer-spec-m0-renderer/swift-module-cache \
  /private/tmp/peer-spec-m0-renderer/RendererProbe.swift \
  -o /private/tmp/peer-spec-m0-renderer/RendererProbe \
  -framework AppKit -framework WebKit
```

The actual AppKit/WebKit run was:

```text
/private/tmp/peer-spec-m0-renderer/RendererProbe /private/tmp/peer-spec-m0-renderer \
  > /private/tmp/peer-spec-m0-renderer/final-run.txt 2>&1
```

The command exited 0 and ended with `RESULT PASS`. The complete native log and
machine-readable result are in `final-run.txt` and `runtime-results.json`.

## Fixture behavior

`RendererProbe.swift` loads packaged local resources into a WKWebView with a
nonpersistent data store. JavaScript is enabled only for the packaged
renderer, automatic window opening is disabled, and no script message handler
or privileged native bridge is installed. The navigation delegate permits only
`file:` URLs below the packaged resource root and cancels other top-level
navigation.

`index.html` applies a deny-by-default CSP:

```text
default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline';
img-src 'self' data:; font-src 'self'; connect-src 'none'; object-src 'none';
frame-src 'none'; base-uri 'none'; form-action 'none'
```

The JavaScript fixture renders valid Mermaid with global `htmlLabels: false`,
`securityLevel: "strict"`, an explicit light theme, and then sanitizes the
SVG with DOMPurify while forbidding `script`, `foreignObject`, event handlers,
and URL-bearing attributes. It also checks an invalid Mermaid graph, a source
config attempt to loosen security, escaped raw HTML, Swift syntax highlighting,
and the absence of bound interactions.

For network behavior, the test creates a temporary loopback TCP sentinel. A
positive-control native connection reaches it once. A renderer `fetch` to the
same URL is rejected by CSP and reaches it zero times. The sentinel is closed
before successful exit. A remote top-level navigation is also cancelled by the
native policy.

## Exact result

The final result contains these material values:

```json
{
  "ready": true,
  "localResources": { "mermaid": true, "domPurify": true, "highlightJS": true },
  "privilegedBridgeHandlers": 0,
  "sourceScriptExecuted": false,
  "validMermaid": {
    "rendered": true,
    "rawLabelsSurvive": true,
    "cleanLabelsSurvive": true,
    "visibleLabels": true,
    "cleanUnsafe": false,
    "interactionsBound": false
  },
  "invalidMermaid": { "rendered": false, "rejected": true },
  "sourceConfigAttempt": {
    "rendered": true,
    "rawLabelsSurvive": true,
    "cleanLabelsSurvive": true,
    "visibleLabels": true,
    "cleanUnsafe": false,
    "sourceScriptStillFalse": true,
    "interactionsBound": false
  },
  "sanitizedSVG": {
    "renderedSVG": true,
    "removedScript": true,
    "removedEventAttribute": true
  },
  "highlighting": {
    "version": "11.12.0",
    "classApplied": true,
    "producedMarkup": true,
    "sourceStillText": true
  },
  "blockedNetwork": {
    "fetchRejected": true,
    "loopbackFetchRejected": true,
    "cspConnectViolation": true,
    "cspScriptViolation": true,
    "cspDataScriptErrored": true,
    "remoteImageErrored": true,
    "remoteScriptErrored": true,
    "cspImageViolation": false
  },
  "native": {
    "nonPersistentDataStore": true,
    "localNavigationFinished": true,
    "blockedTopLevelNavigationObserved": true,
    "javaScriptCanOpenWindowsAutomatically": false,
    "rendererSentinelHits": 0,
    "positiveControlHits": 1
  }
}
```

The screenshot is `/private/tmp/peer-spec-m0-renderer/renderer-snapshot.png`
(PNG, 2000x1800, RGBA). The source and packaged resources are in the same
directory under `RendererProbe.swift` and `resources/`.

## Production-shaped type guidance

The eventual native boundary should keep renderer inputs immutable and typed,
for example `RenderedDocument` containing escaped prose HTML, sanitized SVG
artifacts, and highlighted code artifacts, plus a separate `RendererPolicy`
that owns the CSP, resource-root, data-store, navigation, and bridge rules.
Mermaid parsing/configuration and DOMPurify output should remain inside the
renderer boundary; untrusted source text must not become executable markup or
native messages. A production implementation should use a browser-compatible
audited highlight.js bundle and carry the same package notices. The fixture's
temporary loopback listener is test-only and must not become an application
service.

## Limitations and follow-up

1. On this WKWebView build, the remote image failed to load but did not emit an
   image-specific CSP violation (`cspImageViolation: false`). The probe does
   not claim image-event coverage. The deterministic `data:` script CSP event,
   `connect-src` events, and loopback positive/negative control establish the
   tested script/fetch denial behavior.
2. The fixture is a packaged local resource proof using AppKit/WebKit. It does
   not prove the Rust shared-core Markdown AST/source-map implementation,
   SQLite/GRDB behavior, or production app lifecycle integration.
3. The generated `highlight.swift.bundle.js` is only a probe packaging of
   audited highlight.js core plus the Swift language module. Production build
   packaging, CSP nonces/hashes, and release license aggregation still require
   implementation review.
