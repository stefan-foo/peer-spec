# Discussions

Global and inline discussions, composers, drafts, transcripts and notifications. The sections down to **Project discussions** describe the native macOS app; **Discussions in the desktop app** and the sections after it describe the Windows and Linux app, where discussions live in the Discussions panel.

## Comment from the gutter and delete discussions

The Markdown gutter plus opens a comment beneath its block. Discussions and unposted drafts have checked Delete actions; source files and immutable run/proposal/source history remain retained. See [appearance and deletion validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/appearance-and-discussion-deletion.md) for the remaining native pilot checks.

## Empty composers and draft autosave

Empty discussion composers stay in memory only while an editor is open; closing the last editor removes an empty unposted draft from the workspace. Draft autosave begins with non-whitespace comment text; clearing an unposted draft removes its saved content, while clearing an unsent reply preserves the posted discussion and its history.

## Resolve all

Discussions → Resolve all resolves the current specification's Global or Inline scope separately, according to the selected segment. It includes unloaded pages and ignores the status filter. Drafts and already resolved threads remain intact; concurrent changes refuse the entire batch. Validate with `scripts/test-native-conversations.sh --resolve-all-only` after building the app.

## Discussions pane

Discussions slide in and out from the right within the main content area, with a compact selectable list on the left and the full discussion on the right. Escape or the Discussions toolbar button returns to the reader; there is no close button. The toolbar places Discussions beside Notifications on the left, with Open in and Read/Source on the right. New global discussion stays above the list in either scope. Transitions respect Reduce Motion. Inline discussions have an explicit Show in document action. Open in window remains a secondary menu action. The core decides the list's order (newest activity first, new unposted composers above), the status filter and which discussions are unread, so every view of a specification agrees. The list shows a page at a time; **More discussions** loads the next page without moving the selection, and posting keeps the newest page visible. Run `./scripts/test-core.sh -p peer-spec-core --test discussion_rules` for the rules and `scripts/test-native-conversations.sh --discussion-ordering-only` after building for ordering and paging.

## Inline anchor relocation

Inline discussions retain their location across atomic saves, accepted proposals, and edits around unchanged passages. Rust uses retained source revisions, exact quotes/context, and bounded diff mapping to relocate them. Edited passages and diagrams now follow a unique replacement block between unchanged Markdown landmarks, with character-level mapping for passage selections. Ambiguous duplicates, competing replacements and deleted selections remain unattached with their original evidence; reopening existing discussions recomputes their attachment without a data migration.

## Inline discussion overlay

Inline discussions now open in a native overlay below the selected passage without expanding the document. The card aligns with the source block and stays directly beneath it while scrolling, with a compact composer and independently scrolling transcript.

## Home and agent status

With no specification selected, Home offers New specification and up to five discussions waiting
for you across the open catalog. Show all expands the list. The sidebar Home row shares the core's
waiting count; launch reopens the last available specification selected in that native window.

One Agent status control replaces the session-only bell and Activity toolbar buttons. Its popover
shows Needs you, Working and unread agent replies from durable core queries, including after restart.
Mark replies read acknowledges only the displayed message versions; newer replies stay unread.
Working discussions offer Stop. Edit history retains the native queue/history, mode and Pause/Resume
controls. Arrivals never navigate or take focus; choosing a row explicitly opens its discussion and,
for a located block discussion, its passage. Project-owned rows retain their owner and explain that
the native editor is unavailable.

Focused native check: `scripts/test-native-adaptation.sh` after `scripts/build-app.sh`.

## Comment, Ask and Agent modes

The compact composer offers **Comment**, **Ask**, and **Agent** in Parallel and Sequential; Single worker labels its editing action **Submit work**. Comment saves only; Ask posts a personal answer request; the editing action submits the exact draft under the specification's execution mode. In Parallel sessions, Ask and Agent can steer an active personal run. Single worker submissions use separate worker context and leave a personal Ask running. Switching the composer action applies to the next submission; a submitted message keeps its captured action and target. During a personal Ask/Agent turn, Enter queues a follow-up and Command–Enter sends it now. An ended target can start the explicitly requested next turn. Held follow-ups survive failures, Stop and restart; Edit restores their text to the saved reply draft, Remove withdraws them, and Send now delivers the exact displayed version. Send is one core command, so a retried or interrupted send posts at most once; see [sending from the composer](agent-and-proposals.md#sending-from-the-composer). Sender icons and subtle separators identify messages. Drag the inline card's right edge to widen it; its width is retained while browsing discussions in that reader.

## File citations in messages

File citations such as `payload-contract.md:723` and `tasks.md:87` in formatted messages are clickable. Specification documents open at the cited line in Peer Spec's source view; repository code opens in the application selected from the reader's Open menu. VS Code and IntelliJ receive the line number; other applications open the file. Missing or ambiguous references report an error and require a qualified path. Citations resolve current saved content, not historical agent evidence.

## Mode menu and message scrolling

The Comment/Ask/Agent menu uses the same compact, text-only style as the model controls. Scrolling over message text moves the entire conversation; loaded message views retain their content and heights while scrolling. See [citation and scrolling validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/message-citations-and-scrolling.md).

## Inline transcript scrolling

Inline discussion transcripts use an AppKit viewport with retained message renderers. Scrolling no longer publishes changes to the shared conversation, and reopening restores the measured message position. See [inline transcript scrolling validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/inline-transcript-scrolling.md) and run `scripts/test-native-transcript.sh` after building for the mounted native regression check.

## Global discussion titles

Global discussion titles are optional. The first posted message supplies a short provisional title; an available Codex thread name replaces it. Explicit Rename remains authoritative. The mounted transcript regression now covers first submission in the full workbench’s discussions pane. `scripts/test-native-transcript.sh --ask` additionally uses the existing `~/.peerspec/settings.toml` provider selection for a real, short Ask in a disposable repository; this opt-in check starts a model turn. See [global discussion validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/global-discussion-submission.md) for results and the unresolved reported hang.

## Discussion activity

The Discussions list shows a small native spinner beside each discussion with a starting or active Codex run. Posted discussions sort by their latest human comment or Codex response, including after restart; unposted composers remain above them. Activity reorders rows without changing the selected discussion. See [discussion activity validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/discussion-activity.md).

## Streaming answers

Discussion answers now appear progressively in the live response area while Codex works. Only decoded answer text is shown; completed answers and suggested changes still pass the existing validation and publication checks. See [streaming validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/streaming-discussion-answers.md).

## Find in a discussion

Use **Ctrl+F** to find text in the open discussion. **Command+F** also searches a focused discussion or composer. Find covers all posted message pages, highlights matches and supports previous/next navigation with wraparound; Escape closes Find first. Formatted mode searches displayed text, while message source mode searches Markdown. Drafts are preserved. Validate with `scripts/test-native-transcript.sh --find-only`.

## Project discussions

A discussion can belong to a project instead of a specification (SPEC-014 REQ-079). The core drafts, posts, replies to, corrects, renames, resolves, marks read, exports (naming the project) and deletes project discussions, and hides them while their project is removed; Ask turns run from the repository root (see [project discussion turns](agent-and-proposals.md)), Agent mode proposes a new specification for review (see [creation proposals](agent-and-proposals.md#creation-proposals-from-project-discussions-core-and-host)). Once created through the core, a project discussion appears in Home's **Waiting for you** and in Agent Status like any other (same groups, counts, Resolved filter and group notices); its row names the project where a specification's name would be, and the project filter of the inbox returns its project discussions with its specifications' discussions. It leaves the inbox when its project is removed and returns when the same folder is added again. In the desktop app a project discussion starts from Home's start composer or a project's page and opens on that project's page (see **Home and project pages** below); the native app still refuses them. Validate with `pwsh scripts/test-core.ps1 -p peer-spec-core --test conversations project_discussions`, `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- conversations::inbox agent::project_run_tests` and `pwsh scripts/test-core.ps1 -p peer-spec-core storage::tests`.

## Discussions in the desktop app

The desktop app (`desktop/`, Windows and Linux) keeps discussions beside the document: the navigator is on the left, the document in the middle and the **Discussions panel** on the right. There is no Document | Discussions switch, no card under a block and no discussion column in the document's margin; SPEC-015 retired them. Every thread has one home, the panel, and **Expand** gives the open thread the document's area. The native macOS app is unchanged and keeps the sections above.

**Opening and pinning.** The **Discussions** button at the end of the title bar (a right-panel icon, filled while the panel is open, with a small amber count of discussions that need you) and **Ctrl+Shift+D** show and hide the panel. The pin in the panel header pins it (it takes layout width beside the document) or unpins it (it floats over the document's right side, with a **Close** button and Escape to dismiss it). Drag its divider to change the width (300 to 520 px); double-click the divider to restore the default. Whether the panel is open, pinned and how wide are saved in the core's presentation preferences and survive restart. Wider saved widths load at the new maximum; widths below 300 px remain invalid. The navigator has the same pin and width choices (see [Projects and catalog](projects-and-catalog.md#navigator-desktop)). Focused core validation: `pwsh scripts/test-core.ps1 -p peer-spec-core panel_widths_clamp_on_load` and `pwsh scripts/test-core.ps1 -p peer-spec-core layout_and_reading_preferences`.

**Width priority.** The document keeps at least 560 px. When the window is narrower than the pinned columns need, the app takes room in a fixed order: the panel narrows to 300 px, then the navigator to 200 px, then the navigator unpins (it opens over the content on demand), then the panel floats. Widening the window reverses the order. This changes only what the window shows; the saved pin and width choices are unchanged, and while the panel floats only for lack of room its pin button is disabled.

**The list.** The panel lists the specification's global and anchored discussions of every file in one list, grouped **Needs you** (the core's NeedsInput group: a question waits for your answer, a run failed, or the editing queue is paused on a request), **Open** and, when **Status** is **Open and resolved**, **Resolved**. **Place** narrows the list to **All places**, **This document** or **Whole specification**. **New discussion…** at the top starts a specification-wide discussion; anchored ones start in the document (see Comment anywhere). A discussion appears once, in the first group that holds it. The core decides membership, order and paging (newest activity first, **More discussions** for the next page) and which discussions are unread; unread is a bolder title, not a badge. A row has at most two lines: the title with its age, then the agent's state in words or, when there is none, the newest message (an agent's starts with its name). The place is at the right: the requirement or file, **Whole spec**, **Private**, or that the passage is Unattached or its source unavailable. **Up** and **Down** move the selection and **Enter** or a click opens the thread.

Row status words come from the core's summaries and queue, never from timing: **Waiting for your answer**, **Changes to review**, **The agent’s last run failed**, **Queue paused on this discussion**, **Answering**, **Editing**, **Waits for an earlier edit**, **Edit queued · next**, **Edit queued · 3rd in line** and, in One session mode, **In session · editing** and **In session · 2nd in line**. Status is coloured text with at most one dot per row, never a filled pill.

**The thread.** Opening a row slides the thread in over the list, which stays mounted under it, so its scroll position and selection survive. **Back to list** (the arrow in the header) or **Escape** returns to the list with the row focused; The visible **Open chat** icon (**Ctrl+Shift+Enter**) gives the discussion browser the document's area. **Back to list** or Escape returns from its chat to a wider, centered list while keeping the browser expanded, including when focus is inside the transcript or outside the panel. An open menu, Find or dialog handles Escape first. The list header also exposes **Open discussion browser**; **Show discussions beside specification** returns it to the side panel; Escape on the expanded list keeps that view open. The chat header exposes a separate **Show in document** icon for attached passages. It brings that document and passage into view while retaining the chat in the side panel; unavailable or unattached passages have no jump action. Replies and selections remain saved through navigation. Agent replies are headed **Agent** (or **‹Name›'s agent**) with the model; the time shows on hover or focus, and the provider is named only in Settings. Selecting a discussion anchored in another file switches the document tab and scrolls to the passage; its thread starts with the quoted passage, its location and **Show in document**. An agent's reply streams into the thread where it is and never switches the open thread or takes the focus. A discussion is read once its newest message has been in view, in a focused window, for about a second; selecting it or moving through the list does not read it. A thread scrolled to its end stays at its end when a message arrives or the composer under it grows, so a long discussion opened and left at its end is read (`frame-focus` scenario). A message from another day shows its date, and the tooltip has the full date and time. **Ctrl+F** with focus in the thread finds across all its messages. The thread's actions are **Rename**, **Edit comment** (only your last comment, and only until an agent has received it), **Copy complete discussion as Markdown**, **Open in window**, **Resolve** or **Reopen**, and **Delete**, which first shows how many messages and drafts go and how much history stays. A discussion that is Unattached or has an unavailable source shows why and offers **Reattach**: the document then lets you choose the block that becomes the new attachment, and the original passage stays as evidence.

**The panel's ⋯ menu** (**This specification**), under the header "Agent for this specification", holds the specification's agent mode as three choices with a second line each: **Separate sessions** (the default), **Separate sessions, edits in order** and **One session**. The checked one says "App default" when it follows Settings and "After current work" when a change waits for running work. The menu also holds **Resolve all…**, which names the number of open discussions, including unloaded pages, before it resolves them together, and **Edit history…** (see [editing coordination](agent-and-proposals.md#editing-coordination-in-the-desktop-app)). **Auto-accept edits** is a switch row for this specification: its second line says "App default: on/off" while it follows Settings › Agent › Edits, or "Overrides the app default"; **Use app default** then returns to following it. The core keeps the choice beside the specification's editing options, without pinning them: the mode and conflict handling keep following the app defaults. It resolves the choice when an edit request is admitted; a discussion's own composer choice still wins. Focused check: `pwsh scripts/test-core.ps1 -p peer-spec-core specification_auto_accept`.

**File citations.** Clicking `src/app.rs:42` in a message resolves the file against that discussion's specification or project repository. Repository text files open externally; executable and launcher files are only revealed. macOS uses the saved external application: IntelliJ receives the verified line and reuses an already-open containing project when available, otherwise opens the file in LightEdit. With no saved application, the system association applies. Windows and Linux keep their system association. Specification citations open the checked document in the main reader; source-line navigation is not yet wired in the desktop app. Missing files, invalid lines, symlinks and paths outside the owning repository show a refusal. Rendering and hovering never open a file. Focused checks: `./scripts/test-core.sh -p peer-spec-core --test references`, `./scripts/test-core.sh -p peer-spec-core renderer_protocol`, `./scripts/test-core.sh -p peer-spec-desktop external_launch`, and `npx vitest run src/features/reader/tauriCitations.test.ts src/features/reader/ContentSurface.test.ts src/ipc/references.test.ts` in `desktop/`.

**Open in window.** The thread's header has an **Open in window** button. It opens the discussion in its own window (680x700, titled with the discussion's title, with the system title bar); opening the same discussion again brings its window forward. The window shows the thread over its whole height: Rename, Edit comment, Copy, Resolve or Reopen, Delete, the source evidence, and its own find bar (**Ctrl+F**, **Ctrl+G**, **Ctrl+Shift+G**; Cmd on macOS), zoom and reading position. It follows the discussion: a rename changes its title, and it closes when the discussion is deleted, when its project is closed (for a project discussion, the project that owns it; an unsent reply stays saved as its draft), or with **Ctrl+W** (Cmd+W). Show in document, Reattach and links to other documents belong to the main window. Closing the main window quits the application and closes every discussion window.

**Comment anywhere.** The gutter "+" is gone. Commenting uses a **pointer mode** chosen with the document bar's control (a comment icon and three key caps, **C**, **A** and **E**, blue while a mode is active; no mode names are shown) or with the same keys in the document:

- With nothing selected, **C**, **A** or **E** enters comment, ask or edit pointer mode; the active key again or **Escape** leaves it. The control's buttons do the same. The control is disabled, with the reason in its tooltip, when no Markdown document is open in Read or when a viewer of a shared specification cannot comment.
- In pointer mode the pointer targets a word (over a word, text cursor), the smallest element (over empty space inside a paragraph, list item, heading, table cell or code block, a small "+") or, by dragging, a selection. A diagram is targeted whole (normal pointer). One highlight box glides between targets in 110 ms and only fades under Reduce Motion.
- With text selected outside pointer mode, a small bar over the selection offers **Comment** (C), **Ask** (A) and **Edit** (E).
- Choosing a target opens a floating composer at it in the chosen mode, with the usual send button. **Alt+1**, **Alt+2** and **Alt+3** switch the mode inside any composer. The target is anchored through the core's rendered-selection resolution as a passage range (or a whole diagram), and anchor storage is unchanged.
- An anchored discussion shows in the text as its starter's pin at the end of the passage: the initials of the person who started it in a shared or joined specification (a peer's discussion always), otherwise a discussion glyph, with a quiet tint and underline on the passage and a stronger tint while its thread is open. The pin is a button named after its discussion; selecting it shows the thread in the panel. Pins are marked by state: needs you, changes to review, open, or an unposted draft.

**Composer (desktop).** Every thread has a composer under its transcript, in the panel and in the detached window; a target chosen in the document opens a floating one. A discussion with no message yet is an unposted discussion: it shows first in the list as a draft, and its first message makes it a discussion. Text is saved after a 200 ms pause through the core's `save_draft` and returns after navigation and after a restart; clearing the text and leaving forgets an unposted draft. The input grows from two to fifteen lines and then scrolls; **Enter** sends, **Shift+Enter** adds a line, and neither Enter nor Escape acts while an input method is composing. The agent tag chooses what the next message does (see [Desktop message box](#desktop-message-box)). Whether Send is possible, and why not, is the core's answer (`composer_state`): the reason shows as a notice beside the draft (the agent not set up, unavailable, no model, a model it no longer advertises, an unsupported effort, a pending editing-mode change) and holds back Ask and Edit only; a comment always posts. Choosing a model needs the provider's model list, which starts only when you press **Choose model** or **Refresh models**. Choosing a model keeps the options menu open so you can choose its reasoning level; choosing a level closes it, and Escape or an outside press dismisses it. Home and project start composers use the same menu. The model and **Reasoning** pop-ups save this discussion's own choice without changing the Settings defaults, and offer only the models and levels shown in Settings › Agent › Models; a picker with one choice is plain text such as "astra · low". **Refine** rewrites the draft with your global refinement instructions in a fresh provider thread, with a cancel while it runs and **Undo refinement** until you edit. Typing `$` after whitespace offers the specification's skills at the caret (**Up** and **Down** move, **Enter** or **Tab** chooses, **Escape** hides the list); a chosen skill is a compact `$name` saved as the core's pinned Markdown link and checked again when you send. Typing `@agent` tags your own agent; there is no way to address another person's agent. Where the core refuses agent runs (not set up, an untrusted project, a containment property that failed its probe) its typed reason shows and a comment still posts. A send that fails with an unknown outcome is settled by the core's receipt before anything is sent again.

Agent work steps, questions, run details, Stop, steering, the editing queue, review and Agent work are in [Agent runs in the desktop app](agent-and-proposals.md#agent-runs-in-the-desktop-app). Not in the desktop app yet: the list's file filter, the sharing interface of SPEC-015 REQ-093, deleting an unposted draft (clear its text instead).

Validate with `npx vitest run src/features/discussions src/features/composer src/features/reader src/app` in `desktop/`, `cargo test -p peer-spec-desktop` (capabilities, the composer wire test and the bindings check) and `cargo test -p peer-spec-core renderer_protocol wire`. On screen, after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs discussions-panel discussions comment-anywhere` covers the panel, its width priority, threads, pointer modes and pins.

**Rows that explain themselves.** The core derives a row's preview, last activity and attention from stored state (`DiscussionSummary.last_activity_at`, `preview`, `attention`; `DiscussionFilter::NeedsAttention`) and announces a change with `DiscussionGroupChanged`, so the list re-reads without polling; times update once a minute from one shared clock. Validate with `cargo test -p peer-spec-core --lib -- conversations::summaries wire:: agent::scheduling::presentation`.

**Home and project pages (SPEC-014 D11, SPEC-015 REQ-096).** The navigator's first row, **Home**, shows the start page. Everything typed on Home or on a project page goes to the agent, which may answer or draft a new specification: there is no Comment, Ask or Edit control. The start composer is a card with a placeholder of two examples, the project chooser (a small bordered chip), the model chip (the provider's model name and the reasoning level, "GPT-5.5 Codex · Medium": a long name ends in an ellipsis, the level never does), Refine, `$` skills of the chosen project and Send. Text can be written before a project is chosen, but Send stays disabled and says "Choose a project to send"; each project keeps its own unsent start text (the core's draft) through navigation and restart. Home's subtitle reads "N need you · M working". From 1100 px of content width Home has two columns (Needs you and Working beside Shared with you and Continue); below that, one column. Home shows, from the top: the start composer; **Needs you**, each item with the one action that resolves it (the core's NeedsInput group, the same count as the title bar and the specification marks); **Working**, each row with its elapsed time and what the agent is doing now ("reading storage.rs"), with Stop; **Continue**, the recently read specifications, which open at the document and position you left; and **Shared with you**, the nearby shared sessions with **Join**. A project page (choose a project row in the navigator, or **Open project page** in its ⋯ menu) shows the project's name, path and ⋯ menu, the project composer, its specifications with their state marks, and the **Project discussions** with their creation proposals. A project discussion opens on its project page over the whole width with the standard thread under **Back to <project>**. A row on Home, on a project page or in Agent work opens its discussion where it lives: a project discussion on its project page, a specification discussion in the Discussions panel with it selected, an anchored one at its passage. Rows are one tab stop: arrow keys, Home and End move, Enter or a click opens, and **Show all N** expands a list in place. When the app opens a window it reopens the specification last shown there if the catalog still lists it and its folder is available, and shows Home otherwise. Validate with `npx vitest run src/features/home src/features/composer src/features/discussions src/features/projects` in `desktop/`; on screen, `node scripts/e2e/run.mjs home project-discussions`.


## Desktop transcript layout

Your messages sit on the right, without an avatar. Other people's messages are bubbles with their
avatar and colour; each person has one of eight colours, derived from their key. Consecutive
messages from one author within five minutes share one avatar and name. Agent answers are
unboxed full-width text without an avatar; the name says whose agent it is. Your agent is named **Agent**
and another person's is **‹Name›'s agent**. Your agent's answers show its model and reasoning
level, for example "Opus 5.5 · High", at the right end of the name line; another person's answers
show the model. While a message is hovered or focused, a small row directly below it (under your
bubble at the right, under others' at the left) shows how long ago it was written ("5 minutes ago",
the exact local date and time in its tooltip) and **Copy**, which copies the message's text as its
author wrote it, with tags as their names. The row touches its message, so the pointer can move onto
it without the row disappearing, and it sits in the space between messages without covering another
message or a card below it. Every code block, in messages and documents, shows **Copy** in its upper
right while it is hovered or focused; once the clipboard holds the text, the copy glyph turns into a
check for a moment, without words.

While your agent's turn runs, the agent's name is followed by one quiet line, **Cooking… 0:42 ›**: "Cooking…"
shimmers slowly (still with Reduce Motion) and the clock counts up. Clicking the line (or Enter or Space when it
has focus) opens the work steps below it on a thin hairline, the newest in the text colour; they start folded and
stay as you left them while the discussion is open. When the turn ends the line goes and its duration joins the
name line's metadata, **Sonnet 5.5 · Low · 1m 12s ›**; clicking that opens the same steps above the answer.
Another person's answer has no steps. The thread bar lists
everyone who has written: people connected now first (with a dot), then the others (greyed), then you. A specification that is not shared shows
no avatars, participants or colours.

Validation: from `desktop/`, `npx vitest run src/features/discussions src/features/reader/ContentSurface.test.ts src/features/reader/sharedRenderer.test.ts src/features/reader/workToggle.test.ts`; the copy messages: `./scripts/test-core.sh -p peer-spec-core renderer_protocol`.

## Desktop message box

The message box has one agent tag in place of a Comment, Ask and Edit control. Tagged, the bar
shows an **Agent** chip with a ✕; untagged, an **@ Agent** button tags it. Alt+1 toggles the tag.
**Ask** and **Edit** choose what a tagged message does; Alt+2 and Alt+3 choose them and tag the
agent if needed. While the message is untagged, Ask and Edit are greyed out, with the tooltip
"Tag your agent to choose Ask or Edit". An untagged message posts and runs nothing.

The tag starts on with Ask in a discussion only you read, and off in a shared discussion. In a
shared discussion, the tag is dimmed with "Still asking your agent" when another person has written
since your last message to your agent; it stays on.

Typing `@` lists **Agent** and the people who have written in a shared discussion. Typing `/` at the
start of a message lists `/ask` and `/edit`. Up and Down move, Enter or Tab chooses, and Escape closes
the list and keeps the typed text. Typing `@agent` puts an agent token where you type and tags the
agent; choosing a person inserts a mention, which runs nothing. A message holds at most one agent
token, and removing it turns the tag off. `/ask` tags Ask and `/edit` tags Edit; both remove the
command from the text.

Send is an icon button (an arrow, named **Send**); the agent tag beside it already says where the
message goes.

A message sent to an agent carries a small label for every reader at the right end of its name line:
"Asked agent" or "Asked agent for edit" when it went to your own agent, "Asked ‹Name›'s agent" or
"Asked ‹Name›'s agent for edit" when it went to another person's. In a shared specification the label travels with the message to people on
a build that supports talking to another person's agent.

Validation: from `desktop/`, `npx vitest run src/features/composer`.

## Talking to another person's agent

In a shared discussion, another person's agent can be tagged once its owner has brought it in: the
owner sent at least one message there tagged for their own agent. Until then the `@` list does not
offer "‹Name›'s agent". Once it is in, anyone in the discussion can choose it from `@`; the tag works
like your own (Ask or Edit, one agent per message, it stays on for your follow-ups) and the send
button names that agent. While its owner is offline it is greyed out in the list with a tooltip.
Sending such a message runs nothing on your computer.

On the owner's computer, **Let others talk to my agent** decides what happens:

- **Ask me each time** (the default): the owner sees **Approve** and **Decline** for the message in
  a row under the transcript, and the request counts in the owner's attention badge and the discussion's "Agent request" mark. Nothing
  runs until the owner approves. Everyone else sees "Waiting for ‹Owner›" where the answer will
  appear, and "Declined" if the owner declines.
- **Without asking**: the owner's agent starts on the message when it arrives, with the owner's
  model choice for that discussion. If the agent cannot start (for example, no model is set up),
  the request waits with Approve and Decline as with "Ask me each time" and is not started
  automatically again, also not after a restart; Approve starts it once the cause is fixed.
  This is kept in the schema 32 store, which older builds cannot open.

While the owner's agent is cooking in that discussion, an approved request, or one that runs without
asking, waits as a follow-up ("From ‹Name›: …") and runs after the current turn; it never steers by
itself. While it cooks, the owner gets **Steer my agent** under the transcript for another person's later
message, which
sends the message, attributed to its author, into the running turn with Steer now. When the turn
takes no messages, the message is added to the follow-ups instead and the owner is told why. Once a
message steered the turn, its author sees "‹Owner› steered their agent with your message".

The owner can override **Let others talk to my agent** for one person in that person's card, opened
from their avatar in the discussion's participants ("Talk to my agent without asking").

An Edit asked by someone else produces a suggestion on the owner's computer that needs the normal
review. The owner's choices, and whether the agent answered, travel to the other people of the
share; a person on an older build is never offered another person's agent.

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent::requests conversations::agent_requests`;
from `desktop/`, `npx vitest run src/features/composer src/features/discussions`.

## Change cards

An outstanding suggestion from the agent shows a change card after the answer, in place of the
one-line record. It names the first changed file with its added and removed line counts, shows the
first changed lines, and offers **Accept**, **Reject**, **Show in document** and **Open in review**
(the exact-source review). Accept and Reject decide the suggestion through the normal review, and
the core checks it again when you decide. Decided suggestions keep their record and **Revert**.
Viewers and commenters see the card without Accept or Reject.

Validation: from `desktop/`, `npx vitest run src/features/review src/features/discussions`.

## `#` references

In a specification's discussion, typing `#` at the start, after a space or after `(` lists the
specification's requirements, headings and files, filtered as you type (`#REQ-0` lists REQ-012 and
REQ-013); **Up**, **Down**, **Enter** or **Tab** and **Escape** work as for `$` and `@`. A
requirement is a heading whose title starts with its ID ("REQ-012: Retries"); the first such heading
counts. The chosen reference is a tinted chip in the message box; editing any part of it removes it
whole. In the transcript it is an accent chip: clicking it opens the document that holds the target
and scrolls to the requirement or heading, as an in-document link does.
A reference points at the requirement ID, the heading's title or the file's path, so it follows
edits that keep them and moves of a requirement to another document. When the target is gone, the
chip is greyed and struck through, and its tooltip says it is no longer in the specification; it is
never pointed at something else. Each reader's device checks references against its own copy of
the specification, so a chip shows nothing the reader could not open.

When you ask your agent, it receives the text of each referenced requirement or section (the heading
and everything under it) or file, read from the saved specification when the turn starts, and is told
which references are missing. At most 20 references per message and 256 KiB of their text are sent;
a longer text is cut and marked as cut. The message keeps the reference as a Markdown link,
`[#REQ-012](peer-ref:requirement/REQ-012)`, so an older version shows `#REQ-012` as plain text.

To reference a passage, select it in the document and choose **Reference in message** in the bar
beside Comment, Ask and Edit. The chip goes at the end of the message box of the discussion open in
the Discussions panel. It shows the passage's first words ("#retries stop on a hard…"), and hovering
it shows the whole passage. Without an open discussion the item is unavailable; its tooltip says to
open one. **Discuss** (Comment, Ask, Edit) still starts an inline discussion of the selection. The
passage chip stays valid while the quoted text is in the document, even after edits around it or a
move within the document, and is shown as missing once that text is gone. Clicking it opens the
document at the section that holds the passage. Your agent receives the passage within the same
limits. A passage of at most 4 KB can be referenced.

Not yet: `#` in the macOS app.

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- spec_references
agent::capture::tests::the_agent_receives_the_referenced_requirement_text peer_tokens reader::`; from
`desktop/`, `npx vitest run src/features/composer src/features/discussions
src/features/reader/sharedRenderer.test.ts src/features/reader/DocumentReader.test.ts
src/features/reader/SelectionCommentBar.test.ts`.

## Creating a specification moves its discussion

Creating a specification from a project discussion's reviewed proposal moves that **same
discussion** into the new specification. Its ID, messages, runs, provider thread and immutable
capture/proposal evidence stay intact; saved and unsaved reply drafts move with it. The new
specification's activity time comes from the discussion's latest recorded message. Later Ask
and Agent turns use the specification's current source capture and working directory. There is
no general move action and no second move back into a project. While creation is in progress,
new turns, revisions, Reject and discussion deletion are refused until it settles.

The core commits registration, Created decision and ownership changes together and then emits
catalog, creation-proposal, conversation and both owners' group notices. The desktop host exposes
these operations, and the desktop app's creation review (see [creation proposals](agent-and-proposals.md#creation-proposals-from-project-discussions-core-and-host)) selects the new specification and the moved discussion after Create specification. Focused validation on Windows:
`pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- creation recovery journal review::creation
conversations`; on Mac, `./scripts/test-core.sh` with those same arguments.

## Durable Agent Status (SPEC-014 T3)

The title bar has one agent status button replacing the bell and Activity button. It reads "N need you · N running" and opens **Agent work** (see [Durable agent status in the desktop app](agent-and-proposals.md#durable-agent-status-in-the-desktop-app)). **Needs you** uses Home's row component and joins the core's NeedsInput and ReadyForReview groups; **Working** uses the core's Working rows and count; **Replies** lists unread agent replies. Choosing a row uses the same path as Home, opening a project discussion on its project page, a specification discussion in its specification and a block discussion at its passage. A reply never opens a discussion or takes focus by itself.

Pending proposals and unread agent replies survive reopening the same data directory. "Needs you" counts only NeedsInput, shared by the status button, Home, the navigator's marks and the panel's group; unread human comments do not appear as replies. **Mark replies read** sends observed message versions to one atomic core command, preserving newer replies. Resolving a discussion removes it from the bell. Reading the popover acknowledges nothing.

For the shown specification only, the footer offers Agent mode, Pause / Resume and Edit history… (the retained queue/history dialog); the Discussions panel's ⋯ menu holds the same mode and Edit history…. Reduce Motion uses a static glyph while Working.

Focused validation: `core-test-a.ps1 -p peer-spec-core --lib conversations::` (includes summaries, inbox and the SCN-271 same-directory reopen test), `core-test-a.ps1 -p peer-spec-core --lib change_feed`, `core-test-a.ps1 -p peer-spec-core --lib wire`; in desktop, `npm run typecheck`, `npm run lint` and `npx vitest run src/features/agent src/features/editing src/features/home src/app`. The toolbar e2e assertion checks one agent item, no bell and no Activity button. `node scripts/e2e/run.mjs toolbar` shows the idle item and its empty popover; rows and restart persistence not seen on screen.

## Native command palette

View → Command palette (Command–K) searches the available native commands, catalog specifications
and loaded discussions. Each query word must match; accents and case are ignored. Up/Down wrap,
Return opens the selection, and Escape or clicking outside closes the panel and restores the previous
native responder. Commands run after dismissal. Opening the palette starts no source scan or agent.
Focused native check: `scripts/test-native-adaptation.sh`.

Follow-up and independent source-registration checks:
`scripts/test-native-conversations.sh --follow-ups-only` and
`scripts/test-native-conversations.sh --open-document-views-only`.

## Native message attribution and delivery

Transcript and Home previews use the core's person identity: your human comments say **You**,
remote comments name their author, and another person's agent answer says, for example,
**Codex · Alex**. Direct correction requires the core's editable message and own-human identity.
The human actor kind alone does not identify a message as yours.

Shared-message delivery shows **Sending…** until host confirmation, or **Not sent** after rejection.
Conversation notices refresh these states even when the message version has not changed.
Native Share, Join and message retry controls remain unavailable; displaying received state does
not start discovery, a listener or a provider.

Focused check: `scripts/test-native-conversations.sh --message-provenance-only` after rebuilding.
For a disposable real-app walkthrough, `scripts/test-native-conversations.sh --message-provenance-ui-fixture`
prints a JSON file with the isolated state directory and specification; launch the rebuilt app with
`--data-directory` pointing to that state and open its **Authorship committed** discussion. Remove
that fixture directory after inspection.

Focused desktop navigation regressions: in `desktop/`, run `npm test -- src/features/discussions/DiscussionsPanel.test.ts src/features/reader/ContentSurface.test.ts src/features/reader/tauriKeyboard.test.ts src/features/composer/ComposerOptions.test.ts` for expanded-thread return and model-menu choice/dismissal.


## Desktop passage navigation and code blocks

Click the quoted passage above a discussion to reveal it in the document; the thread header no
longer repeats a Show in document button. Clicking an anchored passage or its pin opens its
thread. When multiple discussions share the passage, a menu lists their titles; Up/Down, Home/End,
Enter, and Escape select or dismiss it. A whole code-block comment highlights the code block as
one element, while a comment on part of its code keeps a text passage highlight. Selecting all the
code before Comment, Ask, or Edit uses the same whole-block target without changing stored anchors.
Focused check from `desktop/`: `npm test -- src/features/reader/sharedRenderer.test.ts src/features/discussions/ThreadBar.test.ts`.


## Connect the open discussion to its passage (desktop)

**Settings › General › Reading › Connect open discussion to its passage** (off by default, saved
as `discussion_tether` in the core's presentation preferences) draws a faint amber ribbon from the
open block discussion's pin in the document to the quoted passage at the top of its thread, so the
open one stands out among several pins. Only the open discussion is connected; with several
discussions on one spot the ribbon leaves their shared pin. It is drawn only while the Discussions
panel is a column beside the reader in Read, the open thread has a passage in the shown document
and the pin is drawn. A pin scrolled above or below the reader leaves as a thin sliver from that
edge, at the reading column's right edge; a pin outside the reader horizontally, or a quoted
passage out of view, draws nothing. Off, the window mounts nothing for it and the renderer
measures nothing for it. Focused checks: in `desktop/`, `npx vitest run
src/features/discussions/tetherRibbon.test.ts src/features/discussions/DiscussionTether.test.ts
src/features/reader/ContentSurface.test.ts src/features/reader/sharedRenderer.test.ts
src/features/settings/ReadingSettings.test.ts`; `pwsh scripts/test-core.ps1 -p peer-spec-core
renderer_protocol` and `preferences`; on screen, `node scripts/e2e/run.mjs discussion-tether`.

## Desktop proposal history

Suggested changes keep their review record after the message the core associates with them.
Accepted and rejected records remain there when the conversation continues; they scroll with
its transcript, and **Review exact source** still opens the retained version. Missing-message
records and history beyond the renderer's placement bound remain in the history footer, with
**More suggestions** when another page is available. Record heights follow wrapping and notices
without discarding keyboard focus during pane resizing.

The exact-source review keeps Close and decision controls outside its scrollable body, including
when notices are long or the window is short. Focused checks from `desktop/`: `npm test --
src/features/review/transcriptSuggestions.test.ts src/features/reader/ContentSurface.test.ts
src/features/review/SuggestionCard.test.ts`. Check transcript placement and the complete review
dialog in the rebuilt app as well.
