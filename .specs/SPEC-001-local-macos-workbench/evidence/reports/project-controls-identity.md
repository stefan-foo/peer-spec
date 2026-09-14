# Project controls and persistent filesystem identity

Date: 2026-09-14. Scope: SPEC-001 project Rename/Remove/reopen, native tree controls, and the mount-dependent source-identity defect. This is an implemented v1 increment; rendered inline agent review, Ask, proposals and iterations remain open.

## Delivered behavior and ownership

Rust `projects.rs` owns label/opened-state commands with observed catalog generations. Schema v5 retains removed projects, child identities, settings and histories while filtering them out of the opened catalog. Scans publish only against the observed generation; remove/reopen with unchanged roots still invalidates an older scan. Recovery enumerates retained records independently of visibility.

Native `ConversationWorkspace` owns project-scoped draft/session quiescence, including detached presentations. Removal saves the latest input or blocks visibly on an unsaved correction/uncertain operation. Other projects remain editable. `WorkbenchViewModel` coordinates the command and rejects stale native catalog callbacks. Provider-run removal guards are tracked with M3/M5 because this increment introduces no provider runtime.

`CatalogTreeView` uses AppKit's native outline with stable item objects, native disclosure/selection and shared SwiftUI row content. SwiftUI `DisclosureGroup` repeatedly suppressed the row menu in real runtime checks; wrapping the group also broke its hierarchy. Those failed approaches and their extra bridge file were removed. The final adapter performs no source/discovery/persistence work. App menu commands use the focused observable model so selection changes update enabled actions.

## Source-identity fix and compatibility

The reported unchanged folder had matching path/inode but different persisted/current device numbers. A disposable APFS reproduction confirmed a remount can change `st_dev` while volume UUID and persistent file ID remain unchanged. New keys are `macos-v1:<volume-uuid>:<file-id>` obtained from held no-follow descriptors. Attribute lengths, returned fields, nonzero identity and persistent 64-bit-ID capabilities are checked; unsupported filesystems report unavailability without a device-number fallback.

Schema v6 backs up prior data and installs verified identities/bindings transactionally. A legacy catalog identity upgrades only after the complete original device/inode pair matches the held descriptor and its stable identity has no collision. UUIDs, labels, roots, ordinals, generations and history remain intact. Original anchor JSON and creation journals are unchanged; qualified legacy evidence uses specification-scoped source bindings or operation/role/locator-scoped creation bindings. Recovery still requires every recorded parent/stage owner and existing byte checks.

Changed-device, malformed, unavailable and colliding legacy evidence remains unverified. It is not labelled as proof of folder replacement, merged by path/inode similarity or silently granted current source authority. An older ambiguous record may coexist with a current verified record. No production user database or canonical source was edited to repair the reported entries during these checks.

## Automated and platform evidence

- Core/FFI workspace suite: 38 core tests and 1 FFI test passed. Focused parser and creation-recovery regressions passed again after final refinement. Coverage includes exact upgrade/history/original evidence, differing-device same-inode records, duplicate stable identities, missing bindings/parents, same-path replacement, migration rollback/backup, stale scans/previews and retained recovery.
- `python3 scripts/test-identity-remount.py`: passed against the production generated Swift bridge and Rust library. It registers one project/specification/discussion on a disposable APFS image, restarts after remount with another image occupying the old device slot, and verifies the same IDs, source revision/text and message history with no duplicate catalog entries. Observed `st_dev=16777240→16777244`, unchanged source inode `19`. Both test images detached successfully.
- `./scripts/test-native-projects.sh`: passed `NATIVE_PROJECT_RENAME_FILTER`, `REMOVAL_CORRECTION_BLOCK`, `REMOVAL_DRAFT_FLUSH`, `REOPEN_IDENTITY_HISTORY`, `PROJECT_ISOLATION` and `WATCH_REMOVE_REOPEN`. Real FSEvents require execution outside the command sandbox; the earlier sandboxed run timed out waiting for event delivery. The successful run used actual platform notifications.
- `./scripts/test-native-conversations.sh`: passed autosave/submission/restart, immediate-close flush, concurrent chat creation, source discussion and correction history against the final library.
- `CARGO_BIN="$HOME/.cargo/bin/cargo" ./scripts/build-app.sh`: passed offline Rust/Swift 6 release compilation, generated bridge refresh, packaged renderer/notices verification and strict ad-hoc signing. No dependency was added. Clippy reports only the existing `anchors.rs` `len_without_is_empty` warning; whitespace checks pass.

## Actual native walkthrough

A uniquely identified disposable app used explicit isolated storage. Public native controls and Accessibility observations verified:

1. A visible project ellipsis opens Rename/Remove, and Rename opens the native sheet. Return saves the label. Command-Shift-R opens the same sheet and Escape cancels it.
2. Native specification disclosure and keyboard Down/Return load the original README. Filtering by the renamed project label works; Specifications-only filtering can hide the project while leaving that document open. Clear restores the expanded tree and selected document.
3. The native project context menu removes the project and its children. The restarted app still shows No Projects. Read-only fixture checks confirm the source bytes, original project/specification/conversation IDs and retained records remain, with `opened=0`.
4. Add Project and Return reopen the same folder with its saved renamed label. Opening Chat displays the original `Retained menu discussion` and its message. The fixture upgraded to schema v6.

The AX tree exposes the native outline, disclosure actions, menu item names/identifiers and forms. Some outline-row actions invalidated their AX element after successfully changing selection/expansion; subsequent observations verified the outcome, and visible-coordinate fallback exercised the row menu/context menu. Full VoiceOver, light-mode/text-size/narrow-window acceptance and the remaining M1 pilot are still open. These checks do not claim agent/provider, proposal, iteration or recovery UI acceptance.

Independent Terra review found no material correctness or ownership issue and confirmed the committed source matches the reviewed diff: `f397877` (stable identities/migration/remount regression) and `d1d22e9` (native project controls/outline/lifecycle regression). The earlier catalog lifecycle core is `412598e`. A trailing blank line found during review was removed. No push was performed.
