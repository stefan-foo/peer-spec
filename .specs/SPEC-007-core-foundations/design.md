# Design — SPEC-007 Core foundations

Status: **Approved, 2026-10-05.** Proposed for review 2026-10-04. Inputs: [requirements](requirements.md), the [SPEC-004 analysis](../SPEC-004-tauri-desktop/analysis.md) findings register, the [independent review](../REVIEW-SPEC-004-SPEC-006.md) and the project [engineering rules](../../AGENTS.md). Architecture decisions: [ADR-001](adrs/001-core-execution-lanes-and-change-feed.md) (formerly SPEC-004 ADR-002) and [ADR-002](adrs/002-fresh-baseline-store.md). Sections 3–7 were SPEC-004 design §3, §4.5–4.7, §5 and §6.4–6.6; they are revised here. Implementation follows [tasks](tasks.md).

**Revised 2026-10-05** for the upstream editing-coordination commits (`ec906b1`–`a8f2823`): the baseline schema is renumbered 11 and carries the schema 10 editing tables; the service layer, change feed, submission command, shutdown, startup isolation and parity ledger cover editing queues. Code references marked *upstream* are to `origin/codex/v1` at `a8f2823`; other references are to `8f4b50b`.

## 1. Overview

SPEC-007 changes the shared core and the native app only. It adds no platform port, no new interface and no new external dependency. Every increment ends with the native app built from the new core, running against the baseline store and passing its relevant native suites on macOS.

```mermaid
flowchart LR
  S[SwiftUI/AppKit native app] --> F[peer-spec-ffi: mapping only]
  F --> SV[Core service layer: lanes, operations, change feed]
  SV --> W[Workbench domain operations]
  W --> DB[(Baseline store: schema 11, object layout 1)]
  W --> J[Journaled source and creation operations]
  W --> Q[Editing scheduling: modes, queues, dispatchers]
  Q --> AG
  W --> AG[Codex provider module: turn lifecycle]
  S -. renderer bridge .-> R[renderer/ shared renderer]
  W -- scheme-neutral references --> R
```

SPEC-004 later adds the Tauri host as a second adapter on the same service layer and delivers these guarantees on Windows and Linux.

## 2. Baseline store and data directory (REQ-051, REQ-052, REQ-072.2; ADR-002)

### 2.1 Location and refusal rules

Resolution order: `--data-directory`, then `PEERSPEC_HOME`, then `~/.peerspec` from the OS profile directory. The directory is created with mode `0700` if absent. An override that cannot be created or written, or that is refused below, stops startup with an explanation naming the path; no fallback directory is tried (REQ-051.1).

Refusal is limited to what can be detected (REV-25):

| Check | macOS (this specification) | Windows and Linux |
|---|---|---|
| Network filesystem | `statfs` without `MNT_LOCAL` | SPEC-004 REQ-073 |
| Known cloud-provider roots | Under `~/Library/CloudStorage/` or `~/Library/Mobile Documents/` | SPEC-004 REQ-073 |

Other synchronization tools (for example rclone mounts or a manually synchronized folder) cannot be detected reliably and are documented as unsupported in `docs/features`.

### 2.2 Exclusive ownership

`workbench.lock` in the data directory is held with `File::try_lock` for the life of the process. Beside it, `workbench.holder` records the holder (interface name, PID, start time) after the lock is acquired. A process that fails to acquire the lock reads the holder record, reports it and opens nothing else: no recovery, scan, watcher or provider (REQ-051.2, C-14). Two processes racing for the lock are resolved by the lock itself (SCN-198); the holder file is informational only.

### 2.3 Version gate

| Store state | Result |
|---|---|
| Directory empty, or containing only `workbench.lock`/`workbench.holder` | Create a baseline store (schema 12, object layout 1), then `PRAGMA quick_check`. |
| `user_version` = 11 and `objects/LAYOUT` = 1 | Add the nullable session Stop/Continue deadline and advance to 12 in one integrity-checked transaction; retain all records. |
| `user_version` = 12 and `objects/LAYOUT` = 1 | Open. |
| Any other existing store with `user_version` < 11 (including 0 with tables present, and upstream schemas 7–10 with editing queues) | Refuse unmodified: **Start fresh** is offered. |
| `user_version` > 12, or `LAYOUT` > 1 | Refuse unmodified: "created by a newer Peer Spec"; no deletion advice. |

The baseline number is 11 because upstream builds already use 9 (an early development schema) and 10 (editing coordination, `storage.rs:13` *upstream*). Reusing 9 would make the gate open a development store as a baseline. If upstream ships another schema before the baseline is implemented, the baseline takes the next unused number; it is never a number an existing build has written.

**Start fresh** (after confirmation): the process still holds the lock; it renames the data directory, without replacing anything, to `<name>-archived-<UTC yyyymmdd-hhmmss>` beside it, creates a new directory, acquires its lock and creates the baseline store. The archive is never opened, modified or deleted by the app. The message names the archive path so the user can delete it. A failure during the rename leaves the original untouched and reports the error.

Pre-baseline stores are never migrated (F2). The user-authorized native integration on 2026-10-06 adds the transactional 11→12 upgrade for SPEC-004 session controls; a failed upgrade rolls back both schema and version. The shipped native builds already refuse older development schemas, so F2 continues current practice. After the baseline ships to pilot users, later schema changes follow the AGENTS.md upgrade rule unless the user decides otherwise.

### 2.4 Baseline schema 11

The baseline schema is the current schema 10 plus these changes, created directly. Schema 10 includes the editing-coordination tables of SPEC-004-agent-editing-coordination (`agent/scheduling/state.rs:3-27` *upstream*): `editing_defaults`, `editing_specs`, `editing_jobs`, `agent_reconciliation_requests`, `agent_integration_receipts`, `editing_context_events`, `editing_worker_receipts`, the `editing_spec_created` trigger, the `agent_reservations.editing_worker` column and the partial unique index `agent_personal_reservation`. The baseline keeps them with the same meaning; it creates them directly and includes none of the schema 7/8/9 upgrade steps.

| Change | Reason |
|---|---|
| `agent_runs.status` column and a partial index on active statuses, including `Queued` and `Applying` | D-02 |
| Indexes `drafts(specification_id)`, `drafts(conversation_id)`, `source_operations(specification_id)`, `captured_assets(digest)` | D-05, D-01 |
| `admission_discussions(run_id, conversation_id)` junction table | D-03 |
| Proposal summary columns (status, affected paths, run, group digest) | D-06 |
| `operation_steps` journal table (§4.1) and relative creation paths | R-01, R-02, REV-12 |
| `submission_receipts(submission_id primary key, content_digest, receipt)` | R-07, REV-24 |
| `digest_version` columns on proposals and anchors (always 2 at baseline) | A-07 |
| Object references for garbage collection are computed, not stored | D-01 |

Read-modify-write transactions use `BEGIN IMMEDIATE`; the busy timeout is set explicitly (C-15).

### 2.5 Object store and maintenance

Objects live at `objects/<first two hex digits>/<digest>`, and `objects/LAYOUT` holds the layout version `1`, so a future layout change can be detected (REV-11). Installs stage into `objects/.stage-*` and publish without replacing; stale stage files older than one hour are removed by maintenance.

Document and asset reads never install objects. Anchors, proposals, operations and captures install what they reference (REQ-052.1). Maintenance computes the referenced set from those tables plus active run captures, removes unreferenced objects older than a grace period of 24 hours, skips the sweep while a source operation or capture lease is active, and deletes outside any transaction. Measurement streams directory entries without an entry cap. WAL: `journal_size_limit`, `wal_checkpoint(TRUNCATE)` at idle and at shutdown, `incremental_vacuum` in maintenance.

### 2.6 SQLite assertion

`Store::open` checks `sqlite_source_id()` against the reviewed source and `PRAGMA compile_options` for the required options (`DEFENSIVE`, `OMIT_LOAD_EXTENSION`, trusted schema off). A mismatch refuses storage in release builds, naming the difference, and is logged as a warning in debug builds (B-02, SCN-207).

## 3. Core service layer (REQ-050; ADR-001)

### 3.1 State ownership and lock order

`Workbench` is split by access pattern instead of one `Mutex<State>`:

| Part | Ownership | Access rule |
|---|---|---|
| `Store` | One SQLite writer connection behind a mutex | Held only for one short transaction; never across filesystem, hashing, rendering or process work. |
| `ReadPool` | Two read-only WAL connections | Used by interactive-lane queries only; checked out per query, never across filesystem work. |
| `CatalogView` | `RwLock<Arc<CatalogSnapshot>>` | Readers clone the `Arc`. Published only by the writer path (below). |
| `ObjectStore` | Content-addressed files | Concurrent installs are safe through no-replace publish; no state lock. |
| `LiveRuns` | Per-run in-memory state | Owned by the run worker; readers get versioned snapshots. |
| `OperationRegistry` | Operation ID → cancellation token and lane | Entries removed on completion. |
| `ChangeFeed` | Sequence counter, bounded per-subscriber queues, waker list | Appended only after a commit (§3.4). |
| `SchedulingRuntime` | One dispatcher thread per specification with queued work, each holding that specification's `RunLease` (`agent/scheduling/dispatch.rs:40-89` *upstream*) | Takes the `Store` writer only for one dispatch or settlement transaction; never while a provider runs. Optimistic `editing_specs.revision` and `editing_jobs.version` checks stay as they are. |

**Lock order:** `Store` writer, then `CatalogView` write lock, then `ChangeFeed`. No code path takes them in another order, and no path holds `CatalogView` or `ChangeFeed` while waiting for `Store`.

**Snapshot publication (REV-9):** a commit that changes catalog rows rebuilds the snapshot from the database inside the same writer section, after the transaction commits and before the writer is released, then swaps it into `CatalogView`. Two concurrent scans therefore serialize on the writer, and the second publication always includes the first commit (REQ-050.8, SCN-204). The rebuild reads only database rows, so the writer section stays within the REQ-050.9 budget. If measurement shows otherwise, the rebuild becomes incremental from the committed rows; it never uses a snapshot derived from the scan's starting state.

Every slow command follows **prepare → commit**: gather inputs and identities through the read pool, do filesystem, render, hash or process work with no lock, then commit in a short transaction that revalidates generations, revisions and identities. `refresh_project_with_cancellation` (`core/projects.rs:116-126`) already follows this pattern; it becomes the rule.

### 3.2 Execution lanes

The core owns a small executor used by every adapter, replacing `ffi/lib.rs` `Dispatcher`:

| Lane | Threads | Work |
|---|---|---|
| Interactive | 4 | Reads: catalog, documents, assets, messages, proposals. Database access through the read pool. |
| Mutation | 2 | Drafts, posts, resolutions, settings, proposal decisions. Serialized on the writer per transaction. |
| External | 2 | Git, provider discovery and proofs, storage maintenance, scans. |
| Control | 1, never full | Stop, cancel, shutdown preparation. |

Four interactive threads are justified because most interactive work is file reading and rendering, which needs no connection; the two read connections cover the queries (REV-9).

Queues are bounded (interactive 64, mutation 32, external 16). A full queue makes the caller wait up to 2 s and then returns `NotAdmitted`, which guarantees the request did not run. Adapters retry `NotAdmitted` up to three times with 50, 200 and 800 ms backoff before showing a "busy" state, so SCN-162 never shows a visible failure (REV-10). Each job runs inside `catch_unwind`. A panic returns `RecoveryRequired` for that request, the worker continues, and the caller is always woken (C-03). A poisoned `Store` mutex is recovered by rolling back any open transaction and continuing with the same connection; other poisoned locks are recovered with `into_inner` because their contents are revalidated on use. Agent run workers remain dedicated threads owned by `AgentRuntime`. `AgentRuntime::drop` recovers a poisoned mutex and stops live workers with a bounded join; it never detaches a worker that can still write to the store (F-04).

Queue dispatchers are dedicated threads as well, outside the lanes, because each holds its specification's lease for as long as it dispatches. All specifications share the four provider reservation slots that the current core enforces. Today a dispatcher re-checks its head every 150 ms while work remains, and when its dispatch fails it pauses the queue through a write whose error is ignored (`dispatch.rs:63-75` *upstream*). In the service layer, a dispatcher waits on a per-specification signal raised after commits that can make its head eligible: admission, settlement, resume, reorder or released provider capacity. A bounded fallback re-check covers capacity released by another specification. A failed pause write is reported as a `RecoveryChanged` blocker for that specification instead of being dropped.

### 3.3 Operations and cancellation

Long commands accept an `OperationId` chosen by the interface. `cancel(operation_id)` is admitted on the control lane and sets the core `Cancellation` token. Work checks the token between steps and before its commit, so a cancelled operation commits nothing new (REQ-050.3). Scan supersession moves into the core with separate keys for background scans and user mutations, so a refresh never cancels a committed root save (C-05). Branch switch and worktree deletion cancel scans for every project under the affected checkout root.

### 3.4 Change feed

The core publishes a fixed enum of change notices, not a generic event bus:

```text
ChangeNotice { sequence: u64, kind: CatalogChanged{generation}
  | DocumentChanged{spec_id, path, revision}
  | ConversationChanged{conversation_id, version}
  | RunChanged{run_id, version} | SteeringChanged{run_id, version}
  | EditingChanged{spec_id, revision}
  | OperationSettled{operation_id, outcome} | RecoveryChanged{spec_id}
  | Resync }
```

`EditingChanged` carries the `editing_specs.revision` value that `editing_queue_revision` returns today. It is published after every commit that changes a specification's mode, options, queue, job state or pause reason. `RunChanged` covers the `Queued` and `Applying` run statuses.

Notices are appended after the transaction commits, under the writer section described in §3.1, and carry the committed generation or version. A subscriber that refetches after a notice therefore sees at least that version (REV-9). Each subscriber has a queue of 1,024 notices; overflow drops the queue and delivers one `Resync`, after which the interface re-reads its visible snapshots.

The native app uses one UniFFI async call, `wait_for_changes(after_sequence, timeout)`. It is a Rust future registered in the feed's waker list. It holds no lane worker and no thread while waiting, so it cannot recreate the worker exhaustion of C-02 (REV-32). It replaces the 300 ms and 500 ms polling loops, the steering poll whose error disabled the composer (A-04, F-13), and the 1 s `editingQueueRevision` loops of the Activity views (`EditingActivity.swift:138-143`, `:267` *upstream*).

### 3.5 Typed errors and DTOs

`WorkbenchError` gains `NotAdmitted`, `Cancelled` and `OutcomeUnknown`, and carries a stable `code` alongside its message. Git errors are classified as network, authentication, conflict or interrupted (A-05, R-09). `Unattached { reason }` becomes the typed `UnattachedReason` enum. A stale editing `revision` or job `version` maps to `Conflict`; a submission refused because a mode change is pending maps to a typed `ModeChangePending` refusal; the queue limits (100 unsettled jobs or 8 MiB per specification) map to `Limit`. The native app shows errors through one presenter keyed by `code`. Upstream already replaced modal alerts with nonmodal `InlineNotice` and `WorkbenchFailureBanner` presentation (`App/InlineNotice.swift` *upstream*); the presenter selects their severity and text by `code` instead of `WorkbenchErrorPresentation.describe` interpreting messages.

Interface DTOs are defined once in Rust with `serde` derives (`DocumentSnapshot`, `ProposalDetail` and the other missing ones added). The FFI crate maps them to UniFFI records and contains no behavior. Absent and null stay distinct. Unused FFI exports are removed (A-08).

## 4. Recoverable operations (REQ-049)

### 4.1 Journaled steps

Proposal application and specification creation write an `operation_steps` row, committed and durable, **before** each filesystem step. Each row names the step and the path it will create or change. After the step, a completion row records the identity observed. Rows are append-only.

Proposal application (macOS; SPEC-004 ADR-003 adds the Windows steps):

| # | Intent row (before) | Filesystem step | Completion row (after) |
|---|---|---|---|
| 1 | `Reserved{paths, before identities}` | none (reservation committed with the row) | — |
| 2 | `StagingIntent{.peer-spec/<op>/}` | create the staging directory, exclusive | `StagingCreated{identity}` |
| 3 | `StageIntent{file, stage name}` | create the stage file exclusively, write, fsync | `Staged{identity, digest}` |
| 4 | `SwapIntent{file}` | atomic exchange of stage and target | `Swapped{target identity}` |
| 5 | — | verify target identity and digest | `Verified{file}` |
| 6 | `SettleIntent{outcome}` | remove app-owned staging entries | `Settled{Applied, Failed, Reverted or Abandoned}` |

Creation uses the same rows for its staging directory, README stage and publish rename, with project-relative paths (R-02).

### 4.2 Recovery classification

Recovery reads the rows of each unsettled operation and observes which names hold which identities:

- An intent without its completion row is resolved by observation. For example, a staging directory that exists, sits at the journaled name and contains only journaled stage names is app-owned and is removed. This closes the orphaned-directory and perpetual-diagnostic cases (F-08, SCN-209).
- No file reached `Swapped`: the operation settles `Failed`, app-owned staging is removed and the reservation is released, whatever later edits did to the targets (REQ-049.1, R-01).
- Every file `Swapped`: verification completes and the operation settles `Applied`.
- Some files swapped: the specification shows a blocker with **Complete**, **Revert** and **Abandon (keep files)**. Each action writes its own intent rows before acting (REQ-049.2, F-09).
- Observation itself fails (an unreadable directory, a removed `.peer-spec/`): the operation becomes a blocker whose **Abandon (keep files)** action releases the reservation without touching files. A reservation never lacks an action.

Recovery and failure paths use the before content already retained as objects and the stage files; they never copy the whole specification (REQ-049.6, R-05). A retention or preview failure is appended to the diagnostic and never replaces the primary error, including on the accept path that today discards the preview error (F-10). An expected user edit during auto-apply leaves the proposal pending review instead of failing the run.

`resolve_source_operation(op, action)` and `discard_creation(op)` are new commands. Creation recovery classifies: neither stage nor target exists → `Abandoned`; stage holds only the expected README (OS metadata files ignored) → publish or remove; target published → register.

### 4.3 Startup isolation and digests

Startup recovery processes each source operation, creation journal and agent run independently. A failure becomes a `RecoveryChanged` blocker for the affected specification or discussion and never aborts `Workbench::new`. This includes the agent recovery path whose lease and discard errors abort startup today (R-04, F-01), and `scheduling::activate`, which pauses each specification's queue with "Queue paused after restart" when its lease is free and it holds unsettled jobs. An activation failure for one specification becomes a blocker for that specification only. Queues stay paused after restart until the user resumes them, and an interrupted job becomes `RecoveryRequired` without replaying an uncertain delivery, as upstream does today.

Digests for proposal groups, base revisions and anchor checks use `digest-v2`, an explicit length-prefixed field encoding with a version tag, independent of serde layout (A-07). The baseline store contains no v1 records, so there is no v1 verification path (F2, F4).

## 5. Agent turn lifecycle (REQ-054)

This section is provider-neutral apart from the Codex module it calls. Containment policy and the probe stay in SPEC-004 §6.

### 5.1 Per-turn choices and live state

- **Per-turn choices.** `begin_agent_action` receives `AgentChoice { model: ModelRef, effort, integrations }`, validated against the cached discovery result and frozen in the admission. `settings.toml` stores defaults only and is written only from Settings (A-03). A queued job freezes its choice at admission. A Single worker job takes the specification's `worker_model` and `worker_reasoning` at dispatch; Swift's current precedence (`providerSelection` in `ConversationSession.swift` *upstream*: chat choice, then worker override, then default) moves into the admission so every interface gets the same choice.
- **Live state.** The run worker owns `LiveRun`. Streaming preview is decoded incrementally. Snapshots persist at transitions and at most once per second, and `RunChanged` notices replace polling (P-06, P-07, A-04).
- **Cancellation and steering.** The in-memory token is checked every loop. The durable cross-instance stop flag is checked once per second in the turn loop **and** during each provider setup phase (F-05). Steering arrives as a command on the run's channel (C-06).
- **Deadlines.** The loop drains available provider frames before it evaluates acknowledgement deadlines (C-07).
- **Continuity.** A cancelled or timed-out `thread/start` or `thread/resume` clears the continuity fence; only an unacknowledged `turn/start` keeps it (C-09).
- **Session opening.** The runner and refinement share one session-opening function that applies the discovery cache, compatibility check and policy (P-08). Discovery runs with the same integration overrides as the turn, so user-disabled MCP servers, plugins and skills stay disabled during discovery too (F-03). Results are cached by executable identity (path, size, modification time, content hash) and configuration digest.

### 5.2 Submit and act

```text
submit_and_act(SubmitRequest {
  draft_id, draft_revision, submission_id, content_digest,
  mode: Post | Ask | Agent | Steer { allow_new_turn: bool },
  target_run, choice, refinement_id }) -> SubmitReceipt

SubmitReceipt { message_id,
  action: None | TurnStarted{run_id} | Steered{run_id}
        | StartedNewTurn{run_id, reason: SteeringTargetEnded}
        | Queued{job_id, position}
        | ReplacedQueued{job_id, position} }

submission_receipt(submission_id) -> Option<SubmitReceipt>
```

- Same `submission_id` and same `content_digest`: returns the stored receipt.
- Same `submission_id` with a different `content_digest`: `InvalidInput("submission reused with different content")` (REV-24, SCN-205).
- `draft_revision` behind the draft head with a new `submission_id`: `Conflict("draft changed")`, so the interface posts the current text (R-07).
- Steering target ended: if `allow_new_turn`, a new turn starts and the receipt says `StartedNewTurn`; otherwise `Conflict(SteeringTargetEnded)` and the draft is kept (REQ-054.6, C-10).
- After `OutcomeUnknown`, the interface calls `submission_receipt` before any new submission; a `None` result means nothing was posted.
- The receipt, the posted message and the run or steering identity are written in one transaction. Receipts are kept as long as their message.
- **Editing modes (REQ-054.7).** `submit_and_act` routes an `Agent` submission through the specification's effective mode, as `begin_agent_action` → `enqueue_editing_action` does today (`agent/scheduling/commands.rs:98` *upstream*). In Sequential sessions or Single worker mode it returns `Queued`, or `ReplacedQueued` when it coalesces into the chat's waiting job at the same position. The existing frozen admission (`agent_admissions`) uses the `submission_id` as its key, so the receipt table and the queue share one idempotency identity. While `mode_change_pending` is true, an `Agent` submission that needs new editing admission returns `ModeChangePending` and keeps the draft. `Ask` is never queued. **Run now** stays the separate command `run_queued_edit_now`.

### 5.3 Shutdown preparation

`prepare_shutdown()` returns running agent turns, queued and running editing jobs per specification, Git operations, source operations and unsaved drafts. Interfaces ask the user before `stop_all_agents`; the core then drains or stops work with bounded waits and reports anything left (C-11). `stop_all_agents` keeps its current behavior for queues: dispatchers are stopped and joined, and every specification with jobs is paused with "Queue paused during shutdown". The native quit warning ("Agent sessions are still working", `App/PeerSpecLifecycle.swift:34-47` *upstream*) currently combines `has_active_agents()` with local Swift flags (`isPosting`, `isAdmittingAgentAction`, refinement running); those flags become in-flight entries of `prepare_shutdown()`. The relaunch helper (`App/ApplicationRestart.swift`, a `/bin/sh` wait-and-`open` loop) stays native platform integration.

## 6. Domain rules moved from Swift (REQ-047)

| Rule | New core operation or field |
|---|---|
| Catalog sorting, manual order, archive split, worktree subset | `catalog_view(sort, filter, visibility) -> CatalogView` |
| Watch roots and change coalescing | `ProjectWatchSet` in core: resolves watch roots, coalesces with a 300 ms debounce and a 2 s maximum wait, fences by generation including standalone specifications, and emits `CatalogChanged` or `DocumentChanged`. On macOS the native app forwards FSEvents paths to `note_file_events(paths)`; SPEC-004 adds an in-core event source for the other platforms (F-12, F-14). |
| Open-document change check | `document_revision(spec, path)`: stat plus a bounded hash, with no render and no object install (P-01) |
| Submit, admit and steer with retry identities; save reconciliation | `submit_and_act` (§5.2); `save_draft` idempotent by request ID |
| Actor identity | `Actor` enum (`LocalHuman`, `Provider{provider, model}`) |
| Unread, ordering, filtering, summaries | `discussion_summaries(spec, scope, filter, sort, cursor)` with `is_unread` and `has_more` (R-08) |
| Editable message | `editable_message_id` in the conversation snapshot |
| Proposal eligibility, placement, hunks and markup | `proposal_presentation(proposal_id)` |
| Skill mention codec and ranking | `skill_mentions::{encode, decode, rank}` exposed through commands |
| Worktree membership | `repository_membership(root) -> affected project and specification IDs` (component-wise, not `root + "/"`) |
| Anchor and slug grammar | One Rust grammar with limits in Unicode scalar values; the renderer and Swift receive validated anchors and slugs (F-15) |
| Page sizes | Cursors with `has_more`; no client constants. Posting keeps the newest page visible instead of resetting to page 1 (F-11). |
| Editing activity presentation (`EditingActivity.swift` *upstream*: `orderedQueuedJobs`, blocker set, `needsAttention`, `canRunNow`, `EditingQueueArrows.canMove`) | `EditingActivity` gains per-job `queue_position`, `needs_attention`, `can_run_now`, `can_move_earlier`/`can_move_later` and a typed `blocker { job_ids, kind }`, computed by the scheduling module from the same rules it enforces. Rust keeps revalidating each command. |
| Composer send gating (`ConversationSession.swift` *upstream*: `queuesEditingSession`, `blocksNewEditingSubmission`, `isWorkerSubmission`, `composerSendUnavailableReason`; `AgentSettings.sendUnavailableReason`) | `composer_state(conversation)` returns the editing action label (Agent or Submit work), whether the next submission is queued, and a typed send-unavailable reason (provider unavailable, model missing or unavailable, mode change pending). Interfaces only map the reason to text. |
| Worker-run filtering (`AgentRunPresentation.isWorkerRun`, `activeRun`, `latestRun` *upstream*) | Run summaries carry `is_worker_run` and the conversation snapshot carries its active and latest run IDs. |

The core watcher has no new dependency in this specification: event sources are platform integration, which AGENTS.md assigns to the interface.

## 7. Shared renderer (REQ-071.1–3, .5)

- `macOS/PeerSpecApp/Features/Reader/Resources/Renderer/` moves to `renderer/` at the repository root. `scripts/build-app.sh` copies it from there. AGENTS.md's repository map is updated in the same change.
- Rust emits scheme-neutral references (`data-ps-asset`, `data-ps-doc`, `data-ps-citation`). A host shim maps them to URLs; the native shim maps to the existing `peerspec-asset://` scheme (S-04).
- `window.peerSpecHost.post(name, payload)` replaces direct `webkit.messageHandlers` calls; the native app provides the WebKit implementation.
- `renderer/protocol.json` holds message names, schemas and limits. It is generated from Rust constants and checked in; a core test fails when it differs from the constants. The renderer and Swift read their limits from it, and a rejected message produces a diagnostic instead of disappearing (S-10).
- Renderer behavior is checked through a standalone WebKit harness driven by the native test drivers (T-06, WebKit part). SPEC-004 adds Chromium and WebKitGTK.

## 8. Parity ledger (REQ-071.4; REV-8)

| Aspect | Rule |
|---|---|
| Location | [`.specs/PARITY-LEDGER.md`](../PARITY-LEDGER.md). It is a cross-specification record, not part of any one specification, so it stays editable after SPEC-007 is implemented. |
| Rows | One per user-visible behavior: `PL-###` ID, one-line behavior, source (SPEC-001 REQ/SCN or README section), SPEC-001 status (implemented or unfinished). |
| Baseline columns (SPEC-007) | Native evidence: an automated check (`scripts/test-native-<area>.sh` mode or core test name) or a manual check record (date, build commit, observer, steps), plus a link to an evidence report under `.specs/<ID>/evidence/` where one exists. |
| Later columns | SPEC-004 adds Tauri evidence per target (macOS, Windows, Linux). SPEC-006 adds Claude Code evidence per agent workflow. |
| Disposition | `Pass`, `OS equivalent (evidence)`, or `Scope change (user, date)`. Empty dispositions block the SPEC-004 team pilot (SPEC-004 REQ-046.2). |
| Who and when | The implementer of SPEC-007 increment 6 records the baseline in a Mac session from the native suites listed in `docs/features/`, after increments 1–5 are adopted, so that the baseline reflects the core that SPEC-004 builds on. The ledger header names the commit of the baseline. |
| Editing coordination rows | The upstream behaviors get their own rows: the three editing modes and pending mode switches, the durable queue with positions, reorder, revise and remove, Run now with its warning, Skip and resume, paused-after-restart queues, Single worker context (Fresh, Compact, rotation), conflict policies and the reconciliation turn, the Activity popover and settings, queue badges, the quit warning, nonmodal error notices, immediate-save settings, and inline chat rail persistence. Their native evidence is the upstream suites: `test-native-proposals.sh --editing-coordination-only`, `--activity-inline-only`, `--sequential-run-now-only`, `--settings-feedback-only`; `test-native-conversations.sh --agent-send-only`, `--agent-send-ui-fixture`, `--quit-lifecycle-only`; `test-native-errors.sh`; and `test-native-reader-rail.sh`. |
| Upstream Electron worklist | Upstream's `.specs/electron-windows-linux/evidence/parity-ledger.md` (case IDs `L01`…, evidence tiers) and `scripts/capture-electron-baseline.py` map retained SPEC-001/002/003 IDs to Swift references. They are input for writing rows, not a second ledger (Q3). |

## 9. Verification (REQ-072)

- **CI.** A GitHub Actions job on `macos-14` runs `./scripts/test-core.sh -p peer-spec-core`, then `./scripts/build-app.sh`, for every change (SCN-184). SPEC-004 extends CI to all targets.
- **Failure-path tests** (REQ-072.3): process-global fault hooks that assert they fired (T-03), injected at every journaled step of §4.1; bad source, creation and agent records at startup; a panicking lane job; cancellation of scan and cleanup; stop during `thread/start`; `OutcomeUnknown` followed by retry; concurrent catalog commits; subscriber overflow; a crash during queue dispatch and during `Applying`; restart with queued jobs (paused, nothing replayed); a submission while a mode change is pending; dispatcher wake-up after released capacity. The upstream `agent::scheduling::tests` suite stays and runs against the baseline store.
- **Measurements** (REQ-072.4): lock-hold and queue-wait histograms in test builds, recorded under the SCN-162 load before and after the lock split. The REQ-050.9 budgets are confirmed or revised with the user from these numbers before tasks are approved.

## 10. Delivery increments

Tasks are written after this design is approved. Each increment's exit includes: the focused core tests, `build-app.sh`, the native suites for the touched areas, and the native app opening the baseline store (REV-15).

| Increment | Outcome | Native adoption | Closes |
|---|---|---|---|
| 1. Baseline store and ownership | Schema 11 baseline (including the schema 10 editing tables), version gate and Start fresh, object layout 1, data-directory lock and holder, owner-only permissions, override and network/cloud refusal (macOS), SQLite assertion, macOS CI job | Lock-held screen, Start fresh confirmation, newer-store message | C-14, C-15, D-02, D-03, D-05, D-06, D-08, D-11 (macOS), B-02, B-08 (macOS), REV-11, REV-15, REV-25 |
| 2. Service layer | Lanes, read pool, operations and cancellation, change feed, typed errors, panic containment, prepare→commit for catalog, reads, assets and maintenance, `document_revision`, side-effect-free reads, garbage collection, WAL limits | `wait_for_changes` replaces polling, including Activity polling; dispatcher wake-ups; error presenter on `InlineNotice`; cancel controls | C-01, C-02, C-03, C-04, C-05, A-02, A-04, A-05, A-08, P-01–P-05, P-09, P-12, D-01, D-07, F-04, F-13, REV-9, REV-10, REV-32 |
| 3. Recoverable operations | Journaled steps, recovery classification and actions, creation journals, startup isolation including agents, digest v2, evidence retention | Recovery blockers with Complete, Revert, Abandon and Discard | R-01, R-02, R-04, R-05, A-07, F-01, F-08, F-09, F-10, REV-12 (macOS) |
| 4. Turn reliability | Per-turn choices, live run state, cancellation and steering commands, deadlines, continuity fence, shared session opening with discovery cache, `submit_and_act`, shutdown preparation | Composer and quit flow use the core commands, including queued receipts and `ModeChangePending` | A-03, C-06, C-07, C-09, C-10, C-11, P-06, P-07, P-08, R-07, F-03, F-05, F-11, REV-24 |
| 5. Domain rules | §6 operations and core watch set | Duplicate Swift rules removed | A-01, R-08, F-12, F-14, F-15 |
| 6. Shared renderer and parity baseline | §7 and §8 | Native renderer loads from `renderer/` | S-04 (references), S-10, T-06 (WebKit), REV-8 |

Increments 2 and 3 can overlap once the writer and journal tables of increment 1 exist. Increment 6 must finish before SPEC-004 interface work starts.

## 11. Compatibility and rollout

- **Local state:** no compatibility with stores from before the baseline (F2). Start fresh keeps the old directory as an archive. Builds before the upstream editing-coordination commits refuse a baseline store with a message that advises deletion. Upstream builds from `a8f2823` refuse it with "unsupported database version… Open it with a compatible app build or choose a separate data directory" (`storage.rs:63-73` *upstream*). Neither text can be changed in shipped builds, so release notes tell users not to run older builds after updating. Editing queues, worker contexts and integration receipts in a schema 10 store are archived with it by Start fresh (Q2).
- **Source identities and canonical files:** unchanged. `macos-v1` identities keep their format; specification files are never touched by the store change.
- **FFI:** records and functions change with each increment; the native app is regenerated and adapted in the same increment. The FFI crate keeps no behavior.
- **AGENTS.md:** the repository map gains `renderer/`, and the schema invariant gains a note that the baseline replaced earlier development schemas without migration (ADR-002). Both edits are part of the implementing change, not of this document.

## 12. Risks

| Risk | Mitigation |
|---|---|
| Lock split introduces races | Prepare→commit with revalidation; fixed lock order; concurrency tests (§9) |
| Budgets prove unrealistic | Measured before tasks; revised with the user, not silently relaxed |
| Users lose discussion history at the baseline | Explicit decision F2; Start fresh archives instead of deleting; release note |
| Native app churn during six increments | Each increment ends with the native app green; CI on every change |
| Journaled steps add fsync cost | Measured in §9; steps are per operation, not per byte |
| Renderer move breaks native rendering | Native suites gate the move (REQ-071.5) |
| Native features keep landing upstream while SPEC-007 is in review (editing coordination, then the proposed SPEC-005-macos-interface-alignment and SPEC-006-session-context-provider-usage) | The baseline schema number and the parity baseline are fixed at implementation time against the then-current commit (§2.3, §8); each increment rebases its "moved from Swift" list on that commit |
| Dispatcher threads hold the shared state mutex for each dispatch transaction | Measured with the other writers under SCN-162 load (§9); dispatch work stays prepare → commit |

## Native integration decisions — 2026-10-06

The authorized SPEC-004 originating-session and startup Activity changes supersede the earlier paused-after-restart descriptions in this design and SCN-248. Storage opening and reads start no providers. After application setup, `start_editing_queues` explicitly activates retained eligible work and releases legacy restart/shutdown/manual pause reasons; error, prerequisite, source-recovery and live-owner holds remain. Shutdown requests cancellation without introducing a new persistent pause. Confirmed cancellation releases eligible later work. Stop/Continue retains its five-second deadline, with cancellation settlement and deadline scheduling owned by Rust and UI refreshes driven by the core change feed. The additive baseline upgrade and empty/newer/pre-baseline refusal rules are covered separately.

Schema-number collision: the pre-common local session-controls branch also wrote 11. Before upgrading, the read-only gate checks the common baseline's run-version column and submission-receipt table. An older layout without those records and without a common object-layout marker is refused unmodified with Start fresh. A recorded common layout missing those records reports recovery-required and is never upgraded. The number alone grants no upgrade authority.
