# Design Document: Specification editing coordination

## Overview

The selected design extends the existing Rust core, checked proposal/source journal and native Swift shell. Rust owns immutable submissions, queue claims, provider capacity, context and source settlement; Swift owns presentation and explicit human controls. This document consolidates the already authorized [SPEC-001 design extension](../SPEC-001-local-macos-workbench/design.md#specification-editing-coordination--authorized-2026-10-03), after rereading the recorded requirements. It is an as-built design for review, not authorization for new code or a second implementation.

## Goals and Non-Goals

- Goal: independent per-specification editing modes, fresh ordered capture, inspectable source outcomes and opt-in bounded integration.
- Goal: keep personal Ask available in Single worker and chats without scheduled Sequential editing work, retain independent bindings and preserve drafts; explicit ordered submissions authorize context from their originating chat.
- Non-goal: unrequested discussion summarization, autonomous agent-to-worker submission, shared peer delegation, Electron controls, cross-project scheduling or semantic compatibility proof.

## Architecture

```mermaid
flowchart LR
    Chat[Native chat: explicit Agent submission] --> Admission[Rust frozen input and durable job]
    Admission --> Queue[Queue for this specification]
    Queue --> Capture[Fresh source after predecessor settlement]
    Capture --> Provider[Shared provider capacity: four]
    Provider --> Proposal[Immutable proposal and answer]
    Proposal --> Decision[Review or captured automatic policy]
    Decision --> Journal[Checked current-source journal]
    Journal --> Receipt[Verified source outcome and retained receipt]
    Receipt --> Queue
    Proposal --> Reconcile[Opted-in overlap: one child turn]
    Reconcile --> Decision
```

There is one owned dispatcher per explicitly active specification queue. Other specifications have separate leases/heads and can progress within provider capacity. SQLite transactions cover short claim/version changes; source capture and provider execution occur outside them.

Existing architecture direction is recorded in [native macOS ADR-001](../SPEC-001-local-macos-workbench/adrs/001-native-macos.md) and [reusable Rust core ADR-002](../SPEC-001-local-macos-workbench/adrs/002-reusable-rust-core.md), both retaining their current Proposed status. The [rejected app-owned-tool-only ADR-003](../SPEC-001-local-macos-workbench/adrs/003-app-owned-agent-file-tools.md) remains rejected: shell/script tools stay available within the existing provider boundary. [This change's ADR](adrs/001-per-specification-editing-authority.md) records the coordination decision as Proposed.

## Design Decisions

### Decision 1: Per-specification ordered jobs with settlement-gated mode activation

- Decision: persist selected/effective modes and a source generation per specification; activate the selected mode after existing editing/review/recovery work settles, without restarting. Retain immutable submitted turns, but coalesce waiting admissions by originating chat at one logical queue position. Startup activates eligible retained queues; eligible specification heads use round-robin dispatch order within shared capacity.
- Rationale: one request may affect several documents, and unrelated specifications must not share one authoring queue. A view or pending mode cannot authorize execution.
- Alternatives evaluated: app-wide queue and filename ownership rejected for this scope; independent Parallel sessions retained as the default comparison mode.
- Related ADR: [per-specification editing authority](adrs/001-per-specification-editing-authority.md).

### Decision 2: Explicit worker instructions and isolated continuity

- Decision: new ordered submissions authorize bounded context from the originating chat at dispatch. Single worker excludes unrelated discussion exports and uses a specification-owned context. Selected refinement remains explicit. Personal Ask bindings stay independent. Older immutable admissions retain their frozen scope until explicitly updated.
- Rationale: switching composer mode starts nothing; explicit Agent/Submit work authorizes the originating chat’s decisions and corrections to apply to the same waiting work, without synthesizing a summary or importing another chat.
- User clarification: the Single worker composer now offers Comment / Ask / Submit work. Its primary Send/Enter directly admits the exact draft as RequestEdit; personal Ask remains Answer. Parallel and Sequential retain Comment / Ask / Agent. PrepareWorkerRequest is retained only for historical core compatibility; native prepare/review/send handoff controls are removed. Captured receipt/model/worker routing survives picker changes and retries. Empty worker input cannot resume an older comment.
- Related ADR: [per-specification editing authority](adrs/001-per-specification-editing-authority.md).

### Decision 3: Independent captured integration authority

- Decision: conflict policy is CurrentBehavior, CleanMerge or ReconcileOverlap, separate from auto-approval. Conservative correspondence prepares current-to-merged bytes; only classified overlap/ambiguity permits one child turn. Its replacement is restricted to original affected files.
- Rationale: execution order, source approval and permission to spend an additional model turn are distinct. Existing file authority and journal recovery remain responsible for application.
- Alternatives evaluated: wholesale replacement, automatic precedence, unrestricted regeneration and indefinite retries rejected.
- Related ADR: [per-specification editing authority](adrs/001-per-specification-editing-authority.md).

## Components and Interfaces

| Owner | Concrete responsibility |
| --- | --- |
| `agent/scheduling/types.rs` | EditingMode, ConflictPolicy, EditingOptions, EditingJobState, EditingJob and EditingActivity. |
| `agent/scheduling/state.rs` | Schema, activated generations, availability, activity, source receipts and settlement. |
| `agent/scheduling/commands.rs` | Versioned options/mode/queue/context commands; bounded idempotent enqueue and attributable revision. |
| `agent/scheduling/dispatch.rs` | Explicit owned queue lifetimes, fair eligible-head admission and fresh dispatch. |
| `agent/scheduling/context.rs`, `agent/continuity.rs` | Separate worker binding, compatible reuse, rotation and uncertain-delivery fences. |
| `agent/capture.rs`, `agent/output.rs` | Frozen instruction, source/refinement/receipt evidence and validated replacement decisions. |
| `agent/reconciliation.rs`, `agent/runner/context.rs` | One linked child and capability-checked correlated compaction. |
| `review.rs`, `review/preview.rs`, `review/relocation.rs`, `review/source_changes.rs` | Existing bounded correspondence, current-to-merged preparation, source authority and journals. |
| `peer-spec-ffi/src/scheduling.rs` | Typed async snapshots and options, select/start/error-resume, enqueue/reorder/cancel/revise and next-context commands. |
| `EditingActivity.swift`, shared native conversation/settings components | Per-spec inspector, exact input/source outcome, origin/questions/updates/review and explicit worker submission. |

Provider statuses append Queued and Applying. UniFFI outputs are regenerated through `scripts/build-app.sh`; the core/bridge/Swift app are delivered together. No new dependency is introduced.

## Data, State, and Lifecycle

1. **Admission:** freeze exact posted input/settings/refinement and retain a durable identity. Refuse more than 100 unsettled jobs or 8 MiB per specification. No source copy or provider reservation is taken while waiting.
2. **Dispatch:** read the authoritative source generation and verify live origin/project/specification, source recovery, prerequisite and provider capacity; claim one head briefly, then capture current source and start its owned provider attempt.
3. **Execution:** Single worker uses a separate context; Sequential sessions uses the originating personal binding. Personal Ask uses its own reservation even while Single worker has a job. Sequential work shares the originating personal binding and excludes Ask until withdrawal or settlement. One source-editing job per ordered specification remains owned through review/reconciliation settlement.
4. **Settlement:** Applied and AlreadySatisfied fulfill saved-result prerequisites. NoChanges can release independent work but cannot fulfill that prerequisite. WaitingForReview includes partial acceptance. Confirmed Cancelled releases independent work without fulfilling prerequisites; Failed, Rejected, RecoveryRequired, NeedsClarification and NeedsResubmission retain explicit attention; Skipped preserves superseded/continued history.
5. **Controls:** expected queue/job revisions reject stale commands. Reorder cannot invert prerequisites. Revision creates a new identity at the old logical position, retains original history and rewires its prerequisites. Resume after failure requires explicit continuation; uncertainty is never an automatic retry.
6. **Context:** retain up to 20 verified job/source checkpoints in the checked readable capture; origin follow-ups retain source-job receipts without another chat's body. Rotate after 20 settled jobs, changed configuration, explicit fresh context or the configured inactivity interval (disabled by default; supported interval 1–10,080 minutes). Fresh/Compact selections affect only the next explicit submission. Compaction waits up to 120 seconds for its acknowledged same-thread/turn compaction item and completed turn before submitting the job; uncertainty retains the fence.
7. **Integration:** revalidate current source and captured approval/policy. Entirely satisfied results need no new journal. Clean preparation retries once only before source journalling/reservation. Reconciliation captures current source plus original base/proposal and recent source operations in a separate context; only Compatible with captured approval permits automatic application. A second overlap remains reviewable.
8. **Cancellation/shutdown:** cancel/join queue lifetimes before stopping providers; retain waiting work for automatic startup activation without persisting a shutdown pause. Before durable source authority, cancellation prevents automatic apply; after journalling, settle/recover exact saved bytes. An OS lease establishes live ownership rather than timeout inference.

Schema 10 transactionally upgrades schema 7/8/9. Development schema 9 databases missing last_dispatch_order receive that fairness column without deleting retained data. It retains source journals, captures, admissions, cancellation and owner tokens, and separates personal conversation reservations from worker reservations. Older binaries refuse schema 10; there is no downgrade migration. Queue input, immutable objects and receipts survive temporary-scratch cleanup. Shared ownership covers one data directory; external writers and different databases remain subject to current identity/byte validation.

## Error Handling and Observability

Typed core errors refuse stale versions, unavailable/revoked authority, oversized input, unresolved recovery and unsupported context operations. Activity shows the retained instruction, origin, mode/model, job/provider/source result, diagnostic, question/update delivery, linked proposal and context events. Historical input and source journals remain retained even when source application or child execution fails. Check delivery reads the existing identity; it does not invent acknowledgement or silently resend uncertain input. No new log/metric service or raw private transcript publication is introduced.

## Correctness Properties

- Property 1: independent specification modes/queues cannot transfer ownership or block each other solely through review. Validates Requirements 1, 3.
- Property 2: an acknowledged immutable job retries to the same identity; source is captured only when dispatch is eligible. Validates Requirements 2, 3.
- Property 3: provider completion cannot substitute for verified source settlement or prerequisite fulfillment. Validates Requirements 3, 8.
- Property 4: explicit ordered submission authorizes only bounded originating context; switching modes cannot submit it, steer personal Ask or resume an old worker instruction from empty input. Validates Requirements 4, 5.
- Property 5: clean merge preserves current bytes outside eligible changes, and one child cannot expand source authority or select disputed requirement precedence. Validates Requirements 6–8.
- Property 6: a mode selection, view refresh or next-context selection cannot launch a provider. Validates Requirements 1, 4, 5, 9.

## Testing Strategy

- Unit/storage/source integration: existing `agent/scheduling/tests.rs`, compaction lifecycle tests and review/provider/storage regressions cover restart fencing, queue bounds, versions/dependencies, fresh capture, partial decisions, uncertain continuity, merge/satisfied outcomes, child scope and transactional upgrades.
- Native integration: `test-native-proposals.sh --editing-coordination-only`, `--agent-edits-only` and `test-native-conversations.sh --composer-preferences-only` exercise mounted controls, draft/choice persistence and durable submission and startup/error hold behavior.
- Build/visual: full matched app build/signing, full production toolbar, mounted wide/narrow sizes, actual app inspector/origin/help and light/dark settings/composer inspection.
- Operational: live-provider compaction/reconciliation effectiveness, throughput/context comparison and APFS remount acceptance remain intentionally unverified; they require a deliberately selected pilot, not a claim derived from mocked output or schema fields.

Completed checks and retained screenshots are in [implementation evidence](evidence/reports/implementation.md). No separate property-testing framework or behavior manifest is required: named behavioral tests and requirement/property mappings retain the costly state transitions.

### Activity workflow clarification — 2026-10-03

Activity is read-only for Agent mode; Settings → Agent edits owns the open specification's selector. Presentation names are Parallel, Sequential and Single worker; persisted EditingMode values remain unchanged. History sorts by immutable agent admission ordinal descending, independently of queue execution order. FrozenInput adds optional submitted_at for new/revised admissions; older input uses the exact triggering message version's recorded timestamp. Typed EditingJob/UniFFI snapshots expose submitted_at and submission_order. No database schema migration is needed; Swift bindings are regenerated as part of the matched app build.

Completed history rows have no drag/drop handlers. Only queued rows are draggable; their execution position stays visible. The Requests header places icon-only up/down buttons beside its count for the selected queued request, disabled for historical/Parallel requests and at queue boundaries. History rows remain uncluttered. Go to chat reuses checked source-anchor navigation through the owning workbench, preserving other shared drafts. The composer job receipt exposes only Show activity. A failed automatic application can remain a failed provider run after later manual acceptance; the retained diagnostic and actual source result remain inspectable separately rather than presenting that old status beside the composer.

PrepareWorkerRequest appends a serialized action intent. Existing admissions remain readable, including those without submitted_at. New handoff captures require the updated core/FFI/app together; older binaries do not understand that intent. No external dependency or source-write authority is added.

Follow-up verification is recorded in [Activity and worker handoff evidence](../SPEC-001-local-macos-workbench/evidence/reports/activity-worker-handoff.md).

### Activity persistence and presentation follow-up — 2026-10-04

`EditingJob.submitted_at` is optional across core/UniFFI for legacy deleted discussions whose original message time no longer exists. Frozen input timestamps and live discussion times remain checked; missing live history still requires recovery. This changes the matched FFI record, so the app regenerates bindings in its build; no database migration or immutable admission rewrite is needed. Activity shows “Time unavailable” for that legitimate absence.

Activity uses a native dropdown anchored below its toolbar icon, matching Notifications. Its settings open in a second popover below their icon, preserving history geometry. Execution description replaces the mode label/help, and worker-only configuration follows the selected Single worker mode; one per-specification mode selector replaces the duplicate default mode control. A single full-history poll runs only while the Activity dropdown is visible. Personal streaming refreshes Activity on admission, stop and completion. `presentation.json` adds optional-on-read `inline_chat_rail_docked`, defaulting to false for older files, and the pin commits through the existing core-owned preferences operation.

### Mode, inline changes and quit follow-up — 2026-10-04

The user selected finish-existing-work switching. Selected/effective modes describe a pending transition; a mode change activates immediately only when old queued/provider/review/recovery work is settled. Rust owns the settlement boundary and admission refusal, with no transition polling service. New claims read the database generation; retained captured source generations still prevent stale publication. `mode_change_pending` replaces the matched FFI restart flag. Legacy saved defaults/enum bytes remain compatible and no database migration is required.

Activity is a transient native dropdown anchored below the toolbar icon, with settings over retained history. The toolbar button has no persistent selected bezel; normal Activity exposes no Pause control; error recovery retains an accessible Resume play icon. The selected request reads one retained core proposal preview on identity/state changes and displays its checked blocks through the existing native diff text component. Display does not accept or apply changes. Full review and origin navigation remain explicit.

Quit reads a bounded read-only reservation predicate, including worker turns, and checks native in-flight admission/refinement. Its warning precedes any cancellation or composer closure. Keep working leaves reservations and drafts untouched; confirmed Quit uses existing stop/join and draft-save checks. A status read failure remains visible and keeps the app open.

The blocked-queue banner filters queue-owned requests by their retained mode; parallel admissions are history and have no editing-job row. Existing resume-with-skip remains authoritative in Rust. Native settings read their binding synchronously at the representable update boundary before deferring layout, so SwiftUI tracks presentation changes. Outer popover ownership persists across toolbar replacement, serializes close/open animations and avoids repeated layout for ordinary snapshot/selection updates.

### Composer and schema refinement — 2026-10-04

One native Send action matches its mode label. Single worker routes RequestEdit directly to the queue with its captured worker selection; personal Ask remains independent and cannot be stopped or steered by worker submission. Pending transitions show the selected workflow and refuse first editing admissions for new chats until existing work settles; corrections to an already queued chat keep the effective mode and position. Stored composer mode values and legacy prepared-handoff history remain unchanged. Schema 10 repairs earlier schema 9 development databases missing the dispatcher fairness column transactionally; both complete and incomplete schema 9 layouts upgrade, and older binaries refuse schema 10.

### Explicit Sequential Run now — 2026-10-04

The composer receipt names durable scheduling (Queued and queue position). Run now confirms one exception to Sequential order, retaining the same job/run identity, immutable admission and captured approval/model settings. The command validates the expected job version and claims Parallel execution in the same short admission transaction that reserves normal provider ownership/capacity. Refusal rolls back the claim. Pause does not prevent this explicit one-job command, but it does not resume siblings. Dependencies and pending mode switches remain checked; source recovery/authority checks remain unchanged. An explicit retained event records the exception. The ordered dispatcher excludes Parallel rows from ordered review/failure blocking while normal active-edit reservations still fence subsequent ordered source capture. The matched FFI adds run_queued_edit_now; no additional schema migration or serialized input field is needed.

### Waiting session context and observation — 2026-10-04

The enqueue transaction finds current effective-mode Queued rows for the originating chat. A new explicit submission creates a new immutable admission, retains old rows as Skipped/Stopped history, uses the earliest waiting ordinal and rewires waiting dependents. It captures the latest explicitly submitted provider/approval choices. Legacy duplicate waiting rows combine only when there is at most one distinct external prerequisite before that ordinal; incompatible prerequisite graphs fail explicitly. Replay compares the original requested prerequisite separately from inherited logical links. No schema migration or queue enum change is required.

New FrozenInput manifests add optional-on-read `queued_session_context` (false for older bytes) and `requested_queue_dependency`. At dispatch, flagged admissions reread at most 2,000 messages / 8 MiB from the originating chat under the admission transaction, preserving the exact admitted trigger version even after a correction. The final capture records this latest context revision, while AgentRun’s captured_message_version remains the immutable admission revision for replay. Captured model, approval, conflict policy and templates remain unchanged. Worker reuse includes unseen originating Ask replies as well as comments. The queued action instructs the provider to address pending editing requests and later decisions together; unrelated chats remain outside that context. Run now uses the same flag and refresh boundary.

The native Activity presentation owns mounted queue-observer identities and one one-second scalar revision check per specification while waiting/pending/active work exists. Closing the last observing row/composer cancels observation; unchanged revisions do not decode history or write state. The open Activity dropdown retains its existing full-history poll instead. Full snapshot reads coalesce concurrent callers. Queue revisions feed shared run presentation; only active turns receive streaming/question polls, so a newer queued edit cannot hide a personal Ask’s completion. Terminal provider persistence advances ordered-queue freshness once without claiming source settlement.

Native Send validates an independently read selected composer target even outside the visible 50-message page; explicit row actions still require an exact visible version. Off-page selected inputs are refreshed through a bounded page read, and missing input remains an explicit error. Pre-post save failure releases only the captured composer choice; uncertain message submissions keep their UUID, captured intent and disabled mode picker until reconciled. Specific model/reasoning/pending-mode blockers render beside the draft.

### Originating session controls — 2026-10-05

Rust `scheduling/session_controls.rs` owns Sequential same-chat Ask admission checks, versioned dequeue, Stop and Continue. The native mode selection never withdraws work. Ask selection shows a pre-send information notice which disappears on return to Agent. Send presents a native confirmation before withdrawing queued work, and only an acknowledged dequeue proceeds to post and admit the Ask message; admission rechecks the rule under the writer transaction so stale UI cannot start an Ask alongside queued editing. Running/review/recovery work refuses withdrawal and suggests a separate chat.

Schema 11 adds nullable `editing_jobs.session_stop_until` in Julian UTC days. Migration from schemas 9/10 adds the column transactionally and checks references; schemas 7/8 install the current queue schema. Existing immutable input/history is unchanged and older binaries refuse schema 11. Stop persists the exact job deadline and cancellation before joining the local provider. The owned dispatcher holds while the run or its OS lease remains active, then retains Cancelled through the grace period. At expiry, only confirmed Stopped work without source reservations becomes Skipped. Completion, failure and recovery retain normal settlement. Error-held queues process stop deadlines while preserving their hold. Application startup starts eligible queues and settles retained deadlines; read-only storage/snapshot access never starts providers.

Continue clones the admission/settings into a new queued identity at the retained ordinal, clears provisional state, retains stopped history and rewires waiting prerequisite links to the explicit continuation. Expired, stale, live-owner and source-reservation states refuse. FFI adds dequeue/stop/resume session commands and `EditingJob.resume_available`; bindings regenerate through the full build. Native shared Activity observation keeps Continue/Stop current across docked, inline and detached composers; view lifetimes do not own timers.

This supersedes earlier same-chat immediate Ask statements in the historical refinements above. Single worker retains safe same-chat Ask through its separate personal binding; Ask’s Stop targets that personal turn, while Agent’s Stop targets the originating worker job. Independent chats remain available for Ask.

Waiting cancellation wakes the owning dispatcher. Confirmed ordinary cancellation remains Cancelled in retained history and is excluded from active predecessor barriers and fair-dispatch blockers; session Stop keeps its five-second Continue window and becomes Skipped at expiry. Legacy automatic pauses caused solely by Cancelled are released after confirming stopped provider state, OS lease release and absence of source recovery or other blockers. Error holds remain intact; startup clears legacy manual/startup/shutdown pauses. Activity does not present cancellation as a blocking failure.
