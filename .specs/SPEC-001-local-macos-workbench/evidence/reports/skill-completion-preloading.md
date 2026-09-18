# Quiet skill completion preparation

Date: 2026-09-18.

Opening a discussion composer now prepares its skill catalog before the first `$` interaction. The editor retains completed metadata when the popup closes or loses focus. Leaving a dollar token no longer cancels an in-progress request and clears its catalog. Removing the editor still cancels discovery and rejects late results by generation.

The popup has no loading placeholder. Prepared results appear immediately at `$`; an outstanding request populates the current query when it finishes. Pending completion consumes Enter/Tab to avoid accidentally posting the unfinished token. Errors remain visible, and a new completion request can retry an unavailable catalog. Exact mention serialization and submission preflight remain unchanged. Preparation starts no model turn and uses the existing Rust-owned catalog discovery.

Validation completed:

- Complete offline release build, Rust formatting, generated Swift bindings, Swift 6 compilation, packaging and ad-hoc signature verification passed. Cargo was supplied from `~/.cargo/bin/cargo` because it was absent from the shell PATH.
- Native conversation driver passed with WindowServer and clipboard access. The mounted completion regression now delays discovery, verifies quiet preparation before typing, leaves and reenters a dollar token during that request, and checks that the latest query receives the result without another scan. Reopening completion displays cached rows immediately. Existing selection, exact identity, filtering, scrolling, draft, submission and discussion regressions passed.
- The opt-in installed-provider check (`scripts/test-native-conversations.sh --skills-provider-only`) passed against disposable Peer Spec state: 55 selectable skills, visible native table rows, and exact Tab selection with retained focus. The check started no model turn. The screenshot was visually inspected.
- A separate real discovery probe returned the same 55 skills in approximately 0.21 seconds. Eight catalog diagnostics reflect existing package-size or read-root restrictions; this change does not relax them or claim every installed package is selectable.
- `git diff --check` passed. The initial restricted native run stopped at clipboard verification; the complete rerun with native access passed.

The catalog belongs to the mounted editor and is refreshed when that editor is recreated. Submission continues to reject changed or unavailable packages, even if their cached metadata remains visible. This verification does not claim every user project or provider configuration was exercised.

## Inline-card clipping correction

The user's follow-up screenshot exposed a gap in the first verification: its installed-catalog test used a spacious standalone composer, not the production empty inline card. The rounded `InlineDiscussionPopover` clips descendants, so the old SwiftUI overlay extended outside the short card and lost both visible rows and mouse hit testing. A new test mounting the actual `ReaderDiscussionOverlay` and empty conversation reproduced the failure with the installed catalog.

`SkillCompletionPopup` now anchors a native list at the window content level, outside that clipping boundary. It prefers above the field and uses below when there is more room, clamping its dimensions and horizontal position to the window. Native window updates follow source-card movement, visibility and resizing without publishing editor state. Closing completion or removing the composer removes the sibling list and window observer. The rounded card, editor focus, source position, metadata preload and no-loading-message behavior remain intact.

The updated installed-provider regression passed with 55 rows. It verifies a fully visible first row, actual mouse hit testing and exact click selection outside the empty card, below-field placement near the window top, above-field placement after source-card movement, containment after resizing, retained focus, reopening from cache, and cleanup when the card closes. The resulting screenshot was visually inspected. The complete native conversation driver also passed, including the 300-row scrolling, keyboard and mouse selection checks, with zero completion publications during scrolling. This replaces the earlier standalone-composer evidence for inline-card visibility.
