# Implementation Tasks — SPEC-018 People and agents in shared specifications

## Status

**T1–T12 implemented and merged to main on 2026-10-15; condensed 2026-10-16.** The per-task worklists, file-by-file
steps and screenshot references were removed; the code, its tests and `git log --grep "SPEC-018"` are the record.
Inputs: [requirements](requirements.md), [design](design.md),
[ADR-001](adrs/001-presence-separate-from-share-status.md), [ADR-002](adrs/002-agent-tag-replaces-comment-mode.md)
(superseded by SPEC-020). Results and what was not verified: [evidence/README.md](evidence/README.md).

Not met: SCN-360 (a Commenter sees the host's change card); the card does not reach a replica. SPEC-019 specifies it.
SPEC-020 later replaced the message box parts of T6 (agent tag, Ask/Edit, labels) and the request card of T9 by its
To chip and single request card.

## Tasks and outcome

| Task | Delivered | Requirements |
|---|---|---|
| T1 Presence correctness, no idle SQL | Host and guest keep the latest presence update, expire silent presence (6 s), no presence work on SQLite, no echo read. | 118 |
| T2 `PresenceChanged` and `presence_status` | In-memory `Workbench::presence_status`, versioned notice, pending join counts, reasoning level; `open_file` left `share_status` and `replica_status`. | 118 |
| T3 UI presence consumers | One `usePresence` hook for the avatar row, cooking and typing lines and code context. | 118 |
| T4 Join requests and joining | Count badge on a split Share button, popover with Admit and Decline, nearby shares, waiting chip with the comparison code in the title bar; requests expire on the host. | 111, 112 |
| T5 Transcript layout B and agent naming | People's bubbles (own on the right), unboxed agent answers with a square avatar, person colours, "Agent" / "‹Name›'s agent". | 113 |
| T6 Message box, autocomplete, mentions | `@` / `/` / `#` completion, key-pin person and agent mentions drawn per reader, one completion list. The agent tag, Ask/Edit control and bubble labels built here were replaced by SPEC-020. | 114 |
| T7 Private discussions | "Visible to: Everyone / Only me" (schema 30, owner lock), guest Edit refused in the core. | 116 |
| T8 `presence-activity` capability | Cooking and typing lines, addressed labels for peers, debounced typing (3 s refresh, 5 s expiry). | 117, 119 |
| T9 Another person's agent and steering | `agent-requests` capability, owner approval (Ask me each time / Without asking, per-person override), "Steer my agent"; the core refuses steering with a message from before the turn or for another person's agent. | 115 |
| T10 Change cards | Card for outstanding proposals with role-gated decisions; proposal overview and `may_decide` in the core; one header line and one action row. | 120 |
| T11 `#` references | References to requirements, headings, files and passages; chips that open the target at the referenced heading; clickable document links and Open in external app. | 121 |
| T12 Documentation and end-to-end pass | `docs/features/collaboration.md` and `discussions.md`; e2e scenarios `people-private`, `people-activity`, `people-agent-requests`, `people-change-card`, `people-references`, `people-popout`, `people-join-expiry`, `copy-actions`, `document-links` over one shared two-app session (`scripts/e2e/scenarios/people-steps.mjs`). | 122.5 |

## Requirement coverage

| REQ | Tasks |
|---|---|
| 111, 112 | T4 |
| 113 | T5 |
| 114 | T6, T8 (peer markers) |
| 115 | T9 |
| 116 | T7 |
| 117, 119 | T8 |
| 118 | T1, T2, T3 |
| 120 | T10 |
| 121 | T11 |
| 122 | All |

## Validation commands (Windows host)

| Purpose | Command |
|---|---|
| Rust | `pwsh scripts/test-core.ps1 -p peer-spec-core <filter>` |
| Desktop (in `desktop/`) | `npm run typecheck`, `npx vitest run <paths>` |
| End-to-end | `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs people-private people-activity people-agent-requests people-change-card people-references` |
