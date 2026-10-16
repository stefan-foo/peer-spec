# SPEC-019 — Change cards for guests

Status: **Draft, 2026-10-15; not implemented as of 2026-10-16 (no code exists), implementation not authorized.** Q1–Q4 were answered by the user on 2026-10-15 (D3, D4, D7, D8); Q5 took its proposed default (D6). **Revision needed before implementation:** the card content in D2, REQ-123.2 and REQ-125.4 (one file and section, at most 6 changed lines) predates SPEC-020 D8/REQ-131, which made the host's card a row per changed file with "+n −m", expandable diffs, collapse of applied cards and a held tier. The guest card must follow the host card as it is now, so D2 and the bounds are to be re-specified (the summary then carries file rows instead of an excerpt) when the user authorizes this specification. Design: [design.md](design.md). Tasks: [tasks.md](tasks.md). Decision record: [ADR-001](adrs/001-change-cards-travel-as-host-notes.md).

## Outcome and scope

A person who joined a shared specification sees the change cards of the host's agent edits in shared discussions,
exactly where the host sees them: file and section, "+n −m" and the first changed lines. Guests never decide them:
instead of Accept and Reject the card says that the host decides, and Open in review shows the whole change
read-only. The card follows the host's decision (accepted, rejected, reverted, out of date). This makes SPEC-018
SCN-360 hold ("Jana is a Commenter; she views Alex's change card; she sees the card without Accept / Reject"),
which the user chose on 2026-10-15 to merge SPEC-018 without and to specify separately.

In scope: the Rust core (`crates/peer-spec-core`: hosting disclosure, the host's control and object paths, the guest
replica sink, storage and object fetch, the read models), one negotiated wire capability, one schema upgrade, the
Tauri interface (`desktop/src/features/review`, the discussion transcript), regenerated desktop bindings, the
feature documentation and the `people-change-card` e2e scenario.

Out of scope: deciding or reverting a host change on a guest (acceptance stays host-local); creation proposals;
private ("Only me") discussions; replicating run states or answers beyond what is disclosed today; cursors and
Follow.

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| [SPEC-009](../SPEC-009-lan-collaboration/requirements.md) | Foundation; frozen. Acceptance stays host-local (protocol §4 authority matrix). **Override:** the v1 rule that a guest does not receive "review-only proposals of others" (the D14 note in `replica/sink.rs`) is narrowed: guests receive card summaries of proposals in disclosed discussions through a negotiated control message, and may fetch those proposals' evidence objects through the existing verified object path. The durable events (`ProposalPublished`, `ProposalAccepted`, `AnswerPublished`) stay unreplicated to guests. Protocol §8 stands: no old event kind is reused with a new meaning. The review bridge (P8) stays deferred: guests only read. |
| [SPEC-016](../SPEC-016-agent-workspace/requirements.md) | Edit turns and proposals come from the agent workspace; review rules, acceptance, auto-accept, conflict detection and revert are unchanged. |
| [SPEC-018](../SPEC-018-people-and-agents/requirements.md) | Completes REQ-120.3 and SCN-360 for guests. Reuses `ProposalOverview` (T10), the `ChangeCard` look, the review screen and the non-durable note pattern of `AgentNotes` (T9, option (a)) and REQ-122 compatibility rules. SPEC-018 is not edited; its T12 "not verified" note is closed here. |

## Decisions

### Proposed (D6 took its default)

| ID | Decision |
|---|---|
| D1 | Card summaries travel as a non-durable host-to-guest control message behind a new optional capability `change-cards`, like SPEC-018's `AgentNotes`. A guest or host without it sees and sends nothing new and keeps working (ADR-001). |
| D2 | A card summary carries what the card shows (file, kind, file count, section headings, line counts, at most 6 changed lines, state) and the digest of the change's content list. No rationale, prompt, run, workspace or provider state. |
| D5 | Nobody decides or reverts a host change on a guest, Editors included; existing rules stay (acceptance is host-local; an Editor's own agent edits keep today's path). |
| D6 | The guest card is the existing change card without Accept, Reject, Refresh and Show in document; in their place a grey "Waiting for ‹Host›" while undecided (D6). Open in review stays (D7). |
| D9 | The whole change reaches a guest only on demand, when it opens the review: the guest fetches the change's content list and file versions from the host through the existing chunked, digest-verified object path. The host serves only objects of changes whose cards it sent to that session (design §5). |

### Recorded with the user — 2026-10-15

| ID | Decision |
|---|---|
| D3 | (Q1) Keep them: the guest keeps received cards on its computer (one schema upgrade, to the version after the current `SCHEMA_VERSION`), so they survive a restart and show their last known state while the host is offline; they are brought up to date on reconnect. |
| D7 | (Q2) Full read-only review: a guest can open a host change in the full review screen, with every file and diff, read-only: no Accept, Reject, Refresh or Revert. A change once fetched stays on the guest and opens offline; one never fetched opens only while the host is online. |
| D8 | (Q3) An Editor's published edit waiting for the host's review shows to other guests as the same read-only card. The Editor keeps their own card as today. |
| D4 | (Q4) Keep the lines: a decided card (accepted, rejected, reverted) keeps its changed lines on the guest and shows its state. Cards and fetched content are kept as long as the guest keeps the shared specification. |

## Terms

- **Host change** — a proposal held by the host of a shared specification: its own agent's edit, or an Editor's
  published edit (D8).
- **Card summary** — the bounded, read-only description of a host change sent to guests (D2).
- **Guest card** — the change card a guest sees for a host change.
- **Change content** — the host change's list of files and their before / after versions, fetched on demand (D9).

## Requirements

### REQ-123: Guests see the host's change cards

1. When a host change belongs to a discussion disclosed to a guest's session, the guest's transcript SHALL show its
   guest card after the same message as on the host (the agent answer the run committed, else the last disclosed
   message at publication).
2. The guest card SHALL show the file and section, the kind of a whole-file change, the number of other files, the
   "+n −m" count and its first changed lines (at most 6), as the host's card does.
3. The guest card SHALL NOT offer Accept, Reject, Refresh, Revert or Show in document to any guest role (Viewer,
   Commenter, Editor). While undecided it SHALL show "Waiting for ‹Host›" in their place (D6). It SHALL offer Open
   in review (REQ-127).
4. An Editor's own published edit SHALL keep its existing card on the Editor's device; that device SHALL NOT show a
   second guest card for it. Other guests SHALL see it as a guest card (D8).
5. A newer version of a host change SHALL replace its predecessor's guest card, as on the host.

### REQ-124: Decision states follow the host

1. The guest card SHALL show the host's state: waiting for the host (pending), Accepted, Rejected, Reverted, or
   Conflict (out of date).
2. A state change on the host SHALL reach connected guests within a few seconds and SHALL reach a disconnected guest
   when it reconnects.
3. A decided guest card SHALL keep its changed lines and show its state (D4). Cards and fetched change content SHALL
   be kept until the guest leaves or forgets the shared specification, and removed with it.
4. The guest SHALL never infer a state from timing or from file changes; only the host's summary sets it.

### REQ-125: Privacy and bounds

1. The host SHALL send a card summary, and serve change content, only for a change of the shared specification whose
   discussion the session discloses. It SHALL NOT send or serve anything about a change in a private ("Only me")
   discussion, a discussion that was not disclosed or was deleted, or a creation proposal.
2. A card summary SHALL contain only the fields of REQ-123.2 and REQ-124.1, the content digest and size, and the
   identities needed to place it (change, predecessor, discussion, message). Neither the summary nor the change
   content SHALL contain the rationale, the prompt, run or workspace identities, provider state, rendered HTML or
   absolute paths.
3. Paths SHALL be specification-relative and valid; a guest SHALL skip a summary or content list that names a
   discussion or message it does not hold, or a path that is not a valid specification path.
4. Card bounds: at most 6 excerpt rows, each at most 1 KiB of text (longer rows truncated and marked); at most 8
   section headings of at most 256 bytes; at most 8 summaries per message, and a maximal message SHALL fit the
   minimum negotiated control-frame size (80 KiB). On reconnect the host SHALL send at most the 256 most recent
   summaries.

### REQ-126: Compatibility, storage and platforms

1. Card summaries and change content SHALL be negotiated as the optional capability `change-cards` (SPEC-009
   protocol §8). A peer without it SHALL neither receive nor send them, and nothing else SHALL change for it;
   durable event bytes SHALL NOT change (SPEC-018 REQ-122.2).
2. The guest's storage of cards SHALL come with a transactional upgrade from the current schema that preserves all data;
   builds before it refuse the upgraded store (AGENTS.md).
3. Generated Tauri bindings SHALL be regenerated, never edited.
4. `docs/features/collaboration.md` and `docs/features/discussions.md` SHALL describe guest cards and the read-only
   review with their focused validation commands.

### REQ-127: Read-only review of a host change on a guest

1. Open in review on a guest card SHALL open the existing full review screen with every file of the change, its
   diffs and its state, built from the change content.
2. The screen SHALL be read-only for every guest role: no Accept, Reject, Refresh, Revert or block decisions. Its
   footer SHALL show "Waiting for ‹Host›" while undecided, else the state, and Close.
3. The guest SHALL fetch the change content from the host when it first opens the review, verify every object's
   digest before showing it, and keep it (D7). A change already fetched SHALL open without the host. A change not
   fetched while the host is offline SHALL leave Open in review unavailable with the tooltip "Available while
   ‹Host› is online".
4. Content bounds: the content list at most 64 KiB and 64 files; each file version at most the protocol's object
   limit (16 MiB); at most 32 MiB per change. A file over a bound SHALL be listed with its counts and "Too large to
   show here"; a change with more files SHALL say how many are not listed. A failed or cancelled fetch SHALL leave
   nothing partial visible and SHALL be retryable.
5. The diff a guest sees SHALL be computed by the core from the fetched versions with the same rules as on the host.

## Acceptance scenarios

| ID | REQ | Given | When | Then |
|---|---|---|---|---|
| SCN-375 | 123 | Jana is a Commenter in Alex's shared specification | Alex's agent proposes an edit in a shared discussion | Jana's transcript shows the card after the agent's answer: "requirements.md · REQ-002 …", "+2 −1", the changed lines, "Waiting for Alex", Open in review, and no Accept / Reject (SPEC-018 SCN-360) |
| SCN-376 | 123 | Mina is an Editor | She views Alex's change card and its review | No Accept, Reject, Refresh, Revert or Show in document |
| SCN-377 | 123 | Mina published an edit for Alex's review | Jana and Mina view the discussion | Jana sees a read-only card; Mina sees only her existing card |
| SCN-378 | 124 | Jana sees a pending card | Alex accepts it | Within a few seconds Jana's card shows "Accepted" and keeps its changed lines |
| SCN-379 | 124 | Jana is offline | Alex rejects the change, then Jana reconnects | Jana's card shows "Rejected" with its changed lines |
| SCN-380 | 124 | An accepted change | Alex reverts it | Jana's card shows "Reverted" and offers no Revert |
| SCN-381 | 124 | A pending change whose file changed on the host | The host marks it out of date | Jana's card shows "Conflict" |
| SCN-382 | 125 | Alex asks his agent for an Edit in an "Only me" discussion | The proposal is ready | Nothing about it reaches Jana: no card, no frame, no row, and its objects are refused on the object path |
| SCN-383 | 125 | A proposal with long lines and many headings | The host sends its summary | Rows and headings are cut to their bounds; a maximal message fits 80 KiB |
| SCN-384 | 126 | Jana's app lacks `change-cards` | Alex's agent proposes an edit | Jana sees what she sees today (no card) and her replica keeps applying events |
| SCN-385 | 123, 126 | Jana restarts her app while Alex is offline | She opens the discussion | The card is shown with its last known state (D3) |
| SCN-386 | 126 | A store at the previous schema with replicas | The app upgrades | All rows are kept; the new table is empty |
| SCN-387 | 127 | Jana sees Alex's pending card | She chooses Open in review | The review screen shows every file and diff of the change, "Waiting for Alex" and Close, and no decision or Revert control |
| SCN-388 | 127 | Jana opened the review once | Alex goes offline and Jana restarts and opens it again | It opens from her computer |
| SCN-389 | 127 | Jana never opened a change's review | Alex is offline | Open in review is unavailable with "Available while Alex is online" |
| SCN-390 | 127 | A change with a 20 MiB file and 70 files | Jana opens the review | The large file shows its counts and "Too large to show here"; the screen says 6 files are not listed |
| SCN-391 | 125, 127 | A guest asks the object path for a digest of an "Only me" or undisclosed change | The host answers | The object is unavailable, with no existence disclosure |

## Out of scope

Deciding or reverting host changes on a guest; creation proposals; private discussions; durable proposal events for
guests; prefetching change content before the review is opened.
