# Combined native integration — 2026-10-06

The user authorized committing the previously local `codex/v1` changes, resolving required core integration issues, rebasing `codex/swift-native-adoption-of-common-core` above that branch and pushing the adoption branch. Every new task commit uses author and committer `alex-foo <>`. Main is `078dc87`; the integrated local branch includes `cd5c3fc`, `5ad31dd`, `9157abb` and `5661bb0`. No dependencies were added.

## Combined implementation

The local originating-session and startup Activity behavior is adapted to SPEC-007's writer ownership, command lanes, typed errors, read pool and change feed. Sequential Ask requires explicit withdrawal of this chat's scheduled job. Single worker Ask remains independent. Stop targets the queue-owned run, requests cancellation without blocking for teardown, and Continue appears only after cancellation is confirmed. Rust schedules the five-second deadline; native queue presentation responds to core notices. Retained eligible queues start only after explicit application setup. Error, source-recovery, prerequisite and live-owner holds remain; confirmed cancellation releases eligible later work.

The nullable persisted Stop/Continue deadline requires schema 12. Valid common-baseline schema 11 upgrades in an integrity-checked transaction, preserving records and committing schema/version together. Failed upgrades roll back. Schemas below 11 and newer versions retain the existing refusal rules. The pre-common local branch also wrote schema 11: the read-only inspection distinguishes it by the common run-version column and submission-receipt table. A legacy schema 11 without the common layout is refused without changing its database; an incomplete common layout requires recovery. A newer object layout still takes precedence. SPEC-007 requirements/design record these authorized integration decisions. Swift keeps the earlier strict-concurrency, WebKit and awaited catalog-refresh fixes.

All ten diagnosed test mismatches are corrected. Assertions still protect proposal rejection on human posting, provisional output before ACK, provider ownership, frozen job bytes, execution authority and digests, authorized transcript refresh, and stop observation within one second. Additional integration tests now match explicit Sequential withdrawal, retained shutdown queues and the current schema boundary.

## Verification

- Complete release app build, generated UniFFI bindings, strict Swift 6 compilation, packaged resources and local ad-hoc signature verification passed after the typed-error fix. Existing caches were retained.
- Full core library run: 454 passed, four failed, 11 intentionally ignored. The four failures were corrected or rerun as follows; the full suite was not repeated.
- Sequential atomic submission: one focused check passed, including refusal preserving the draft and absent receipt before explicit withdrawal.
- Shutdown: one focused check passed, preserving eligible queued work without introducing a durable pause.
- Storage: all 11 focused checks passed, including upgrade rollback, record preservation, repeated opening, pre-baseline/newer refusal and the legacy schema-11 collision without database changes.
- Git network failure: one focused check passed outside the sandbox, which had denied binding its disposable loopback port.
- All 458 original non-ignored core library checks and the two added schema-collision checks therefore have passing evidence across the broad run and focused final reruns. The original ten failures passed in the broad run. No model service was contacted.
- FFI tests/compilation and core documentation tests passed; these crates have no standalone FFI or documentation test cases.
- Native startup Activity, editing coordination, Sequential Run now and the proposal review suite passed against the combined branch. They cover retained startup queues/error holds, independent editing, receipt/cancel/retry behavior, recovery blockers, proposal application, relocation, reader refresh and history.
- Actual signed-app inspection confirmed the catalog, document and Activity presentation at representative widths, including the native error row and recovery actions. The quit warning now accurately says queued work is retained and eligible work continues on reopening. The warning's native buttons and layout were inspected in the rebuilt app; startup Activity screenshots were also inspected.
- Native Agent send and originating-session controls passed: queue coalescing, queued Ask advisory, mounted Cancel/Confirm, exactly-once Ask submission, independent worker Ask, Stop/Continue in both modes, five-second expiry, retained drafts and paged inline Ask.
- The native conversation suite passed, including autosave/restart, immediate-close flushing, concurrent chat lists, transcript invalidation, corrections, discussion deletion, inline navigation and message references.
- The focused awaited catalog-refresh check passed.
- The actual native quit warning/lifecycle check passed, including Keep working, draft flushing, confirmed shutdown, idle quit, read failure and directory ownership release.

The final app build passed after rebasing onto `5661bb0`: Rust formatting, release core/FFI, regenerated UniFFI bindings, strict Swift 6 release compilation, packaged resources and local signature verification all succeeded. Logs are retained under `.build/native-adoption-validation/`. The full workspace run was not repeated after the focused fixes; provider/model service and APFS-remount checks were not selected for this increment.
