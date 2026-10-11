# SPEC-008 analysis — current architecture and findings register

Status: **Investigation record, 2026-10-04; corrected the same day after the [independent review](../REVIEW-SPEC-004-SPEC-006.md) (REV-29, REV-30).** Read-only review of commit `8f4b50b` (branch `codex/v1`). No code was built, tested or run. Each finding is labeled **Confirmed** (verified by reading the cited code), **Likely** (strongly indicated by the code) or **Needs proof** (depends on runtime, OS or third-party behavior). Line numbers refer to that commit.

## Upstream changes after this analysis (2026-10-05)

`origin/codex/v1` gained commits `ec906b1`–`a8f2823` (editing modes, queues and workers). They change files that many findings cite: `core/lib.rs`, `core/agent.rs`, `core/agent/{capture,output,continuity,persistence,runner,prompt_protocol}.rs`, `core/review.rs` and `core/review/*`, `core/storage.rs`, `core/storage_maintenance.rs`, `ffi/lib.rs`, `ffi/agent.rs`, and on the Swift side `mac/App/WorkbenchViewModel.swift`, `mac/Features/Agent/AgentPresentation.swift`, `mac/Features/Conversations/ConversationSession.swift` and others. **Line numbers in findings that cite these files must be re-verified against the merged code before tasks are written.** Findings are not otherwise invalidated: none of the upstream changes removes the lock, polling, recovery or portability problems recorded below.

New findings from the upstream changes. Code facts were read in the upstream snapshot; references are to `a8f2823`.

| ID | Finding | Evidence | Disposition |
|---|---|---|---|
| U-01 | Activity state is observed by fixed 1 s polling of `editingQueueRevision`, and the open popover refreshes fully every 1 s. | `mac/Features/Agent/EditingActivity.swift:130-151`, `:258-274` | SPEC-007 REQ-050.4, `EditingChanged` notice (design §3.4) |
| U-02 | Editing-queue rules are worked out in Swift: queue position, blocker states, Run now eligibility, the reorder dependency mirror, composer send gating and worker model precedence. | `EditingActivity.swift:63-77, 218, 595, 812-845`; `ConversationSession.swift` (`providerSelection`, `composerSendUnavailableReason`) | SPEC-007 REQ-047.1, design §6 |
| U-03 | When dispatch fails, the dispatcher pauses the queue through a write whose error is discarded (`let _ =`). If that write fails, the queue stops without a visible reason. | `core/agent/scheduling/dispatch.rs:63-75` | SPEC-007 design §3.2 (reported as a blocker) |
| U-04 | Per-specification queue dispatch, activation, recovery and cleanup depend on `RunLease` (`flock`, `O_NOFOLLOW`, mode `0600`), which is Unix-only. | `core/agent/ownership.rs`; `core/agent/scheduling/dispatch.rs:55-62` | SPEC-008 REQ-073.6, design §4.6 |
| U-05 | A new storage-maintenance test runs `/bin/sh` with `ulimit -n 128`. | `core/storage_maintenance/tests.rs` | SPEC-008 REQ-060.4 (gate the test per OS or rewrite it portably) |
| U-06 | The native relaunch helper starts `/bin/sh` with a wait loop and `open -n`; no UI caller was found besides tests. | `mac/App/ApplicationRestart.swift` | Tracked (native-only) |
| U-07 | Upstream documents disagree about mode switching. SPEC-001's "Agent coordination extension" says mode changes activate on app restart, and its `editing-coordination.md` evidence report says schema 9. SPEC-002-agent-editing-coordination R1 and the code switch without restart at schema 10. | `.specs/SPEC-001-local-macos-workbench/requirements.md`, `evidence/reports/editing-coordination.md` (upstream) | Tracked; for the owners of those specifications. Parity rows follow the code and SPEC-002-agent-editing-coordination. |

## Method

Eight read-only reviews traced complete flows rather than isolated files:

1. Architecture and portability audits: Rust core, UniFFI adapter and Swift responsibilities, renderer/build/test/history.
2. Source safety: discovery → catalog → read → anchors → proposal acceptance → journal recovery; specification creation; storage maintenance.
3. Agents: provider discovery → admission → capture → runner → transport → output → publication → stop/quit; questions, steering, skills, refinement.
4. Persistence and performance: schema, queries, transactions, lock scope, polling and unnecessary work.
5. Interface layer: FFI dispatcher, Swift state machines, renderer security.
6. Repository, build, supply chain, tests and dead code.

Paths below are relative to the repository root. `core/` means `crates/peer-spec-core/src/`, `ffi/` means `crates/peer-spec-ffi/src/` and `mac/` means `macOS/PeerSpecApp/`.

## Current architecture

| Layer | Size | Notes |
|---|---|---|
| Rust core | ≈20k production lines (30k with tests) | Synchronous, thread-based. `Workbench { state: Arc<Mutex<State>> }` owns the single SQLite connection (`core/lib.rs:28-38`). About 95% is platform-neutral by syntax, but source safety depends on three Darwin-specific primitives: persistent identity, descriptor-relative no-follow opens and atomic name exchange. |
| UniFFI adapter | 3.4k | 104 async methods, 58 records, no callback interfaces. Contains behavior: a 2-worker/16-slot fail-fast executor, scan supersession and error mapping (`ffi/lib.rs:20-209, 450-486`). |
| Swift app | 16.5k + 7.2k custom test drivers | ≈31% layout, ≈31% state machines, ≈33% platform integration (≈3k of it positions native controls over WebKit geometry), ≈5% domain rules. Polls agent runs every 300 ms (`mac/Features/Agent/AgentPresentation.swift:383-406`). File watching is FSEvents in Swift (`mac/App/ProjectWatchSet.swift`). |
| Renderer | 2.1k JS/CSS + vendored Mermaid/DOMPurify/highlight.js | Markdown is parsed in Rust (`core/reader.rs:239`); JS sanitizes, highlights, renders Mermaid and reports geometry through nine `webkit.messageHandlers`. |
| Build | 1.8k shell/Python | macOS arm64 only, offline, pinned, ad-hoc signing, no CI, no updater. |

Platform coupling is concentrated in about twenty core files; the full list is in the portability findings (X-series) below.

## End-to-end flow traces

**Reading a document.** `read_document` takes the global state lock (`core/lib.rs:244`) and keeps it through `reader::render_with_cancellation`. That call re-walks the whole specification inventory (`core/reader.rs:255`), reads and hashes the document, retains it as an object with two fsyncs (`:270`), and then reads, hashes and retains every referenced image, once per reference (`:408-433`). Every other core call, including the agent runner's per-iteration checks, waits behind it. Selecting text re-runs the full render (`core/reader/selection.rs:49`). A file-system event in Swift triggers discovery and then this full render only to compare a revision (`mac/App/WorkbenchViewModel.swift:1200-1244`).

**Accepting a proposal.** `apply` commits a reservation and journal (`core/review/source_changes.rs:118-148`), stages files and re-reads targets. A target changed by an editor in that window returns a conflict before any swap (`:209`). The journal does not record which swaps happened, so restart recovery cannot distinguish "nothing changed" from "partially applied" and keeps the reservation forever (`:463-481`). No API releases it, and the reservation blocks later proposals, project removal, discussion deletion and branch operations.

**Asking an agent.** Swift posts the message, re-reads the conversation version, calls `configure_agent` — which starts Codex to rediscover models and rewrites global `settings.toml` (`core/agent.rs:112-127`) — and then `begin_agent_action`, which reads the model from that global file (`:235-237`). The runner launches Codex up to four more times for discovery, schema and sandbox proof (`core/agent/runner.rs:116-155`). During the turn the worker takes the global lock on every loop iteration and rewrites the full run snapshot every 200 ms with a full fsync (`core/agent/runner/session.rs:153-164`, `:213-219`, `:446-464`). Swift polls two calls every 300 ms per run and stops polling forever on the first error.

**Switching a branch.** `switch_repository_branch` holds the global lock and an IMMEDIATE write transaction while running several Git processes and `git switch` (`core/repository.rs:148-222`). The shared 30-second limit SIGKILLs the process group (`core/repository/process.rs:12, 144-154`), which can leave Git lock files behind. `git status` runs automatically on project selection with only hooks and fsmonitor disabled (`:97-102`), so repository-configured filters and helpers can run.

## Findings register

Severity: **Critical** (blocks the port or corrupts/loses data), **High** (frequent user-visible failure, security exposure or permanent blockage), **Medium**, **Low**. Disposition: **SPEC-008** with the covering requirement, or **Tracked** for a separate change.

**Disposition after the SPEC-007 split (2026-10-04).** REQ-047, 049, 050, 051, 052 and 054 moved to [SPEC-007](../SPEC-007-core-foundations/requirements.md) with their IDs. A disposition below that names one of those requirements is delivered by SPEC-007. A disposition that names a moved and a kept requirement (for example REQ-048/049) is split: the platform part stays in SPEC-008 and the platform-independent part is SPEC-007. The SPEC-007 design maps each finding to its increment.

### Highest-impact findings

| Rank | ID | Summary | Severity | Disposition |
|---|---|---|---|---|
| 1 | C-01 | Global state lock and write transactions held across file, render, Git and provider work | Critical | SPEC-008 REQ-050 |
| 2 | X-01…X-12 | Core does not compile or behave correctly on Windows/Linux (identity, file access, exchange, processes, policy) | Critical | SPEC-008 REQ-048/053 |
| 3 | R-01 | Permanent source reservation after a pre-swap failure or partial swap | High | SPEC-008 REQ-049 |
| 4 | R-02 | Unrecoverable creation journals block creation and project removal | High | SPEC-008 REQ-049 |
| 5 | S-01 | Agents read all user files while network-enabled integrations are on by default | High | SPEC-008 REQ-053 |
| 6 | R-07 | Retry after a failed send posts an older revision and can post twice | High | SPEC-008 REQ-054 |
| 7 | C-02 | Two fail-fast workers shared by slow external work and all reads | High | SPEC-008 REQ-050 |
| 8 | S-02 | Citation click can execute a repository file through the default handler | Medium (High on Windows) | SPEC-008 REQ-056 |
| 9 | R-10 | Git fetch/switch/worktree add SIGKILLed after 30 s | High | SPEC-008 REQ-055 |
| 10 | B-01/B-08 | CRLF checkouts break the build; no CI | High | SPEC-008 REQ-060 |

### Architecture and responsibility

| ID | Severity | Where | Problem and impact | Recommended fix | Disposition |
|---|---|---|---|---|---|
| A-01 | High | `mac/Features/Projects/CatalogOrdering.swift:21-67`; `mac/App/ProjectWatchSet.swift:117-197`; `mac/Features/Conversations/ConversationSession.swift:537-545, 557-809, 1076-1082`; actor strings at `ConversationSession.swift:209,229,350-351`, `ConversationTranscript.swift:343,353`; page size 50 at `ConversationFind.swift:116`, `ConversationWorkspace.swift:178,196,254`, `ProposalReviewSession.swift:56`; proposal rules `ProposalReviewSession.swift:109-199`, `ProposalFlowContent.swift:20-91`; `SkillMentionProjection.swift:11`; unread rule in five files; worktree membership by `root + "/"` (`RepositoryWorkspace.swift:71-74,199,248-249`); slug grammar in Rust, Swift and JS | Domain rules duplicated in Swift. A second UI would copy them and drift; the path-prefix rule is wrong on Windows. Confirmed. | Core operations returning ordered/filtered views, typed actors, cursors, `is_unread`, editable-message and proposal presentation data; one skill-mention codec; core worktree membership | SPEC-008 REQ-047 |
| A-02 | Medium | `ffi/lib.rs:20-162, 165-209, 450-486`; `ffi/refinement.rs:75-86`; `ffi/conversations.rs:519-523` | Adapter owns executor, scan supersession, refinement lane and error mapping; Debug formatting (`DuplicateMatch { occurrences: 2 }`) is a wire contract shown to users. Confirmed. | Move execution, cancellation and supersession into a core service layer; typed `UnattachedReason` | SPEC-008 REQ-047/050 |
| A-03 | Medium-High | `mac/Features/Conversations/ConversationSession.swift:768-774` → `ffi/agent.rs:339-348` → `core/agent.rs:112-127, 235-237` | A run's model and integrations are delivered by rewriting Peer Spec's own data-directory `settings.toml` (`core/agent/persistence.rs:93-110`), not Codex's global config; concurrent discussions can swap models; each Ask relaunches discovery; unsaved settings persist as a side effect. Confirmed (race Likely). *Corrected after review.* | Pass model, effort and integrations with each turn; freeze in admission; settings hold defaults | SPEC-008 REQ-054 |
| A-04 | Medium-High | `mac/Features/Agent/AgentPresentation.swift:383-406`; `ConversationSession.swift:282-306` | No push notifications; polling (2 calls/300 ms per run, steering 500 ms) stops on an error and restarts only on the next load or begin-action (`ConversationSession.swift:265, 299`), leaving runs shown as Running and questions unseen until then. Confirmed. *Corrected after review: not permanent.* | Core change feed with sequence numbers and resynchronization | SPEC-008 REQ-050 |
| A-05 | Medium | `ffi/lib.rs:165-209`; `core/cancellation.rs`; `core/repository/process.rs:83-86` | No Cancelled or NotAdmitted category; Git network failures reported as Conflict; Swift shows `localizedDescription` at ≈20 sites. Confirmed (Swift display Likely). | Stable error taxonomy; classify Git errors; Swift uses one presenter | SPEC-008 REQ-047 (Swift presenter: Mac session) |
| A-06 | Medium (High for port) | `core/files.rs:286-290`; `core/reader.rs:215-237`; `core/creation.rs:47,81,271`; `core/catalog.rs:91-96, 252, 269-271`; `core/anchors.rs:509` | Relative paths built two ways and compared as strings; prefix SQL `"{path}/"`; on Windows links, images and nested-spec detection break; case/normalization differences drop links. Confirmed. | `SpecPath` newtype with `/` separator and validated components; component-wise checks | SPEC-008 REQ-048 |
| A-07 | Medium | `core/review.rs:463, 503-515`; `core/review/persistence.rs:51-60`; `core/anchors.rs:227-244` | Proposal digests hash the serde shape of Rust structs; anchors use struct equality (`core/anchors.rs:227-244`) rather than a digest, with the same shape coupling; adding a field or identity variant invalidates stored proposals and anchors. Confirmed. *Corrected after review.* | Versioned explicit canonical encoding; keep verifying v1 records | SPEC-008 REQ-049 |
| A-08 | Low | `ffi/conversations.rs:280,339,425,545,658,694`; `mac/Features/Conversations/ConversationWorkspace.swift:81-86`; `ffi/agent.rs:180,190` | Six exports unused by the app; dead stop functions; `is_secret` always false. Confirmed. | Remove or document while designing the shared command surface | SPEC-008 REQ-047 |
| A-09 | Low | `mac/App/NativeValidationCapture.swift`; `RenderedDocumentView.swift:1131-1181` | Test capture code ships in release and writes files to command-line paths. Confirmed. | `#if DEBUG` or a test host | Tracked (Mac session) |
| A-10 | Low-Medium | `core/agent/runner.rs:229-231`; `core/agent/continuity.rs:238-264, 270` | Continuity records integration digests and reads up to 128 provider-reported files with app privileges, but never compares them. Confirmed. | Enforce the integration digest on resume; delete the unused file reads | SPEC-008 REQ-053 |
| A-11 | Low | `core/repository.rs:270-407`; `core/repository/deletion.rs:24-106` | Ten-parameter worktree creation; repeated guard blocks. Confirmed. | Extract a shared checkout guard | Tracked |

### Concurrency

| ID | Severity | Where | Problem and impact | Recommended fix | Disposition |
|---|---|---|---|---|---|
| C-01 | Critical | `core/lib.rs:244-254, 395-415`; `core/reader.rs:255-433`; `core/storage_maintenance.rs:102-136`; `core/repository.rs:148-222, 285-400`; `core/agent.rs:175-286`; `core/agent/output.rs:303-462`; `core/agent/steering.rs:66-141`; `core/review.rs:135-146, 371-398` | One mutex and IMMEDIATE transactions span walks, reads, hashing, rendering, image I/O, fsync, Git, deletion and capture freezing. Any slow call stalls every UI request and every agent run. Confirmed (duration needs measurement). | Split state: immutable catalog snapshot, short writer sections, prepare-outside/commit-inside with revalidation | SPEC-008 REQ-050 |
| C-02 | High | `ffi/lib.rs:20-21, 39-61, 133-156` | 2 workers and a 16-slot fail-fast queue shared by discovery, skills, Git, stop (which joins threads) and fast reads; a full queue fails writes, stop and answers with `Limit`. Confirmed (frequency needs measurement). | Separate lanes; bounded back-pressure; reserved stop/cancel lane; typed NotAdmitted | SPEC-008 REQ-050 |
| C-03 | Medium | `ffi/lib.rs:46-56, 83-99, 135-148` | A panic in a job kills the worker, never wakes the awaiting caller and may poison core state; two panics leave zero workers and every later call fails with `Limit`. Confirmed (sharpened after review). | `catch_unwind`, always wake, keep or respawn worker | SPEC-008 REQ-050 |
| C-04 | Medium | `ffi/lib.rs:102-106`; `ffi/storage.rs:72`; `ffi/references.rs:24`; Swift `Task.cancel()` sites | Swift cancellation does not reach Rust except for scans and refinement; comments promise otherwise; Git cannot be cancelled. Likely. | Operation-ID cancellation registry in core | SPEC-008 REQ-050 |
| C-05 | Medium-Low | `ffi/lib.rs:450-486, 606-618`; `core/projects.rs:184-208` | A background refresh can cancel a committed root save, which then reports failure; finished tokens never removed. Confirmed (race needs proof). | Separate mutation and scan keys; remove on completion; report committed results as success | SPEC-008 REQ-050 |
| C-06 | Medium | `core/agent/runner/session.rs:29-52, 213-219, 446-464`; `core/agent/runner.rs:321-334` | Runner takes the global lock ≥20 times per second per run for cancellation and steering checks. Confirmed. | In-memory cancellation token first; durable flag at ≈1 s; steering via the run's command channel | SPEC-008 REQ-050 |
| C-07 | High | `core/agent/runner/session.rs:29-52, 135, 347, 508`; `core/agent/transport/process.rs:76` | Deadlines are checked before queued provider frames are drained, so lock contention produces false 30-second acknowledgement failures. Likely. | Drain received frames before evaluating deadlines | SPEC-008 REQ-050 |
| C-08 | Medium-High | `core/agent/transport/process.rs:159-194`; `core/agent.rs:54-64`; `core/agent/skill_steering.rs:73-80`; `core/repository/process.rs:20-23, 156-161` | Teardown closes stdin, waits 2 s, SIGKILLs the group, then waits for reader EOF with no deadline; escaped descendants keep pipes open and block stop and quit; group signalled after reap. Confirmed (hang Needs proof). | Graceful signal, bounded reader joins, signal only unreaped groups; Job Objects (Windows), PDEATHSIG/pidfd (Linux) | SPEC-008 REQ-053 |
| C-09 | Medium | `core/agent/runner.rs:262-281`; `core/agent/continuity.rs:53-66` | Stop or timeout during `thread/start`/`resume` leaves a continuity fence that blocks the next Ask's context. Confirmed. | Clear the fence for setup requests; keep it for unacknowledged `turn/start` | SPEC-008 REQ-054 |
| C-10 | Medium | `mac/Features/Conversations/ConversationSession.swift:565-575, 621-679` | Frozen steer target survives failures. The core refuses steering a finished run with `Conflict` (`core/agent/steering.rs:85-88`), so the user sees a posted comment with no turn and a cleared composer. Confirmed. *Corrected after review.* | Core submit-and-act command revalidates the target | SPEC-008 REQ-054 |
| C-11 | Medium | `mac/App/PeerSpecApp.swift:55-103` | Quit stops agents before the user decides; ignores in-flight Git/project mutations; silently cancels during preference saves. Confirmed. | Core shutdown preparation reporting in-flight work; ask first | SPEC-008 REQ-054 (delegate: Mac session) |
| C-12 | Low | `ConversationSession.swift:436`; `AgentPresentation.swift:321-343`; `WorkbenchViewModel.swift:1252,1259,1369-1370,1079`; `CatalogOrdering.swift:25-26` | Untracked tasks, missing generation checks, uniqueness traps. Confirmed, except that the generation guard at `WorkbenchViewModel.swift:1079` exists; the weak guard is at `:1085`. *Corrected after review.* | Track tasks, guard generations | Tracked (Mac session) |
| C-13 | Low | `WorkbenchViewModel.swift:399`; `core/preferences.rs:84` | Preference writes dropped while another is saving; manual order fails above 100 projects. Confirmed. | Last-write-wins coalescing; raise or document limit | Tracked |
| C-14 | Medium | `core/review/source_changes.rs:427-443`; `core/review/staging.rs:132-240`; `core/storage.rs` | No data-directory ownership lock; a second instance's startup recovery can settle a live instance's operation. Needs proof. | Exclusive data-directory lock | SPEC-008 REQ-051 |
| C-15 | Low-Medium | `core/lib.rs:93-98`; `core/conversations.rs:369,446`; `core/storage.rs:76-82` | Multi-statement writes in autocommit; DEFERRED read-modify-write; no explicit busy timeout, although rusqlite installs a default 5 s timeout, so cross-process writers do not fail immediately. Confirmed. *Corrected after review.* | One writer invariant, IMMEDIATE for read-modify-write, explicit busy timeout | SPEC-008 REQ-050 |
| C-16 | Low | `core/review/relocation.rs:14`; `core/source_diff.rs:7,46`; `core/anchors/relocation.rs:10`; `core/anchors/edited.rs:12` | Wall-clock budgets decide results; preview and accept can compute different blocks under load. Confirmed. | Operation-count budgets or bind computed blocks into the acceptance digest | Tracked |

### Performance

| ID | Severity | Where | Problem and impact | Recommended fix | Disposition |
|---|---|---|---|---|---|
| P-01 | High | `mac/App/ProjectWatchSet.swift:90-102`; `mac/App/WorkbenchViewModel.swift:1200-1244, 1444-1450, 1469-1487` | Each file event runs discovery and a full render or 20 MiB asset read only to compare a revision; standalone events spawn unbounded tasks and alert storms. Confirmed. | Core watcher with coalescing and a cheap `document_revision` | SPEC-008 REQ-050 |
| P-02 | Medium-High | `core/lib.rs:216, 351, 400`; `core/reader.rs:255`; `core/discussions.rs:261`; `ConversationWorkspace.swift:286-290` | Full inventory walk on every read, asset and anchor; anchors refreshed one by one. Confirmed. | Single-path membership check or generation-keyed inventory cache; batch anchor reads | SPEC-008 REQ-050 |
| P-03 | High (image-heavy specs) | `core/lib.rs:411-415`; `core/storage.rs:303-304, 364-377`; `core/reader.rs:408-433` | Images read up to three times and hashed twice per request; repeated references re-read. Confirmed. | Hash once; size check for existing objects; memoize per render; cap bytes | SPEC-008 REQ-050 |
| P-04 | Medium-High | `core/reader/selection.rs:49`; `core/discussions.rs:149` | Mapping a selection re-renders the whole document; starting a discussion reads it again. Confirmed. | Map against cached spans per revision | SPEC-008 REQ-050 |
| P-05 | Medium | `core/conversations.rs:956-968` | Messages rendered to HTML on every read under the lock. Confirmed. | Cache per immutable message version or render outside the lock | SPEC-008 REQ-050 |
| P-06 | Medium (High on Windows) | `core/agent/runner/session.rs:153-172, 926-929`; `core/agent/persistence.rs:182-185`; `core/agent/output.rs:244-275` | Whole run snapshot (≤256 KiB) rewritten every 200 ms with fsync under the lock; preview re-decoded per delta (quadratic). Confirmed (cost Needs measurement). | Live run state in memory; persist at transitions and ≤1 s; incremental preview | SPEC-008 REQ-050 |
| P-07 | Medium | `core/agent/questions.rs:306-322`; `core/agent.rs:348-356` | Polled snapshots carry full text; question drafts N+1; run lists up to ≈25 MiB. Confirmed. | Light versioned run status; strip text from lists | SPEC-008 REQ-050 |
| P-08 | Medium | `core/agent/runner.rs:116-183`; `core/agent/skills.rs:513-518`; `core/agent/refinement/provider.rs:28-72` | 4–7 Codex launches per turn; refinement duplicates and has drifted from the runner's checks. Confirmed. | Cache discovery/schema/proof by executable identity and config digest; one session-opening function | SPEC-008 REQ-054 |
| P-09 | Low-Medium | `core/lib.rs:74-79, 452-466`; `core/catalog.rs:23-51` | Whole catalog cloned and rebuilt per call and mutation. Needs measurement. | `Arc` snapshots; precomputed folded keys | SPEC-008 REQ-050 |
| P-10 | Medium | `core/review/persistence.rs:162-191` | Proposal detail/preview recomputed per call. Confirmed. | Cache by proposal, status and operation revision | Tracked |
| P-11 | Medium | `mac/Features/Conversations/ConversationTranscript.swift:26, 383-410` | One WKWebView per message, each loading 8.2 MB Mermaid. Confirmed. | Single transcript DOM; lazy Mermaid (Tauri design adopts this) | Tracked (native); SPEC-008 REQ-056 for the Tauri app |
| P-12 | Medium | `core/lib.rs:41-66`; `mac/App/WorkbenchViewModel.swift:385-388, 1122-1129` | Startup serializes recovery and races discovery for the two workers. Confirmed. | Defer non-critical recovery; external-work lane for discovery | SPEC-008 REQ-050 |
| P-13 | Low | `core/agent/transport/process.rs:19, 76` | 32 MiB frames × 64-slot queue may hold GiBs if the worker stalls. Confirmed. | Byte-bounded queue | Tracked |
| P-14 | Low-Medium | `core/catalog.rs:15-22, 111-119`; `core/storage.rs:207-210` | Quadratic first-discovery counting, linear finds, folding per comparison. Needs measurement. | Count once per scan; maps; cached keys | Tracked |
| P-15 | Low-Medium | `core/conversations.rs:422-429`; `ConversationSession.swift:497-505` | 200 ms autosave is an fsync under the lock. Confirmed. | Lock fix (C-01) plus longer durable interval | Tracked |

### Database and storage

| ID | Severity | Where | Problem and impact | Recommended fix | Disposition |
|---|---|---|---|---|---|
| D-01 | High | `core/storage.rs:291-336`; `core/reader.rs:270, 432`; `core/review/preview.rs:61-62,130`; `core/review/source_changes.rs:544-557`; `core/storage_maintenance.rs:108-109, 221, 344`; `core/files.rs:183-187` | Reads retain objects; nothing is ever garbage-collected; a flat `objects/` above 10,000 entries makes storage measurement and cleanup fail permanently; failed installs leave `.stage-*` files. Confirmed. | Side-effect-free reads; reference-based GC; sharded store; unbounded streaming listing for app-owned folders | SPEC-008 REQ-052 |
| D-02 | High at scale | `core/agent/persistence.rs:207`; `core/agent.rs:176, 362, 390`; `core/conversations/deletion.rs:317` | Active runs found by `json_extract` over every run snapshot on each Ask, Stop and startup. Confirmed. | Status column with partial index (schema 9) | SPEC-008 REQ-052 |
| D-03 | Medium-High | `core/conversations/deletion.rs:121, 332, 348` | Deletion scope found by `json_each` over every admission, twice per delete. Confirmed. | `admission_discussions` junction table (schema 9) | SPEC-008 REQ-052 |
| D-04 | Medium-High | `core/agent.rs:276-284, 525-528`; `core/agent/capture.rs:178-195, 300-331, 447, 554`; `core/agent/review_comments.rs:165-201` | Each run stores full transcript copies (≤8 MiB + 8 MiB) in SQLite and again on disk. Confirmed. | Reference immutable message versions by digest; retention policy | Tracked |
| D-05 | Medium | `core/conversations.rs:28-35, 329-346`; `core/conversations/deletion.rs:143-151`; `core/review.rs:274`; `core/review/staging.rs:115` | `drafts` and `source_operations` lack indexes (`draft_versions` is indexed by its primary key); N+1 draft listing with a window function per page. Confirmed. *Corrected after review.* | Indexes and one join query (schema 9) | SPEC-008 REQ-052 |
| D-06 | Medium-High | `core/review.rs:58-132, 273-281, 624-651`; `core/review/persistence.rs:35-89` | Proposal listing is N+1 and re-verifies digests on every load. Confirmed. | Summary columns; verify on accept/detail | SPEC-008 REQ-052 |
| D-07 | Medium | `core/storage.rs:76-82` | WAL never truncated; incremental vacuum never run; no size limit. Confirmed. | `journal_size_limit`, idle/shutdown checkpoint, maintenance vacuum | SPEC-008 REQ-052 |
| D-08 | Medium | `core/storage.rs:59-75, 98-134` | No backup before upgrade, no integrity check; newer or older schemas told to delete the data directory. Confirmed. | Backup, ordered migrations, `quick_check`, distinct newer-version refusal | SPEC-008 REQ-051 |
| D-09 | Medium | `core/conversations.rs:422-429`; `core/conversations/drafts.rs:200-209` | Draft versions grow without bound only for drafts that are never posted or cleared; posting prunes them (`core/conversations/drafts.rs:200-209`). Confirmed. *Corrected after review.* | Prune unsubmitted versions in `save_draft` | Tracked |
| D-10 | Low | `core/conversations.rs:898-920`; `core/review/staging.rs:114-118` | Startup repair and cleanup scans every launch. Confirmed. | Run once per schema; status columns | Tracked |
| D-11 | Medium (Linux) | `core/storage.rs:56`; `core/agent/persistence.rs:102`; `core/agent/capture.rs:314, 634-643` | Data directory and database created with default permissions; `settings.toml` 0666; read-only capture files would block cleanup on Windows. Confirmed. | Owner-only directory and files; Windows owner-only ACL; clear read-only before delete | SPEC-008 REQ-051 |
| D-12 | Low | `core/agent/persistence.rs:105-166` | Hand-written TOML subset parser. Confirmed. | Use a TOML parser through the dependency gate | Tracked |

### Reliability

| ID | Severity | Where | Problem and impact | Recommended fix | Disposition |
|---|---|---|---|---|---|
| R-01 | High | `core/review/source_changes.rs:118-161, 209-213, 463-481, 509-514`; `core/review.rs:267-283`; tests assert the state at `core/review/tests.rs:317-361` | Pre-swap conflict or partial multi-file swap leaves a permanent reservation with no release API; blocks proposals, project removal, discussion deletion and branch operations. Auto-apply makes the race likely. The journal records per-file stage identity but no swap flag, and any error inside recovery observation also keeps the reservation. Confirmed (sharpened after review). | Journal per-file swap state; settle "no swap" as failed; explicit resolve command; expose recovery | SPEC-008 REQ-049 |
| R-02 | High | `core/creation.rs:129-220, 296-306, 351-397` | Creation journals stuck in `preparing` or `ready` block creation and project removal; absolute paths break after a move; a stray `.DS_Store` fails recovery; on non-macOS the journal is written before the platform refusal; recovery returns on the first bad row, so later journals in the same project are never examined. Confirmed (sharpened after review). | Capability check before journaling; relative paths; abandon/discard recovery; tolerate OS metadata files | SPEC-008 REQ-049 |
| R-03 | Medium | `core/files.rs:175-179, 280-284`; `core/projects.rs:23-31` | One unopenable or non-UTF-8 entry fails the whole specification; one error aborts standalone refresh. Confirmed. | Classify without opening; per-entry warnings | SPEC-008 REQ-048 |
| R-04 | Medium | `core/lib.rs:43`; `core/review/source_changes.rs:433-437`; `core/review/staging.rs:124-127` | One bad record during recovery aborts `Workbench::new`; the app cannot start. Confirmed. | Per-operation isolation with visible blockers | SPEC-008 REQ-049 |
| R-05 | Medium | `core/review/source_changes.rs:154-155, 586-598`; `core/review.rs:578-583`; `core/agent/output.rs:453-461` | Evidence retention copies the whole specification, can mask the primary error, and an expected user edit during auto-apply marks a completed run failed. Confirmed. | Retain affected files only; append retention failures; classify as pending review | SPEC-008 REQ-049 |
| R-06 | Medium-Low | `core/catalog.rs:81-121` | Unavailable specification rows block nested registration forever and feed R-02. Confirmed. | Exclude unavailable or identity-mismatched rows; "forget specification" action | Tracked |
| R-07 | High | `mac/Features/Conversations/ConversationSession.swift:127, 965-984`; `core/conversations.rs:463-535` | Retry after a failed send reuses the old submission revision: stale text posted, edited text left in the composer and posted again; the agent acts on the stale message. Confirmed. | Core submit-and-act: reject behind-head revisions or post current draft | SPEC-008 REQ-054 |
| R-08 | Low-Medium | `mac/Features/Conversations/ConversationWorkspace.swift:206-228` | Summaries load only the first page per scope; with >50 discussions, ordering, unread and filters are wrong. Confirmed. | Core filter/sort/unread query with cursors | SPEC-008 REQ-047 |
| R-09 | Low | `core/repository/process.rs:148-150`; `core/repository.rs:129` | Fetch timeout reported as "checkout interrupted" and RecoveryRequired. Confirmed. | Operation kind in the error | SPEC-008 REQ-055 |
| R-10 | High | `core/repository/process.rs:12, 20-23, 144-154`; `core/repository.rs:120-130, 214, 396`; `core/repository/deletion.rs:80-85` | One 30 s limit with SIGKILL for fetch, switch and worktree add; leaves `index.lock`; kills credential-manager sign-in. Core cancellation exists (`core/repository/process.rs:144` polls the token; `ffi/repository.rs:265` cancels on drop); what is missing is a UI control and progress. Confirmed (lock leftovers Needs proof). *Corrected after review.* | Per-operation limits; progress; user cancel; graceful stop; stale-lock detection | SPEC-008 REQ-055 |
| R-11 | Low | `core/repository.rs:53-54, 300-307, 387-395` | Worktree created by ref name, not the previewed commit. Confirmed. | Pass the verified commit | Tracked |
| R-12 | Low-Medium | `core/repository/deletion.rs:80-85, 100-104, 158-171` | `git worktree remove` deletes ignored files created after the check; partial removal leaves specs available. Confirmed. | Lock worktree, recheck, re-inspect on failure | Tracked |
| R-13 | Medium (Linux) | `core/repository.rs:618, 632-642` | Requires Git ≥ 2.36 without checking; older Git fails opaquely. Confirmed. | Version probe with clear message | SPEC-008 REQ-055 |
| R-14 | Low | `core/lib.rs:158-160` | Creation-preview cache cleared wholesale at 64 entries. Confirmed. | Key by project/root/folder | Tracked |
| R-15 | Low | `core/files.rs:301-309`; `core/review/source_changes.rs:14-41` | Size limits count non-document files. Plain reading of a specification with a large video is unaffected; inventory, capture and conflict retention fail (`core/review/source_changes.rs:19-24`, `core/agent/capture.rs:300-331`). Confirmed. *Corrected after review.* | Count supported kinds only | Tracked |
| R-16 | Low | `core/agent.rs:223, 413-423`; `core/agent/runner/session.rs:222-228, 290-294` | Misattributed stop errors; interrupt sent then terminated at once; lost join results; queued answers after provider resolution. Confirmed. | Small fixes in the runner | Tracked |

### Security

| ID | Severity | Where | Problem and impact | Recommended fix | Disposition |
|---|---|---|---|---|---|
| S-01 | High | `core/agent/policy.rs:186-192, 343-376, 434-453`; `core/agent/types.rs:25-33`; `mac/Features/Agent/AgentPresentation.swift:30-32`; `core/agent/continuity.rs:15` | Agents may read every user-readable file; MCP, plugins and web search are on by default, run outside the command sandbox with network and no approval; the probe tests only shell commands. Prompt injection can exfiltrate credentials or act externally. Confirmed (exploitability Needs proof). | D5 policy: deny list, integrations off by default, per-run record, probe all properties | SPEC-008 REQ-053 |
| S-02 | Medium (High on Windows) | `core/references.rs:59-215`; `mac/Features/Reader/ExternalEditor.swift:7-44`; `mac/App/WorkbenchViewModel.swift:1072-1099` | A citation to a repository file opens it with the system default handler; `.command`, `.terminal` (macOS) and `.bat`, `.ps1`, `.hta`, `.url` (Windows) execute. Confirmed. | Editor-only opening; reveal-only for executable/launcher types decided in core | SPEC-008 REQ-056 |
| S-03 | Medium | `core/repository/process.rs:97-118`; `mac/App/WorkbenchViewModel.swift:502` → `RepositoryWorkspace.swift:76-79` → `core/repository.rs:685-696` | Passive `git status` can run repository-configured filters, includes and helpers; SSH askpass prompts can appear. Confirmed (filter execution Needs proof). | In-process read-only inspection (gitoxide); hardened CLI for explicit mutations | SPEC-008 REQ-055 |
| S-04 | High (port) | `core/reader.rs:74-76, 437, 483`; `Renderer/index.html:6`; `Renderer/renderer.js:5-6, 99`; `mac/Features/Reader/RenderedDocumentView.swift:554-559` | Renderer contract tied to WKWebView schemes, CSP and bridge; WebView2 serves custom schemes as `http(s)://<scheme>.localhost`. Confirmed. | Scheme-neutral references, host shim, versioned bridge | SPEC-008 REQ-056 |
| S-05 | Low (was Low-Medium) | `Renderer/renderer.js:7, 63-111, 188-191`; `Renderer/index.html:6` | Mermaid 11.17.2 runs front-matter `config` through its directive sanitiser and scopes CSS under the diagram id, so the risk is limited; rejecting front-matter config remains defence in depth. *Corrected and downgraded after review.* | Reject front-matter config; strip or scope SVG styles | SPEC-008 REQ-056 |
| S-06 | Low | `Renderer/renderer.js:89-101, 455-483, 869` | DOMPurify allows `data-*` and `class` used to recognize owned elements, but no author path reaches DOMPurify unescaped (`core/reader.rs:20, 309-311`); defence in depth only. *Corrected after review.* | Attribute allowlist; forbid owned attributes | SPEC-008 REQ-056 |
| S-07 | Low | `core/agent/policy.rs:398`; `core/agent/skills.rs:439-450` | Skill read-root check always passes because roots include `/`. Confirmed. | Restrict to known skill roots | SPEC-008 REQ-053 |
| S-08 | Low | `core/agent/transport.rs:52`; `core/agent/diagnostics.rs:30` | Debug traces written into provider-writable scratch. Confirmed. | Write to the run root | Tracked |
| S-09 | Medium (port) | `core/agent/transport/process.rs:41-54`; `core/agent/policy.rs:60-89, 338-346` | On Windows a PATH `codex` is an npm `.cmd` shim; launching it would route arguments through `cmd.exe`. Today `-c` values are passed as argv (`core/agent/transport/process.rs:52-53`) and the crate cannot compile on Windows (unconditional Unix imports), so the scenario is moot until the port. This machine has `codex.cmd` from npm. Likely. *Corrected after review.* | Resolve and launch the native executable only | SPEC-008 REQ-053 |
| S-10 | Low-Medium | `Renderer/renderer.js:10, 132, 431, 433, 637, 872`; `ReaderInlineFlow.swift:239, 275, 301`; `RenderedDocumentView.swift:598, 663-666, 725` | Limits duplicated between JS and Swift with different values; rejected slot batches disappear silently. Confirmed. | One versioned protocol definition; report rejection | SPEC-008 REQ-056 |

### Portability (catalogued 2026-10-04)

| ID | Severity | Where | Problem | Recommended fix | Disposition |
|---|---|---|---|---|---|
| X-01 | Critical | `core/files/identity.rs` (whole file); consumers `core/storage.rs:175`, `core/creation.rs:255,391`, `core/lib.rs:320` | `macos-v1` identity via Apple-only `fgetattrlist`; does not compile on Linux or Windows. | Versioned `windows-v1` and `linux-v1` formats with admission rules | SPEC-008 REQ-048 |
| X-02 | Critical | `core/files.rs:8-9, 28-191, 282-418` | Descriptor-relative no-follow layer uses `openat`, `fdopendir`, `O_NOFOLLOW`, mtime extensions. | Unix keeps `openat`; Windows uses handle-relative `NtCreateFile` with reparse-point rejection | SPEC-008 REQ-048 |
| X-03 | Critical | `core/review/source_changes.rs:355-391` | Atomic name exchange has no Windows equivalent. Linux `RENAME_EXCHANGE` is already implemented (`:376-386`). *Corrected after review.* | Shared journaled application protocol with a Windows two-rename step | SPEC-008 REQ-048/049 |
| X-04 | High | `core/creation.rs:95-219`; `core/review/staging.rs:17-37, 250-266` | `mkdirat`, `unlinkat`, `RENAME_EXCL`. | Linux `renameat2(RENAME_NOREPLACE)`; Windows no-replace rename by handle | SPEC-008 REQ-048 |
| X-05 | High | `core/storage.rs:322, 334`; `core/storage/settings.rs:34`; directory fsync at >10 sites | Directory fsync and hard-link install fail on Windows; every `install_object` and settings save would fail. Likely. | Platform durability: no directory fsync on Windows; write-through no-replace rename | SPEC-008 REQ-048 |
| X-06 | High | `core/agent/ownership.rs:24-34`; `core/storage_maintenance.rs:56-85` | `flock` leases. | std `File::lock`/`try_lock` | SPEC-008 REQ-050 |
| X-07 | High | `core/agent/transport/process.rs:7, 51-70, 176`; `core/agent/prompt_protocol.rs:52, 72`; `core/repository/process.rs:5, 21, 109` | Process groups, `SIGCHLD` mask, `kill(-pgid)`. | Job Objects on Windows; process groups plus PDEATHSIG on Linux | SPEC-008 REQ-053 |
| X-08 | High | `core/agent/policy.rs:42-137, 148-235, 310-417, 457-486` | `verify_binary` rejects non-macOS; Perl probe and `/private/tmp`; root `/`; `HOME` only; macOS discovery paths; mode-bit executability. | Per-OS discovery and probe helper; policy roots per OS; `USERPROFILE`/home API | SPEC-008 REQ-053 |
| X-09 | Medium | `core/repository/process.rs:95, 99` | `/usr/bin/git`, `core.hooksPath=/dev/null`. | Resolve Git per OS; empty hooks directory | SPEC-008 REQ-055 |
| X-10 | Medium | `core/files.rs:66` and every `canonicalize` (`core/agent.rs:83,116`, `core/agent/skills.rs:266,443,797`, `core/agent/capture.rs:315`, `core/repository.rs:321-369`) | Windows `\\?\` verbatim paths will not equal paths reported by Codex or Git. | One normalization strategy before persistence and comparison | SPEC-008 REQ-048/055 |
| X-11 | Medium | Mode bits: `core/review/source_changes.rs:182,203`, `core/storage/settings.rs:26`, `core/agent/capture.rs:314,638`, `core/agent/skills.rs:544,776`, `core/agent/diagnostics.rs:34`, `core/agent/runner.rs:90`; errno: `core/catalog.rs:226`, `core/projects/root_completion.rs:55`, `core/storage_maintenance.rs:314,349` | Unix permissions and errno constants; skill digests include the executable bit. | ACLs/defaults on Windows; `io::ErrorKind` classification; OS-neutral skill digest | SPEC-008 REQ-048/053 |
| X-12 | Medium | `core/files.rs:192` (`skipped` lists macOS names); `core/projects/root_completion.rs:17-24` (splits on `/`) | macOS-only metadata names; `/`-only user input splitting. | OS metadata lists; accept both separators in input | SPEC-008 REQ-048 |

### Build and supply chain

| ID | Severity | Where | Problem and impact | Recommended fix | Disposition |
|---|---|---|---|---|---|
| B-01 | High | `.gitattributes` (only `vendor/**`) | With `core.autocrlf=true` scripts, `Cargo.lock` and sources check out with CRLF; bash and shebangs fail; the notices file's lock hash (`scripts/prepare-rust-licenses.py:146-148`) rejects the lock; `cargo --locked` itself is unaffected, so High holds only for autocrlf checkouts. Confirmed on this checkout. | `* text=auto eol=lf` and renormalize | SPEC-008 REQ-060 |
| B-02 | Medium-High | `scripts/build-app.sh:50-53`; `scripts/test-core.sh:36-39`; `Cargo.toml` (`bundled`) | Reviewed SQLite selected only by script environment; any other build path silently links SQLite 3.53.2 without hardening flags. Confirmed. | Runtime source-ID/options assertion; build driver sets inputs for every path | SPEC-008 REQ-060 |
| B-03 | High | `scripts/prepare-sqlite.sh:19-21`; `scripts/compile-sqlite.sh:31,56,85,103,116`; `scripts/build-cache.py:8,24`; `scripts/build-native-test.py`; `rust-toolchain.toml`; `scripts/test-core.sh:53` | macOS-only toolchain (`xcrun`, `-arch arm64`, `fcntl`, `openssl`, `nm -gU`, `rg`, `python3`). Confirmed. | Cross-platform build driver; target-parameterized | SPEC-008 REQ-060 |
| B-04 | Medium | `vendor/renderer/manifest.json:3`; `scripts/prepare-renderer.sh:26-46` | Vendored renderer bundles cannot be regenerated (source in `/private/tmp`); hashes duplicated; Mermaid's bundled dependencies likely missing from notices. Confirmed (notices Likely). | Committed lockfile and bundling recipe; generated notices | SPEC-008 REQ-056/059 |
| B-05 | Low-Medium | `vendor/build-metadata/production-build.md:36,49`; `scripts/prepare-rust-licenses.py:244`; `scripts/generate-rust-notices.py:176-189` | Inventory drift (118 vs 120 packages); fallback licences bootstrapped from the previous notices; duplicated script logic. Confirmed. | Generated counts; vendored SPDX texts; one module | SPEC-008 REQ-059 |
| B-06 | Medium | `scripts/build-app.sh:48`; `scripts/prepare-rust-licenses.py:45-60` | Licence gate needs an extracted Cargo source cache, including Windows-only crates; fails on clean CI. Likely. | Read licences from `.crate` archives or `cargo vendor` | SPEC-008 REQ-059 |
| B-07 | Low | `scripts/build-app.sh:55, 61, 211-223`; `Cargo.toml` `rust-version` | Host paths in binaries; fmt after the full build; hard-coded manifest values; 1.98.0 vs 1.98.1. Confirmed. | Path remapping, early fmt/clippy, generated manifest | Tracked |
| B-08 | High | Repository root | No CI of any kind. Confirmed. | GitHub Actions matrix (REQ-060) | SPEC-008 REQ-060 |

### Tests

| ID | Severity | Where | Problem and impact | Recommended fix | Disposition |
|---|---|---|---|---|---|
| T-01 | High | `core/repository/tests.rs`; `core/review/tests.rs`; `core/creation.rs`; `ffi/lib.rs:765-793` | `core/review/tests.rs:261-270` injects SQLite failures, but there are no failure-injection tests for Git interruption or timeouts, SIGKILL, provider crashes, creation journals, pre-swap conflicts, bad recovery records, >10k objects, provider teardown, stop during setup or failed-send retry; FFI has one test. Confirmed. *Corrected after review.* | Failure-injection hooks and scenario tests (REQ-060) | SPEC-008 REQ-060 |
| T-02 | Medium | `core/repository/tests.rs:419-443`; `RepositoryWorkflowDriver.swift:213-220`; `tests/agent_runs.rs:709`; `core/agent/policy.rs:788` | Tests inherit host Git environment and global config. Confirmed. | Isolated Git test environment helper | SPEC-008 REQ-060 |
| T-03 | Medium | `scripts/test-core.sh:43-44`; thread-local hooks `core/review/staging.rs:269`, `core/review/source_changes.rs:532`, `core/agent/capture.rs:646` | Serial execution hides global state; thread-local fault hooks silently do not fire on worker threads. Likely. | Hooks that assert they fired; parallel-safe groups | SPEC-008 REQ-060 |
| T-04 | High (port) | Shebang fakes and host binaries in `core/agent/continuity_tests.rs:15,389`, `session_protocol_tests.rs:62,228`, `skill_steering.rs:99`, `transport.rs:309`, `policy.rs:189,910`, `transport/process.rs:224,267` | `/usr/bin/python3`, `/opt/homebrew/bin/python3`, Perl, `/bin/sleep`, `mkfifo`. Confirmed. | Portable Rust fake provider binary | SPEC-008 REQ-060 |
| T-05 | Low-Medium | `macOS/PeerSpecAppTests` (100 time-based waits, 108 with run-until and `asyncAfter`; fixed sleeps as negative assertions; corrected after review) | Flaky on loaded machines; false passes. Confirmed. | Condition waits, injectable clocks | Tracked (Mac session) |
| T-06 | Medium | `Renderer/*.js` | No standalone renderer tests; only exercised through native drivers. Confirmed. | Engine-level renderer tests shared by both apps | SPEC-008 REQ-056/060 |

### Flow-trace findings (added from the independent review, 2026-10-04)

The [independent review](../REVIEW-SPEC-004-SPEC-006.md) traced flows end to end and found these defects that the register missed. Line numbers refer to commit `8f4b50b`.

| ID | Severity | Where | Problem and impact | Recommended fix | Disposition |
|---|---|---|---|---|---|
| F-01 | Medium | `core/storage.rs:141`; `core/agent/persistence.rs:216-222` | Startup is fail-stop on agent recovery too: lease and discard errors abort `Workbench::new`. R-04 cited only the review path. Confirmed. | Per-run isolation with visible blockers | SPEC-007 REQ-049.4 |
| F-02 | High | `core/agent/policy.rs:188-191` | The probe requires reads outside the repository and `/private/tmp` to succeed, so any read hardening is reported as a failed proof and makes the provider unavailable. Confirmed. | Inverted probe: denied reads must fail | SPEC-008 REQ-053.1 |
| F-03 | Medium | `core/agent/policy.rs:245-260` | `discover()` runs Codex with base overrides only; user-disabled MCP, plugins and skills apply to turn processes only. Confirmed. | Discovery uses the turn's integration settings | SPEC-007 REQ-054.4; SPEC-008 REQ-053.3 |
| F-04 | Medium | `core/agent.rs:54-64` | `AgentRuntime::drop` ignores a poisoned mutex and detaches live provider workers that keep writing to the store. Confirmed. | Recover the guard; bounded join of live workers | SPEC-007 REQ-050.5 |
| F-05 | Medium | `core/agent/transport.rs:112-121` | A cross-instance stop is not observed during provider setup phases, so it can lag up to seven 30 s timeouts. Confirmed. | Check the durable stop flag during setup | SPEC-007 REQ-054.3 |
| F-06 | Medium | `core/agent/transport/process.rs:166-176`; `core/repository/process.rs:156-161` | `kill(-pgid)` is sent after the leader was reaped, a PID-reuse hazard that the safety comments deny. Confirmed. | Signal only unreaped groups; pidfd on Linux; Job Objects on Windows | SPEC-008 REQ-053.6, REQ-055.3 |
| F-07 | Low-Medium | `core/agent/continuity.rs:238-264` | Provider-named absolute paths are hashed without `O_NOFOLLOW` and the result is never compared. Confirmed. | Delete the reads (A-10) | SPEC-008 REQ-053 |
| F-08 | Medium | `core/review/staging.rs:29` then `:36`; `core/review/source_changes.rs:187` then `:207` | Staging directories and stage files are created before their identity is journaled, leaving an orphaned directory or a perpetual cleanup diagnostic after a crash. Confirmed. | Journal an intent row before each step | SPEC-007 REQ-049.7 |
| F-09 | High | `core/review/source_changes.rs:463-481` | Recovery never completes or reverts a mixed state even though stage and before identities are journaled. Confirmed. | Complete, Revert and Abandon actions | SPEC-007 REQ-049.2 |
| F-10 | Low-Medium | `core/review.rs:578-583` | The accept path discards the preview error and reports a generic conflict. Confirmed. | Append to the diagnostic | SPEC-007 REQ-049.6 |
| F-11 | Low-Medium | `mac/Features/Conversations/ConversationSession.swift:977, 863` | Posting resets the transcript to page 1, hiding the new message above 50 messages. Confirmed. | Keep the newest page visible; core cursors | SPEC-007 REQ-047.3 (adoption) |
| F-12 | Low-Medium | `mac/App/WorkbenchViewModel.swift:1473-1480` | Standalone-specification refresh has no generation guard, so an older scan can overwrite a newer snapshot. Confirmed. | Core watch set with generation fencing | SPEC-007 REQ-047.1 |
| F-13 | Medium | `mac/Features/Conversations/ConversationSession.swift:304-306, 324` | A steering poll error leaves the composer disabled. Confirmed. | Change feed replaces polling | SPEC-007 REQ-050.4 |
| F-14 | Medium | `mac/App/ProjectWatchSet.swift:91-92` | The 300 ms watcher debounce has no maximum wait, so a steady writer starves refresh. Confirmed. | Maximum wait in the core watch set | SPEC-007 REQ-047.5 |
| F-15 | Low | `core/reader.rs:146-170`; `mac/App/WorkbenchViewModel.swift:57-62`; `Renderer/renderer.js:1370` | Slug grammar differs three ways: byte versus code-point limits and mark handling. Confirmed. | One grammar in Rust with scalar-value limits | SPEC-007 REQ-047.6 |

The review's crash-window trace of today's accept flow is design input for SPEC-007 §4.2. After the journal commit and before the first swap, recovery settles Failed but never cleans an un-journaled staging directory. After the first of two swaps, recovery produces a permanent reservation and copies the whole specification as evidence. After all swaps but before finalize, recovery completes correctly unless the user removed `.peer-spec/`.

## Second-provider research (input to SPEC-010)

Research for SPEC-010 found constraints that affect SPEC-008's provider seam:

- Claude Code is driven as a CLI subprocess with newline-delimited JSON.
- Anthropic's documented terms allow third-party products to run the unmodified Claude Code binary under its Commercial Terms, with each end user signing in with their own credentials; products must not offer their own claude.ai login or route subscription credentials.
- Claude Code's OS sandbox covers shell commands only, and only on macOS and Linux. Its file tools are governed by its permission rules on every OS.

**Corrected after the review (REV-30):** the absence of a Windows OS sandbox is specific to Claude Code. Codex documents native Windows sandbox modes, so the first D5 revision's generalisation to every provider was wrong. D5's second revision replaces it with the per-provider enforcement matrix (REQ-053.8). The details are in SPEC-010.

## Open proofs carried into design

Numbered as in the [design](design.md) increment 0 where they apply.

1. **P1** — Whether Codex enforces deny rules inside broad reads on macOS and Linux, including temporary directories. First exit gate; failure selects D5b (design §5.4).
2. **P2** — Whether a Codex Windows sandbox mode enforces the selected policy (design §5.4).
3. **P3** — The `linux-v1` identity matrix: ext4 on plain, LUKS and LVM; remount, reboot, inode reuse, bind mounts; btrfs subvolumes; xfs (design §4.2).
4. **P4** — Windows application steps: crash safety, POSIX-semantics renames, sharing violations (design §4.5, ADR-003).
5. **P5** — Renderer CSP and sandbox behavior, IME and accessibility per engine (design §7.3, ADR-001 fallback).
6. **P6** — Cloud placeholders open without hydration on Windows and macOS (design §4.3).
7. **P7** — Git neutralisation of repository-configured programs (design §6). It replaces the deferred gitoxide parity proof.
8. **P8** — Provider executable resolution per OS (design §5.5).
9. Lock-hold durations, queue waits, WAL fsync cost on NTFS and object growth rates: SPEC-007 measures them on macOS (REQ-072.4), and SPEC-008 repeats the measurement on Windows and Linux.

## Independent review disposition (2026-10-04)

The user decided these questions on 2026-10-04 (review §5): the structure (SPEC-007 split), Q1 and Q3 (per-provider matrix), Q2 (pre-approved scoped-read fallback), Q4–Q6 (as recommended), Q8 (all three targets released together), Q9 (system-runtime class), and Q10 (no backward compatibility, which makes the backup question moot). The user deferred Q7, which became defaults F4, G1 and G3.

| Item | Disposition | Where |
|---|---|---|
| REV-1 | Per-provider, per-property enforcement matrix; Codex Windows sandbox proof P2 | SPEC-008 D5, REQ-053.4/.8, design §5.2–5.4, ADR-004; SPEC-010 E3 |
| REV-2 | Inverted probe; P1 first gate; D5b fallback pre-approved | SPEC-008 D5b, REQ-053.1–2, design §5.3–5.4, SCN-223 |
| REV-3 | Claude Code matrix: shell OS-sandboxed on macOS and Linux only, file tools provider-enforced everywhere | SPEC-010 E3, REQ-066.2 |
| REV-4 | Curated per-version model allowlist; model confirmed from `system/init` | SPEC-010 REQ-065.1, SCN-188 |
| REV-5 | End-and-resume through structured output as the guaranteed path; control protocol behind feature detection as an opt-in proof | SPEC-010 REQ-067.4 |
| REV-6 | Invocation contract plus `system/init` verification; unexpected hooks, MCP or plugins refuse the turn | SPEC-010 REQ-066.3, REQ-069.2, SCN-239–240 |
| REV-7 | Explicit `--permission-mode` on every invocation; telemetry side effects recorded | SPEC-010 REQ-066.5, REQ-068.1, analysis |
| REV-8 | Renderer relocation and parity baseline moved before Tauri work; ledger designed | SPEC-007 REQ-071, design §7–8 |
| REV-9 | Snapshot rebuilt from committed state inside the writer; lock order; post-commit notices; read pool | SPEC-007 REQ-050.4/.8, design §3.1–3.4 |
| REV-10 | Numeric budgets; transparent `NotAdmitted` retry; SCN-162 revised | SPEC-007 REQ-050.2/.9, SCN-162 |
| REV-11 | No migration (user decision); object layout marker | SPEC-007 F2, ADR-002, design §2 |
| REV-12 | Every step journaled including staging creation; Windows POSIX-semantics renames and sharing-violation outcome; no full-specification copy | SPEC-007 REQ-049.6–7; SPEC-008 REQ-048.8, design §4.5 |
| REV-13 | Licence gate scoped to shipped components; system-runtime class | SPEC-008 D11, REQ-059.2, ADR-005 |
| REV-14 | Hardened Git CLI with driver neutralisation and proof P7; gitoxide deferred (G1) | SPEC-008 REQ-055, design §6 |
| REV-15 | The native app adopts the baseline store in the same increment | SPEC-007 F3, design §10 |
| REV-16 | Claude steering is interrupt-then-queue when supported, otherwise queued | SPEC-010 E4, REQ-067.3 |
| REV-17 | Legal position recorded; auth pass-through; no `--bare` | SPEC-010 E1, REQ-064.3/.5, analysis |
| REV-18 | Scratch as the working directory; `Edit` rules; `dontAsk` | SPEC-010 analysis, REQ-067.1 |
| REV-19 | Minimum version, `claude auth status`, resolved-binary identity | SPEC-010 REQ-063.2, REQ-069.1 |
| REV-20 | Signed artifacts plus a TLS manifest from a pinned origin | SPEC-013 REQ-058.3 and design (moved from SPEC-008 on 2026-10-06, D40) |
| REV-21 | Explicit origins, `font-src`, per-engine proof P5 | SPEC-008 REQ-056.1, design §7.3 |
| REV-22 | `FS_IOC_GETFSUUID` with fallback; subvolume component; proof matrix; read-only refusal | SPEC-008 REQ-048.2, design §4.2 |
| REV-23 | No-recall opens, re-check at read, per-entry and image presentation | SPEC-008 REQ-048.5, design §4.3, SCN-219–220 |
| REV-24 | Content digest, receipt query, typed `StartedNewTurn` | SPEC-007 REQ-054.1/.6, design §5.2 |
| REV-25 | Refusal limited to detectable cases; backup moot under F2 | SPEC-007 REQ-051.3/.5 |
| REV-26 | Network claim limited to the application; provider and web-engine traffic disclosed | SPEC-008 REQ-058.5 |
| REV-27 | REQ column on every scenario; scenarios added for the gaps | SPEC-008 SCN-217–238; SPEC-007 SCN-198–216 |
| REV-28 | `.deb` primary; AppImage FUSE 2 dependency documented (G3) | SPEC-008 REQ-058.1, SCN-237 |
| REV-29 | Register entries corrected (marked *corrected after review*) | This analysis |
| REV-30 | Second-provider paragraph corrected | This analysis |
| REV-31 | README, TRACEABILITY and SPEC-003 design and tasks updated | Those files |
| REV-32 | The long-poll waits on the feed, not a lane | SPEC-007 REQ-050.4, design §3.4 |
| REV-33 | Native executables only, from known locations; shims never parsed | SPEC-008 REQ-053.5, design §5.5 |
| REV-34 | Transcript retention and why persistence stays on | SPEC-010 REQ-068.2 |
| REV-35 | Branding rule cited | SPEC-010 analysis |
| REV-36 | SCN-185 placed in order | SPEC-008 scenarios |
