# Implementation Tasks — SPEC-019 Change cards for guests

## Status, scope and inputs

- Status: **Draft, 2026-10-15; nothing implemented as of 2026-10-16. No task is authorized; each needs the user's
  authorization after the requirements and design are approved and re-specified for SPEC-020's card (see the requirements status).**
- Inputs: [requirements](requirements.md), [design](design.md),
  [ADR-001](adrs/001-change-cards-travel-as-host-notes.md).
- Sizes: S (under half a day), M (about a day), L (two to three days).
- Rust checks (Windows): `pwsh scripts/test-core.ps1 -p peer-spec-core <filter>`.
- Bindings: `$env:PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1; pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings`,
  then `pwsh scripts/test-core.ps1 -p peer-spec-desktop --lib`.
- Desktop checks (from `desktop/`): `npm run typecheck`, `npx vitest run <paths>`, eslint and prettier on changed
  files.
- e2e: `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs people-change-card`.

## Order and dependencies

```text
T1 → T2 → T3 → T4 → T5 → T6
T1 wire, selection, content list; T2 guest store (next schema version); T3 host triggers and object allow-list;
T4 guest fetch and review read model; T5 desktop card and read-only review; T6 e2e and documentation
```

## Tasks

### T1 — Wire capability, card summaries, content list and host selection (M)

Owner: `collaboration/share.rs`, `protocol/frame.rs`, `protocol/hello.rs`, `collaboration/hosting/disclosure.rs`.
Suggested worker: opus, medium effort (wire contract, privacy rule).

- Implement design §3, §4 "Selection" and "Content", and §5 "Content list": `CHANGE_CARDS`,
  `FrameKind::ChangeCards`, `ChangeCards` and `ChangeContent` types with `check()`, `disclosure::change_cards`,
  installing the content list object.
- Verify and record here: the change notice the share runtime receives for a proposal publication, decision,
  revert and conflict (for T3); how predecessor chains show in the host's transcript (REQ-123.5); that the evidence
  objects named by `before_revision`/`after_revision` are in the host's object store; the replica session delete
  paths (for T2).
- Tests:
  - golden Hello with `change-cards`; negotiation with and without it (SCN-384);
  - `check()` bounds: rows, row bytes and truncation, headings, cards per message, invalid path refused; a maximal
    message fits 80 KiB (SCN-383);
  - content list: canonical bytes and stable digest, ≤ 64 entries with `omitted_files`, `too_large` past 16 MiB per
    version or 32 MiB per change, no HTML or rationale (SCN-390 host part);
  - selection: a disclosed discussion's `LocalRun` and `PeerPublication` proposals only; nothing for an "Only me"
    discussion, an undisclosed or deleted one, a `Revert` or a creation proposal (SCN-382); no card before its
    placement message is disclosed.
- Covers REQ-125, REQ-126.1, REQ-127.4 (host bounds).
- Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- collaboration:: review::presentation`.

### T2 — Guest store, apply and card read model (M)

Owner: `collaboration/replica/change_cards.rs` (new), `replica/sink.rs`, `collaboration/guest.rs`,
`collaboration/replica.rs`, `storage.rs` (upgrade entry). Suggested worker: opus, medium effort (schema, sink).

- Implement design §6: its schema upgrade (new table only, `rebuilds_tables: false`), `ReplicaSink::change_cards`,
  apply in one writer transaction with the skip rules, `ConversationChanged` per touched discussion,
  `Workbench::shared_change_cards` (newest per chain, `content_available`), cleanup with the replica session.
- Tests:
  - the schema upgrade keeps every row and creates an empty table (SCN-386);
  - apply: unknown conversation or message skipped; own submission skipped (SCN-377, Mina's side); update replaces
    and keeps lines and `content_fetched` in every state (SCN-378, SCN-379, SCN-380); conflicted (SCN-381);
  - read model: placement after the message, newest version only, `ProposalOverview` shape, restart keeps cards
    (SCN-385);
  - `guest_tests.rs`: frames from a capable host reach the sink; none from a host without the capability.
- Covers REQ-123.1, .4, .5, REQ-124.3–4, REQ-126.2.
- Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- storage collaboration::replica collaboration::guest`.

### T3 — Host triggers and object allow-list (M)

Owner: `collaboration/host.rs` (`CommitNotifier::queue_change_cards`, path gating), `collaboration/hosting/authority.rs`
(`SessionAuthority::change_cards`, `current_change_cards`, `announce_cards`, `object` with `card_objects`),
`hosting/runtime.rs` (hook found in T1). Suggested worker: opus, medium effort (concurrency, privacy, no idle SQL).

- Implement design §4 "Triggers" and §5 "Allow-list"; only paths that negotiated `change-cards` receive frames or
  the extended allow-list; Resume sends at most 256 and rebuilds the set; no polling, no idle SQLite reads (SPEC-018
  SCN-355 stays green).
- Tests (`hosting/tests.rs`, `host_tests.rs`):
  - an agent answer with a proposal produces one card after its batch (SCN-375 core part);
  - accept, reject, revert and conflict each queue the updated card (SCN-378, SCN-380, SCN-381);
  - a reconnecting member receives the current cards (SCN-379);
  - a member without the capability receives none and keeps applying events (SCN-384);
  - an "Only me" Edit produces no frame; its content and evidence digests, and any digest of an uncarded proposal,
    are `ObjectUnavailable` on the object path, also for a member without the capability (SCN-382, SCN-391).
- Covers REQ-123.1, REQ-124.1–2, REQ-125.1.
- Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- collaboration::`.

### T4 — Guest fetch and read-only review model (M)

Owner: `collaboration/replica/change_cards.rs` (fetch bookkeeping), `collaboration/guest.rs` (object requests),
`collaboration/replica.rs` (`fetch_shared_change`, `shared_change_review`), `review` (shared block and diff builder
reused, not copied), `operations`. Suggested worker: opus, medium effort (cancellation, verification).

- Implement design §5 "Guest fetch", "Offline", "Read model" and "Retention".
- Tests:
  - fetch over a test host: list then files, digests verified, objects installed, `content_fetched` set only after
    the last object (SCN-387 core part);
  - a corrupt or oversized object, a cancelled fetch and a dropped link leave the row unfetched and retryable;
  - `shared_change_review` blocks equal the host's for the same evidence (REQ-127.5); `too_large` and
    `omitted_files` (SCN-390);
  - offline: a fetched change reads without a link after restart (SCN-388); an unfetched one reports `Offline`
    (SCN-389);
  - no review command accepts the shared ids (SCN-376 core part).
- Covers REQ-127.1, .3–.5, REQ-124.3.
- Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- collaboration::replica collaboration::guest review::`;
  then bindings (see above) and `pwsh scripts/test-core.ps1 -p peer-spec-ffi --lib --no-run`.

### T5 — Desktop guest card and read-only review (M)

Owner: `crates/peer-spec-desktop/src/commands/review.rs` (commands, permissions), `desktop/src/ipc/review.ts`,
`desktop/src/features/review/ChangeCard.tsx`, `changeCardModel.ts`, new `SharedChangeCard.tsx`,
`FullReviewDialog.tsx` (body/footer split), new `SharedReviewDialog.tsx`, `ProposalSuggestions.tsx`
(`useTranscriptSuggestions`), `review.css`. Suggested worker: sonnet, high effort.

- Implement design §8. `ChangeCard` and `FullReviewDialog` behaviour on the host is unchanged (SPEC-018 SCN-359
  stays green).
- Tests (vitest): `changeCardModel` from an overview; `SharedChangeCard` pending ("Waiting for ‹Host›", excerpt,
  Open in review, no Accept / Reject / Refresh / Revert / Show in document for every role, SCN-375, SCN-376),
  decided with lines (SCN-378, SCN-380), conflict (SCN-381), Open in review disabled with the tooltip when offline
  (SCN-389); `SharedReviewDialog` fetching, read-only footer, too-large and omitted files (SCN-387, SCN-390); slots
  placed after `after_message_id` within limits; the host's card and dialog tests unchanged.
- Covers REQ-123.2–3, REQ-124.1, REQ-127.1–2, REQ-126.3.
- Validation: `npm run typecheck`; `npx vitest run src/features/review src/features/discussions`; eslint and
  prettier on changed files. Real-window screenshots at 1200×800 in light and dark, side panel and popped-out
  window, through T6.

### T6 — e2e and documentation (S)

Owner: `scripts/e2e/scenarios/people-change-card.scenario.mjs`, `docs/features/collaboration.md`,
`docs/features/discussions.md`, this spec's `evidence/`.

- Replace the "unverified" branch (`people-change-card.scenario.mjs:58`) with assertions: the Commenter's card
  exists, its header and "+2 −1" match the host's, it has an excerpt and "Waiting for Alex", and no Accept / Reject
  (SCN-375, SPEC-018 SCN-360); Open in review shows the requirements.md diff with Close and no decision or Revert
  control (SCN-387); after the host accepts, the card shows "Accepted" and keeps its lines (SCN-378). Screenshots
  `guest-t10-02-commenter-card`, `guest-t10-03-read-only-review`, `guest-t10-04-accepted`, light and dark, stored in
  `evidence/e2e-<date>/`.
- Docs: guest cards, states, the read-only review and offline behaviour, what guests cannot do, older versions see no
  card; focused validation commands.
- Not covered by e2e (core and vitest only): Editor role (SCN-376), Editor publications (SCN-377), offline restart
  (SCN-385, SCN-388, SCN-389), older peers (SCN-384), size bounds (SCN-390), object refusal (SCN-391).
- Covers REQ-126.4.
- Validation: `pwsh scripts/run-desktop.ps1 -BuildOnly`; `node scripts/e2e/run.mjs people-change-card` (then the
  other `people-*` scenarios once, as they share the session helper).

## Requirement coverage

| REQ | Tasks |
|---|---|
| 123 | T2, T3, T5, T6 |
| 124 | T2, T3, T4, T5 |
| 125 | T1, T3 |
| 126 | T1 (capability), T2 (schema), T4/T5 (bindings), T6 (docs) |
| 127 | T1 (content list), T3 (allow-list), T4 (fetch, model), T5 (dialog), T6 (e2e) |
