# Originating-session controls — 2026-10-05

Sequential Ask selection leaves scheduled work intact and shows a pre-send information notice. Returning to Agent hides the notice. Send requires native confirmation to remove the waiting job before posting the Ask message; Cancel preserves Ask selection, draft and queue. Single worker retains independent personal Ask without confirmation or withdrawal. Running/review/recovery work must settle before Sequential Ask admission.

The originating Agent composer controls its ordered job through Stop. Rust persists the five-second deadline, requests cancellation and waits for confirmed provider termination and ownership release. Explicit Continue creates a new immutable admission at the same ordinal, retaining captured authority/input and rewiring waiting prerequisites. Expiry skips only confirmed stopped work; required results, source recovery and explicit queue pause retain their existing guarantees. Single worker Ask Stop still targets the personal turn.

## Executed validation

- `scripts/test-core.sh -p peer-spec-core scheduling --lib`: 40 passed, 2 intentionally ignored fixture seeders. Covers Sequential Ask exclusion/dequeue races, safe Single worker Ask, locally owned capture cancellation, foreign ownership, five-second expiry, continuation, dependency holds and schema migration. Log: `.build/session-controls-core.log`.
- `scripts/test-core.sh -p peer-spec-ffi --lib`: 1 passed. Log: `.build/session-controls-ffi.log`.
- `scripts/test-native-conversations.sh --agent-send-ui-fixture`: passed mounted production composer checks at 900 and 480 point widths. Ask selection retains work without a modal; Agent hides the notice; actual Send/Cancel/confirmation post exactly one Ask after dequeue. A deliberately missing executable prevents a provider turn on the confirmed test send. Synthetic owned turns exercise Stop in both modes, Continue and real five-second expiry, draft retention and explicitly paused queues. Existing queue coalescing, badge, paged input and pending-mode regressions also pass. Log: `.build/session-controls-native.log`.
- Complete `scripts/build-app.sh`: Rust formatting, regenerated Swift bindings, release build, resources and ad-hoc signing passed. Output: `.build/Peer Spec.app`; log: `.build/session-controls-build.log`.
- `git diff --check`: passed.

## Actual app inspection

A separately signed review copy used `local.peerspec.session-controls-review` and explicit disposable data under `.build/session-controls-review-state`. At 1280×820 in dark appearance, the inline Sequential composer visibly retained queue positions 1/2 and its draft through Ask selection, Agent selection, Send confirmation and Cancel. The information notice disappeared in Agent; the native alert appeared only on Send. The draft, model/reasoning controls, queue receipt and neighboring inline navigation fitted without clipping. Single worker Ask remained enabled beside queued work without that notice. A synthetic worker owner demonstrated the actual session Stop control and confirmed stopped work became Skipped after the deadline, preserving the draft and paused queue. No real provider turn was launched.

The actual app's short-lived Continue notice was not captured during manual inspection; mounted native checks pressed the actual Continue button and verified its resulting admission in both modes. A retained legacy synthetic run in the review data showed its pre-existing missing-row error, so that fixture does not establish live-provider transcript/outcome behavior. Fresh light appearance, detached windows, real-provider cancellation latency, APFS remount and model effectiveness were not separately exercised. Earlier interrupted native compiles/timeouts are superseded by the final successful focused run, not counted as passes.

## Compatibility and scope

Schema 11 adds nullable `editing_jobs.session_stop_until`; migrations preserve existing admissions and repair prior supported schemas transactionally. Older schema-10 app builds refuse a migrated data directory. `EditingJob.resume_available` and three session commands require the regenerated matched native bindings. Frozen admissions and stopped history remain immutable. No dependency was added. Root `HANDOFF.md` remains read-only continuation context.

## Follow-up: automatic cancellation advancement

The screenshot exposed the older general cancellation rule outside session Stop. Waiting withdrawal now wakes the owning dispatcher. Confirmed ordinary cancellation releases independent work and retains Cancelled history; it is excluded from active predecessor and fair-dispatch barriers. Legacy automatic cancellation-only pauses are released after confirmed stopped state and OS lease release, provided no source reservation or other blocking outcome exists. Explicit user/restart pauses, failed/rejected outcomes, unmet saved-result prerequisites and the five-second session Stop continuation window remain authoritative. No schema or FFI change was required for this correction.

Executed final follow-up validation:

- Focused waiting-cancellation regression: 1 passed. `.build/cancellation-core-focused.log`.
- Scheduling library suite: 44 passed, 2 intentionally ignored fixture seeders. `.build/cancellation-core.log`. New tests cover both ordered modes, stale cancellation versions, background wake/advancement, required-result holds, owner lease release, legacy automatic-pause repair and preservation of explicit pauses, failures and source recovery.
- Complete signed app build passed. `.build/cancellation-build.log`.
- `scripts/test-native-proposals.sh --editing-coordination-only` passed. `.build/cancellation-native.log`. Mounted Activity checks retain Cancelled rows with no blocking warning or Skip action; a separate synthetic Failed row still requires explicit Skip and resume. Existing coordination, source and draft checks remain passing. Existing accessibility-deprecation and NSTableView reentrancy warnings were logged.
- Actual rebuilt review app used the separate disposable `.build/cancellation-review-state` directory. At 1280×820 in dark appearance, Activity accessibility inspection confirmed one Cancelled history row and no blocking banner/Skip action. The main-window screenshot excludes the native popover; the complete popover was inspected from the production-window fixture capture `.build/editing-activity-cancelled-history.png`, confirming readable history, instruction, outcome and neighboring controls without clipping.
- `git diff --check` passed. No real-provider turn, new light/detached matrix or real-provider cancellation-latency test was run. The running regular app and its state were not modified.
