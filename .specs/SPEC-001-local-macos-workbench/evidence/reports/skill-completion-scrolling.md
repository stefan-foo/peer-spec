# Skill completion scrolling review

Date: 2026-09-17.

Scope: review the interrupted “Fix skill dialogue search lag” task and improve the native `$` skill picker. Preserve its token matching, project-first ordering, exact skill identities and editor focus.

## Findings and corrections

- The inline card's wheel shortcut claimed the transcript rectangle even where the floating picker covered it. A mounted regression reproduced this. The picker now registers its native viewport with the card, which routes wheels there before considering the transcript. Popup diagnostics also consume wheels rather than scrolling content underneath.
- Filtering after scrolling kept the viewport deep in the list when the selected index remained zero. The regression reproduced an offset of 2,880 points after filtering. An explicit results revision now reveals the selected row for every new query, including queries that produce the same result set. Repeated caret notifications with the same query reuse the filtered results.
- The previous task's conversation change rendered only one message and substituted transparent space for the remaining messages, including messages inside the viewport. Its incomplete renderer recycling and related test changes were removed. The pre-existing Copy message action and unrelated navigation changes were preserved.
- The previous token matcher treated a punctuation-only query as an empty token match against every skill. Such queries now require a literal name or metadata match. Ordered name-token matching still finds `sdd-update-change` for both `sdd-u` and `sdd-change`.

## Native implementation

The popup uses a fixed-height AppKit table with reusable native text cells. Scrolling does not rebuild SwiftUI rows, publish completion state, repeat provider discovery or move focus. Native selection reveals offscreen rows, while mouse and accessibility activation insert the exact selected skill into the original composer. Loading, empty results and provider diagnostics remain within the same overlay.

This follows the existing AppKit integration and Apple's [table cell reuse](https://developer.apple.com/documentation/appkit/nstableview/makeview(withidentifier:owner:)) and [scrolling guidance](https://developer.apple.com/design/human-interface-guidelines/scroll-views). No dependency, database, provider, permission or serialized-message contract changes are introduced.

## Validation

The native conversation driver passed with WindowServer and pasteboard access, using disposable data and restoring the clipboard. It covers the existing compact mention, same-name origins, progressive filtering, copy/paste, undo/redo, Escape, submission and draft checks.

The added mounted 300-skill regression covers overlapping wheel ownership, scrolling without observable publications or discovery, filter reset, bounded native row creation, keyboard wraparound, exact Tab/mouse selection, retained focus and restored transcript routing after dismissal. Run it independently with `scripts/test-native-conversations.sh --skills-scrolling-only`.

The complete offline release build regenerated bindings, compiled Swift 6, packaged resources and passed ad-hoc signing checks. The restored native transcript driver passed with all ten measured message renderers retained, no shared-session publications during scrolling, restored reading position and explicit message navigation. Its existing catalog, Find and discussion navigation checks also passed. Skill picker tests use a synthetic catalog and start no model turn.

For 120 synthetic 24-point wheel events, the previous lazy SwiftUI picker used 0.289 seconds of process CPU over 1.150 seconds; the native table used 0.125 seconds over 1.202 seconds. Both moved 2,880 points with zero completion publications. This single local comparison is about 57% less process CPU; it is not a frame-rate guarantee or a measurement of every hardware/trackpad configuration.
