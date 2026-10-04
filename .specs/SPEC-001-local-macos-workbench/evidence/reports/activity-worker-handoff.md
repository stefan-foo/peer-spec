# Activity and explicit worker handoff

Date: 2026-10-03–04. This follow-up implements the user's Activity, mode naming,
navigation and Single worker preparation requests.

The composer receipt shows only Show activity. A refused automatic application
can retain a Failed run status after later manual acceptance; Activity retains
the diagnostic and source result without presenting that historical status beside
the composer.

Activity shows visible local date/time and immutable newest-first admission
history. Queue moves change execution position independently of that history.
Only queued rows support dragging; the selected queued item's detail pane has
up/down arrows, disabled at the corresponding queue boundary. Agent mode is
read-only here and changes in Settings → Agent edits. Presentation names are
Parallel, Sequential and Single worker; stored mode values stay unchanged.
Go to chat reuses checked workbench navigation for attached inline chats and
retains other drafts.

Submit work asks the personal session to prepare a detailed handoff from posted
discussion, corrections, decisions and source context. Preparation is answer-only
and cannot publish source changes or enqueue a worker. Review worker request
copies a completed attributed handoff into an empty composer. Submit to worker
explicitly submits that reviewed draft. Ordinary Single worker discussion turns
remain personal; empty worker submissions cannot replay an older comment. An
unavailable worker submission cannot change Comment mode, arm a worker intent,
or alter the draft.

## Verification

- `scripts/test-core.sh -p peer-spec-core --lib agent::`: 123 passed, 0 failed,
  6 intentionally ignored. Covers handoff capture and source permissions,
  immutable history time/order after queue moves/restart, and existing agent
  lifecycle, scheduling, source and persistence regressions.
- Complete `scripts/build-app.sh`: offline Rust/Swift release build, formatting,
  generated UniFFI bindings, packaging and local signing passed.
- `scripts/test-native-proposals.sh --editing-coordination-only`: passed using
  production views and toolbar at 1280×820 and 900×600, and Activity at 700×520
  and 820×620. Covers native history selection through reorder/revision, visible
  timestamps and chronology, arrow boundaries/movement, read-only mode, Settings
  restart choices, preserved drafts, unavailable Comment-mode submission,
  explicit paused worker admission, prepared handoff review and attached inline
  Go to chat. Canonical CRLF/Unicode source remains unchanged.
- Actual rebuilt application inspected with isolated synthetic paused state:
  Activity layout, repeated row selection, earlier/later arrows and boundary
  disabling, global origin navigation, reviewed handoff draft, composer and
  Settings, and attached inline Go to chat at its highlighted source block.
  The 900-point window keeps full worker button labels and neighboring controls.
  No real model turn or canonical source change was initiated.
- `git diff --check`: passed.

The native harness waits for selected details before acting, uses mounted List
selection for state regressions, and installs its executable atomically. Actual
external mouse clicks separately verified history selection and queue arrows.
Deprecated accessibility and table-selection reentrancy warnings remain in the
native harness. Its immediate inline screenshot precedes renderer paint and is
not retained as visual evidence; the rendered inline result was inspected in the
actual app.

## Compatibility and limits

Frozen inputs add optional submission timestamps. Existing inputs use the exact
triggering message version's recorded time; no database migration is needed.
EditingJob/UniFFI expose time and immutable ordinal. PrepareWorkerRequest adds a
serialized intent, so new handoffs require the matching updated core/FFI/app;
older binaries cannot interpret that intent. Existing admissions remain readable.

Synthetic output verifies the review/submission contract, not live-model handoff
quality. No real provider model turn was selected.

## Retained native captures

- [Activity arrows and dated history](../screenshots/activity-worker-handoff/activity-arrows.png)
- [Narrow worker receipt with loaded model](../screenshots/activity-worker-handoff/worker-receipt-narrow.png)
- [Narrow worker configuration and retained history](../screenshots/activity-worker-handoff/activity-configuration-narrow.png)
