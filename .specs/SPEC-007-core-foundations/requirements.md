# SPEC-007 — Core foundations

Status: **Approved for implementation, 2026-10-05.** Proposed 2026-10-04. The user approved the design and authorized all six increments on 2026-10-05, accepting the safest interpretations recorded for Q1–Q5. Created from the [independent review of SPEC-004 and SPEC-006](../REVIEW-SPEC-004-SPEC-006.md) at the user's request. It is sequenced **before** [SPEC-004](../SPEC-004-tauri-desktop/requirements.md). No new dependency is authorized by this document.

**Revised 2026-10-05 for upstream editing coordination.** Upstream commits `ec906b1`–`a8f2823` on `origin/codex/v1` implemented per-specification editing modes, a durable editing queue, worker delegation and conflict policies ([SPEC-004-agent-editing-coordination](../SPEC-004-agent-editing-coordination/requirements.md)), and moved the shipped store to schema 10. The baseline, change feed, submission and shutdown requirements below now account for that behavior. Upstream also uses the IDs SPEC-004, SPEC-005 and SPEC-006 for other specifications; see [Open questions](#open-questions-after-upstream-changes-2026-10-05). In this document, "SPEC-004" and "SPEC-006" without a folder name mean the local Tauri and Claude Code specifications.

## Outcome and scope

The shared Rust core is safe for concurrent use by more than one interface, recovers from every known failure state with a user-reachable action, owns the domain rules that the native app duplicates today, and serves the document renderer from one shared source. Every change is delivered and validated on macOS with the native app adopting it in the same increment, so the shipped application benefits immediately and SPEC-004 starts from a stable core.

The requirements below were part of SPEC-004 until 2026-10-04. They keep their IDs and clause numbers; new clauses are appended. Their text is revised where the review found contradictions, missing budgets or unsound steps. Delivery of these guarantees on Windows and Linux stays in SPEC-004 ([REQ-073](../SPEC-004-tauri-desktop/requirements.md#req-073-deliver-spec-007-guarantees-on-every-target)).

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| [SPEC-001](../SPEC-001-local-macos-workbench/requirements.md) | Behavioral baseline. Implemented behavior must not regress; the parity ledger (REQ-071) records it. |
| [SPEC-004](../SPEC-004-tauri-desktop/requirements.md) | Depends on this specification. SPEC-004 keeps portability, containment, Git, the Tauri app, distribution and the dependency gate. |
| [SPEC-006](../SPEC-006-claude-code-provider/requirements.md) | Uses the provider-neutral turn lifecycle, change feed and parity ledger defined here. |
| [SPEC-004 analysis](../SPEC-004-tauri-desktop/analysis.md) | The findings register. Findings whose disposition names REQ-047, 049, 050, 051, 052 or 054 are delivered here. |
| [Review](../REVIEW-SPEC-004-SPEC-006.md) | Source of REV-8, 9, 10, 11, 12, 15, 24, 25, 32 and the flow-trace defects (analysis F-series) assigned here. |
| [SPEC-004-agent-editing-coordination](../SPEC-004-agent-editing-coordination/requirements.md) (upstream) | Implemented behavior that this specification preserves: editing modes (Parallel sessions, Sequential sessions, Single worker), the durable per-specification queue, worker context, conflict policies, reconciliation turns and the Activity inspector. Its scheduling, input, context and settlement rules already live in Rust (its ADR-001); the baseline store, change feed and submission command below carry them unchanged. |
| [SPEC-005-macos-interface-alignment](../SPEC-005-macos-interface-alignment/requirements.md) (upstream) | Native-only presentation changes with no core change. Its behaviors become parity-ledger rows when delivered. |
| [SPEC-006-session-context-provider-usage](../SPEC-006-session-context-provider-usage/requirements.md) (upstream) | Proposed context-usage, compaction and limits feature. If it is implemented before the baseline, its maintenance records join the baseline schema and its updates join the change feed. |

## Decisions recorded with the user — 2026-10-04

| ID | Decision |
|---|---|
| F1 | Platform-independent core foundations move out of SPEC-004 into this specification, which is completed before SPEC-004 portability and Tauri work start. Requirement and scenario IDs are kept. |
| F2 | **No backward compatibility with existing local state.** The new core creates a fresh baseline store. It does not migrate, upgrade or back up older databases. Older state is never deleted or modified by the app; it is set aside only through an explicit user action ([ADR-002](adrs/002-fresh-baseline-store.md)). |
| F3 | The native app adopts each change in the increment that introduces it. Validation runs on macOS, the only host where the current scripts run. |

> **Context changed after F2, 2026-10-05.** When F2 was decided, the shipped core refused older development schemas. Upstream now upgrades schema 7, 8 and 9 to 10 in one transaction, and schema 10 holds editing queues, worker contexts and integration receipts. Under F2, Start fresh archives that state too. F2 is unchanged until the user confirms or revises it (Q2).

## Defaults chosen without a user decision

The user deferred these technical choices. They are the safest local defaults and can be changed at design review.

| ID | Default | Reason |
|---|---|---|
| F4 | The object store is sharded and digests use the explicit v2 encoding from the start. | With F2 neither needs a migration or a dual code path, so keeping them costs nothing extra. |
| F5 | The numeric budgets in REQ-050.9 are targets for measurement, not tuned values. | No lock-hold or latency measurement exists yet (analysis open proof 6). |

## Terms

| Term | Meaning |
|---|---|
| Baseline store | The SQLite database, object store and run files created fresh by the SPEC-007 core (schema 11, object layout 1). Schema numbers 9 and 10 are already used by upstream builds, so the baseline takes the next free number. |
| Lane | A bounded core work queue with its own threads: interactive, mutation, external or control. |
| Editing mode | The per-specification choice of Parallel sessions, Sequential sessions or Single worker, from SPEC-004-agent-editing-coordination. |
| Editing job | A durable, ordered editing request in a specification's queue, with its own state and version. |
| Queue dispatcher | The core worker that starts the next eligible editing job of one specification while holding that specification's lease. |
| Change notice | A typed, sequence-numbered message published by the core after a commit. |
| Parity ledger | The cross-specification record at [`.specs/PARITY-LEDGER.md`](../PARITY-LEDGER.md) mapping each implemented native-app behavior to evidence. |
| Mac session | A scheduled period with a Mac in which native-app work and macOS checks are done. |

## Requirements

### REQ-047: Keep one owner for each domain rule

1. Domain rules currently implemented in Swift SHALL move into the shared core. These include catalog ordering, manual order and archive projection; watch-root resolution and file watching; the submit, admit and steer sequence with its retry identities; draft save reconciliation; actor identity; unread state; discussion ordering and filtering; editable-message eligibility; proposal decision eligibility, placement and presentation; skill-mention syntax and ranking; worktree membership; anchor/slug grammar; and, since the upstream editing coordination, editing-queue position, blocker detection, Run now and reorder eligibility, composer send gating with its unavailable reasons, worker model precedence and worker-run filtering.
2. The native app SHALL consume the core operations for those rules, and the duplicate Swift implementations SHALL be removed in the same increment.
3. Paging, limits and finite states SHALL be returned by the core as typed values or cursors. Interfaces SHALL not hard-code core page sizes or decode error text.
4. Errors crossing the interface boundary SHALL use a stable typed taxonomy that distinguishes at least: not admitted, cancelled, conflict, unavailable, limit, invalid input, recovery required and outcome unknown. Git failures SHALL be classified as network, authentication, conflict or interrupted.
5. The core file watcher SHALL coalesce events with a maximum wait, so a steadily writing process cannot postpone a refresh indefinitely.
6. Slug and anchor grammar SHALL be defined once, with limits counted in Unicode scalar values, and SHALL be consumed unchanged by Swift and the renderer.

### REQ-049: Make source and creation operations recoverable

1. A proposal application that fails before any target file changes SHALL settle as failed and release its reservation immediately and after restart, regardless of later edits to the target.
2. A partially applied multi-file operation SHALL retain exact evidence for the affected files and expose an explicit, confirmed resolve action that completes it, reverts it or abandons it while keeping every file. A reservation SHALL never remain without a user-reachable resolution.
3. A specification creation that fails at any step SHALL be recoverable or discardable through an explicit action. A failed creation SHALL not block later creation or project removal.
4. Startup recovery SHALL isolate each operation, including source operations, creation journals, agent runs and the activation of each specification's editing queue. One unreadable or failed record SHALL produce a visible blocker for its specification or discussion and SHALL not prevent the application from opening.
5. Durable digests for proposals, anchors and evidence SHALL use one versioned, explicit encoding that is independent of Rust type layout.
6. Conflict evidence SHALL retain the affected files only. No failure or recovery path SHALL require copying the whole specification. A failure while retaining evidence, or while computing a preview, SHALL be added to the diagnostic without replacing the primary error.
7. Every filesystem step of a proposal application or specification creation SHALL be preceded by a durable journal record that names the step and the path it will create or change. This includes creating the staging directory and each stage file. Recovery SHALL be able to classify every crash point.

### REQ-050: Keep the core responsive under concurrent use

1. The core SHALL not hold its shared state locks or a database write transaction while walking directories, reading or hashing files, rendering, running Git or provider processes, or deleting files. Slow work SHALL be prepared outside the lock and committed in a short transaction that revalidates its preconditions.
2. Work SHALL run on separate bounded lanes for interactive reads, mutations and external processes. A full lane SHALL make the caller wait up to a bound and then return `NotAdmitted`, which means the request did not run. Interface adapters SHALL retry `NotAdmitted` transparently within the budget of clause 9 before showing anything to the user. Stop, cancel and shutdown requests SHALL always be admitted.
3. Every long operation SHALL have an operation ID that an interface can cancel. Cancellation SHALL reach the running core work, and a cancelled operation SHALL commit nothing it had not committed before cancellation.
4. THE core SHALL publish typed change notices with a sequence number only after the change is committed, carrying the committed version or generation. A subscriber that misses notices SHALL be told to resynchronize. Interfaces SHALL not need fixed-interval polling to observe agent progress or editing-queue and Activity changes. Waiting for notices SHALL not occupy a lane worker.
5. A panic in core work SHALL be contained to its request, reported as a recovery-required error and SHALL not hang the caller, shrink the worker pool, leave a lock poisoned in a way later calls cannot handle, or detach live provider workers that keep writing to storage.
6. An agent turn SHALL not fail a provider acknowledgement deadline because the core was busy. Received provider messages SHALL be processed before deadlines are evaluated.
7. Checking whether an open document changed SHALL not render it, read its images or store new objects.
8. Published snapshots (for example the catalog) SHALL be derived from committed storage state, so two concurrent commits can never publish a snapshot that omits either change.
9. Under the load of SCN-162, the core SHALL meet these proposed budgets, to be confirmed by measurement before tasks are approved: write-lock hold p99 ≤ 50 ms and maximum ≤ 250 ms; interactive lane queue wait p99 ≤ 100 ms; `NotAdmitted` returned after at most 2 s of waiting; at most 3 transparent adapter retries; change-notice queue of 1,024 notices per subscriber before `Resync`.
10. Queue dispatchers and agent run workers SHALL follow clause 1: they SHALL take the shared writer only for short transactions and SHALL not hold a state lock while a provider runs. A dispatcher SHALL be woken by the commits that can make its head eligible (admission, settlement, resume, released provider capacity), with a bounded fallback re-check. Reading editing activity SHALL never start a dispatch.

### REQ-051: Own one data directory exclusively

1. The default data directory SHALL be `~/.peerspec` resolved through the OS profile directory. `--data-directory` and a `PEERSPEC_HOME` environment variable SHALL override it. An override that is not writable or that is refused under clause 3 SHALL stop startup with an explanation; the app SHALL not fall back to another directory.
2. Only one application process SHALL open a data directory at a time, whatever the interface. A second instance SHALL show which application holds it and SHALL not start recovery, scans or providers.
3. THE app SHALL refuse a data directory on a network filesystem or inside a known cloud-provider root, with an explanation. Known roots are listed in the design; other synchronization tools are not detectable and are documented as unsupported.
4. The data directory SHALL be readable only by its owner, and settings files SHALL be owner-only.
5. THE app SHALL open only a baseline store (F2). An empty directory SHALL be initialized as a baseline store. A store from before the baseline SHALL be refused unmodified with a **Start fresh** action that, after confirmation, renames the existing directory to a dated archive name beside it and creates a new baseline store; the app SHALL never delete it. A store from a newer application version SHALL be refused without modification and without advising deletion.
6. Every interface built from the same core version SHALL accept the same store.

### REQ-052: Bound local storage growth

1. Reading a document or asset SHALL not retain new objects. Objects SHALL be retained only when evidence is captured (anchors, proposals, operations, captures).
2. Storage maintenance SHALL remove objects and captured assets that no retained record references, and SHALL not remove objects used by an active or recoverable operation.
3. Storage measurement and cleanup SHALL work for any number of stored objects. Cleanup SHALL not hold a state lock or a write transaction while deleting files.
4. The database write-ahead log SHALL be size-limited and checkpointed when idle and at shutdown. Freed pages SHALL be reclaimed by maintenance.

### REQ-054: Make agent turns reliable and explicit

1. Submitting a message and starting or steering an agent turn SHALL be one idempotent core command identified by draft, draft revision, submission identity and a digest of the submitted content. A retry with the same submission identity and digest SHALL return the original outcome; a retry with the same submission identity and a different digest SHALL be rejected as invalid input. After `OutcomeUnknown`, interfaces SHALL query the receipt by submission identity before submitting again. The core SHALL never post an older revision or post the same content twice.
2. Model, reasoning effort and integration choices SHALL be passed with each turn and frozen in its admission. Concurrent turns in different discussions SHALL not affect each other's choices. Global settings SHALL provide defaults only and SHALL be written only from Settings. In Single worker mode the model and effort of a worker job SHALL come from the specification's worker configuration, frozen when the job is dispatched, and not from the composer.
3. Stopping during provider setup SHALL not prevent the next turn in that discussion from continuing its context. A stop requested by another interface or instance SHALL be observed during setup phases within one second.
4. Provider discovery and compatibility checks SHALL be reused while the provider executable and configuration are unchanged, and SHALL run with the same integration settings as turns.
5. THE app SHALL ask before stopping running agents at quit, and SHALL report in-flight mutations (agent turns, queued and running editing jobs, Git operations, source operations, unsaved drafts) before closing. Editing queues that still hold unsettled jobs SHALL be paused, not cancelled, at shutdown.
6. WHEN the steering target of a submission has ended, THE core SHALL start a new turn only if the request allowed it, and SHALL report that outcome as a distinct typed result; otherwise it SHALL refuse with a typed reason and keep the draft.
7. The submission command of clause 1 SHALL apply the specification's effective editing mode. In Sequential sessions and Single worker modes, an editing submission SHALL be admitted into the durable queue and its receipt SHALL say that it was queued, with the job and its position. A later submission that replaces a chat's waiting admission at the same position SHALL be reported as a replacement. While a mode change is pending, a submission that needs new editing admission SHALL be refused with a typed reason and the draft SHALL be kept. Ask submissions SHALL not be queued. The submission identity of clause 1 SHALL be the admission identity the queue uses for idempotency.

### REQ-071: Share the renderer and record the parity baseline

1. The document renderer and its vendored libraries SHALL live in one shared location used by every interface. The native app SHALL load it from there.
2. Rust SHALL emit scheme-neutral references for assets, documents and citations, and the renderer SHALL reach its host only through one host-bridge function. The native app SHALL provide the WebKit implementation of that bridge.
3. Message names, schemas and limits between the renderer and its host SHALL be defined once, generated from Rust constants and consumed by the renderer and Swift. A rejected message SHALL produce a diagnostic.
4. BEFORE SPEC-004 interface work starts, THE project SHALL record in the parity ledger every implemented native-app behavior described by SPEC-001, its extensions (including SPEC-004-agent-editing-coordination and any later native specification delivered before the record is made) and the README, with native baseline evidence for each entry. The record SHALL name the commit it was made at.
5. The native app SHALL pass its existing native suites with the shared renderer before the relocation is complete.

### REQ-072: Verify core foundations

1. Continuous integration SHALL run the core tests and build the native app on macOS for every change, so a change to a core operation used by Swift fails the build when the bindings no longer compile.
2. Every build path SHALL use the reviewed SQLite source and compile options. The application SHALL verify the SQLite source identity and required options at startup and refuse to open storage in a release build when they differ.
3. Failure paths introduced or changed by this specification SHALL have automated tests: a crash at every journaled step of proposal application and creation, startup recovery with a bad source, creation or agent record, a panic in a lane job, cancellation of a long operation, stop during provider setup, retry after a failed send, concurrent catalog commits, a lost change-notice subscriber, a crash while an editing job is being dispatched or applied, restart with queued jobs, and a submission during a pending mode change.
4. Lock-hold and queue-wait instrumentation SHALL exist in test builds, and the REQ-050.9 budgets SHALL be measured on macOS before they are confirmed.

## Acceptance scenarios

Scenarios marked *moved* were defined in SPEC-004 and keep their IDs. Text revised on 2026-10-04 is marked *revised*.

| ID | REQ | Given | When | Then |
|---|---|---|---|---|
| SCN-154 | 051.2 | The native app is open (*moved, revised*) | A second Peer Spec process, of any interface, starts on the same data directory | It states which application holds the data directory and does not open storage. |
| SCN-158 | 049.1 | A proposal accepted while an editor saves the target first (*moved*) | Application detects the changed target before any file changes | The operation settles as failed, the reservation is released and the next proposal can be reviewed. |
| SCN-159 | 049.2, 049.6 | The app is killed after one of two files of a proposal is installed (*moved, revised*) | The app restarts | The specification shows a recovery blocker with Complete, Revert and Abandon actions; each keeps exact evidence of the affected files only. |
| SCN-160 | 049.3 | Specification creation fails after its journal is written (*moved*) | The user retries creation or removes the project | The failed creation is offered for discard; creation and removal are not blocked. |
| SCN-161 | 049.4 | One stored proposal record is unreadable (*moved*) | The app starts | The app opens; the affected specification shows a recovery blocker; others work normally. |
| SCN-162 | 050.1–2, 050.9 | A large image-heavy document is open (*moved, revised*) | A Git switch and an agent turn run at the same time | Reading, typing and discussion navigation stay within the REQ-050.9 budgets, and no request shows a visible failure because the core is busy. |
| SCN-163 | 050.4 | An agent turn is streaming (*moved*) | The interface subscribes to changes | Progress arrives through change notices without fixed-interval polling; a missed notice causes one resynchronization. |
| SCN-164 | 054.1 | A send fails and the user edits the draft (*moved*) | The user sends again | The current text is posted once, and the agent acts on that text. |
| SCN-165 | 054.2 | Two discussions choose different models (*moved*) | Both start turns at the same time | Each run records and uses its own model, effort and integrations. |
| SCN-170 | 054.3 | The user stops a turn during provider setup (*moved*) | They ask again in the same discussion | The turn continues the discussion's context without requiring a new context. |
| SCN-176 | 051.5 | An empty data directory (*moved, revised*) | The app starts | A baseline store is created and its integrity is verified; the native app built from the same core opens it. |
| SCN-177 | 051.5 | A data directory from a newer version (*moved*) | An older build starts | It refuses without modifying data and without suggesting deletion. |
| SCN-178 | 052.2–3 | Ten thousand stored objects of which most are unreferenced (*moved*) | The user runs storage cleanup | Measurement succeeds, unreferenced objects are removed and referenced ones remain. |
| SCN-183 | 054.5 | The user quits while a Git switch and an agent turn run (*moved*) | Quit is requested | The app lists the running work and asks before stopping agents. |
| SCN-184 | 072.1 | A change to a core operation used by Swift (*moved*) | CI runs | The native app build on macOS fails if the bindings no longer compile. |
| SCN-198 | 051.2 | Two Peer Spec processes start at the same moment on one data directory | Both try to open it | Exactly one opens storage; the other reports the holder and starts no recovery, scan or provider. |
| SCN-199 | 051.1, 051.3 | `PEERSPEC_HOME` points to a read-only folder, or to a folder on a network share | The app starts | Startup stops with an explanation naming the folder; no other data directory is used. |
| SCN-200 | 050.3 | Storage cleanup or a project scan is running | The user cancels it | The core work stops, the operation settles as cancelled and nothing beyond already-committed steps changes. |
| SCN-201 | 050.5 | A test fault makes a lane job panic | The caller waits for the result | The caller receives a recovery-required error; later requests on that lane succeed and the lane keeps its thread count. |
| SCN-202 | 050.7, 052.1 | An open document's file is touched by an editor | The interface checks whether it changed | No render runs, no image is read and no object is stored; the revision changes only if the content changed. |
| SCN-203 | 052.1–2 | A document with twenty images has been read many times, and one anchor references it | Storage cleanup runs | Only objects referenced by the anchor or by an active operation remain. |
| SCN-204 | 050.4, 050.8 | Scans of two projects commit at the same time | Both finish | The published catalog contains both changes, and each notice carries a generation that a refetch returns. |
| SCN-205 | 054.1 | A send returns `OutcomeUnknown` | The interface retries with the same submission identity but edited text | The retry is rejected; querying the receipt shows whether the original text was posted; no text is posted twice. |
| SCN-206 | 054.6 | The run targeted by a steering submission has ended | The submission is processed | When the request allowed a new turn, the receipt says a new turn started; otherwise a typed refusal returns and the draft is kept. |
| SCN-207 | 072.2 | A release build linked against SQLite without a required compile option | The app starts | It refuses to open storage and names the missing option. |
| SCN-208 | 051.5 | A data directory created by a build from before the baseline | The app starts and the user chooses Start fresh | The old directory is renamed to a dated archive beside it, untouched; a new baseline store is created; nothing is deleted. |
| SCN-209 | 049.7 | The app is killed after creating a proposal's staging directory and before writing a stage file | The app restarts | Recovery recognises the journaled step, removes the app-owned staging directory and releases the reservation; no permanent diagnostic remains. |
| SCN-210 | 054.4 | The provider executable and configuration are unchanged | The user asks twice in a row | Provider discovery and compatibility checks run once, with the same integration settings as the turns. |
| SCN-211 | 071.1–3, 071.5 | The renderer has been moved to the shared location | The native suites run | Documents, assets, citations and overlays behave as before, and limits come from the generated protocol definition. |
| SCN-212 | 071.4 | The parity ledger is reviewed before SPEC-004 interface work | A reviewer samples entries | Every implemented SPEC-001 and README behavior has a row with native baseline evidence; unfinished behavior is marked unfinished. |
| SCN-213 | 047.5 | A process rewrites a file in a watched specification every 100 ms | One minute passes | The catalog and open document refresh at least once per maximum wait. |
| SCN-214 | 049.4 | One stored agent run record cannot be recovered | The app starts | The app opens; the affected discussion shows a blocker; other discussions work. |
| SCN-215 | 047.3 | A specification has more discussions than one page | The user sorts and filters discussions | Ordering, unread state and filters are correct across pages, and the interface uses the core cursor. |
| SCN-216 | 047.4 | Fetch fails because the network is unreachable | The error reaches the interface | It is presented as a network error, not as a conflict or as recovery required. |
| SCN-245 | 054.7 | A specification in Sequential sessions mode with one running job, and a chat whose earlier editing request is still waiting (*added 2026-10-05*) | The user sends a new editing request from that chat | The receipt says the request replaced the waiting admission at the same queue position; nothing is posted twice and no turn starts until the head settles. |
| SCN-246 | 050.4, 050.10 | The Activity inspector is open while a queue advances (*added 2026-10-05*) | A job settles and the next one starts | The interface updates from change notices without fixed-interval polling, and opening or reading Activity starts no dispatch. |
| SCN-247 | 051.5 | A data directory created by an upstream build with schema 10 that holds queued editing jobs (*added 2026-10-05*) | The baseline core starts | It refuses the store unmodified and offers Start fresh; nothing is upgraded, dispatched or deleted. |
| SCN-248 | 054.5 | A specification queue has one running and two queued editing jobs (*added 2026-10-05*) | The user quits | The app lists the running and queued work and asks first. After confirmation the queue is paused, not cancelled, and after restart it stays paused until the user resumes it. |
| SCN-249 | 054.7 | A mode change from Parallel sessions to Single worker is pending because a run is still active (*added 2026-10-05*) | The user starts editing in a new chat | The submission is refused with a typed "mode change pending" reason and the draft is kept. |

## Open questions after upstream changes, 2026-10-05

| ID | Question | Safest interpretation used until answered |
|---|---|---|
| Q1 | Upstream uses SPEC-004, SPEC-005 and SPEC-006 for editing coordination, macOS interface alignment and session context. The local SPEC-004 (Tauri) and SPEC-006 (Claude Code) clash with them, and the planned LAN specification was called SPEC-005. Which side is renumbered? | Nothing is renamed. Upstream specifications are cited with their folder names. |
| Q2 | Does F2 (no backward compatibility) still hold now that schema 10 stores contain editing queues and worker contexts? | F2 stands. The baseline takes schema number 11 and refuses schemas 7–10 with Start fresh. |
| Q3 | Upstream continued the Electron plan (`.specs/electron-windows-linux/`, task E1A-01 authorized, baseline capture scripts), which was deleted locally on 2026-10-04 and superseded by SPEC-004 D1. Are the upstream Electron files retired when the branches are merged? | The local deletion stands. Upstream's Electron parity worklist is treated as input to the parity ledger only. |
| Q4 | SPEC-004 D3 calls the native app maintenance-only, but upstream keeps adding native features. Does D3 stand, and is there a cut-off for native feature work? | Native features delivered before the parity baseline are baseline rows; later ones are added under SPEC-004 REQ-046.5. |
| Q5 | Do Sequential sessions, Single worker (Fresh, Compact) and reconciliation turns belong in the first Claude Code delivery (SPEC-006 E4)? | Yes, as SPEC-006 REQ-067.8–11, with Compact unavailable until its proof passes. |

## Out of scope

- Windows and Linux file identity, file access, durability, processes, containment and Git (SPEC-004).
- The Tauri application, distribution, signing and the dependency gate (SPEC-004).
- Agent containment policy changes (SPEC-004 REQ-053); the native app receives them through SPEC-004.
- Migrating, backing up or importing state from before the baseline (F2).
- Native-only findings tracked in the analysis (A-09, C-12, C-13, T-05, P-11), unless an increment touches the same code.

## Findings disposition

The [design](design.md) lists, per increment, the analysis findings and review items it closes.

### Authorized native integration clarification — 2026-10-06

SPEC-004's originating-session and startup Activity behavior, included in the user's local branch and explicitly authorized for integration, supersedes SCN-248's retained startup pause. Retained eligible queues start only after explicit application setup; existing error and ownership holds remain. F2 and SCN-247 continue to refuse schemas below the common baseline (11) unmodified. Baseline schema 11 upgrades transactionally to 12 to add the nullable session Stop/Continue deadline; rollback preserves its version and existing records on failure. Schema 12 opens directly; versions above 12 refuse unmodified. See the integration decisions in design.md and the focused migration and scheduling tests.

The pre-common local session-controls schema also numbered 11 is not a common baseline. Its absence of the common run-version/submission-receipt contracts and object-layout marker must refuse unmodified with Start fresh. A recorded common layout missing baseline contracts must report recovery-required without upgrading it.
