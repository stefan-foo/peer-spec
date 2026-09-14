# Agent completion inbox and discussion navigation

Implemented on 2026-09-14.

- Native toolbar bell observes the shared conversation workspace and displays the unread completion count across specifications.
- Completed answers and edit requests produce one notification per observed run. Suggestions and completed requests with no changes have distinct labels. Historical completed runs are not replayed when a conversation opens.
- Opening a notification selects its originating specification and discussion and acknowledges that inbox entry. Inline discussions use the existing core-verified attachment; global and unattached threads remain in the browser. Deleting a discussion removes its notifications.
- Browser and inbox navigation carry a new explicit source reveal identity, including repeated selection of the same discussion. The renderer checks its generation and marker before scrolling; source mode uses its existing revision-checked source range.

## Validation

- `./scripts/test-native-conversations.sh`: passed Swift 6 strict-concurrency compilation and native state/real SQLite bridge checks. Added checks cover completion-only admission, duplicate suppression, unread acknowledgement, a subsequent proposal notification, repeated reveal identity and cross-specification navigation. These fixture results do not claim a live provider completion or mouse interaction.
- `.build/notification-renderer-driver --renderer-directory "$PWD/.build/notification-renderer"`: passed against a staged copy of packaged renderer dependencies with current authored resources. Added real WebKit checks cover repeated source scrolling and stale-generation rejection. Existing grouped-marker, selection, native callback, appearance and close-scroll checks also passed. The first sandboxed attempt could not launch WebKit services; the rerun outside the shell sandbox passed.
- `CARGO_BIN="$HOME/.cargo/bin/cargo" ./scripts/build-app.sh`: passed offline release build, Rust formatting, renderer/dependency verification, Swift compilation and local app signing verification.
- `git diff --check`: passed.

## Limits

Inbox state lasts for the current window lifetime. OS banners, sound, restart-persistent notification history and a live-provider/Accessibility walkthrough of the bell are not covered. No persistence schema, source format, generated FFI contract or dependency changes are required.
