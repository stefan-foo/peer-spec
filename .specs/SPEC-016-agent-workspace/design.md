# Design — SPEC-016 Agent workspace

Status: **Fifth draft, 2026-10-12; the requirements it serves were approved by the user that day. The design itself
awaits the user's approval before a task is authorized.** Records the architecture an implementation needs for the
[requirements](requirements.md); background in [analysis.md](analysis.md). Decision record:
[ADR-001](adrs/001-agent-workspace-replaces-structured-edits.md). File references are to `crates/peer-spec-core/src/`.

## DD-01 Workspace: ownership, layout, record

A new module `agent::workspace` owns workspaces: creation, synchronization, the derivation walk and removal. It is
called from run preparation (`agent.rs::prepare_run`, around `capture::build`, which already runs outside the writer)
and from the output commit path; the review module reads a workspace's record, writes the decision marks inside its
own transactions (DD-04) and never touches workspace files.

```
<data dir>/agent-workspaces/<context_id>/specification/   the copy the agent edits; its turns' working directory
```

The record lives in the database, not in a file:

```sql
CREATE TABLE agent_workspaces (
  context_id TEXT PRIMARY KEY,            -- no foreign key: contexts live in agent_contexts (by conversation),
  owner TEXT NOT NULL,                    -- editing_specs.worker_context_id and reconciliation requests
  specification_id TEXT NOT NULL REFERENCES specifications(id),
  settled_state TEXT NOT NULL CHECK(settled_state IN ('Synced','Collected','NeedsSync','Unverifiable')),
  running_run_id TEXT REFERENCES agent_runs(id),   -- the turn using the workspace now, or NULL (REQ-102.1)
  carried INTEGER NOT NULL DEFAULT 0,     -- the running turn's workspace holds the pending proposal's entries (D17)
  root_identity TEXT NOT NULL,            -- the specification root's identity at the last sync
  base TEXT NOT NULL,                     -- JSON [SourceEntry {relative_path, digest, identity, size}]
  base_revision TEXT NOT NULL,            -- existing `base-revision` encoding over the base
  proposal_id TEXT REFERENCES proposals(id),
  notes TEXT NOT NULL DEFAULT '[]',       -- JSON: decisions, excluded, discarded, recreated since the last turn (DD-07)
  synced_at TEXT NOT NULL);
```

`owner` is `conversation:<id>`, `worker:<specification_id>` or `reconciliation:<run_id>`; removal follows the owner's
lifetime (REQ-102.11). `base` digests are added to `storage_maintenance::REFERENCE_QUERIES` so base objects are
retained (REQ-100.6, C13 of the review).

## DD-02 Turn start: lazy synchronization outside the writer

The admission transaction (the caller of `capture::freeze_prepared` in `agent.rs`, under the writer;
`freeze_prepared` itself writes nothing) sets `running_run_id` to the admitted run, refusing when it already names a
run that is not terminal; from then on no maintenance or other turn touches the workspace. Run preparation
(`agent.rs::prepare_run`, around `capture::build`, on the run's own thread outside every lane and the writer, with
cancellation) does the workspace work, and the existing capture-publication transaction (which already re-checks the
reservation and `Preparing`) records the outcome:

1. Read the record. `Absent` → create and synchronize. Otherwise compute the **expected files**: for `Synced` the
   base; for `Collected` the base plus the pending proposal's entries. Walk the workspace (derivation walk; a fast
   path compares size and identity first and hashes only where they differ) and compare with the expected files;
   anything that differs is `Discarded {paths}` (unfinished edits of a stopped turn, an Ask turn's writes, stray
   writes; REQ-102.2, SCN-324, SCN-326, SCN-330). Then:
   - `Synced`, no difference, specification unchanged since base → continue; `carried = false`.
   - `Collected`, no difference, specification unchanged → continue (D11); `carried = true`.
   - `NeedsSync`, `Unverifiable`, any difference, or specification changed → **reset** (step 2) to the current
     specification; then, only for `Collected` whose proposal is still pending, **re-apply** the pending entries
     (step 3) all-or-nothing: if every entry can be re-applied, do so and `carried = true`; otherwise re-apply none,
     record `NotReapplied {blocking, skipped}` and `carried = false` (REQ-102.5, SCN-331). Every other reset has
     `carried = false`, including after block acceptance (D21, SCN-313).
2. Reset: walk the specification with `files::inventory_with_cancellation` (complete inventory, as a capture
   requires); for each path copy when absent or digest differs, move workspace-only paths into
   `<workspace>/trash-<sync id>/` beside `specification/` (excluded from every walk; removed after the record is
   written), never by in-place writes; install every base object not yet in the store.
3. Re-apply entries (shared by the `Collected` reset and refinement): `Added` → write where the path is absent;
   `Deleted` → move to trash where the target is at its before digest; `Modified` → write where the target is at
   the entry's before digest; anything else is not re-applied and reported. Refinement (REQ-102.9) uses it after a
   reset for the selected proposal and refuses the turn if any entry was not re-applied; the record's `proposal_id`
   becomes the refined proposal so the result names it as predecessor.
4. Reconciliation (REQ-102.10): the reconciliation run gets `owner = reconciliation:<run_id>`, synced fresh; its
   eligible paths are the original proposal's entry paths; `output.rs`'s scope check moves to the derived entries and
   keeps today's `Conflict` outcome.
5. In the capture-publication transaction: write the record (settled state `Synced` with the new base, revision
   and root identity, or `Collected` kept, with `carried`), move `notes` into the frozen capture manifest
   (`agent_captures`; `turn-context.json` is written from that manifest afterwards, so the notes reach the agent
   through it) and clear them. The working directory of the turn is `<workspace>/specification`. The run's terminal save
   (`agent/persistence.rs`, which also covers recovery and owner loss) clears `running_run_id` and leaves the settled
   state untouched; only derivation (DD-03) changes it.

Source safety: all workspace opens are descriptor-relative and `O_NOFOLLOW`/no-reparse (`files::open_root`,
`read_verified`); a workspace path that is a link or has `link_count != 1` is refused and reported (REQ-100.4). The
specification side is read exactly as a capture reads it today.

## DD-03 Turn end: derivation

On output commit (`agent/output.rs`) of a Request edit, worker edit or reconciliation run, after the provider
reported the turn complete (Claude Code: process exited before commit, as today; Codex: `turn/completed` observed by
the transport), `workspace::derive(context, run)`. Ask runs skip derivation and keep today's "only Request edit may
publish" guards (`output.rs`, `review.rs`); their settled state is untouched and any drift is caught by DD-02 step 1
at the next turn (D16, SCN-326).

1. Load the record; refuse (`RecoveryRequired`) when `base_revision` or the root identity differs from the run's.
2. Derivation walk: a workspace-specific walk that visits everything, classifies each path, and returns
   `{entries, excluded: [{relative_path, reason}]}`. Reasons: `Link`, `NotText` (D8), `TooLarge`, `SkippedFolder`
   (`.git`, `.peer-spec`, OS metadata, build folders), `InvalidPath`. Nothing fails the walk.
3. Entries: base ∧ workspace, digest differs → `Modified`; workspace only → `Added`; base only → `Deleted`.
4. Bounds: > 2,000 entries or > 4 MiB of after text → no proposal, result reason `ProposalTooLarge` (REQ-101.3).
5. Install after objects (before objects exist since sync). If the record's proposal is still pending, `carried`
   is set and the entries equal that proposal's entries, publish nothing (REQ-102.4) and keep `Collected`. Otherwise
   publish through `review::publish_derived` with `entries`, the rationale from the structured result (or the
   answer's first paragraph), origin `local_run`, and predecessor = the record's `proposal_id` when all of: it is in
   the same discussion, it is still pending, and `carried` is set (D17; the existing same-discussion rule at
   `review.rs:858` and `CURRENT_OUTSTANDING_PROPOSAL` stay as they are). If it was decided while the turn ran,
   publish without a predecessor and, when the decision was Reject, with the note `MayContainRejected {proposal_id}`
   shown on the suggestion (REQ-102.6). If it was not carried, publish without a predecessor; both stay reviewable.
6. Record the settled state: `Collected {proposal_id}` when something was published; otherwise keep the state the
   decisions left (`Collected` only if the record's proposal is still pending and `carried`; else `NeedsSync`, so
   the next turn resets). Attach `excluded` to the run's result (`AgentRun` DTO gains `excluded_files`).
7. Auto-accept: unchanged call to `apply_agent_proposal_with_policy` (its outcomes mark `NeedsSync` through DD-04).

The structured output schema (Codex `outputSchema`, Claude `--json-schema`) becomes
`{answer, proposal: {rationale} | null, reconciliation_decision?}`; `CompletedOutput` keeps `deny_unknown_fields`,
so `edits` or `predecessor_id` are off-contract and refused as today. `agent_result_receipts` keeps its shape; the
receipt digest covers the new result under a new domain `agent-result-v2`; old receipts verify under the old domain,
chosen by the run's policy version.

`agent/text_edits.rs` keeps `StagedFile` and `read_staged` for creation proposals (moved next to `review/creation`);
`TextReplacement` and `materialize` are removed.

## DD-04 Decisions mark; posting no longer rejects

`workspace::note_decision(context_of(proposal), Decision)` is called inside the transactions that actually record an
outcome, not from the public entry points: `source_changes::finalize` (Accepted, or Pending with `remaining` after a
block), `source_changes::settle` (Failed → Conflicted, Reverted, Abandoned; this covers recovery Complete, Revert and
Abandon), the reject transaction, the already-satisfied transaction, `record_conflict` (reached from
`conflict_with_evidence`) and `settle_host_decision`. It always appends to `notes` and sets `NeedsSync`, whether or
not a turn is running (the running turn's derivation then decides what to publish, DD-03 step 5–6; the next turn
start resets, REQ-102.6). For a revert inverse (DD-05) the marked context is the reverted proposal's. `conversations.rs`'s implicit rejection on
posting is removed (D11); the comment that explains it is replaced by a pointer here.

Revision job (REQ-102.8, SCN-325, SCN-332): a job is one run (`editing_jobs.id` references `agent_runs`), so a
follow-up from the discussion of the job that is `WaitingForReview` is admitted as a **new job** with
`supersedes_job_id` = the waiting job and the waiting job's ordinal (the head), and both dispatch sites
(`scheduling/dispatch.rs` loop and head-selection SQL) let it run although a job waits for review. The waiting job
stays `WaitingForReview` while the revision runs; when the revision publishes a proposal (which names the waiting
job's proposal as predecessor when carried, DD-03), the waiting job becomes `Superseded` (a new terminal state next to
`Skipped`) and its receipt points at the revision; when the revision publishes nothing, the waiting job keeps
waiting and keeps blocking the queue. The presentation layer keeps treating a proposal with a same-discussion
successor as not outstanding (`CURRENT_OUTSTANDING_PROPOSAL`).

Block acceptance (D21): the decision notes `PartlyAccepted {kept, remaining}` and sets `NeedsSync`; the next turn
resets to the specification with `carried = false`; the proposal keeps its `remaining` blocks reviewable; the later
proposal from the context names no predecessor, so both stay in review until decided (SCN-313).

## DD-05 Revert as an inverse proposal from operation evidence

`review::revert_proposal(proposal_id, actor)`:

1. Load the proposal's operations; require at least one `Applied` operation and none `Preparing` or
   `RecoveryRequired`; `AlreadySatisfied` proposals have no operation → `NotApplied`.
2. Build the inverse from the `Applied` operations' `SourceApplication` evidence composed per path in operation
   order (block acceptance can touch one path in several operations): the displaced state of the first operation
   becomes the inverse's after, the written state and identity of the last operation (from its `Installed`/`Swapped`
   and `Verified` journal steps) become the inverse's before; kinds compose (`Added` then `Modified` → inverse
   `Deleted`; `Modified` then `Deleted` → inverse `Added`). Revertibility (`proposal_revertibility`) checks each
   target is at the last written bytes and identity and every object exists:
   `Revertible | Changed {files} | MissingEvidence | NotApplied | NotAvailableHere` (replica, Q4).
3. Publish the inverse as `Pending`, origin `revert` with `reverted_proposal_id` and the actor, in the same discussion
   as the reverted proposal (predecessor stays unused), then call `accept_proposal` on it in the same user action
   (two transactions; a failure between them leaves a visible Pending inverse, which the user can accept or reject).
4. History shows "Reverted by <person> at <time>" from the inverse's provenance; the reverted proposal keeps its status.

Host-only: the desktop and FFI commands are host-local like acceptance; a replica reports `NotAvailableHere`.

## DD-06 Preview and installation per kind

`review/preview.rs`, `relocation.rs`, `blocks.rs` and `source_changes.rs` gain the entry kind:

| Kind | Preview (`prepare_checked`, `target_inventory`) | Steps (same on both platforms unless noted) | Expected end state (verification and classification) | Recovery revert |
|---|---|---|---|---|
| `Modified` | today, including relocation under the policy | today (exchange on macOS; move-aside then install on Windows) | today | today |
| `Added` | target must be absent (open fails with not-found; anything else is a conflict) unless it is, by identity and case-insensitively, the target of a `Deleted` entry of the same proposal (case-only rename); acceptance digest covers kind and absence; `Exchange.parent_identity` is optional for a parent that does not exist yet and is recorded after the folder step | after `Reserved`: `FolderIntent`/`FolderCreated` per missing parent, then parent identity recorded; `StageIntent`/`Staged`; `InstallIntent`/`Installed` with `platform::rename_no_replace`; `Verified` | installed at the target with the after digest; no original expected | `RevertIntent`: move the installed file back to its stage slot with `rename_no_replace`; `Reverted` |
| `Deleted` | target at before digest and identity; no relocation; a changed target is a conflict under every policy | `OriginalMoveIntent`/`OriginalMoved` into `.peer-spec/<op>/original-<i>`; `Verified` checks absence | original moved aside; target absent; nothing installed | `RevertIntent`: `restore_original(…, installed: false)` moves the original back; `Reverted` |

`Added` and `Deleted` never use `platform::SOURCE_REPLACEMENT`; `replacement_attempted`, `replacement_state`,
`original_entry` and `observe()` in `source_changes.rs` take the entry kind and judge each file against its kind's
expected end state (today's code reports Installed only when nothing was moved, which would read a completed
`Deleted` as partial). Order inside one operation: all `Deleted`, then `Modified`, then `Added` (REQ-104.3). Settle
removes the staging folder including moved-aside originals, as today. Classification keeps the four rows; "some
files installed or moved aside" includes an installed `Added` file and a moved `Deleted` original; folders created by
the journalled step are not "files changed" (REQ-104.5). Blocks: `Added`/`Deleted` are one block per file; a rename
pair is one block (`blocks.rs` pairs by digest); `select()` refuses a half pair.

## DD-07 Instructions and notes

`turn-context.json` gains `workspace: {path, editing_means: EditTools | ConfinedCommands, notes: [...]}` where
`notes` is the record's list since the previous turn, moved into the frozen context in the capture-publication
transaction (DD-02 step 5). The Request edit instruction
(`capture.rs` `additional_context`) is replaced by one short text for both providers (REQ-105.6): private copy,
collected after the turn, editing means, helper files in scratch, what happened since last time. Ask turns get the
same workspace sentence plus "this request asks for an answer; do not edit". The repository instruction files found
from the repository root to the specification are appended as instruction text under a heading with their paths
(REQ-105.5), bounded by the existing prompt-input limit, never written into the workspace; T6/T7 verify first whether
a provider already loads them from `--add-dir`/read grants and skip the duplicate when it does.

## DD-08 Provider grants

| | Codex | Claude Code |
|---|---|---|
| Working directory | `<workspace>/specification`, for every turn of the context | same |
| Writable | the working directory (`peer-ask` filesystem `write`), scratch, temp | allow rules `Edit(<ws>/**)`, `Write(<ws>/**)` under `--permission-mode dontAsk`; if runtime proof shows `dontAsk` denies before allow rules, `acceptEdits` with deny rules for the repository root and each other readable root (never an ancestor of the workspace, R1) |
| Read-only | repository root, skills roots, data directory as today | same via `--add-dir` |
| Denied | credential catalogue entries | `permissions.deny` Read rules, as today |
| Commands | Codex sandbox (required; elevated on Windows), network off | default: `--restricted`, no Bash; setting on (macOS/Linux only, `platform::command_sandbox()`): Bash with Claude's sandbox settings confining writes to the workspace and temp, `--restricted` dropped, matrix rows for settings/hooks/MCP marked "user's Claude Code configuration applies" (D13). The form is chosen when a context starts and recorded in its boundary; a toggle applies to new contexts and the composer shows "commands: off/on for this session" when it differs (D19) |
| Probe (`agent/probe.rs`) | workspace write succeeds; live specification, repository and data-directory writes refused | `verify_init` pins mode and the tool list for both forms |
| `.git` inside the workspace | not copied; a `.git` created by the agent is excluded by the walk | same |
| Boundary | `permissions` override and `cwd` recorded; `CONTAINMENT_POLICY_VERSION` 3 with a new `ContainmentPolicy` variant whose developer instructions describe the workspace (instructions are chosen by variant, `continuity.rs`); the matrix gains `WorkspaceOnlyWrites` beside `ScratchOnlyWrites` so old run records keep their label | `invocation::CONTRACT_VERSION` 2; the process now starts in the workspace instead of scratch; `working_directory` recorded |
| Residual risk | `apply_patch` is provider-enforced, not probed (today's label) | Windows rule matching (case, short names, junctions) proven in T7 |

Existing contexts: the schema upgrade ends them (DD-09, D14); the boundary code need not handle a v2→v3 resume.
Every context of a specification discussion is editing-capable (Terms), so the workspace path and write grant are
part of the boundary from the context's first turn and never change with the editing mode.

## DD-09 Persistence: one upgrade

`SCHEMA_VERSION + 1` (coordinated with SPEC-012's pending increment), one transactional upgrade:

- `proposals.evidence`: `replacements` → `entries` with `kind`; optional `before_digest`/`after_digest`. The reader
  accepts the old shape as `Modified` (REQ-108.1); rows are not rewritten. Group digest domains, all `digest-v2`,
  chosen by shape and origin: old local rows keep `proposal-group`, old peer rows keep `peer-proposal-group`; new
  local and revert rows use `proposal-entries-group`, new peer rows `peer-proposal-entries-group`. `digest_version`
  stays 2.
- `proposals` rebuilt (as v23 did) with origin `revert`, `reverted_proposal_id TEXT REFERENCES proposals(id)` and the
  actor person.
- `agent_workspaces` created (DD-01, including `root_identity`).
- `source_operations.journal` and `SourceApplication` gain the entry kind (JSON, no table change).
- `agent_contexts` (keyed by conversation; admission reuses the row) gains `closed_reason TEXT` (`PolicyUpgrade`,
  later `StartedFresh`, `IdleRotation`, …); the upgrade sets it on every row and clears
  `editing_specs.worker_context_id`; the next admission in that discussion treats a row with `closed_reason` as
  absent and replaces it with a fresh context, and the desktop shows a "Start new agent context" notice on that
  message (the macOS app has it; the desktop app gains it in T11; D14, SCN-320). The upgrade runs at store open,
  before run recovery; rows still recorded `Preparing` or `Running` from a crash are then interrupted by the usual
  recovery under their closed contexts. Editing jobs: `Queued` stay queued and dispatch under new contexts;
  `WaitingForReview` keep waiting (their proposals are untouched); the job state enum and every SQL state list gain
  `Superseded` (DD-04; `editing_jobs.state` has no CHECK).
- `discussion_follow_ups` and `agent_steering` gain no column (2026-10-13 amendment of D20): a row being steered is
  identified by the steering row whose `message_id` equals the follow-up row's id (DD-13a), so T14 needs no schema work.
- `agent_result_receipts`: unchanged shape.

## DD-10 Guest edits

`RemoteEdit` gains `kind` with `skip_serializing_if = Modified` and `default`, and makes `after_source` optional;
`deny_unknown_fields` is kept, so a `Modified`-only edit decodes on an older host. The hello exchange
(`protocol/hello.rs`) gains the optional capability `proposal-entry-kinds`; the guest's link (`replica/runtime.rs` /
`guest.rs`, where the negotiated set of the current connection lives) keeps it. Only guest→host carries edits. The
drain pass that turns `outgoing()` rows into commands checks the capability per edit and, for an edit with
`Added`/`Deleted` entries bound for a host without it, refuses it whole in its own writer transaction: the proposal
is marked Conflicted with reason `PeerLacksEntryKinds` and the guest notified (D18, REQ-106.2); nothing is applied in
part. The host maps entries to `PreparedPeerProposal` with the `Added`-absent check.

## DD-11 Desktop interface

- Bindings regenerated (`PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1 pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings`);
  `ProposalFile` gains `kind` and optional sources; the hand-written `desktop/src/ipc/` wrappers and command
  registration gain `revert_proposal`, `proposal_revertibility`, the storage category and the commands setting.
- `reviewModel.ts`, `inlineReviewModel.ts`, `SuggestionFile.tsx`, `FullReviewDialog.tsx`, `ReviewBar.tsx`, the reader's
  tab handling and `features/editing/JobChanges.tsx` render the kinds and rename pairs (REQ-107.1–2).
- `DecisionButtons.tsx` and the thread/history views gain Revert with the core's revertibility reason (REQ-107.3).
- The work line lists excluded and discarded files (REQ-107.4). Storage shows "Agent workspaces"
  (`StorageCategory` gains a case). Settings › Agent › Safety gains the commands switch, shown only where available.

## DD-12 Storage maintenance

`storage_maintenance` reports workspace bytes per category, deletes workspaces whose owner no longer exists, and
applies Q3's budget to `Synced` workspaces without a running turn (oldest first); a workspace with `running_run_id`
set, or in `Collected` or `NeedsSync`, of a live owner is never deleted. Base objects are referenced by the record
and swept only after it. Known cost: every turn start walks the workspace; the size-and-identity fast path keeps
hashing to changed files.

## DD-13 Platform

`platform::rename_no_replace` exists on both platforms (`platform/macos/fs.rs`, `platform/windows/fs.rs`) and is
reused; no new primitive. `platform::command_sandbox() -> Option<CommandSandbox>` reports whether Claude Code's
sandbox can confine commands on this host (macOS: yes; Windows: none; Linux: none until the core gains a Linux
platform module — `HOST_OS` is defined only for macOS and Windows today, `platform/mod.rs:121-132` — so REQ-105.4's
"macOS, Linux" means macOS in this increment and Linux follows that module). Runtime checks of `HOST_OS` stay where
they are today; no `cfg(target_os)` is added outside `platform/` (`scripts/check-platform-boundary.py`). FFI: additive
types `ProposalEntryKind`, `Revertibility`, `WorkspaceNote`, calls `revert_proposal`, `proposal_revertibility`; the
Swift app handles the new enum cases minimally (REQ-109.4).

## DD-13a Steering a queued message and Claude Code in-turn delivery (REQ-110)

Queued messages are the **follow-up rows** that exist today (`agent/follow_ups.rs`, `discussion_follow_ups`):
unposted, editable and removable, with the mode and model chosen at queue time, SPEC-008 D42 merge-on-queue, holds
(`hold_reason`), the "has turn" race handling and Up-to-edit, all unchanged. There is one kind of row; no column, key,
label or menu is added (user decision 2026-10-13, amending D20). Two things change. First, `has_turn` counts the
worker's run of this discussion's job in One session mode (D22; today's `NOT WORKER_RUN` exclusion is dropped for this
purpose, and the steering target is looked up through the job's discussion). Second, **Steer now**
(`send_follow_up_now` while the discussion's turn runs) works for every provider and posts on delivery evidence.

- **Steer now.** Today `post_and_act` posts the message and admits a steering row in one transaction. Instead, one
  transaction admits one `agent_steering` row for the follow-up row and leaves the follow-up row in place, unposted:
  `request_id` a fresh UUID, `message_id` the follow-up row's own id (a UUID; it becomes the transcript message's id on
  evidence, and it is what ties the steering row to the list row, so no column is needed), `message_version` 1, `body`
  the steer template over the row's raw body (one row, one message; no joining, no claiming), thread and turn ids the
  provider's where it has them (Codex) or the session id and the run id (Claude Code, which registers no live turn).
  `steering::admit` and `steering::claim` take the body from the row instead of reading an already posted message
  (`steering.rs:217`, `:283`). A row is *sending* while a steering row with its id as `message_id` is `Queued` or
  `Sending`; the waiting predicate (`WAITING_FOLLOW_UP`) excludes sending rows, and Edit, Remove and a second Steer now
  on a sending row are refused with the reason. A refusal (turn not yet acknowledged, stopping, capacity, capability
  missing) keeps the row waiting, as today.
- **Delivery evidence.** In one transaction: the message is posted with the pre-allocated id at that point of the
  transcript, the steering row becomes `Delivered` and the message joins `agent_continuity.sent_messages` (as
  `steering::complete` does), and the follow-up row is deleted. Nothing is posted earlier. A steering row that ends
  `Rejected` (a confirmed cancel, or never sent) makes its row waiting again by itself; one that ends `Uncertain`
  holds its row as `DeliveryRefused` with the reason and is never re-sent.
- **At turn end**, `steering::finish` runs in the terminal save, before the discussion's follow-ups are settled: it
  rejects what was only `Queued` ("The turn ended before this message was sent.", provider-neutral wording) and marks
  what was `Sending` and unconfirmed `Uncertain` ("The agent did not confirm delivery before the turn ended. This
  message will not be resent."). `settle_follow_ups` and `deliver_or_hold` then work exactly as today: after
  derivation the first waiting row starts the next turn (in ordered modes as the revision job, DD-04); stop, failure,
  a pending question, restart and refused delivery hold rows exactly as today. No batch, claim or message-id list is
  added to `act` or the capture.
- **Adapters.** The core owns the behaviour; an adapter delivers one message and reports evidence. Codex keeps its
  in-turn `turn/steer`; its acknowledgement is the evidence. T14 first reproduces the steering problems the user
  reported with a short real probe and fixes their cause. Claude Code (`claude/turn.rs`) writes the message as one user
  message with `uuid` = the steering row's `request_id` and `priority: "next"` on the open streamed stdin; the
  `command_lifecycle` `started` event for that uuid is the evidence, `completed` and `result.user_message_uuids`
  confirm it. At `result`, a message still only `queued` is cancelled through the session's cancel-queued control
  (`interrupt_cancel_queued_v1`) and, on a confirmed cancel, its steering row becomes `Rejected` so the row is waiting
  again for the end-of-turn settlement (SCN-334); an unconfirmed cancel, or a lifecycle that completes after `result`,
  is recorded `Uncertain` and never re-sent. The session's `system/init` capabilities must list `msg_lifecycle_v1`;
  otherwise Steer now is disabled with the reason as its tooltip and the row waits for the next turn.
  `providers.rs::steer_turn` becomes a per-session capability instead of a per-provider refusal. Verified on 2.1.293
  (analysis §7); the T14 proof repeats it under contract 2's flags. No `--replay-user-messages` is needed; the turn is
  never interrupted (SPEC-010 E7 retired).
- **Composer and list.** The composer's keys and the row's actions are today's; the only interface change is that
  Steer now is available for Claude Code sessions and disabled with the reason as tooltip where the core reports the
  capability missing. No workspace change: derivation runs once, when the turn ends, before the queue is settled.

## DD-14 What stays as it is

Editing modes and queues (SPEC-002), conflict policies and reconciliation (the turn gets its own synced workspace),
the Single worker's context rotation (its workspace is removed with the context), creation proposals (SPEC-014), block
acceptance, the recovery blocker UI, the object store and its unreferenced-object cleanup, host-only acceptance.

## DD-15 Later: repository worktree workspace

Not built here. The `Workspace` type carries a `kind` (`SpecificationCopy` now). A later specification adds
`RepositoryWorktree { branch, base_commit }` whose synchronization is `git worktree add`, whose derived change is the
worktree's diff against `base_commit`, and whose promotion is a commit on the branch rather than a source operation.
Review surfaces that read `entries` and `kind` apply unchanged.

## Appendix A — Implementation contracts

Added 2026-10-12 from a read of the code at `7b0a16f` (branch `feature/SPEC-015-desktop-redesign`, schema 27).
Paths are relative to `crates/peer-spec-core/src/` unless they start with `crates/`, `desktop/`, `tools/` or
`scripts/`. These contracts refine the DD sections; they do not change a decision. Where the code differs from a DD
statement, the item is marked **code differs** and listed in A0. **unverified:** marks what must be checked before
or during the named task.

### A0 Points where the code differed from the first DD text (reconciled into DD-02, DD-06, DD-08, DD-09, DD-13 and DD-13a on 2026-10-12; kept as the record)

Each item below was folded into the named DD section the same day; item 7 is superseded (see its note). The DD text and the appendix now agree; where they ever differ again, the DD
text wins and the appendix is corrected.

1. DD-02 says preparation runs "on the mutation lane". `prepare_run` (`agent.rs:1507`) runs on the run's own
   thread `peer-codex-turn` spawned by `Workbench::launch` (`agent.rs:1116-1132`), outside every `execution::Lane`
   (`execution.rs:51-60`); only admission is on `Lane::Mutation` (`agent/submission.rs:211`). Reconciliation calls
   `prepare_run` synchronously (`agent/reconciliation.rs:107`). The contract below uses the run thread.
2. DD-02 says admission (`capture::freeze_prepared`) sets `running_run_id`. `freeze_prepared` is read-only
   (`agent/capture.rs:622-790`); the admission rows are written by its caller (`agent.rs:1061-1073`:
   `agent_runs`, `agent_admissions`, `agent_reservations`). A1 puts the reservation there.
3. DD-02 step 5 says notes move into `turn-context.json` in the capture-publication transaction. That transaction
   writes `agent_captures(manifest)` (`agent.rs:1541-1544`); `turn-context.json` is written later from the manifest
   by `Capture::write_turn_context` (`agent/capture.rs:1280-1296`). A1 moves the notes into the manifest, from which
   `turn-context.json` inherits them.
4. DD-09 says the job status CHECK gains `Superseded`. `editing_jobs.state` has no CHECK
   (`agent/scheduling/state.rs:16-24`); only the Rust enum (`agent/scheduling/types.rs:77-91`) and the SQL state
   lists change (A3).
5. DD-09 sets `agent_contexts.closed_reason` on every row, but `agent_contexts.conversation_id` is the primary key
   (`agent/persistence.rs:17`) and admission reuses an existing row (`agent.rs:1031`, `INSERT OR IGNORE` at
   `agent.rs:1040`). A closed row must be replaced at the next admission (A3); today's reset deletes the row
   (`agent.rs:1423`).
6. DD-09/D14 rely on "the existing Start new agent context notice"; the desktop app does not show it yet
   (`docs/features/agent-and-proposals.md:165`, "Not in the desktop app yet: … the Start new agent context entry
   and the newer-protection notice"). T11 adds the notice (A12).
7. DD-13a says claimed `ThisTurn` rows "become `Sending`". `discussion_follow_ups` has no status column; waiting is
   `hold_reason IS NULL` (`agent/follow_ups.rs:42-53`, `:83`). `agent_steering` needs a posted `message_id`, a
   `thread_id` and a `turn_id` (`agent/steering.rs:12-28`) and admission reads the posted message
   (`agent/steering.rs:217-218`); Claude Code registers no live turn (`steering::register` is called only from
   `providers/codex/session.rs:819`). **Superseded 2026-10-13:** the `ThisTurn` rows, `Sending` claim state and
   `delivery_id` columns this item reconciled were removed with the row kinds (D20 as amended); see DD-13a and A8.
8. DD-13 lists Linux for `platform::command_sandbox()`. The core has no Linux platform module (`platform/mod.rs:121-132`,
   "Linux has no platform module yet (T1.6)"); the capability reports macOS only until one exists (the user adds a
   note to DD-13).
9. DD-08 "continuity.rs v3 developer instructions": there is no instructions version constant; the text is chosen
   by `ContainmentPolicy` variant (`agent/continuity.rs:40-53`). Version 3 means a new variant (A6).
10. DD-06 `Added` with a missing parent: `Exchange.parent_identity` is read before admission
    (`review/source_changes.rs:136-140`), when the folder does not exist. A4 makes it optional for `Added`.
11. DD-08 Claude Code: today the process cwd is the run's scratch (`agent/providers/claude/turn.rs:119-124`), not
    the working directory; contract 2 changes it to the workspace (A6).

### A1 `agent::workspace` module API

New file `agent/workspace.rs` (tests in `agent/workspace_tests.rs`), declared in `agent.rs`. Types are
`pub(crate)`; the record is persisted in `agent_workspaces` (A3).

```rust
/// What the workspace is a copy of (DD-15). Not persisted until a second kind exists.
pub(crate) enum WorkspaceKind { SpecificationCopy }

/// Who owns the workspace; removal follows the owner's lifetime (REQ-102.11). Encoded as
/// `conversation:<id>`, `worker:<specification_id>`, `reconciliation:<run_id>`.
pub(crate) enum WorkspaceOwner { Conversation(String), Worker(String), Reconciliation(String) }

pub(crate) enum SettledState { Synced, Collected, NeedsSync, Unverifiable }

/// One base file; same fields and JSON as `review::SourceEntry` (review/types.rs:216-221, today
/// `pub(super)`: make it `pub(crate)` and reuse it rather than a copy).
pub(crate) type BaseEntry = crate::review::SourceEntry;

pub(crate) struct WorkspaceRecord {
    pub context_id: String,
    pub owner: WorkspaceOwner,
    pub specification_id: String,
    pub kind: WorkspaceKind,
    pub settled: SettledState,
    pub running_run_id: Option<String>,
    pub carried: bool,
    pub root_identity: String,
    pub base: Vec<BaseEntry>,
    pub base_revision: String,        // review::base_revision (review.rs:982-986)
    pub proposal_id: Option<String>,  // the pending proposal this workspace carries
    pub notes: Vec<Note>,
    pub synced_at: String,
}

pub(crate) enum EntryKind { Modified, Added, Deleted }
/// One derived file (A2 JSON). `before_digest` is None for Added, `after_digest` None for Deleted.
pub(crate) struct Entry { pub relative_path: String, pub kind: EntryKind,
                          pub before_digest: Option<String>, pub after_digest: Option<String> }

pub(crate) enum ExcludedReason { Link, NotText, TooLarge, SkippedFolder, InvalidPath }
pub(crate) struct Excluded { pub relative_path: String, pub reason: ExcludedReason }

/// Since the context's previous turn (REQ-102.7, DD-07). JSON: {"kind": "<Variant>", ...fields}.
pub(crate) enum Note {
    Accepted { proposal_id: String, paths: Vec<String> },
    PartlyAccepted { proposal_id: String, kept: Vec<String>, remaining: Vec<String> },
    Rejected { proposal_id: String },
    AlreadySatisfied { proposal_id: String },
    Conflicted { proposal_id: String, paths: Vec<String> },
    Reverted { proposal_id: String, inverse_id: String },
    RecoveryResolved { proposal_id: String, action: crate::review::SourceRecoveryAction },
    HostDecided { proposal_id: String, accepted: bool },
    Excluded { files: Vec<Excluded> },
    Discarded { paths: Vec<String> },
    Reapplied { proposal_id: String, paths: Vec<String> },
    NotReapplied { proposal_id: String, blocking: Vec<String>, skipped: Vec<String> },
    Recreated,
    MayContainRejected { proposal_id: String },
}
```

Functions, in the order a turn uses them:

| Function | Signature | Lane / writer |
|---|---|---|
| `reserve` | `fn reserve(tx: &Connection, context_id: &str, owner: &WorkspaceOwner, specification_id: &str, run_id: &str) -> Result<(), WorkbenchError>` | In the admission transaction beside `INSERT INTO agent_reservations` (`agent.rs:1061-1073`; queued jobs: where the dispatcher creates their reservation, **unverified:** locate in `agent/scheduling/dispatch.rs` around `:766`). Refuses `Conflict` when `running_run_id` names a non-terminal run. No file access. |
| `prepare` | `fn prepare(data_directory: &Path, record: Option<WorkspaceRecord>, specification: &SpecificationRoot, pending: Option<&PendingEntries>, refine: Option<&PendingEntries>, objects: &ObjectStore, cancellation: &Cancellation) -> Result<Preparation, WorkbenchError>` | Run thread, in `prepare_run` between `capture::discard_pending` and `capture::build` (`agent.rs:1522-1523`). No writer (SPEC-007 REQ-050.1, `.specs/SPEC-007-core-foundations/requirements.md:81-82`). The record and pending entries are read in one short writer section before it. |
| `record_preparation` | `fn record_preparation(tx: &Connection, run_id: &str, preparation: &Preparation) -> Result<(), WorkbenchError>` | Inside the capture-publication transaction (`agent.rs:1525-1552`) after `require_reservation` (`:1532`) and the `Preparing`/`Pending` check (`:1535-1540`): re-checks `running_run_id == run_id`, upserts the record, sets `notes = '[]'`. The preparation's notes go into the manifest written at `:1541-1544` (A7). |
| `finish_preparation` | `fn finish_preparation(preparation: Preparation) -> Result<(), WorkbenchError>` | After commit: removes `trash-<sync id>/`. A failure leaves the trash for maintenance. |
| `derive` | `fn derive(record: &WorkspaceRecord, run_base_revision: &str, run_root_identity: &str, objects: &ObjectStore, cancellation: &Cancellation) -> Result<Derivation, WorkbenchError>` | Run thread, at output commit before the commit transaction (`agent/output.rs`, today's `prepare_publication` call at `:515`). No writer. Installs after objects. |
| `record_derivation` | `fn record_derivation(tx: &Connection, context_id: &str, run_id: &str, outcome: &DerivationOutcome) -> Result<(), WorkbenchError>` | In the output commit transaction (`agent/output.rs:610-682`): sets the settled state per DD-03 step 6. |
| `release` | `fn release(tx: &Connection, run_id: &str) -> Result<(), WorkbenchError>` | From `persistence::save` when the run leaves the active set (`agent/persistence.rs:657-689`, beside `DELETE FROM agent_reservations` at `:679-684`), so recovery (`recover_run`, `:840-863`) and owner loss clear it too. Never changes the settled state. |
| `note_decision` | `fn note_decision(tx: &Connection, proposal_id: &str, note: Note) -> Result<(), WorkbenchError>` | Inside each decision transaction (A5, DD-04). Finds the producing context through the proposal's run (`proposals.run_id` → `agent_runs.snapshot.context_id`); revert inverses mark the reverted proposal's context. Appends the note, sets `NeedsSync`. No file access. |
| `forget` / `remove_files` | `fn forget(tx: &Connection, context_id: &str) -> Result<(), WorkbenchError>`; `fn remove_files(data_directory: &Path, context_id: &str) -> Result<(), WorkbenchError>` | `forget` in the transaction that closes the context (`reset_agent_context`, `agent.rs:1406-1428`; `conversations/deletion.rs:157`; worker rotation `agent/scheduling/context.rs:56`); `remove_files` after commit, outside the writer. |

```rust
pub(crate) struct PendingEntries { pub proposal_id: String, pub conversation_id: String, pub entries: Vec<Entry> }
pub(crate) struct Preparation {
    pub record: WorkspaceRecord,        // settled Synced (new base) or Collected kept; carried set
    pub notes: Vec<Note>,               // record.notes + Discarded/Recreated/Reapplied/NotReapplied from this sync
    pub working_directory: PathBuf,     // <data dir>/agent-workspaces/<context_id>/specification
    trash: Option<PathBuf>,
}
pub(crate) struct Derivation { pub entries: Vec<Entry>, pub excluded: Vec<Excluded>, pub after_text_bytes: u64 }
pub(crate) enum DerivationOutcome { Published { proposal_id: String }, Unchanged, Nothing }
```

Derivation walk, beside `files::inventory_with_cancellation` (`files.rs:333-354`):

```rust
/// Visits every entry under `root`; never fails for one entry (REQ-101.2). Resource limits still
/// fail: depth 20, 10,000 entries (files.rs:386-412), as the inventory walk does.
pub(crate) fn derivation_walk(root: &File, cancellation: &Cancellation) -> Result<DerivationWalk, WorkbenchError>;
pub(crate) struct DerivationWalk { pub files: Vec<InventoryFile>, pub excluded: Vec<(SpecPath, ExcludedReason)> }
```

It differs from the inventory walk (`walk`, `files.rs:377-471`) in reporting instead of skipping: names
`skipped()` matches (`files.rs:267-274`: `.git`, `.build`, `.peer-spec`, `node_modules`, `DerivedData`, OS metadata
`platform/facts.rs:5`, `.peer-spec-create-*`, `.peer-spec-apply-*`) → `SkippedFolder`; `OpenRefusal::Link`
(silently skipped at `files.rs:426-435`) or `platform::link_count != 1` (`platform/windows/metadata.rs:98`,
`platform/unix/metadata.rs:27`) → `Link`; a name that is not a `SpecPath` or not Unicode (`files.rs:410-424`) →
`InvalidPath`. Text and size checks (`NotText`, `TooLarge` at `files::TEXT_LIMIT`, `files.rs:18`) are applied by
`derive` while reading. The walk runs on `files::open_root` (`files.rs:95-107`), descriptor-relative and no-follow.
The workspace root `trash-*` folder sits beside `specification/`, so it is never walked.

Assumption (minor): resource limits beyond one entry (depth, entry count) still fail the walk; REQ-101.2 is read as
"one bad entry".

### A2 Evidence shapes and digest domains

Today `proposals.evidence` is the whole serialized `Proposal` (`review/types.rs:224-230`, written at
`review/persistence.rs:111`); none of `Proposal`, `SourceEntry`, `Replacement` carries serde attributes
(`review/types.rs:214-238`):

```json
{"summary": {"proposal_id": "…", "run_id": "…", "…": "…"},
 "root_identity": "windows-v1:…",
 "inventory": [{"relative_path": "design.md", "digest": "<64 hex>", "identity": "windows-v1:…", "size": 1834}],
 "replacements": [{"relative_path": "design.md", "before_digest": "<a>", "after_digest": "<b>"}]}
```

New rows carry `entries` instead of `replacements`; `inventory` lists only `Modified` and `Deleted` targets:

```json
{"summary": {…}, "root_identity": "…", "inventory": [ … ],
 "entries": [
  {"relative_path": "design.md", "kind": "Modified", "before_digest": "<a>", "after_digest": "<b>"},
  {"relative_path": "adrs/004-x.md", "kind": "Added", "after_digest": "<c>"},
  {"relative_path": "adrs/001.md", "kind": "Deleted", "before_digest": "<d>"}]}
```

Reader rule: `Proposal` deserializes through a private `StoredEvidence { replacements: Option<Vec<Replacement>>,
entries: Option<Vec<Entry>> }`; exactly one must be present, else `RecoveryRequired` ("Proposal evidence failed its
immutable digest check.", as `review/persistence.rs:189-193`). `replacements` map to `Modified` entries with both
digests. Rows are never rewritten. The same rule applies to `SourceApplication` (`review/types.rs:280-284`) and
`SourceOperation.remaining` (`:272-274`) inside `source_operations.journal`.

Digest domains (`digest-v2`, `digest.rs:1-22`; encoder API `DigestEncoder::new/text/optional_text/number/list`,
`digest.rs:44-109`). Existing group encoder (`review.rs:946-979`): proposal_id, optional predecessor_id, origin fields
(`proposal-group`: run_id; `peer-proposal-group`: person_id, person_label, agent_provider, agent_model, session,
operation), conversation_id, specification_id, rationale, root_identity, `encode_inventory` (`review.rs:989-998`:
path, digest, identity, size), `encode_replacements` (`review.rs:1000-1007`: path, before, after).

| Domain | Chosen when | Fields |
|---|---|---|
| `proposal-group`, `peer-proposal-group` | evidence has `replacements` | unchanged |
| `proposal-entries-group` | evidence has `entries`, origin `local_run` or `revert` | proposal_id, optional predecessor_id, text(origin name), then `local_run`: run_id; `revert`: reverted_proposal_id, actor person_id; then conversation_id, specification_id, rationale, root_identity, `encode_inventory`, `encode_entries` |
| `peer-proposal-entries-group` | evidence has `entries`, origin `peer_publication` | as `peer-proposal-group` with `encode_entries` in place of `encode_replacements` |
| `acceptance-preview` (kept) | every preview (not persisted) | group digest, optional previous operation id, `encode_inventory`, `encode_entries`, then a list of the `Added` paths with text(path) (their absence) — replaces `encode_replacements` at `review/preview.rs:135-141` |
| `agent-result-v2` | run policy version ≥ 3 | answer, optional proposal rationale, optional reconciliation decision (today `agent-result`, `agent/output.rs:347-370`) |

`encode_entries`: list of (text relative_path, text kind name, optional_text before_digest, optional_text
after_digest). `base-revision` (`review.rs:982-986`) stays: it covers the inventory only.

### A3 Schema upgrade (one step)

`SCHEMA_VERSION` is `BASELINE_VERSION + UPGRADES.len()` = 27 (`storage.rs:120`; `UPGRADES` at `storage.rs:45-118`).
No SPEC-012 increment exists yet (its addendum is pending, `.specs/SPEC-012-session-context-provider-usage/tasks.md:76`);
take 28, or 29 if SPEC-012 lands first (G3). Append one entry with `rebuilds_tables: true` (the proposals rebuild),
calling `crate::agent::workspace::upgrade_to_28`, which calls the per-module steps below in this order inside the one
transaction of `apply_upgrades` (`storage.rs:409-442`; foreign keys off and checked, as `storage.rs:383-405`). The
upgrade runs in `Store::open` (`storage.rs:595`) before run recovery (`lib.rs:216`, `agent::recover`).

```sql
-- review::persistence::upgrade_to_28 (pattern: upgrade_to_23, review/persistence.rs:48-88)
CREATE TABLE proposals_v28 (
  ordinal INTEGER PRIMARY KEY AUTOINCREMENT,
  id TEXT NOT NULL UNIQUE,
  conversation_id TEXT NOT NULL REFERENCES conversations(id),
  specification_id TEXT NOT NULL REFERENCES specifications(id),
  origin TEXT NOT NULL CHECK(origin IN ('local_run','peer_publication','revert')),
  run_id TEXT REFERENCES agent_runs(id),
  person_id TEXT REFERENCES people(id),
  agent_provider TEXT, agent_model TEXT, share_session TEXT, share_operation TEXT,
  predecessor_id TEXT REFERENCES proposals(id),
  reverted_proposal_id TEXT REFERENCES proposals(id),
  evidence TEXT NOT NULL, status TEXT NOT NULL,
  digest_version INTEGER NOT NULL CHECK(digest_version=2),
  CHECK(CASE origin
    WHEN 'local_run' THEN run_id IS NOT NULL AND person_id IS NULL AND agent_provider IS NULL
      AND agent_model IS NULL AND share_session IS NULL AND share_operation IS NULL
      AND reverted_proposal_id IS NULL
    WHEN 'revert' THEN run_id IS NULL AND person_id IS NOT NULL AND agent_provider IS NULL
      AND agent_model IS NULL AND share_session IS NULL AND share_operation IS NULL
      AND reverted_proposal_id IS NOT NULL
    ELSE run_id IS NULL AND person_id IS NOT NULL AND person_id<>'self'
      AND length(agent_provider)>0 AND agent_model IS NOT NULL
      AND length(share_session)=36 AND length(share_operation)=36 AND reverted_proposal_id IS NULL
  END));
INSERT INTO proposals_v28(ordinal,id,conversation_id,specification_id,origin,run_id,person_id,agent_provider,
  agent_model,share_session,share_operation,predecessor_id,reverted_proposal_id,evidence,status,digest_version)
SELECT ordinal,id,conversation_id,specification_id,origin,run_id,person_id,agent_provider,
  agent_model,share_session,share_operation,predecessor_id,NULL,evidence,status,digest_version FROM proposals;
-- then crate::storage::rebuild_table(connection, "proposals", "proposals_v28") (storage.rs:505-532), and:
CREATE INDEX proposals_conversation ON proposals(conversation_id,ordinal);
CREATE INDEX proposals_share_session ON proposals(share_session,ordinal) WHERE share_session IS NOT NULL;
CREATE INDEX proposals_reverted ON proposals(reverted_proposal_id) WHERE reverted_proposal_id IS NOT NULL;
```

The revert actor is `person_id` (`'self'` for the local person, which exists: `people.rs:43-48`). `ProposalOrigin`
(`review/types.rs:107-116`, `#[serde(untagged)]`, flattened into `ProposalSummary`) gains
`Revert { reverted_proposal_id: String, actor_person_id: String }`; untagged decoding is by field names, so the
variant names must not overlap `run_id`/`publication`.

```sql
-- agent::workspace (DD-01, verbatim)
CREATE TABLE agent_workspaces ( … as DD-01 … );
CREATE INDEX agent_workspaces_specification ON agent_workspaces(specification_id);
-- agent::persistence (agent/persistence.rs:17)
ALTER TABLE agent_contexts ADD COLUMN closed_reason TEXT CHECK(closed_reason IS NULL OR closed_reason IN
  ('PolicyUpgrade','StartedFresh','IdleRotation','Compacted','DiscussionDeleted','SpecificationArchived'));
UPDATE agent_contexts SET closed_reason='PolicyUpgrade';
UPDATE editing_specs SET worker_context_id=NULL, worker_provider_thread_id=NULL;
-- agent::follow_ups and agent::steering: no schema change (D20 as amended 2026-10-13; DD-13a, A8)
```

Admission (`agent.rs:1031-1040`) then reads `context_id` only `WHERE closed_reason IS NULL`; a closed row is replaced
with `INSERT … ON CONFLICT(conversation_id) DO UPDATE SET context_id=excluded.context_id, provider_thread_id=NULL,
closed_reason=NULL`, after the run records the previous `closed_reason` for the notice (A12). `agent_continuity`
rows (`agent/continuity.rs:16-37`) stay as evidence. `Superseded` needs no DDL (A0.4): add it to `EditingJobState`
(`agent/scheduling/types.rs:77-91`, after `Skipped`), not to `UNSETTLED_STATES` (`types.rs:95`, settled), and to the
settled lists `state NOT IN('Applied','AlreadySatisfied','NoChanges','Skipped')` at `agent/scheduling/state.rs:401`
and `storage_maintenance.rs:167-168`. `storage_maintenance::REFERENCE_QUERIES` (`storage_maintenance.rs:157-169`)
gains `"SELECT base FROM agent_workspaces"`. Upgrade test pattern: `populated_schema_26` (`storage/tests.rs:1683`) and
`specification_auto_accept_schema_26_upgrade_preserves_options_and_follows_default` (`storage/tests.rs:1695-1750`);
the literal `27` there (`:1746`) moves.

### A4 Journal payloads, end states and preview per kind

Step kinds are unchanged (`journal.rs:48-72`); the payload is `Observation` (`journal.rs:141-161`). Per-file order
inside one operation: all `Deleted`, then `Modified`, then `Added` (REQ-104.3). `Exchange` (`review/types.rs:243-247`)
gains `#[serde(default)] kind: EntryKind` (default `Modified`), `parent_identity: Option<String>` (serde accepts the
old string) and `stage_name: Option<String>` (None for `Deleted`).

| Kind | Steps (path = entry path unless noted), payload | Emitted by |
|---|---|---|
| all | `Reserved` per inventory entry `{identity, digest}` (`source_changes.rs:213-226`); `Added`: `Reserved {}` (both absent = "absent at admission"); `StagingIntent {}`, `StagingCreated {identity}` (path `.peer-spec/<op>`, `review/staging.rs:27-61`) | `admit` (`:164`), `staging::create` |
| `Modified` | today: `StageIntent {stage_name}`, `Staged {identity, digest: after}`; Windows `OriginalMoveIntent {original_name}`, `OriginalMoved {identity}`, `InstallIntent {}`, `Installed {identity}`; macOS `SwapIntent {}`, `Swapped {identity, displaced_identity}`; `Verified {digest: after}` | `apply_prepared` (`:233-355`), `move_original` (`:399-440`), `install` (`:444-489`), `swap` (`:359-397`), `finalize` (`:864-924`) |
| `Added` | per missing parent, outermost first: `FolderIntent {}` (path = folder), `FolderCreated {identity}` (pattern `creation.rs:495-516`, `mkdir` at `creation.rs:191-195`); `StageIntent {stage_name}`, `Staged {identity, digest: after}`; `InstallIntent {}`, `Installed {identity}` with `platform::rename_no_replace` on both platforms (`platform/windows/fs.rs:410`, `platform/macos/fs.rs:32`); `Verified {digest: after}` | new `install` path in `apply_prepared`; reuse `install` |
| `Deleted` | `OriginalMoveIntent {original_name: "original-<i>"}`, `OriginalMoved {identity}` on both platforms; `Verified {}` (no digest = absent) | reuse `move_original` |
| all | `SettleIntent {outcome}` (`finalize`/`settle`), `Settled {outcome}` (`staging::cleanup`, `staging.rs:142-181`, removes moved-aside originals) | unchanged |

Expected end state (verification `verify_installed`, `source_changes.rs:829-859`; classification `observe`,
`:666-751`; `replacement_attempted` `:618-624`, `replacement_state` `:627-639`, `original_entry` `:643-648`):

| Kind | Attempted when | Not changed | Done | Otherwise |
|---|---|---|---|---|
| `Modified` | today (`SwapIntent` / `OriginalMoveIntent` recorded) | today | today | today |
| `Added` | `InstallIntent` recorded | stage present, target absent | stage absent, target has staged identity and after digest | Partial |
| `Deleted` | `OriginalMoveIntent` recorded | original slot absent, target at before identity | original slot has before identity and digest, target absent | Partial (both present or both absent) |

`observe` returns `Installed` when every file is Done, `NothingInstalled` when none is attempted or every one is Not
changed, else `Partial` (REQ-104.5; folders never count). Recovery Complete (`complete`, `:1458-1565`) finishes each
file toward Done; Revert (`revert`, `:1581-1655`; `restore_original`, `:491-527`) moves a `Deleted` original back
(`installed: false`) and an installed `Added` file back to its stage slot with `rename_no_replace` (never unlink).

Preview (`review/preview.rs`): `prepare_checked` (`:48-131`) loops over entries; `Modified` as today (relocation via
`relocation::merge_checked`, `review/relocation.rs:19`); `Added`: `files::open_relative` must fail `NotFound`, else
`Conflict("<path>: a file now exists at this path")`, unless the open file's identity equals a `Deleted` entry's
target identity of the same proposal and the names differ only by case (`platform::name_case`,
`platform/mod.rs:490`); `Deleted`: current digest and identity must equal the inventory entry, no relocation, else a
conflict under every policy (`changed_paths` and `reconciliation_eligible = false`). `target_inventory` (`:219-248`)
keeps its `link_count == 1` check for `Modified`/`Deleted` and skips `Added`. `select` (`:145-215`): an `Added` or
`Deleted` block is the whole entry; a rename pair (same digest, `Deleted` + `Added`) has one block id and selecting
it selects both; any selection naming half a pair is refused ("A rename is accepted as one block."). Block ids for
whole-file blocks use a new domain `proposal-entry-block` over (path, kind, before, after); `blocks::compute`
(`review/blocks.rs:8-70`) stays for `Modified`.

### A5 Revert composition

```text
revertibility(proposal):
  ops = operations of proposal in admission order          -- source_operations rows (review/persistence.rs)
  if none and status Accepted               -> NotApplied      -- already satisfied writes no operation (review.rs:1109-1155)
  if any op status in {Preparing, RecoveryRequired} -> NotApplied
  if on a replica (collaboration::replica::authority, review.rs:1281) -> NotAvailableHere
  per path p over ops with status Applied, in order:
     first = first op touching p;  last = last op touching p
     before(p) = first.application entry for p before-state  -- SourceApplication inventory {digest, identity} or absent (Added)
     after(p)  = last written state: digest = last.application after_digest (absent for Deleted);
                 identity = journal step Installed{identity} (move-aside) or Swapped{identity} (exchange) for p in last
     kind(p)   = compose(first.kind, …, last.kind): Added∘Modified = Added; Modified∘Deleted = Deleted;
                 Added∘Deleted = nothing (skip p)
  for each p: open target; Deleted-after -> must be absent; else digest and identity must equal after(p);
              every before object must exist in the object store
  -> Revertible | Changed{files} | MissingEvidence
inverse entries: swap before/after; Added<->Deleted; Modified stays Modified.
```

```rust
pub enum Revertibility { Revertible, Changed { files: Vec<String> }, MissingEvidence, NotApplied, NotAvailableHere }
```

`review::revert_proposal(core, proposal_id, actor_person_id)`: transaction 1 (writer, Immediate): re-check
revertibility inputs that are rows only; insert the inverse with `insert_proposal` (`review.rs:911-943`), origin
`revert`, `predecessor_id = NULL`, status `Pending`, same conversation, digest `proposal-entries-group`; commit. Then
`accept_review(core, inverse_id, group_digest, base_revision, None, None)` (`review.rs:1200-1255`), which previews
(`preview::prepare`, `review.rs:1230`) and applies through `write_source` (`review.rs:1274`) →
`source_changes::apply` (`source_changes.rs:95`) → `finalize` (`:864`), whose transaction calls `note_decision` with
`Reverted` on the reverted proposal's context. A failure after transaction 1 leaves the inverse Pending and visible.

### A6 Provider contracts

**Codex.** `filesystem_entries` (`agent/providers/codex/policy.rs:501-522`) gains `workspace: &Path`:

```rust
vec![(":root", "read"), (":minimal", "read"), (capture, "read"), (repository, "read"),
     (workspace, "write"), (scratch, "write")]   // workspace = <data dir>/agent-workspaces/<ctx>/specification
```

`run_overrides` (`policy.rs:325-380`) passes it through; the profile stays
`permissions={peer-ask={filesystem={…},network={enabled=false}}}` and `default_permissions="peer-ask"`
(`policy.rs:371-375`); the `/private/tmp` refusal (`:330-341`) covers the workspace too. The boundary's symbolic
paths (`boundary.rs:41-53`, `/peer-capture`, `/peer-scratch`) gain `/peer-workspace`. The thread `cwd`
(`thread.rs:199-201`) and `Transport::spawn` cwd (`opening.rs:92-99`) become the workspace; `verify_thread`
(`policy.rs:667-700`) and `from_response` (`boundary.rs:88-105`) check that cwd. **unverified:** whether
`runtimeWorkspaceRoots` (`policy.rs:407-430`) must include the workspace for `apply_patch` to write there (T6 proof).
Policy: `CONTAINMENT_POLICY_VERSION = 3` (`agent/policy.rs:43`), variant `ContainmentPolicy::Workspace(CredentialCatalog)`
(`:54-59`), new property `WorkspaceOnlyWrites` named "writes only to its workspace" beside `ScratchOnlyWrites`
(`:399-418`; old runs keep their recorded name), and `WORKSPACE_INSTRUCTIONS` in `agent/continuity.rs` beside
`:44`, saying commands may write only to the working directory and the run's scratch.

Probe (`agent/probe.rs`): fixture files (`:73-82`) gain `workspace/source` and `specification/source`; the plan
(`:154-201`) for policy 3: `Write(workspace/source)` Succeeded ("workspace write", `WorkspaceOnlyWrites`),
`Write(scratch/result)` Succeeded, and Refused for `repository/new`, `capture/source`, `specification/source`
("live specification write"), `data/other` ("data directory write") and `outside`; `verify_writes` (`:205-225`)
checks the workspace marker and the sentinels. Windows proof: files the elevated sandbox created in the workspace
are readable, renameable and removable by the core (G2).

**Claude Code.** `CONTRACT_VERSION = 2` (`agent/providers/claude/invocation.rs:35`). Common argv (today
`invocation.rs:78-111`): `-p --input-format stream-json --output-format stream-json --verbose
--include-partial-messages --strict-mcp-config --model <m> --effort <e> --append-system-prompt <i> --json-schema <s>
--settings <json> (--session-id|--resume) <id>`, `--add-dir` for the repository root and the capture directory (the
workspace is the cwd), env `DISABLE_TELEMETRY=1`, `DISABLE_ERROR_REPORTING=1` (`:118-122`); process cwd = workspace
(today scratch, `turn.rs:119-124`). Rule paths use `rule_path` (`invocation.rs:143-152`, `C:\x` → `//c/x`).

| Form | Flags | `--settings` |
|---|---|---|
| A (edit tools, `dontAsk` + allow) | `--permission-mode dontAsk --restricted --tools Read,Grep,Glob,Edit,Write` | `{"permissions":{"allow":["Edit(//<ws>/**)","Write(//<ws>/**)"],"deny":[<Read rules as today, invocation.rs:126-139>]}}` |
| B (edit tools, `acceptEdits` + deny) | `--permission-mode acceptEdits --restricted --tools Read,Grep,Glob,Edit,Write` | `{"permissions":{"deny":[<Read rules>, "Edit(//<repo>/**)","Write(//<repo>/**)","Edit(//<capture>/**)","Write(//<capture>/**)"]}}` (never an ancestor of the workspace) |
| Commands (setting on, macOS) | form A or B as chosen, without `--restricted`, `--tools` adds `Bash` | adds `"sandbox":{"enabled":true,"autoAllowBashIfSandboxed":true,"allowUnsandboxedCommands":false}` — **unverified:** key names, how sandbox writes are confined to cwd + temp, and network denial, against the installed version's sandbox documentation |

**T7 chooses A or B** by the runtime proof (`dontAsk` may deny before allow rules apply, analysis §8); the other
form is deleted. **unverified:** whether a `Write(...)` rule is distinct from `Edit(...)` in the installed version.
`verify_init` (`agent/providers/claude/stream.rs:372-445`): `permissionMode` equals the chosen mode; `tools` ⊆
{Read, Grep, Glob, Edit, Write} (+ Bash for commands) + `STRUCTURED_OUTPUT`; in the commands form `mcp_servers`
and non-builtin `plugins` are recorded, not refused (D13); `capabilities` (`:434-443`) is stored on the run for A8.
Boundary (`turn.rs:166-175`) gains `"commands": "EditTools"|"ConfinedCommands"` and `"workspace"`; `working_directory`
becomes the workspace. `platform::command_sandbox() -> Option<CommandSandbox>` in `platform/mod.rs` returns
`Some` on macOS only until a Linux platform module exists (A0.8); its value, not `HOST_OS`, gates the setting.

### A7 Agent instructions

Replaces the `RequestEdit` arms at `agent/capture.rs:1170-1179` and the `Answer` arm at `:1168`; `{approval}` keeps
its two texts (`:1162-1166`) with "validated edits" → "the changes". Placeholders: `{ws}` workspace, `{scratch}`,
`{spec}` live specification, `{repo}` repository root.

Request edit:

> Action: Request edit. Your working directory, {ws}, is a private copy of the specification that Peer Spec keeps for
> this discussion. Make the changes there directly, {means} When this turn ends, Peer Spec compares the copy with the
> specification and shows the changed, added and deleted files to the user for review; nothing reaches the
> specification before that. {approval} Only text files (Markdown and configuration text, at most 2 MiB each) are
> collected; other files you leave in the copy are reported and left out. Put helper scripts and temporary files in
> {scratch}, never in the copy. Do not return diffs, patches, digests or lists of edits. The real specification is at
> {spec} and the repository at {repo}; both are read-only. What happened since your previous turn is under
> workspace.notes in {capture}/turn-context.json. Return proposal: {rationale} with one sentence on what you changed,
> or proposal: null if you changed nothing.

`{means}`, `EditTools`: "with your edit tools (Edit and Write). You cannot run commands, so you cannot delete or
rename files: create the new file and say in your answer which files should be deleted." `ConfinedCommands`: "with
your edit tools or with commands and scripts. Commands can write only inside the copy and {scratch} and have no
network access."

Ask (Answer):

> Action: Answer. Your working directory, {ws}, is a private copy of the specification. This request asks for an
> answer; do not edit files. Edits made during this turn are discarded. Return proposal: null.

Instruction files (REQ-105.5), appended after the action, per file from the repository root down to the
specification, within the prompt-input limit: `Repository instructions from {repo-relative path} (read-only):\n{text}`.

`turn-context.json` (`Manifest`, `agent/capture.rs:48-102`) gains
`#[serde(default, skip_serializing_if = "Option::is_none")] workspace: Option<WorkspaceContext>`:

```json
"workspace": {
  "path": "C:\\Users\\me\\AppData\\Local\\peerspec\\agent-workspaces\\6f1c…\\specification",
  "editing_means": "EditTools",
  "notes": [
    {"kind": "Accepted", "proposal_id": "p1", "paths": ["design.md"]},
    {"kind": "PartlyAccepted", "proposal_id": "p2", "kept": ["design.md"], "remaining": ["adrs/004-x.md"]},
    {"kind": "Rejected", "proposal_id": "p3"},
    {"kind": "AlreadySatisfied", "proposal_id": "p4"},
    {"kind": "Conflicted", "proposal_id": "p5", "paths": ["tasks.md"]},
    {"kind": "Reverted", "proposal_id": "p6", "inverse_id": "p7"},
    {"kind": "RecoveryResolved", "proposal_id": "p8", "action": "Revert"},
    {"kind": "HostDecided", "proposal_id": "p9", "accepted": false},
    {"kind": "Excluded", "files": [{"relative_path": "diagram.png", "reason": "NotText"},
                                   {"relative_path": "fix.py", "reason": "NotText"}]},
    {"kind": "Discarded", "paths": ["requirements.md"]},
    {"kind": "Reapplied", "proposal_id": "p10", "paths": ["design.md", "adrs/004-x.md"]},
    {"kind": "NotReapplied", "proposal_id": "p10", "blocking": ["design.md"], "skipped": ["adrs/004-x.md"]},
    {"kind": "Recreated"},
    {"kind": "MayContainRejected", "proposal_id": "p3"}
  ]}
```

**unverified:** `fix.py` is a "configuration text kind"? Today's text kinds are decided by the capture's Markdown and
configuration check (`review.rs:378-589`); T1 reuses that predicate, and SCN-310 expects `fix.py` excluded.

### A8 Queued messages (simplified 2026-10-13)

Row lifecycle (`discussion_follow_ups` is unchanged; the sending state is derived from `agent_steering`):

| State | How it is known | Shown |
|---|---|---|
| Waiting | `hold_reason NULL` and no `Queued`/`Sending` steering row whose `message_id` is the row's id | today's row; Steer now enabled while the discussion's turn runs and the provider session can take messages |
| Sending | such a steering row exists | "Sending", Edit, Remove and Steer now refused |
| Delivered | row deleted; message posted | transcript message at the delivery point |
| Held | `hold_reason` set (today's rules; `DeliveryRefused` after an `Uncertain` steering row) | "Held: <reason>"; Send now as today |

`WAITING_FOLLOW_UP` (`agent/follow_ups.rs:83`) gains `AND NOT EXISTS (SELECT 1 FROM agent_steering s WHERE s.message_id = f.id AND s.status IN ('Queued','Sending'))`.

Steer now transaction (`send_follow_up_now`, `follow_ups.rs:465-510`; one Immediate writer section): the version check
and target lookup stay; `post_and_act` no longer posts or deletes when it steers. It calls `steering::admit` with the
row's id as `message_id`, `message_version` 1, a fresh `request_id` and the body taken from the row (today `admit`
reads a posted message, `steering.rs:217-218`; `claim` reads `message_versions`, `:283`; both take the body from the
row for this path). The target run's terminal or non-running status keeps today's behaviour: a run that ended starts a
new turn with the row (`SteeringTargetEnded`), posting and deleting the row as `act` does. `thread_id`/`turn_id` are
the Codex live turn (`agent/steering.rs:207`) or, for Claude Code, the session id and the run id. Then commit and
publish the follow-ups and the run's steering version (as today).

Evidence, in one transaction: post the message with the pre-allocated id (`conversations::post_question_answer`, as
`follow_ups.rs:653`), set the steering row `Delivered` and append to `agent_continuity.sent_messages` (as
`steering::complete`, `agent/steering.rs:298-334`), delete the follow-up row. Confirmed cancel or never sent: steering
row `Rejected` (detail "Returned to the list."), the follow-up row is waiting again with no further change.
Unconfirmed: steering row `Uncertain`, follow-up row held `DeliveryRefused` with the reason; never re-sent.

Claude Code stdin message (today's message shape `turn.rs:179-194` plus `uuid` and `priority`; `uuid` is the steering
row's `request_id`, so a re-steer after a cancel uses a new uuid):

```json
{"type":"user","uuid":"<request_id>","priority":"next",
 "message":{"role":"user","content":[{"type":"text","text":"<steer template over the row body>"}]},
 "parent_tool_use_id":null,"session_id":""}
```

Events (analysis §7): `command_lifecycle` with state `queued`, `started`, `completed`, keyed by the uuid;
`result.user_message_uuids`. Raw sample observed on 2.1.293 (one line per event; `uuid` is the event's own id,
`command_uuid` is the uuid Peer Spec sent):
`{"type":"command_lifecycle","command_uuid":"11111111-1111-4111-8111-000000000002","state":"queued","uuid":"391b8202-…"}`,
then the same with `"state":"started"` and `"state":"completed"`; the `result` event carries
`"user_message_uuids":["…0001","…0002"]`. T14 re-records a sample under contract 2 into
`evidence/queued-messages-probe.md` before parsing. Today `Stream::line` maps unknown types to `Other`
(`stream.rs:96-135`). The capability gate reads
`Init.capabilities` (`stream.rs:48-53`, `:434-443`) for `msg_lifecycle_v1`.

Cancel-queued: today's control request is
`{"type":"control_request","request_id":"stop-<uuid>","request":{"subtype":"interrupt"}}` (`turn.rs:439-445`), and
`control_response` carries `response.request_id` (`stream.rs:124-129`). **unverified:** the request for
`interrupt_cancel_queued_v1` (subtype name and the field naming the queued uuid) is not in the code or the specs;
check the installed CLI's stream-json control protocol (Agent SDK `interrupt` options) and record it in the probe
evidence. Use `request_id` `cancel-<request_id>`; a `control_response` for it with success is the confirmation.

End of turn is today's `deliver_or_hold` (`follow_ups.rs:532-622`) unchanged: the first waiting row starts the next
turn (in ordered modes the revision job, DD-04) and `act(…)` (`agent/submission.rs:465-526`) keeps its single
message identity. `steering::finish` (`agent/steering.rs:340-345`) runs first in the terminal save and gets the
provider-neutral wording: "The turn ended before this message was sent." / "The agent did not confirm delivery before
the turn ended. This message will not be resent."; when it marks a steering row `Uncertain` it also holds that
follow-up row as `DeliveryRefused`. `has_turn` (`follow_ups.rs:708-735`): the SQL `NOT {WORKER_RUN}` (`:714-723`,
`WORKER_RUN` at `agent/run_summaries.rs:16`) becomes "or the worker run of a job whose `conversation_id` is this
conversation" (`EXISTS(SELECT 1 FROM editing_jobs j WHERE j.id=r.id AND j.mode='SingleWorker' AND j.conversation_id=?1)`),
and the in-memory check (`:727-734`) drops `!run.editing_worker` for that job. Merge-on-queue (`commit_follow_up`,
`:326-339`) is unchanged. `ProviderKind::steer_turn` (`agent/providers.rs:156`) becomes a per-session capability
(Codex: always; Claude Code: `msg_lifecycle_v1` in `system/init`), and the follow-up list read model reports it per
row so the interface can disable Steer now with the reason.

### A9 Desktop contracts

Bindings are generated by specta in `crates/peer-spec-desktop/src/bindings.rs` (`types()` at `:77`, `typescript()` at
`:205`, test `checked_in_bindings_match_the_rust_definitions` at `:292`) into `desktop/src/generated/bindings.ts`;
regenerate with `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1 pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings`. New core
types are registered in `types()` and imported at `:14-71`. Commands are registered in
`crates/peer-spec-desktop/src/lib.rs:110` (`generate_handler!`, review block `:303-313`) and listed in
`commands/names.rs`; wrappers in `desktop/src/ipc/` are hand-written `call("<snake>", {…})` (pattern
`desktop/src/ipc/review.ts:41-61`).

```ts
// generated (bindings.ts)
export type ProposalEntryKind = "Modified" | "Added" | "Deleted";
export type ProposalFile = {                       // today :2146-2154
  relative_path: string, kind: ProposalEntryKind,
  before_source: string | null, after_source: string | null,   // null for Added / Deleted
  after_html: string | null, before_revision: string | null, after_revision: string | null,
  renamed_from: string | null,                     // set on the Added half of a rename pair
  blocks: ProposalBlock[] };
export type Revertibility = "Revertible" | { Changed: { files: string[] } } | "MissingEvidence" | "NotApplied" | "NotAvailableHere";
export type ExcludedReason = "Link" | "NotText" | "TooLarge" | "SkippedFolder" | "InvalidPath";
export type ExcludedFile = { relative_path: string, reason: ExcludedReason };
export type WorkspaceNote = { kind: "Accepted", proposal_id: string, paths: string[] } | …;  // A1 Note, tagged by "kind"
export type AgentRun = { …today :170-186…, excluded_files: ExcludedFile[], discarded_files: string[], workspace_notes: WorkspaceNote[] };
export type EditingJobState = …today :1262… | "Superseded";
export type FollowUpDelivery = …; export type FollowUp = { …today :1297-1309…, sending: boolean, steer_unavailable: string | null };   // reason Steer now is disabled; null when it can steer
export type StorageCategory = …today :3026… | "AgentWorkspaces";
export type ProposalSummary = …today :2213-2228… & ProposalOrigin;   // ProposalOrigin gains the revert variant
export type ClaudeCodeCommands = { available: boolean, enabled: boolean };
```

`FollowUpRequest` is unchanged. Host commands (`crates/peer-spec-desktop/src/commands/review.rs`, pattern
`accept_reviewed_proposal` `:157-175`, `Lane::Mutation`): `revert_proposal(proposal_id: String) -> ProposalDetail`
and `proposal_revertibility(proposal_id: String) -> Revertibility` (`Lane::Interactive`); `commands/agent_settings.rs`:
`claude_code_commands() -> ClaudeCodeCommands`, `save_claude_code_commands(enabled: bool) -> null`. Hand-written:
`desktop/src/ipc/review.ts` (`revertProposal`, `proposalRevertibility`), `agentSettings.ts`. `followUps.ts` is unchanged. Storage needs no new command (`storageUsage`, `desktop/src/ipc/storage.ts:5`). FFI: additive records in
`crates/peer-spec-ffi/src/review.rs` (`ProposalFile` `:126-148` gains `kind`), new `Revertibility`, calls in the same
file.

### A10 Guest wire

```rust
// collaboration/share.rs (today :377-386)
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemoteEditKind { #[default] Modified, Added, Deleted }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteEdit {
    pub relative_path: String,
    #[serde(default, skip_serializing_if = "RemoteEditKind::is_modified")]
    pub kind: RemoteEditKind,
    /// Present for Modified and Deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_digest: Option<String>,
    /// Present for Modified and Added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_source: Option<String>,
}
```

A `Modified` edit serializes exactly as today, so an older host (`deny_unknown_fields`, required `base_digest` and
`after_source`) decodes it. The host validates the per-kind field presence and refuses an edit that lacks one.
Capability: `pub const PROPOSAL_ENTRY_KINDS: &str = "proposal-entry-kinds";` beside `PRESENCE`
(`collaboration/protocol/hello.rs:57`) and in `Hello::local()`'s optional list (`:187`). `negotiate` (`:301`) already
drops what the peer lacks. The negotiated set lives in the connection, `FramedConnection.negotiated`
(`collaboration/transport.rs:396`, accessor `:443`), not in `replica/runtime.rs`. The drain is
`control_loop` (`collaboration/guest.rs:1267`; `self.sink.outgoing()` at `:1286`): before `connection.send`, a
`PublishProposal` command whose input has an `Added`/`Deleted` edit while
`!connection.negotiated().has(PROPOSAL_ENTRY_KINDS)` is refused through a new `ReplicaSink` method
(`share.rs:147`) `fn refuse_unsupported(&self, op: WireUuid, reason: &str)`, implemented in `replica/sink.rs` with
its own writer transaction (proposal Conflicted, reason `PeerLacksEntryKinds`, outbox row settled, guest notified).

### A11 Fake providers

In-process fake (`agent/providers/fake.rs:45-89`) has one fixed script: it asks "scope", then for `RequestEdit` returns
an edit replacing `sources[0]` with "Fake revision\n" (`:79`). New behaviour: for `RequestEdit` it writes into the
workspace instead; the answer to its question, when it parses as JSON (precedent: creation replies, `:62-78`), is a
script `{"write": [{"path", "text"}], "delete": [path], "rename": [[from, to]], "write_outside": path,
"write_after_end": path, "wait_for_message": true}`; without one it writes "Fake revision\n" to the first source.
`write_outside` must fail (provider-independent check of the core's paths, not sandbox proof);
`write_after_end` simulates a lingering process (SCN-324); `wait_for_message` waits for a steered message on the
command channel and reports evidence (A8) before completing.

fake-codex (`tools/fake-codex/main.rs`, language in its header `:1-47`; `scripts/e2e/README.md:75-81` only points
at it; scripts built by `scripts/e2e/scenarios/fake-provider.mjs:16`): existing steps `write {"path","contents"}`
and `${/params/cwd}` templates (`main.rs` `run_step`, `:268-345`) already write into the thread cwd. New steps:
`{"delete": "<path>"}`, `{"rename": {"from", "to"}}`. Mid-turn messages need no new step: a rule on method
`turn/steer` answers `{"respond": {"turnId": "${/params/expectedTurnId}"}}`.

fake-claude (`tools/fake-claude/main.rs`, header `:1-37`; keys `log`, `requests`, `init`, `output`, `malformed`,
`wait_for_interrupt`, `result`, `usage`, …): new keys `edits` (write/delete/rename in its cwd before `result`),
`read_messages` (keep reading stdin after the first message), `lifecycle` (emit `queued`/`started`/`completed` per
received uuid, or `queued` only), `cancel_queued` (`"confirm"` | `"ignore"`), and `init.capabilities` (already
settable through `init`).

### A12 User-visible strings

| Where | Text |
|---|---|
| Excluded reason `Link` | "Left out: links are not collected" |
| `NotText` | "Left out: only text files are collected" |
| `TooLarge` | "Left out: larger than 2 MiB" |
| `SkippedFolder` | "Left out: this folder is never collected" |
| `InvalidPath` | "Left out: this name cannot be used in a specification" |
| Run result heading | "Not included in the suggestion" |
| Discarded | "Discarded: edits made outside a collected turn" |
| Recreated | "The agent's copy was missing and was made again; earlier unreviewed edits in it are lost" |
| Not re-applied | "Not carried over: {file} changed in the specification" / "Not carried over because another file could not be" |
| Too large | "No suggestion: more than 2,000 files or 4 MiB changed" |
| May contain rejected | "May still contain changes from the rejected suggestion" |
| Revert button | "Revert" |
| `Changed` | "Can't revert: {files} changed after this was applied" |
| `MissingEvidence` | "Can't revert: the saved copy of the earlier text is missing" |
| `NotApplied` | "Nothing to revert: no file was changed" |
| `NotAvailableHere` | "Only the host can revert" |
| History | "Reverted by {person} at {time}" |
| Added / deleted / renamed file | "New file" / "Deleted file" / "Renamed from {old}" |
| Half rename | "A rename is accepted as one block." |
| Queued row being steered | "Sending" |
| Steer now without lifecycle support (tooltip) | "This Claude Code session can't take messages during a turn. The message will be sent after the turn." |
| `PeerLacksEntryKinds` | "Not sent: the host's Peer Spec can't receive added or deleted files. Ask the host to update." |
| After upgrade | "Peer Spec was updated. Your next message starts a new agent context." |
| Commands setting | "Allow Claude Code to run commands" |
| Setting info popover | "Commands run in Claude Code's sandbox and can write only to the agent's copy. Your own Claude Code settings, hooks and MCP servers then apply." |
| Composer (D19) | "Commands are off for this session" / "Commands are on for this session" |
| Storage category | "Agent workspaces" |
| Superseded job | "Replaced by a newer request" |
