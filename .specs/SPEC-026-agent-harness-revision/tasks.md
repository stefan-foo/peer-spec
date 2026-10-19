# SPEC-026 tasks

Status: **In progress (2026-10-19).** Authorized by the user on 2026-10-19 (all tasks, real-provider probes and the D1
replay, commit, merge and push, a production Windows build). Branch `feature/SPEC-026-agent-harness-revision`
(worktree `../peer-spec-spec026`); lanes in their own worktrees merge into it, and it merges into `main` at the end.
Windows checks: `pwsh scripts/test-core.ps1 -p peer-spec-core <filters>`; desktop from `desktop/`: `npm run
typecheck`, `npx vitest run <paths>`; e2e: `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs
<scenario>`. Interface behaviour is verified by e2e scenarios, not new frontend unit tests (D17).

| Task | Work | Depends on | Lane | State | Validated |
|---|---|---|---|---|---|
| T1 | Real-provider probes 1–7 (D11; evidence/probes.md). | — | P | Done | Real Claude Code 2.1.296 and Codex 0.160.0 ([evidence/probes.md](evidence/probes.md)): 5 pass, probe 2 fails for `collaborationMode` (passes via `additionalContext`), probe 4 partial (Codex apps reach the web). |
| T2 | Fix e2e scenarios failing on `main` before this work (`run-details`, `agent-instructions`, `match-version`, flaky `project-discussion-window`). | — | E | Done | Every scenario failing on `main` passes alone; `run-details` deleted (control removed); load-only failures in full runs on a busy machine. Windows. |
| T3 | Reasoning as plain text and Claude thinking shown (D12); streaming answer as Markdown (`provisional_html`, renderer patching; D13); e2e `streaming-answer` (SCN-428, SCN-429) with scripted deltas in fake-codex. | — | U1 | Done | Core tests (Claude thinking, `without_trailer`, preview never stored); e2e `streaming-answer`, `creation-review`, `steer-now`, `failed-run`, `frame-focus` pass. Windows. |
| T4 | Remove trivial frontend unit tests (D17). | — | X | Done | 17 Vitest files and single tests removed (175 → 158 files, 1041 → 977 tests); Vitest passes. |
| T5 | Core reply contract: new stable instructions, no output schema, `Reply` with trailer, rationale, empty-reply failure (D1, REQ-149.1–3); `new-specification` folder and scratch grants, creation from the folder (D2, D3, REQ-149.4–5); titles from the trailer (D16); suggested replies stored and `send_suggested_reply` (D15 core). Core tests for parsing, creation from the folder, grants; e2e `creation-review` moved to the folder. | T1 (probe 5) | C1 | Done | Core tests (reply parsing, trailer, rationale, folder creation, grants, schema 35, `send_suggested_reply`, titles); e2e `creation-review`, `review`, `review-added-deleted`, `steer-now`, `one-session`, `failed-run`, `project-discussions` pass. Windows. Review fixes: tolerant trailer lines. |
| T6 | Core questions, web and commands: Claude `AskUserQuestion` in the question form (D5); web switches, explicit Codex web search, Claude web tools, web work steps exempt from truncation (D6); Windows commands default off and `unsandboxed_commands` (D9). Core tests with fake programs. | T1 (probes 3, 4) | C2 | Done | Core tests with fake programs (question hook round trip, web on/off for both providers, web steps beyond the step bound, defaults); e2e `settings`, `providers-page`, `steer-now` pass. The question hook runs only against fake-claude (no real Claude call, usage). Review fixes: a refused hook continues the turn; refinement threads follow the web switch. |
| T7 | Core instruction updates and per-turn input: Codex collaboration-mode instructions, Claude update entry, `delivered` record, compaction reset, rewording never refuses (D4, REQ-150.1–2); only changed facts (D7, REQ-150.3); unseen messages including other agents' answers (D8, REQ-150.5); "Instructions sent" per run. | T5, T1 (probes 1, 2) | C1 | | |
| T8 | Core model/provider switch: `context_change`, provider switch opens a new context (D14, REQ-154). | T6 | C2 | Done | Core tests (`context_change` cases; a provider switch opens a new context and keeps pending changes; SCN-430 core path with fake-claude after Codex); e2e `steer-now`, `usage`, `model-menu-frame` pass. Windows. |
| T9 | Interface: switch warning (D14), "Not sandboxed" tag (D9), suggested reply buttons (D15), web switches in Providers details and web list in run details (D6), Claude question form check; e2e `suggested-replies` (SCN-431), `model-switch` (SCN-430), `claude-question` (SCN-421), `discussion-title` (SCN-432), settings scenarios updated (SCN-423). | T5, T6, T8 | U2 | | |
| T10 | D1 gate: SPEC-020 42-message replay with the new instructions and no output schema (real Codex). | instruction text (design) | P | Done | Gate passes: 40 of 42 correct, 0 wrong edits with the revised wording ([evidence/d1-replay.md](evidence/d1-replay.md)); first wording failed (36 of 42, 3 wrong edits). |
| T11 | Long-lived Claude Code process (D10, REQ-152); core tests with fake-claude across two turns, restart, idle stop, interrupt. | T6, T7, T1 (probe 6) | C1 | | |
| T12 | Docs (`agent-and-proposals`, `discussions`, `settings-and-storage`), `.specs/README.md`, full e2e run, production Windows build. | all | — | | |

Lanes: P probes and replay (real calls), E e2e fixes, U1/U2 interface, C1/C2 core, X test pruning. One writer per set
of files; C1 and C2 touch different functions of `claude/invocation.rs` and `agent/policy.rs` and merge one after the
other. `/simplify` and `/code-review --fix` run over each pair of merged lanes.
