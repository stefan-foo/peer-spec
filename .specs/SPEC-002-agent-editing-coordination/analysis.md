# Analysis Document: Specification editing coordination

## Scope

This records the implemented result of the user's 2026-10-03 authorization of all four increments, supporting [Requirements 1–9](requirements.md). It replaces the root investigation as the current implementation analysis. The original investigation is preserved in [historical conflict research](research/conflict-analysis.md); its earlier current-behavior claims and estimates describe the pre-change application.

## Verified Current Behavior

- Each specification has selected/effective editing modes, its own queue generation and a specification-owned worker context. Different specifications share the four-provider limit rather than one application-wide authoring queue.
- Submission freezes input without capturing source or reserving a provider. Dispatch captures current source after predecessor settlement. Partial review and failed prerequisites hold successors.
- Single worker receives the exact explicitly submitted instruction and selected refinement. Switching a personal Ask chat to Agent does not automatically delegate its whole history or synthesize a summary. Prepare worker request copies the selected posted input into an editable draft.
- Sequential sessions retains the originating chat's ordinary captured context; Single worker uses a separate provider continuity binding. Worker checkpoints and originating-job receipts are retained in the readable checked turn-context manifest. These receipts are not a new automatic summarization service or necessarily inline text in a subsequent Ask RPC.
- Clean merging remains an independent policy. It preserves current source changes through the existing conservative correspondence engine; satisfied changes create no redundant source revision.
- Reconciliation is one linked child run with fresh current source, original proposal evidence and recent source-operation receipts. It cannot expand affected files, bypass authority/resource failures or select precedence between disputed requirements.
- The native app exposes mode/queue/context settings, explicit submission, origin receipts, review/questions/updates, versioned waiting-job controls and a resizable inspector. The complete app builds and signs.

## Evidence Reviewed

| Source | Finding and relevance |
| --- | --- |
| [`agent/scheduling`](../../crates/peer-spec-core/src/agent/scheduling/) | Per-specification state, bounded admission, OS-leased dispatch, prerequisites, settlement and worker context. |
| [`agent.rs`](../../crates/peer-spec-core/src/agent.rs) | Explicit action routing, shared provider capacity, worker/personal reservation distinction and shutdown. |
| [`capture.rs`](../../crates/peer-spec-core/src/agent/capture.rs), [`continuity.rs`](../../crates/peer-spec-core/src/agent/continuity.rs) | Frozen input, worker history filtering, selected refinement, retained receipts and separate provider contexts. |
| [`review.rs`](../../crates/peer-spec-core/src/review.rs), [`source_changes.rs`](../../crates/peer-spec-core/src/review/source_changes.rs) | Conservative integration, correspondence classification, generation/cancellation revalidation and exact source journals. |
| [`reconciliation.rs`](../../crates/peer-spec-core/src/agent/reconciliation.rs), [`runner/context.rs`](../../crates/peer-spec-core/src/agent/runner/context.rs) | Single child admission, scope evidence and acknowledged compaction lifecycle. |
| [`storage.rs`](../../crates/peer-spec-core/src/storage.rs), [`FFI scheduling`](../../crates/peer-spec-ffi/src/scheduling.rs) | Transactional schema 9 upgrade and matched typed native contract. |
| [`EditingActivity.swift`](../../macOS/PeerSpecApp/Features/Agent/EditingActivity.swift), [`ConversationSession.swift`](../../macOS/PeerSpecApp/Features/Conversations/ConversationSession.swift) | Explicit worker controls, receipts, retained drafts and personal Ask separation. |
| [Implementation evidence](evidence/reports/implementation.md) | Full core/FFI, focused native checks, final release build and actual light/dark app inspection; named limits. |

## Findings

### Finding 1: Scheduling ownership belongs to the specification

- Evidence: ordered capture and source settlement are per specification, while provider reservations are shared.
- Impact: a waiting/reviewing specification cannot hold the authoring queue of another specification. External editors and another data directory remain outside that ownership guarantee.
- Confidence: High for tested core state and source transitions; throughput fairness under sustained real-model load is unmeasured.

### Finding 2: Worker delegation is explicit text, not discussion summarization

- Evidence: `FrozenInput::prepare_queued` retains only the trigger message for Single worker; native preparation edits a draft and requires submission.
- Impact: conclusions from an Ask discussion must be present in the submitted instruction or an explicitly selected refinement. The application does not ask the personal agent to generate or submit a worker prompt autonomously.
- Confidence: High; source filtering, separate context binding, draft preservation and native submission are checked.

### Finding 3: Text reconciliation cannot establish product intent

- Evidence: deterministic overlap/ambiguity permits one opted-in child; output requires a compatibility or unresolved decision, with existing source checks still enforced.
- Impact: Compatible is a model assessment, not a semantic proof. Contradictory requirements remain a human decision. Live-model reconciliation quality is not established.
- Confidence: High for admission/scope/decision contracts; model effectiveness remains unmeasured.

## Candidate Approaches

1. **Selected:** Rust-owned per-specification queue, opt-in Single worker and independently captured conflict/approval policies. Reuses existing provider reservations, continuity, proposal objects and source journals.
2. **Rejected for this scope:** one app-wide queue, filename-based scheduling, automatic ours/theirs/union precedence, per-agent worktrees and a new collaborative text engine. These either block unrelated specifications or add authority/lifecycle costs without resolving specification intent.
3. **Deferred:** automatic discussion-to-worker summarization and agent-initiated delegation. Neither is implemented or authorized as part of this change; it would need a reviewed input/attribution contract.

## Recommendation

Review this as-built planning set and retain Parallel sessions as default. Evaluate live-provider reconciliation/compaction and comparative context/latency only when deliberately selected. No default-mode change or new product implementation follows from this documentation request.

## Design Readiness

- Ready for design: Yes, for recording the already selected and implemented approach.
- Reason: the user authorized all four increments, the relevant requirements/design are already recorded in SPEC-001, and source/test evidence supports one concrete implementation. This new artifact set and its ADR remain pending document review; no new approval is inferred from test success.
