# Implementation revisions

## Revision 1 — Waiting chats and reliable Send (2026-10-04)

The user clarified that Sequential and Single worker queue a chat, not its individual messages; later instructions and the originating context belong to the same waiting work. Ask continues immediately. This supersedes the earlier trigger-only scope for new ordered admissions while preserving old immutable evidence.

Later explicit submissions now create a superseding immutable admission at the same position, retain skipped/stopped history, and preserve valid prerequisite links. Incompatible legacy dependency graphs fail explicitly. Dispatch and Run now include bounded latest originating-chat context under admitted model, approval and source authority. Older input defaults to the original frozen scope until explicitly updated. No database migration or new dependency is introduced; optional manifest fields and a read-only revision FFI method require a matched regenerated app build.

Native Send retains an independently read selected comment across transcript pages, refreshes corrected versions and shows specific model/reasoning/pending-mode blockers. Pre-post save failure releases its composer choice without discarding text; uncertain message submission retains its identity. Existing waiting chats accept corrections while a switch is pending; first edits in new chats still wait. Queue numbers appear in navigation, inline rails and inline tabs. One shared read-only specification revision check replaces waiting-run/question polling; active personal Ask cannot be starved by a newer queued edit.

Validation complete for this increment: full core library passed 234 tests (11 ignored), the additional bounds/revision regression passed, FFI library passed its one test, and the complete app build/signing passed. Focused native Send/session queue, composer preference restart, Quit and Activity coordination checks passed. Actual rebuilt-app inspection verified numbered global and inline-rail rows and enabled Agent/Ask Send with a retained draft. Inline block-tab badge appearance and a new light/narrow matrix were not separately inspected in this increment. No real-provider effectiveness or CPU/energy benchmark is claimed. See [session queue and Send evidence](evidence/reports/session-queue-send.md).

## Revision 2 — Session Ask exclusion and Stop grace (2026-10-05)

The user replaced same-chat immediate Ask while Sequential editing is scheduled with confirmed dequeue before sending in Ask; selection alone preserves the job. The information notice is visible only in Ask and disappears on return to Agent. The subsequent clarification preserves safe independent Ask in Single worker, and requested queue control from the originating session. Native Stop now targets that session’s ordered job, including Single worker. Rust persists a five-second continuation window and advances eligible work after confirmed cancellation; prerequisites and source recovery remain authoritative. Explicit Continue retains captured settings/input, queue position and immutable stopped history. Schema 11 adds the nullable stop deadline; matched native bindings must be rebuilt. The root handoff is continuation context and remains unchanged.

Validation and remaining limits are recorded in [session controls evidence](evidence/reports/session-controls.md).

### Cancellation advancement — 2026-10-05

The user superseded the earlier cancellation-as-failure pause rule. Waiting cancellation wakes the dispatcher; confirmed ordinary cancellation releases eligible independent jobs automatically and retains Cancelled history. The five-second session Stop window, source settlement, failed/rejected blockers, unfulfilled result prerequisites and explicit pause remain authoritative. Legacy cancellation-only automatic pauses are repaired without changing schema 11. Activity removes the cancelled-request blocker message. Final validation is recorded in the session controls evidence report.

## Revision 3 — Active Activity on launch (2026-10-05)

The user superseded manual pausing and paused restart restoration. Activity starts active on launch; only errors requiring intervention hold it. Startup clears legacy manual, restart and shutdown pauses without a schema migration, retains error reasons and activates previously authorized eligible submissions after native setup and discovery. Opening storage or reading Activity remains passive. Provider ownership, source recovery, required results, unresolved review and uncertain delivery remain authoritative; interrupted attempts are never replayed. Shutdown cancels and joins current work without creating a durable queue pause.

The manual Pause command/control is removed. Error recovery retains Resume and Skip and resume. The matched UniFFI contract replaces `pause_editing_queue` with the application startup command `start_editing_queues`; the normal app build regenerates Swift bindings. Validation is recorded in [startup activity evidence](evidence/reports/startup-activity.md).
