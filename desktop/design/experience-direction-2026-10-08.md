# Experience direction: one specification, one place to read, talk and decide

Status: design direction, 2026-10-08. Not authorized, not implemented; no specification was edited. Code facts were read on
`feature/SPEC-004-tauri-desktop` (with uncommitted Home work), nothing was run. Screenshots cited are the e2e captures in
`.claude/worktrees/agent-a9619bd72d6ebaba9/.build/e2e/` (1500 x 1000 window): `discussions/01-discussions.png`,
`reader/03-requirements.png`, `home/02-home-specification.png`, `toolbar/01-toolbar.png`.

This replaces the earlier brainstorm (`ux-ideas-2026-10-08.md`) as the working direction. It keeps Home option C (SPEC-014
D6) and gives the rethink the user asked for of the other three mockup surfaces: specification discussions, reviewing a
new specification, navigation.

> **User feedback 2026-10-08 (supersedes parts of this document).** Home has no destination pop-ups and no start
> composer; a specification discussion starts only inside a selected specification (SPEC-014 D8). The specification
> discussions layout is redesigned separately (SPEC-014 D9, `discussions-layout-2026-10-08.md`): today's pane makes the
> specification unusable, and the native rail with its scroll-bar markers is an input. Direction A is not adopted as is;
> Directions B, C and D stand.

## The loop this is designed for

Read a passage → talk about it (block discussion) or about the whole specification → the agent answers or proposes edits →
the person reviews the edits against the text and accepts → the specification matures → the next specification is
drafted from a chat. Every surface below is judged by one question: does the person keep their eyes on the specification
while doing the next step of this loop?

## 1. Diagnosis

1. **Discussions is a mode that eats the document.** Opening the pane (`App.tsx` ContentArea, `DiscussionsPanel.tsx`:
   640 px default, a 260 px list plus a thread) leaves the reader a ~320 px text column at 1500 px wide, beside a 375 px
   column that says only "Choose a discussion" (`01-discussions.png`). In narrower windows the sidebar is ejected
   (`discussionsRoom.ts`). The pane is the default destination of everything: Home's Send and every bell row go to it
   (`App.tsx:163-178`, `openDiscussionIn`).
2. **One thread, three homes, and the pane apologises for it.** A block discussion can be in its inline card, in the pane
   and in a window. When the card is open the pane's thread column is a placeholder pointing elsewhere (`ShownAtPassage`,
   "Open at its passage in …"). The person has to learn where a conversation "is" instead of just having it.
3. **Agent edits are reviewed away from the text they change.** Suggestions sit under the transcript (in a 440 px card
   with a 250 px transcript, or in the pane), and Full review is an 880 x 680 modal per proposal
   (`FullReviewDialog.tsx`). Yet the core already places every changed passage on the open document
   (`InlinePlacement` / `InlinePassage`, `review/presentation.rs:157`, delivered in every `ProposalPresentation.files`)
   and the renderer already lays out host slots after source spans (`setInlineSlots`, `inlineSlots`,
   `renderer_protocol.rs:599`). The Swift app uses them (`ReaderProposalFlow.swift`); the desktop app does not
   ("Not in the desktop app yet: suggestions placed in the document", `docs/features/agent-and-proposals.md`).
4. **Agent state has four surfaces and four vocabularies.** The run line in each composer ("Codex is working"), the bell
   (session-only completions: "Solution ready to review", `NotificationInbox.tsx`), Activity (a 720 x 520 popover of queue,
   mode and history, `ActivityPopover.tsx`) and row badges / Home's strip ("Review", "Question", "Paused",
   `WaitingStrip.tsx`). Nothing tells the reader "this document has 4 pending changes" while reading it.
5. **The title bar is a document tool strip that cannot show where you are.** Five tool groups leave the breadcrumb so
   little room that every segment truncates even at 1500 px ("R… › E2E-… › requiremen…", `03-requirements.png`); at
   1200 px it is worse. On Home the same document tools stay, disabled, plus a permanently disabled Outline
   (`WindowToolbar.tsx:183`, `home/02-home-specification.png`). The breadcrumb repeats the sidebar's selection.
6. **The specification is presented as a folder of files, not as one thing that matures.** The sidebar shows file rows
   under the specification, the reader one file, and everything specification-wide (discussions, activity, agent mode) is
   a toolbar popover. There is no place where a specification visibly carries its state: open questions, pending changes,
   unread replies.

## 2. Directions

Four directions, designed to work together. Together they remove the Discussions pane's list column, its empty thread
column, the Discussions toggle, the bell, the Activity button, the breadcrumb, the sidebar file rows and Full review as the
primary review path. They add one conversation margin, one file strip, one agent status item and one review bar.

### Direction A — Three places: navigator, document, conversation margin

*Answers: specification discussions layout.*

**Interaction.** The window has exactly three places, each with one job:

- **Navigator (sidebar): which specification, and its conversations.** Projects and specifications as today, but the
  selected specification expands into its **discussions**, not its files: up to six rows (needs-you first, then latest
  activity, from the core's existing order and `NeedsAttention` / `Open` filters), each one line: kind glyph, title, a
  trailing badge (Question, Review, Failed, Paused) or spinner, an unread dot. "All 14 discussions…" expands the rest in
  place; a small `+` on the specification row starts a new specification discussion. Unposted drafts show first, italic.
- **Document (reader): the specification.** Unchanged in principle; always the widest place.
- **Conversation margin: the one discussion you are in.** It exists only while a discussion is open; there is no empty
  state and no list in it. Default 400 px (min 340, max 560, remembered per window), its header is the discussion's
  title as a switcher (title ▾ opens the specification's discussions as a menu, so switching works even when the
  sidebar has given way), plus Resolve, Open in window, Close. Escape or Close removes the margin and the reader takes the
  width back.

Block discussions keep their inline card at the block (DESIGN item 56). Selecting a block discussion in the navigator
opens its card at the block and no margin. The card's existing "Show in Discussions pane" becomes **Continue in margin**:
the thread moves to the margin (taller, wider for long agent answers) and the block keeps a highlighted marker; the
card closes. A thread is therefore in exactly one place at a time: card or margin (or its own window).

Home's Send (a specification discussion) selects the specification and opens the new thread in the margin, next to the
document it is about, instead of the pane.

**Replaces / removes.** The Discussions pane's list column and its "Choose a discussion" state; `ShownAtPassage`; the
Discussions toolbar toggle (Ctrl+Shift+D now toggles the margin with the last discussion, or focuses the navigator's
discussion rows when none is open); the "Show" pop-up as a primary control (it moves into the "All discussions…" view as a
small filter menu); the sidebar's file rows (see Direction D).

**Why better for the loop.** At 1200 x 800 with a thread open the reader keeps ~490 px of text instead of ~250-360; at
1500 it keeps ~790 instead of ~450. The list was only ever needed to *pick* a conversation, and picking is navigation,
which is the sidebar's job. Every conversation is visible next to the specification it belongs to, with its state, without
opening anything.

**Impact.** UI only for the first cut: `app/App.tsx` (ContentArea), `features/discussions/DiscussionsPanel.tsx` (becomes
the margin: thread only), `DiscussionList.tsx`/`DiscussionRow.tsx` (compact navigator variant reusing
`useDiscussionList`), `features/projects/CatalogTree.tsx` + `treeModel.ts` (discussion children under the selected
specification), `app/discussionsRoom.ts` (new widths: reader 360 + margin 340 = 701, so the sidebar gives way only below
~952 px), `InlineDiscussionCard.tsx` (Continue in margin). Core: none; later the "Working" group (SPEC-014 REQ-077.2,
`conversations/summaries.rs`) gives the spinner a durable source instead of run notices.

**Effort.** M (two increments). **Risks.** A long specification list plus discussions makes the sidebar tall: only the
*selected* specification expands, capped at six rows. Arrowing through the tree must not open threads on every keypress
(Enter opens, arrows only move, unlike today's list where arrowing moves the reader). The Swift app keeps its own layout
until it adopts this.

### Direction B — Review where the text is

*Answers: reviewing agent edits, including a new specification created from a chat.*

**Interaction, edits to an existing specification.** When the shown document has outstanding suggestions, each changed
passage appears **in the document, under its block**, as a compact diff slot (removed and added rows, the core's inert
`InlinePassage.markup`), with three small controls on the slot's trailing edge: Accept, Reject block (where the core
offers it), and "In discussion" (opens the proposing thread in the margin at that suggestion). A **review bar** pins to the
top of the reader while anything is outstanding in the specification:

`4 changes in requirements.md · 2 in design.md      Previous  Next      Reject all   Accept all 6`

Next/Previous (also `]` and `[` while focus is in the reader) scroll from slot to slot across documents in document order,
switching the file strip's file when needed. Accept all names what it accepts, as today. Decisions carry the exact
acceptance digest the slot displayed; the core re-validates as today. A passage the core cannot place
(`InlineUnplacedReason`: stale revision, too many passages, markup too large, no spans) shows as one line in the review
bar, "1 suggestion cannot be shown in place · Review exact source", which opens today's Full review. The thread keeps a
one-line record per suggestion ("Suggested 4 changes in 2 files · Show in document"), not a second diff.

**Interaction, a new specification from a chat** (SPEC-014 REQ-080). The same principle, no new surface: when a project
discussion ends with a creation proposal, the navigator shows the proposed specification under its project as a dashed
row ("SPEC-015-… · Proposed, not on disk") and selecting it opens its files in the real reader, with the file strip,
outline and zoom, rendered from the proposal (`ProposalFile.after_html`; source view from `after_source`). The thread
stays in the margin. The review bar becomes the creation bar:

`New specification · 3 files · Folder [SPEC-015-chat-first-discussions] .specs/      Reject   Create specification`

The folder name is an inline field the core re-checks. Asking for changes in the margin produces a revision that replaces
the proposed files in place (superseded predecessor, REQ-080.3). After Create, the dashed row becomes the real
specification, the thread is already beside it (REQ-081), and nothing on screen moves except the dashes going solid.

**Replaces / removes.** Full review as the main path (kept as "Review exact source" for the unplaceable and for
before/after/current comparison); the diff blocks inside suggestion cards; mockup 03's review dialog and draft panel.

**Why better.** The person judges a change by reading it in context: the heading above it, the requirement it touches, the
discussion marker next to it. That is the actual review act of this product, and the core already did the hard part
(placement against verified spans). A generated specification is long; reading it in the reader is the only place where
it is read the way it will be read after creation. One decision vocabulary everywhere: Accept, Reject, Create.

**Impact.** Edits: UI plus renderer host wiring only: `features/reader/ContentSurface.tsx` and `DocumentReader.tsx`
(send `setInlineSlots` with the passages, overlay controls at the reported `inlineSlots` rectangles the same way the inline
card overlays today, `blockPlacement.ts`), `features/review/reviewStore.ts` / `useDiscussionReview.ts` (a per-document
collector of outstanding proposals), `DecisionButtons.tsx`, a new `features/review/ReviewBar.tsx`. Discovering *all*
outstanding proposals of a specification today means reading the `Review`-attention discussions and their presentations;
an additive core read `outstanding_proposals(specification_id)` (`review.rs`) is recommended after the first cut. Creation:
core work already scoped in SPEC-014 REQ-080/081 (`agent/output.rs`, `review.rs`, `creation.rs`, `recovery.rs`), plus a
reader document source for "proposed file" (UI).

**Effort.** M for edits, L for creation (core, already planned). **Risks.** Slots change the document's height: reading
position must anchor to the block above (the same rule as live refresh, DESIGN item 63). Large proposals: the core's
passage limit already falls back. Accept beside a block must never act on a slot whose document revision moved (the slot
carries `document_revision`; drop slots on revision change, as Swift does).

### Direction C — One agent status, from one state

*Answers: agent status.*

**Interaction.** The toolbar's trailing end has one **agent status item** where the bell and Activity are now. It has three
looks: nothing but a quiet glyph when idle; a small spinner and "Working" (with a count when more than one) while runs are
active or requests queued; an accent pill "2 need you" when something waits. Clicking opens one popover with the same rows,
grouping and wording as Home's "Waiting for you" strip and the navigator badges:

- **Needs you** — Question, Review, Failed, Paused; each row opens the discussion where it lives (margin, card, or Home).
- **Working** — active and queued turns, with Stop on the row.
- **Replies** — unread agent replies, "Mark replies read".
- Footer, for the shown specification only: "Agent mode: Sequential · Pause" and "Edit history…" (opens today's Activity
  content as a panel; its queue and history views are kept, but stop being a top-level button).

Inside a thread the run line stays (it is the local, live view of one turn). The reader adds one quiet cue: the file strip
shows a dot on files with outstanding changes (Direction D), and the review bar appears (Direction B).

**Replaces / removes.** The bell (`NotificationInbox.tsx`, session-only completions), the Activity toolbar button
(`ActivityButton`, `QueueBadge.tsx` move into the popover footer), the separate notification vocabulary ("Solution ready
to review" becomes "Review", the same word as the badge).

**Why better.** The question the person asks is always the same — "is anything waiting for me, and is anything running?" —
and today the answer depends on which of four places they look. One state (the core's attention, SPEC-014 REQ-077/078,
already partly served by `waiting_discussions` in `conversations/summaries.rs:330`) drives the strip, the pill, the badges
and the popover, so they cannot disagree, and it survives restart.

**Impact.** UI: `app/WindowToolbar.tsx`, a new `features/agent/AgentStatus.tsx` replacing `NotificationInbox` and
`ActivityButton`, `features/editing/ActivityPopover.tsx` (reused as a panel), `features/home/WaitingStrip.tsx` (shares the
row component). Core: the first cut uses `waiting_discussions` plus run notices; durable "Replies" and the Working group
need SPEC-014 REQ-077.2 and REQ-078 (`conversations/summaries.rs`, `change_feed.rs`).

**Effort.** M. **Risks.** Must remove, not add: ship only together with removing the bell and the Activity button. Counts
come from the core, never re-derived in the UI. Spinners respect Reduce Motion.

### Direction D — The specification is the window's subject; the title bar says where you are

*Answers: navigation and the toolbar.*

**Interaction.** With a specification selected, the title bar's middle is a **file strip** for that specification:
`Requirements · Design · Tasks · Analysis · ADRs ▾` — the files in the core's inventory order, labelled by name without
`.md` (sentence case of the file stem, the full relative path in the tooltip), subfolders such as `adrs/` as one menu.
The shown file is selected; files with outstanding changes have a dot, files with open block discussions a small count. To
its left one plain label, the specification title, which never shares space with a path. Ctrl+Tab / Ctrl+Shift+Tab move
between files. Read | Source stays (frequent while reviewing). Zoom, Open in editor / Reveal and (when built) Outline fold
into one **View menu** (`…`); their shortcuts are unchanged. Disabled placeholders are removed: a tool appears when it
works.

On Home the title bar shows only the app name and the agent status: there is no document, so no document tools. With a
project discussion open (SPEC-014), it shows the project name and the discussion title.

The sidebar therefore stops listing files (Direction A gives that space to discussions); selecting a specification opens
its last shown file (reading positions kept per file, as today) or its first Markdown file.

**Replaces / removes.** The breadcrumb (`Breadcrumb.tsx`) and its truncation; the sidebar file rows; the disabled Outline
and disabled tools on Home; the zoom group as a permanent toolbar group.

**Why better.** A specification is three to eight files read as one body; tabs make that body tangible and make file
switching one click with the state of each file visible. The title bar finally has room for full labels at 1200 px: the
strip plus Read | Source plus View plus status fit in ~620 px. Location is shown once.

**Impact.** UI only: `app/WindowToolbar.tsx`, new `app/FileStrip.tsx` replacing `Breadcrumb.tsx`,
`features/reader/ReaderControls.tsx`, `features/reader/DocumentOpenButton.tsx` (into the View menu),
`features/projects/treeModel.ts` / `CatalogTree.tsx` (specifications become leaves), `app/appCommands.ts` and the host
menu (`menu.rs`) for Ctrl+Tab. Core: none.

**Effort.** S-M. **Risks.** Specifications with many files: the strip collapses to as many tabs as fit plus a "More"
menu, never truncating a label mid-word. Non-Markdown files (configuration, images) go into the More menu. Losing the file
tree removes "reveal a deep file" from the sidebar: the View menu's Reveal covers the shown file; deep trees are rare in
`.specs/<ID>/`.

### How the four fit: the chat-to-specification arc

Home (decided): calm start, destination, composer, skills, short waiting strip. Posting with only a project opens the
project discussion **full width in the content area** (no document exists yet; the title bar shows project and title).
When the agent returns a creation proposal, a dashed specification appears in the navigator and the layout turns into the
standard one: proposed files in the reader, the same thread in the margin, the creation bar on top. Create makes it real
without a layout change. From then on it is a normal specification: file strip, discussions in the navigator, edits
reviewed in place. One layout grammar from first idea to mature specification.

## 3. Build order

Increments 1-3 are each one agent, a few hours, UI only on existing core APIs. Each ends with the e2e scenario named
(`node scripts/e2e/run.mjs <scenario>` after `pwsh scripts/run-desktop.ps1 -BuildOnly`) producing screenshots that must
show what is listed. DESIGN.md gets a numbered "Improvements over the Swift app" entry per increment.

**1. Title bar: file strip and View menu (Direction D, toolbar half).** UI only.
Replace `Breadcrumb` with the specification title plus `FileStrip`; fold zoom and Open into the View menu; remove the
disabled Outline; hide document tools on Home. Keep the sidebar file rows for now (removed in increment 2) so nothing is
lost mid-way.
Acceptance (`toolbar`, `reader`, `home` scenarios, 1200 x 800 and 1500 x 1000): the full specification title and every
file label of the E2E fixture (`Requirements`, `Design`, `Tasks`) visible without an ellipsis at 1200 px; the shown file
selected; the View menu open in one screenshot with zoom value, zoom in/out, Open, Reveal; Home's title bar shows only
"Peer Spec" and the window controls (plus the existing bell/Activity until increment 4).

**2. Conversation margin and discussions in the navigator (Direction A).** UI only.
Selected specification lists its discussions in the sidebar (compact rows, badges, unread dot, "All n discussions…",
`+` new); sidebar file rows removed; the pane becomes a thread-only margin (400 px default) that exists only with an open
discussion, with the title switcher; Home's Send and bell rows open the margin; the card's action becomes Continue in
margin; Discussions toggle removed, Ctrl+Shift+D rebound as described.
Acceptance (`discussions` scenario, extended to post one specification discussion and one block discussion): at
1500 x 1000 with a thread open the reader column is at least 700 px wide and no column says "Choose a discussion";
the sidebar shows the fixture's discussions under its specification with a badge on one; with the block discussion's card
open there is no margin; after Continue in margin the card is gone and the margin shows that thread; at 1200 x 800 the
reader is at least 450 px with the margin open.

**3. Suggestions in the document, with the review bar (Direction B, edits).** UI and renderer host only.
Place `InlinePlacement::Placed` passages through `setInlineSlots`, overlay Accept / Reject block / In discussion at the
reported rectangles, add the review bar with counts, Previous / Next and Accept all; unplaceable proposals link to Full
review. Collect proposals from the specification's discussions with `Review` attention (no new core read yet). Port the
logic from `ReaderProposalFlow.swift`. If it overruns, ship slots and the review bar first with decisions still in the
thread, and the in-slot controls next.
Acceptance (new `review` scenario with a fixture proposal, or the existing proposal test fixture
`features/editing/editingFixtures.ts` wired through the e2e fixture project): the reader shows a diff slot directly under
the changed block with Accept beside it; the review bar reads "n changes in requirements.md"; after Accept the slot is
gone, the block shows the new text and the counts drop; a stale proposal shows the "cannot be shown in place" line.

**4. One agent status item (Direction C).** UI first; **core needed** for the durable parts.
Replace the bell and the Activity button with `AgentStatus`, rows from `waiting_discussions` and run notices, footer with
the shown specification's mode, Pause and Edit history. Durable Replies and the Working group follow with SPEC-014
REQ-077.2/REQ-078 in `conversations/summaries.rs` and `change_feed.rs`.
Acceptance: the toolbar has one agent item; with a fixture question it shows "1 needs you"; the popover rows match Home's
strip rows word for word; no bell, no Activity button anywhere.

**5. Additive core read for outstanding proposals per specification** (**core**, `review.rs`, a Tauri command, bindings),
replacing increment 3's collection by attention; adds the file-strip change dots across all files.

**6. Chat to specification (Directions A + B, SPEC-014 REQ-079-081).** **Core** (project discussions, creation proposals,
move into the specification) as already planned in SPEC-014, then UI: full-width project discussion, dashed proposed
specification in the navigator, proposed files in the reader, creation bar.

**7. Native macOS adoption** (D4), after the desktop layout is verified on screen.

## 4. Open questions, with the defaults work will proceed on

1. **Do the sidebar's file rows go away in favour of the title-bar file strip?** Default: **yes**, in increment 2 (not 1),
   with Ctrl+Tab between files and non-Markdown files in the strip's More menu. Revisit if specifications with deep
   folders turn up.
2. **Are disabled placeholder tools still wanted "so the layout is final" (DESIGN.md, Title bar)?** Default: **no**; a tool
   appears when it works (Outline, Open in editor choices). Recorded as a DESIGN.md improvement with this reason.
3. **Where do Agent mode, Pause and queue Options live once Activity is not a toolbar button?** Default: in the agent
   status popover's footer for the shown specification and in Settings → Agent edits (which already has the same control);
   the Activity history opens as a panel from "Edit history…".
4. **Does an agent reply open the margin or the card by itself?** Default: **never**; it updates the badge, the status item
   and, if the thread is already shown, the thread. Nothing steals focus or reading position.
5. **Is Full review kept?** Default: **yes, demoted** to "Review exact source" for proposals the core cannot place and for
   Before / After / Current comparison; it stops being the button on every suggestion.
