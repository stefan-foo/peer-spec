# Native discussion layout and background refresh — 2026-09-14

## Changes

- Custom discussion headers use `NSWindow.standardWindowButton(.closeButton, for:)`. A native wrapper preserves AppKit's original 14 × 16 control frame under larger SwiftUI layout proposals. It forwards dismissal without closing the application window. Native sheets retain their standard confirmation actions.
- TextKit measures wrapped comment text at the available width, grows through fifteen lines, then uses the native scroller. The inline transcript reports its actual renderer height, capped at 250 points. The card measures its SwiftUI content instead of estimating height from character counts.
- Background discovery no longer clears and reloads an unchanged open document. The core's selected-file revision controls “This document has changed on disk.” and Reload. Inventory changes remain visible; deleted documents and archived specifications preserve the existing reconciliation behavior. Explicit accepted-proposal refresh remains intact.
- Ancestor watches for missing configured roots filter unrelated repository paths. Both event paths and configured paths use consistent lexical normalization for macOS `/private/var` and `/var` spellings. Lost-event flags still trigger reconciliation.
- Source attachment uses only ordered, generation-checked renderer measurements. Wheel prediction and correction were removed.

## Validation

- `scripts/build-app.sh`: release build, Rust formatting, generated bridge workflow, renderer input verification, signing and bundle verification passed.
- `scripts/test-native-conversations.sh`: conversation persistence, empty drafts, deletion, inline navigation and native overlay checks passed. This sandboxed run is not proof of WebKit rendering; WebKit emitted sandbox diagnostics.
- Compiled project lifecycle driver run outside the sandbox: background inventory updates, unchanged-document generation, external-change notice, explicit Reload, archive/return and existing lifecycle checks passed.
- Focused `ProjectWatchSetDriver` with actual FSEvents outside the sandbox: unrelated files filtered, missing root creation detected, symlink/root scope checks passed. Sandboxed FSEvents runs did not receive notifications.
- `scripts/test-native-reader.sh` outside the sandbox: exact proposal diff, real renderer selection, focused placement, inline slots, block discussion and appearance callbacks passed.
- Isolated AppKit close-control probe: native dimensions survive an 80 × 40 parent proposal and clicking invokes the dismissal action. The assertion is also retained in `ConversationSessionDriver`.
- Native disposable fixture walkthrough: opened an inline card, entered eight lines without scrolling, replaced them with a one-line comment, posted it, and entered twenty lines to exercise bounded scrolling. The short transcript occupies its content height; the composer grows and contracts. The standard red close control appears at the leading edge when the window is active. This walkthrough preceded the final wrapper that additionally prevents control stretching; the wrapper was verified by the AppKit probe and release build.
- `git diff --check`: passed.

## Research and remaining limits

A requested Luna/max research agent consulted primary Apple and WebKit sources. macOS WKWebView has no public NSScrollView counterpart; its exposed `scrollView` is UIKit-only. A sibling native card cannot share WebKit's compositor scroll transaction through that API. [Apple WKWebView scrollView](https://developer.apple.com/documentation/webkit/wkwebview/scrollview), [WebKit bug 221658](https://bugs.webkit.org/show_bug.cgi?id=221658).

One measured placement stream removes prediction/correction oscillation, but compositor-to-native latency remains. Pixel-perfect inertial attachment is not established by the callback test. A larger reader architecture with shared native scroll ownership would need separate design and performance validation. Native composers remain outside HTML. Apple also distinguishes popovers from windows; ordinary popovers need not reproduce window chrome. [Apple popover guidance](https://developer.apple.com/design/human-interface-guidelines/popovers/).

No database or source format migration, new dependency, or hand-edited generated output was introduced.
