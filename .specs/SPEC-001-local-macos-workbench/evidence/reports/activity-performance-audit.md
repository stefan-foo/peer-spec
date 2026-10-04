# Activity persistence and performance audit

Date: 2026-10-04. Scope: current staged/unstaged agent-coordination changes,
recent native conversation/reader/storage changes, and recent Git history,
including `8f4b50b` (`app v2`). This is a source review, not a CPU, energy or
throughput benchmark. The highest-risk runtime, polling and storage paths were
read directly; it is not an exhaustive performance certification of every diff.

## Corrected in this follow-up

- **Duplicate complete Activity reads during streaming.** Previously each chat's
  300 ms agent poll also refreshed the specification's complete Activity, while
  Activity independently polled every 600 ms. Each refresh decodes retained
  admissions and historical outcomes. `AgentPresentation.swift:457` now polls
  only the relevant run and question state; it refreshes Activity on admission,
  explicit stop and terminal transition. `EditingActivity.swift` (`ensurePolling`) starts its
  one-second poll only while its dropdown is visible, and its `refresh` loads Activity
  questions only while visible. Closing the dropdown stops its polling. Native popup ownership also skips presentation tasks and forced layout for snapshot/selection updates at the same mounted anchor.
- **Activity fails after deleting an older discussion.** Legacy immutable
  admissions have no stored submission timestamp. `agent/capture.rs:222` previously
  required the triggering `message_versions` row, but `conversations/deletion.rs:144` removes
  that row while retaining source provenance and agent admissions. A read-only
  local database inspection found nine affected RequestEdit admissions, all
  lacking that legacy timestamp and belonging to deleted discussions; all 176
  specifications had their matching editing configuration row. This was a
  failed history read, not an attempted save or a missing editing configuration.
  Confirmed deleted discussions now expose an explicitly absent timestamp;
  current admissions retain their timestamp, and malformed live history still
  produces a typed recovery error. Activity displays “Time unavailable” instead
  of inventing a date. The core/FFI timestamp becomes optional and requires
  regeneration of the matched Swift bindings; database bytes are not rewritten.

## Remaining opportunities

1. **An ordered queue waiting for review still wakes about every 150 ms.**
   `agent/scheduling/dispatch.rs:65` repeats `dispatch_editing_head`; `:132` keeps that
   lifetime alive through manual review. Each pass invokes global run recovery
   (`:94`), builds Activity, and opens a writer transaction. Recovery itself
   scans active JSON snapshots and attempts OS leases
   (`agent/persistence.rs:203`). Unchanged review no longer advances queue
   revisions, so this finding concerns repeated reads, locking and wakeups;
   it does not establish repeated disk writes on unchanged transactions.
   A slower review wait is a bounded improvement. Eliminating the wait requires
   explicit wake/notification on accept, partial acceptance, rejection and
   recovery, with cross-instance ownership preserved. Simply exiting that
   dispatcher would strand the next job because only admission and Resume
   currently wake it (`agent/scheduling/commands.rs:228,263`).
2. **Visible Activity still rebuilds historical input repeatedly.**
   `agent/scheduling/state.rs:151` includes all ordered history, while `:203` includes
   up to 100 parallel runs. Each job loads and verifies its immutable admission,
   loads the run, and reads proposal metadata (`:164–199,217–250`). This cost
   grows with ordered history even if only one active row changes. After the
   duplicate/hidden polling fix, a separate compact active-state snapshot and
   paged immutable history could reduce remaining reads. It requires a
   deliberate API/history-loading contract, including queue-order controls and
   consistent newest-first selection; silently truncating history is unsuitable.
3. **Repeated identical provider configuration replaces the settings file.**
   Explicit actions call `AgentSettings.configure` (`AgentPresentation.swift:277`);
   `agent/persistence.rs:89` writes the settings file unconditionally through
   the atomic personal-settings writer. This is an explicit-turn cost, not idle
   background activity. A comparison in the Rust persistence owner could skip
   an unchanged write while retaining authoritative user-edited configuration
   and existing validation. A Swift cache would risk stale external settings.

## Already improved before this follow-up

- `storage_maintenance.rs:145` retains only the current run's cleanup lease;
  inventory no longer holds one descriptor for every removable historical run.
  Removal rechecks eligibility under that lease and the writer transaction.
- `agent/scheduling/dispatch.rs:122` changes queue/job versions only when settlement
  changes, so waiting for review does not continuously invalidate UI controls.
- `agent/runner/session.rs:152` already writes changed streaming previews at a
  200 ms throttle; idle preview passes do not persist unchanged text.
- Reader geometry uses scheduled animation-frame events and cached source
  bounds (`macOS/PeerSpecApp/Features/Reader/Resources/Renderer/renderer.js:1316`), rather than an idle timer.
  Storage inventory/cleanup runs only after explicit Settings operations.

## Validation and limits

- `scripts/test-core.sh -p peer-spec-core scheduling_activity_`: two regression
  tests passed. Deleted legacy history remains readable alongside current
  history and through restart; missing history in a live discussion still
  fails explicitly. No provider or canonical source write is started by these
  tests.
- Rust formatting completed. Native build and GUI validation are recorded by
  the owning follow-up; the audit itself does not establish visual correctness.
- Graph coverage was checked for the relied-on Rust/Swift paths, with direct
  source reads for changed code and the partial Activity parse. No benchmark
  result, live-model effectiveness or complete absence of remaining overhead
  is claimed.

Source paths above are relative to `crates/peer-spec-core/src/` for Rust and
`macOS/PeerSpecApp/Features/Agent/` for Swift unless otherwise stated.

## Mode and quit follow-up

Mode changes settle through existing core lifecycle boundaries without an Activity mutation or a transition timer. A pending switch scans only the relevant specification via existing conversation/run/proposal indexes. Read-only EXPLAIN verified indexed scoping, including source reservations and queued jobs. Quit checks `EXISTS(agent_reservations)` instead of loading every discussion/run snapshot. Inline changes load only for the selected proposal identity/state and use lazy native block presentation.

Core library validation passed 218 tests (nine ignored), followed by 22 focused scheduler checks after the final query/claimed-job refinements. Native verification is recorded in [Activity dropdown evidence](activity-dropdown.md).

## Schema repair follow-up

A separate read-only inspection reproduced `no such column: e.last_dispatch_order` in the dispatcher query. The affected database reported schema 9 while its `editing_specs` table lacked the fairness column; this was an older development layout, not deleted local data or an invalid SQL alias. Schema 10 transactionally adds the missing column with an initial order of zero and preserves existing values when it already exists. Retained jobs, instructions, reservations and source history remain in place. Older app builds refuse schema 10. Diagnosis inspected the user's actual database read-only. A review-app reopen later used the default directory and applied migration; the copy was closed, and read-only verification confirmed schema 10 and the column. The user's existing app was not quit. Migration tests passed four checks, and the full core library passed 223 tests (10 ignored) before the additional Sequential Run now increment.

## Sequential Run now settlement

Parallel exceptions settle through existing completion/review/recovery boundaries even while their ordered queue is paused. The settlement query excludes verified terminal rows and checks for candidates before opening a writer transaction on an idle path. Candidate reads and changed-state writes then share one immediate transaction. This keeps Run now outcomes and pending-mode activation consistent without adding a polling task. The final core library passed 227 tests (11 ignored fixture/provider checks), including four Run now checks. These results establish behavior, not measured CPU or energy use.
