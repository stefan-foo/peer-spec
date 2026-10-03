# Bulk discussion resolution — 2026-10-02

The discussion navigator's Resolve all action applies separately to the selected Global or Inline scope in the current specification, independently of the status filter. It pages all posted conversations, captures only open threads and commits their checked message/resolution versions together. Source, proposals, active providers, already resolved discussions and unposted drafts remain independent. The FFI record and method are additive; bindings regenerate through the app build. No database migration or dependency was added.

## Verification

- `scripts/test-core.sh -p peer-spec-core bulk_resolution`: two tests passed against real SQLite. Covered scope/specification membership, duplicate and stale targets, deleted targets, attributed events, storage rollback, restart, draft/message/source preservation and ordinary reply reopening.
- `CARGO_BIN="$HOME/.cargo/bin/cargo" scripts/build-app.sh`: the complete app built, regenerated bindings and passed ad-hoc signing verification.
- `scripts/test-native-conversations.sh --resolve-all-only`: passed through the generated bridge and production workspace/session owners. Covered 52 global and three inline conversations, unloaded pages, an already resolved thread, retained unsent reply/selection/reading position, late-receipt protection and visible storage failure.
- `scripts/test-native-conversations.sh --resolve-all-ui-fixture` seeded disposable local data. The rebuilt production app was copied under `.build` with a distinct validation bundle identity and a launcher selecting only that data directory; its production window and toolbar remained intact. Native UI inspection confirmed Global resolution left all three inline threads open and retained the unposted draft; Inline resolution then cleared its open list. The Resolved filter retained the three threads and the editor exposed Reopen. The action's accessible label and help changed with scope. Dark appearance was inspected at the default 260-point and minimum 180-point discussion-list widths; the buttons, scope/filter controls and neighboring editor remained usable.

Light appearance, other window sizes and active-provider GUI interaction were not exercised. No provider turn or source write was started by this validation. Existing unrelated local changes were preserved.
