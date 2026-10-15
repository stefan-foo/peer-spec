# ADR-001 — Change cards reach guests as non-durable host notes; full changes are fetched as objects

Status: **Proposed, 2026-10-15.** Part of SPEC-019. Reflects the user's answers of 2026-10-15 (Q1 keep cards, Q2
full read-only review, Q4 keep the lines).

## Context

Guests do not see the host's change cards: the host never records its own agent edits as shared events, and the
guest sink drops `ProposalPublished`, `ProposalAccepted` and `AnswerPublished` (SPEC-009 v1, D14;
`replica/sink.rs:301-308`). Durable events are hash-chained, identified by their exact bytes and decoded with
`deny_unknown_fields`; a guest pauses on an unknown event kind (`sink.rs:151`). SPEC-018 T8/T9 met the same problem
for message markers and chose a non-durable control message (`AgentNotes`) behind a negotiated capability. The user
also wants guests to open the whole change read-only, and changes can be far larger than a control frame.

## Decision

- A host-to-guest control message `ChangeCards` (`FrameKind` 0x0c) behind the optional capability `change-cards`
  carries bounded card summaries (file, kind, counts, section, ≤ 6 rows, state, content digest) for proposals in
  disclosed discussions only. It is sent after batches, on Resume and on change, like `AgentNotes`.
- The whole change is an immutable content list object plus the file versions as objects, fetched on demand through
  the existing verified object path when a guest opens the review. The host serves those digests only to sessions it
  sent the card to (an in-memory allow-list beside the disclosed manifest objects).
- Durable event bytes and kinds are unchanged; `ProposalPublished` keeps its meaning (an Editor's edit).
- The guest stores the latest summary per proposal in a new table (schema 33; 32 is taken by the record of requests that could not start without asking) and keeps it, its lines and any fetched
  content, in every state, until it leaves or forgets the shared specification.

## Consequences

- Older guests and hosts keep working and see nothing new (REQ-126.1).
- Card state is current state, refreshed by the host; a missed note is repaired on Resume.
- No second transfer mechanism: chunking, flow control, the 16 MiB object limit and digest checks are reused.
- A change's full text leaves the host only when a guest opens it; once fetched (and for every card's lines, decided
  or not) it stays on that guest, rejected changes included (the user's choice, Q4).
- A schema upgrade; schema-32 builds cannot open upgraded state.
- Rejected: a new durable kind (stops older guests); reusing `ProposalPublished` with a new body field (reuses an old
  kind with a new meaning, needs more kinds for revert and out-of-date); sending whole changes with every card (sends
  unopened content to everyone, exceeds control frames); a separate content request/response command (duplicates the
  object path); memory-only cards (vanish while the host is offline; declined in Q1).
