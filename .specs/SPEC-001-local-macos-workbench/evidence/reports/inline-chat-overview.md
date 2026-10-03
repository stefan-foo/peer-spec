# Native inline-chat overview

Validated on 2026-10-02 in the rebuilt Apple Silicon macOS app.

The reader now combines a persistent native vertical scroll thumb with equal-width comment marks at its right edge. The thumb measures the visible document range; each mark shows the proportional extent of its verified passage, with a four-point minimum. Overlapping marks share a target and expose their discussions in the source-ordered list. The rail sits four points from the reader edge. Opening the floating list or animated floating conversation does not resize the document. Explicit docking reserves a separate sidebar column. The existing shared transcript, composer, draft, proposal and agent owners remain authoritative.

Rendered measurements include source-block extents and the current generation. Source measurements use the native text layout. The overview admits only its installed reader, validates measurements, coalesces publication outside SwiftUI view teardown and coalesces rendered scroll commands. A reader installs ownership at creation; updates and late teardown from an outgoing reader cannot replace or clear its successor. Unattached or stale anchors never receive guessed positions. More discussions retains the workspace's paginated loading behavior.

## Verification

- `CARGO_BIN="$HOME"/.cargo/bin/cargo ./scripts/build-app.sh` passed, including Rust formatting, regenerated bindings, Swift release compilation and ad-hoc signing verification.
- `scripts/test-native-reader-rail.sh` passed in a mounted production workbench with its unified toolbar. Checks covered Unicode source lines, multiple discussions on one line, a multi-section attachment with proportional extent, rendered top/middle/end scrolling, source scrolling, duplicate scrollbar suppression, unchanged reader width, retained shared drafts, compact resizing, repeated read/source switching with an open conversation, stale snapshots, invalid geometry and stale reader owners.
- `scripts/test-native-reader.sh` passed the existing proposal-diff and renderer regressions, including discussion markers, close/scroll behavior, atomic diagram refresh, preserved reading positions, superseded refreshes, selection edge scrolling and message typography/references.
- The production window was inspected in light and dark appearances, at ordinary and compact sizes, with collapsed/expanded lists and floating conversations. Native dragging moved the document and its measured thumb together. A distant source marker revealed its highlighted passage while retaining the dialogue. The long attachment visibly produced an extended mark; all marks kept equal widths. Shared unsent input remained available after switching discussions and reopening the app.

Validation caught and corrected source-mode dismissal, first-layout text-engine switching, a zero-width unwrapped source frame, a duplicate WebKit scrollbar, synchronous publication during SwiftUI teardown and outgoing-reader updates stealing overview ownership during mode switches. Concurrent edits interrupted one compilation and were preserved.

Agent progress was inspected using disposable Preparing/Running/Stopped state fixtures; no live provider turn was started. Reduce Motion uses the native accessibility preference; its OS setting was not changed during the walkthrough. Full repository/provider suites were not selected for this presentation increment. Existing unrelated working-tree changes were preserved.

## Scroll efficiency and unresolved markers — 2026-10-02

The overview marks/count now include only unresolved conversations. The expanded list and an already open conversation retain resolved threads. Actual-window resolve/reopen checks in read and source modes removed/restored the marker and changed the unresolved count from six to five and back, without moving the measured scroll position or dismissing the editor.

Rendered scroll and visual-viewport bursts share one animation frame. Passage bounds are cached in document coordinates; source/marker, layout, diagram, inline-slot and viewport-size changes invalidate them. Ordinary scrolling reuses those bounds and avoids repositioning source-relative gutter controls. Identical viewport reports are suppressed. Native source glyph measurements coalesce and cache revision/font/frame/attachment inputs. AppKit owns thumb tracking, while UUID-bearing requests accumulate wheel/page input over delayed measurements. Only the matching measured acknowledgement or explicit failure releases the current request; stale owners, generations, acknowledgements and failures cannot override newer input. Wheel events over the bar now scroll the reader.

The final complete app build and both `scripts/test-native-reader-rail.sh` and `scripts/test-native-reader.sh` passed. The mounted regression added twenty successive forward scroll positions with duplicate scroll-event bursts: source DOM identity remained unchanged, positions never reversed and source passage bounds were not remeasured. It also covered accumulated wheel deltas, measured acknowledgement after additional document scrolling, stale acknowledgements/failures, resolve/reopen preservation of drafts/DOM/width/position and repeated read/source transitions. An in-process SwiftUI accessibility traversal returned no children, so marker visibility was verified through the actual app's external accessibility tree instead.

Actual-window checks included native dragging, document wheel scrolling, source scrolling with the conversation open, and wheel input directly over the final overview bar (measured position advanced from 0.29116 to 0.33636). The walkthrough establishes these interactions on the retained review fixture; it is not a frame-rate benchmark across arbitrary large documents or trackpad hardware. An initial package-signing verification failed, then the unchanged build passed on retry. No external dependency, Rust persistence or provider contract was changed by this increment.

## Opening, explicit navigation and loading thumb — 2026-10-02

A plain click on an overview mark or list row opens the shared floating conversation and preserves the document viewport. Double-click or Shift-click also reveals its verified passage; the native accessible Show in document action offers the same explicit navigation. Native mouse click counts are read by the ordinary button action, avoiding a competing gesture recognizer. A plain opening clears a previous rendered reveal request. Floating conversations no longer reserve trailing space for a below-passage card, so opening them keeps document height and marker positions stable. The existing inline-card presentation retains its original scroll-space behavior.

The native thumb is hidden at creation and subsequent updates until valid measurements establish a scrollable document; short documents also omit it. The overview's reserved layout remains fixed, avoiding a full-height thumb during the empty renderer shell/loading interval.

The final complete build and mounted rail suite passed, including distant-chat opening without scroll, explicit read/source reveal, no replay of an earlier reveal, retained source/drafts, unchanged document height and a mounted unmeasured/short/measured-thumb lifecycle. The existing renderer suite passed after the scroll-space change. Actual-window single-clicks kept positions at zero and at 0.64119 while opening different chats. Double-clicking the distant read marker navigated to 0.64119; double-clicking the first row navigated back to 0.03822. In source mode, single-click left the viewport at zero and double-click revealed the highlighted passage at 0.49974. The complete surrounding native window was inspected. The Shift modifier uses AppKit's current modifier flags; a held-Shift mouse gesture was not exercised by the available UI automation API.

## UX references

- [VS Code overview ruler](https://code.visualstudio.com/docs/editing/codebasics)
- [Apple popovers](https://developer.apple.com/design/human-interface-guidelines/popovers)
- [Apple motion](https://developer.apple.com/design/human-interface-guidelines/motion)
- [Apple progress indicators](https://developer.apple.com/design/human-interface-guidelines/progress-indicators)


## Optional docked navigation — 2026-10-02

The list header now offers a native `pin`/`pin.fill` toggle with Dock inline chats/Float inline chats accessibility labels, state and help. The filled accent pin identifies the docked state. Docking reserves a 254-point column outside document content, uses a full-height panel with a leading separator and removes floating corners/shadow. Undocking restores the original document width. The 180 ms ease-in-out transition honors Reduce Motion. Docking remains window-owned through collapse and document/mode navigation; collapsing releases the column. Shared sessions and the mounted native reader retain identity. Conversations continue to open beside the list.

The final complete app build and `scripts/test-native-reader-rail.sh` passed. Mounted checks cover separate column allocation, native symbol availability, retained reader/source-node identity, open conversation/draft retention, collapse/reopen, restored width, compact source non-overlap, repeated read/source changes while pinned, scrolling and outline coexistence. The fixture now matches the production 900 × 600 window minimum and explicitly lets the native window own its size. This exposed and corrected compact overlap caused by applying the reader minimum before reserved padding. The outline check also exposed document compression; docked reader split priority now preserves useful reading width beside the outline.

The rebuilt app’s actual toolbar/window was inspected with pinned/floating headers, an unsent reply, formatted and source documents, compact source sizing and both navigation/outline panels at ordinary width. The pinned list visibly occupies its own column; its native header toggle switches back to the floating presentation. Reduce Motion’s OS setting was not changed, and no hardware frame-rate benchmark was performed. Compact sizing with the outline simultaneously open was not part of this walkthrough. No provider turn or new dependency was introduced; the existing renderer suite was not repeated because this increment changes only native presentation and its regression fixture.

The icon/layout decision followed review of [JetBrains tool-window view modes](https://www.jetbrains.com/help/idea/viewing-modes.html), [VS Code custom layouts](https://code.visualstudio.com/docs/configure/custom-layout) and [Apple SF Symbols](https://developer.apple.com/sf-symbols/). The pin is the chosen native visual shorthand for the pinned-panel behavior, rather than a claim that these applications share an identical control.


## Status filtering and repeated-click dismissal — 2026-10-02

The list's native Show menu offers All, Unresolved and Resolved, defaults to All and retains its selection within the window. The header counts filtered rows. Current shared conversation summaries determine membership; an unposted draft is unresolved. Filtering and subsequent resolution changes keep the open editor, unsent input and reading position intact, even when its row no longer matches. Empty results name the selected status. The overview still shows unresolved threads independently of the list filter.

A repeated plain click on the focused rail chat closes only its presentation after validating its current attachment. Double-click, Shift-click and Show in document continue to open/reveal it. The shared draft remains available after reopening.

The complete app build passed with the explicit installed Cargo path, including Rust formatting, Swift release compilation and signing verification. `scripts/test-native-reader-rail.sh --status-filter-only` passed in the mounted production workbench configuration: all status memberships, unposted-draft classification, live reopening, repeated-click dismissal, explicit-reveal precedence and retained editor/draft/reader/width/reading-position checks. `git diff --check` passed. The full rail run encountered an assertion in concurrently added height-grip checks; full-suite success is not claimed. Concurrent project-sheet and FFI edits also interrupted earlier compilation attempts and were preserved. Sandboxed native launches aborted before testing, so the successful focused run used macOS window-server access.

The rebuilt production executable was inspected in a separately named bundle configured only with disposable state. Actual sidebar clicks opened, closed and reopened a chat with its unsent reply retained. All showed five rows; resolving one produced four Unresolved rows and one Resolved row. Reopening that chat immediately produced the empty Resolved state while preserving its editor. The complete surrounding window was inspected in floating/docked, read/source, ordinary/compact and light/dark states. Source-mode repeated-click dismissal also passed. No provider turn was started. Held Shift, Reduce Motion and hardware performance were not exercised. No dependency, persistence or provider contract changed in this increment.

The native picker follows [Apple's pop-up button guidance](https://developer.apple.com/design/human-interface-guidelines/pop-up-buttons).


## Compact inline status header — 2026-10-02

The status selector now replaces the Inline chats heading and shares its row with the filtered count and pin. It uses a fixed 100-point width, hides its visible label and retains the native Filter inline chats accessibility label. The separate Show row is removed. List width, docking and conversation behavior are unchanged.

The complete app build and `scripts/test-native-reader-rail.sh --status-filter-only` passed. The final rebuilt production executable was inspected with disposable state in a compact window, both floating and pinned. All and the longest Unresolved selection fit without truncation; the count and pin remain aligned and usable. The native menu exposes all three choices, and the final accessibility tree reports the filter label once. Light appearance was inspected for this layout refinement; broader appearance/source/provider checks were not repeated. `git diff --check` passed.
