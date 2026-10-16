# SPEC-019 — Design

Status: **Draft, 2026-10-15; not implemented; not approved.** **Revision needed before implementation:** the card content in D2, REQ-123.2 and REQ-125.4 (one file and section, at most 6 changed lines) predates SPEC-020 D8/REQ-131, which made the host's card a row per changed file with "+n −m", expandable diffs, collapse of applied cards and a held tier. The guest card must follow the host card as it is now, so D2 and the bounds are to be re-specified (the summary then carries file rows instead of an excerpt) when the user authorizes this specification. It reflects the user's answers to Q1–Q4 of 2026-10-15. It implements
[requirements.md](requirements.md). Decision record: [ADR-001](adrs/001-change-cards-travel-as-host-notes.md).
Ownership follows AGENTS.md: the Rust core owns the rules (what is disclosed and served), the wire, the guest's store
and the diff; Tauri presents. No new dependency.

## 1. Current state (verified 2026-10-15; paths under `crates/peer-spec-core/src/` unless noted)

- **Durable proposal events.** `KnownEventKind` lists `AnswerPublished`, `ProposalPublished`, `ProposalRejected`,
  `ProposalAccepted` (`collaboration/protocol/events.rs:22-46`). `ProposalPublishedBody` holds `proposal`,
  `conversation`, `rationale`, `files` (paths) and `agent`, no diff or overview, decoded with
  `deny_unknown_fields` (`collaboration/share.rs:438-450`).
- **Who writes them.** `ProposalPublished` is pushed only by `publish_proposal`, an Editor's `PublishProposal`
  command, with `Actor::Member` (`collaboration/hosting/authority.rs:667`, push at `:743`). The host's own agent
  edits never produce a proposal record.
- **Decisions.** `disclose_decisions` announces only decisions on Editor publications of this session: accepted →
  `SourceRevisionPublished` naming the proposal, rejected → `ProposalRejected`; pending and conflicted announce
  nothing (`collaboration/hosting/disclosure.rs:81-133`). The session view tracks them as `ViewedProposal`
  (`collaboration/hosting/log.rs:43-58`, folded at `:193-202`).
- **Guest sink.** `AnswerPublished`, `ProposalPublished`, `ProposalAccepted` (and deletions, run states) are dropped:
  "Not replicated to guests in v1 … (D14)" (`collaboration/replica/sink.rs:301-308`). `ProposalRejected` and a
  revision's `proposal` settle only the replica's own submissions (`sink.rs:617-647`). An unknown event kind pauses
  the replica as invalid (`sink.rs:151`), so a new durable kind would stop older guests.
- **Non-durable precedent.** SPEC-018 T9 added `AgentNotes` (`share.rs:609-640`, `FrameKind::AgentNotes = 0x0b`,
  `protocol/frame.rs:78`), sent only to members that negotiated `agent-requests` (`collaboration/host.rs:2668`), from
  three triggers: after a delivered batch (`SessionAuthority::agent_notes`, `hosting/authority.rs:963`), on Resume
  (`agent_outcomes`, `:982`) and on change (`announce_notes`, `:314`, via `CommitNotifier::queue_agent_notes`,
  `host.rs:1036`). The guest applies them in one writer transaction and skips notes for messages it does not hold
  (`replica/sink.rs:754-800`). Capabilities: `hello.rs:51-64`, offered at `:194`; minimum control frame 80 KiB
  (`hello.rs:124`).
- **Object path.** Guests fetch immutable objects by digest in 64 KiB chunks with credits and verification
  (`protocol/frame.rs:35`, `hello.rs:105-152`); an object is at most `MAX_OBJECT_BYTES` = 16 MiB
  (`protocol/replication.rs:24`). The host serves a digest only if the session view lists it among disclosed
  manifest objects (`SessionAuthority::object`, `share.rs:64`; `hosting/authority.rs:953-961`), else
  `ObjectUnavailable` without existence disclosure (`replication.rs:101`).
- **Proposal evidence.** `ProposalFile` carries `before_source`/`after_source`, `before_revision`/`after_revision`
  (the entries' byte digests, `review/persistence.rs:529`), `renamed_from`, `after_html` and diff `blocks`
  (`review/types.rs:202-225`). `ProposalOrigin` = `LocalRun`, `PeerPublication`, `Revert` (`types.rs:109`); no
  replicated variant. Statuses `Pending | Accepted | Rejected | Conflicted` (`types.rs:7`); "Reverted" is derived
  from `reverted_by` (`types.rs:93-97`; `desktop/src/features/review/reviewModel.ts:29`).
- **Card data.** `ProposalOverview` (relative_path, kind, file_count, section, added, removed, excerpt ≤
  `MAXIMUM_EXCERPT_ROWS` = 6) and `ProposalPresentation.may_decide` (`review/presentation.rs:32`, `:229-262`,
  `:354-378`, built by `overview()` at `:263`). `may_decide` is `replica::decides_proposals`: true on an own
  specification and for a replica's Editor (`collaboration/replica.rs:80-86`).
- **Desktop.** `ChangeCard` renders from a full `ProposalPresentation` (`desktop/src/features/review/ChangeCard.tsx:21`,
  decisions at `:81`); `changeCardModel` reads `presentation.overview`. `FullReviewDialog` shows `ReviewContent` and a
  footer with `DecisionButtons` (`FullReviewDialog.tsx:48-110`). Transcript slots come from `list_proposals` rows
  (`crates/peer-spec-desktop/src/commands/review.rs:93-135`) placed by `placement_message_id`
  (`desktop/src/features/review/transcriptSuggestions.ts:15`).
- **Schema.** Numbers below are placeholders: this change takes the version after the current `SCHEMA_VERSION` in `storage.rs` (34 at the 2026-10-16 check; 32 to 34 were taken by SPEC-018/020 records).
- **e2e.** `scripts/e2e/scenarios/people-change-card.scenario.mjs:58` records "unverified: the Commenter's thread
  shows no change card at all".

## 2. Choices (D1, D9, ADR-001)

**Card summaries: non-durable notes, not durable events.**

| Option | Older guests | Fit |
|---|---|---|
| A. New durable event kind | Pause as invalid (`sink.rs:151`) — breaks REQ-122.2 | No |
| B. Reuse `ProposalPublished` (actor Host) with an added `overview` | Ignored today only because the sink's arm happens to be a no-op; reuses an old kind with a new meaning (protocol §8 forbids); an older host build cannot replay its own log (`deny_unknown_fields`); revert and out-of-date need further new kinds | No |
| **C. Control message `ChangeCards` behind `change-cards`** | Never sent to them | **Chosen.** Mutable current state; same triggers and bounds as `AgentNotes` |

**Full change content (Q2): fetched on demand through the existing object path.**

| Option | Fit |
|---|---|
| Replicate the whole change with every card | Every guest receives every unaccepted change in full even if never opened; does not fit control frames (a change can reach 32 MiB) |
| New request/response command for content | A second transfer mechanism beside the object path: own chunking, credits, limits and verification to build |
| **Content list as an immutable object, files as objects, fetched on demand** | **Chosen.** Reuses chunking, flow control, 16 MiB limit and digest verification; the only host change is which digests a session may fetch; nothing is sent until a guest opens the review |

## 3. Wire (`collaboration/share.rs`, `protocol/frame.rs`, `protocol/hello.rs`)

- Capability `CHANGE_CARDS = "change-cards"` (optional), added to the offered list; golden Hello becomes
  `["presence","presence-activity","agent-requests","change-cards"]`. It covers both the cards and the extended
  object allow-list (§5).
- `FrameKind::ChangeCards = 0x0c`, control path only (`frame.rs:226` list).
- Types (all `deny_unknown_fields`):

```text
ChangeCards { cards: Vec<ChangeCard> }                 // ≤ MAX_CHANGE_CARDS = 8 per message
ChangeCard {
  proposal: WireUuid, predecessor?: WireUuid,
  conversation: WireUuid, after_message: WireUuid,      // both disclosed in this session
  state: Pending | Accepted | Rejected | Reverted | Conflicted,
  summary: CardSummary,
  content: { digest: Sha256Digest, size: u64 },         // the content list object (§5), ≤ 64 KiB
}
CardSummary {
  relative_path: String,                                // SpecPath, canonical
  kind: Modified | Added | Deleted | Renamed { from },
  file_count: u64, added: u64, removed: u64,
  section: Vec<String>,                                 // ≤ 8 × ≤ 256 B
  excerpt: Vec<CardRow>,                                // ≤ 6, kept in every state (D4)
}
CardRow { kind: Added | Removed | Context, before_line?: u64, after_line?: u64,
          source: String /* ≤ 1 KiB, cut on a char boundary */, truncated?: bool, line_ending }
```

- `ControlMessage::check` enforces every bound and path validity. A test asserts a maximal message fits 80 KiB
  (8 × ~9.6 KiB).
- No rationale, agent, run, prompt or author: the card follows the agent answer that already names its author.

## 4. Host cards (`collaboration/hosting/`)

- **Selection (privacy, REQ-125.1).** New `disclosure::change_cards(connection, view, proposals?)`:
  - `proposals` rows of the shared specification with origin `LocalRun` or `PeerPublication` (D8); never `Revert`
    (its effect shows as "Reverted" on the original) and never `creation_proposals`;
  - only when the conversation is in the session view and not deleted (`ShareAuthority::discloses`,
    `authority.rs:195`), which already excludes "Only me" discussions (`disclosure.rs:167-169`);
  - placement message = `review::placement_message_id` (`presentation.rs:136`), sent only once it is in
    `view.messages`; otherwise the card waits (a later batch or Resume brings it).
- **Content.** `CardSummary` from `review::overview(&preview.files)` (the host's current preview for an outstanding
  proposal, retained evidence when decided), trimmed to the wire bounds; state from `ProposalSummary.status` and
  `reverted_by`; `content` from §5.
- **Triggers** (mirroring `AgentNotes`; only to paths that negotiated `change-cards`):
  1. after a delivered batch, for the agent answers (`MessagePosted` with `agent`) in it: new
     `SessionAuthority::change_cards(records)`;
  2. on Resume: `SessionAuthority::current_change_cards()`, the 256 most recent;
  3. on change (publication, decision, revert, conflict): `announce_cards(core, proposal)` queued through
     `CommitNotifier::queue_change_cards`. T1 verifies which change notice the share runtime already receives for a
     proposal change (`ConversationChanged` for its discussion is expected) and hooks there; no polling, no idle
     SQL (SPEC-018 REQ-118.4).
- No durable record, receipt or log change; `disclose_decisions` is unchanged.

## 5. Change content on demand (D7, D9, REQ-127)

- **Content list.** For each carded proposal the host builds one canonical JSON object from the proposal's retained
  evidence (immutable per proposal id, so its digest is stable):

```text
ChangeContent { v: 1, proposal: WireUuid,
  files: Vec<{ relative_path, kind: Modified|Added|Deleted|Renamed{from},
               before?: { digest, size }, after?: { digest, size },
               too_large?: true }>,                    // ≤ 64 entries
  omitted_files: u64 }                                  // entries beyond 64
```

  `before`/`after` are the entries' byte digests (`before_revision`/`after_revision`). A file whose version exceeds
  `MAX_OBJECT_BYTES`, or that would take the change past 32 MiB, is listed `too_large` without digests. The list is
  at most 64 KiB. The host installs it in its object store (content-addressed, as `read_manifest` installs files,
  `disclosure.rs:27`); no rendered HTML, rationale or run data.
- **Allow-list.** `SessionAuthority::object` (`authority.rs:953`) also serves a digest that is in the session's
  in-memory `card_objects` set: the content list digests and file digests of cards sent to that session. The set is
  filled by §4 selection (so it inherits its privacy rule) and rebuilt on Resume; it is never persisted and only
  used for members that negotiated `change-cards`. Any other digest stays `ObjectUnavailable` (SCN-391).
- **Guest fetch.** `Workbench::fetch_shared_change(proposal_id)` is a cancellable long operation (`operations`) on
  the background lane: fetch the content list, verify and decode it (bounds, canonical paths), then fetch each file
  version through the existing object requests, verifying digests and installing into the guest's object store. It
  records `content_fetched = 1` on the card row only after every listed object is stored, so nothing partial is
  shown (REQ-127.4). Failure or cancellation leaves the row unfetched and retryable; progress uses
  `OperationProgressed`, completion `OperationSettled`.
- **Offline (D3, D7).** Fetched content is kept with the card row and opens without the host. An unfetched change
  needs a live link: `shared_change_cards` reports `content_available: Fetched | Online | Offline`, and the
  interface disables Open in review with "Available while ‹Host› is online" for `Offline`.
- **Read model.** `Workbench::shared_change_review(proposal_id) -> SharedChangeReview { proposal_id, state,
  host_label, files: Vec<ProposalFile>, omitted_files, too_large: Vec<String> }`. The core builds each
  `ProposalFile` from the fetched sources with the same block and diff code as local proposals, and renders
  `after_html` locally through the reader (REQ-127.5; T2 verifies the shared function). It is not a
  `ProposalPresentation`: no decisions, acceptance digest or `ProposalOrigin` variant, so no review command can take
  it, and `ProposalOrigin`'s serialized evidence format is untouched.
- **Retention (D4).** Content objects stay referenced by the card row until the replica session is removed (leave or
  forget); T2 adds the table to those cleanup paths and checks the store's existing unreferenced-object handling
  covers them.

## 6. Guest store (`collaboration/guest.rs`, `collaboration/replica/`)

- `guest.rs` decodes `FrameKind::ChangeCards` like `AgentNotes` (`guest.rs:1467`) and calls
  `ReplicaSink::change_cards`.
- New module `replica/change_cards.rs` owns the table and its rules (its `upgrade_to_N`, `apply`, `for_conversation`,
  fetch bookkeeping).
- **Schema upgrade** (the next version; transactional, new table only, no rebuild; the previous build refuses the store):

```sql
CREATE TABLE replica_change_cards (
  session TEXT NOT NULL REFERENCES replica_bindings(session),
  proposal TEXT NOT NULL CHECK(length(proposal)=36),
  predecessor TEXT CHECK(predecessor IS NULL OR length(predecessor)=36),
  conversation_id TEXT NOT NULL REFERENCES conversations(id),
  after_message_id TEXT NOT NULL REFERENCES messages(id),
  state TEXT NOT NULL CHECK(state IN ('pending','accepted','rejected','reverted','conflicted')),
  summary TEXT NOT NULL CHECK(json_valid(summary)),
  content_digest TEXT NOT NULL CHECK(length(content_digest)=64),
  content_size INTEGER NOT NULL CHECK(content_size BETWEEN 1 AND 65536),
  content_fetched INTEGER NOT NULL DEFAULT 0 CHECK(content_fetched IN (0,1)),
  PRIMARY KEY(session, proposal)
);
```

- **Apply** (one writer transaction per message): skip a card whose conversation or message this replica does not
  hold, whose path is invalid, or that is the replica's own submission (`binding::submitted(key::proposal(..))`,
  `sink.rs:630`) (REQ-123.4). Upsert by `(session, proposal)`, keeping the excerpt in every state (D4); the content
  digest of a proposal never changes, so `content_fetched` survives updates. Publish `ConversationChanged` for each
  touched discussion.
- **Read model.** `Workbench::shared_change_cards(conversation_id) -> Vec<SharedChangeCard>` in `replica.rs`:
  `{ proposal_id, predecessor_id, after_message_id, state, overview: ProposalOverview, host_label,
  content_available }`, newest version per predecessor chain only (REQ-123.5). No `may_decide`: a guest card never
  decides (D5). `decides_proposals` is unchanged: it governs the replica's own proposals only.

## 7. Editors (D5)

Nothing new. Acceptance and revert stay host-local (SPEC-009 authority matrix). A guest Editor's own agent edit keeps
`PublishProposal` and its local card; a host change offers no decision on any guest. Neither `SharedChangeCard` nor
`SharedChangeReview` is accepted by any review command.

## 8. Desktop (`desktop/src/features/review`, `features/discussions`)

- `ipc/review.ts`: `sharedChangeCards(conversationId)`, `fetchSharedChange(proposalId)`,
  `sharedChangeReview(proposalId)`; Tauri commands with permissions `allow-…`; bindings regenerated.
- Split `ChangeCard` into a presentational `ChangeCardView({ model, state, actions })` (header, excerpt, one action
  row) used by the existing `ChangeCard` (unchanged behaviour) and a new `SharedChangeCard`. `changeCardModel` takes
  a `ProposalOverview` instead of a whole presentation.
- `SharedChangeCard`: header, excerpt and state label in every state; action row: grey "Waiting for ‹Host›" while
  pending (D6) and Open in review (disabled with the tooltip when `content_available` is `Offline`).
- Split `FullReviewDialog`'s body (`ReviewContent`, file list and diffs) from its footer. A new
  `SharedReviewDialog` uses the same body over `SharedChangeReview.files`, shows "Fetching the change…" while
  `fetchSharedChange` runs (Cancel closes and cancels), lists `too_large` files with "Too large to show here" and
  "‹n› more files not listed", and its footer shows "Waiting for ‹Host›" or the state, then Close. No
  `DecisionButtons`, Refresh or `RevertButton`.
- `useTranscriptSuggestions` reads shared cards on a replica and adds them as host-control slots after
  `after_message_id`, through the same slot limits as `transcriptSuggestions`; it refreshes on
  `ConversationChanged` like today's suggestion rows.
- Sentence case, existing tokens and styles (`review.css`); light and dark; side panel and popped-out window.

## 9. Validation

Per task in [tasks.md](tasks.md). The e2e scenario `people-change-card` turns its "unverified" note
(`people-change-card.scenario.mjs:58`) into assertions: the Commenter's card exists, matches the host's header and
count, has an excerpt and "Waiting for Alex", and no Accept / Reject; Open in review shows the file's diff with no
decision controls; after the host accepts, the card shows "Accepted" and keeps its lines.
