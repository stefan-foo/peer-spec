# Discussion overlay history

The fixed-viewport behavior below was rejected by the user. See the source-attached correction at the end of this report.

2026-09-14. The native reader host now presents the shared discussion editor above WebKit. Discussion header, transcript and composer no longer occupy renderer flow slots. The initial marker geometry positions the card below the passage where space permits; scrolling and offscreen callbacks retain its position, and resizing constrains it within the reader. Proposal flow slots remain unchanged. Close, resolve, delete, message actions and shared drafts are retained.

Validation:

- `scripts/build-app.sh`: passed release build, formatting, bridge generation and app signing.
- `scripts/test-native-conversations.sh`: passed, including `NATIVE_DISCUSSION_OVERLAY=PASS`. The production host test verifies placement below a block, unchanged WebKit bounds, stable card identity/frame after changed/nil geometry, resize containment and removal on close. Existing native session persistence, posting, navigation and deletion checks passed.
- `scripts/test-native-reader.sh`: proposal diff passed; the shell sandbox prevented WebKit startup. The compiled renderer callback driver was then rerun outside that sandbox and passed selection, focused placement, proposal flow slots, discussion creation and appearance checks.
- The initial concurrent conversation compile was invalidated by the app build regenerating bindings. The successful conversation run was performed after the app build completed.

These are native host/bridge and real WebKit checks. A manual end-to-end visual and keyboard walkthrough of the new card is still required; no provider behavior was changed or newly validated.

Provider follow-up: existing Codex runs start in immutable captures and set `project_doc_max_bytes=0`. The user requested provider-owned repository instruction discovery. Moving to live repository context needs an explicit replacement for the captured-only access contract, corresponding policy/thread verification changes and new provider isolation fixtures. No app-owned instruction scanner was added.

## Source-attached correction

The user clarified that the card must remain directly below the commented block, with the appearance of inline content. The prior fixed-position card also used the old right-edge popover rectangle, causing the side-panel appearance shown in the user screenshot.

The renderer now reports full unclipped source-block bounds separately from legacy popover geometry. The native overlay matches block width and left edge, stays eight points below its bottom and moves with source scrolling. It clips at viewport edges instead of relocating above/beside the source. Trailing scroll space makes a final-block discussion reachable without moving existing source blocks. The repeated inline source preview is removed and the composer is compact.

Validation of the correction:

- `scripts/build-app.sh` passed, including release compilation, bridge generation and app signing.
- `scripts/test-native-conversations.sh` passed. The overlay regression checks cover full block alignment, scrolling, placement below a low block, missing geometry, resizing and closing without resizing WebKit.
- `scripts/test-native-reader.sh` passed proposal diff checks; WebKit startup required rerunning the compiled renderer callback driver outside the shell sandbox. That driver passed, including full-width and negative offscreen block geometry callbacks.
- Built and opened the isolated `Peer Spec source-attached-overlay Test.app` fixture. A new discussion appeared directly below the highlighted heading at the same width. Posting a fixture comment and scrolling down and back up preserved that attachment, including when the heading approached the viewport edge. The compact composer and removal of the repeated source preview were visually verified. No agent was started during this walkthrough.
