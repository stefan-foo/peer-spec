# SPEC-018 — Analysis

Findings that shaped [requirements.md](requirements.md) and [design.md](design.md). They come from code reads on
2026-10-14 and 2026-10-15, partly by subagents. **Nothing here was run or measured.** Line numbers are approximate
and must be rechecked before editing.

## 1. Sharing and joining today

- The title bar mounts `CollaborationControls` (`desktop/src/app/TitleBar.tsx`). It shows a Share button, the
  avatar row and, for guests, link state, Reconnect and Leave.
- The Share dialog (`ShareDialog.tsx`, `ShareSections.tsx`) lists pending requests under "Asking to join" with Admit
  (with role; Secured needs Show code first) and Decline.
- **Pending requests appear nowhere else.** There is no badge, toast, sidebar mark or Home entry. The
  `ChangeKind::ShareChanged` notice covers pending requests; the UI re-reads `share_status` on it.
- Nearby discovery uses DNS-SD over mDNS (`collaboration/discovery.rs`) and appears in the Join dialog and Home
  "Shared with you". The `useNearbyShares.ts` hook polls it about once a second while active. Hosts cannot see
  whether they are advertised.
- **Joining without a checkout works.** A replica lives in `<data>/replicas/<session>/`, and no repository is
  required. The host sends no code (SPEC-009 D16). A guest may link a checkout ("Link your checkout…"); without one,
  their agent sees the specification only.

## 2. Discussions and agents today

- Transcript markup comes from `desktop/src/features/discussions/transcriptMarkup.ts`. It is a single left-aligned
  column with 1px separators and no avatars; the `.discussion-avatar` style is unused.
- Author labels come from `discussionModel.ts` `authorLabel`: "You", the person's name, "Agent", or "Agent ·
  ‹Name›'s agent". The provider is never named (SPEC-015 D8).
- The composer offers Comment, Ask and Edit (`Composer.tsx`; core `SubmitMode {Post, Ask, Agent}`;
  `DiscussionComposerMode` persisted per discussion draft).
- **The accident the user saw.** A guest's message never starts the host's agent. Only `submit_and_act` on the
  submitting machine runs a provider, and SPEC-009 requires that receiving never invokes one. However, the composer
  keeps its last mode per discussion. In a thread started with Ask, a reply meant for a person still goes to the
  agent.
- Messages store author, person, body and sync state (`conversations.rs` `Message`). **They do not store the
  submission mode.** Whether the run snapshot records the triggering message and its intent is unverified (design
  §4.4).
- Private conversations are specified in SPEC-009 REQ-044.1–2: owner-only, with no wire presence before publication
  (SPEC-009 `protocol.md`, around line 133). No desktop control for them was found.

## 3. Presence pipeline (Opus review, 2026-10-15)

**What is sent today**

- `PresenceUpdate{file?, repository?}` goes from guest to host (`protocol/presence.rs`, `deny_unknown_fields`).
- `PresenceState{entries[]}` goes from host to everyone.
- Caps: path 384 B, branch 128 B, 8 entries.
- Transport: TLS 1.3 over TCP, three connections per member, 8 KiB frames.

**Findings, confirmed in code**

1. **Updates are dropped.** `host.rs` `update_presence` (~1031-1053) drops an update that arrives within 200 ms of
   the previous one. The guest's `sent_version` already matches, so the newest value can stay lost. This contradicts
   `protocol.md` §6 ("keep one pending latest update per member"). With start/stop signals it becomes a stuck
   indicator.
2. **No presence expiry.** The presence expiry in `protocol.md` §6 (2 s heartbeat, 6 s expiry) is not implemented.
   An entry lives as long as its connection, so a vanished peer lingers up to the 10 s idle limit.
3. **Capability never checked.** The `presence` capability is advertised but no code checks it.
4. **Idle wakeups.** Sockets are non-blocking. `FramedConnection::receive` sleeps 1→10 ms between tries
   (`transport.rs` `IoPause`), so an idle connection wakes about 250 times a second. With five members that is 15
   such threads, plus an acceptor polling every 10 ms.
5. **Copies on every pass.** The presence worker (`host.rs` ~2397-2422) clones the full presence vector on every
   20 ms pass before checking the version: about 50 allocations a second per member.
6. **Idle database reads.** `hosting/runtime.rs` ticks every 100 ms. When no file notice arrived, each tick runs a
   SQLite query (`awaits_decision` → `review::decided_publications`), about **10 reads a second per share while
   idle**.
7. **The guest reads its own echo.** The guest sink announces every `PresenceState`, including the echo of its own
   update. Each announce does a SQLite read (`binding::by_session`) and a `ShareChanged`.
8. **Refetch fan-out.** Each `ShareChanged` makes 7–10 IPC reads per window:
   - `useSharing` is mounted in `CollaborationControls`, `DocumentReader`, `DiscussionsContext`, `ShareDialog` and
     `CodeContext`.
   - `useCodeContext` adds more reads.
   - The reads behind them, `share_status` and `replica_status`, run 10–20 SQL statements.
   - `setReading` always stores a new object, so the reader and the discussions provider re-render.
9. **The UI is already pushed to.** It does not long-poll. A Rust loop per window pushes change batches over a Tauri
   `Channel` (`crates/peer-spec-desktop/src/commands/changes.rs`). The cost is the payload-free notice.
10. **macOS resyncs everything.** The FFI maps `ShareChanged` to a full Resync (`peer-spec-ffi/src/changes.rs`).

**Freshness each signal needs**

| Signal | Freshness | Traffic |
|---|---|---|
| Open file | about 1 s | 0.2–1 Hz |
| Code context | about 10 s | rare |
| Cooking | start and stop, under 1 s | edges only; elapsed time is counted locally |
| Typing | start, refresh, 5 s expiry | at most one update per 3 s |

**Alternatives considered**

- **A: fix in place and split presence from `ShareChanged`.** No wire change. Recommended first.
- **B: A plus activity fields behind a capability.** Recommended second.
- **C: B plus a dedicated push channel.** Rejected: it adds a second push mechanism with ordering problems, for one
  saved round trip.
- **Deltas instead of whole states.** Rejected: whole states are at most about 4 KB and change rarely.

The user's direction (2026-10-15): delay and debouncing are fine, keep typing but debounce it, and never read the
database repeatedly for presence.

**Existing presence tests**

- Rust: `guest_tests.rs:316`, `protocol/presence_tests.rs`, `hosting/tests.rs:959`, `replica/tests.rs:885`,
  `group_tests.rs:18`, and the presence attaches in `host_tests.rs`.
- Desktop unit tests: `CollaborationControls.test.ts:80`, `codeContextModel.test.ts`.
- e2e: `share.scenario.mjs`, `share-join.scenario.mjs:157`. These check that avatars exist, not that open-file text
  updates.

## 4. Design proposal history

The interactive proposal at [private design reference removed] went through the user's review on
2026-10-14 and 2026-10-15. Its offline copy is at `desktop/design/people-and-agents/index.html`.

Proposals considered and set aside:

- **Comment / Ask / Edit with an automatic switch back to Comment.** The message still does not say who it is for.
- **`@ask` / `@edit`.** `@` means a person or agent.
- **The agent guessing Ask or Edit from the wording.** It could edit something you only asked about.
- **A private side panel.** A separate private discussion gives the same privacy without splitting the
  conversation.
- **"Ask your agent to continue".** Not needed: tagging your agent again does the same.
- **Animated indicators and a join step indicator.** Rejected by the user.
