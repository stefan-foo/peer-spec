# Discussion activity and ordering — 2026-09-24

The navigator observes each shared agent presentation directly and shows a small native progress indicator during startup and active run states. The existing title, status, unread marker and selection remain present. Working state is exposed in the accessibility label and hover help.

Rust orders persisted composers with unposted drafts first, then posted discussions by their latest globally ordered committed message. Both human comments and Codex answers advance that order. Read receipts, resolution, corrections and unsent changes do not. The additive `Conversation.latest_message_ordinal` bridge field is derived from existing message ordinals; no database migration or dependency is required. The build regenerated the matching Swift bindings. Native acknowledged conversation updates refresh the workspace summary and reorder retained draft identities without changing selection or transcript state. Loading more rescans current pages to avoid relying on a cursor moved by activity.

## Validation

- `scripts/test-core.sh -p peer-spec-core --test conversations`: all 19 tests passed. Updated coverage checks reply ordering after restart, 50-row boundaries, persisted agent answers, read-receipt stability, unposted draft placement and invalid cursors.
- `scripts/test-native-conversations.sh --discussion-ordering-only`: passed against the generated bridge and disposable SQLite. Checks immediate human/agent reordering, unchanged selected draft, restart order and loading all 52 discussions after the old page boundary receives a reply.
- `CARGO_BIN=... scripts/build-app.sh`: complete Apple Silicon release build, Rust formatting, bridge regeneration and ad-hoc signature verification passed.
- Actual rebuilt production app executable and normal unified toolbar/window configuration inspected in a separate bundle with disposable data. At the default 1280 × 820 window in dark appearance, Preparing and Running fixtures displayed two row spinners while a different discussion was selected. Titles, status, unread dots, splitter and neighboring editor controls remained visible. Changing those retained test runs to Completed and Failed removed both spinners without opening their discussions. Posting a comment through the actual composer moved Discussion 52 above Discussions 5, 2 and 1 while preserving selection.

The GUI run states were seeded fixtures; no real provider turn was started. Light appearance, minimum window size and the inline scope were not separately exercised in this focused walkthrough. The original user app was left running.
