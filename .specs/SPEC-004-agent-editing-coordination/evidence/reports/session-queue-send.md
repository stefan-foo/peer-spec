# Session queue and Send refinement — 2026-10-04

The user authorized chat-based waiting work in both Sequential and Single worker, with immediate personal Ask. Later explicit editing submissions supersede the waiting admission at its existing position. Dispatch and Run now capture bounded latest originating-chat context under admitted model, approval and source authority. History remains immutable; incompatible legacy prerequisites fail explicitly. Optional manifest fields default to old frozen scope until explicit update. Schema 10 is unchanged. The added read-only revision FFI method requires regenerated matched bindings.

Native Send now handles off-page selected comments, corrected versions, failed pre-post saves and actionable blocking reasons. Waiting edits cannot starve a running personal Ask. Numbered queue badges share one read-only specification revision observation; changed snapshots include fast queued-to-terminal outcomes without duplicated outcome loading.

## Executed validation

- Full `peer-spec-core` library: 234 passed, 11 ignored. After that run, the additional `scheduling_session_dispatch_bounds_and_stale_versions_preserve_waiting_authority` regression passed separately. Do not describe the combined result as a second full run.
- `peer-spec-ffi` library: 1 passed.
- Complete `scripts/build-app.sh`: Rust formatting, generated Swift bindings, release build, packaging and signing passed. Log: `.build/session-queue-build-final.log`.
- `scripts/test-native-conversations.sh --agent-send-ui-fixture`: passed both-mode chat coalescing, automatic queue badge reorder/cancel, immediate Ask, pending-mode waiting-chat updates, failed-save Ask Send, fast completion notification/outcome, paged inline Ask, retained off-page correction and visible blockers. Log: `.build/session-queue-native-send-verified.log`.
- `scripts/test-native-conversations.sh --composer-preferences-only`: restart/new-discussion checks passed. Log: `.build/session-queue-native-preferences.log`.
- Focused native Quit checks: actual warning, Keep working, cancellation retention, confirmed draft flush, idle quit and read-failure refusal passed. Log: `.build/session-queue-native-quit.log`.
- `scripts/test-native-proposals.sh --editing-coordination-only`: passed. Log: `.build/session-queue-native-activity.log`. Existing test-driver accessibility deprecation and NSTableView reentrant-operation warnings remain visible; the suite completed successfully.

## Actual app inspection and limits

A separately signed copy of the rebuilt app used bundle ID `local.peerspec.activity-polish-review` and an explicit retained fixture data directory. The regular app was not quit. At 1280×820 in dark appearance, inspection verified readable numbered global navigation and inline-rail rows, neighboring unread indicators, a retained nonempty draft and enabled Agent and Ask Send controls. No Send was clicked and no provider was started. Activity accessibility inspection verified the selected queue row, header ordering arrows/count, Run now and Go to chat; the main-window screenshot excludes the native popover, so that screenshot alone does not establish its visual layout. Earlier Activity layout evidence remains separate.

Inline block-tab badge appearance and a fresh narrow/light matrix were not separately inspected this increment. The native fast-completion fixture simulates terminal SQL state to verify presentation, not source settlement. Real-provider/model effectiveness and CPU/energy benchmarking were not run. The source audit identifies reduced polling; it does not establish absence of all system load.

## Corrected validation mistakes

The initial badge fixture searched only Accessibility children, missing SwiftUI outline rows. It now inspects native subviews and combined row labels and still asserts concrete queued positions. A paged-message assertion incorrectly assumed ordinal 51 was local to one chat; ordinals are database-wide, and the final regression identifies the expected message body. Final native checks passed after those test fixes.
