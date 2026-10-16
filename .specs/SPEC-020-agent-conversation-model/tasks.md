# SPEC-020 tasks

Status: **In progress, 2026-10-16: T1–T5 and T7 implemented and merged to main; T6 not started (gated by Q1).**
Condensed the same day: the per-task validation transcripts and the "Verify before editing" answers were folded into
[design.md](design.md). Windows checks: `pwsh scripts/test-core.ps1 -p peer-spec-core <filter>`; desktop from
`desktop/`: `npm run typecheck`, `npx vitest run <paths>`; e2e: `pwsh scripts/run-desktop.ps1 -BuildOnly`, then
`node scripts/e2e/run.mjs <scenario>`. macOS not run (unmaintained).

| Task | Work | Status |
|---|---|---|
| T1 | Instruction audit and proposal (REQ-132). | Done 2026-10-16; the audit and proposal files were removed after T2 applied them. |
| T2 | Revised instructions, default templates, per-run "Instructions sent", replay evidence. | Done. Replay: correct decisions 22 of 42 to 40 of 42, wrong edits 21 to 0 ([evidence/instructions-replay.md](evidence/instructions-replay.md)). Not validated: multi-turn caching and token effect, Claude Code provider. Not built (D12, D13): a Settings instruction view, previous-default detection. |
| T3 | To chip, defaults, stickiness in the core draft, slash commands, Alt+1, Play, placeholders and key hints, pointer keys C and A (E removed from the renderer protocol), D10 fallback with notice, "Switch to Chat" offer (SCN-393). | Done. |
| T4 | Reader-relative labels, "Replying to" (`messages.replies_to`), one request card with split Approve and "Always allow", agent context rule. | Done. Known gap: a requester is not told when an approved run fails except through the `Unfinished` outcome added in T7. |
| T5 | Review cards: a row per file with "+n −m", diffs expand below and scroll, applied cards fold, "In document" in review, held tier (`review/held.rs`: deletes or renames, design documents, at least a quarter of a document's lines and 10 lines). | Done. |
| T6 | Merge at apply time, conflict card, retire or reduce the Agent mode setting (D7, SCN-394, SCN-395). | **Not started; needs Q1 approved.** |
| T7 | Feature docs (`discussions`, `agent-and-proposals`, `collaboration`, `reader`, `settings-and-storage`); e2e `composer-recipient` (SCN-392, SCN-393), `composer-play` (SCN-396), `change-card-folding` and `change-card-held` (SCN-397), `agent-instructions`; 18 older scenarios moved to the new composer. | Done; 23 scenarios passed on Windows. Not covered on screen: the D10 notice on open, "Didn't finish", SCN-394, SCN-395. SCN-392 uses scripted fake providers, so the agent's own answer-or-change choice is covered only by the T2 replay. |

Related schema step: held changes (`held_proposals`), `messages.replies_to` and the `message_agent_outcomes` rebuild
share one transactional upgrade; older builds refuse the upgraded store.
