# Filesystem reconciliation and archive — 2026-09-14

Implemented the user's branch-checkout/external-removal clarification: missing configured roots and disappearing candidates reconcile quietly. The native main tree projects available records only. Projects → … → Specification Archive exposes unavailable records and their retained discussions, with Locate remaining identity checked. The selected reader stops loading an archived specification; a removed document selects another current inventory entry. Existing drafts and reading coordinates remain retained.

Rust distinguishes missing source entries from generic I/O failures. Missing application storage, permissions, encoding and conflicting source authority remain errors. SQLite keeps its existing availability/history model; there is no new database migration or source backup format. The new native NotFound error and standalone-refresh command require matched regenerated UniFFI bindings and Rust library, produced by the normal app build.

Standalone watches group registered locators by existing parent and filter events to those source paths, including event-loss recovery. They never enumerate sibling source. A recreated same-path folder receives a separate verified record; old history remains archived. No automatic source restoration or deletion occurs. Bulk archive/local-session deletion and backups of uncaptured files are not implemented here.

## Validation

- Targeted Rust run passed: core unit tests plus `workbench_flows`, `project_lifecycle`, `conversations` and `cancellation`. Two pre-existing manual native-fixture seed tests remained ignored. New checks cover missing defaults, root removal/return and restart with a retained draft, same-path recreation, standalone reconciliation, disappearance between observation/publication and a real invalid-root warning.
- `scripts/build-app.sh` passed, including generated bindings, Swift 6 compilation and strict ad-hoc bundle signing verification. Output: `.build/Peer Spec.app`.
- `scripts/test-native-projects.sh` passed with macOS process access: existing rename/close/reopen isolation checks, real FSEvents, archive removal/return with draft and reading position retention, deleted selected document, and standalone archive/return. Its sandboxed attempt timed out waiting for FSEvents; the rerun outside that sandbox passed.
- `scripts/test-native-reader.sh` passed with macOS process access: exact proposal diff, renderer selection, focused placement, native inline slots, start-discussion callbacks and appearance. The sandboxed attempt could not launch WebKit; the unsandboxed rerun passed.
- Real UI walkthrough used the separate `.build/Peer Spec archive-controls Test.app` and its disposable `.build/archive-controls-fixture` data: activated the restyled gutter action; opened the archive menu and empty state; moved the fixture source folder; opened its automatically appearing archive row; read the original saved global discussion; restored the folder and observed the same reader return. The fixture folder was restored afterward. No agent turn was started.
- `git diff --check` passed. Concurrent reader edits interrupted two initial native compilations; they were preserved and subsequent compilations passed.

The gutter retains 26px targets and source-checked callbacks, with 16px symbols, transparent resting backgrounds and a tinted hover state. The walkthrough verified dark appearance; automated renderer checks also cover appearance switching. This report does not claim a complete keyboard/VoiceOver or light-mode visual audit.
