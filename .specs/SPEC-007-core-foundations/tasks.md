# Implementation Tasks — SPEC-007 Core foundations

Status (2026-10-16): all increments are implemented on `main` except T2.10 and T6.3. The **Verified on macOS** boxes were not ticked task by task; the integrated macOS run of 2026-10-06 is summarized in [evidence/README.md](evidence/README.md). The completion checks at the end remain open for the same reason, except that no CI, budget or parity-ledger result exists. The macOS app and FFI crate are no longer maintained.

## Scope and inputs

- Requirements: [requirements.md](requirements.md). Design: [design.md](design.md), approved 2026-10-05. Decisions: [ADR-001](adrs/001-core-execution-lanes-and-change-feed.md), [ADR-002](adrs/002-fresh-baseline-store.md).
- Authorization: on 2026-10-05 the user approved the design and authorized all six increments, accepting the safest interpretations of its open questions. No new external dependency is authorized.
- Baseline commit: `main` at `d51e961` (local work merged with `origin/codex/v1` at `a8f2823`). The "moved from Swift" lists are rebased on that commit.
- Host constraint: implementation started on a Windows host. There, only `cargo check`, `cargo clippy` and `cargo fmt --check` (`--target aarch64-apple-darwin`) can run; Rust tests, `build-app.sh`, Swift compilation and native suites need a Mac. Each task has two boxes: **Implemented** (code written, type-checked where possible) and **Verified on macOS** (its listed tests and suites passed). Only the second box means done.
- Budgets: REQ-050.9 numbers are targets (F5) until T2.10 measures them on macOS and the user confirms or revises them.

## Increment 1 — Baseline store and ownership

### T1.1 Data-directory resolution and refusal

- [x] Implemented
- [ ] Verified on macOS
- Objective: resolve `--data-directory`, then `PEERSPEC_HOME`, then `~/.peerspec`; create it with mode `0700`; stop startup with a typed, path-naming error when an override is not writable, is on a network filesystem (`statfs` without `MNT_LOCAL`) or is under `~/Library/CloudStorage/` or `~/Library/Mobile Documents/`. No fallback directory. Settings files are written owner-only.
- Affected areas: core data-directory module (new, owned by `storage`), `Workbench::new`, `preferences.rs` and settings writers; FFI open entry point; Swift app entry (`App/`).
- Traceability: REQ-051.1, 051.3, 051.4; SCN-199; design §2.1.
- Tests: core tests for resolution order, refusal of an unwritable override, refusal of a cloud-root path, owner-only modes. Network refusal is covered by a unit test on the `statfs` flag check.
- Depends on: none.

### T1.2 Exclusive data-directory ownership

- [x] Implemented
- [ ] Verified on macOS
- Objective: hold `workbench.lock` with `File::try_lock` for the process lifetime, then write `workbench.holder` (interface, PID, start time). A process that cannot lock reads the holder, returns a typed `DataDirectoryInUse { holder }` and opens nothing else: no store, recovery, scan, watcher or provider.
- Affected areas: data-directory module, `Workbench::new` ordering, FFI error mapping, Swift launch flow.
- Traceability: REQ-051.2; SCN-154, SCN-198; design §2.2.
- Tests: core test that a second open in the same process tree fails with the holder and creates no database file; race test with two threads opening concurrently (exactly one succeeds).
- Depends on: T1.1.

### T1.3 Baseline schema 11, version gate and Start fresh

- [x] Implemented
- [ ] Verified on macOS
- Objective: create the baseline store directly as schema 11 (schema 10 tables, including the editing-coordination tables, plus the §2.4 changes) and `PRAGMA quick_check` it. Sequencing: T1.3 adds the §2.4 indexes; each remaining §2.4 addition (`agent_runs.status`, `admission_discussions`, proposal summary columns, `operation_steps`, `submission_receipts`, `digest_version`) joins the baseline creation SQL in the task that first writes it (T2.1, T3.1, T3.5, T4.5). The baseline is unreleased until this specification completes, so this needs no migration; development stores created mid-branch are recreated with Start fresh. Gate: open 11 with layout 1; refuse < 11 (including 0 with tables and upstream 7–10) unmodified with a Start fresh action; refuse > 11 or layout > 1 as "created by a newer Peer Spec" without deletion advice. `start_fresh` renames the directory without replacing to `<name>-archived-<UTC yyyymmdd-hhmmss>`, recreates it, takes the lock and creates the baseline. Remove the 7/8/9 → 10 upgrade code. Read-modify-write transactions use `BEGIN IMMEDIATE` with an explicit busy timeout.
- Affected areas: `storage.rs` (`SCHEMA_VERSION`, schema creation, gate), `agent/scheduling/state.rs` (editing tables moved into the baseline creation), data-directory module, FFI, Swift launch flow.
- Traceability: REQ-051.5, 051.6; SCN-176, SCN-177, SCN-208, SCN-247; design §2.3, §2.4; ADR-002.
- Tests: empty directory creates schema 11 and passes `quick_check`; schema 10 store with editing jobs is refused byte-for-byte unmodified; newer store is refused without deletion text; Start fresh archives and recreates, and a rename failure leaves the original untouched. Existing `agent::scheduling::tests` run against the baseline store.
- Depends on: T1.2.

### T1.4 Object store layout 1

- [x] Implemented
- [ ] Verified on macOS
- Objective: objects at `objects/<2 hex>/<digest>`, `objects/LAYOUT` = `1`, installs staged in `objects/.stage-*` and published without replacing.
- Affected areas: object store code in `storage.rs`/`files.rs` (whichever owns object installs), `storage_maintenance` path enumeration.
- Traceability: REQ-051.5 (layout gate), REQ-052 (foundation); REV-11; design §2.5.
- Tests: install/read round trip in sharded layout; concurrent installs of one digest both succeed; layout gate refuses `LAYOUT` = 2.
- Depends on: T1.3.

### T1.5 SQLite source and compile-option assertion

- [x] Implemented
- [ ] Verified on macOS
- Objective: `Store::open` compares `sqlite_source_id()` with the reviewed source ID and `PRAGMA compile_options` with the required options (`DEFENSIVE`, `OMIT_LOAD_EXTENSION`, trusted schema off). Release builds refuse storage naming the difference; debug builds log a warning.
- Affected areas: `storage.rs`; reviewed source ID supplied at build time from `vendor/` SQLite manifest via `build-app.sh`/`test-core.sh` environment.
- Traceability: REQ-072.2; SCN-207; design §2.6.
- Tests: unit test of the comparison with a missing option and a different source ID.
- Depends on: T1.3.

### T1.6 Native adoption of increment 1

- [x] Implemented
- [ ] Verified on macOS
- Objective: the native app shows a data-directory-in-use screen naming the holder, a Start fresh confirmation for an older store (naming the archive path afterwards), a newer-store refusal, and the startup refusal reasons of T1.1. FFI exposes the typed open outcome and `start_fresh`.
- Affected areas: `crates/peer-spec-ffi/src/lib.rs`, `macOS/PeerSpecApp/App/`; generated bindings regenerate through `build-app.sh`.
- Traceability: REQ-051.2, 051.5; SCN-154, SCN-208.
- Tests: `build-app.sh`; launch twice on one `--data-directory` (manual check recorded); `scripts/test-native-storage.sh`.
- Depends on: T1.1–T1.5.

### T1.7 macOS continuous integration

- [x] Implemented
- [ ] Verified on macOS
- Objective: a GitHub Actions workflow on `macos-14` runs `./scripts/test-core.sh -p peer-spec-core` and `./scripts/build-app.sh` for every push and pull request.
- Affected areas: `.github/workflows/macos.yml` (new).
- Traceability: REQ-072.1; SCN-184; design §9.
- Tests: the workflow runs green on a pushed branch; a deliberate FFI break fails it (recorded once).
- Depends on: none.

### T1.8 Documentation for increment 1

- [x] Implemented
- [ ] Verified on macOS
- Objective: AGENTS.md schema invariant notes the baseline replaced earlier development schemas without migration (ADR-002); `docs/features/settings-and-storage.md` and `projects-and-catalog.md` describe the data directory, lock, Start fresh and unsupported synchronization tools; README local-data text updated.
- Traceability: REQ-051.5.
- Depends on: T1.6.

## Increment 2 — Service layer

### T2.1 Workbench state split and snapshot publication

- [x] Implemented
- [ ] Verified on macOS
- Objective: replace the single state mutex with `Store` (writer), `ReadPool` (two read-only WAL connections), `CatalogView` (`RwLock<Arc<CatalogSnapshot>>`), with lock order writer → catalog → feed. `LiveRuns`, `OperationRegistry` and `ChangeFeed` join this layout in T4.2, T2.3 and T2.4. Catalog snapshots are rebuilt from committed rows inside the writer section. Slow commands follow prepare → commit with revalidation; no lock or write transaction is held across filesystem, hashing, rendering, Git or provider work.
- Affected areas: `lib.rs`, `catalog.rs`, `projects.rs`, `reader.rs`, `repository.rs`, `review.rs`, `storage_maintenance`, `agent/scheduling/dispatch.rs`.
- Traceability: REQ-050.1, 050.8, 050.10 (writer use); SCN-204; design §3.1.
- Tests: concurrent catalog commits publish both changes with increasing generations; a long file walk does not block a concurrent read (lock-hold assertion in test build).
- Depends on: T1.3.

### T2.2 Core execution lanes

- [x] Implemented
- [ ] Verified on macOS
- Objective: core-owned interactive (4 threads, 64 queue), mutation (2, 32), external (2, 16) and control (1, never full) lanes. A full lane waits up to 2 s then returns `NotAdmitted` (did not run). Jobs run in `catch_unwind`; a panic returns `RecoveryRequired`, the worker survives and the caller is woken. Poisoned `Store` mutex rolls back and continues; other poisoned locks use `into_inner`. `AgentRuntime::drop` recovers poison and joins workers with a bound. The FFI `Dispatcher` is removed; adapters retry `NotAdmitted` three times (50, 200, 800 ms).
- Affected areas: new core `service` module, `crates/peer-spec-ffi/src/lib.rs`, `agent.rs` (`AgentRuntime`), Swift call sites through the generated bindings.
- Traceability: REQ-050.2, 050.5; SCN-162 (partly), SCN-201; design §3.2.
- Tests: full-lane `NotAdmitted` without execution; panicking job returns `RecoveryRequired` and the lane keeps its thread count; control lane admits while others are full.
- Depends on: T2.1.

### T2.3 Operations and cancellation

- [x] Implemented
- [ ] Verified on macOS
- Objective: interface-chosen `OperationId` for long commands, `cancel(operation_id)` on the control lane, cancellation checked between steps and before commit. Scan supersession moves into the core with separate keys for background scans and user mutations. Branch switch and worktree deletion cancel scans under the affected checkout root.
- Affected areas: `service` module, `projects.rs`, `repository.rs`, `storage_maintenance`, FFI.
- Traceability: REQ-050.3; SCN-200; design §3.3.
- Tests: cancelling a scan and a cleanup settles `Cancelled` with no new commits; a background refresh never cancels a root save.
- Depends on: T2.2.

### T2.4 Change feed and `wait_for_changes`

- [x] Implemented
- [ ] Verified on macOS
- Objective: closed `ChangeNotice` enum (`CatalogChanged`, `DocumentChanged`, `ConversationChanged`, `RunChanged`, `SteeringChanged`, `EditingChanged`, `OperationSettled`, `RecoveryChanged`, `Resync`) with sequence numbers, appended after commit with the committed version; 1,024-notice subscriber queues with `Resync` on overflow; UniFFI async `wait_for_changes(after_sequence, timeout)` waiting in a waker list, holding no lane worker or thread.
- Affected areas: `service` module, every committing command that changes the listed state, FFI.
- Traceability: REQ-050.4; SCN-163, SCN-246; design §3.4.
- Tests: notice after commit carries a version a refetch returns; overflow yields one `Resync`; a waiting call occupies no lane.
- Depends on: T2.1.

### T2.5 Dispatcher wake-ups

- [x] Implemented
- [ ] Verified on macOS
- Objective: queue dispatchers wait on a per-specification signal raised after admission, settlement, resume, reorder or released provider capacity, with a bounded fallback re-check; a failed pause write becomes a `RecoveryChanged` blocker. Reading Activity never dispatches.
- Affected areas: `agent/scheduling/dispatch.rs`, `agent/scheduling/commands.rs`.
- Traceability: REQ-050.10; SCN-246; design §3.2.
- Tests: dispatcher starts the next job promptly after settlement and after capacity release in another specification; `editing_activity` read starts no dispatch.
- Depends on: T2.4.

### T2.6 Typed errors and interface DTOs

- [x] Implemented
- [ ] Verified on macOS
- Objective: `WorkbenchError` gains `NotAdmitted`, `Cancelled`, `OutcomeUnknown` and a stable `code`; Git errors classified as network, authentication, conflict or interrupted; `UnattachedReason` enum; stale editing revision/version → `Conflict`, `ModeChangePending`, queue limits → `Limit`. DTOs defined once in Rust with `serde`; FFI maps only; absent and null stay distinct; unused FFI exports removed, including `read_captured_asset` (since T2.7 no read creates captured assets).
- Affected areas: `lib.rs` error type, `repository.rs`, `agent/scheduling`, FFI crate.
- Traceability: REQ-047.3, 047.4; SCN-216; design §3.5.
- Tests: Git fetch against an unreachable remote classifies as network; error codes are stable per variant.
- Depends on: T2.2.

### T2.7 Side-effect-free reads, garbage collection and WAL limits

- [x] Implemented
- [ ] Verified on macOS
- Objective: `document_revision(spec, path)` (stat plus bounded hash, no render, no object install); document and asset reads install no objects; maintenance computes referenced objects from anchors, proposals, operations, captures and active runs, removes unreferenced objects older than 24 h, skips while a source operation or capture lease is active, deletes outside transactions, measures without an entry cap; `journal_size_limit`, idle/shutdown `wal_checkpoint(TRUNCATE)`, `incremental_vacuum`.
- Affected areas: `reader.rs`, `files.rs`, `storage_maintenance`, `storage.rs`.
- Traceability: REQ-050.7, REQ-052.1–4; SCN-178, SCN-202, SCN-203; design §2.5.
- Tests: SCN-202 (no object stored on revision check), SCN-203 (only referenced objects remain), SCN-178 (10,000 objects measured and swept).
- Depends on: T1.4, T2.1.

### T2.8 Native adoption of increment 2

- [x] Implemented
- [ ] Verified on macOS
- Objective: one `wait_for_changes` loop replaces the 300/500 ms run polling, steering polling and the 1 s `editingQueueRevision` Activity loops; errors are presented through one presenter keyed by `code` on `InlineNotice`/`WorkbenchFailureBanner`; long operations offer cancel controls; open-document refresh uses `document_revision`.
- Affected areas: `macOS/PeerSpecApp/App/`, `Features/{Conversations,Agent,Review,Reader}`.
- Traceability: REQ-050.4, 047.4; SCN-163, SCN-246.
- Tests: `test-native-conversations.sh`, `test-native-proposals.sh --editing-coordination-only`, `--activity-inline-only`, `test-native-errors.sh`, `test-native-reader.sh`.
- Depends on: T2.3–T2.7.

### T2.9 Lock-hold and queue-wait instrumentation

- [x] Implemented
- [ ] Verified on macOS
- Objective: test-build histograms for writer hold time and lane queue wait, exposed to tests.
- Traceability: REQ-072.4; design §9.
- Depends on: T2.2.

### T2.10 Measure and confirm REQ-050.9 budgets

- [ ] Implemented
- [ ] Verified on macOS
- Objective: run the SCN-162 load on macOS before and after the lock split, record the histograms under `evidence/`, and ask the user to confirm or revise the budgets.
- Traceability: REQ-050.9, 072.4; SCN-162.
- Depends on: T2.8, T2.9. Mac session only.

## Increment 3 — Recoverable operations

### T3.1 Journaled proposal application

- [x] Implemented
- [ ] Verified on macOS
- Objective: `operation_steps` intent rows committed before every filesystem step (reserve, staging directory, each stage file, each swap, settle) and completion rows after, append-only.
- Affected areas: `review/source_changes.rs`, `review.rs`, `storage.rs`.
- Traceability: REQ-049.7; design §4.1.
- Tests: fault hooks at every step assert they fired.
- Depends on: T1.3.

### T3.2 Recovery classification and resolve actions

- [x] Implemented
- [ ] Verified on macOS
- Objective: classify unsettled operations by observation (§4.2); no swap → `Failed` and release; all swapped → verify and `Applied`; partial → blocker with Complete, Revert, Abandon (keep files), each journaled; unobservable → Abandon only. `resolve_source_operation(op, action)`. Evidence keeps affected files only; retention and preview failures are appended to the diagnostic.
- Affected areas: `review/source_changes.rs`, recovery in `lib.rs`, FFI.
- Traceability: REQ-049.1, 049.2, 049.6; SCN-158, SCN-159, SCN-209.
- Tests: crash at every journaled step then restart, asserting the classified outcome and released reservation.
- Depends on: T3.1.

### T3.3 Creation journals and discard

- [x] Implemented
- [ ] Verified on macOS
- Objective: specification creation uses the same journal with project-relative paths; recovery classifies abandoned, publish-or-remove and registered; `discard_creation(op)`; failed creation never blocks later creation or project removal.
- Affected areas: `creation.rs`, FFI.
- Traceability: REQ-049.3; SCN-160.
- Tests: crash at each creation step; retry and project removal after a failed creation.
- Depends on: T3.1.

### T3.4 Startup isolation

- [x] Implemented
- [ ] Verified on macOS
- Objective: recovery of each source operation, creation journal, agent run and each specification's queue activation runs independently; failures become `RecoveryChanged` blockers and never abort `Workbench::new`. Queues stay paused after restart; interrupted jobs become `RecoveryRequired`.
- Affected areas: `lib.rs` startup, `agent.rs` recovery, `agent/scheduling` activation.
- Traceability: REQ-049.4; SCN-161, SCN-214; design §4.3.
- Tests: unreadable proposal record, bad creation journal, unrecoverable agent run and failing queue activation each leave the app open with one blocker.
- Depends on: T3.2, T3.3.

### T3.5 Digest v2

- [x] Implemented
- [ ] Verified on macOS
- Objective: `digest-v2` explicit length-prefixed encoding with a version tag for proposal groups, base revisions and anchor checks; `digest_version` = 2 stored.
- Affected areas: `review.rs`, `anchors.rs`, `agent/output.rs`.
- Traceability: REQ-049.5; design §4.3.
- Tests: golden-vector test independent of serde layout.
- Depends on: T1.3.

### T3.6 Native adoption of increment 3

- [x] Implemented
- [ ] Verified on macOS
- Objective: recovery blockers with Complete, Revert, Abandon and Discard confirmations in the specification and discussion views.
- Affected areas: `Features/Review`, `Features/Projects`.
- Tests: `test-native-proposals.sh`, `test-native-projects.sh`.
- Implementation note: blockers are read through `recovery_blockers` on `RecoveryChanged`, `CatalogChanged` and resync and shown as persistent notices on the specification reader, the project overview, the Add Specification sheet, the project and specification rows (caution symbol) and the discussion composer, with a confirmation per action; wording and action checks are in `ProposalReviewDriver.checkRecoveryBlockerPresentation`. Written on a Windows host: not compiled and not run, and no mounted check of an interrupted operation exists.
- Depends on: T3.2–T3.4.

## Increment 4 — Turn reliability

### T4.1 Per-turn choices

- [x] Implemented
- [ ] Verified on macOS
- Objective: `AgentChoice { model, effort, integrations }` validated against cached discovery and frozen in admission; settings hold defaults only and are written only from Settings; Single worker jobs take worker model/effort at dispatch; Swift `providerSelection` precedence moves into admission.
- Affected areas: `agent.rs`, `agent/scheduling/commands.rs`, `preferences.rs`, FFI.
- Traceability: REQ-054.2; SCN-165; design §5.1.
- Depends on: T2.2.

### T4.2 Live run state and run notices

- [x] Implemented
- [ ] Verified on macOS
- Objective: run worker owns `LiveRun`; incremental preview decoding; snapshots persisted at transitions and at most once per second; `RunChanged` notices.
- Affected areas: `agent/runner.rs`, `agent/runner/session.rs`, `agent.rs`.
- Traceability: REQ-050.4; SCN-163.
- Depends on: T2.4.

### T4.3 Cancellation, steering, deadlines and continuity

- [x] Implemented
- [ ] Verified on macOS
- Objective: in-memory token checked each loop; durable stop flag checked once per second in the turn loop and during each setup phase; steering as a run-channel command; provider frames drained before deadlines; cancelled or timed-out `thread/start`/`thread/resume` clears the continuity fence, only an unacknowledged `turn/start` keeps it.
- Affected areas: `agent/runner/session.rs`, `agent/transport.rs`, `agent/continuity.rs`.
- Traceability: REQ-054.3, REQ-050.6; SCN-170.
- Note: since T1.2 one process owns a data directory, so a stop "requested by another interface or instance" (REQ-054.3) cannot come from a second process on the same store. The durable stop flag still matters within the process (another thread, or a stop recorded before a crash), and it is still checked during every setup phase.
- Tests: stop during `thread/start` then ask again continues context; deadline not missed when frames are queued.
- Depends on: T4.2.

### T4.4 Shared session opening and discovery cache

- [x] Implemented
- [ ] Verified on macOS
- Objective: one session-opening function for runner and refinement applying the discovery cache (executable identity plus configuration digest), compatibility check and policy; discovery uses the turn's integration overrides.
- Affected areas: `agent/runner.rs`, refinement module, provider discovery.
- Traceability: REQ-054.4; SCN-210.
- Depends on: T4.1.

### T4.5 `submit_and_act` and receipts

- [x] Implemented
- [ ] Verified on macOS
- Objective: one idempotent command keyed by `submission_id` and `content_digest`, stored in `submission_receipts` with the message and run/steer/queue identity in one transaction; reuse with different content → `InvalidInput`; stale draft revision → `Conflict`; ended steering target → `StartedNewTurn` when allowed, else typed refusal; editing modes route to `Queued`/`ReplacedQueued`; `ModeChangePending` refusal; `submission_receipt(submission_id)`.
- Affected areas: `conversations.rs`, `agent.rs`, `agent/scheduling/commands.rs`, FFI.
- Traceability: REQ-054.1, 054.6, 054.7; SCN-164, SCN-205, SCN-206, SCN-245, SCN-249; design §5.2.
- Depends on: T4.1, T2.6.

### T4.6 Shutdown preparation

- [x] Implemented
- [ ] Verified on macOS
- Objective: `prepare_shutdown()` lists running turns, queued and running editing jobs per specification, Git and source operations and unsaved drafts; `stop_all_agents` pauses queues ("Queue paused during shutdown") and joins dispatchers with bounded waits.
- Affected areas: `lib.rs`, `agent.rs`, `agent/scheduling`.
- Traceability: REQ-054.5; SCN-183, SCN-248; design §5.3.
- Also: `stop_agent` and `stop_all_agents` currently join provider workers on the single control-lane thread, so a cancel can wait behind a long stop. Stops must signal and return, with joins bounded outside the control lane.
- Also: an explicit `close()` releases the data-directory lock deterministically after shutdown preparation, instead of relying on the interface dropping every reference (native drivers currently retry on `InUse` after `closeWorkbench()`).
- Depends on: T2.3.

### T4.7 Native adoption of increment 4

- [x] Implemented
- [ ] Verified on macOS
- Objective: the composer uses `submit_and_act` and `submission_receipt` (queued and replaced receipts, `ModeChangePending`); the quit flow uses `prepare_shutdown`; local Swift in-flight flags are removed.
- Affected areas: `Features/Conversations`, `Features/Agent`, `App/PeerSpecLifecycle.swift`.
- Tests: `test-native-conversations.sh --agent-send-only`, `--quit-lifecycle-only`, `test-native-proposals.sh --sequential-run-now-only`.
- Implementation note: the composer sends one `submit_and_act` per draft (digest from `SubmissionDigest`), checks `submission_receipt` after an uncertain failure, and presents each receipt; Quit and Restart use `prepare_shutdown`, `stop_all_agents`, a bounded wait on run notices and `close()`. `begin_agent_action` and `find_agent_run` remain for the Continue conversation action on an already posted comment (no draft to submit), and `agent_steering` remains for the delivery status of a steering submission. Written on a Windows host: not compiled and not run.
- Depends on: T4.1–T4.6.

## Increment 5 — Domain rules

### T5.1 Catalog view and repository membership

- [x] Implemented
- [ ] Verified on macOS
- Objective: `catalog_view(sort, filter, visibility)` with manual order, archive split and worktree subset; `repository_membership(root)` component-wise.
- Traceability: REQ-047.1; design §6.
- Depends on: T2.1.

### T5.2 Core watch set

- [x] Implemented
- [ ] Verified on macOS
- Objective: `ProjectWatchSet` resolves watch roots, coalesces with a 300 ms debounce and 2 s maximum wait, fences by generation including standalone specifications, emits `CatalogChanged`/`DocumentChanged`; the native app forwards FSEvents paths to `note_file_events(paths)`.
- Traceability: REQ-047.5; SCN-213.
- Depends on: T2.4.

### T5.3 Discussions, actors and editable messages

- [x] Implemented
- [ ] Verified on macOS
- Objective: `discussion_summaries(spec, scope, filter, sort, cursor)` with `is_unread` and `has_more`; `Actor` enum; `editable_message_id` in the conversation snapshot; posting keeps the newest page visible.
- Traceability: REQ-047.1, 047.3; SCN-215.
- Depends on: T2.6.

### T5.4 Proposal presentation, skill mentions and anchor grammar

- [x] Implemented
- [ ] Verified on macOS
- Objective: `proposal_presentation(proposal_id)`; `skill_mentions::{encode, decode, rank}`; one anchor/slug grammar with limits in Unicode scalar values consumed unchanged by Swift and the renderer.
- Traceability: REQ-047.1, 047.6.
- Depends on: T2.6.

### T5.5 Editing activity, composer state and worker runs

- [x] Implemented
- [ ] Verified on macOS
- Objective: `EditingActivity` per-job `queue_position`, `needs_attention`, `can_run_now`, `can_move_earlier`/`can_move_later` and typed `blocker`; `composer_state(conversation)` with editing action label, queued flag and typed send-unavailable reason; run summaries carry `is_worker_run`, conversation snapshot carries active and latest run IDs.
- Traceability: REQ-047.1; design §6.
- Depends on: T4.5.

### T5.6 Native adoption of increment 5

- [x] Implemented
- [ ] Verified on macOS
- Objective: Swift consumes T5.1–T5.5 and the duplicate Swift rules are removed in the same change.
- Tests: `test-native-projects.sh`, `test-native-project-ordering.sh`, `test-native-conversations.sh`, `test-native-proposals.sh --editing-coordination-only`, `test-native-reader-rail.sh`.
- Traceability: REQ-047.2.
- Depends on: T5.1–T5.5.

## Increment 6 — Shared renderer and parity baseline

### T6.1 Renderer relocation and host bridge

- [x] Implemented
- [ ] Verified on macOS
- Objective: move `macOS/PeerSpecApp/Features/Reader/Resources/Renderer/` to `renderer/`; `build-app.sh` copies it; Rust emits `data-ps-asset`, `data-ps-doc`, `data-ps-citation`; `window.peerSpecHost.post(name, payload)` replaces direct `webkit.messageHandlers`; native shim maps to `peerspec-asset://`; AGENTS.md repository map updated.
- Traceability: REQ-071.1, 071.2, 071.5; SCN-211; design §7.
- Tests: `test-native-reader.sh`, `test-native-transcript.sh`, `test-diagram-zoom.sh`.
- Depends on: none in the core.

### T6.2 Generated renderer protocol

- [x] Implemented
- [ ] Verified on macOS
- Objective: `renderer/protocol.json` generated from Rust constants and checked in; a core test fails on drift; renderer and Swift read limits from it; rejected messages produce a diagnostic.
- Traceability: REQ-071.3; SCN-211.
- Depends on: T6.1.

### T6.3 Parity ledger baseline

- [ ] Implemented
- [ ] Verified on macOS
- Objective: in a Mac session after increments 1–5 are adopted, record every implemented SPEC-001 (and extension, including editing coordination) and README behavior in `.specs/PARITY-LEDGER.md` with native evidence; the header names the baseline commit.
- Traceability: REQ-071.4; SCN-212; design §8.
- Depends on: T1.8, T2.8, T3.6, T4.7, T5.6, T6.2. Mac session only.

## Failure-path test obligations (REQ-072.3)

Each is owned by the task in brackets and must exist before that task's macOS box is checked: crash at every journaled step [T3.2, T3.3]; bad source, creation and agent records at startup [T3.4]; panicking lane job [T2.2]; cancellation of scan and cleanup [T2.3]; stop during provider setup [T4.3]; retry after failed send and `OutcomeUnknown` [T4.5]; concurrent catalog commits [T2.1]; lost change-notice subscriber [T2.4]; crash during dispatch and during `Applying`, restart with queued jobs [T3.4]; submission during a pending mode change [T4.5]; dispatcher wake-up after released capacity [T2.5].

## Completion checks

- [ ] `./scripts/test-core.sh` (full workspace) passes on macOS.
- [ ] `./scripts/build-app.sh` passes and the app opens a fresh baseline store.
- [ ] Native suites listed per task pass.
- [ ] CI workflow green on the branch.
- [ ] REQ-050.9 budgets confirmed or revised by the user (T2.10).
- [ ] `docs/features` updated for user-visible changes; evidence recorded under `evidence/`.
