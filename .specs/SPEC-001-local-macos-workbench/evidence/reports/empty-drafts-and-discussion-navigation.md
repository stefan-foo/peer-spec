# Empty drafts and a single inline discussion presentation

Verified 2026-09-14 against the signed `.build/Peer Spec.app` and the isolated `.build/Peer Spec empty-drafts-ui Test.app`.

## Behavior and ownership

- Rust retains empty global, inline and reply composers in memory. A title or whitespace-only body does not create draft/anchor rows. The first meaningful body persists the draft and original inline evidence.
- Clearing an unposted draft removes its saved versions and anchor association. The live composer retains its selection and advancing revision for continued typing. Clearing a reply removes unsubmitted text; submitted versions, receipts and required discussion records remain.
- `conversations/drafts.rs` owns these transitions. A transient reply records its actual durable base separately from its local revision, preventing equal revision numbers in different workbench instances from authorizing a stale clear. Cross-instance saves, reads and deletion check durable collisions.
- Schema v13 removes legacy unposted drafts whose bodies have always been whitespace-only. The existing migration backup precedes transactional cleanup. Previously meaningful drafts, posted history and immutable objects remain retained. Public FFI signatures are unchanged; empty draft identities no longer survive restart.
- The native discussion browser is an index for located inline threads. Selecting one refreshes its anchor, navigates to its source, opens the existing session and closes the browser. Global and unattached threads remain readable in the browser. A shared native menu makes Open in Window optional across thread presentations; Resolve remains directly available.

## Validation

- `scripts/test-core.sh`: **90 passed, 4 existing tests ignored**. Includes clear/retype, stale submissions, equal local/durable revision collisions, stale deletion, submitted history and v12-to-v13 cleanup/backup fixtures. Log: `.build/empty-drafts-core.log`.
- `scripts/build-app.sh`: release build, matching generated bridge, formatting and signature checks passed. Log: `.build/empty-drafts-build.log`.
- `scripts/test-native-conversations.sh`: passed with production Swift sessions and the real async bridge. Covers whitespace, title-only input, autosave, clear/retype, immediate-close flush, restart, shared deletion and navigation from another document to the existing inline session. Log: `.build/empty-drafts-native.log`.
- Native fixture build and signing passed. Log: `.build/empty-drafts-fixture.log`.
- Actual native controls: clicked the paragraph gutter plus; SQLite showed only the preexisting global draft and **zero inline draft/anchor rows**. Typed a temporary comment; one inline draft and anchor appeared. Selected all and pressed Backspace; both disappeared. Retyped and posted a local fixture comment successfully.
- Actual native navigation: collapsed that thread, opened Discussions, switched to Inline, and inspected the compact list without a duplicate transcript/editor. Selecting its row closed the sheet and revealed the same comment and composer in document flow. The secondary menu contained Open in Window; no detached window was needed.
- `git diff --check` passed. Static review identified the stale clear/read and stale deletion races; regression tests protect both fixes.

These checks invoked no model turn and make no new claim about provider behavior or completion of the remaining v1 work. The native fixture retains its posted local test comment for inspection.
