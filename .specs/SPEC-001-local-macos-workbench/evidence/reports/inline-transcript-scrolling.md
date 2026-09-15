# Inline transcript scrolling

Date: 2026-09-15. Scope: scrolling inside the source-attached native discussion card.

## Cause and change

The previous transcript bound SwiftUI's scroll position to `ConversationSession.@Published visibleTranscriptMessageID`. Message-boundary changes therefore invalidated the entire shared session, including message rows and composer presentation. Every row owns a WebKit renderer, so this also repeated native/renderer update and inline-flow scheduling work. The sampled inline event path additionally traversed SwiftUI hit testing and coordinate transforms through the hosted card before forwarding the wheel to its enclosing scroller.

`ConversationTranscriptScrollView` now owns the viewport with AppKit `NSScrollView`. Its hosted SwiftUI rows remain mounted. User scrolling records the message identity and offset without observable publication; explicit navigation alone publishes a revision. SwiftUI/WebKit measurements resize content on actual wrapping/content changes, not viewport movement. Native message markers provide restoration geometry without SwiftUI scroll-target layout.

`ReaderDiscussionOverlay` routes vertical wheel hits inside the transcript directly to that viewport. Horizontal gestures, links, text selection, composer interaction and document scrolling retain their ordinary paths. The viewport and overlay keep weak references to message markers and the transcript respectively.

Restoration waits for measured message bodies and uses the saved message plus its relative offset. Automatic layout does not replace the saved user position. The previous layout retained a message ID but reopened at the top while new WebKit views were measuring; the final inline fixture reopens at the exact same offset.

No source, persistence, provider, FFI or dependency contract changes are needed.

## Native interaction evidence

An isolated fixture used ten formatted messages, each containing five paragraphs, Unicode, a citation and a horizontally scrollable code block. The actual production source-attached card was opened through its passage's discussion menu.

- Matched automated wheel workload: 50 down/up pairs at the same coordinate inside message text. Baseline: 1.62 app CPU seconds / 3.565 wall seconds (45.4%). Final: 0.88 / 3.778 (23.3%), approximately 49% lower. These include Accessibility/input-automation costs and are not an estimate of uninstrumented trackpad CPU.
- The source scrollbar stayed at zero while the inline transcript moved. All ten message WebKit identities remained present. Captured scroll states showed rendered text and code rather than blank recycled rows.
- Closing and reopening at transcript scrollbar fraction 0.6167732230161715 restored the same fraction and passage, with Message 7 below the preceding code block.
- Narrowing the card through its native resize grip retained the visible passage and wrapped its content.

## Repeatable native check

After `scripts/build-app.sh`, run `scripts/test-native-transcript.sh` with normal macOS WindowServer/WebKit access. It mounts production inline presentation over disposable core state, verifies actual DOM/native message-height agreement, invokes native wheel handlers without posting desktop input, and reports app CPU. It verifies that renderer identities/heights remain stable, scrolling causes no session publications, reopening restores the saved offset, and explicit message navigation still works. CPU is reported rather than asserted against a machine-dependent threshold.

The same 240-event native-wheel test in the complete production inline card measured baseline 0.498 app CPU seconds / 4.071 wall seconds (12.22%), with 10 session publications; final 0.269 / 4.079 (6.59%), with zero publications. This is approximately 46% lower CPU for that controlled workload. The initial viewport-only programmatic test was rejected as performance evidence because it bypassed the original wheel-update path.

The final complete offline Apple Silicon build passed, including Rust formatting, generated Swift bindings, Swift release compilation and ad-hoc signature verification. The mounted native check passed `NATIVE_TRANSCRIPT_MOUNTED_RENDERERS`, `POSITION_RESTORATION` and `EXPLICIT_NAVIGATION`. The full native conversation suite passed, including `NATIVE_TRANSCRIPT_INVALIDATION`. The message-only WebKit probe passed typography and reference-link checks. Checks requiring WindowServer/WebKit were run outside the command sandbox; sandbox-only launches could not initialize those services.

The full native conversation suite additionally covers posting, drafts, corrections, citations, notification navigation, inline discussion state and vertical/horizontal scroll routing. The packaged message renderer probe covers typography and citation callbacks.

## Limits

CPU numbers describe the app process, not aggregate WebKit subprocess or WindowServer CPU. Automated wheel input and direct handler tests are distinct workloads. No frame-time or physical trackpad/momentum benchmark is claimed. Loaded messages retain one WebKit view each; this change removes scrolling work rather than introducing history virtualization. Large-history memory usage remains outside this increment.
