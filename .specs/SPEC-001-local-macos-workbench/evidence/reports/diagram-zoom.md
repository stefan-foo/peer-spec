# Independent diagram zoom — 2026-09-14

## Decision and implementation

The previous native reader called WebKit magnification and then wrote its value through SwiftUI on every pinch event. It also treated diagrams as ordinary page content, enlarging surrounding text.

Each rendered Mermaid SVG now lives in a fixed clipping viewport. Its local scale (1–8 times fitted size) and bounded pan belong to the presentation-only `diagram-viewport.js` module. Transform writes are batched with `requestAnimationFrame`; local zoom never parses Markdown or calls Mermaid. Fit centers the existing SVG. Same-generation rerenders retain zoom for unchanged definitions, while a new source generation clears it. Panning consumes wheel movement when the diagram can move and prevents SVG text selection during drag.

`ReaderMagnification.swift` owns native SF Symbol controls and gesture routing. A pinch chooses its diagram at the beginning and retains that target until the end, including cancellation after a source change. Ordinary document pinch remains WebKit-owned and only publishes its final bounded value to SwiftUI. Diagram commands are serialized; coalescing preserves direction, focal anchor, Fit ordering, and generation cancellation. Controls remain inside the visible portion of the diagram during page zoom and scrolling. No dependency, Rust contract, persistence, or source-byte change was required.

## Research

- [Apple: handling touch events](https://developer-mdn.apple.com/library/archive/documentation/Cocoa/Conceptual/EventOverview/HandlingTouchEvents/HandlingTouchEvents.html) describes magnification gesture phases and responder handling. This informed locking the gesture owner at its beginning and consuming the remaining events after cancellation.
- [Apple: WKWebView magnification](https://developer.apple.com/documentation/webkit/wkwebview/magnification) documents native page magnification. The implementation leaves ordinary page pinch with WebKit instead of repeatedly setting its magnification during the gesture.
- [WebKit: CSS transform properties](https://webkit.org/blog/11420/css-individual-transform-properties/) discusses efficient, accelerated transforms. This informed scaling the existing SVG canvas instead of rebuilding Mermaid or changing document layout.
- [MDN: requestAnimationFrame](https://developer.mozilla.org/en-US/docs/Web/API/Window/requestAnimationFrame) documents scheduling before repaint. The implementation batches direct gesture updates into one transform write per scheduled frame; it adds no easing delay to pinch or pan.

These are implementation choices informed by the sources, not evidence of a measured frame rate.

## Validation

- Signed release app build passed: `.build/diagram-zoom-build.log`.
- Real packaged WebKit zoom regression passed: `.build/diagram-zoom-webkit.log`. It checks selected-only transforms, retained SVG identity, center/off-center geometry with pan bounds, wheel pan, stable paragraph and viewport geometry, Fit, scale limits, invalid/stale requests, same-generation retention, and generation reset.
- Existing native reader regression passed: `.build/diagram-zoom-reader-regression.log`, covering proposal diff, source selection, focused placement, inline slot flow, discussion start, and appearance selection retention.
- JavaScript syntax and `git diff --check` passed. Independent source review found no remaining blocker after queue and gesture-lifecycle fixes.
- Native walkthrough used isolated diagram fixtures. It confirmed local enlargement leaves the other diagram, text, and 100% document zoom unchanged; Fit restores its initial size. The final `diagram-zoom-final` fixture also passed drag without label selection and native controls remaining visible at 120% page zoom. It was left at 100% with both diagrams fitted.

Physical trackpad smoothness, device-specific gesture delivery, and frame-time measurements remain unverified. The automation API cannot synthesize a physical pinch. This checkpoint does not claim completion of all V1 or the wider keyboard/Touch Bar accessibility acceptance work.
