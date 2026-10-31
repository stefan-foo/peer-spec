# SPEC-033 — Reply to an excerpt and side chats

Status: **Draft (2026-11-01), waiting for approval.** Decisions D1–D21 were settled with the user on 2026-10-31 and
2026-11-01. The independent review of 2026-10-31 is folded in (see [design.md](design.md#review-2026-10-31)).
Design: [design.md](design.md). Tasks: [tasks.md](tasks.md). ADR: [ADR-001](adrs/ADR-001-side-chat-forks-provider-session.md).
Visual proposal: [design/proposal.html](design/proposal.html). Builds on SPEC-014 (chat-first discussions), SPEC-018
(people and agents), SPEC-020 (agent conversation model) and SPEC-009 (LAN collaboration), which are frozen.

## Outcome and scope

When you select text in a posted discussion message, a small bar over the selection offers two choices, as in the
Claude app:

- **Reply** opens a small box at the excerpt. What you write there becomes a chip (the excerpt and your note) in the
  thread's message box. You can collect several chips and send them with or without other text. The sent message
  shows each one as a quote card that leads back to the excerpt's message, and the agent receives the excerpt and
  your note.
- **Start a side chat** opens a new discussion about that excerpt in a small card beside the thread. Its agent
  continues from a copy of the parent discussion's agent session where the provider can fork one, so it already knows
  the conversation and the provider can reuse its cached conversation start. Otherwise the agent receives the parent's
  transcript. Nothing is added to the parent discussion.

In scope:

- The selection bar on posted messages, in the panel thread, the expanded browser and discussion windows.
- Excerpt replies: the inline reply box, chips in the message box and saved drafts, stored excerpt replies on messages
  (including queued, steered and withdrawn messages), quote cards in the transcript, and agent context.
- Side chats: creating one, its stored link to the parent, the agent session fork with the transcript start, the
  floating card (a margin column in the expanded browser), links on the parent message and rows in the discussion list.
- Sharing excerpt replies and side-chat links over LAN collaboration.
- `docs/features/discussions.md` and real-window scenarios.

Out of scope:

- Selecting text in documents. The document's selection bar and Comment anywhere are unchanged.
- Side chats of side chats (D9).
- Moving a side chat's messages into the parent, or merging it back.
- Forking OpenCode and other ACP sessions (D7). These providers use the transcript start.
- Changing a posted discussion's visibility. It stays fixed, as today.
- The Swift app.

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| SPEC-014 (chat-first discussions) | Threads, composer, To, drafts, list groups, delete and resolve are unchanged except as listed here. **Addition:** messages carry excerpt replies, and the list shows side chats under their parent. |
| SPEC-018 (people and agents) | Visibility (**Everyone**, **Only me**), its fixed value after posting, and who may read a discussion are unchanged. D10 says which visibility a side chat starts with. |
| SPEC-020 (agent conversation model) | Agent context, continuity and capture are unchanged except for one addition: a side chat's first agent context may be a fork of the parent's (ADR-001). |
| SPEC-009 (LAN collaboration) | **Change:** the log gains two entry kinds, excerpt replies and side-chat links. They are written in the same batch as the message or discussion they belong to. `PROTOCOL_MINOR` goes to 1, so a peer on an older build cannot join (D19). |

## Decisions

| ID | Decision |
|---|---|
| D1 | Selecting text in any posted message (from your agent, another person's agent, you or another person) offers **Reply** and **Start a side chat**. |
| D2 | The bar also shows in the expanded browser and in discussion windows (Open in window). It has no single-letter shortcuts. |
| D3 | Reply works as in the Claude app. A small inline box opens at the excerpt. Confirming it adds a chip (excerpt and note) to this thread's message box, and several chips can be collected before sending. |
| D4 | A sent message stores its excerpt replies as structured data: the source message, the excerpt and the note. The transcript shows them as quote cards that lead back to the source message. This changes the stored format, which needs a data upgrade. |
| D5 | A side chat is a saved discussion. It can do everything a discussion of its kind can, including proposing changes. |
| D6 | A side chat is linked to its parent discussion, the parent message and the excerpt. |
| D7 | Agent context: fork the parent's provider session when the provider supports it (Codex, Claude Code) and the parent has a resumable session. Otherwise start a new session that receives the parent's transcript. |
| D8 | As in the Claude app, a side chat shows beside its parent thread, so both stay readable and usable. It is a small floating card, shorter and narrower than the parent, that can only be resized and closed, never pinned or docked. Beside the discussion panel it floats on the document side, with its bottom aligned with the panel's bottom. In discussion windows it floats over the right part. In the expanded browser it is a column in the empty margin instead. Where there is no room, it replaces the parent and its bar has a back link. (2026-10-31 and 2026-11-01: side by side as in Claude; smaller at first; a floating card that can only be closed; bottoms aligned, option B.) |
| D9 | One level only: inside a side chat, the bar offers **Reply** only. |
| D10 | In a shared specification a side chat starts as **Only me**, and the usual visibility selector is there until its first message. Where there is no visibility choice (a specification that isn't shared, a project), it uses the usual default. A side chat of an Only me discussion is always Only me. (Q1, accepted 2026-11-01.) |
| D11 | A side chat is independent of its parent. Resolving or deleting the parent does not resolve or delete its side chats, and deleting a side chat does not change the parent. |
| D12 | The discussion list shows a side chat indented under its parent. |
| D13 | In shared discussions, excerpt replies and the link of a side chat posted as Everyone travel to other people. |
| D14 | Write the specification first. After the user approves it, implement everything on one feature branch in a worktree, validate it, and report before merging. |
| D15 | A fork copies the parent session as it is at the moment the fork request is sent. Providers fork whole sessions, so there is no cut at the selected message. The excerpt tells the agent which message the side chat is about. |
| D16 | Editing a message's text (Edit comment) keeps its excerpt replies unchanged. |
| D17 | At most one side chat is shown at a time in a window. Opening a discussion never opens its side chats. (2026-11-01.) |
| D18 | Claude Code forking is verified with the installed Claude Code before it is built. If a fork from the side chat's own working directory cannot find the parent session, Claude Code side chats use the transcript start. (Q2, accepted 2026-11-01.) |
| D19 | LAN collaboration has no compatibility with older builds (there are no other users). The protocol minor version goes up, and older peers are refused with "Update Peer Spec to join". |
| D20 | When the message an excerpt came from is withdrawn, the quote card stays and reads "Message withdrawn", without a link. Being quoted or having side chats does not block withdrawing a message. (Q3, accepted 2026-11-01.) |
| D21 | An empty side chat behaves like any empty draft: closing it or leaving it forgets it. It is kept once it has text, chips or attachments. |

## Requirements

### REQ-249 Selection bar on messages

1. When a selection lies inside the body of one posted message, a small bar over the selection offers **Reply** and
   **Start a side chat**. In a side chat, it offers **Reply** only (D9).
2. These selections show no bar:
   - a selection that crosses messages or extends outside a message body;
   - a selection in an agent turn that is still running or in another person's running turn;
   - a selection in reported work steps, quote cards, side-chat links, the name line or the hover row.
3. The excerpt is the selection's visible text with whitespace normalized. Its limit is 4,000 characters. Above the
   limit, both actions are disabled and their tooltip says "Select less text to reply".
4. The bar shows in the panel thread, the expanded browser and discussion windows. A reader who may not write in the
   discussion sees no bar. A reader who may write but may not start discussions sees **Reply** only.
5. The bar disappears when the selection is cleared, the transcript scrolls it out of view or the thread changes. A
   streamed update that keeps the selection keeps the bar.
6. Mouse, keyboard (Tab to the bar, Enter or Space) and screen readers can use the bar. Choosing an action never
   starts an agent.

### REQ-250 Inline reply box

1. **Reply** opens a small box anchored to the excerpt. It shows the excerpt (two lines, clipped with an ellipsis) and
   a text field with the focus.
2. **Enter** (or the box's **Add** button) adds the reply to the thread's message box. **Shift+Enter** inserts a new
   line, and **Escape** or a click outside closes the box without adding anything. The note may be empty, which adds
   the excerpt alone.
3. Escape in the box closes only the box. It does not leave the thread or close a side chat.
4. The box stays within the thread's visible area. It flips above the excerpt when there is no room below and keeps
   its controls unobstructed while the transcript scrolls.

### REQ-251 Excerpt reply chips in the message box

1. Each added reply is a chip in the thread's message box, in the attachments row. It shows the excerpt (two lines)
   and the note. Clicking the chip edits its note in the same inline box, and **Remove** deletes it.
2. Chips keep the order in which they were added. A message holds at most 20 excerpt replies. At the limit, Reply is
   disabled, with the reason in its tooltip. The core enforces both limits with typed errors.
3. Chips are part of the draft:
   - A draft with chips is not blank, so it is saved and kept like a draft with text or attachments.
   - Chips survive navigation, restart and discussion windows.
   - Every new draft revision keeps the chips of the revision it follows.
   - After posting, the message box starts empty again, without chips.
4. A message with chips and empty text can be sent. Send is offered when the text, the attachments or the chips are
   non-empty.
5. Chips work for every To value (Chat, Your agent, another person's agent) and with Answer only.
6. Chips travel with the message wherever a draft goes:
   - into a queued follow-up (and back when the follow-up is edited);
   - into a steering message;
   - into **Send now**;
   - back into the message box when a message is withdrawn.

### REQ-252 Stored excerpt replies and quote cards

1. A posted message stores its excerpt replies in order. Each has the source message id, the excerpt and the note.
   They are immutable after posting, and Edit comment keeps them (D16).
2. The source message must be a posted message of the same discussion that the author may read. Saving or posting
   refuses any other source with a typed error.
3. The transcript shows each excerpt reply as a quote card with its note below it:
   - Cards sit above the message's text, inside its bubble (or above the text of an agent answer).
   - Clicking a card or pressing Enter on it scrolls to the source message and briefly highlights the excerpt there.
     When the excerpt is no longer found in that message, the whole message is highlighted.
4. Copy (in the hover row) and **Copy complete discussion as Markdown** write each excerpt reply as a Markdown quote
   followed by its note, before the message text.
5. The agent receives the excerpt replies of the message that triggers its turn and of earlier messages, each as the
   source message's author, the excerpt and the note. They are untrusted context, like the message text.
6. When the source message has been withdrawn, the card keeps its excerpt and note and reads "Message withdrawn". It
   is not a link (D20).

### REQ-253 Starting a side chat

1. **Start a side chat** creates an unposted side chat linked to the parent discussion, the selected message and the
   excerpt, and shows it as described in REQ-254.
2. The new side chat starts with these settings:
   - To is **Your agent**.
   - Visibility as in D10.
   - The model (with its reasoning level) and the automatic-apply setting are copied from the parent's composer
     preferences.
   - Its message box has the focus.
3. A side chat belongs to the parent's specification or project. It has no document anchor of its own, and the
   document shows no pin for it.
4. An unposted side chat follows D21:
   - While empty, it is not stored, and closing or leaving it forgets it.
   - Once it has text, chips or attachments, it is a saved draft. Its link is saved with it, and it is listed under
     its parent like other unposted discussions.
5. Its title follows the rules for new discussions (SPEC-014 global discussion titles).
6. Starting a side chat in a discussion that is itself a side chat is refused with a typed error (D9). Starting an
   Everyone side chat of an Only me discussion is refused with a typed error (D10).

### REQ-254 Side chat placement and thread

1. **A floating card beside the parent.** A side chat is shown as a small card beside its parent thread.
   - **Size.** It is shorter and narrower than the parent: 320 px wide and 480 px tall at first, at least 280 × 320 px,
     and never taller than its area minus 12 px insets. Dragging its outer edge or its top edge resizes it, and the size
     is remembered for later side chats on this device.
   - **Panel (docked or floating).** It floats on the panel's document side, over the document, 8 px from the panel.
     Its bottom lines up with the panel's bottom, so its message box sits on the same line as the parent's message box.
     Resizing grows it upwards. The document neither moves nor reflows, and the panel keeps its width.
   - **Discussion windows.** It floats over the right part of the window, 12 px from the edges, with its bottom
     aligned like in the panel. The window keeps its size.
   - **Expanded browser (full screen).** It is not a floating card. It is a full-height column in the empty margin to
     the right of the centred reading column, so it covers nothing. It is 320 px wide at first, with the same
     remembered width. When the margin is narrower than the side chat, the reading column moves left and then narrows,
     down to 360 px, to make room. The list column stays.
   - **Look.** The card is a floating surface: rounded corners on all sides, the floating shadow, and no attachment to
     an edge. It slides in from the panel side, and fades in under Reduce Motion.
   - **Only closed, never docked.** It has no Pin, Float, Expand or Open in window control in its bar. The only way to
     dismiss it is **Close side chat** (×, or Escape while focus is in it). Closing never deletes the side chat. Open
     in window and the other discussion actions stay in its ⋯ menu.
   - **Parent stays usable.** Clicking the document or the parent thread does not close it. The parent and the side
     chat each keep their own scroll position, composer and draft.
   - **One at a time (D17).** At most one side chat is shown in a window. Opening another side chat (from the bar, a
     side-chat link or the list) replaces the one shown.
   - **Never opened by itself (D17).** Opening a discussion never shows its side chats. A side chat shows only after a
     direct action on it: **Start a side chat**, a side-chat link, its list row or a notification. The side chat shown
     closes when the open thread changes to another discussion. Navigating back or a restart does not reopen it. Its
     draft and reading position are kept.
   - Pinning, floating or expanding the panel keeps the side chat shown in the new layout.
2. **Stacked.** When the card cannot fit at its minimum size without covering the whole parent (a very narrow window,
   or a discussion window at its smallest size), the side chat replaces the parent thread:
   - Its bar shows a back link with the parent's current title.
   - Clicking the back link, or Back or Escape in the side chat, shows the parent thread scrolled to the parent
     message. This works the same in the panel and in discussion windows.
   - Widening again shows the card again.
3. Opening a side chat from the discussion list or a notification opens its parent thread and shows the side chat
   beside it, under the same rules.
4. When the parent has been deleted, the side chat opens alone in place of a thread. Its bar reads **Parent deleted**
   (not a link). In the panel, Back returns to the list. In a discussion window, nothing is behind it.
5. The side chat starts with the excerpt as a quote, under the parent's title. Clicking the quote scrolls the parent to
   the parent message and highlights the excerpt there. In the stacked layout, it shows the parent first.
6. Otherwise a side chat behaves like any discussion of its kind: composer, To, change cards, rename, copy, open in
   window, resolve, reopen and delete. A guest's Only me discussion cannot receive agent edits today, so a guest's Only
   me side chat cannot either.

### REQ-255 Side chat agent context

1. The side chat's first agent turn forks the parent's provider session when all of these hold at admission:
   - the provider of the side chat's model can fork, as reported by the installed provider (Codex `thread/fork`;
     Claude Code once verified by D18);
   - the parent has an open, resumable agent context bound to that same provider, with no pending run, and its
     containment policy version is the one this build runs;
   - the parent's specification is not in One session mode;
   - no parent turn or compaction is reserved or running.
2. The fork copies the parent session as it is when the fork request is sent (D15). A parent turn that starts between
   admission and the fork request is part of what is copied. Forking never changes the parent's session, its binding or
   its next turn. The fork gets its own provider session id, bound to the side chat's own agent context.
3. In every other case, the side chat's first turn starts a new provider session. That session receives the parent
   discussion's messages the owner may read (with their excerpt replies) as untrusted context, followed by the side
   chat's own messages.
4. A fork-eligible first turn also captures the parent's messages when it is admitted. A successful fork does not send
   them. If the provider explicitly rejects the fork before any response (unknown method, unknown session), the turn
   uses the transcript start with the context already captured. A fork response that fails verification ends the turn
   as a context refusal, with **Start new session**. It never silently falls back.
5. The first turn tells the agent, in both cases:
   - that this is a side chat about the excerpt of the named parent message;
   - that the parent discussion will not see its answers;
   - which working directory it works in now, since a forked history names the parent's.
6. A side chat's agent has no write access to the parent's private working copy, whatever its approvals mode.
7. The run's evidence records how the context started: `forked`, or `transcript` with the reason (not supported,
   not eligible, rejected).
8. After the first turn, the side chat resumes its own session like any discussion. **Start new session** starts a
   transcript-fed session that again includes the parent's messages.
9. In One session mode a side chat is an ordinary discussion of that specification. It joins the specification's
   session, and its messages, the excerpt and the preamble are part of what that session receives.

### REQ-256 Links on the parent message

1. A parent message with side chats the reader may see shows one link per side chat below the message: **Side chat ·
   ‹title›**, with a pending mark when the side chat needs you. With more than three, it shows the first three and
   **N more side chats**, which lists the rest in a menu.
2. Clicking a link shows the side chat beside the parent (REQ-254).
3. An Only me side chat shows its link only on its owner's screen. An unposted side chat shows no link.
4. Posting, renaming, resolving, reopening or deleting a side chat, or a change in whether it needs you, updates the
   parent's links at once.

### REQ-257 Side chats in the discussion list

1. A side chat's row sits directly below its parent's row, indented, when both are in the same group and the parent's
   row is shown.
2. In every other case it is a normal row in its own group, with "Side chat of ‹Parent title›" (or "Side chat · parent
   deleted") as its place. These cases are a different group, the parent filtered out, the parent deleted or the
   parent on a later page.
3. In Document order, a side chat sorts with its parent. Under a parent, side chats are ordered by last activity,
   newest first.
4. Up and Down move through the indented rows like any other row.

### REQ-258 Independence and deletion

1. Resolving, reopening or renaming the parent does not change its side chats. A side chat's back link shows the
   parent's current title.
2. Deleting the parent keeps its side chats, with their excerpt and the parent message id as evidence. The parent's
   delete dialog says how many side chats stay.
3. Deleting a side chat removes its links from the parent message and leaves the parent unchanged.

### REQ-259 Sharing with other people

1. Excerpt replies of a message in a shared discussion reach every participant, who sees the same quote cards. They
   arrive with the message, so another person's agent that reads the message also reads its excerpt replies.
2. A guest's excerpt replies travel with the guest's message to the host, like its text.
3. A side chat posted as Everyone carries its link to every participant. They see it under its parent and on the
   parent message.
4. An Only me side chat, its link and its excerpt never leave the device. Nothing about an unposted side chat is sent.
5. A peer on an older build cannot join, and is told "Update Peer Spec to join" (D19).

### REQ-260 Persistence and compatibility

1. Excerpt replies (on draft revisions, queued follow-ups and messages) and side-chat links (on drafts and
   discussions) are stored in the database. A transactional upgrade from the previous schema version keeps every
   existing row.
2. A build on the previous schema version refuses the upgraded store, as for earlier upgrades.
3. Interface DTOs grow additively: excerpt replies on messages and drafts, side-chat links on messages, and the
   side-chat parent on drafts and summaries.

## Open questions

None. Assumptions are listed in [design.md](design.md#assumptions).
