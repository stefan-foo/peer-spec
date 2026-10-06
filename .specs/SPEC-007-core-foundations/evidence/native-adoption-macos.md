# Swift native adoption — macOS validation, 2026-10-05

**Later integration, 2026-10-06:** The user authorized committing the local `codex/v1` changes, adapting required core code, rebasing this branch above them and pushing it. The combined result is recorded in [native-integration-macos.md](native-integration-macos.md). The scope and failures below describe the earlier main-only validation.

Scope: review and repair the already implemented Swift adoption of SPEC-007 against `upstream/main` at `078dc87`, preserving native behavior and avoiding semantic core changes. Work is on `codex/swift-native-adoption-of-common-core` in an isolated managed worktree; the original `codex/v1` checkout and its local changes were preserved. No dependencies were added and nothing was pushed.

## Repairs

- Keep operation closures and their storage/Git forwarding closures on `@MainActor`, so generic results do not cross an implicit actor boundary under Swift 6 strict concurrency.
- Construct WebKit host user scripts on the main actor.
- Await the shared coalesced catalog refresh before navigation after a mutation. Separate catalog snapshot lifetime from sidebar search generations, so a change-feed notice cannot supersede the snapshot needed to open a specification. A deterministic native regression holds both reads and verifies that the mutation waits for the newer read to finish.
- Install the packaged renderer protocol and WebKit host shim in the two reader probes that omitted them.
- Update native fixtures to follow the core's selected editing action and saved personal model choice. Save provider configuration and await autosave/composer advice before the editing fixture submits to its paused queue. Worker dispatch remains a separate core-owned model decision.
- Apply rustfmt to two long calls in `agent/scheduling/dispatch.rs` required by the app build's format gate. These are the only core edits; there is no Rust semantic or FFI contract change.

## Environment

Apple Silicon macOS; Swift 6.0.3 and pinned Rust 1.98.1. Builds use checked-in locks and vendored inputs offline. Cargo is installed outside the default task PATH; native fixture scripts use `PATH=$HOME/.cargo/bin:$PATH` and the app build uses `CARGO_BIN="$HOME"/.cargo/bin/cargo`.

## Completed checks

- `scripts/build-app.sh`: release Rust/FFI, rustfmt check, regenerated UniFFI bindings, strict Swift 6 release compilation, packaged renderer/resources, and ad-hoc signing verification passed after the production fixes.
- `scripts/test-native-reader.sh`: passed all renderer callback, refresh/position, selection/scrolling, typography/reference and native asset checks.
- `scripts/test-core.sh -p peer-spec-core --lib submission`: 14 passed, 442 filtered out.
- `scripts/test-core.sh -p peer-spec-ffi`: compilation passed; the FFI crate has no standalone unit tests.

The native suites ran serially against disposable data. Final passing runs:

| Native check | Result |
|---|---|
| Conversations (default), focused awaited catalog refresh, agent-send availability | Pass |
| Quit/lifecycle | Pass: warning/cancel/confirm flush and directory release |
| Proposals/recovery presentation | Pass |
| Editing coordination, sequential Run now, activity/inline | Pass |
| Project lifecycle and catalog ordering | Pass |
| Storage controls, typed errors, repository Git bridges | Pass |
| Reader discussion rail | Pass: navigation, scrolling, drafts, resize, source, stale revisions |
| Diagram zoom | Pass after one initial renderer timeout; stage reporting now identifies future timeouts |
| Transcript (default) | Pass: toolbar/catalog/find, two-column resize, first global message, mounted renderers, initial bottom, position restoration and explicit navigation |

Two existing native fixtures also needed compilation repairs: move a throwing launch-configuration expression out of `precondition`, and remove a circular global `model` declaration while making the rail fixture's relaunched model mutable. Reader and editing fixture repairs are described above. The transcript fixture now uses the production default window size, native toolbar and hosting controller, mounts the empty discussion directly, then resizes to the 900-point minimum before submission. Its old below-minimum startup/transition setup triggered an AppKit update-constraints loop; no production layout change was needed. These changes retain the behavior assertions.

The signed production app was launched with disposable storage. Actual UI checks opened the checkout as a project, discovered specifications, displayed Markdown and Mermaid content, opened activity, created an empty global discussion, posted a local comment and verified its formatted rendering. The app was then quit. No real model turn was started.

Local logs are retained under `.build/native-adoption-validation/`; they are ignored build evidence rather than committed files.

## Common-core test failures outside this repair

`scripts/test-core.sh` stopped at the core library: **435 passed, 10 failed, 11 ignored** (147.99 s). The following tests failed without semantic changes to the core:

| Test | Observed failure |
|---|---|
| `agent::runner::session_protocol_tests::streamed_answer_stays_provisional_until_completion_and_start_ack` | Preview read “Completed before”; expected “Completed before acknowledgement”. |
| `agent::scheduling::tests::scheduling_dispatcher_starts_the_next_job_when_the_running_one_settles` | Dispatcher did not reach the fixture's waiting state within its bound. |
| `agent::scheduling::tests::scheduling_dispatcher_wakes_when_another_specification_releases_capacity` | Job read `Preparing` where the synthetic capacity fixture expected `Queued`. |
| `agent::scheduling::tests::scheduling_run_now_retains_frozen_input_and_replays_while_another_edit_is_active` | Stored admission JSON differed after dispatch. |
| `agent::scheduling::tests::scheduling_session_dispatch_includes_later_ask_answers_and_comments_under_frozen_authority` | Stored admission JSON differed after dispatch. |
| `agent::scheduling::tests::scheduling_session_legacy_admissions_keep_frozen_scope_until_explicit_update` | Stored admission JSON differed after dispatch. |
| `agent::scheduling::tests::scheduling_session_run_now_keeps_updated_admission_and_refreshes_only_authorized_context` | Stored admission JSON differed after dispatch. |
| `agent::stop::tests::durable_stop_is_observed_during_every_setup_phase_within_one_second` | Process start/initialize observed stop after 2.6336 s. This run overlapped native compilation. |
| `change_feed::tests::versioned_notices_skip_versions_already_published` | Latest sequence was 5; fixture expected 4. |
| `review::presentation::tests::a_person_message_after_the_suggestion_collapses_it_in_the_presentation` | Reject decision read `AlreadyDecided`; fixture expected `Available`. |

These results do not establish whether each failure is a stale fixture, timing issue or core defect. No assertions were weakened and no core behavior was changed to make this run pass. Later workspace targets did not run because cargo stopped on the core library failures. The full core workspace is **not verified** by this session.

## Focused failure recheck

After native validation, each of the ten failed core tests was rerun individually with `scripts/test-core.sh -p peer-spec-core --lib <test-name> -- --exact --test-threads=1`, using the cached build and with no native compilation running. All ten reproduced. Individual logs are retained in `.build/native-adoption-validation/peer-spec-recheck-*.log`.

- The change-feed test has an incorrect count: two accepted run notices, one steering notice and two recovery notices total five, while it asserts four.
- The legacy-admission failure compares serialized JSON strings whose parsed values are equal; the mismatch is serialization rather than a changed captured scope at that failing assertion.
- Three other admission comparisons have actual differences: the stored manifest includes later conversation messages and a newer message version. Tests require the original admission bytes to remain unchanged even though the dispatched capture may refresh authorized context. Whether persistence or the test contract should change needs core review.
- Both dispatcher failures reproduce with their synthetic running-job/capacity fixtures. Their fixture synchronization and reservation assumptions still need review before declaring them core defects or stale tests.
- Provider completion still exposes the shorter provisional preview at the assertion; the stop-latency check again observes cancellation after 2.631 s against a one-second bound. Compilation contention does not explain the repeat.
- Proposal rejection remains blocked as `AlreadyDecided` after the follow-up comment, while that test expects decisions to remain available. The proposal lifecycle needs review.

These failures cannot collectively be dismissed as stale tests. The passing native flows establish the exercised application behavior, not every provider, admission and queue invariant. No semantic core change was made during this diagnostic follow-up.

## Completed failure investigation

The subsequent source/specification investigation and temporary diagnostic probes explain all ten failures as stale expectations, invalid fixtures or incorrect measurements, without changing production code. See [core test failure investigation](core-test-failure-investigation.md) for classifications, stronger admission checks and stop-observation measurements. The earlier sections record the original failures and first recheck; they are superseded by this investigation for root-cause classification. Original tests were restored and still require corrections; the full workspace is not claimed passing.

## Scope limits

This is native API adoption, not completion of all SPEC-007 requirements. Budget measurements, the parity ledger, CI and real-provider/model turns are outside this verification. Specification task boxes remain unchanged until their complete obligations are demonstrated.
