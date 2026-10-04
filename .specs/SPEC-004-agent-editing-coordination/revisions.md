# Implementation revisions

## Revision 1 — Waiting chats and reliable Send (2026-10-04)

The user clarified that Sequential and Single worker queue a chat, not its individual messages; later instructions and the originating context belong to the same waiting work. Ask continues immediately. This supersedes the earlier trigger-only scope for new ordered admissions while preserving old immutable evidence.

Later explicit submissions now create a superseding immutable admission at the same position, retain skipped/stopped history, and preserve valid prerequisite links. Incompatible legacy dependency graphs fail explicitly. Dispatch and Run now include bounded latest originating-chat context under admitted model, approval and source authority. Older input defaults to the original frozen scope until explicitly updated. No database migration or new dependency is introduced; optional manifest fields and a read-only revision FFI method require a matched regenerated app build.

Native Send retains an independently read selected comment across transcript pages, refreshes corrected versions and shows specific model/reasoning/pending-mode blockers. Pre-post save failure releases its composer choice without discarding text; uncertain message submission retains its identity. Existing waiting chats accept corrections while a switch is pending; first edits in new chats still wait. Queue numbers appear in navigation, inline rails and inline tabs. One shared read-only specification revision check replaces waiting-run/question polling; active personal Ask cannot be starved by a newer queued edit.

Validation so far: full core library passed 234 tests (11 ignored), the additional bounds/revision regression passed, FFI library passed its one test, and the complete app build/signing passed. Native and rebuilt UI validation are in progress; final results will be recorded here before completion.
