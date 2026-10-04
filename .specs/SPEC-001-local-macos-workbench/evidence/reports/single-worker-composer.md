# Simplified composer, selected-mode settings and schema repair

Date: 2026-10-04. Authorized refinement of SPEC-004 after the user reported duplicated worker actions, misleading Agent/Answer behavior, irrelevant controls and a missing dispatcher column.

## Result

- Parallel and Sequential retain Comment / Ask / Agent. Single worker offers Comment / Ask / Submit work; primary Send or Enter submits the exact nonempty draft directly. Refine remains optional. Extra prepare/review/send worker buttons are removed; historical prepared handoffs remain readable.
- Ask is personal and answer-only. Its composer hides source edit approval. Worker submission uses the displayed model/reasoning and cannot steer or stop an unrelated personal Ask. Empty worker drafts cannot resume an older comment.
- A pending switch shows the selected workflow immediately and blocks editing before posting. Existing work retains its effective mode. Captured worker intent/model and durable receipt survive picker changes and retries.
- Worker configuration follows the selected mode in both settings presentations, including pending transitions. Sequential exposes conflict handling without worker context/model/reasoning. Fresh context for every request hides the inactivity timeout. Hidden options remain persisted for later worker use.
- Requests header arrows sit immediately left of its count and act on the selected queued request. They disable at boundaries, for history/Parallel selections, during saves and where dependencies prevent moving. History remains newest first.
- Schema 10 transactionally repairs schema-9 development databases missing `editing_specs.last_dispatch_order`, preserving retained work and existing fairness order. Versions 7/8 also upgrade. Older app builds refuse schema 10; no downgrade is provided. Unsupported-version errors recommend a compatible build or separate data directory rather than deletion. Initial diagnosis inspected the user's database read-only. During actual-app inspection, the review copy unexpectedly reopened against the default directory and automatically upgraded it; the copy was closed and read-only verification confirmed schema 10 and the restored column. The user's existing app was not quit. Future launches must use the matched schema-10 build.

## Compatibility

Persisted composer values (`comment`, `ask`, `agent`) and editing mode/option enums are unchanged. RequestEdit already supports worker queue admission; the native route now uses it directly. Legacy PrepareWorkerRequest captures remain supported. Schema 10 is an intentional database version change; its core, FFI and app ship as a matched build. No external dependency was added.

## Validation

The final complete Apple Silicon build, FFI regeneration, Swift release compilation, packaging and signature verification passed after the Run now production changes. The schema migration suite passed four checks; the final core library passed 227 tests with 11 intentionally ignored fixture/provider checks. Four focused Run now checks cover concurrent execution, atomic refusals, dependencies and interrupted ownership/recovery. Native fixtures use isolated data and paused queues or controlled fixtures; these checks do not establish live-model quality or CPU/energy performance.

Final conversation checks passed:

- `scripts/test-native-conversations.sh --agent-send-only`: direct worker submission, model validation, no implicit delegation, pending-mode edit blocking and preservation of a personal Ask. Its first synthetic running Ask omitted the OS lease and was correctly recovered as interrupted. The corrected fixture holds the production lease before asserting that an independent worker submission preserves the Ask.
- `scripts/test-native-conversations.sh --composer-preferences-only`: saved composer choices survive restart and remain independent from a new discussion.
- `scripts/test-native-conversations.sh --quit-lifecycle-only`: actual native warning, Keep working, cancellation preserving work, confirmed shutdown flushing drafts, idle quit and failed status reads keeping the app open. The rendered warning was inspected.

## Sequential receipt and Run now

An acknowledged Sequential submission shows Queued and its queue position. Run now is a single explicit exception, with a native conflict warning and Cancel as default. It retains the same captured request; it does not change the specification mode or resume other queued jobs. Worker, dependent, stale and pending-transition requests remain ineligible. Captured approval and normal source/provider constraints are preserved.

Native app inspection on the first schema-10 build verified the actual Single worker menu has only Comment / Ask / Submit work, one Send control, and that Ask removes edit approval. Its isolated fixture intentionally has unavailable provider metadata; no live provider was started. Native coordination screenshots verified the refined 900×600 composer and Requests-header arrows. In the final rebuilt review copy, actual Sequential receipts displayed Queued and queue position; the native conflict sheet defaulted to Cancel, and cancellation retained the queued request. That review copy was then closed.

Final mounted proposal checks passed, using the final production sources and one cached driver:

- `scripts/test-native-proposals.sh --sequential-run-now-only`: wide/narrow queued receipts, native conflict warning and default Cancel, cancellation preserving queue/source, same-admission dispatch, dependency and pending-switch guards, and paused sibling preservation. The controlled missing provider produces a retained Failed outcome without a source write. The final assertion checks `NSWindow.defaultButtonCell` rather than treating an accessibility button cell as an NSButton view.
- `scripts/test-native-proposals.sh --editing-coordination-only`: Requests-header arrow position, valid queue reordering/boundaries, disabled historical ordering, selected-mode worker settings including pending Sequential/Parallel, freshness-dependent timeout visibility, settings overlay placement, one primary worker Send and origin navigation preserving another draft. The existing NSTableView delegate warning appears in the fixture without an assertion failure.
- `scripts/test-native-proposals.sh --activity-inline-only`: read-only retained diffs, explicit full review/navigation, no implicit submission/provider start, review-triggered refresh/transition settlement, and old Parallel rejection excluded from ordered queue blocking.

Final rendered captures under [composer refinement](../screenshots/composer-refinement/) were inspected for the narrow worker/Sequential composers, native Run now and quit warnings, Requests arrows, worker settings, pending Sequential settings and selected-request diffs. Native layout assertions verify below-icon positioning; the separate hosted-panel captures exclude the compositor arrow, which was inspected in the rebuilt app's native popover. Main-window captures may omit renderer text while WebKit mounts. No live-model or CPU/energy benchmark claim is made.
