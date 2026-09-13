# M2 durable human conversations — partial increment

Date: 2026-09-13. This increment implements named human chats, retained draft revisions, atomic first submissions, message corrections/history, independent resolution versions, bounded pages, typed async FFI, and native shared composers. M2 remains incomplete; rendered selection, whole-diagram anchors, explicit reattachment, resolution-event history and native interaction acceptance remain open. No provider is started by these operations.

## Persistence and core behavior

Human conversations were introduced in schema v3; schema v4 adds retained discussion anchors. Existing v1/v2 databases receive a consistent database/object backup before additive migration. The catalog, creation journal and captured assets remain intact; future schemas remain rejected through the read-only inspection path. Drafts do not create empty conversations. A first title/message and draft-to-conversation binding commit in one transaction.

`tests/conversations.rs` exercises eight public-workbench workflows using real SQLite:

- First-submit identity reconciles after restart; stale saves conflict, a newer saved draft survives an older captured submission, and another submission ID cannot replay the same draft revision.
- A deferred foreign-key failure at COMMIT rolls back the conversation, message, submission and draft clearing. Retrying the same identity after removing the injected fault creates one message.
- Corrections retain attributed versions. Independent message/resolution tokens reject stale actions; a new human reply reopens a resolved conversation.
- Fifty-message pages retain submission ordering after correction and restart.
- The v2 upgrade retains catalog identities and a v2 database/object backup. The existing workbench test also covers v1 and future-schema refusal.
- Message source, tables and Mermaid fences survive formatting; source scripts and uncaptured links/images are inert. Human text containing `@ask` remains human text. Oversize input is rejected.

Run `PATH="$HOME/.cargo/bin:$PATH" ./scripts/test-core.sh`. The full current core/bridge suite passes, including these eight workflows (26 tests total). This does not substitute for a real disk-full hardware test or native control interaction.

## Native state and typed bridge

The conversation FFI uses the existing bounded worker dispatcher. Once a mutation has started it can commit even if the caller stops awaiting it; stable draft/submission identities allow reconciliation. Swift owns composer presentation only and calls Rust for durable state.

The native Chat view supports autosaved title/message drafts, formatted/source transcript pages, explicit Message submission, Resolve/Reopen and a detached window using the same `ConversationSession`. Selection is retained per specification. The composer delegates Enter handling to AppKit and checks marked text and Shift before forwarding a submission; that interaction still requires actual native acceptance.

`./scripts/test-native-conversations.sh` compiles the production session, native sources and generated bridge under optimized Swift 6 strict concurrency. Its disposable real-database driver reported:

```text
NATIVE_CHAT_AUTOSAVE_SUBMIT_RESTART=PASS IMMEDIATE_CLOSE_FLUSH=PASS CONCURRENT_CHAT_LIST=PASS SOURCE_DISCUSSION=PASS CORRECTION_HISTORY=PASS
```

This verifies coalesced native autosave, duplicate local Send suppression, atomic submission acknowledgement, unsent-reply recovery through a newly opened bridge, discovery of the existing draft identity, immediate-close persistence, and concurrent initial-list/New Chat retention. It is explicitly a model/bridge integration test, not Accessibility, IME, detached-window interaction, or renderer screenshot evidence.

## Remaining work

- Complete rendered-text selection, whole-diagram validation and attributed explicit reattachment; source-mode anchors are persisted and connected.
- Expose resolution event history; message correction/version-history controls are connected.
- Exercise actual application quit/cancel interactions and bounded long-history/performance fixtures.
- Exercise actual keyboard/IME, detached-window/focus, VoiceOver, light/dark/narrow/scaled controls and formatted transcript rendering on the running app.
- Continue the remaining M2 integration and M3–M5 work; no overall v1 completion is claimed.

## Independent review

A Terra/high read-only review found two native issues: pending debounced text could be lost on quit, and a late initial draft list could hide a concurrently created chat. The application now retains the model across window teardown and awaits all composer persistence before confirming termination, offering Keep Working when saving fails. Draft listing tracks initial-load completion separately and merges with current identities. Both fixes passed the focused native driver and closure review; no further material finding remained in the implemented human-chat scope. This does not close the explicitly incomplete M2 tasks above.

## Source discussions and native correction/history continuation

The source-mode Discuss Selection action supplies the displayed document revision and UTF-16 range. Rust rechecks disk identity/revision, validates UTF mapping, retains the full original source object and stores immutable selection/context evidence with the draft. First submission keeps that same evidence. A retry retrieves its original draft even after source changes, but rejects a changed request using that identity.

Schema v4 adds only `discussion_anchors`; existing v3 chats receive a database/object backup before upgrade. Evidence reads check the stored anchor against the retained original source. Current attachment remains separate: duplicate text becomes unattached, missing source retains original evidence, and corrupted evidence reports recovery failure. Two additional public-workbench tests cover these paths and preservation of existing chats through the v3 upgrade.

Native controls now expose correction and paged immutable version history. Pending corrections block silent termination; completed corrections refresh their attributed message version. The source-discussion/correction driver exercises the same production session and generated bridge.

Independent review of this continuation was attempted but the reviewer could not run because the workspace spend cap was reached. Its review remains outstanding. The earlier human-chat review closure does not imply review of these later changes.

## Actual packaged transcript and quit check

The final CLI build passed optimized Swift 6 compilation, regenerated FFI, strict nested ad-hoc signing, private-library linkage and Info.plist checks. Build log: `/private/tmp/peer-spec-quit-fix-build.log`.

A disposable fixture seeded through the generated public bridge opened an anchored discussion in the actual signed app. The contained WebKit capture retained a formatted table, bold text and one Mermaid SVG (`htmlLength=15597`, `svgCount=1`). Artifacts are `/private/tmp/peer-spec-conversation-demo/window-final.png`, `transcript-final.png`, and `transcript-final.json`. AppKit's window bitmap omits the remote WebKit surface; the separate WebKit snapshot is the actual transcript image. These are rendering evidence, not control interaction.

This fixture exposed an AppKit termination-loop stall when `terminateLater` was called from the renderer's MainActor task. The delegate now cancels the initial quit, returns to the ordinary run loop while pending writes are awaited, and retries termination only after preparation succeeds. The final fixture exited with status 0 after exporting its window, transcript DOM and WebKit snapshot. Unsaved input still keeps the app open unless the user explicitly chooses Quit Without Saving.

The existing build-output containment guard also passed actual early-refusal tests for parent traversal and a symlink escape, preserving the external marker bytes. No external dependency was added or source specification file mutated by the conversation commands.
