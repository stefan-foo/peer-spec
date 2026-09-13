# M1 Rust workbench verification

Date: 2026-09-13. Scope: production Rust catalog, file reader, creation, storage and generated native bridge. This is evidence for the first workbench increment, not completion of conversations, providers, source-history review or all v1 requirements.

The core uses Rust 1.98.1 and the reviewed private SQLite 3.53.4 archive. Focused checks ran with `LIBSQLITE3_SYS_USE_PKG_CONFIG=1`, `SQLITE3_LIB_DIR=.build/sqlite-prefix/lib`, `SQLITE3_INCLUDE_DIR=.build/sqlite-prefix/include`, `SQLITE3_STATIC=1` and the locked offline workspace.

`cargo test --locked --offline --workspace` passed the seven persisted workbench workflows, active-scan cancellation and polled-Future/drop worker test. A subsequent targeted real-filesystem regression for a project reappearing between observation and publication also passed. These ten checks cover:

- Dual-root discovery, cached scope/token filtering, canonical aliases, replacement identities, missing roots and Locate refusing overlapping specification authority.
- Exact UTF-8 BOM/CRLF source, byte-offset heading anchors, escaped source HTML, GFM tables/Mermaid fences, captured image bytes and invalid-encoding refusal.
- Creation preview parent changes, exclusive publication and collision refusal.
- A failed catalog registration after source publication, exact-once database finalization after restart and preservation of an externally edited README with a recovery warning.
- Supported schema migration with retained database/content backup and refusal of a future unknown schema before opening a writer.
- Cooperative cancellation during a real scan without replacing the last published catalog; cancellation of a dispatched operation after its native future has been polled and dropped.
- Revalidation of an unavailable project observation before catalog publication.

The bridge uses two application workers and a queue of sixteen requests. Its constructor is async too, so migration/recovery does not run inside the native main actor. Scans observe outside the SQLite mutex and publish through a checked transaction. Traversal, reads and parsing have cancellation checkpoints. A canonical creation already in progress is journaled through its outcome; cancelling a view does not claim to undo its writes.

Storage version 2 adds nullable creation title/digest evidence. Existing version-1 databases receive a consistent SQLite backup and immutable-object backup before the additive transactional migration; unknown legacy creation evidence remains absent. Restart only completes catalog registration for a verified, already published creation. Unfinished staging or changed source remains retained for recovery; no automatic source write or blind cleanup occurs.

Independent Terra/high review found two material issues: opening a future schema with write capability before checking its version, and publishing an obsolete unavailable-project observation. Both were fixed and independently rechecked in source. A further BOM heading failure was reproduced in a disposable copy and added to the existing source workflow before the fix passed. Commit-specific review remains recorded in the task checklist.

Native optimized build, actual WebKit behavior and final bundle/control-interaction evidence are tracked separately in `m1-native.md`. Rust tests do not claim Accessibility interaction or a completed native pilot.
