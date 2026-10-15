# SPEC-020 design notes

Short on purpose. [Requirements](requirements.md) decide behaviour; this file lists where the work lands and what a
worker must verify before editing. Facts below come from `docs/features/discussions.md`,
`docs/features/collaboration.md` and a quick read of the code; check them in the source first.

## Visual reference

[design/proposal.html](design/proposal.html) holds the mockups (Package 1 panels 1a to 1i: composer states, key
hints, request card, receipt card, review page). It is a static prototype with approximate sizes and colours taken
from `desktop/src/theme/tokens.css`; match the real app's components and measure against the running UI, not the
mockup. Decisions made after it was exported are in requirements.md and win.

## Where the work lands

| Area | Files (start points) | Change |
|---|---|---|
| Composer | `desktop/src/features/composer/` (`AgentTagBar.tsx`, `agentTag.ts`, `agentAddressing.ts`, `Composer.tsx`, `composerAdvice.ts`) | To chip and menu, placeholders and key hints, slash and Alt handling, Play, defaults. The tag bar, Ask/Edit segment and dim state go. |
| Core composer state | `crates/peer-spec-core/src/agent/composer.rs`, `agent/submission.rs`, drafts in `conversations/` | Store To with the draft per person and discussion; intent no longer chosen by the interface. |
| Intent and output contract | `agent/capture.rs` (`additional_context`, action lines, `Return proposal: null`), submission types | A turn may answer and propose; `/ask` forbids a proposal. |
| Labels and cards | `desktop/src/features/discussions/`, `renderer/` message markup | Reader-relative routing labels, "Replying to", request card, collapse rule. |
| Requests to another agent | `agent/requests*`, `collaboration/` | Card states, split Approve with Always allow, context rule (D6, Q3). |
| Review | `desktop/src/features/review/`, `crates/peer-spec-core/src/review/` | File rows with counts, expand below, scrollable diff, collapse, held tier (D9), review page. |
| Merge (gated by Q1) | `collaboration/replica`, `review/`, `agent/workspace` | Three-way merge at apply time replacing the staleness refusal; conflict card. |
| Instructions and templates | `agent/continuity.rs`, `agent/capture.rs`, `agent/prompts.rs`, `agent/review_comments.rs`, `agent/refinement.rs`, `agent/steering.rs`, `agent/providers/{codex,claude}/` | REQ-132. |

## Verify before editing (record answers in tasks.md)

1. Where is the agent tag stored today (core draft or interface only)? A core field means a schema change, which
   needs a transactional upgrade and the user's approval.
2. How does the app decide when Play ("Continue conversation") appears, and what does `resume` send?
3. What does a message record about the agent it was addressed to? Reader-relative labels must derive from it
   without a wire change (SPEC-018 `agent-requests`).
4. Can one turn return both an answer and a proposal under the current output schema and validation?
5. What retires with the Agent mode setting if Q1 is approved: `SequentialSessions`, `SingleWorker`, the edit queue
   rows, Pause and Resume, composer text about queueing. List callers before removing anything.
6. How `DEVELOPER_INSTRUCTIONS` is part of the continuity boundary and policy version (SPEC-016 REQ-105.6).

## Constraints that stay

Rust owns state and authority; canonical files change only through accepted proposals or auto-accept; rendering
never starts an agent; drafts survive navigation; no icon for agents; sentence case; compact controls matching the
refined desktop UI. Contracts that change (database schema, wire, provider messages) need matching validation and
the user's approval before code.
