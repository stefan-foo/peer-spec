# SPEC-033 design

Requirements: [requirements.md](requirements.md). Tasks: [tasks.md](tasks.md).

## Visual reference

The mockups in [design/proposal.html](design/proposal.html) are the visual reference for every surface:

- the selection bar and its disabled state;
- the reply box, the chips and the quote cards;
- the side chat card beside the panel, with its bottom aligned to the panel's (option B);
- the stacked fallback and a side chat whose parent was deleted;
- the margin column in the expanded browser;
- the card in a discussion window;
- the list rows, the link overflow and the delete dialog. The overflow is a native disclosure in the transcript
  (see Renderer and interface), not a menu.

The bar, the box and the chips use the shared components and tokens of the document's selection bar
(`SelectionCommentBar`) and the composer attachments (`ComposerAttachments`). Quote cards use the transcript's quote
style (left rule, secondary text).

## Where the work lives

`core` = `crates/peer-spec-core/src`.

| Area | File | Change |
|---|---|---|
| Schema | `core/storage.rs`, `core/conversations/excerpt_replies.rs` (new), `core/conversations/side_chats.rs` (new) | `upgrade_to_45` adds the tables below. `UPGRADES` gets an entry: "A schema 44 build refuses the upgraded store." |
| Drafts and posting | `core/conversations.rs`, `conversations/drafts.rs`, `conversations/retraction.rs` | Draft chip commands; chips in the blank-draft rule; carried forward per revision; copied on post; moved back on withdrawal. `Draft` and `Message` gain `excerpt_replies`. |
| Follow-ups | `core/agent/follow_ups.rs`, `core/attachments.rs` (pattern) | `follow_up_excerpt_replies`: queue, edit, steer and send now carry chips. |
| Side chats | `conversations/side_chats.rs`, `conversations/summaries.rs`, `conversations/deletion.rs`, `conversations/visibility.rs` | `start_side_chat_draft`; link on the transient draft, saved with the first non-blank save; post creates `side_chats`; `side_chat_parent` on drafts and summaries; `Message.side_chats`; deletion and preview; visibility rules (D10). |
| Change feed | `core/conversations.rs` (`ConversationChanged` publishing) | Side-chat changes also publish the parent's change (REQ-256.4). |
| Agent context | `core/agent/providers.rs`, `agent/continuity.rs`, `agent/capture.rs`, `agent.rs`, `agent/asks.rs` | `ProviderKind::fork_session`, `continuity::forkable`, the `SideChatStart` decision at admission, the parent transcript entry, the preamble and the evidence. |
| Codex | `agent/providers/codex/thread.rs`, `core/provider_cache.rs` (`ProtocolContract`) | `thread/fork` support detected per install; the request; the turn context written after the fork outcome. |
| Claude Code | `agent/providers/claude/invocation.rs`, `claude/turn.rs`, `claude/live.rs`, the Claude permission grant | `Session::Fork`, only if the T0 probe passes (D18); never a live process for a fork; the parent's workspace denied. |
| Fake provider | `agent/providers/fake.rs`, `tools/` fake providers | Fork support with switchable success, rejection and bad response, for tests and e2e. |
| LAN | `core/collaboration/share.rs`, `collaboration/protocol/hello.rs`, guest command input, host and replica apply | Two log entry kinds; the guest post input carries excerpt replies; `PROTOCOL_MINOR` 1. |
| Renderer protocol | `core/renderer_protocol.rs` → `renderer/protocol.json` (generated) | `messageSelection`, `openSideChat`, `revealMessage`; reference attributes `data-ps-source-message`, `data-ps-side-chat`. |
| Renderer | `renderer/renderer.js` | Selection tracking with exclusions, quote card clicks (local reveal), side-chat link clicks, `revealMessage`. |
| Transcript markup | `desktop/src/features/discussions/transcriptMarkup.ts` | Quote cards (with the withdrawn state), side-chat links and overflow. |
| Interface | `desktop/src/features/discussions/`: `MessageSelectionBar.tsx`, `SideChatLayout.tsx`, `SideChatSurfaces.tsx` (`SideChatCard`, `SideChatColumn`), `SideChatResizeHandle.tsx`, `SideChatExcerpt.tsx`, `sideChatModel.ts`, `useSideChatSize.ts` (all new); `DiscussionsPanel.tsx`, `DiscussionWindow.tsx`, `DiscussionThread.tsx`, `ThreadBar.tsx`, `DiscussionList.tsx`, `DiscussionRow.tsx`, `discussionsViewModel.ts`, `DeleteDiscussionDialog.tsx`. `desktop/src/features/composer/`: `Composer.tsx`, `composerSession.ts`, `ExcerptReplyBox.tsx`, `ExcerptReplyChips.tsx` (new). `desktop/src/features/home/HomeView.tsx` (project thread) and `desktop/src/app/App.tsx` (Home and project rows open a side chat beside its parent). | Bar, box, chips, card, column, stacked view, list nesting and the delete line. |
| Host | `crates/peer-spec-desktop/src/commands/composer.rs`, `commands/discussions.rs`, `bindings.rs` | Forward the new commands; regenerate `desktop/src/generated/bindings.ts`. |
| Docs | `docs/features/discussions.md` | New sections **Reply to an excerpt** and **Side chats**, with validation commands. |
| E2E | `scripts/e2e/scenarios/message-reply.scenario.mjs`, `side-chat.scenario.mjs` (new) | Real-window scenarios with the fake provider. |

## Storage (schema 45)

The new tables follow the project's pattern: link tables with `BEFORE DELETE` triggers on their holder, as in
`attachments.rs:31-72`, not `ON DELETE CASCADE`.

```sql
-- Excerpt replies of a draft revision, carried forward to each new revision like draft_attachments.
CREATE TABLE draft_excerpt_replies (
  draft_id TEXT NOT NULL, revision INTEGER NOT NULL, ordinal INTEGER NOT NULL,
  source_message_id TEXT NOT NULL, excerpt TEXT NOT NULL, note TEXT NOT NULL,
  PRIMARY KEY (draft_id, revision, ordinal),
  FOREIGN KEY (draft_id, revision) REFERENCES draft_versions(draft_id, revision)
);
-- Excerpt replies of a queued follow-up, like follow_up_attachments.
CREATE TABLE follow_up_excerpt_replies ( follow_up_id TEXT NOT NULL, ordinal INTEGER NOT NULL,
  source_message_id TEXT NOT NULL, excerpt TEXT NOT NULL, note TEXT NOT NULL, PRIMARY KEY (follow_up_id, ordinal) );
-- Excerpt replies of a posted message; immutable.
CREATE TABLE message_excerpt_replies ( message_id TEXT NOT NULL REFERENCES messages(id), ordinal INTEGER NOT NULL,
  source_message_id TEXT NOT NULL, excerpt TEXT NOT NULL, note TEXT NOT NULL, PRIMARY KEY (message_id, ordinal) );
-- A side chat's link. Parent ids are plain text, not foreign keys: the parent may be deleted (D11).
CREATE TABLE side_chats (
  conversation_id TEXT PRIMARY KEY REFERENCES conversations(id),
  parent_conversation_id TEXT NOT NULL, parent_message_id TEXT NOT NULL, excerpt TEXT NOT NULL,
  context_start TEXT CHECK (context_start IN ('forked', 'transcript')),   -- NULL until the first agent turn
  context_start_reason TEXT                                               -- why transcript: not_supported, not_eligible, rejected
);
CREATE INDEX side_chats_parent ON side_chats(parent_conversation_id, parent_message_id);
-- The link of a saved, unposted side chat. Kept after posting, like the submitted draft it belongs to.
CREATE TABLE draft_side_chats ( draft_id TEXT PRIMARY KEY REFERENCES drafts(id),
  parent_conversation_id TEXT NOT NULL, parent_message_id TEXT NOT NULL, excerpt TEXT NOT NULL );
-- BEFORE DELETE triggers on draft_versions, messages, the follow-up table and drafts remove their rows here.
```

- **Deleted discussions.** `delete_discussion` keeps a tombstone `conversations` row and a `discussion_deletions` row
  (`deletion.rs:143-179`), so no trigger fires.
  - Deleting a side chat therefore deletes its `side_chats` row explicitly in the same transaction (REQ-258.3).
  - Deleting a parent leaves its side chats' rows.
  - `SideChatParent.parent_title` is `None` when the parent has a `discussion_deletions` row.
- **Transient drafts.** An empty side chat follows the existing transient-draft rule (`drafts.rs:11-22`, `:51-60`):
  - The link lives on the in-memory transient draft, like `inline`.
  - `draft_side_chats` is written by the first non-blank save.
  - Chips count as non-blank, like attachments.
- **Limits.** The excerpt limit (4,000 characters) and the count limit (20) are typed errors in the core.
- **Valid sources.** A source message must be a posted message of the same discussion that the author may read. This
  is checked on every chip save and again on post.

```rust
/// One excerpt of a message in the same discussion that a message, draft or follow-up replies to, with the author's note.
pub struct ExcerptReply { pub source_message_id: String, pub excerpt: String, pub note: String, pub source_withdrawn: bool }

/// Where a side chat came from. `parent_title` is None when the parent was deleted; `parent_author` is None when the
/// parent or the message is gone.
pub struct SideChatParent { pub conversation_id: String, pub message_id: String, pub excerpt: String,
  pub parent_title: Option<String>, pub parent_author: Option<SideChatParentAuthor> }

/// Who wrote the parent message: the actor and the person (or whose agent), as `DiscussionPreview` names them.
/// The interface builds the label ("From ‹title› · ‹author›") the way the transcript names authors.
pub struct SideChatParentAuthor { pub author: Actor, pub person: PersonRef }

/// A posted side chat linked to a message, as the reader may see it.
pub struct SideChatLink { pub conversation_id: String, pub title: String, pub needs_you: bool }
```

- `Draft` gets `excerpt_replies: Vec<ExcerptReply>` and `side_chat_parent: Option<SideChatParent>`.
- `Message` gets `excerpt_replies: Vec<ExcerptReply>` and `side_chats: Vec<SideChatLink>`.
- `DiscussionSummary` gets `side_chat_parent: Option<SideChatParent>`.
- `DiscussionDeletionPreview` gets `side_chats_kept: u32`.
- **`start_side_chat_draft(parent_conversation_id, parent_message_id, excerpt)`**:
  - Refuses a parent that is itself a side chat (D9).
  - Copies `model` and `automatically_apply_edits` from the parent's composer preferences (`preferences.rs:33-39`) and
    sets `to` to Your agent.
  - Sets visibility by D10: Only me when the specification offers the choice (shared or joined), otherwise the
    existing default.
- **D10 in `set_draft_visibility`.** It refuses Everyone for a side chat whose parent is Only me (typed error).
  Changing visibility rewrites `composer_preferences.to` today (`visibility.rs`). For side chats, `to` stays Your agent.
- **Withdrawal (D20).** `retraction.rs` moves the withdrawn message's excerpt replies back into the reply draft with its
  text. Quote cards whose source is withdrawn get `source_withdrawn: true`. Being a source or a parent never blocks a
  withdrawal.
- **After posting.** The reply draft's next revision starts without chips.

## Agent context

```rust
/// How a side chat's first agent context starts (ADR-001), decided once, at admission.
enum SideChatStart { Fork { parent_thread_id: String }, Transcript { reason: TranscriptReason } }
enum TranscriptReason { NotSupported, NotEligible, Rejected }
```

- **Capability.** `ProviderKind::fork_session(&ProtocolContract) -> Capability` sits beside `steer_turn`.
  - Codex: `Available` when the installed app-server's contract lists `thread/fork`. It is detected like other
    per-install features (`provider_cache.rs:87-94`).
  - Claude Code: `Available` only if the T0 probe passed (D18).
  - Fake: `Available`. OpenCode and ACP: `Unavailable`.
- **Eligibility.** `continuity::forkable(connection, parent_conversation_id, provider) -> Option<String>` is a new
  read-only query. It does not reuse `load`, which needs an `AgentRun`. It returns the thread id when:
  - the parent's `agent_contexts` row is open (`closed_reason IS NULL`) and has a bound thread;
  - `pending_run_id` is NULL and the context is not `unusable` (`continuity.rs:282`);
  - the provider matches;
  - the binding's `policy_version` equals `CONTAINMENT_POLICY_VERSION`.

  The other conditions are checked beside it: the specification is not `EditingMode::SingleWorker`, and
  `asks::discussion_busy(parent, compactions)` is `None`.
- **Admission.** Eligibility is decided when the side chat's first turn is admitted. Nothing is reserved on the
  parent. The fork copies whatever the parent session holds when the request is sent (D15). A test admits a side chat,
  then starts a parent turn before the fork, and checks that both complete and the parent's binding is unchanged.
- **Capture.** The capture manifest is frozen at admission (`capture.rs:1`). So every first side-chat turn captures
  the parent's messages the owner may read, as an untrusted `peerspec_parent_discussion` entry (same shape as
  `peerspec_discussion`), before the side chat's own.
  - On a successful fork, delivery leaves that entry out, since the forked session already holds it.
  - On a transcript start, it is sent.
- **Codex request.** `thread/fork {threadId, …thread_params}` with the side chat's own place, sandbox and approvals,
  and no `lastTurnId`. The turn context is written after the fork outcome is known, not before
  (`thread.rs:276-289`).
- **Fallback only on an explicit rejection.** A typed rejection before any response (method not found, thread not
  found, provider error) leads to the transcript start in the same turn, with reason `Rejected`. A response that fails
  verification keeps the fence and ends the turn as `ContextRefused` (`thread.rs:231-238`, `:307-310`).
- **Claude Code.** `Session::Fork { parent, new }` becomes `--resume <parent> --fork-session --session-id <new>`.
  - `launch_arguments` strips `--fork-session` too (`invocation.rs:335`).
  - `started()` binds `Session::Fork` like `Session::New` (`turn.rs:1205`). If `system/init` reports a different id,
    that id is bound.
  - A live process is never reused for a fork (`live.rs:243`).
  - The side chat's permission grant explicitly denies the parent's private workspace path.
- **Binding.** The fork's session id is bound through `continuity::pending`/`bind` to the side chat's own context.
  Nothing writes the parent's `agent_contexts` or `agent_continuity` rows.
- **Preamble (both starts).** The parent's title, the excerpt, the parent message's author, that answers stay in the
  side chat, and the side chat's own working directory.
- **Evidence.** `side_chats.context_start` and `context_start_reason` are written when the first turn's context is
  established, and are shown in the run details.
- **Later turns.** **Start new session** (`reset_agent_context`) on a side chat leads to a transcript start with the
  parent entry again.
- **One session mode.** A side chat is an ordinary discussion of the specification. It joins the worker context, and
  only the parent entry and the preamble are added.

**Excerpt replies in capture.** Each message entry gets `excerpt_replies: [{source_author, excerpt, note}]`. The
trigger prompt (`turn_prompt`) lists the trigger message's excerpt replies, as quoted text with notes, before its text.

## Renderer and interface

- **`messageSelection`** (renderer→host): `{generation, messageID, excerpt, tooLong, geometry}`, with nulls to clear.
  - The renderer sends it on `selectionchange`, debounced to the next animation frame.
  - It is sent only when the range lies in one `article.discussion-message[id^='message-'] .discussion-message-body`,
    outside `.discussion-work`, quote cards and side-chat links.
  - `excerpt` is `range.toString()` with whitespace runs collapsed, up to `maximumExcerptCharacters` (4,000). Above
    that it is null and `tooLong` is true.
- **`revealMessage`** (host→renderer): `{messageID, excerpt}`. It scrolls the message a third down and highlights the
  excerpt's first match in its body, or the whole message when there is none. It uses the same highlight as
  `revealSpan`.
- **Side-chat link overflow.** Past the third link, the rest sit in a native `<details>` disclosure, "N more side
  chats", that opens in place (with the pending mark when one of them needs you). The renderer keeps its open state
  through transcript refreshes like the question-answer disclosures. It is not a menu (implementation deviation from
  REQ-256.1's "menu", accepted in T5).
- **Quote cards and side-chat links** carry `data-ps-source-message` and `data-ps-side-chat`. These are added to the
  protocol's reference attributes (`renderer_protocol.rs:27-55`), so the sanitizer keeps them, and `protocol.json` is
  regenerated.
  - The renderer handles quote card clicks itself, with the same reveal function, because the source is always in the
    same transcript.
  - A side-chat link posts **`openSideChat`** `{generation, conversationID}`.
- **`MessageSelectionBar`** reuses `SelectionCommentBar`'s positioning (`barOffset`) over the thread's
  `ContentSurface`.
- **`ExcerptReplyBox`** is positioned the same way and owns Escape. It handles Escape before `ContentSurface`'s
  `onEscape`, and before the side chat's own close.
- **Chips.** `composerSession` holds excerpt replies beside the pending attachments and saves them through the new
  draft commands. `Composer` renders `ExcerptReplyChips` in the attachment row. Send is enabled by text, attachments or
  chips.
- **`SideChatLayout`.** It holds `sideChatId` for the window, beside the selected parent id.
  - `sideChatId` is transient view state. It is cleared when the selected parent changes, and it is never persisted or
    restored (D17).
  - It renders the parent `DiscussionThread` and one of three forms:
    - `SideChatCard` (panel and discussion window);
    - `SideChatColumn` (expanded browser);
    - the stacked side chat in place of the parent.
  - Both views use `DiscussionThread`, which already owns its `ContentSurface`, composer and reading position.
- **`SideChatCard`.** A `DiscussionThread` with `presentation="sideChat"`. Its bar has no Pin, Float, Expand or Open in
  window, and shows × in their place.
  - **Size.** 320 × 480 px by default, at least 280 × 320 px, and no taller than its area minus 12 px insets.
  - **Panel position.** It sits 8 px from the panel's document-side edge, in the reader area's overlay layer, with its
    bottom on the panel's bottom. The resize handles are its outer edge and its top edge.
  - **Window position.** It sits at the right with 12 px insets and the same bottom alignment.
  - **Surface.** The floating-panel surface (`--radius-popover`, the floating shadow) and the panel's motion token: it
    slides in normally and fades in with Reduce Motion.
  - **Saved size.** Saved in the core's window layout preferences (`preferences.rs`), like the panel width, when a
    resize drag ends (or a resize key is pressed): `side_chat_width` (280..=960, default 320) and `side_chat_height`
    (320..=1600, default 480). The core refuses values outside those ranges. Every window follows a save. (Deviation
    from the first design, which kept it as an interface-only preference.)
- **`SideChatColumn`.** It sits in the reading area's right margin, at full height. The reading column's centring
  offset shrinks first, then its width (minimum 360 px), before the stacked form is used. Its width is the same
  saved `side_chat_width`.
- **Stacked form.** It is used when the card's minimum size would cover the whole parent.
  - `ThreadBar` shows the parent back link in place of **Back to list**. In a discussion window, where there is no
    `panel`, the back link is the only Back.
  - Back and Escape call `openParent(parent, messageId)`, which shows the parent and then sends `revealMessage`.
  - With a deleted parent: in the panel, Back returns to the list; in a window there is no Back.
- **Excerpt header.** `DiscussionThread` renders it above the transcript. Clicking it sends `revealMessage` to the
  parent's surface.
- **List.** `DiscussionEntry` gains `depth: 0 | 1`.
  - `discussionEntries` moves a side chat directly after its parent when both are in the same group and the parent is
    listed. Otherwise the side chat stays in place with its place text.
  - Document order is already ordered in the interface after loading every page (`discussionsViewModel.ts:107-125`).
    The same nesting applies there, so no core sorting change is needed.
  - `DiscussionRow` indents depth 1 by one avatar column.
- **Delete dialog.** It adds "N side chats stay" from `side_chats_kept`.

## LAN

- **Two new log entry kinds**, hash-chained like the others, in the same batch as the entry they belong to:
  - `ExcerptRepliesRecorded {message, replies}`, written with the `MessagePosted` of a message that has excerpt
    replies;
  - `SideChatLinked {conversation, parent_conversation, parent_message, excerpt}`, written with the first message of a
    side chat posted as Everyone.

  Because they arrive with the message, a participant's agent never captures a message without its excerpt replies
  (REQ-259.1).
- **Guest posts.** The guest's post input gains `excerpt_replies` (`deny_unknown_fields` inputs require the field,
  empty when none). The host validates the sources like a local post (REQ-252.2) and writes both entries.
- **Never sent:** Only me discussions (as today, `visibility.rs:33`) and unposted drafts.
- **Version.** `PROTOCOL_MINOR` goes to 1. A peer on minor 0 is refused in `Hello` with "Update Peer Spec to join"
  (D19).

## Assumptions

1. A fork copies the parent session when the fork request is sent (D15). Codex `thread/fork` has a `lastTurnId` that
   could cut earlier, but Claude Code cannot, so it is not used and both behave the same.
2. Claude Code can fork a session started in another working directory, with `--session-id` accepted beside
   `--fork-session`. This is unverified until the T0 probe. If either fails, Claude Code uses the transcript start
   (D18).
3. The excerpt is the rendered text, not Markdown source. Formatting inside it (code, emphasis) is lost in the quote.
4. Quote cards on a message whose source was later edited still show the stored excerpt. Reveal then highlights the
   whole message.
5. ACP and OpenCode have no fork method in the protocol versions Peer Spec drives.

## Constraints

- No new dependency.
- Rendering never starts an agent. Selecting text, opening the box and showing a side chat start nothing. A side chat's
  agent runs only when a message in it is sent to an agent.
- Drafts and reading positions survive navigation (AGENTS.md invariant), including the parent's reading position while
  a side chat is shown and after it closes.

## Verification

Windows commands (AGENTS.md). Set environment variables in the same PowerShell session first.

- Core:
  - `pwsh scripts/test-core.ps1 -p peer-spec-core excerpt_replies`
  - `pwsh scripts/test-core.ps1 -p peer-spec-core side_chats`
  - `pwsh scripts/test-core.ps1 -p peer-spec-core side_chat_start`
  - `pwsh scripts/test-core.ps1 -p peer-spec-core follow_ups`
  - `pwsh scripts/test-core.ps1 -p peer-spec-core retraction`
  - `pwsh scripts/test-core.ps1 -p peer-spec-core collaboration`
  - `pwsh scripts/test-core.ps1 -p peer-spec-core storage`
- Renderer protocol: `$env:PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1; pwsh scripts/test-core.ps1 -p peer-spec-core renderer_protocol`,
  then once more without the variable.
- Bindings: `$env:PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1; pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings`, then
  once more without the variable (desktop/README.md).
- Interface, from `desktop/`:
  - `npm run typecheck`
  - `npx vitest run src/features/discussions/discussionsViewModel.test.ts src/features/discussions/transcriptMarkup.test.ts src/features/composer`
- Real window: `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs message-reply side-chat`.
  Screenshots in light and dark: narrow panel, expanded browser, discussion window, stacked.
- Real providers (deliberate, once, by hand): the T0 Claude Code probe, then one Codex and one Claude Code side chat.
  Check that the side chat knows the parent conversation and that the parent's next turn is unaffected.
- macOS (not runnable on Windows): `./scripts/test-core.sh -p peer-spec-core side_chat`.
- No `gwt.yaml`. The behavior is covered by named core tests and the two scenarios, and is not costly to reconstruct.

## Review (2026-10-31)

An independent review found these items. Each is resolved here or in the requirements:

| # | Finding | Resolution |
|---|---|---|
| 1 | Only me is not offered in a solo specification or a project. | D10 |
| 2 | An Everyone side chat of an Only me parent would leak. | D10, REQ-253.6 |
| 3 | Empty drafts are transient. | D21, Storage |
| 4 | Follow-ups, steering and withdrawal. | REQ-251.6, Storage |
| 5 | Tombstones; triggers instead of cascades. | Storage |
| 6 | Claude Code fork from another working directory. | D18, T0 |
| 7 | Fallback against the frozen capture. | REQ-255.4, Agent context |
| 8 | `forkable` query and policy version. | Agent context |
| 9 | Parent turn racing the fork. | D15, REQ-255.2 |
| 10 | The parent's workspace. | REQ-255.5–6 |
| 11 | Codex support depends on the install. | Agent context |
| 12 | LAN notes don't fit. | D19, LAN |
| 13 | Unposted drafts disclosed. | REQ-259.4 |
| 14 | Change feed for the parent. | REQ-256.4 |
| 15 | Ordering. | List (interface-side) |
| 16 | Sanitizer attributes. | Renderer |
| 17 | A guest's Only me cannot edit. | REQ-254.6 |
| 18 | Window Back and Escape. | REQ-254.2 and .4 |
| 19 | Composer preference fields. | REQ-253.2 |
| 20 | The draft link after posting; chips after posting. | Storage, REQ-251.3 |
| 21 | A withdrawn source. | D20, REQ-252.6 |
| 22 | Exact commands; GWT. | Verification |
