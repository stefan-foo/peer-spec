# Discussions layout: Document and Discussions as two whole views of one specification

Status: design proposal, 2026-10-08. Not authorized, not implemented; no specification or code was edited. Answers
SPEC-014 D8/D9 and replaces Direction A of `experience-direction-2026-10-08.md` (B, C and D stand and are assumed).
Mockup: `.specs/SPEC-014-chat-first-discussions/mockups/05-discussions-layout.html`. Evidence read, not run: the e2e
capture `discussions/01-discussions.png` (1500 x 1000),
`ReaderDiscussionRail.swift`, `ReaderScrollOverview.swift`, `ReaderDiscussionOverlay.swift`, `App.tsx`,
`discussionsRoom.ts`, `features/discussions/*`, `ContentSurface.tsx`, `renderer/protocol.json`.

## What the user said, and what it rules out

- The beside-the-reader pane (260 px list + thread, 480-960 px, `DiscussionsPanel.tsx`) leaves a ~320 px text column and
  an empty "Choose a discussion" column at 1500 px. "If discussions take space, they might as well take it all."
- The native rail (`ReaderDiscussionRail.swift`: 220 px list of the *shown file's* chats + 14 px overview, 254 px docked)
  is "maybe not ideal": it only knows one file and has no place for specification-wide discussions. Its scroll-bar marks
  (verified passage extents, `ReaderDiscussionOverview`) are worth keeping, especially for several people later.
- "I do need some way to show all discussions again, but maybe consolidate." So: one list of *all* discussions of the
  specification (specification-wide and block, every file), and fewer surfaces with one row vocabulary.
- Home has no composer (D8): a specification-wide discussion starts only inside a selected specification.

## Jobs, and which surface each needs

| Job | Needs |
|---|---|
| 1. Scan what is discussed where | Marks on the document (block and scroll bar) and one complete list with locations |
| 2. Follow one conversation | A thread with room: 600+ px transcript, quoted passage for block threads |
| 3. Answer the agent | Question form and composer in that thread; reach it from Home / agent status in one click |
| 4. Start a discussion | Block: at the block (selection, start control). Specification-wide: a start field in the specification |
| 5. See all discussions | One list: grouped by what needs you, then open, resolved on demand |
| 6. Later: others' activity | Per-row author and activity, marks that show where people talk, a person filter |

## Three options (budgets: sidebar 280, divider 1; content = window - 281)

Content width is 919 px at 1200 x 800 and 1219 px at 1500 x 1000. Reader prose is capped at 720 px.

### Option 1 — Document | Discussions: two whole views, toggled (recommended)

The specification has two views in the same content area. **Document** is the reader at full width, with block markers,
scroll-bar marks and the inline card. **Discussions** replaces the reader entirely: a list of every discussion of the
specification beside one thread. The switch is a **Discussions** tab at the end of Direction D's file strip
(`Requirements · Design · Tasks · ADRs ▾ | Discussions 2`, the count is "needs you"), Ctrl+Shift+D, and Ctrl+Tab.

| | 1200 x 800 | 1500 x 1000 | 900 x 700 (minimum) |
|---|---|---|---|
| Document | reader 919, prose 720 + 14 px mark track | reader 1219, prose 720 | reader 619, prose ~560 |
| Discussions | list 300 + thread 618 (transcript 570) | list 340 + thread 878 (transcript capped 720) | one column: list, Enter opens thread, Escape back |

- **Specification-wide vs block.** Both in the one list, same row (`DiscussionRow`, DESIGN item 60); kind glyph and the
  location line tell them apart ("Specification-wide" / "design.md · Lines 40-46"). A block thread in the view shows
  its quoted passage (`SourceAnchor.selected_source`) above the transcript and **Show in document** (Alt+Enter), which
  switches to Document, scrolls to the block and opens its card. The card's "Show in Discussions pane" becomes
  **Open in Discussions**. The two views are exclusive, so a thread is never on screen twice (no `ShownAtPassage`).
- **Starting.** Block: unchanged (selection or start control in Document opens the card). Specification-wide: the
  list's first line is a start field, "Start a discussion about this specification…"; Enter creates the draft thread
  on the right (existing drafts and `UnpostedDiscussion`). It is the D8 start field, shown only inside a specification.
- **Agent's live reply.** Streams in the thread (run line, Enter/Ctrl+Enter follow-up/steer as today). In Document the
  block marker and its scroll mark carry a small spinner; the Discussions tab count and Direction C's status item update.
  A reply never switches views or moves the reading position.
- **Keyboard.** Ctrl+Shift+D toggles and keeps each view's state (selection, list scroll, reading position). In the list
  ↑/↓ select and show the thread (safe: no document moves), Enter/Tab to the composer, Escape back to the list, Alt+Enter
  Show in document, F6 cycles list/thread. Ctrl+1/Ctrl+2 (Read/Source) switch back to Document.
- **Narrow.** No sidebar ejection (`sidebarFitsBesideDiscussions` goes away): below 760 px content the view is one column.
- **Multi-user later.** The list is the activity feed (latest activity order; author on the row, a person filter);
  the scroll-bar marks show where others are talking; presence goes in the thread header. Nothing to relocate.
- **Cost.** You cannot read the document and a specification-wide thread side by side; mitigated by the passage quote,
  Show in document, and the detached window (kept) for long side-by-side work.

### Option 2 — Document-anchored rail + "All discussions" view

Swift's idea made block-aligned: a 260 px rail beside the text holds the *shown file's* discussions as compact bubbles
at the height of their blocks, a "Specification-wide (2)" stack pinned at the rail top, plus a 14 px mark track; the
complete list is a separate full-content "All discussions" view.

| | 1200 x 800 | 1500 x 1000 | 900 x 700 |
|---|---|---|---|
| Reader with rail | 919 - 275 = 644, prose ~580 | 944, prose 720 | 344 < reader minimum 360: rail collapses to marks |

Global discussions fit badly (not anchored); two lists (rail and All) with two selection models; bubble collision
layout for dense blocks; the rail takes width even when nobody talks about the visible part. It does not consolidate.

### Option 3 — One inspector column beside the reader (mockup 02, A)

400 px column whose thread replaces its list. Reader 518 at 1200 (prose ~460), 818 at 1500; at 900 the sidebar must give
way again. This is today's squeeze with one column less; the user's objection stands.

## Recommendation: Option 1, and the consolidation it makes

**After it, five surfaces, one row vocabulary:**

1. **Discussions view** (content area, per specification): the only list inside a specification, all kinds, all files.
2. **Inline card** at its block (Document): the only thread placed in the document.
3. **Document marks**: block markers (exist) and scroll-bar marks (from the Swift overview; increment 2).
4. **Discussion window** (detached, kept) for long threads.
5. **Cross-specification entries**: Home's "Waiting for you" strip and Direction C's agent status popover. Their rows are
   `DiscussionRow` and open the Discussions view with that row selected (one predictable destination; Review rows also
   offer Show in document once Direction B places suggestions).

**Removed:** the side Discussions pane (list beside thread beside reader), its "Choose a discussion" column and
`ShownAtPassage`, the sidebar ejection in `discussionsRoom.ts`, "Show in Discussions pane", the toolbar Discussions toggle
as a separate button (it becomes the strip tab), the bell's own vocabulary (Direction C). Not ported: Swift's per-file
floating/docked list (Swift adopts the views later, D4) and Direction A's sidebar discussion rows.

**Row vocabulary (everywhere):** kind glyph · title · compact time / location line ("Specification-wide" or
"file · Lines a-b", or the passage problem) · newest message preview · one badge (Question, Review, Paused, Failed) ·
unread dot · spinner while working (when REQ-077.2's Working state lands). Groups: **Needs you**, **Open**, then
Resolved via the Show menu. Same words on Home, in the status popover and in the view.

## First increment (UI only, existing core APIs)

1. `App.tsx` ContentArea: `view: "document" | "discussions"` per window, kept per specification; `toggle_discussions`
   (Ctrl+Shift+D) switches it. Toolbar: if Direction D's strip has landed, a trailing **Discussions** tab with the
   needs-you count; otherwise the existing toggle button switches views. Read/Source and zoom hide in Discussions.
2. `DiscussionsPanel.tsx` → `DiscussionsView.tsx`: list 300-340 px (resizable, min 260) + thread; one column below 760 px
   content. Delete the beside-reader layout and `discussionsRoom.ts`'s ejection (keep `readerMinimum`).
3. List from `discussion_summaries(spec, null, …)`: **Needs you** = the `NeedsAttention` page(s), **Open** = `Open`
   pages minus those ids, Resolved via Show. The core decides membership and order; the UI only de-duplicates.
   Locations from `useSpecificationAnchors`. A file filter pop-up ("All files", one per file) filters loaded rows.
4. Start field at the list top → existing unposted discussion in the thread column.
5. Block thread header: quoted `selected_source` (3 lines, then fade), location, **Show in document**. Card action
   renamed **Open in Discussions**. Home strip rows route to the view with the row selected.
6. Selection: the view opens on the last selected discussion, else the first Needs-you row, else the newest; never an
   empty "Choose a discussion" state. Empty specification: the start field and one sentence.
7. DESIGN.md improvement entry; `docs/features/discussions.md` updated with the focused commands.

**Increment 2 (UI + host wiring, no protocol change):** scroll-bar marks. The renderer already reports marker extents
as document fractions (`setOverviewScrolling(enabled, endSpans)` → `scrollOverview.markers`, used by Swift; the
desktop calls it with `enabled: false` in `ContentSurface.tsx`). Enable it with end spans from the anchors, draw a 14 px
track beside the host scrollbar, accent marks for open, a dot for needs-you; click scrolls and opens the card, hover
names the discussions. Then per-file counts on the strip's tabs.

**Later (core):** a Working group (REQ-077.2) for spinners without run notices; author and presence for SPEC-009.

## Screenshot acceptance (`node scripts/e2e/run.mjs discussions home`, after `run-desktop.ps1 -BuildOnly`)

The discussions scenario is extended to post one specification-wide and one block discussion, with one Question.

1. 1200 x 800, Document: no discussion column; the sidebar is visible; the prose column is 720 px wide.
2. 1200 x 800, Discussions: the reader is gone; list and thread fill the content area; the sidebar is still visible;
   both discussions are in one list, the Question one under "Needs you" with its badge; no "Choose a discussion" text.
3. Selecting the block row: the thread header shows the quoted passage, "requirements.md · Line(s) …" and Show in
   document. After Show in document: Document view, card open under that block, Discussions tab not selected.
4. Ctrl+Shift+D twice returns to the same first visible heading (reading position kept).
5. 1500 x 1000, Discussions: list ≥ 340 px, transcript text ≤ 720 px wide, no truncated thread title at normal length.
6. 900 x 700, Discussions: one column (list); Enter shows the thread with a Back control; sidebar not ejected.
7. Home: clicking the "Waiting for you" row opens the specification in Discussions with that row selected.
8. Light and dark captures of 2 and 3 (theme parity).

## Risks and open points

- Reading a specification-wide thread next to the text needs the detached window; watch whether the user misses a
  split. Default: no split; revisit after use (a "Show document beside" would re-create the squeeze).
- Ctrl+Tab cycling into Discussions may surprise; default yes (it is the specification's last "part").
- Unattached block discussions: shown in the list with the passage problem; Show in document offers Reattach.
- Swift keeps its rail until it adopts this (D4); document the divergence in DESIGN.md.
