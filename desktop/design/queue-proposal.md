# Agent request queue: improvement proposal

Status: proposal for discussion, 2026-10-06. Nothing here is authorized or implemented, and no specification was edited. Behaviour marked "by reading" was traced in source but not reproduced by a test or on screen.

## 1. How it works today

### Modes

Each specification has one agent mode (`editing_specs.selected_mode` / `effective_mode`, `agent/scheduling/types.rs:6`). Ask always runs at once in the chat's personal session; the mode only affects Agent (Request edit) sends.

| Mode | What runs an Agent send | What is serialised | Composer verb |
|---|---|---|---|
| Parallel (default) | The chat's own Codex session, immediately | Nothing; only the app-wide limit of four providers. No `editing_jobs` row is written. | Agent |
| Sequential | The chat's own Codex session, from the queue | One editing job per specification at a time; the next starts after the previous one's source result settles (review included). | Agent |
| Single worker | A specification-owned worker context (own model, rotation, Fresh/Compact) | Same as Sequential. | Submit work |

Sequential and Single worker share the queue and differ only in which provider context runs the job. A mode change waits until every queued, running, unreviewed or recovering edit of the specification has settled, including unreviewed proposals from Parallel chats (`state.rs:119-153`); meanwhile a new chat's first Agent send is refused (`state.rs:164`).

### Request lifecycle

A job has 13 states (`types.rs:77-91`). In the ordered modes the main paths are:

```mermaid
stateDiagram-v2
    [*] --> Queued: Agent / Submit work
    Queued --> Skipped: same chat sends again (replaced at same position)
    Queued --> Cancelled: Remove
    Queued --> Running: dispatcher claims head
    Queued --> Running: Run now (row becomes mode=Parallel)
    Running --> WaitingForReview: proposal pending
    Running --> Applied
    Running --> AlreadySatisfied
    Running --> NoChanges
    Running --> Failed
    Running --> Cancelled: Stop / Quit
    Running --> RecoveryRequired
    Running --> NeedsClarification
    WaitingForReview --> Applied: accept
    WaitingForReview --> Rejected: reject
    Failed --> Skipped: Skip and resume
    Rejected --> Skipped: Skip and resume
    Cancelled --> Skipped: Skip and resume
    NeedsClarification --> Skipped: Skip and resume
    Failed --> Queued: Revise and resubmit (new job, old one Skipped)
```

`NeedsResubmission` (a waiting job of another mode) also exists, but a mode change cannot take effect while queued work exists, so only legacy rows reach it.

### What holds or pauses a queue

There is one boolean `editing_specs.paused` with a free-text `reason`. Six writers set it:

- the user (Pause);
- restart (`state.rs:111`, "Queue paused after restart", whenever unsettled work exists);
- a failed activation (`state.rs:86`);
- shutdown (`agent.rs:932`);
- a dispatch error (`dispatch.rs:384-399`);
- `pause_queue` in the claim (`dispatch.rs:582, 607, 626, 638`).

Resume clears it in every case. On top of that, a presentation-only `QueueBlocker` (`presentation.rs:54-186`) explains a pause in three kinds: needs attention (skippable), recovery required, or needs resubmission. Holds without a pause: a predecessor `Running` or `WaitingForReview`, a source reservation, a busy chat or worker, four providers in use, or another specification's round-robin turn (`dispatch.rs:647-651`).

### Where state lives

The tables are `editing_defaults` and `editing_specs` (mode, generation, revision, pause, options, worker context, fairness order), `editing_jobs` (frozen input, ordinal, state, `requires_job_id`, `supersedes_job_id`, reconciliation links), `editing_worker_receipts`, `editing_context_events`, `agent_reconciliation_requests` and `agent_integration_receipts` (`state.rs:3-30`), plus `agent_runs` and `agent_admissions` for each job. Parallel requests appear in Activity from `agent_admissions` instead (`state.rs:347-350`).

### What the user sees and must do

- **Composer receipt:** "Queued · Queue position n" (with "Paused"), plus Run now and Show activity.
- **Queue badges:** positions on discussion rows and block tabs.
- **Activity popover:** 720 x 520, the only place to Resume, Skip and resume, reorder, revise, remove or run now.
- **Settings → Agent edits:** the mode picker and Activity options.

After every restart or quit with queued work, the user must open Activity and press Resume (`docs/features/agent-and-proposals.md` "Agent mode selector and quit warning").

## 2. Pain points

### Surprising behaviour

1. **Removing or stopping a request blocks the queue.** Remove sets `Cancelled` (`commands.rs:632`), and Stop and Quit also end a running job as `Cancelled`. The claim pauses the queue on any `Cancelled` job (`dispatch.rs:597-607`, `presentation.rs:43-47`). So the user's own Remove produces "A cancelled request blocks the queue" and needs Skip and resume (by reading). `needs_attention()` excludes `Cancelled` (`presentation.rs:30-39`), so the toolbar shows no warning dot for that block.
2. **Quitting costs two recoveries.** Quit pauses the queue and stops the running job (now `Cancelled`). After relaunch the user presses Resume, the dispatcher pauses again on the `Cancelled` job, the user presses Skip and resume, and then has to Revise and resubmit the interrupted request (by reading).
3. **Temporary refusals become pauses.** `require_available`, `require_live` and `require_no_reservation` in the claim (`dispatch.rs:643-645`) propagate as errors. The dispatcher then pauses with the error text as the reason (`dispatch.rs:384-399`) instead of waiting (by reading). A dispatch failure other than capacity marks the job `Failed` and pauses (`dispatch.rs:476-505`).
4. **The skip-then-dependent deadlock.** A job that requires a skipped result pauses with "A required predecessor result is not fulfilled" (`dispatch.rs:638`). No `QueueBlocker` exists for it, so there is no Skip button. The user must Remove it (which blocks again, see 1) or revise away the prerequisite (by reading).
5. **Replacement is silent.** A later send from a waiting chat turns the earlier job into `Skipped` "Superseded…" (`commands.rs:336`). The receipt still says only "Queued · Queue position n". `Skipped` means both "replaced by you" and "you chose to skip a failure".
6. **Mode switching is sticky.** Switching from Parallel to Sequential with any unreviewed proposal in any chat of the specification refuses every new chat's first Agent send until that review is settled (`state.rs:137-142`, `state.rs:164`).
7. **The restart blocker never clears.** "The editing queue could not be restored" is kept for the whole session (`recovery.rs:273-279`) even after Resume succeeds. This is the open handoff item "queue-activation clearing on resume" (`HANDOFF.md:57`).

### Conceptual overload

- **Modes:** three modes encode two independent choices: ordering (together or one at a time) and context (the chat's own or a shared worker). Run now exists only for Sequential (`presentation.rs:25`), and the composer verb changes with the mode.
- **States and controls:** 13 job states, 3 blocker kinds, selected and effective modes, a generation, a pending transition and 6 pause reasons. The controls are Pause, Resume, Skip and resume, Run now, Move earlier and Move later, drag, Remove, Edit queued request, Revise and resubmit, Stop and the prerequisite picker.
- **Prerequisites:** `requires_job_id`, with inversion checks, rewiring on replace and the "distinct required results" refusal (`commands.rs:270-285`), is reachable only through the Revise picker. Submission always passes `requires: None` (`agent/submission.rs:483`).

### UX friction

- **Hidden controls:** every queue control lives in a popover. A paused queue is visible only as "Paused" in the receipt, with no Resume there.
- **Many settings places:** the mode is in Settings and the Activity header, worker options are in Activity options, and conflict handling is in both.

### Code complexity

- **Size:** about 2,500 lines of core scheduling (`agent/scheduling/*`), 2,580 lines of its tests, 446 lines of FFI, 1,061 lines of Swift (`EditingActivity.swift`) and about 2,200 lines of desktop TypeScript.
- **Raw state lists that disagree:** "unsettled" differs between `EditingJobState::unsettled` (includes `NeedsClarification`), restart pause (`state.rs:111`), shutdown (`agent.rs:932`), admission limits (`commands.rs:345, 591`) and mode settlement (`state.rs:138`).
- **An overloaded column:** Run now rewrites the job's `mode` to `ParallelSessions` to mean "bypassed" (`state.rs:227`). Dispatch then needs an `explicit_parallel` special case (`state.rs:250`), and the claim filters these rows (`dispatch.rs:528-544`).
- **Rules duplicated in the interfaces:** `canRevise` and `prerequisiteChoices` (`desktop/src/features/editing/editingModel.ts:93, 207`) and Run now visibility by mode (`EditingReceipt.tsx:41`) re-derive core rules that `presentation.rs` was meant to own.

## 3. Options

### Option A: tidy the current model (conservative)

**User-visible model:** the same three modes and the same Activity, with fewer surprises:

- Remove and Stop never block the queue.
- Transient refusals wait instead of pausing.
- A request interrupted by Quit returns to waiting, or is shown as "Interrupted" with one Retry, depending on the answer to question 4.
- Resume appears in the receipt and in the specification bar when a queue is paused.
- A replaced request shows "Updated" in the receipt and history.
- The restart blocker clears on a successful Resume.

**Core changes:**

- `Cancelled` leaves `holds_queue_until_skipped`.
- Remove records `Skipped` with the diagnostic "Withdrawn before dispatch".
- `claim_head` maps availability and reservation refusals to `Wait`.
- The pause gains a typed kind (`User`, `Restart`, `Shutdown`, `Attention`, `DispatchFailure`) beside the existing text.
- Resume drops the session's activation blocker.
- One `UNSETTLED` and one `HOLDING` state list in Rust, used by every SQL statement.
- `can_revise` and `prerequisite_choices` become `EditingJob` fields.

**Contracts:**

- A typed pause kind is a new FFI and specta field. Store it in a new column (a schema upgrade with no data rewrite, older builds refuse) or derive it from the existing reason text (no schema change). Derivation is preferred.
- A new "Updated" label is presentation-only.

**Swift and desktop:** wording, a Resume button in the receipt, and the use of the new fields.

**Risks:** it leaves the three-mode concept and the reorder and prerequisite machinery in place.

**Size:** S to M, about 1 to 2 days of core and tests plus UI follow-through.

### Option B: two plain choices instead of three modes

**User-visible model:**

- **Edits run:** At the same time, or One at a time.
- **One at a time uses:** Each chat's agent, or A shared worker. This is an Activity option, so Run now and the composer verb no longer depend on it.
- A mode change applies to new requests at once. Waiting requests keep the context they were admitted with. No pending transition, no refused first send and no "needs resubmission".

**Removed:** the selected and effective modes, the generation fence for mode changes, `NeedsResubmission` and `settle_mode_transition`. The dispatcher already waits for active edits and source reservations of the specification (`dispatch.rs:646-647`), so a switch needs no drain. Includes all of Option A.

**Core changes:**

- `editing_specs` gets one `order` value and one `context` value, through a transactional upgrade that maps `ParallelSessions`, `SequentialSessions` and `SingleWorker`.
- Each job records its context kind instead of a mode.
- `EditingMode` in the `editing_defaults.options` JSON gets a serde alias on read and a rewrite in the upgrade.
- Older builds cannot open the upgraded state.

**Contracts:** the FFI and specta types change, and the Swift and TypeScript bindings are regenerated.

**Risks:**

- A switch from At the same time while Parallel proposals are unreviewed lets the next ordered job capture source before those proposals settle. Existing conflict handling and Accept's source checks still protect bytes, but the user can see more conflicts.
- Some legacy rows need explicit mapping.

**Size:** M to L.

### Option C: an inbox instead of queue management (bold)

**User-visible model:** Option B, plus "One at a time" becomes a first-in, first-out inbox.

- Each chat has at most one waiting request, and a later send updates it (shown as "Updated").
- Holds are only what the user must act on anyway: review of the previous result, source recovery and Pause.
- A failed, rejected or unanswered request is reported in its own chat, and the inbox continues. The next job captures fresh source, and the worker sees the failure receipt.
- Activity becomes status and history: Pause, Remove and Stop, with no reordering, prerequisites, Run now or Skip and resume.
- To jump the line, the user sends in At the same time mode or uses Ask.

**Removed:** reorder (with drag and the arrows), `requires_job_id` rules, Run now (with the bypass row and `explicit_parallel`), the `NeedsAttention` blocker, Skip and resume, and Edit queued request. Revise stays as "send again from the chat".

**Core changes:**

- The claim loses most special cases.
- `requires_job_id` and `supersedes_job_id` stay read-only for history, so no data migration is needed beyond Option B's.
- Commands `reorder_editing_queue` and `run_queued_edit_now` are removed (an FFI change).

**Contracts:** this reverses the authorized SPEC-002 behaviour: REQ-3.3 pause on failure, REQ-3.4 reorder and the "Sequential queue bypass" and "Session queue" addenda. That needs a new specification, not edits to SPEC-002.

**Risks:**

- A later request can run after an earlier one failed even when it assumed that result. The worker receipt and the chat report make this visible but do not prevent it.
- Users who rely on reordering lose it.

**Size:** L in total, though it deletes more than it adds: an estimated 30 to 40 % less scheduling code, and the Activity UI shrinks substantially.

### Option D: conflict-aware automatic scheduling (boldest)

**User-visible model:** no modes. Edits run in parallel unless their scope overlaps (the anchored passage or file of the originating discussion), in which case they serialise automatically.

**Problems:**

- The scope is unknown before the agent runs, because a request can touch any file of the specification.
- SPEC-002 explicitly rejected filename-based scheduling (`analysis.md`, "Candidate approaches" 2).
- It needs a scope contract, misprediction handling and new evidence.

**Contracts:** a new specification, schema and FFI.

**Risks:** high; serialisation becomes opaque to the user.

**Size:** XL. Listed for completeness, and not recommended.

## 4. Recommendation

1. **Do Option A first, as one bug-fix increment.** Items 1 to 4 and 7 of the pain points are defects or near-defects against the documented intent ("Remove" should not need "Skip"). They can be fixed without changing a contract, and they shrink the state lists the later options rely on.
2. **Then choose between B and C.** B removes the most confusing concept (three modes and the pending switch) with the least behavioural risk. C goes further and removes most of the controls, and fits a request to change "the whole queue" best. My lean is C, provided the answers below confirm that reordering, prerequisites and Run now are rarely used and that "continue after a failure" is acceptable. Otherwise take B.
3. **Keep every rule in Rust.** The interfaces show core fields only, with no new frameworks. B and C need a new specification that supersedes the relevant SPEC-002 requirements, a transactional schema upgrade, regenerated UniFFI and specta bindings, and matching Swift and desktop changes.

## 5. Questions for the user

1. Which behaviours bother you most? For example: having to press Resume after restart, Skip and resume, removed requests blocking, the pending mode switch, the number of controls in Activity, or the queue being visible only in a popover.
2. Must parallel editing of one specification stay, or would "one at a time, with Ask always immediate" be enough?
3. Do you use reordering, prerequisites ("Requires saved result") or Run now? Could each be dropped?
4. When a request fails, is rejected or is stopped by Quit, should the next waiting request continue on its own (Option C), or should the queue keep stopping for your decision? Should a request interrupted by Quit run again automatically after relaunch?
5. Should the queue start again automatically after a relaunch? Today it always waits for Resume (SPEC-002 REQ-1.3). Should a successful Resume clear the restart notice?
6. Is the distinction between Sequential (each chat's own agent) and Single worker (a shared worker with its own model and context) worth keeping as a visible choice?

## User decisions (2026-10-06)

- Scope: the whole change now — the option A fixes plus the simplified model, not A alone.
- Parallel editing of one specification stays.
- After a failure or rejection the queue pauses, the failed request offers Retry, and the paused state is clearly visible.
- Single worker is removed from the desktop (Tauri) app's interface; the core keeps it for now.
- Take inspiration from how Claude Code queues messages typed while the agent is working.
