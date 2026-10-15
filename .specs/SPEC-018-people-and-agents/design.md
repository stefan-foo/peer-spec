# SPEC-018 — Design

Status: **Approved with the design proposal by the user on 2026-10-15.** It implements
[requirements.md](requirements.md); background is in [analysis.md](analysis.md). The visual reference is the
interactive proposal at [private design reference removed] (private), with an offline copy at
[desktop/design/people-and-agents/index.html](../../desktop/design/people-and-agents/index.html). Where this text
and the mockups differ, this text wins. In particular, the model picker is unchanged (D9), even where a mockup hides
it.

Ownership follows AGENTS.md:
- **Rust core:** rules, presence, protocol, read models.
- **Tauri:** presentation.
- **FFI:** maps types and forwards calls.

No event bus, no new framework, and no new dependency (Q6–Q8 defaults).

## 1. Join requests (REQ-111)

**Core**
- Add `Workbench::pending_join_counts() -> Vec<(SpecificationId, u32)>` to `collaboration/hosting.rs`. It is read
  from the in-memory host sessions that already hold `PendingRequest`s (`host.rs` ~294), with no SQLite.
- `ShareChanged` keeps covering request changes. The title bar and sidebar read the counts on that notice instead
  of calling `share_status` for every specification.

**Desktop: `features/collaboration/`**
- `CollaborationControls`: the Share split button, accent tint and count badge, and a tooltip naming the first
  requester.
- New `PeoplePopover`: requests (with the code inline for Secured shares), people, Copy invite link, Share settings
  and "Visible nearby". Admit and Decline reuse today's `ShareSections` logic (`canAdmit`). Move that logic into a
  shared model; do not duplicate it.
- Join toast: one per request ID, seen IDs remembered in memory for the window's lifetime, never steals focus. Uses
  the app's existing toast/notice surface.
- Sidebar dot on the specification row: `features/projects` reads `pending_join_counts`.
- Home "Needs you" row in `features/home`: today the section counts only NeedsInput; it gains join requests as a
  second row kind.
- `getCurrentWindow().requestUserAttention()` when unfocused. Tauri core, no plugin.

## 2. Joining (REQ-112)

- The split button's menu reuses `useNearbyShares`, which polls only while the menu or the Join dialog is open.
- `JoinDialog`: nearby list first, invite link below, step indicator removed.
- A `JoinWaitingChip` in the title bar reads `replica_status` / join status while a join is pending, with Cancel. It
  replaces the dialog's waiting state, so the dialog can close.

## 3. Transcript layout (REQ-113)

**Data.** No core change for authorship: `Message.author`, `person.is_self` and `person.label` exist.
- Person colour: a pure function `personColor(pin)` in `features/collaboration/personColor.ts`. It maps the key pin to
  an index into a fixed palette of 8 colour tokens in `theme/tokens.css`, defined for light and dark.
- Agent labels: `discussionModel.ts` `authorLabel` returns "Agent" for your own agent everywhere and "‹Name›'s agent"
  for another person's.
- Reasoning level: `Actor::Provider` stores provider and model only. Own answers take the level from the run that
  produced them if its snapshot records `reasoning_effort` (verify in T5); otherwise add an optional `reasoning_effort`
  beside `addressed` (§4.4), with the same nullable-column upgrade and the same capability-gated wire field for
  peers' answers. Missing level → model alone.

**Rendering**
- `transcriptMarkup.ts` emits role classes (`is-own`, `is-person`, `is-agent`), a person-colour custom property, an
  avatar element (reusing the unused `.discussion-avatar` style), a run-group flag, and the agent "Worked for"
  disclosure.
- Layout lives in `renderer/reader.css`. The renderer stays presentational and talks only through
  `window.peerSpecHost`.

**Worked for and reasoning**
- Own answers render "Worked for ‹d› · ‹n› commands" as a `<details>` element with the reasoning summary the run
  already records.
- Other people's answers render the duration only.
- Verify which reasoning summary field the run snapshot holds. If none is persisted, the disclosure shows the run's
  existing work log instead, and the gap is reported.

**Thread header.** The participants row reads distinct authors from the loaded transcript plus presence (§7).

**Not shared.** When the specification is not shared, the shared-only classes and avatars are not emitted.

## 4. Message box (REQ-114, REQ-116.2/5)

### 4.1 Tag state

- `desktop/src/features/composer/` keeps one `AgentTag` state per draft: `{ tagged: boolean, action: "ask" | "edit"
  }`. It replaces the Comment / Ask / Edit segmented control in `Composer.tsx`.
- Rendering:
  - The tag is a chip with ✕ in the bar (D7, Q2). It is the single tag state.
  - Choosing an agent or a person from `@` inserts an inline, non-editable token at the caret, mid-sentence too. At
    most one agent token per draft.
  - Ask / Edit is a segmented control, greyed with a tooltip when untagged (Q1 default).
  - The model picker (`AgentModels.tsx`) is untouched.
- `agentAddressing.ts` already turns an `@agent` mention into Ask. It becomes the single place that maps typed
  shortcuts to the tag and keeps token and chip in sync:
  - `@agent` or choosing "Agent" → agent token at that position, tagged, Ask unless Edit is already selected.
  - `/ask` at the start → tagged Ask, command removed, no token.
  - `/edit` at the start → tagged Edit, command removed, agent token at the start unless one is already in the text.
  - Chip on (click, Alt+1–3) → no token. Chip ✕ → tag off and the agent token removed.
  - Agent token deleted → tag off.
  - First entry (REQ-114.3c, Q9): at submission in a shared, non-private discussion, if the tag is on, no agent
    token is in the text, and the loaded transcript has no earlier message addressed to your agent, the composer
    prepends the agent token. Computed from the transcript already loaded; no extra read.
- Send button label (REQ-114.7a): derived from the tag state ("Ask agent", "Edit with agent", "Start with agent",
  otherwise "Send" / "Start"); the dimmed state does not change it.
- Token look (REQ-114.3b): link-coloured inline text on the text baseline, no icon or pill. Activating a token opens
  the existing person card from the People popover (§1); an agent token opens its owner's card with the agent's
  model, reasoning level and cooking state from presence.
- Token storage: like skill mentions (`skill_mentions.rs`), a token is a Markdown link in the message text that
  carries an identity, not display words: `[@agent](peer-agent:<person id>)`, `[@Jana](peer-person:<person id>)`.
  The renderer and the composer draw the label per reader ("@agent" for your own, "@Alex's agent", "@Jana" for
  everyone including Jana, highlighted for her). The codec lives
  in a core module beside `skill_mentions.rs` (shared with §10 if that keeps one owner of link formats). No fallback
  for older app versions (D7).
- Token identity (decided 2026-10-15 during T6): the `<person id>` in a token is the person's key pin, the identity
  that is the same on every device. Device-local person ids (`self`, local UUIDs) never appear in message text,
  because message text replicates byte for byte and is never rewritten. The core codec maps pin ↔ local person when
  encoding and decoding. In a specification that was never shared, the device's own pin is used.
- Transcript tokens need a renderer element: `render_message` today turns non-citation links into plain spans, so the
  core renders a token as an element carrying the pin and kind through a renderer-protocol attribute
  (`renderer_protocol.rs`, regenerated `renderer/protocol.json`), and the renderer draws the per-reader label.
- The agent token is presentation only: whether the agent runs comes from the tag state at submission, never from
  parsing the text. A person token notifies that person and runs nothing.
- Defaults:
  - Untagged in a shared, non-private discussion.
  - Tagged with Ask otherwise.
  - The persisted `DiscussionComposerMode` keeps working as the stored draft value: plain ↔ `comment`, tagged Ask ↔
    `ask`, tagged Edit ↔ `agent`.
  - After a tagged send the tag stays on. The chip is dimmed (`AgentTag.stale`, derived, not persisted) when the
    discussion has a message from another person newer than your last tagged message; it is computed from the
    transcript already loaded, so it needs no extra read. Sending, ✕ or Alt+1 clears it. The tag never switches off by
    itself (REQ-114.4).
- Submission maps to the existing `SubmitMode` (Post / Ask / Agent). No core or schema change.

### 4.2 Autocomplete

- Reuse the existing completion machinery: `SkillPopup.tsx`, `skillPopupLayout.ts` and `useSkillCompletion.ts`,
  which already serve `$` skills. Generalise the popup into one completion list with three sources and add no second
  popup implementation:
  - `@`: "Agent" (yours), people, and other people's agents as requests.
  - `/` at the start: `/ask`, `/edit`.
  - `#` (§10): requirements, headings, files.
- Keyboard: Up/Down, Enter/Tab, Escape. IME composition stays guarded (`imeGuard.ts`).

### 4.3 Private discussions

- New discussion offers "Visible to: Everyone / Only me" in shared specifications only.
- Core: the discussion is created owner-only, per SPEC-009 REQ-044.1–2.
- **Verify** whether the core already models owner-only conversations in a shared specification, and how
  `disclosed_conversation` (`hosting/authority.rs` ~479) excludes them.
  - If it does, this is UI plus a create parameter.
  - If it does not, add a `visibility` on conversation creation with a transactional schema upgrade (REQ-122.3).
    This decision is recorded in tasks T7.
- A guest's private discussion offers Ask only. The core refuses an Edit submission into a private discussion on a
  replica with a typed error, so the rule is enforced in the core, not only in the UI.

### 4.4 Markers (D8, REQ-114.7)

- Messages do not store their submission mode (analysis §2).
- **Own messages:** derive the marker from the run that the message started, if the run snapshot records its
  triggering message and intent. Verify in T6.
- **Other people's messages:** the marker needs the intent on the wire. Add an optional `addressed: ask | edit` to
  the shared message record behind the activity capability (§8), stored locally with the received message.
- If own runs do not record the trigger, store the same optional attribute for local messages: a nullable column
  with a transactional upgrade.
- An older peer shows no marker.
- Rendering (D8): a small muted label as the first line inside the bubble ("Asked agent", "Edit by agent",
  "Asked Alex's agent", "Edit by Jana's agent"), plain text, read by screen readers with the message. No glyph on
  the bubble; the ›_ glyph stays only in the square agent avatar on answers.
- Waiting line (REQ-114.7): while the run started by an own message is active and has produced no answer, the
  transcript shows "The agent is working… ‹s›" where the answer will appear, from the existing run state; for other
  people's agents the cooking line (§6) fills the same place.

## 5. Talking to another person's agent and steering (REQ-115, D18)

**Introduction.** A discussion's introduced agents are derived, not stored: an agent is introduced when the
discussion has a message by its owner addressed to that owner's agent (the `addressed` marker, §4.4). The core owns
the rule (the `discussions` read model exposes the introduced agents per discussion); the composer only lists what the
core returns. The host refuses, with a typed error, a tagged message for an agent that is not introduced.

**Tag target.** `AgentTag` gains a target: your own agent or another person's agent (by person id). One agent tag per
message. The token is `[@Jana's agent](peer-agent:<person id>)` (§4.1). A message tagged for someone else's agent is
submitted as a Post with `addressed: { action, agent_owner }`; it never runs anything on the author's machine.

**Wire.** Behind capability `agent-requests`, the shared message record carries `addressed.agent_owner`. The owner's
outcome (`approved`, `declined`, `steered`, `answered`) is an event authored by the agent's owner and relayed by the
host. A request never carries provider state.

**Owner side.** On receipt of a message addressed to the owner's agent (replica sink or host log apply):
- The core looks up the policy: the per-person override (stored with the known person, keyed by key pin, in the
  existing people/trust store; nullable, with a transactional upgrade if a column is needed), otherwise the global
  agent setting `agent_talk_policy: ask_each_time | without_asking` (default `ask_each_time`).
- `without_asking`: the core starts the run through `submit_and_act` on the interactive lane with the author's text
  and attribution and the owner's model selection for that discussion. If the agent is already cooking there, the
  message is added to the follow-ups (it never steers by itself).
- `ask_each_time`: the message is a pending approval held in memory and counted in the attention badge. Approve calls
  the same path; Decline emits `declined`.
- The core, not the interface, makes this decision, so it also holds when no window shows the discussion.

**Steering (D17).** Unchanged:
- While the owner's agent cooks in a discussion, every new message there from another person gets "Steer my agent"
  on the owner's side.
- Choosing it calls the existing steering path (`agent/steering.rs`, SPEC-016 REQ-110 Steer now) with the message
  body prefixed by its author ("From Alex: …").
- If Steer now is unavailable for the turn, it is added to the owner's follow-ups instead.
- The owner's choice emits a `steered` event so the author sees "Jana steered her agent with your message".

**Settings UI.** Settings › Agents: "Let others talk to my agent" (Ask me each time / Without asking). The person card
(People popover, §1) has "Talk to my agent without asking", showing the inherited value until overridden.

**Attention.** Pending approvals count in the owner's attention badge alongside join requests (§1).

**Privacy.** The owner's agent runs with the owner's checkout and its answer is shared in the discussion. This is
the owner's opt-in: introduction plus Approve or "Without asking".

## 6. Cooking and typing (REQ-117, REQ-119)

**Source of agent activity**
- `agent/persistence.rs` `publish_run` (~779) already reads status and discussion after every run commit. It calls a
  wake hint through `CoreState` (the same mechanism that wakes queue dispatchers). The hint updates an in-memory
  `ActivityRecord { discussion, started_at, waiting_for_owner }` on the live share or replica.
- It is seeded from the database once, when the share starts or the replica attaches. It is never written to SQLite.
- Only disclosed discussions are mapped to their shared ID. Private turns are dropped at that point.

**Typing**
- The composer reports keystroke activity to the core at most once per 3 s per discussion (`set_typing(discussion)`).
- The core keeps a 5 s lease; the host enforces expiry.
- No text is ever passed.

**Receiver**
- Elapsed time is computed from `elapsed_ms` at receipt plus the local monotonic clock.
- The cooking and typing lines are grey, small, and have no icon (D12).

## 7. Presence pipeline (REQ-118)

This follows analysis §3, alternative A, then B.

1. **Keep the latest update.** `host.rs` `update_presence` keeps the latest pending value per member and delivers it
   when the 200 ms window allows. The guest does the same in `guest.rs`.
2. **Versions before copies.** `presence_version` becomes `AtomicU64` on host and guest. Workers compare it before
   taking locks or building `state.presence()`.
3. **A separate notice.** Add `ChangeKind::PresenceChanged { specification_id, version }` to `change_feed.rs`.
   - `ShareChanged` no longer fires for presence-only changes.
   - Presence changes are published from the host's shared state through a callback, like the replica sink's, not
     from the runtime's 100 ms diff.
4. **An in-memory read.** `Workbench::presence_status(spec_id) -> Option<PresenceStatus>` returns `{ version, people:
   [{ pin, is_self, is_host, open_file, repository, activity, typing }] }` from memory.
   - Remove `open_file` and `host_open_file` from `share_status` and `replica_status`.
   - Regenerate the bindings.
5. **No idle database reads in the runtime.** Remove the presence diff from `hosting/runtime.rs`. Gate `awaits_decision`
   (`review::decided_publications`) so it runs only after a notice that can change a decision. Verify which notice that
   is (proposal decision / publication) in T1.
6. **Guest sink.** `replica/sink.rs` caches the specification ID per binding and ignores the echo of the guest's own
   presence, so there is no `binding::by_session` read per frame.
7. **UI.**
   - One `usePresence(specId)` hook on `useCoalescedRead`, used by the avatar row, the cooking and typing lines, and
     `CodeContext`.
   - `useSharing` keeps the previous object when the reading is equal, so `DocumentReader` and `DiscussionsContext`
     stop re-rendering on presence.
8. **FFI.** `peer-spec-ffi/src/changes.rs` filters `PresenceChanged` (no Resync).
9. **Expiry.** Implement `protocol.md` §6 presence expiry (6 s) on the host.
10. **Transport idle cost (T1 option).** For waits with no partial frame buffered on the presence and object paths,
    let `IoPause` grow to about 50 ms. No dependency. A readiness-based alternative waits for Q8.

The test seam for "no SQLite on the presence path" uses the existing `instrumentation` module if it counts
statements. Otherwise it uses a debug-only statement counter on the connection wrapper. T1 decides which, and must
not add a production cost.

## 8. Wire capabilities (REQ-119, REQ-115, REQ-122.2)

All of these are negotiated in Hello, which is the first real capability check (`hello.rs` ~187), following
`protocol.md` §8.

| Capability | Adds | Without it |
|---|---|---|
| `presence-activity` | `PresenceUpdate` / `PresenceEntry` gain `activity: Option<{ discussion, elapsed_ms, waiting_for_owner }>` and `typing: Option<{ discussion }>` with `#[serde(default, skip_serializing_if)]`. The shared message record gains `addressed: Option<ask \| edit>`. | The host strips these fields when encoding for that peer. |
| `agent-requests` | `addressed.agent_owner` on shared messages and the owner's outcome events (§5). | The peer is not offered as a tag target; the host strips `agent_owner`. |

`presence_tests.rs` asserts that a maximum-size state with activity and typing fits 8 KiB.

## 9. Change cards (REQ-120)

- When an Edit turn's answer has a proposal, `transcriptMarkup.ts` renders a card from the proposal summary already
  available to the review screens: file, section and the first changed lines.
- Accept and Reject call the existing review commands. Open in review navigates to the review screen.
- Permission comes from the existing role rules (Commenter: no decision buttons).
- No new core rule. If the transcript read model lacks a short diff excerpt, add a bounded `excerpt` (at most 6
  lines) to the proposal summary DTO.

## 10. References (REQ-121)

**Format.** Like skill mentions (`skill_mentions.rs`), a reference is stored in the message text as a Markdown link
that older builds display as text: `[#REQ-012](peer-ref:<kind>/<target>)`.
- Targets are a requirement ID, a heading anchor (`heading_anchor.rs` grammar) or an anchored passage (`anchors`).

**Codec.** A new core module `references.rs` beside `skill_mentions.rs`: encode, decode, resolve and rank. It is the
single owner of the format, used by both the composer and submission.

**Agent context.** Submission resolves references and appends the referenced text to the agent input, within the
existing capture limits.

**Missing targets.** The renderer shows a chip. A target that is gone shows as missing, resolved by the core.

**D19 — Passage references (2026-10-15, user decision).** Discuss on a document selection stays as it is (it starts an
inline discussion). A separate **Reference in message** item beside Comment, Ask and Edit in the selection bar puts a
passage chip in the composer of the discussion the panel shows. Without an open discussion the item is unavailable
(looks disabled, stays hoverable) and its tooltip says to open one; it does not open a composer of its own.
- *Storage:* a self-contained link, no schema change:
  `[#retries stop on a hard…](peer-ref:passage/<path>?text=<quote>&before=<context>&after=<context>)`. The parts
  are percent-encoded with `encode_path`. The quote is the exact selected source, at most 4 KiB; a longer selection is
  refused with a message. The context is at most 64 bytes on each side. An older build shows the words.
- *Label:* `#` and the passage's first five words, with `…` when there are more. Hovering the chip shows the whole
  passage, in the composer and in the transcript.
- *Resolution:* `anchors::locate_quote` (in `anchors/relocation.rs`, next to the anchor relocation) finds the quote
  in the reader's saved copy of the document. It takes the one occurrence whose context still matches, or else the
  first occurrence. The reference stays valid while the text exists and is `Missing` once it is gone; nothing is
  re-pointed to other text. A found passage opens its document at the innermost heading that holds it.
- *Agent context:* the capture sends the quoted text under the same limits as other references.
- *Command:* `passage_reference(specification_id, relative_path, expected_revision, selection)` builds the link
  from the selection after `resolve_rendered_selection`. It refuses a document that changed since it was shown.

## 11. Documentation and validation

- `docs/features/collaboration.md`: join requests, the split button, cooking, private discussions, requests and
  steering.
- `docs/features/discussions.md`: layout, the message box, autocomplete, markers, change cards and references.
- Focused checks are listed per task in [tasks.md](tasks.md). Extend the e2e scenarios `share.scenario.mjs` and
  `share-join.scenario.mjs`, and add `discussion-people.scenario.mjs`.
