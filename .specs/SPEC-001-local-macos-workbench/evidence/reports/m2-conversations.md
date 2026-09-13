# M2 durable human conversations — partial increment

Date: 2026-09-13. This increment implements named human chats, retained draft revisions, atomic first submissions, message corrections/history, independent resolution versions, bounded pages, typed async FFI, and native shared composers. M2 remains incomplete; anchored-discussion persistence and UI integration, correction/history controls, and native interaction acceptance remain open. No provider is started by these operations.

## Persistence and core behavior

The current schema is v3. Existing v1/v2 databases receive a consistent database/object backup before additive migration. The catalog, creation journal and captured assets remain intact; future schemas remain rejected through the read-only inspection path. Drafts do not create empty conversations. A first title/message and draft-to-conversation binding commit in one transaction.

`tests/conversations.rs` exercises six public-workbench workflows using real SQLite:

- First-submit identity reconciles after restart; stale saves conflict, a newer saved draft survives an older captured submission, and another submission ID cannot replay the same draft revision.
- A deferred foreign-key failure at COMMIT rolls back the conversation, message, submission and draft clearing. Retrying the same identity after removing the injected fault creates one message.
- Corrections retain attributed versions. Independent message/resolution tokens reject stale actions; a new human reply reopens a resolved conversation.
- Fifty-message pages retain submission ordering after correction and restart.
- The v2 upgrade retains catalog identities and a v2 database/object backup. The existing workbench test also covers v1 and future-schema refusal.
- Message source, tables and Mermaid fences survive formatting; source scripts and uncaptured links/images are inert. Human text containing `@ask` remains human text. Oversize input is rejected.

Run `PATH="$HOME/.cargo/bin:$PATH" ./scripts/test-core.sh`. The full current core/bridge suite passes, including these six workflows (24 tests total). This does not substitute for a real disk-full hardware test or native control interaction.

## Native state and typed bridge

The conversation FFI uses the existing bounded worker dispatcher. Once a mutation has started it can commit even if the caller stops awaiting it; stable draft/submission identities allow reconciliation. Swift owns composer presentation only and calls Rust for durable state.

The native Chat view supports autosaved title/message drafts, formatted/source transcript pages, explicit Message submission, Resolve/Reopen and a detached window using the same `ConversationSession`. Selection is retained per specification. The composer delegates Enter handling to AppKit and checks marked text and Shift before forwarding a submission; that interaction still requires actual native acceptance.

`./scripts/test-native-conversations.sh` compiles the production session, native sources and generated bridge under optimized Swift 6 strict concurrency. Its disposable real-database driver reported:

```text
NATIVE_CHAT_AUTOSAVE_SUBMIT_RESTART=PASS IMMEDIATE_CLOSE_FLUSH=PASS CONCURRENT_CHAT_LIST=PASS
```

This verifies coalesced native autosave, duplicate local Send suppression, atomic submission acknowledgement, unsent-reply recovery through a newly opened bridge, discovery of the existing draft identity, immediate-close persistence, and concurrent initial-list/New Chat retention. It is explicitly a model/bridge integration test, not Accessibility, IME, detached-window interaction, or renderer screenshot evidence.

## Remaining work

- Persist source anchors with their specification scope and integrate typed source-selection commands and attached/unattached discussion UI.
- Expose message correction/history and resolution event history in native controls.
- Exercise actual application quit/cancel interactions and bounded long-history/performance fixtures.
- Exercise actual keyboard/IME, detached-window/focus, VoiceOver, light/dark/narrow/scaled controls and formatted transcript rendering on the running app.
- Continue the remaining M2 integration and M3–M5 work; no overall v1 completion is claimed.

## Independent review

A Terra/high read-only review found two native issues: pending debounced text could be lost on quit, and a late initial draft list could hide a concurrently created chat. The application now retains the model across window teardown and awaits all composer persistence before confirming termination, offering Keep Working when saving fails. Draft listing tracks initial-load completion separately and merges with current identities. Both fixes passed the focused native driver and closure review; no further material finding remained in the implemented human-chat scope. This does not close the explicitly incomplete M2 tasks above.
