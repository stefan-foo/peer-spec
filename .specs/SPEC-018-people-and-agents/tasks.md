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

Done 2026-10-15:
- `ChangeKind::PresenceChanged { specification_id, version }` (`change_feed.rs`), not deduplicated: versions start
  again with a new session or link. `ShareChanged` no longer stands for presence.
- Host: `SessionAuthority::presence_changed(version)` is the callback. `Shared::presence_changed` (every presence
  change, under the state lock, so in version order) calls it, and `ShareAuthority` publishes the notice. `end_group`,
  `revoke` (it did not move the version before) and the session's end (`HostShutdown`) go through it too, and a share
  that starts or resumes announces its presence once. The runtime's presence diff is gone.
- Guest: `LiveStatus` owns presence: the host's last state, this person's own file and code context, the key pins its
  entries name (host, own, members read once when the link starts and grown by applied admissions) and its presence
  version. The sink publishes `PresenceChanged` for others' changes, connected / not connected and a present member
  named by its admission; `set_replica_open_file`, the linked-checkout watch and `leave_share` publish it for this
  person. The own entry is the local state, never the echo.
- `Workbench::presence_status(spec) -> Option<PresenceStatus>` (`collaboration/presence.rs`): `{ version, people:
  [{ pin, is_self, is_host, open_file, repository: { branch, head, outside_spec_changes } | null }] }`, host first,
  from memory; `None` unless hosted now or the replica link runs and is connected. `activity` and `typing` are left
  for T8.
- Removed `SharePerson.open_file`, `ShareStatus.host_open_file` and `ReplicaPerson.open_file` (binding change).
- FFI: a `PresenceChanged` variant the Swift app ignores (`WorkbenchChanges.swift`, `case .presenceChanged: break`),
  never `Resync`.
- Desktop: commands `presence_status`, `pending_join_counts`, `own_key_pin`; `ipc/collaboration.ts` wrappers;
  `entityKeys.presence(spec)` for `PresenceChanged` (no version: it restarts per session). Minimal call-site fixes
  only: avatars and the Share dialog show no open file until T3 reads presence.
- Also authorized with T2 (gaps found by T5):
  - REQ-113.3: `ConversationRunWorkSteps.reasoning_effort` (the effective level, else the requested one).
  - REQ-113.2: `PersonRef.pin` (remote person's key pin, `null` for this device's person) on messages, previews and
    starters; `Workbench::own_key_pin()` reads the device key without creating it. No schema change.
- Tests:
  - `hosting/tests.rs`: `the_hosts_open_file_publishes_presence_changed_and_no_share_changed` (zero store accesses,
    notice version equals `presence_status().version`, Stop ends presence); the SCN-355 test now expects
    `PresenceChanged`.
  - `replica/tests.rs`: `the_echo_of_own_presence_reads_and_announces_nothing` (now `PresenceChanged`, never
    `ShareChanged`) and `the_guest_presence_names_everyone_from_memory`.
  - `peer-spec-ffi` `changes::tests::a_presence_notice_is_its_own_kind_and_never_a_resync`.
  - `work_steps` batch test (reasoning level), `people` and summaries tests (pin), `wire` format test,
    `entityCache.test.ts` (presence kind).
- Validation run on Windows: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib collaboration::` (203 passed,
  3 ignored), `--lib people::`, `work_steps`, `summaries`, `wire::`, `conversations::` passed;
  `pwsh scripts/test-core.ps1 -p peer-spec-ffi --lib changes` passed; bindings regenerated with
  `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1 pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings`, then
  `-p peer-spec-desktop --lib` passed (47); `npm run typecheck` and
  `npx vitest run src/app src/features/collaboration src/features/discussions src/features/composer` (plus the
  reader and review tests touched) passed. Not run: macOS build and Swift (`CARGO_BIN="$(command -v cargo)"
  ./scripts/build-app.sh`), e2e.

### T3 — UI presence consumers (S)

Owner: `desktop/src/features/collaboration/` (`usePresence`, `useSharing`, avatar row, `CodeContext`).

- Implement design §7 item 7.
- Tests:
  - `entityCache.test.ts` (new kind).
  - `CollaborationControls.test.ts`.
  - e2e `share-join`: the host's tooltip shows "viewing ‹file›" after the guest opens it (SCN-356).
- Covers REQ-118.6.

Done 2026-10-15 (desktop; no Rust, generated bindings or `renderer/protocol.json` changed):

- `usePresence(spec)` (`features/collaboration/usePresence.ts`) reads `presence_status` on `useCoalescedRead` with
  `entityKeys.presence`, and keeps the held object when the reading is equal (`samePresence`, `presenceModel.ts`).
  Its consumers: the title-bar avatar row (connected mark and "viewing ‹file›" for host and guest; `hostAvatars` /
  `guestAvatars` take presence, so neither `SharePerson.connected` nor `ReplicaPerson.present` is read for presence),
  the Share dialog's people list, the new people popover, `ThreadParticipants` (connected mark; it reads presence
  itself, so the thread does not re-render) and the code context (`useCodeContext(spec, presence)` re-reads
  `collaboration_context` when presence changes, since checkouts travel with presence and no longer publish
  `ShareChanged`).
- `useSharing` keeps the previous object when the reading is equal (`sameSharing`), so `DocumentReader`,
  `DiscussionsContext` and the composer do not re-render for a notice that changed nothing they show.
- T5 leftovers: `personColorOf(person, ownPin)` colours from `PersonRef.pin`, this device's own person from
  `own_key_pin` (`useOwnKeyPin`), else the identifier. `replicaPins` and the pins map through `DiscussionThread` ->
  `transcriptMarkup` -> `ThreadParticipants` are gone (`transcriptMarkup` takes `shared: boolean`, the own pin in its
  markers). Your own agent's answers show "‹model› · ‹level›" from `ConversationRunWorkSteps.reasoning_effort`
  (`useTranscriptWork` -> markers `reasoning`, worded by `reasoningLabel`); others' answers show the model only.
- Tests: presence and sharing equality and presence-derived avatars (`joinRequestModel.test.ts`,
  `collaborationModel.test.ts`), `CollaborationControls.test.ts` (SCN-356 tooltip from presence alone), the reasoning
  metadata in `transcriptMarkup.test.ts`, `ShareDialog.test.ts` (connected from presence). The presence kind in
  `entityCache.test.ts` came with T2.
- Validated on Windows from `desktop/`: `npx vitest run src/features/collaboration src/features/discussions
  src/features/home src/features/projects src/app src/ipc` (49 files, 283 tests passed), `npm run typecheck`,
  `npx eslint` and `npx prettier --check` on the changed files. Not run: e2e (`share-join` extended for SCN-356, see
  T4), a visual check in the rebuilt app, macOS suites. The cooking and typing lines wait for T8.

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

Core part done 2026-10-15 (with T2): `Workbench::pending_join_counts() -> Vec<PendingJoinCount { specification_id,
pending }>` from the live host sessions (only specifications with requests; no store access), the desktop command
`pending_join_counts` and `pendingJoinCounts()` in `ipc/collaboration.ts`; test
`pending_join_counts_come_from_the_hosted_sessions` passed. The UI part is open.

Desktop part done 2026-10-15 (no Rust or generated bindings changed; one capability added):

- Data: `JoinRequestsProvider` (`features/collaboration/JoinRequests.tsx`, mounted once in `App`) reads
  `pending_join_counts` on `entityKeys.joinRequests` (every `ShareChanged` marks it once per batch), then
  `share_status` of only the specifications with requests, for the names. It feeds the Share button, the sidebar,
  Home and the toasts. `joinRequestModel.ts` holds the wording and the one admission rule (`requestAdmission` over
  `canAdmit`) that the Share dialog and the popover share; their actions are one hook (`useShareActions`), and
  `RequestRow` (`ShareSections.tsx`) is the one request row: a Secured request takes its code with `show_share_code`
  as soon as it is shown, so the code sits in the request ("Check ‹Name› sees ‹code›"), and Admit stays disabled
  until it is on screen.
- `CollaborationControls`: the Share split button. With requests: accent tint on both parts, a count badge, the
  tooltip "‹Name› is asking to join" (or "and n others"), and the main part opens the `PeoplePopover` (requests,
  people with role and open file from presence, Copy invite link, Share settings…, "Visible nearby" while General
  access is Anyone nearby); otherwise it opens the Share dialog as before. The arrow's menu lists the nearby shares
  (`useNearbyShares`, searched only while the menu is open; Join opens the Join dialog for that listing), Join with
  link… (Ctrl+Shift+J, the app command) and Share this specification…. Nothing animates.
- Join toast: one per request key (session and request number), remembered in memory for the window's lifetime;
  `role="status"`, never focused, Review (opens the specification and its popover) and Close; it leaves with the
  request or after 12 s. While `document.hasFocus()` is false, a new request calls `requestWindowAttention()`
  (`ipc/window.ts`, `UserAttentionType.Informational`). Permission added: `capabilities/window-attention.json`
  (`core:window:allow-request-user-attention`, main window only), listed in `tauri.conf.json`.
- Sidebar: a dot (`JoinRequestDot`, tooltip "1 person asking to join") on a specification's row while it has
  requests and is not the specification shown (`sidebarJoinCount`). Home: Needs you lists "‹Name› is asking to join"
  rows with the specification and Review before the discussions, and counts them.
- Joining: the started join is the window's (`pendingJoin.ts`: a `ValueStore` and `usePendingJoinFollower`, mounted
  in `App`, which polls `join_status` and opens the joined specification). `JoinDialog` lists nearby shares first,
  the invite link below, then "Your name", with no step indicator; Close leaves the join running. `JoinWaitingChip`
  in the title bar shows "Waiting for ‹Host› to admit you · ‹code›" ("Connecting to ‹Host›…" before, "Joining…" once
  admitted) with Cancel, and a failure with Dismiss; it leaves when the join completes and the "Shared by" control
  takes over. `onJoined` is gone from the dialog and from Home's "Shared with you".
- Tests: `JoinRequests.test.ts` (toast once per request, also after it left and came back; no focus; attention only
  while unfocused; Review reaches a Share button shown later, once), `joinRequestModel.test.ts` (announce once, keys
  across sessions, sidebar counts, tooltip, Admit gated on the code, people metadata, Visible nearby),
  `CollaborationControls.test.ts` (badge, tint and tooltip, SCN-335; popover with the code inline and Admit only
  after it, SCN-336; Review), `JoinDialog.test.ts` (closing keeps the join in the chip with the code and Cancel,
  SCN-339), `homeModel.test.ts` (Home rows), `entityCache.test.ts` (the join-requests key).
- e2e written, not run: `share-join` goes Home before the guest asks and checks the toast once, the sidebar dot and
  the Home row (SCN-335); Review into the popover with the code inline, the badge and the tooltip; Admit as Commenter
  (SCN-336); the guest's waiting chip after closing the dialog (SCN-339, by invite link); the avatar tooltip
  following the guest's file (SCN-356); and a Leave and Reconnect that raises no request (SCN-338). `share` opens the
  split button's menu and Share this specification…. To run: `pwsh scripts/run-desktop.ps1 -BuildOnly`, then
  `node scripts/e2e/run.mjs share share-join`.
- Validated: as under T3 (same run). Not run: e2e, screenshots in light and dark, the host's capability test
  (`pwsh scripts/test-core.ps1 -p peer-spec-desktop --lib app_windows`), macOS suites.
- Missing from the core: (1) the request's age or arrival time (`ShareRequest` has neither, so a request reads
  "New device · nearby" or "· invite link" without "40 s ago"); (2) an expiry signal: an expired request only leaves
  `pending`, so its row leaves without the "Expired" state of REQ-111.7 / SCN-337 (not inferred from timing; the e2e
  has no expiry step). The nearby join from the split menu needs a specification open on the guest and discovery
  between the two apps, so `share-join` joins by link and the nearby path of SCN-339 is covered by unit tests only.
  `docs/features/collaboration.md` is left for T12.

Core part done 2026-10-15 (arrival time and expiry; closes the two missing core pieces above):

- `PendingRequest` (host session) and `ShareRequest` gain `arrived_at_ms` (the host's wall clock at arrival) and
  `expired`. When the pairing lifetime passes without a decision, the host marks the request expired and pushes the
  new `HostEvent::RequestExpired` (so `ShareChanged` is published). It tells the guest `Expired`. The request stays
  listed for `HostTimings::expired_shown` (5 s; the worker keeps its enrollment slot meanwhile), then leaves with
  `RequestWithdrawn`. A decision made at the last moment still wins.
- An expired request refuses Admit, Decline and Show code (`AdmitError::NotPending`). It does not count towards the
  pending limit or `pending_join_counts`, so the badge drops at once.
- Desktop: `RequestRow` reads "New device · nearby · 40 s ago" (`requestAge`, from `arrived_at_ms` with the new
  shared `useSecondClock`) and "· Expired" with Admit, Decline, the role pop-up and Show code disabled. Only the
  core's `expired` decides expiry; the age never does. `askingRequests` leaves expired requests out of the Share
  button badge and tooltip, the toasts and Home.
- No schema change. FFI does not map `ShareRequest`.
- Validated: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib` with filters `collaboration::` (210 passed, including
  the new `an_expired_request_is_listed_as_expired_before_it_leaves`), plus
  `-p peer-spec-desktop bindings` (bindings regenerated). From `desktop/`: `npm run typecheck`, and `npx vitest run`
  over review, collaboration, discussions, components, projects and home (318 passed; new tests: `requestAge`,
  `askingRequests`, and the Share dialog's expired row for SCN-337). Eslint and prettier ran on the changed files.
- Not run: e2e (`share-join` has no expiry step), the rebuilt app, macOS suites.

### T5 — Transcript layout B and agent naming (M)

Owner: `features/discussions/transcriptMarkup.ts`, `discussionModel.ts`, `renderer/reader.css`, `theme/tokens.css`,
the new `personColor.ts`.

- Implement design §3, including the "Worked for" disclosure and the reasoning summary for your own agent. Verify
  the reasoning field first.
- Tests:
  - Markup unit tests for SCN-340 to SCN-342.
  - e2e screenshots in the side panel and the popped-out window.
- Covers REQ-113.

Done 2026-10-15 (desktop UI and renderer CSS; no Rust or generated bindings changed):

- `personColor.ts` (FNV-1a of the pin, index 0 to 7), eight `--person-*` tokens plus `--person-on` in `tokens.css` and,
  because the renderer iframe cannot read the app's tokens, repeated in `renderer/hosts/tauri.html`. `authorLabel` now
  gives "Agent" / "‹Name›'s agent". `transcriptMarkup.ts` emits `is-own` / `is-person` / `is-agent`, a `person-N` class
  (the renderer drops `style` and `data-*`, so the colour is a class that `reader.css` maps to `--person`), the avatar,
  `is-continued` (same author within 5 minutes), a separate hover/focus time element and the "Worked for" line. Nothing
  shared-only is emitted when the specification is not shared (`sharedPins` is `null`). Layout B is in `reader.css`
  with token overrides in `tauri.html`; `ThreadParticipants` fills the thread bar's participants slot (T3 adds presence
  there).
- Reasoning finding: no reasoning *level* reaches the transcript. `AgentRun` holds `requested_reasoning_effort` and
  `effective_reasoning_effort`, but the transcript reads `ConversationRunWorkSteps` (`run_id`, `status`, `steps`) and
  `Message.author` holds provider and model only, so the metadata shows the model alone ("Opus 5.5"). The reasoning
  *summary* is persisted: `ReasoningSummary` steps carry it in `detail`, and the own-agent disclosure shows those with
  the commands. A core lane must add the level (for example `reasoning_effort` on `ConversationRunWorkSteps`, then the
  optional message field of design §3 for peers' answers).
- Other gaps for a core lane: (1) a peer's answer has no duration source (no run, no wire field), so another person's
  "Worked for ‹d›" renders only when a work model exists for the message and is absent today; (2) `PersonRef` carries no
  pin and `SharePerson` no person id, so the host cannot map a message's person to a pin and this device's own person has
  no readable pin: colours fall back to the person identifier there and can differ from what peers show (REQ-113.2).
- Validated: `npx vitest run` for `src/features/discussions` and `src/features/collaboration` (markup tests for
  SCN-340 to SCN-342, colour, grouping, participants), `npm run typecheck`, `npx eslint` and `npx prettier --check` on the
  changed files. A static preview of the markup with the real stylesheets was checked in dark appearance only.
  Not run: e2e screenshots in the side panel and the popped-out window (left to the integrator, with `ThreadParticipants`
  and the hover time), macOS suites.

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

Done 2026-10-15 (desktop UI and renderer CSS only; no Rust or generated bindings changed):

- Step 0: the core records each run's trigger and intent in its immutable capture manifest
  (`AgentAction { intent, trigger_message_id, trigger_message_version }`, `agent/types.rs`, `agent/capture.rs`), but
  no interface DTO carries it: `AgentRun` has `captured_message_version` only, `ConversationRunWorkSteps` has `run_id`,
  `status` and `steps`, and `AgentAction` is exported to `bindings.ts` without being used by any command result. Own
  markers are therefore not derivable today. Skill mentions are a core codec (`skill_mentions.rs`: encode, decode,
  `locate` over IPC); the composer projects them as compact names that serialize back to the canonical link
  (`mentionProjection.ts`). Agent and person tokens follow the same pattern.
- Composer (`features/composer/`): `agentTag.ts` holds the `AgentTag { tagged, action }` model, its mapping to the
  persisted `DiscussionComposerMode` (plain ↔ `comment`, Ask ↔ `ask`, Edit ↔ `agent`) and from there to `SubmitMode`
  (Post / Ask / Agent), the defaults, the send labels, the derived dimming and the first-entry rule, all from the loaded
  transcript. `agentAddressing.ts` is the single mapping from typed `@agent`, `/ask`, `/edit`, the `@` / `/` choices,
  the chip, its ✕ and Alt+1–3 to the tag, keeping token and chip in sync (at most one agent token; deleting it turns
  the tag off; ✕ removes it; the chip and shortcuts add none). `AgentTagBar.tsx` replaces the Comment / Ask / Edit
  control (chip with ✕ or an "@ Agent" button, Ask / Edit greyed with a tooltip when untagged, dashed and dimmed with
  "Still asking your agent"). Send is a text button ("Ask agent", "Edit with agent", "Start with agent", "Send",
  "Start"). `peerTokens.ts` is the TS side of the token codec (`[@agent](peer-agent:<person id>)`,
  `[@Jana](peer-person:<person id>)`) with per-reader labels; tokens are non-editable mentions in the projection
  (an edit that touches one removes it whole) and show as a link-coloured underline in the highlight layer, because
  the text area draws the words. The `$` completion is generalised into one list (`completion.ts`, `skillToken.ts`
  `findCompletionToken`, `useCompletion`, `SkillPopup`) with `@` (your agent, then people) and `/` (`/ask`, `/edit`)
  sources; `#` (T11) adds a trigger and an item kind. Per D18 (350b59b) other people's agents are not listed; the
  token codec and labels already handle `peer-agent:<another person id>`, and the tag can gain a target field in T9.
- Transcript: `transcriptMarkup.ts` renders the own "Asked agent" / "Edit by agent" label as the first line of the
  bubble from an optional `addressed` map (empty until the core reports it) and the waiting line "The agent is
  working… ‹clock›" from the turn in progress that has no answer yet (`useTranscriptWork` `waiting`, existing run
  state). Others' labels remain T8.
- Core work still needed: (1) the codec beside `skill_mentions.rs` (encode, decode, locate) so the desktop stops
  decoding links itself; (2) person ids are device-local (`self` here, a UUID per remote person), so replication must
  translate token identities (local id ↔ key pin) or the format must carry pins, otherwise a peer reads Alex's
  `peer-agent:self` as their own agent; (3) `render_message` turns every non-citation link into a `<span>` and drops
  the target, so the transcript cannot draw tokens per reader or open the person card: it needs a token element with
  a renderer-protocol attribute; (4) `addressed: ask | edit` per message (from the run's `AgentAction`, or a nullable
  column for local messages, design §4.4) for the own labels; (5) drafts start with the core's `comment` default, so
  only new unposted drafts get the solo default from the composer; a posted discussion keeps its stored mode; the core
  should create drafts with the audience default; (6) `SharePerson` has no person id, so on the host the `@` list
  offers only people who already wrote (guests use `ReplicaStatus.people`). Not done: opening the person card from a
  token (no token element in the transcript yet), the "highlighted for her" style.
- Validated: `npx vitest run src/features/composer src/features/discussions src/features/collaboration
  src/features/settings` (289 passed; new: `agentTag.test.ts`, `agentAddressing.test.ts`, `peerTokens.test.ts`, the
  tag block in `composerSession.test.ts`, markers in `transcriptMarkup.test.ts`), `npm run typecheck`, `npx eslint` and
  `npx prettier --check` on the changed desktop files. Not run: e2e on a solo and a shared spec with screenshots, the
  rebuilt app, macOS suites.

Core part done 2026-10-15 (items 1–5 above; 6 and the person card stay open):

- Schema 28 → 29 (`conversations/addressed.rs` `upgrade_to_29`, transactional, no table rebuild): nullable
  `messages.addressed_action` (`ask` | `edit`) and `messages.addressed_agent_owner` (a `people(id)`, `self` for your
  own agent), both null or both set. Older builds cannot open the upgraded state. The upgrade backfills your own
  human messages from the run evidence that names them as trigger (capture manifests, then admissions' manifests;
  `Answer` → ask, `RequestEdit` → edit, the first run wins); a request queued but never admitted stays unmarked.
- Token codec `peer_tokens.rs`: `[@agent](peer-agent:<key pin>)` / `[@Name](peer-person:<key pin>)`, never device
  ids. `decode` uses the message Markdown parser, so code spans, fences and block quotes hold no tokens and an invalid
  pin is plain text; an older build reads a token as its link words. Your own pin is the device user key's;
  `encode_peer_token("agent", "self")` creates the key with `DeviceIdentity::load_or_create` (it writes only the key
  file); reading never creates it. Commands `encode_peer_token(kind, person_id)` → `EncodedPeerToken {source, label,
  kind, pin}` and `locate_peer_tokens(body)` → `LocatedPeerToken {kind, pin, label, names_reader, person, start/end
  utf8/utf16}`; a token for your own person is refused, a remote person needs a stored pin.
- Transcript: discussion messages render tokens as `<span class="peer-token[ is-reader]" data-ps-peer="agent|person"
  data-ps-peer-pin="<pin>">` with the per-reader label from the core ("@agent", "@‹Name›'s agent", "@‹Name›", an unknown
  pin's agent "@another person's agent"); renderer protocol `references.peerToken`, sanitizer rules, `reader.css`
  (link colour, no icon, a tint when it names the reader). Documents and proposals keep links as before.
- `Message.addressed: {action, agent_owner: PersonRef} | null` is set in `submit_and_act` (Ask, Agent; Post none) and
  when a follow-up or steer is delivered; Continue conversation does not mark. The transcript's own labels and the
  dimming read it (`noAddressedMessages` and the token heuristic are gone).
- Draft default: the core creates a new unposted draft (chat and inline) with Ask when the specification is not
  shared or joined and Comment when it is; `startWithDefault` and `defaultMode` are gone. Posted discussions keep their
  stored mode, so an existing solo discussion that stored `comment` does not start tagged (it would need a data
  migration).
- Composer: the session reads your agent's token on the first `@` or `/` (or before a send that leads with it), so
  opening a composer never creates the key; a deleted agent token now turns the tag off in the session too; `@`
  people come with core-encoded tokens (`useAddressablePeople`); pastes and adopted texts locate tokens. `sharing` is
  passed from `DiscussionThread`. FFI maps `Message.addressed` (unvalidated on macOS).
- Validated: `pwsh scripts/test-core.ps1 -p peer-spec-core` with filters `peer_tokens`, `storage::`,
  `conversations::`, `reader::`, `agent::`, `collaboration::`, `discussions`, `wire::`, `people::`, `review::`,
  `renderer_protocol` and the integration tests `conversations`, `workbench_flows`, `discussion_rules`, `agent_runs`;
  `-p peer-spec-ffi changes`; `-p peer-spec-desktop --lib` (bindings regenerated); `npm run typecheck`; `npx vitest run
  src/features/composer src/features/discussions src/app` (284 passed); eslint and prettier on the changed files. Not
  run: e2e, the rebuilt app, macOS suites. Resetting the device key changes your pin, so your older own tokens then
  read as another person's agent.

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

Done 2026-10-15:

- Verification finding: the core did not model owner-only discussions. Host disclosure sent every discussion created
  after sharing (or all of them when the share included existing ones), the replica outbox sent every new discussion
  whose first message was the person's own, and `disclosed_conversation` only refused guest commands for undisclosed
  discussions. A schema change was needed.
- Schema 29 → 30 (`conversations/visibility.rs` `upgrade_to_30`, adds columns only, no table rebuild):
  `conversations.visibility` and `drafts.visibility` (`everyone` | `only_me`, default `everyone`). Every existing
  discussion stays visible to everyone. Older builds cannot open the upgraded state.
- `DiscussionVisibility { Everyone, OnlyMe }` on `Draft`, `Conversation` and `DiscussionSummary`. The new command
  `set_draft_visibility(draft_id, visibility)` applies only to an unposted specification draft while the specification
  is shared or joined (`ComposerState.offers_visibility_choice`); otherwise it returns `InvalidInput`, and a posted
  discussion returns `Conflict`. It resets the draft's composer default: "Only me" behaves like solo and starts with your
  agent tagged with Ask, "Everyone" in a shared specification starts plain.
- Nothing private leaves the device: host disclosure and the guest outbox skip `only_me` discussions, also when a
  share includes existing discussions. A turn in a discussion visible to everyone does not capture owner-only
  discussions. A guest may delete its own owner-only discussion in the core (the desktop `canDeleteDiscussions` rule
  still hides that action for guests).
- Guest Edit refusal: in an owner-only discussion of a joined specification, `ComposerState.agent_mode_unavailable` is
  `SharedDiscussionRequired`. Edit admission (`admit_captured`) and queueing (`enqueue_queued`) refuse it with
  `WorkbenchError::SharedDiscussionRequired` (code `shared_discussion_required`). The host may Ask and Edit in its own
  owner-only discussion.
- Desktop: the composer of a new discussion in a shared specification shows "Visible to: Everyone / Only me". The
  tagged Edit choice is greyed with the tooltip "Edits need a shared discussion" when the core reports it unavailable.
  Private discussions show a lock ("Only you can see this discussion") in the list row and the thread header; the
  Phosphor `Lock` glyph comes from the approved 2.1.10 package.
- FFI maps the new error and fields; the Swift error presentation is updated (unvalidated on macOS).
- Not covered: project discussions on Home are never offered the choice. T8 activity must also leave private
  discussions out.
- Validated (`pwsh scripts/test-core.ps1`, private target):
  - `-p peer-spec-core` with filters `conversations::`, `collaboration::`, `storage::`, `wire::`, `agent::` and
    `discussions`. The tests include SCN-350 (`an_only_me_discussion_and_its_answer_never_reach_the_session`), SCN-351
    (`a_guests_only_me_discussion_stays_local_and_refuses_edits`), share keeps private
    (`sharing_with_existing_discussions_keeps_only_me_discussions_private`), the visibility choice and the schema 29
    upgrade.
  - The integration tests `error_codes`, `conversations`, `discussion_rules`, `agent_runs` and `workbench_flows`.
  - `-p peer-spec-ffi conversations`.
  - `-p peer-spec-desktop bindings` (bindings regenerated).
- Validated (desktop): `npm run typecheck`, `npx vitest run` over composer, discussions, agent, home, reader, review and
  components (479 passed), and eslint and prettier on the changed files.
- Not run: e2e, the rebuilt app, macOS suites.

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

Done 2026-10-15 (presence parts; the `addressed` wire part is not done, see below):

- Wire: capability `presence-activity` (`hello.rs` `PRESENCE_ACTIVITY`, optional; the golden Hello now lists
  `["presence","presence-activity"]`). `PresenceUpdate` and `PresenceEntry` gain `activity: { discussion, elapsed_ms,
  waiting_for_owner }` and `typing: { discussion }`, both optional and omitted when absent (`share.rs`
  `PresenceActivity`, `PresenceTyping`; `elapsed_ms` at most 2^53−1). Both sides strip them for a peer without the
  capability (`for_peer`), so an older peer's strict decoder never sees them, and the host ignores them from such a
  peer.
- Host (`host.rs`): the host's and each member's turn are kept as `ActivityRecord { discussion, started_at,
  waiting_for_owner }` on the monotonic clock and sent with their age; a resent age within 1 s is the same turn (no
  presence change). Typing is a 5 s lease (`TYPING_LEASE`): every report renews it, only a change of discussion is a
  presence change, and the share runtime's tick calls `HostSession::expire_typing` (an atomic check while no lease is
  held). Guest (`guest.rs`): `ReplicaLink::set_presence_activity` / `set_presence_typing`; every typing report moves
  the presence version so the renewal is sent, and an expired local lease is not sent.
- Activity source (`collaboration/activity.rs`): `agent::persistence::publish_run` calls `activity::run_published`
  after every run commit. With no live share or replica it returns at once; otherwise it maps a provider turn in
  progress (`Preparing`, `Running`, `WaitingForAnswers` = waiting for its owner, `Applying`; a queued run is not one)
  of a discussion turn (`DISCUSSION_TURN`) to its wire discussion, only where the share discloses it
  (`ShareAuthority::discloses`, the view `disclosed_conversation` reads) or the replica received or submitted it
  (`replica::shared_replica_discussion`: a `replica_sent` row without refusal). Every other turn is dropped there.
  Turns are kept per run (`RunActivities`; the latest started one is shown) on the `ActiveShare` and on the replica's
  `LiveStatus`; both are seeded once from the store under the writer when the share activates or the link starts.
  The store has no start time for a run, so a seeded turn's age starts at the seed. Nothing is written to SQLite.
- Typing: `Workbench::set_typing(specification_id, discussion: Option<String>)` (`None` ends typing, used after a
  send), desktop command `set_typing` (permission `allow-set-typing`), `ipc/collaboration.ts` `setTyping`. Only a
  disclosed (host) or shared (guest) discussion is reported; otherwise, and for a specification not shared now, it
  reports nothing. The composer (`useTypingReport`, `typingReport.ts`) reports the first keystroke at once, then at
  most every 3 s per discussion, and ends typing when the text empties or the composer leaves; never text.
- Read model (binding change): `PresencePerson` gains `activity: PersonActivity { discussion, elapsed_ms,
  waiting_for_owner } | null` and `typing: PersonTyping { discussion } | null`; `discussion` is the wire form
  (lowercase) and `elapsed_ms` the age at the read (the guest adds the time since the state arrived). The FFI exposes
  no presence, so nothing changed there.
- UI: `PeerActivityLines` under the transcript (reads presence itself through `usePresenceReading`; ticks once a
  second only while a turn counts): "‹Name›'s agent is cooking… 12 s", Q4 "‹Name›'s agent is waiting for ‹Name›",
  "‹Name› is typing…", grey caption text, no icon. Names come from the share's or the replica's people by pin
  ("Another person" for a pin not listed yet). `transcriptMarkup` labels every person's message to an agent by the
  agent's owner ("Asked agent" / "Edit by agent" for your own, "Asked ‹Name›'s agent" / "Edit by ‹Name›'s agent"
  otherwise) from `Message.addressed`.
- Key pin on `PresenceEntry` (altitude suggestion): not done. Hosts without the capability still send entries
  without pins, so the guest's member-to-pin bookkeeping (`PresenceIdentities`) would stay as a fallback: a second
  path, not one fewer.
- Not done, needs a decision: `addressed` on the shared message record. `MessagePosted` is a durable, hash-chained
  event (`events.rs`: a record's identity is its exact bytes) decoded with `deny_unknown_fields`, so the host cannot
  strip a field per peer, and an older replica would refuse such a record (`ReplicaFailure::Invalid`), against
  REQ-122.2. Options: (a) a non-durable control message `{ message, action, owner pin }` sent only to capable peers
  with the batches that hold the message, plus an optional field on the guest's `PostMessage` / `CreateDiscussion`
  inputs (commands are not chained) sent only when the host negotiated the capability; (b) accept that older builds
  cannot replay such logs (contradicts REQ-122.2); (c) a new event kind, on which an older replica pauses. Until then
  others' labels render only where `Message.addressed` is set locally.
- Tests: `presence_tests.rs` (a maximum state with activity and typing fits 8 KiB; exact bytes; stripping for an
  older peer; an age beyond 2^53 refused), `hello_tests.rs` (the capability is used only when both offer it,
  SCN-358), `host_tests.rs` (`agent_activity_travels_both_ways_and_leaves_with_the_member`, SCN-353;
  `a_member_without_the_capability_gets_presence_without_activity`, SCN-358, with a peer sending an older Hello
  through the test-only `guest::open_group_with_hello`; `the_host_clears_a_typing_lease_five_seconds_after_the_last_refresh`,
  SCN-357), `guest_tests.rs` (`agent_activity_is_relayed_both_ways_and_ends_with_the_connection`), `hosting/tests.rs`
  (`the_hosts_agent_turn_is_activity_only_in_a_disclosed_discussion`: a private turn is never shown, Q4, end, seed;
  `the_host_types_only_in_a_disclosed_discussion`), `replica/tests.rs`
  (`a_received_agent_turn_counts_on_locally_and_its_newer_age_is_no_change`), `activity_tests.rs`; vitest
  `peerActivityModel.test.ts` (SCN-352 elapsed, Q4, typing, nothing without presence), `typingReport.test.ts`
  (SCN-357: 20 s of typing gives 7 reports), `transcriptMarkup.test.ts` (SCN-346 for peers).
- Validation run on Windows: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- collaboration:: agent::persistence`
  (224 passed, 3 ignored) and, before formatting, `--lib -- agent:: wire:: presence` (429 passed); bindings
  regenerated with `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1 pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings`,
  then `-p peer-spec-desktop --lib` (47 passed) and `-p peer-spec-ffi --lib` (4 passed); from `desktop/`,
  `npm run typecheck`, `npx vitest run src/features/composer src/features/discussions src/features/collaboration src/app`
  (55 files, 347 tests passed), eslint and prettier on the changed files. Not run: e2e and screenshots (the lines
  need two apps and a running agent turn), a visual check in the rebuilt app, macOS suites
  (`./scripts/build-app.sh`).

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

Done 2026-10-15 (core, wire, desktop; macOS/FFI best effort):

- Wire (capability `agent-requests`, optional, golden Hello `["presence","presence-activity","agent-requests"]`):
  T8's deferred `addressed` uses option (a). Durable `MessagePosted` bytes are unchanged (REQ-122.2). Guest → host:
  an optional `addressed: { action: Ask|Edit, agent_owner: <key pin> }` on `PostMessage` and `CreateDiscussion`
  inputs, and a new command `ReportAgentOutcome { message, outcome: Approved|Declined|Steered }` (Commenter). The
  guest link sends both only when the host negotiated the capability (`share::for_host`: the field is removed, the
  command is settled locally as failed `IncompatibleProtocol`). Host → guest: a non-durable control frame
  `AgentNotes` (`FrameKind` 0x0b, at most 128 notes `{ message, addressed?, outcome? }`, owners by canonical
  lowercase pin) sent only on control paths that negotiated the capability: after each delivered batch for its
  messages, once after Resume (every outcome the session discloses), and when an outcome changes (queued per member
  through `CommitNotifier::queue_agent_notes`). New `ErrorCategory::AgentNotIntroduced`. A guest skips a note for a
  message or person it does not hold; a resume brings outcomes again.
- Host (`hosting/authority.rs`): `post` resolves `agent_owner` (the host's own pin is `self`, else `people` by pin)
  and refuses `AgentNotIntroduced` unless the author is the owner or the owner introduced the agent in that
  discussion; then marks the message (`messages.addressed_*`). `ReportAgentOutcome` needs a disclosed human message
  by someone else without another owner's outcome, and Approve/Decline only from the addressed owner
  (`agent_requests::may_record_outcome`), else `RoleDenied`; the outcome is announced after the commit. The host's
  own outcomes are relayed through `Workbench::relay_agent_outcome` → `Shares::agent_outcome_recorded`.
- Replica: the sink applies notes in one writer transaction (`mark_request`, `record_outcome`; an own outcome is
  marked received so it is not reported back). The outbox sends `addressed` for the person's human messages (own
  agent by this device's pin) and reports the own agent's outcomes (`outcome:<message>:<outcome>` keys);
  `retry_message` reads the device key only for a message it sends again.
- Schema 31 (`conversations/agent_requests.rs` `upgrade_to_31`, after T7's visibility schema 30; transactional, only
  new tables and a nullable column): `message_agent_outcomes(message_id, agent_owner, outcome)`, `agent_talk_settings`
  (one row, `ask_each_time`), `people.agent_talk` (nullable; never on `self`). A schema 30 build refuses the upgraded
  store. A discussion only you can read (T7) never has another person's agent: introductions, pending requests and
  posting a request all require `c.visibility='everyone'` (`VISIBLE_TO_EVERYONE`, `leaves_device()`).
- Owner side (`agent/requests.rs`): a request is pending while it is addressed to `self`, by another person, without
  an outcome; derived and durable (not held in memory as design §5 said), so it survives a restart. It is part of
  the one "needs you" rule (`PENDING_FOR_OWN_AGENT` in `summaries::NEEDS_YOU`) and shows as
  `DiscussionAttention::AgentRequest`, so Home and the toolbar count it. `approve_agent_request` admits the turn
  through `submit_and_act`'s admission (`admit_turn`) with the owner's composer model for that discussion, or, while
  the discussion's turn runs, keeps it as a follow-up "From ‹Name›: …" (REQ-115.7; never steers by itself);
  `decline_agent_request` records the outcome. "Without asking" (global `agent_talk_settings`, per-person
  `people.agent_talk` by key pin, every specification) is applied by
  `answer_agent_requests_without_asking`, called by the host's share runtime after a discussion change and by the
  replica's outbox follower before each pass; the default runs nothing on receipt. `steer_agent_with_message`
  sends another person's later message (after the running turn's trigger, `ConversationSnapshot
  .steerable_after_ordinal`) through Steer now, prefixed "From ‹Name›: …"; when the turn takes no messages it is
  kept as a follow-up with the reason (SCN-366). Only a steer that reached the turn records `steered`. No `answered`
  outcome: the answer is the agent's message.
- Local submission: `SubmitRequest.request_for: { person_id, action } | null` (Post only) marks the posted message
  for that person's agent; refused for your own person and for an agent not introduced in the discussion
  (`ConversationSnapshot.introduced_agents`). Private ("Only me", T7) discussions are never disclosed, so no other
  person's message, introduction or request can exist there.
- Interface contract (bindings): `SubmitRequest.request_for`, `AgentRequestFor`, `ConversationSnapshot
  .introduced_agents` / `.steerable_after_ordinal`, `Message.agent_request: { agent_owner, state:
  Waiting|Approved|Declined|Steered }`, `DiscussionAttention::AgentRequest`, `SettingsArea::AgentTalk`,
  `AgentRequestReceipt`, `SteerWithMessage`, `AgentTalkPolicy`, `AgentTalkSettings`. Desktop commands
  `approve_agent_request`, `decline_agent_request`, `steer_agent_with_message`, `agent_talk_settings`,
  `set_agent_talk_policy`, `set_agent_talk_override` (permissions `allow-…`). FFI: `DiscussionAttention
  ::AgentRequest`, `SettingsArea::AgentTalk`; `request_for` is always `None` (not offered on macOS yet).
- REQ-115.9: only an agent whose owner's introduction reached this device is offered, which needs the capability
  on the whole path, so a peer without it is never a tag target.
- Desktop: `ipc/composer.ts` (`approveAgentRequest`, `declineAgentRequest`, `steerAgentWithMessage`),
  `ipc/agentSettings.ts` (`agentTalkSettings`, `setAgentTalkPolicy`, `setAgentTalkOverride`). Composer: `AgentTag`
  gains an optional `owner`; the `@` list offers "‹Name›'s agent" for each introduced agent after "Agent", greyed
  with the tooltip "‹Name› is offline" when presence does not show its owner (SCN-349); the token is the existing
  `peer-agent:<pin>`; one agent tag per message; the send button reads "Ask ‹Name›'s agent" / "Edit with ‹Name›'s
  agent"; it sends `Post` with `request_for` and the tag stays on. A reloaded draft restores another person's agent
  tag as Ask. Transcript: status lines in the bubble ("Waiting for ‹Owner›", "Declined", "‹Owner› steered their
  agent with your/this message", "You steered your agent with this message"; `transcriptMarkup.ts` gained the status
  paragraph); Approve / Decline (owner only) and "Steer my agent" are rows under the transcript
  (`AgentRequestActions.tsx`), because the renderer allows no buttons and has no action message; a steer kept as a
  follow-up shows its reason as a notice. `useTranscript` also compares `agent_request.state`. Attention "Agent
  request" (Home "Open", row "Waiting for your approval"). Settings › Agent › Other people: "Let others talk to my
  agent". A new small `PersonCard` (no person card existed) opens from another person's avatar in the thread
  participants and has "Talk to my agent without asking" (the global value saves `null`). Not done: "Steer my
  agent" in the owner's composer status.
- Tests: `agent/requests_tests.rs` (SCN-371 introduction and refusals, SCN-348 waiting/attention/approve, decline,
  SCN-372 per-person "Without asking", SCN-374 follow-up while cooking, SCN-366 unsteerable turn, SCN-365 refusals),
  `conversations/agent_requests_tests.rs` (introduction, who may record outcomes, policy and override),
  `hosting/tests.rs` (`the_host_checks_introductions_and_takes_outcomes_only_from_the_owner`: refusal, unchanged
  durable record, notes, owner-only outcome; SCN-373 at the host: nothing runs there), `guest_tests.rs` (notes after
  the batch and on change, `addressed` reaches a capable host; `for_host` and the `AgentNotes` bounds),
  `replica/tests.rs` (`agent_notes_introduce_agents_and_requests_and_outcomes_travel_by_pin`),
  `storage/tests.rs` (`schema_29_upgrade_keeps_rows_and_asks_each_time`), golden Hello; vitest
  `otherAgentTag.test.ts`, `agentRequestModel.test.ts`, `AgentRequestActions.test.ts`, `agentTalk.test.ts`, and
  extended composerSession, discussionModel, homeModel, rowAgentStatus tests. Not covered: an actual steer into a
  live provider turn (needs a running provider session); two real apps over the network.
- Validation run on Windows: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- storage hello conversations
  agent:: collaboration wire people review creation` (898 passed, 21 ignored), `--test conversations --test
  project_trust` (23 passed); bindings regenerated (`-p peer-spec-desktop bindings`, 2 passed); `-p peer-spec-ffi
  --lib --no-run` compiles; from `desktop/`, `npm run typecheck`, `npx vitest run` (159 files, 860 tests), eslint and
  prettier on the changed files. Not run: clippy, e2e, a visual check in the rebuilt app, macOS suites
  (`./scripts/build-app.sh`; the FFI wiring is unvalidated there).

### T10 — Change cards (M)

Owner: `transcriptMarkup.ts`, the proposal summary DTO (a bounded excerpt, if missing), the review command wiring.

- Implement design §9.
- Tests:
  - SCN-359 Accept goes through normal review.
  - SCN-360 Commenter sees no decision buttons.
  - The excerpt is bounded.
- Covers REQ-120.

Done 2026-10-15 (desktop; no Rust, generated bindings or `renderer/protocol.json` changed):

- The renderer sanitizer forbids `button` and the protocol has no generic action message, so the card is not
  `transcriptMarkup.ts` markup. It is a host control in the existing inline suggestion slot after the answer
  (`useTranscriptSuggestions` -> `SuggestionCard`), so Accept and Reject need no renderer message. An outstanding
  proposal now renders `ChangeCard` (`features/review/ChangeCard.tsx`) in place of the one-line record: first file,
  "+n −m", the first changed lines (`ProposalDiffBlock`), Accept, Reject, Show in document and Open in review (the
  exact-source review, formerly "Review exact source"). Decided suggestions keep the record and Revert.
- `changeCardModel.ts` picks and trims the core's `ProposalBlock.rows` (removed and added rows of the first file, at
  most 6); no diff is computed. Accept is `review.decide(acceptAll)`, Reject `review.decide(reject)`, enabled as the
  core's `ProposalDecisions` say; the core still revalidates.
- Permission: `canDecideSuggestions(replica)` beside `canComment` (host and Editor decide; Viewer and Commenter see
  the card without Accept and Reject). There is no per-proposal permission flag from the core, so this follows the
  existing role precedent. Styles are in `features/review/review.css` (host controls are not in the renderer frame).
- Missing core pieces: (1) `section` on the proposal summary or presentation (heading path of the first change), so
  the card can say "file · section"; the card shows the file only. (2) `added` / `removed` line counts per
  proposal: the card sums the preview rows, which are "presentation authority only" and may be bounded. (3) a core
  permission flag for deciding a proposal (`ProposalDecisions` for the person's role) so TypeScript need not map roles.
  (4) `rows` are empty for added, deleted and renamed files: the card shows the kind only; a bounded `excerpt` for
  whole-file changes would fill it.
- Validated: `npx vitest run src/features/review src/features/collaboration src/features/discussions` (174 passed;
  new: `changeCardModel.test.ts`, the change card block in `SuggestionCard.test.ts`, `canDecideSuggestions`),
  `npm run typecheck`, `npx eslint` and `npx prettier --check` on the changed files. Not run: e2e and a visual check
  of the card in light and dark in the rebuilt app, macOS suites.

Core part done 2026-10-15 (closes the missing core pieces 1 to 4 above):

- `ProposalPresentation.overview: Option<ProposalOverview>` (`review/presentation.rs` `overview`) has these fields:
  - `relative_path`: the first file; a rename appears once, by its new path.
  - `section`: the heading path of the first change of a modified Markdown file, read from its before source by
    `reader::heading_path` (the document's Markdown options, now the `DOCUMENT_MARKDOWN` constant).
  - `added` and `removed`: counts over every file, from the block rows (a block holds all its changed rows), every
    line of an added or deleted file, and nothing for a rename.
  - `excerpt`: at most `MAXIMUM_EXCERPT_ROWS` (6) rows: a modified file's changed rows, or the first lines of an added
    (`Added`), deleted (`Removed`) or renamed (`Context`) file (`source_diff::whole_file_rows`).
- `ProposalPresentation.may_decide`: `collaboration::replica::decides_proposals`, true on this device's own
  specification and for a replica's Editor only. This is the existing `submit_edit` rule. The decision commands still
  revalidate.
- Desktop: `canDecideSuggestions` is deleted. `ChangeCard` shows Accept and Reject from `may_decide`. The header reads
  "file · section", with the innermost heading and the full path as its tooltip. The counts and excerpt come from
  the core (`changeCardModel(presentation)`); only the kind label and the other-file count still come from the review
  entries. `canDecide` is gone from `SuggestionCard` and `useTranscriptSuggestions`.
- FFI maps `overview` and `may_decide` (unvalidated on macOS).
- Validated (`pwsh scripts/test-core.ps1`): `-p peer-spec-core --lib` with filters `review::`, `reader::`,
  `source_diff` and `wire::` (153 passed), and `collaboration::` (210 passed). New tests:
  - `the_overview_names_the_first_changes_section_and_counts_every_file`
  - `whole_file_changes_have_a_bounded_excerpt_and_a_rename_counts_once`
  - `only_an_editor_decides_proposals_of_a_joined_specification` (SCN-360 core rule)
  - the real-proposal presentation test, extended
- Also validated: `-p peer-spec-ffi conversations` (the crate compiles) and `-p peer-spec-desktop bindings`. Desktop
  checks are as for T4 above (`changeCardModel.test.ts` and the section test in `SuggestionCard.test.ts`).
- Not run: e2e, a visual check of the card in the rebuilt app, macOS suites.

Refinement 2026-10-15 (matches the approved mockup `desktop/design/people-and-agents/index.html`, 5A; desktop only):

- The card has one header line (`requirements.md · REQ-002 Show common elements`: the section truncates with an
  ellipsis and has the heading path as its tooltip, `+n −m` at the end) and one action row: Accept (primary; the
  single-suggestion wording, not "Accept all"), Reject, Refresh only while the core blocks accepting for want of a current
  preview (`needsRefresh`: `accept_all` blocked with `NoCurrentPreview`), then the quiet Show in document and
  Open in review at the end. The decisions are still `DecisionButtons` (`inline` layout; the full review's footer is
  unchanged) and still follow `may_decide` and `ProposalDecisions`. Show in document is an icon button (tooltip and
  accessible name "Show in document"): the four labelled buttons are about 330 px wide and the discussion panel's
  card has 290 px, so with all four labels the row clipped Accept at the panel's default width.
- Not replicated: the guest's change card. The host's proposal does not reach a replica, so a Commenter's thread shows no
  card at all (SPEC-009 D14 gap), pending the user's decision; the Commenter's card stays unverified.
- Fixed: a discussion's provisional title taken from its draft is disclosed to guests (6f27b15b), so the guest's list
  row names the host's discussion as the host sees it.
- Validated: vitest `src/features/review src/features/discussions` (166 passed; new `SuggestionCard.test.ts` cases for
  the single row and the Refresh rule), `npm run typecheck`, eslint and prettier on the changed files; e2e
  `people-change-card` (asserts one header line, one action row, Accept and Reject first, no Refresh for a fresh
  proposal, no clipped button; screenshots light and dark).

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

Done 2026-10-15 (no schema, wire-capability or renderer-protocol change):

- Codec `spec_references.rs` (named so because `references.rs` already owns file citations), beside
  `skill_mentions.rs` and `peer_tokens.rs`: `[#REQ-012](peer-ref:requirement/REQ-012)`,
  `[#Title](peer-ref:heading/<path>#md-<slug>)`, `[#name](peer-ref:file/<path>)`, with paths and slugs
  percent-encoded by the skill codec's `encode_path` (its decoder is shared as `percent_decode`). A
  requirement is the first heading, in path order, whose title starts with the ID (an ASCII letter
  first, a `-`, a digit last). Decode follows the message Markdown parser (no references in code or
  block quotes); an invalid target is plain text. An older build shows the link's words.
- Resolution (`SpecificationText`) reads the specification's saved files, never a discussion, so no
  private discussion or undisclosed text can enter a reference; each device resolves against its own
  copy. Gone targets are `Missing`; an unreadable specification or document is `Unreadable` with its
  reason, never a default.
- Transcript: discussion messages render a found reference as `<a class="peer-ref" data-ps-doc
  data-ps-doc-fragment>`, reusing the document-link attributes (so no protocol change), and a gone one as
  `<span class="peer-ref is-missing">` (or `is-unreadable`) with a tooltip; `reader.css` draws the
  mockup's `.ref` chip. `message_row` takes `MessageReaders` (tokens and references, built per read);
  the specification is opened only when a page holds a reference. In the writer-held reads
  (`list_messages`, `correct_message`, `message_history`, `latest_human_message`) this reads files under
  the writer when a message has a reference.
- Agent context (SCN-361): `capture::build` resolves the triggering message's references from the saved
  specification and records them in the capture manifest (`references`, serde default, so older captures
  read unchanged); `additional_context` sends them as untrusted `peerspec_references`. Limits: each
  target once, 20 resolved (later ones `omitted`), 256 KiB of text in all (cut text `truncated: true`).
- Commands `reference_candidates`, `rank_references` (core ranking, buckets as for skills) and
  `locate_references`; bindings regenerated; capabilities granted. FFI unchanged: the macOS app shows
  the chips through the core's HTML, its composer has no `#` yet.
- Composer: `#` trigger (start, whitespace or `(`), `reference` rows in the one list (name, path,
  requirement title or "Section"/"File"), and `useCompletion` generalised from the skill catalog to
  catalogs per trigger (`$`, `#`). A reference is a non-editable chip (`isChip`) drawn with the accent
  tint without padding in the highlight layer; drafts, pastes and Copy keep the canonical link.
- Opening a chip reveals its target: `DiscussionThread.openLink` keeps the link's fragment and, after
  opening the document, asks the reader through `ReaderControls.revealHeading`; the `DocumentReader`
  showing that document takes the request and scrolls as for an in-document link (reading positions
  elsewhere unchanged). Test: `DocumentReader.test.ts` "reader heading requests".
- Not done in this round: passage references (REQ-121.1, second sentence), held for a decision (see the
  next round, D19); `#` in the macOS composer; e2e.
- Validated: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- spec_references peer_tokens reader::
  conversations:: agent:: discussions skill_mentions storage::` (536 passed), `--test conversations
  --test workbench_flows --test discussion_rules --test agent_runs --test references` (55 passed),
  `-p peer-spec-ffi --lib`, `-p peer-spec-desktop --lib` (47 passed; bindings regenerated; the stale
  `arguments_use_the_core_wire_format` fixture gained `request_for`); from `desktop/`, `npm run
  typecheck`, `npx vitest run src/features/composer src/features/discussions src/features/reader
  src/features/settings src/app` (487 passed), eslint and prettier on the changed files. Not run: e2e,
  the rebuilt app, macOS suites.

Passage references, 2026-10-15 (D19, design §10; no schema, wire-capability or renderer-protocol change):

- Core: `SpecReferenceTarget::Passage` / `SpecReferenceKind::Passage` with the link
  `peer-ref:passage/<path>?text=…&before=…&after=…`. Invalid parts (a missing or extra part, a blank or
  oversized quote, oversized context) make the link plain text. `anchors::locate_quote` resolves the
  passage: the occurrence that matches its context, else the first; `Missing` once the text is gone. The
  anchor is the innermost heading holding the passage. The transcript chip's tooltip is the passage, and
  for a gone passage "This passage is no longer in the specification: …". The capture carries the
  passage within the existing limits.
- `Workbench::passage_reference` and the Tauri command `passage_reference` build a `ReferenceCandidate`
  from a resolved selection at the shown revision. The quote is at most 4 KiB and the context at most
  64 bytes on each side. `LocatedSpecReference.passage` carries the quote for the composer chip's tooltip.
- Desktop: Reference in message in `SelectionCommentBar`. When no discussion is open it is unavailable
  (`aria-disabled`) and its tooltip says to open one; it does not open a start composer.
  `DocumentReader.referenceSelection` resolves the selection, asks the core for the reference and calls
  the new `DiscussionActions.insertInOpenComposer`, which appends the chip to the open thread's reply
  composer (or the open unposted composer). Failures show as "Couldn’t reference the selection".
- Tests: core `spec_references::tests` (passage round trip and invalid links, resolution with
  context/first/missing and capture, `passage_reference` with stale revision and transcript tooltip);
  vitest `SelectionCommentBar.test.ts`, `DiscussionsContext.test.ts` (insertion and refusal),
  `references.test.ts` (passage chip label and tooltip).
- Validated: `npm run typecheck` and the focused vitest files. Not run: core tests, bindings
  regeneration (`desktop/src/generated/bindings.ts` was edited by hand to match what specta will
  generate), the rebuilt app, e2e and macOS suites.

Scroll result 2026-10-15: `people-references` measures the reader's scroller (`main.reader .content-surface-scroller`,
1200 x 460 px): a click on the `#` chip opens `requirements.md` with the REQ-002 heading 2 px below the top (scrolled
372 px; the scenario accepts 24 px above to 120 px below). The earlier "not scrolled to the heading" note no longer
holds. `document-links` also follows a link to a document of another specification (it opens in the reader) and checks
that a link outside the specification folder reaches the host's `open_reference` with `../../README.md#L1`.

### T12 — Documentation and end-to-end pass (S, repeated)

- After each user-visible task, update `docs/features/collaboration.md` and `docs/features/discussions.md` with the
  focused validation commands.
- At the end, run the e2e scenarios (`share`, `share-join`, `discussion-people`) and store screenshots in
  `evidence/`.
- Covers REQ-122.5.
- Batch pass 2026-10-15 (Windows, Tauri debug build from `.build/e2e-build-018.ps1`): `discussion-people` was split
  into `people-private` (T7), `people-activity` (T8), `people-agent-requests` (T9, person card, Settings),
  `people-change-card` (T10), `people-references` (T11), `people-popout` (the popped-out window) and
  `people-join-expiry` (T4, the 120 s wait) over one shared two-app session (`scripts/e2e/scenarios/people-steps.mjs`).
  `node scripts/e2e/run.mjs` ran every scenario once: all passed except `copy-actions`, which timed out on a code block's
  hover Copy and passed when rerun alone (it also passed in the first full run). Screenshots in
  `evidence/e2e-2026-10-15/` (people-*, with `guest/` and `popout/`, share, share-join, copy-actions, document-links),
  light and dark where the scenario captures both.
- Fixed in this pass: a join request now expires on the host (the guest waits one step past its own lifetime);
  the people popover keeps the focus after Admit or Decline; the composer's end controls and the agent request
  actions wrap as one group in a narrow panel instead of clipping at 1200 px.
- Not verified: the Commenter's thread shows no change card at all (the host's proposal does not reach a replica), so
  the Commenter's card was not compared (the guest's row of the Edit discussion now shows the host's title, 6f27b15b);
  macOS (no Apple host).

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
