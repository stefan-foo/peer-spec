# SPEC-020 design notes

Status: **As built for T1–T5 and T7 (2026-10-16); T6 (merge at apply time) is not designed beyond the sketch below.**
[Requirements](requirements.md) decide behaviour; this file records where the work lives and the facts that bound it.

## Visual reference

[design/proposal.html](design/proposal.html) holds the mockups (Package 1 panels 1a to 1i: composer states, key hints,
request card, receipt card, review page). It is a static prototype with approximate sizes and colours; match the real
app's components and measure against the running UI. Decisions made after it was exported are in requirements.md and
win. Packages 2 and 3 on the page were not chosen.

## Where the work lives

| Area | Location | What it does |
|---|---|---|
| Composer | `desktop/src/features/composer/` | The To chip and menu, placeholders and key hints (shown only while the empty field is focused), slash and Alt handling, Play, pointer keys C and A. |
| Core composer state | `crates/peer-spec-core/src/agent/composer.rs`, `conversations/preferences.rs` | `ComposerRecipient` (`chat` \| `own_agent` \| `person_agent`) stored in `ComposerPreferences.to` per person and discussion; a missing or old value is a typed error, not a default. |
| Intent and output contract | `agent/output.rs`, `agent/capture.rs` | One turn may answer and propose (`{answer, proposal \| null}`); `/ask` forbids a proposal. |
| Instructions | `agent/continuity.rs`, `agent/instructions.rs`, `agent/capture.rs`, `agent/review_comments.rs`, `agent/prompts.rs` | REQ-132; per-run `effective-input.json` read through `agent_run_input`. Policy version stays 3. |
| Labels and request card | `desktop/src/features/discussions/` (`AgentRequestCard.tsx`), `messages.replies_to` | Reader-relative labels, "Replying to", split Approve with "Always allow"; the agent context rule (D6, Q3) in `capture_messages`. |
| Review cards and held tier | `desktop/src/features/review/`, `crates/peer-spec-core/src/review/held.rs` | File rows with "+n −m", expand below, fold once someone wrote after an applied card; held changes recorded in `held_proposals`. |
| Merge (T6, gated by Q1) | `collaboration/replica`, `review/`, `agent/workspace` | Three-way merge at apply time replacing the staleness refusal; conflict card. Not started. |

## Facts that bound the work

- Codex stores the full `DEVELOPER_INSTRUCTIONS` in each context's boundary and compares it on resume, so any wording
  change makes every existing Codex context ask once to start a new context; Claude Code's boundary records only the
  contract and policy version. A rewording that keeps every containment fact needs no policy-version bump.
- Agent answers record whom they reply to in `messages.replies_to`, shared both ways in `MessagePostedBody` and
  `PostMessageInput`; the schema upgrade also rebuilds `message_agent_outcomes` (the `Unfinished` outcome) and adds
  `held_proposals`. Older builds refuse the upgraded store; compatibility with older builds is not a goal (D11, D13).
- Play sends the human messages not yet in `agent_continuity.sent_messages` (a delta since the context last saw them).
- Stale changes are carried over or shown as a conflict, never "refused and rerun".

## Constraints that stay

Rust owns state and authority; canonical files change only through accepted proposals or auto-accept; rendering never
starts an agent; drafts survive navigation; no icon for agents; sentence case; compact controls matching the desktop
UI. Contracts that change (database schema, wire, provider messages) need matching validation and the user's approval.
