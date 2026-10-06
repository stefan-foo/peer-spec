# Investigation of the ten core test failures

**Update, 2026-10-06:** The user authorized fixes and integration of the local `codex/v1` session controls, including required core changes. All ten test corrections described below have now been applied permanently. The combined validation and its limits are recorded in [native-integration-macos.md](native-integration-macos.md). The investigation below is retained as historical evidence.

Investigated on 2026-10-05 at `cc95f1e`, following the native adoption repair. All ten original failures reproduced individually. The investigation then changed only temporary test fixtures/assertions, ran focused probes against unchanged production code, and restored every test source byte-for-byte. No production behavior or permanent test assertion was changed.

**Result: all ten failures are explained by stale expectations, invalid fixtures or incorrect measurements. No production defect was demonstrated by these failures.** This does not certify the entire core: the original tests remain failing until the test corrections are applied, and the full workspace was not rerun.

## Classification and evidence

| Failing check(s) | Count | Cause | Focused verification |
|---|---:|---|---|
| Versioned change notices | 1 | Incorrect expected count. Two accepted run notices, one steering notice and two unversioned recovery notices total five, not four. | Expecting five passes; duplicate/older run rejection assertions remain. |
| Suggestion after a person message | 1 | Superseded behavior expectation. Approved suggestion-continuation behavior requires the new message to reject outstanding suggestions; `AlreadyDecided` is correct afterward. | Expecting blocked rejection passes while preserving following-message, collapse and no-inline-decision assertions. |
| Streamed answer before start acknowledgement | 1 | Reads a persisted preview immediately after a provider barrier. The barrier confirms frames were processed, but SPEC-007 deliberately throttles preview snapshots to once per second. | Waiting for the persisted preview passes. No final message is published and the worker remains unfinished until start acknowledgement, as the original test requires. |
| Dispatcher settlement and released capacity | 2 | Fake active runs hold no OS ownership leases. Recovery correctly marks those rows interrupted and releases their reservations before the dispatcher can exercise the intended wake-up. | Holding leases for the synthetic active runs, then releasing them on settlement, makes both original scheduling/wake-up assertions pass. |
| Legacy frozen scope | 1 | Compares raw JSON serialization, although parsed values are identical. Dispatch reserializes the execution record; JSON object key ordering is not a scope change. | Comparing parsed values passes both legacy and explicitly updated cases; the existing capture-scope assertions remain. |
| Run now frozen input; later Ask/comment context; updated Run now admission | 3 | Compares the refreshed execution record in `agent_admissions` with the original queued input. The implementation intentionally persists what executes there; `editing_jobs.input` retains the original submitted job bytes. | All three tests pass with stronger checks: original job bytes unchanged, both retained and executed digests valid, and all execution fields identical to the original except explicitly authorized transcript messages and message version. Existing receipt replay, submitted-instruction, approval, model and capture/context assertions remain. The dispatch test exercises Sequential and Single worker modes. |
| Durable stop within one second | 1 | Measures operation return after provider teardown, rather than observation of the durable stop. Transport observes cancellation, then its owned process spends up to two seconds on graceful cleanup. | A token-observation probe passes every setup phase. Observation is 601–668 ms after the committed stop; phases involving transport return after about 2.63–2.68 s. |

## Source and specification anchors

- `change_feed/tests.rs:251` accepts five publishes but expects four at line 267; `change_feed.rs:164` versions only supported record kinds, and `publish` increments once per accepted notice.
- SPEC-001 requirements, **Suggestion continuation and history — approved 2026-09-18**, explicitly require rejection on a new human message. `conversations.rs:1177` implements that in the posting transaction; `review/presentation.rs:75` blocks decisions on a decided proposal. The test at `review/presentation/tests.rs:550` retains the earlier expectation.
- SPEC-007 design §5.1 permits snapshots at most once per second. `agent/runner/session.rs:32,262` implements that interval; `agent/session_protocol_tests.rs:159` immediately reads the persisted snapshot.
- `agent/persistence.rs:355` recovers an active run when its OS lease is available. `agent/scheduling/dispatch.rs:513` runs that recovery before claiming a head. The synthetic active rows at `agent/scheduling/tests.rs:2373,2433` omit those leases.
- SPEC-004 requirements, **Session queue and Send refinement — authorized 2026-10-04**, authorize latest bounded originating context at dispatch/Run now while retaining admitted model, approval and scope. `agent/capture.rs:193` refreshes that transcript. `agent.rs:645` explicitly replaces the execution admission at dispatch; the retained job row remains separate. The three whole-record comparisons are in `agent/scheduling/tests.rs:1101,1652,1980`; the legacy comparison is at line 2032. Tests and documentation should distinguish original submitted input from resolved execution input instead of treating both records as immutable byte copies.
- SPEC-007 REQ-054.3 requires the stop to be **observed** during setup within one second. `agent/stop.rs` reads at a 900 ms interval; `agent/transport.rs:149` checks between receives. `agent/transport/process.rs:166` has a separate two-second teardown grace. `agent/stop_tests.rs:78` measures after the setup call has returned and teardown has completed.

## Stop-observation measurements

| Setup phase | Stop observed | Operation returned |
|---|---:|---:|
| Process start and initialize | 627 ms | 2.628 s |
| Discovery | 638 ms | 2.658 s |
| Prompt protocol | 601 ms | 0.603 s |
| Runtime proof | 657 ms | 2.669 s |
| Integration settings | 668 ms | 2.677 s |
| Thread start | 657 ms | 2.659 s |

The observation probe watches the token that `StopCheckpoint` cancels upon reading the durable flag; it does not itself poll the database or trigger cancellation. The fixture still commits its stop after 300 ms. No provider/model service was contacted.

## Validation limits and follow-up

Seven fixture/measurement probes and the three admission-authority probes passed with production source unchanged. The original failing logs remain under `.build/native-adoption-validation/peer-spec-recheck-*.log`; diagnostic logs remain under `.build/core-failure-probes/`. Temporary originals are also retained there for audit. Restored tracked source matched Git before this report was added.

Apply the identified test corrections as a separate change, keeping the stronger authority/digest assertions and separating stop observation from cleanup duration. Keep lifecycle cleanup coverage rather than simply increasing the one-second observation limit. No semantic core change is justified by these ten failures. The two-second teardown delay is observable latency and may merit a separately authorized product change if faster stop completion is wanted; it is not a breach of the stated observation bound.
