# Activity dropdown, deleted history and inline pin

Date: 2026-10-04. Authorized follow-up: Agent Send availability, Activity presentation/settings, persisted inline sidebar pin, and a parallel review of recent changes for system overhead.

## Result

Activity opens from the production toolbar in a transient native popover with an arrow, below the icon like Notifications. It retains chronological history beside selected request details. Settings open in a second native popover over the content; Cancel restores the saved draft and a successful Save closes settings. Native presentation waits for toolbar layout and measures content before opening. Worker context, model and reasoning controls belong only to Single worker; execution descriptions replace the explanatory Agent mode text. The toolbar icon has no persistent selected bezel, and queue controls use accessible play/pause icons. The selected request displays retained checked source blocks inline through the existing native diff text component, with full review and origin navigation retained.

A blocked queue names the failed/rejected/cancelled request or required answer, with Show request and an explicit Skip and resume action. Multiple blockers show the number that will be skipped. Historical parallel-session failures are excluded because they have no queue job and cannot be skipped by this operation. Dependent requests remain held. Queue pause diagnostics are hidden in Parallel mode. Settings close only after their own acknowledged Save/default action; unrelated queue commands do not dismiss them.

There is one Agent mode selector for the open specification. Idle changes apply immediately; queued, claimed/running, review and recovery work retains its current mode until settled. New edits wait while the switch is pending; Comment and personal Ask remain available. Rust owns settlement at existing admission, provider, queue and review lifecycle boundaries. There is no mode transition monitor or mutation on Activity reads. Matched FFI uses `mode_change_pending`; legacy stored mode/default bytes stay compatible without a database migration.

Quit uses a bounded read-only reservation check, including worker sessions, before cancellation or draft closure. The warning defaults to Keep working. Cancellation leaves active reservations and editable drafts untouched; confirmed Quit uses the existing stop/join and draft-save gate. Failed status reads remain visible and keep the app open.

The inline chat sidebar pin is saved by Rust in `presentation.json` as `inline_chat_rail_docked`. Older preference files default to an unpinned sidebar. Unrelated preference changes retain the saved pin. No database migration is needed.

The reported no-row error came from reading legacy agent admissions after their discussion/message history was deleted. They remain visible with “Time unavailable”. Missing live history still fails with an explicit recovery error. The optional timestamp changes the core/UniFFI record; the matched app build regenerates Swift bindings. No immutable admissions are rewritten.

Full Activity polling now runs once per second only while the dropdown is visible and there is unsettled work. Personal agent streaming refreshes Activity on admission, explicit stop and completion rather than every 300 ms run poll. See [performance audit](activity-performance-audit.md) for remaining scheduler/history/settings-write opportunities and the limits of this source audit.

## Verification

- `scripts/test-core.sh -p peer-spec-core preferences::tests`: five passed, including older preference compatibility and persisted pin restoration.
- `scripts/test-core.sh -p peer-spec-core --lib agent::scheduling::tests`: Original focused run: 17 passed; one fixture seed intentionally ignored. After live switching changes, 22 final scheduler tests passed. Includes deleted legacy history alongside current admissions through restart, and refusal of missing live history.
- `scripts/test-native-conversations.sh --agent-send-only`: final pending-mode checks passed. Mounted native Ask/Agent Send controls passed the original routing checks; the direct Single worker workflow below supersedes its former personal-Agent behavior. Pending switches block new edits and worker submissions before posting; Comment and personal Ask remain available. Worker selection does not disable the personal session; invalid worker submission preserves drafts; mode selection starts no provider.
- `scripts/test-native-reader-rail.sh --pin-persistence-only`: passed. Actual production pin interaction saves, survives another preference save and a fresh model; unpin survives another fresh model.
- `scripts/test-core.sh -p peer-spec-core --lib`: 218 passed, nine intentionally ignored. Final indexed-query/claimed-dispatch refinements were then covered by the 22 focused scheduler tests.
- Complete Apple Silicon build, FFI regeneration, release compilation, packaging and local signature verification passed.
- `scripts/test-native-conversations.sh --quit-lifecycle-only`: passed, including the actual warning with Keep working, cancellation preserving reservations/drafts, confirmed shutdown saving drafts, idle quit and failed status reads.
- `scripts/test-native-proposals.sh --activity-inline-only`: passed. Mounted selected-request diff is read-only, preserves source/proposal/run identities, and opens explicit full review. Rejecting the pending proposal refreshes Activity and completes its mode switch without manual refresh or another run.
- `scripts/test-native-proposals.sh --editing-coordination-only`: final noninstrumented run passed. Checks below-icon geometry, repeated native dismissal, narrow/wide layouts, settings overlays preserving history, worker-only fields, acknowledged settings Save, idle/pending mode behavior, origin navigation and the explicit Show request/Skip N workflow.
- Final `--activity-inline-only` also passed the rejected Parallel-history regression: manually pausing Sequential mode does not turn an old Parallel rejection into a queue blocker.
- Actual rebuilt review copy: toolbar inspected in light and dark appearance; computer-use interactions opened Activity and its settings, cancelled settings while retaining Activity, selected request details with the keyboard and dismissed with Escape. The separate review app was then closed.

Native fixtures use disposable local state and the production toolbar configuration. The agent-send test starts no live model turn. Actual rebuilt app inspection uses a separately identified application copy and synthetic paused queue, preserving the user's running app and its data. No CPU/energy benchmark or real-provider effectiveness is claimed.

## Rendered evidence

Screenshots under [activity-dropdown](../screenshots/activity-dropdown/) retain actual hosted native panel contents for narrow/wide layouts, worker/parallel settings, inline changes, the blocked queue and quit warning. Native frame assertions verify placement below the triggering icons and unchanged history geometry. The computer-use main-window capture excludes separate popup panels, and hosted-panel captures do not include the compositor arrow; the arrow itself is supplied by native NSPopover. Physical mouse selection was not independently verified by that client; native List selection and keyboard selection passed. One existing NSTableView reentrant delegate warning remains in the coordination fixture, without an assertion failure.
