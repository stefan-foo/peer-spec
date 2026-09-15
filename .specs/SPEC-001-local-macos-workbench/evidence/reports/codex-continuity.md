# Codex conversation continuity — 2026-09-14

This user-authorized increment implements REQ-012 and SCN-007/125. It does not complete M3 or enable direct iterations.

## Implemented boundary

- `agent.rs` binds every explicit action to the current product-owned context instead of allocating a context per click. Existing durable conversation reservations still reject overlapping runs across Workbench instances.
- `agent/runner.rs::open_thread` selects start only for an unbound context and resume only for a verified persisted thread. Resume never receives replacement history or a rollout path. The validated provider ID commits before the user turn starts. Each action still owns/reaps its own App Server processes.
- `agent/continuity.rs` owns schema v14, boundary comparison and uncertain-RPC fences. Repository/cwd identities, model/effort, provider, policy/tool overrides, relevant effective configuration, ordered provider-reported instruction sources and their current digests, permission provenance and runtime environment/roots are checked. Per-action capture and scratch paths keep their existing read/write roles. Non-regular instruction sources cannot block setup by becoming FIFOs/devices.
- `agent/capture.rs` retains the complete immutable audit manifest and writes separate provider grounding containing only unseen human message versions on continuation. Turn acknowledgement records delivery receipts; unknown delivery remains blocked rather than replayed. Current source, anchor and refinement evidence remains available for proposal checks.
- Ask and Request edit share the same read-only policy/instructions. Their output intent remains action-specific. The design requires a separate context for direct-write iterations; no write-continuation implementation is introduced.
- `transport.rs` uses 30-second initialization/metadata deadlines and 300-second thread start/resume deadlines, with named diagnostics and cancellation polling. The live model loop has no answer deadline. Clarifications still answer the current request in that loop.
- The native discussion menus expose **Start new agent context** through the existing typed command. It retains posted history and prior runs, starts no provider itself, and is unavailable while a turn/admission is active.

## Validation

- Production real-account acceptance `real_codex_ask_and_followup_keep_conversation_capture_and_authorship`: **passed**, twice during implementation (58.03 s and 60.77 s). Both use explicit Answer actions with the pinned installed Astra Low provider. The workbench reopens between actions; the persisted provider thread ID remains identical, the second grounding file contains exactly one new human message, Codex attribution is retained and specification source remains unchanged. The second run includes the final environment/root and instruction-order checks. No cache reuse is inferred.
- Five focused production-setup/SQLite continuity tests: **passed**. Separate disposable JSONL processes prove start then resume after reopen, audit retention, only-new-message input, wrong-ID/cwd/write-profile and unavailable-resume refusal without fallback, legacy/uncertain identity refusal, model/repository/instruction changes, nonblocking FIFO rejection, and the v13 backup/upgrade path.
- Existing action, reservation, preparation, clarification, capture, output and source-review tests passed in the library run. Historical-schema fixtures needed the v14 table removed when recreating their old schema; the v9 fixture's expected current version was also updated and its focused rerun passed. New action coverage proves Ask/Request edit context sharing, explicit reset separation and different-discussion separation.
- Targeted integration suites: **47 passed, 4 live tests ignored** across `agent_runs`, `conversations`, `identity_migration`, `project_lifecycle` and `workbench_flows`. The relevant ignored two-turn test was run explicitly as described above.
- Transport tests: **passed** for the 30/300-second phase mapping, timeout diagnostics for initialize/start/resume, no automatic resubmission, delayed thread setup beyond 30 seconds, local cancellation and durable cancellation checkpoints. No test waits 300 seconds or claims a five-minute model-answer limit.
- `scripts/build-app.sh`: release Rust/Swift 6 build, matching generated bridge, packaged resources and strict ad-hoc signature checks passed.
- `scripts/test-native-conversations.sh`: **passed**, including retained drafts, posting/restart, inline navigation, correction history, deletion and notification/reveal checks. macOS logged sandbox warnings for WebKit/LaunchServices; the driver exited successfully. This is native session/bridge evidence, not a physical walkthrough of the new menu item.
- `cargo fmt --all -- --check`, `git diff --check`, and YAML parsing/unique-ID checks: **passed**. The YAML check is not full GWT semantic acceptance.

The first real-provider attempt inside the workspace sandbox exited during initialization without a model turn. Retrying with approved access to normal provider-owned storage passed; provider logs/private databases were not inspected.

## Concurrent workspace changes

During final verification another workspace operation committed `1427635` (`v1`) and staged additional provider capability-policy changes in `policy.rs`, `runner.rs` and `continuity.rs`, plus corresponding requirements/design text. Those changes enable configured integrations and replace the restricted instruction/tool policy used in the real-provider acceptance checkpoint. They were preserved and are not part of this increment's security validation. The final signed build includes the shared working tree; build success does not validate that expanded policy. The continuity tests and real-turn evidence above must not be cited as confinement or complete capability-boundary evidence for those concurrent changes. The new regular-file instruction-read guard and its regression are part of this increment.

## Compatibility and remaining acceptance

Schema v14 is backed up before migration, and older app binaries reject it. A legacy provider ID without verified boundary evidence requires explicit new-context creation. Rejected, unavailable or uncertain continuity retains its failed run/input and does not silently become a new thread. Returning to the old app requires the ordinary migration backup, not opening the v14 database in it.

The new menu's physical mouse/keyboard/VoiceOver walkthrough and live clarification interaction were not exercised in this increment. Existing clarification lifecycle regressions passed and its live turn routing is unchanged. Direct-write iteration remains the separate M5 delivery. No process pool, idle scheduler, provider-history expiry, new dependency, push or unrelated workspace change is included.

Protocol reference: [official App Server documentation](https://learn.chatgpt.com/docs/app-server), checked alongside experimental schemas generated from the pinned installed Codex binary. Local schemas confirm resume by `threadId`, `excludeTurns`, runtime roots and response provenance fields; schemas alone are not execution evidence.
