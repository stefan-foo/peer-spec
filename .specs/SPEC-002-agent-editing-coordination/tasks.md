# Implementation Tasks: Specification editing coordination

## Scope and Inputs

- Requirements: [requirements.md](requirements.md).
- Design: [design.md](design.md), consolidating the previously authorized SPEC-001 extension.
- Preconditions: the user authorized all four implementation increments on 2026-10-03; preserve default Parallel sessions, independent approval, the existing Rust/native ownership and no new dependencies.
- This is a retrospective task record of completed implementation, not a request to execute the change again. The extracted documents and Proposed ADR await review. Evidence is [recorded separately](evidence/reports/implementation.md); live-model effectiveness is not claimed.

## Task 1: Durable per-specification ordering and source settlement

- [x] Complete
- Objective: independent specification queues retain submitted intent, capture fresh source only at eligible dispatch and resume eligible retained work automatically on launch.
- Affected areas: `crates/peer-spec-core/src/agent/scheduling/{types,state,commands,dispatch}.rs`, `agent.rs`, `storage.rs`, `lib.rs`, `conversations/deletion.rs` — admission, schema 10, mode generations, ownership, source settlement and lifecycle.
- Implementation: persist selected/effective modes, frozen input and bounded enqueue receipts; enforce four shared provider slots, fair eligible heads, OS leases, same-spec prerequisites and expected versions; preserve original instructions on revision; hold review/partial/recovery states and explicitly pause/resume failures; preserve existing admissions/source journals during migration.
- Traceability: Requirements 1–3, 8; Design Decisions 1 and Data, State, and Lifecycle 1–5, 8.
- Tests and verification: `scripts/test-core.sh -p peer-spec-core --lib agent::scheduling::tests`; exercise restart fencing, waiting jobs with no reservation, bounds/idempotence, per-spec isolation, dependency/reorder/revision, full/partial review, failed predecessors, cancellation and transactional schema upgrade rollback. Existing deletion and source-recovery regressions must pass.
- Depends on: None.
- Ownership: scheduling state/admission/dispatch and migration owner; shared `agent.rs`/`storage.rs` integration remains sequential.
- Parallelization: Sequential with Task 2 because both change source capture/admission and queue state.

## Task 2: Explicit Single worker input and bounded context

- [x] Complete
- Objective: exact submitted worker instructions retain origin receipts and isolated context without implicitly delegating personal Ask history.
- Affected areas: `agent/capture.rs`, `agent/continuity.rs`, `agent/scheduling/context.rs`, `agent/runner.rs`, `agent/runner/{context,session}.rs`, `agent/prompt_protocol.rs` — filtering, checkpoints, context rotation and supported compaction.
- Implementation: retain only the submitted trigger and explicit refinement for Single worker; separate worker/personal reservations and continuity; retain attributable source receipts independent of scratch; rotate for selected freshness/configuration/inactivity/20 settled jobs; fence uncertain compaction and await its acknowledged correlated lifecycle before the edit turn.
- Traceability: Requirements 2, 4, 5, 8; Design Decision 2 and Data, State, and Lifecycle 3, 6.
- Tests and verification: scheduling history/context/uncertainty/cleanup tests; runner compaction tests require matching item/turn/acknowledgement and reject failure or competing identities. `scripts/test-core.sh` verifies existing Ask, continuation, steering and provider lifecycle contracts.
- Depends on: Task 1.
- Ownership: capture/continuity/context and provider integration; coordinate shared `agent.rs` and output attribution with Task 1/4.
- Parallelization: Sequential with Tasks 3/4 because provider capture and output contracts are shared.

## Task 3: Conservative opted-in source integration

- [x] Complete
- Objective: unambiguous independent changes preserve current source, while already satisfied effects create no redundant revision.
- Affected areas: `review.rs`, `review/{preview,relocation,source_changes,blocks}.rs`, `agent/output.rs` — conflict classification, current-to-merged preparation and application.
- Implementation: capture policy separately from approval; reuse bounded correspondence, retain original proposal evidence and journal exact application bytes; detect full eligible satisfaction; recheck identity/bytes/generation/cancellation; retry once only before journalling and preserve recovery for begun operations.
- Traceability: Requirements 6, 8; Design Decision 3 and Data, State, and Lifecycle 7–8.
- Tests and verification: scheduling clean-merge/satisfied/cancellation tests and existing concurrent/block/multi-file/recovery regressions. Verify independent same-file changes, identical zero-operation outcomes, overlap/ambiguity/encoding/bound refusals, partial acceptance and source changes before admission.
- Depends on: Task 1.
- Ownership: review/source integration and output application; no separate journal or filesystem writer.
- Parallelization: Sequential with Task 4 because both change `agent/output.rs` and reconciliation eligibility.

## Task 4: One fresh scope-limited overlap reconciliation

- [x] Complete
- Objective: one opted-in replacement retains original evidence and exposes compatible or unresolved decisions without expanding authority.
- Affected areas: `agent/reconciliation.rs`, `agent/{capture,output,continuity,runner}.rs`, `review.rs`, scheduling settlement — linked child identity, fresh evidence and decision handling.
- Implementation: permit only classified bounded overlap/ambiguity; retain one child admission, original instruction/base/proposal and recent source-operation evidence without private foreign input; use a separate context and existing provider capacity; reject expanded paths/predecessor mismatches; apply only Compatible with captured source/reconciliation approval; retain unresolved/failure history.
- Traceability: Requirements 3, 7, 8; Design Decision 3 and Data, State, and Lifecycle 4, 7–8.
- Tests and verification: scheduling reconciliation test invokes the child path twice and verifies a single admission, fresh current capture, separate context, original affected paths, denied scope expansion, retained clarification and unchanged disputed source. Run the full core/FFI workspace to verify replay, cancellation and source authority.
- Depends on: Tasks 2, 3.
- Ownership: reconciliation/provider output and review eligibility; existing source owner retains mutation authority.
- Parallelization: Sequential with Task 5 until the complete typed core contract is stable.

## Task 5: Matched native queue, worker and review controls

- [x] Complete
- Objective: the user can submit, inspect, review, revise and control the correct specification job without losing a personal draft or Ask workflow.
- Affected areas: `crates/peer-spec-ffi/src/{scheduling,agent,lib}.rs`, native `Features/Agent/{EditingActivity,AgentComposer,AgentControls,AgentPresentation,ProviderSettingsView}.swift`, shared conversation/workbench views and `ProposalReviewDriver.swift` — typed bridge, native presentation and focused checks.
- Implementation: regenerate bindings; expose effective/pending mode, per-spec overrides, origin receipts, questions/updates/review and versioned waiting controls; retain explicit worker submission and preparation; keep empty worker input from resuming old comments; wrap narrow controls while keeping Submit and neighbors readable; preserve shared draft/choice/reader state.
- Traceability: Requirements 1–5, 9; Design Components and Interfaces and Property 4/6.
- Tests and verification: `scripts/test-native-proposals.sh --editing-coordination-only`, `--agent-edits-only`, `scripts/test-native-conversations.sh --composer-preferences-only`; complete `CARGO_BIN="$(command -v cargo)" scripts/build-app.sh`; inspect rebuilt production toolbar, actual queue/origin/help and light/dark layouts. Mounted fixtures use production full-size toolbar configuration at 1280×820 and 900×600 and configured inspector at 700×520; no real model call is needed for these checks.
- Depends on: Tasks 1–4.
- Ownership: native/FFI integration and regeneration; Swift remains presentation only. Generated output changes only through the established build.
- Parallelization: Sequential with core contract/regeneration work; test/evidence updates may follow after coherent integration.

## Completion Checks

- [x] Requirement-to-design-to-task mappings cover admission, context, ordering, approval, reconciliation, source safety, migration and native controls.
- [x] Focused scheduling checks and full core/FFI workspace pass, including existing default-behavior regressions.
- [x] Focused native coordination, composer preference and approval checks pass.
- [x] Matched complete native release app builds, regenerates bindings and passes local ad-hoc signing checks.
- [x] Complete affected actual app and mounted wide/narrow layouts inspected; truncated Submit and stale unrelated outcome regressions corrected.
- [x] Implementation evidence, rollout/compatibility limits, original research and dedicated specification retained; root analysis removed only after preservation/link validation.
- [ ] Optional live-provider pilot: deliberately select real reconciliation/compaction and comparative latency/context checks before claiming model effectiveness or changing the default. This is a verification opportunity, not new product implementation authorization.

## Authorized refinement — 2026-10-04

Direct Single worker Send replaces preparation/review/send controls. Selected-mode settings visibility, request header ordering, schema-9 repair through schema 10 and explicit Sequential Run now are covered by focused core and native regressions. Run now retains attribution, dependencies, approval and provider/source boundaries while allowing a confirmed independent request to bypass the queue in parallel. Completion and actual validation are recorded in the refinement evidence report.

## Authorized session-queue refinement — 2026-10-04

- [x] Coalesce waiting Sequential and Single worker admissions by originating chat; retain immutable history, order, prerequisite links and exact replay. Refresh only explicitly authorized bounded chat context at dispatch/Run now while retaining captured authority.
- [x] Preserve immediate Ask and update existing waiting chats during pending mode changes; retain legacy frozen scope until explicit update.
- [x] Repair off-page composer Send and failed pre-post intent retention; show actionable blockers without changing row-action authority.
- [x] Show queue positions in native session navigation and observe one cheap read-only revision per mounted specification; prevent queued jobs from starving active Ask observation.
- [x] Run focused/core/FFI/native checks, regenerate the matched release app and inspect actual affected UI.

Traceability: Requirements 1–5 and 9 plus the session queue acceptance; Design Waiting session context and observation. Evidence and compatibility details are recorded in [revisions.md](revisions.md) and the [session queue and Send report](evidence/reports/session-queue-send.md), including unverified visual states and optional provider/performance checks.

## Authorized originating-session controls — 2026-10-05

- [x] Guard Sequential same-chat Ask admission; selection retains the job, Ask shows a pre-send notice and Agent hides it. Confirm dequeue on Ask Send, retain drafts on Cancel and reject dispatch races.
- [x] Route the originating composer Stop to its queue-owned run and persist a five-second Continue window; skip only confirmed cancellation and preserve prerequisites, source settlement and error holds.
- [x] Continue through a new immutable admission at the retained queue position; expose matched native controls and regenerate FFI.
- [x] Complete focused queue/native checks and inspect the rebuilt app; record actual evidence and limitations in [session controls evidence](evidence/reports/session-controls.md).

Traceability: Session mode exclusion and Stop acceptance; Design Originating session controls.

## Authorized cancellation advancement — 2026-10-05

- [x] Wake later work on waiting cancellation and release confirmed ordinary cancellation without a failure pause; retain history and unmet prerequisites.
- [x] Repair cancellation-only legacy automatic pauses after ownership/source checks; preserve error holds and other blockers.
- [x] Remove cancellation from native blocking warnings; retain failure/rejection decisions.
- [x] Run 44 scheduling checks, focused native Activity checks, rebuild/sign and inspect actual affected UI. Evidence: [session controls report](evidence/reports/session-controls.md).

## Authorized active Activity startup — 2026-10-05

- [x] Clear legacy manual/startup/shutdown pause state on launch and activate eligible retained submissions after application setup; preserve error holds, ownership, review, source recovery and uncertain-delivery fences.
- [x] Remove manual Pause from the native/core/FFI contract; retain explicit error recovery and regenerate matched bindings. Keep native observation alive through queue/provider admission.
- [x] Cover both ordered startup modes, legacy compatibility, errors, interrupted work, expired Stop intent and shutdown; adapt native fixtures to explicit intervention holds.
- [x] Complete scheduling/FFI and focused native startup/composer checks, build/sign and inspect rendered Activity. Evidence: [startup activity report](evidence/reports/startup-activity.md).
