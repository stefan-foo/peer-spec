# Implementation Tasks — SPEC-014 Chat-first discussions and specification drafting

## Status

**Implemented (T1–T8) and merged to main by 2026-10-09; condensed 2026-10-16.** The per-task worker narratives, command
transcripts and screenshots-by-name that stood here were removed; the commits (`git log --grep "SPEC-014"`) and the
tests are the record. Inputs: [requirements](requirements.md), [design](design.md),
[ADR-001](adrs/ADR-001-discussion-owner-and-creation-proposals.md).

Not done and not planned:

- macOS compatibility and new files in an existing specification are out of this specification (the Swift app is
  unmaintained; SPEC-016 delivered added, deleted and renamed files).
- The scenarios are covered by core tests, the
  desktop Vitest suites and the e2e scenarios `home`, `discussions`, `project-discussions`, `project-discussion-window`
  and `creation-review`. User-facing behaviour is in `docs/features/discussions.md`, `agent-and-proposals.md` and
  `projects-and-catalog.md`.

## Tasks and outcome

| Task | Delivered | Requirements |
|---|---|---|
| T1 Inbox groups and cross-specification inbox query | `DiscussionGroup` (Needs input, Ready for review, Working, Unread, Recent) on `DiscussionSummary`; `Workbench::discussion_inbox` with keyset paging, per-group counts and `waiting_for_you_count`; `DiscussionGroupChanged` notice; indexes (schema 14). | 077.1–077.4, 077.6 |
| T2.1 Home | Waiting-for-you inbox, Home row with count, reopening the last specification per window. | 076.1, 076.2, 076.6 |
| T3 Durable bell | `bell` and `mark_discussions_read` from inbox state, `has_unread_agent_reply`; folded into the Agent status item and Home rows. | 078 |
| T4 Project discussions in the core | `DiscussionOwner` (specification or project, exactly one; schema 15), project drafts, posting, Ask and Comment turns from the repository root, project skills, citations, project rows in the inbox and notices. | 079.1–079.6, 083.1 |
| T5 Project discussions in the interface | Home start composer with a project selector (D11) and the project page; project discussion thread. | 076.3–076.5, 079 |
| T6 Creation proposals | Separate `creation_proposals` store with its own digest and status set (schema 16), validation before publication, never automatic (P3). | 080.1–080.5, 080.9, 083.1, 083.3 |
| T7 Create specification | Journalled multi-file creation from a proposal, recovery classification, move of the originating discussion into the new specification. | 080.6–080.8, 081.1, 081.2, 081.4 |
| T8 Creation review in the interface | Agent mode in project discussions, review dialog with editable folder name re-previewed by the core, Create and Reject. | 081.3 |
| D12 Provider at launch | Codex model discovery starts when the workbench opens (`discover_agent_at_launch`); one executable-resolution rule for every reader. | D12 |

## Order that was followed

T1, T2.1 and T3 (specification discussions), then T4 and T5 (project discussions), then T6 to T8 (creation).
Schema numbers 14 to 16 were taken by T1, T4 and T6; each was a transactional, data-preserving upgrade, and older
builds refuse the upgraded store.

## Validation commands (Windows host)

| Purpose | Command |
|---|---|
| Focused core tests | `pwsh scripts/test-core.ps1 -p peer-spec-core <filter>` (for example `conversations::summaries`, `creation`, `review::creation`) |
| Interface (in `desktop/`) | `npm run typecheck`, `npm run lint`, `npx vitest run` |
| End-to-end on the debug app | `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs home discussions project-discussions creation-review` |

## Traceability

| Requirement | Tasks |
|---|---|
| REQ-076.1, 076.2, 076.6 | T2.1 |
| REQ-076.3–076.5 | T5 |
| REQ-077.1–077.4, 077.6 | T1 (project rows T4) |
| REQ-077.5 | T1, T4 |
| REQ-078 | T3 (project rows T4, T5) |
| REQ-079.1–079.6 | T4 (interface T5) |
| REQ-079.7 | T4 (project discussions are not shared; sharing is SPEC-009) |
| REQ-080.1–080.5, 080.9 | T6 (review T8) |
| REQ-080.6–080.8, 081.1, 081.2, 081.4 | T7 |
| REQ-081.3 | T8 |
| REQ-083.1 | T1, T4, T6 |
| REQ-083.3 | T6 (Codex); Claude Code through SPEC-010 |

Scenarios SCN-265 to SCN-280 map to T1 to T8 as in the requirements; SCN-267 (start composer) is delivered in T5; SCN-281 is covered by the schema upgrade tests.
