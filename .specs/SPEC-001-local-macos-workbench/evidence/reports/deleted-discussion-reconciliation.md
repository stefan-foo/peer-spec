# Deleted discussion reconciliation — 2026-09-18

A loaded composer can outlive its draft's committed deletion. Previously, pressing Delete again attempted a fresh preview and displayed “This draft was deleted. Delayed saves cannot restore it.” The native workspace retained the stale composer.

The workspace now checks the exact durable draft tombstone after a failed deletion operation. A confirmed retirement removes the stale editor and its workspace selection. Newer unsaved input, including message corrections, requires a separate discard confirmation; Cancel retains that input. Missing records and ordinary revision/storage failures are not treated as successful deletion. Live drafts still require their original token-checked scope confirmation.

Confirmed deletion permanently closes the native session. Delayed saves, anchor loads, title refreshes and selection callbacks cannot reopen it or republish its discussion. Genuine errors use the existing readable diagnostic formatter instead of generated Swift enum syntax.

The additive `is_draft_deleted` Rust/UniFFI query reads existing tombstones. It does not modify storage, change deletion authority, remove retained source/run evidence, or require a schema migration. Generated Swift bindings and the native library must be rebuilt together.

## Validation

- `cargo test --locked --offline -p peer-spec-core --target aarch64-apple-darwin conversations::deletion -- --test-threads=1`: **3 passed** using the repository's prepared static SQLite environment; log `.build/discussion-deletion-core.log`.
- `scripts/build-app.sh`: final offline Rust/Swift release build, generated bindings, resource checks and ad-hoc signing passed; log `.build/discussion-deletion-build.log`.
- `scripts/test-native-conversations.sh --discussion-deletion-only`: passed; log `.build/discussion-deletion-native.log`. The final full `.build/conversation-session-driver` also passed with macOS pasteboard access; log `.build/discussion-deletion-full-native.log`. Sandboxed full runs stopped at the unrelated skill-copy pasteboard assertion; the unrestricted run exercised all checks successfully.
- `git diff --check`: passed.
- Core deletion tests cover exact tokens, rollback, retained evidence and retired identities. The added assertions distinguish live, unknown and committed-deleted drafts and verify retirement after reopening storage.
- Native regression checks cover inline/global drafts, successful first deletion, stale saved editors, newer unsaved input, cancellation, late callbacks and a real revision change after the confirmation preview.
- The user's exact preceding interaction sequence was not available. The regression reproduces the observed state by deleting through one workspace while another retains its loaded editor.
- Native walkthrough used a separately identified copy of the rebuilt production app with its actual window/toolbar scene and disposable state. Retiring an inline draft through another core instance left its card visible; clicking Delete removed both card and marker without an error, leaving the surrounding reader intact. New text after retirement triggered the native discard sheet; Cancel preserved that text. The dialog fit without clipping in the default dark appearance. Light appearance and alternate window sizes were not manually repeated.
