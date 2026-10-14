# Implementation Tasks — SPEC-018 People and agents in shared specifications

## Status, scope and inputs

- Status: **Plan approved by the user on 2026-10-15. No task is authorized yet; each task needs its own
  authorization.**
- Inputs: [requirements](requirements.md), [design](design.md), [analysis](analysis.md),
  [ADR-001](adrs/001-presence-separate-from-share-status.md),
  [ADR-002](adrs/002-agent-tag-replaces-comment-mode.md).
- Design reference: [private design reference removed] (offline copy:
  `desktop/design/people-and-agents/index.html`).
- Sizes: S (under half a day), M (about a day), L (two to three days).
- UI tasks end with real-window screenshots at 1200×800 in light and dark (`scripts/e2e`), in both the side panel and
  the popped-out window where relevant.
- Rust checks: `pwsh scripts/test-core.ps1 -p peer-spec-core <filter>`.
- Desktop checks: vitest for the touched modules.
- e2e: `node scripts/e2e/run.mjs <scenario>` after `pwsh scripts/run-desktop.ps1 -BuildOnly`.
- macOS commands are reported as not run.

## Order and dependencies

```text
T1 → T2 → T3                 presence (no wire change), then UI presence
T4                           join requests and joining UI (independent of T1–T3)
T5                           transcript layout B (independent)
T6 → T7                      message box and markers, then private discussions
T8 (needs T1, T6)            activity capability: cooking, typing, addressed marker on the wire
T9 (needs T8)                agent requests and steering
T10 (needs T5)               change cards
T11 (needs T6)               # references
T12                          documentation and full e2e pass (after each user-visible task, incrementally)
```

## Tasks

### T1 — Host and guest presence correctness and no idle SQL (M)

Owner: `collaboration/host.rs`, `guest.rs`, `hosting/runtime.rs`, `replica/sink.rs`, `transport.rs` (option).

- Implement design §7 items 1, 2, 5, 6, 9 and, if cheap, 10.
- Decide the "no SQLite" test seam: `instrumentation` counters or a debug-only counter.
- Tests:
  - SCN-354: A then B within 200 ms ends at B.
  - SCN-355: an idle host makes no presence or runtime SQL for a simulated interval.
  - A guest echo makes no SQLite read.
  - Presence expiry at 6 s.
- Covers REQ-118.1, .2, .4, .5 and .8.

Done 2026-10-15:
- Host (`host.rs`): an update within 200 ms of the accepted one is kept as the member's pending latest update and
  accepted when the interval allows. `presence_version` is an `AtomicU64` on `Shared`, bumped under the state lock;
  the presence worker compares it before it locks or copies. `HostSession::presence_version()` is new.
- Expiry: `HostTimings::presence_expiry` (6 s). A presence path without any frame for that long hides the member's
  entry; its next frame (update or heartbeat) shows it again. Disconnect still removes it at once.
- Guest (`guest.rs`): it already sent the latest value; `presence_version` is now an `AtomicU64` checked before the
  lock and the copy.
- Runtime (`hosting/runtime.rs`): the presence diff stays until T2 replaces it, but it compares
  `presence_version()` and reads nothing, so presence-only changes still reach the UI as `ShareChanged`.
- `awaits_decision` notice: no change notice is guaranteed for a decision. A rejection changes no file, and its
  `EditingChanged` and `DiscussionGroupChanged` are deduplicated. So `review::publish_decision`, the funnel of every
  decision path, raises an in-memory signal on the hosted share (`Shares::proposal_decided`). The runtime runs
  `review::decided_publications` only after that signal. The signal starts set, so the first tick checks once.
  A failed disclosure keeps it raised.
- Guest sink (`replica/sink.rs`): the specification ID is cached per binding (`OnceLock`). A presence state that
  differs only in the guest's own entry announces nothing and reads nothing.
- Test seam: `instrumentation` has no statement counter. `CoreState` counts writer sections and read connections
  under `#[cfg(test)]` (`store_accesses()`). Production builds have no field and no cost.
- Option 10 (`IoPause` up to 50 ms) skipped. Workers receive with a 20 ms deadline (`POLL_SLICE`), so a longer pause
  does nothing unless those loops change. That belongs with the Q8 readiness work.
- Tests:
  - `host_tests.rs`: `a_presence_update_within_the_interval_is_kept_and_the_latest_wins` (SCN-354) and
    `a_silent_presence_path_expires_and_its_next_frame_restores_the_entry`.
  - `hosting/tests.rs`: `an_idle_share_and_its_presence_changes_read_nothing_from_the_store` (SCN-355) and
    `the_runtime_discloses_a_rejection_after_the_decision_signal`.
  - `replica/tests.rs`: `the_echo_of_own_presence_reads_and_announces_nothing`.
- Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib collaboration::` passed (200 passed, 3 ignored),
  including the five new tests. The macOS and FFI builds were not run (no FFI change).
- Deferred to T2: `PresenceChanged`, the in-memory `presence_status`, and removing the runtime's presence diff.
  Until then a guest's own `open_file` in `replica_status` refreshes only with the next other change.

### T2 — `PresenceChanged` and in-memory `presence_status` (M)

Owner: `change_feed.rs`, `collaboration/hosting.rs`, `replica.rs`, the bindings, `peer-spec-ffi/src/changes.rs`.

- Implement design §7 items 3, 4 and 8. Regenerate the Tauri bindings and state the binding change explicitly.
- Tests:
  - `hosting/tests.rs`: `set_host_open_file` publishes `PresenceChanged` and no `ShareChanged`.
  - The replica equivalent.
  - The FFI maps the notice to a no-op.
- Covers REQ-118.3 and .7.

### T3 — UI presence consumers (S)

Owner: `desktop/src/features/collaboration/` (`usePresence`, `useSharing`, avatar row, `CodeContext`).

- Implement design §7 item 7.
- Tests:
  - `entityCache.test.ts` (new kind).
  - `CollaborationControls.test.ts`.
  - e2e `share-join`: the host's tooltip shows "viewing ‹file›" after the guest opens it (SCN-356).
- Covers REQ-118.6.

### T4 — Join requests and joining (L)

Owner:
- `features/collaboration/`: `CollaborationControls`, the new `PeoplePopover`, `JoinDialog`, `JoinWaitingChip`.
- `features/home`.
- `features/projects`: the sidebar row.
- Core: `pending_join_counts`.

- Implement design §1 and §2.
- Tests:
  - A core count test.
  - Vitest for the popover model (Admit gated on the code).
  - e2e `share-join` extended for SCN-335 to SCN-339: badge, toast once, sidebar dot, Home row, expiry, the
    known-person rejoin and the waiting chip.
- Covers REQ-111 and REQ-112.

### T5 — Transcript layout B and agent naming (M)

Owner: `features/discussions/transcriptMarkup.ts`, `discussionModel.ts`, `renderer/reader.css`, `theme/tokens.css`,
the new `personColor.ts`.

- Implement design §3, including the "Worked for" disclosure and the reasoning summary for your own agent. Verify
  the reasoning field first.
- Tests:
  - Markup unit tests for SCN-340 to SCN-342.
  - e2e screenshots in the side panel and the popped-out window.
- Covers REQ-113.

### T6 — One message box, autocomplete and markers (L)

Owner:
- `features/composer/`: `Composer.tsx`, `agentAddressing.ts`, the generalised completion popup.
- `transcriptMarkup.ts`: the "Asked agent" / "Edit by" label and the waiting line.
- Core, only if needed: a nullable `addressed` column with a transactional upgrade.

- First, verify whether the run snapshot records its triggering message and intent (design §4.4). Record the result
  here.
- Implement design §4.1, §4.2 and §4.4. Leave the model picker untouched.
- Tests:
  - Composer vitest for SCN-343 to SCN-345, SCN-347, SCN-363, SCN-364, SCN-367 (token and chip sync), SCN-369
    (first-entry tag) and SCN-370 (send label).
  - Token codec round trip and per-reader labels (SCN-368).
  - A submission-mode mapping test.
  - A label and waiting-line render test (SCN-346, SCN-370; own messages; others' labels arrive in T8).
  - e2e on a solo spec and a shared spec.
- Covers REQ-114.

### T7 — Private discussions (M)

Owner: the discussions creation UI, the core conversation creation and `hosting/authority.rs` (verification), the
replica submission guard.

- First, verify the existing owner-only support (design §4.3). If a schema change is needed, it comes with a
  transactional upgrade and an older-build note.
- Implement the visibility choice, the lock, and the guest Edit refusal in the core (typed error) and in the UI.
- Tests:
  - SCN-350: nothing private reaches a peer, including counts and activity.
  - SCN-351.
  - Sharing a spec keeps existing discussions private unless included.
- Covers REQ-116.

### T8 — `presence-activity` capability: cooking, typing, addressed (L)

Owner: `protocol/presence.rs`, `hello.rs`, `host.rs`, `guest.rs`, `agent/persistence.rs` (wake hint), the composer
typing report, the cooking and typing lines.

- Implement design §6 and §8 (`presence-activity`).
- Tests:
  - Frame-size limit.
  - Negotiation with and without the capability (SCN-358).
  - Activity relayed both ways and cleared on disconnect (SCN-353).
  - A private turn is never sent.
  - Typing debounce and expiry (SCN-357).
  - Cooking line and elapsed time (SCN-352).
  - Others' markers (SCN-346 for peers).
  - Q4 waiting text.
- Covers REQ-117, REQ-119 and REQ-114.7 (peers).

### T9 — Talking to another person's agent and steering (L)

Owner: the core `discussions` read model (introduced agents), the policy (agent settings and the per-person
override), the receipt path in `replica` / hosting (run or hold for approval), capability `agent-requests`, the
owner's Approve / Decline and Steer actions, the composer tag target, Settings › Agents and the person card,
`agent/steering.rs` integration.

- Implement design §5 (rewritten 2026-10-15 for D18).
- Tests:
  - SCN-348, SCN-349, SCN-371, SCN-372, SCN-373, SCN-374.
  - SCN-365 (steer only on the owner's action, author attribution, "steered" event).
  - SCN-366 (fallback to follow-ups).
  - The attention badge count.
  - With the default policy nothing runs on receipt (SPEC-009 SCN-149 stays green); the host refuses a tag for an
    agent that is not introduced.
- Covers REQ-115.

### T10 — Change cards (M)

Owner: `transcriptMarkup.ts`, the proposal summary DTO (a bounded excerpt, if missing), the review command wiring.

- Implement design §9.
- Tests:
  - SCN-359 Accept goes through normal review.
  - SCN-360 Commenter sees no decision buttons.
  - The excerpt is bounded.
- Covers REQ-120.

### T11 — `#` references (L)

Owner: the new `references.rs` (codec, resolve, rank) beside `skill_mentions.rs`, the composer completion source,
the renderer chip, submission context.

- Implement design §10.
- Tests:
  - Codec round trip.
  - Older-build text readability.
  - SCN-361 (the agent receives the referenced text within the capture limits).
  - SCN-362 (missing target).
- Covers REQ-121.

### T12 — Documentation and end-to-end pass (S, repeated)

- After each user-visible task, update `docs/features/collaboration.md` and `docs/features/discussions.md` with the
  focused validation commands.
- At the end, run the e2e scenarios (`share`, `share-join`, `discussion-people`) and store screenshots in
  `evidence/`.
- Covers REQ-122.5.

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
| 122 | All (bindings T2/T6, schema T6/T7 if needed, capabilities T8/T9, docs T12) |
