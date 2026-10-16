# Requirements Document: Specification editing coordination

Status: **Implemented (2026-10-03 to 2026-10-06).** Editing modes, durable queues, Single worker, clean merge and reconciliation live in the Rust core (`agent/scheduling/`) and the native macOS app. The Tauri desktop app (SPEC-008) offers a subset: it has no queue reordering, Run now, prerequisite choice, Single worker settings or live updates ([docs/features/agent-and-proposals.md](../../docs/features/agent-and-proposals.md)). Parts are amended by [SPEC-016](../SPEC-016-agent-workspace/requirements.md) (a person's follow-up no longer rejects a pending proposal; captured source becomes the workspace base) and [SPEC-020](../SPEC-020-agent-conversation-model/requirements.md). Live-model effectiveness is not claimed. [Evidence](evidence/README.md).

## Introduction

Independent agents can propose changes against the same old specification. This change adds opt-in ordered editing, a specification-owned worker, conservative automatic merge and one-turn overlap reconciliation. Each specification remains independent, so a user can work on several specifications concurrently.

The user authorized all four increments on 2026-10-03 and requested this dedicated planning set after implementation. These requirements consolidate the selected behavior from the authorized [SPEC-001 extension](../SPEC-001-local-macos-workbench/requirements.md). They introduce no new implementation scope. [Evidence](evidence/README.md) distinguishes verified behavior from untested live-model outcomes.

## Glossary

- **Editing job**: One immutable admission with frozen origin, instruction, approval and execution choices. New ordered admissions share one waiting position per originating chat; later explicit submissions retain superseded history.
- **Sequential**: Ordered editing jobs that retain each originating chat's personal agent context.
- **Single worker**: Ordered editing jobs using a specification-owned provider context separate from personal Ask chats.
- **Settlement**: The verified source outcome and outstanding review/recovery decisions, distinct from provider completion.
- **Prerequisite**: An explicitly required earlier job's saved source result in the same specification.
- **Reconciliation**: One replacement proposal against current source, linked to the original overlapping proposal.

## Requirements

### Requirement 1: Independent per-specification execution modes

**User Story:** As an author, I want each specification to choose its editing mode, so that unrelated specifications can progress independently.

#### Acceptance Criteria

1. WHEN the user configures agent execution, THE app SHALL offer one Agent mode selector for the open specification; THE UI SHALL NOT offer a second Default agent mode selector. Existing persisted selections SHALL remain compatible.
2. WHEN the user selects Parallel, Sequential or Single worker, THE core SHALL save the selection and activate it without restart when the specification has no unfinished editing work. WHILE queued, running, review or source recovery work remains, THE core SHALL retain its existing mode until that work settles and report the pending selection.
3. WHEN a mode change is pending, THE core SHALL refuse the first editing admission for a new chat explicitly while allowing updates to an already waiting chat under its effective mode, immediate discussion turns and completion of existing work. WHEN the app restarts, THE app SHALL activate eligible retained queues automatically, clear legacy manual/startup/shutdown pauses and preserve error holds and unresolved review; captured source generations SHALL continue to fence stale application.
4. WHILE different specifications have eligible work, THE core SHALL allow independent progress within the shared four-provider capacity; one specification's review SHALL NOT reserve capacity for unrelated specifications.

### Requirement 2: Durable bounded submission

**User Story:** As an author, I want a retained submission receipt, so that waiting work survives restart without changing its intent.

#### Acceptance Criteria

1. WHEN an editing job is acknowledged, THE core SHALL retain its exact instruction, originating chat/message versions, selected refinement, model/reasoning, approval, conflict policy and permitted scope.
2. WHEN the same admission identity is retried, THE core SHALL return its original job or refuse mismatched input without duplicating execution.
3. IF admission would exceed 100 unsettled jobs or 8 MiB of retained input in one specification, THEN THE core SHALL refuse before acknowledging the new job.
4. WHILE a job is waiting or awaiting review, THE job SHALL retain its input independently of disposable provider scratch without holding a provider reservation or database transaction.

### Requirement 3: Ordering, settlement and explicit recovery

**User Story:** As an author, I want subsequent edits based on saved results, so that provider completion cannot hide unfinished review.

#### Acceptance Criteria

1. WHEN an ordered job dispatches, THE core SHALL capture fresh verified specification source after its predecessor settles and recheck current specification/project/origin availability.
2. WHILE a predecessor awaits review, partial acceptance, clarification or source recovery, THE core SHALL hold strict successors; rejection SHALL retain already accepted source rather than mark the whole request Applied.
3. IF a predecessor fails or is rejected, THEN THE queue SHALL pause; explicit continuation SHALL release only work whose declared prerequisites are fulfilled. No changes SHALL NOT fulfill a required saved-source result. Confirmed cancellation SHALL automatically release eligible independent work, while retaining cancellation history and leaving its saved-result prerequisites unfulfilled. Error holds and the session Stop grace period SHALL remain authoritative.
4. WHEN waiting jobs are reordered, revised or removed, THE core SHALL compare displayed versions, reject prerequisite inversion and retain superseded input/history; a replacement SHALL preserve logical prerequisite links.
5. WHEN startup activates retained work or the user resumes after an error, THE core SHALL dispatch only eligible waiting jobs and SHALL NOT replay an uncertain provider delivery merely because an owner was quiet or time elapsed.

### Requirement 4: Explicit worker delegation

**User Story:** As an author, I want to control what my specification worker receives, so that private discussion history is not implicitly delegated.

#### Acceptance Criteria

1. WHEN the user explicitly chooses Submit work in Single worker, THE app SHALL acknowledge an editing job from that exact submitted instruction rather than steer a personal Ask turn.
2. WHEN the user switches Ask to Agent or opens a worker view, THE app SHALL NOT submit discussion context, summarize the discussion, post another message or start work. Explicit submission SHALL authorize bounded originating-chat context in new ordered admissions.
3. WHEN the user invokes Copy into worker draft on a posted input, THE app SHALL copy that input into an editable draft and require explicit submission; empty worker input SHALL NOT resume an older selected comment.
4. WHEN a new ordered session dispatches, THE core SHALL include its latest bounded originating-chat context, including comments and personal Ask replies, while retaining fresh source, explicitly selected refinement, attribution and source/job receipts. Single worker SHALL exclude unrelated discussion exports and retain a separate provider binding. Older immutable admissions SHALL retain their original frozen scope until explicitly updated.
5. WHILE the worker has a job, THE originating chat SHALL retain its draft and show the same job's receipt; personal Ask SHALL retain its separate context and remain available in Single worker and Comment SHALL start no provider.

6. WHEN Single worker is selected, THE composer SHALL offer Comment, Ask and Submit work. Submit work SHALL send the exact nonempty draft directly as an editing request through the primary Send button or Enter, with optional Refine before submission. Ask SHALL remain a personal answer action. Parallel and Sequential SHALL retain Comment, Ask and Agent. No preparation/review/send handoff buttons SHALL be required; historical prepared handoffs SHALL remain readable. A pending mode switch SHALL block a new chat’s first editing request before posting while permitting updates to existing waiting chats, and a failed admission SHALL retain its captured identity and instruction for retry.
7. WHEN a discussion has editing history, THE composer SHALL show only Show activity in its job receipt, without a persistent historical status label. Source outcomes and retained diagnostics SHALL remain inspectable in Activity.

### Requirement 5: Bounded worker context

**User Story:** As an author, I want controlled context reuse, so that long editing sessions retain verified outcomes without growing indefinitely.

#### Acceptance Criteria

1. WHEN compatible worker work continues, THE core SHALL reuse only that specification's provider context and retain up to 20 recent attributable job/source receipts alongside current source.
2. WHEN configuration changes, 20 jobs settle in that context, a selected inactivity interval elapses or fresh context is requested, THE core SHALL rotate the worker context while retaining durable job/source history.
3. WHEN the user selects Fresh or Compact, THE app SHALL apply the command to the next explicit worker submission and SHALL NOT start a provider immediately.
4. IF explicit compaction is unsupported, rejected, interrupted or uncertain, THEN THE core SHALL refuse to submit the editing turn, retain the actual context outcome/fence and require explicit recovery or fresh context where necessary.

### Requirement 6: Independent approval and clean automatic merge

**User Story:** As an author, I want independent changes to merge without losing intervening edits, so that automatic approval can safely handle conservative text changes.

#### Acceptance Criteria

1. WHEN an editing request is submitted, THE core SHALL capture conflict handling separately from source approval; Review changed targets and explicit review SHALL remain defaults.
2. WHEN a captured merge opt-in permits unambiguous independent changes, THE core SHALL apply current-to-merged bytes and retain the original base-to-proposed evidence and source journal.
3. WHEN the entire eligible requested effect is verified already present, THE core SHALL record Already satisfied without creating a redundant source revision.
4. IF correspondence overlaps, is ambiguous, exceeds existing bounds or current authority/bytes change, THEN THE core SHALL refuse guessed application; source preparation SHALL retry at most once before journalling and SHALL NOT replay a journalled operation.

### Requirement 7: One-turn overlap reconciliation

**User Story:** As an author, I want a bounded reconciliation attempt for overlap, so that compatible effects can be preserved without granting a model authority over disputed requirements.

#### Acceptance Criteria

1. WHEN captured reconciliation policy permits a bounded correspondence conflict, THE core SHALL allow at most one linked child turn with a fresh current-source capture, original instruction/base/proposal and source-operation evidence.
2. WHILE reconciling, THE provider SHALL retain the same scratch-only write boundary; a replacement SHALL name the predecessor and remain within its original affected files.
3. WHEN a replacement reports Compatible, THE core SHALL permit automatic application only with captured source approval and reconciliation permission and successful final source validation.
4. IF the result reports NeedsClarification or InsufficientEvidence, or the attempt fails, THEN THE app SHALL retain the decision/explanation and proposals for explicit review or revision without silently selecting requirement precedence.
5. IF authority, identity, encoding, resource bounds or source recovery block application, THEN THE core SHALL NOT invoke reconciliation to bypass that blocker or disclose another chat's private instructions.

### Requirement 8: Source ownership, cancellation and state compatibility

**User Story:** As an author, I want source history and recovery retained, so that cancellation and upgrades cannot invent successful application.

#### Acceptance Criteria

1. WHEN source application acquires authority, THE core SHALL revalidate current root/file identity, bytes, captured generation, availability and cancellation using the existing journalled source boundary.
2. IF cancellation wins before durable source authority, THEN THE core SHALL prevent automatic application; if journalling has begun, THE core SHALL settle or recover and report the actual saved result.
3. WHILE a live cooperating instance owns a queue/provider OS lease, THE core SHALL NOT infer takeover permission from elapsed time; source checks SHALL still detect external writers and instances with different data directories.
4. WHEN schema 7/8/9 state opens in the new build, THE core SHALL upgrade transactionally to schema 10, including adding the missing dispatcher fairness column in older schema 9 databases while retaining discussions, admissions, captures, owner tokens and source journals; failed migration SHALL roll back and older binaries SHALL refuse upgraded state.

### Requirement 9: Native inspectable controls

**User Story:** As an author, I want visible instructions and outcomes, so that I can review, stop or revise the correct specification job.

#### Acceptance Criteria

1. WHEN the user opens Activity, THE native inspector SHALL show current/pending Agent mode, queue position, dated history newest first, exact submitted instruction, origin, model/reasoning, source outcome and required decisions for that specification. Mode selection SHALL be available only in Settings → Agent edits, with labels Parallel, Sequential and Single worker. Activity SHALL use a concise execution description without a persistent mode explanation. Its configuration SHALL overlay history in a native popover below the settings icon. Worker context/model/reasoning controls SHALL follow the selected mode and appear only for Single worker, including while the previous mode finishes. Inactivity controls SHALL be hidden when each job uses fresh context. Legacy activity whose deleted discussion removed its timestamp SHALL remain visible with an explicit unavailable time. The Requests header SHALL offer up/down arrows beside its count for the selected queued request, disabled for nonqueued or Parallel requests and at queue boundaries; moving execution order SHALL NOT reorder chronological history.
2. WHEN the user chooses a job, THE inspector SHALL provide Go to chat using checked document navigation for attached inline origins (and the discussion browser for unattached origins), supported questions/attributed updates, proposal review and applicable queue/stop/revision controls without moving the reader or overwriting its drafts.
3. WHEN an update's delivery is uncertain, THE app SHALL retain its identity and provide delivery checking rather than silently retransmit it.
4. WHEN the workbench or inspector narrows, THE native layout SHALL keep submission and neighboring controls readable/reachable; informational help SHALL open from native info controls and light/dark appearance SHALL remain legible.

## Scope boundary

This records local Rust/UniFFI/macOS behavior. Unrequested discussion summarization, agent-initiated worker submission, shared LAN worker delegation, Electron UI, cross-project prerequisites, automatic worktrees and semantic compatibility guarantees are outside this change. Live-model effectiveness and throughput are not established by the deterministic/native validation recorded here.

### Activity and shutdown follow-up — 2026-10-04

Activity SHALL open in a native dropdown below its toolbar icon, display available retained file changes for the selected request inline, and retain Go to chat and full review actions. Activity SHALL have no manual Pause control; Resume after an error SHALL use an accessible play icon. WHEN Quit would stop working sessions, THE app SHALL warn before cancellation or draft closure; Keep working SHALL preserve active work. Confirmed Quit SHALL use the existing checked shutdown and draft-save gate.

A blocked-queue decision SHALL identify its status and expose Show request plus an explicit Skip and resume action, including the number skipped. Historical Parallel sessions SHALL NOT be presented as queue blockers. Skipping SHALL preserve attribution and hold dependent requests. Settings SHALL close only after their own acknowledged save/default action.

### Sequential queue bypass — authorized 2026-10-04

After Sequential Agent admission, the composer SHALL display Queued and the execution position, with Show activity. An eligible queued Sequential request SHALL offer Run now in its receipt and selected Activity details. A native warning SHALL explain parallel execution and possible conflicting changes; Cancel SHALL preserve the queued identity and state. Explicit confirmation SHALL dispatch that same captured request under Parallel execution without changing the specification mode, reposting its instruction or increasing source approval. Worker requests, required-result dependencies, stale/nonqueued work and pending mode transitions SHALL remain ineligible. Capacity, same-chat provider ownership and current source/recovery checks SHALL apply atomically before claim. The remaining queue SHALL retain its order; bypassed history SHALL not become an ordered failure blocker. A bypassed required result SHALL still need verified application before it fulfills downstream dependencies.

### Session queue and Send refinement — authorized 2026-10-04

Sequential and Single worker SHALL queue the originating chat, rather than each message separately. Later explicit Agent/Submit work submissions from a waiting chat SHALL replace its waiting admission at the same logical position, retain immutable superseded history and preserve valid prerequisite links. Distinct or inverted legacy prerequisites SHALL require an explicit decision rather than silent loss. Dispatch and Run now SHALL include the latest bounded originating transcript (2,000 messages / 8 MiB), retaining the explicitly admitted model, approval and scope. Ask SHALL run immediately in Single worker and in chats without scheduled Sequential editing work; earlier answers SHALL remain context for later editing admissions. Comment SHALL start no provider.

The navigator, inline side list and inline tabs SHALL show the waiting chat’s one-based queue position, update after reorder/cancel/dispatch without opening Activity, and remove the number when the chat is no longer queued. Visible sessions SHALL share one read-only queue revision observation per specification; unchanged checks SHALL NOT reconstruct full history or write state. Only active provider turns SHALL use per-chat streaming observation.

Ask/Agent Send SHALL remain available for a freshly read selected input outside the displayed transcript page without enabling off-page row actions. A corrected selected message SHALL refresh its exact version without moving the transcript. A legitimate missing input SHALL require selection. Invalid model/reasoning and blocked first admissions during switching SHALL show the specific required decision beside the composer. A failed pre-post save SHALL retain text without freezing an invisible composer mode; an uncertain posted submission SHALL retain its identity and captured mode for retry.

### Session mode exclusion and Stop — authorized 2026-10-05

Sequential SHALL refuse new Ask turns in a chat with queued, active, review or recovery editing work. Selecting Ask SHALL leave scheduled work intact and show its pre-send information notice; selecting Agent again SHALL hide that notice. Attempting to send in Ask for waiting work SHALL require confirmation that removes that chat’s job from the queue, with Cancel preserving the job, selected Ask mode and draft. Confirmation SHALL atomically withdraw the waiting job before posting the Ask message; dispatch races SHALL retain the draft and report the changed state. The warning SHALL suggest a new chat to Ask while preserving scheduled work. Active or unresolved work SHALL require Stop/settlement first. Single worker SHALL retain independent personal Ask selection and submission without dequeue or warning. Comment SHALL remain available.

The originating session’s primary Stop button SHALL control its active queue-owned job in both ordered modes. Stop SHALL request immediate provider cancellation and retain a five-second explicit Continue window. Continue SHALL create an immutable continuation at the same queue position with captured instruction/settings and valid prerequisites. If not continued, the core SHALL skip confirmed stopped work and advance eligible independent jobs without requiring Activity. Unconfirmed cancellation, source recovery and required saved results SHALL remain held. Error holds and drafts SHALL remain intact; restart SHALL preserve durable stop intent, settle confirmed expired stops and activate eligible independent work without replaying uncertain provider delivery.
