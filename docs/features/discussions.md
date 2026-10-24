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

File citations such as `payload-contract.md:723` and `tasks.md:87` in formatted messages are clickable. Specification documents open at the cited line: in Read the cited passage is shown a third of the way down the reader and briefly highlighted (a blank line shows the passage next to it), in Source the line itself; repository code opens in the application selected from the reader's Open menu. VS Code and IntelliJ receive the line number; other applications open the file. Missing or ambiguous references report an error and require a qualified path. Citations resolve current saved content, not historical agent evidence.

## Mode menu and message scrolling

The Comment/Ask/Agent menu uses the same compact, text-only style as the model controls. Scrolling over message text moves the entire conversation; loaded message views retain their content and heights while scrolling. See [citation and scrolling validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/message-citations-and-scrolling.md).

## Inline transcript scrolling

Inline discussion transcripts use an AppKit viewport with retained message renderers. Scrolling no longer publishes changes to the shared conversation, and reopening restores the measured message position. See [inline transcript scrolling validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/inline-transcript-scrolling.md) and run `scripts/test-native-transcript.sh` after building for the mounted native regression check.

## Global discussion titles

Global discussion titles are optional. The first posted message supplies a short provisional title; an available Codex thread name replaces it. While the title is still the provisional one, the agent's first reply can set it: the turn context asks for a title of at most six words in the reply's hidden trailer, the core removes the trailer from the shown answer and adopts the title (Codex's own thread name takes the same path; whichever arrives first wins). A title the person set, with **Rename**, is never replaced by a later reply. Focused validation: `node scripts/e2e/run.mjs discussion-title`. Explicit Rename remains authoritative. The mounted transcript regression now covers first submission in the full workbench’s discussions pane. `scripts/test-native-transcript.sh --ask` additionally uses the existing `~/.peerspec/settings.toml` provider selection for a real, short Ask in a disposable repository; this opt-in check starts a model turn. See [global discussion validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/global-discussion-submission.md) for results and the unresolved reported hang.

## Suggested replies (desktop)

An agent may end its answer with a hidden trailer of up to three short replies the person is likely to send next (for example "Yes, make this change" after it offers to do something). The core removes the trailer from the answer and its streaming preview and stores the replies with the message. While that answer is the discussion's latest message, its owner sees the first reply as placeholder text in the empty composer addressed to their own agent. No reply buttons appear under the answer. **Tab** copies the suggestion into the editable draft and keeps focus there; it does not send. **Enter** then sends normally, using the composer's current model and reasoning level. Existing draft text is preserved, and Shift+Tab keeps normal focus navigation. A new message or a running turn removes the suggestion; other people's replies and composers addressed to Chat or another agent do not offer it. Focused validation: `npx vitest run src/features/composer/SkillInput.test.ts src/features/discussions/transcriptMarkup.test.ts` in `desktop/`; on Windows, `node scripts/e2e/run.mjs suggested-replies`.

## Discussion activity

The Discussions list shows a small native spinner beside each discussion with a starting or active Codex run. Posted discussions sort by their latest human comment or Codex response, including after restart; unposted composers remain above them. Activity reorders rows without changing the selected discussion. See [discussion activity validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/discussion-activity.md).

## Streaming answers

Discussion answers now appear progressively in the live response area while Codex works. The answer text is shown as it arrives (the desktop app renders it as Markdown, see [the agent's work](agent-and-proposals.md#durable-agent-status-in-the-desktop-app)); a completed answer and the changes the agent made in its copy still pass the existing publication checks. See [streaming validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/streaming-discussion-answers.md).

## Find in a discussion

Use **Ctrl+F** to find text in the open discussion. **Command+F** also searches a focused discussion or composer. Find covers all posted message pages, highlights matches and supports previous/next navigation with wraparound; Escape closes Find first. Formatted mode searches displayed text, while message source mode searches Markdown. Drafts are preserved. Validate with `scripts/test-native-transcript.sh --find-only`.

## Project discussions

A discussion can belong to a project instead of a specification (SPEC-014 REQ-079). The core drafts, posts, replies to, corrects, renames, resolves, marks read, exports (naming the project) and deletes project discussions, and hides them while their project is removed; Ask turns run from the repository root (see [project discussion turns](agent-and-proposals.md)), Agent mode proposes a new specification for review (see [creation proposals](agent-and-proposals.md#creation-proposals-from-project-discussions-core-and-host)). Once created through the core, a project discussion appears in Home's **Waiting for you** and in Agent Status like any other (same groups, counts, Resolved filter and group notices); its row names the project where a specification's name would be, and the project filter of the inbox returns its project discussions with its specifications' discussions. It leaves the inbox when its project is removed and returns when the same folder is added again. In the desktop app a project discussion starts from Home's start composer or a project's page and opens on that project's page (see **Home and project pages** below); the native app still refuses them. Validate with `pwsh scripts/test-core.ps1 -p peer-spec-core --test conversations project_discussions`, `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- conversations::inbox agent::project_run_tests` and `pwsh scripts/test-core.ps1 -p peer-spec-core storage::tests`.

## Discussions in the desktop app

The desktop app (`desktop/`, Windows and Linux) keeps discussions beside the document: the navigator is on the left, the document in the middle and the **Discussions panel** on the right. There is no Document | Discussions switch, no card under a block and no discussion column in the document's margin; SPEC-015 retired them. Every thread has one home, the panel, and **Expand** gives the open thread the document's area. The native macOS app is unchanged and keeps the sections above.

**Opening and pinning.** The **Discussions** button at the end of the title bar (a right-panel icon, filled while the panel is open, with a small amber count of discussions that need you) and **Ctrl+Shift+D** show and hide the panel. The pin at the right end of the panel header, and of an open thread's bar, pins it (it takes layout width beside the document) or unpins it (it floats over the document's right side, with a **Close** button and Escape to dismiss it). Drag its divider to change the width (300 to 520 px); double-click the divider to restore the default. Whether the panel is open, pinned and how wide are saved in the core's presentation preferences and survive restart. Wider saved widths load at the new maximum; widths below 300 px remain invalid. The navigator has the same pin and width choices (see [Projects and catalog](projects-and-catalog.md#navigator-desktop)). Focused core validation: `pwsh scripts/test-core.ps1 -p peer-spec-core panel_widths_clamp_on_load` and `pwsh scripts/test-core.ps1 -p peer-spec-core layout_and_reading_preferences`.

**Width priority.** The document keeps at least 560 px. When the window is narrower than the pinned columns need, the app takes room in a fixed order: the panel narrows to 300 px, then the navigator to 200 px, then the navigator unpins (it opens over the content on demand), then the panel floats. Widening the window reverses the order. This changes only what the window shows; the saved pin and width choices are unchanged, and while the panel floats only for lack of room its pin button is disabled.

**The list.** The panel lists the specification's global and anchored discussions of every file in one list, grouped **Needs you** (the core's NeedsInput group: a question waits for your answer, a run failed, or the editing queue is paused on a request), **Open** and, when **Status** is **Open and resolved**, **Resolved**. **Place** narrows the list to **All places**, **This document** or **Whole specification**. **Order** sorts each group by **Last activity** (the default, newest first) or **Document order**: specification-wide discussions first, then passages by document (in the document switcher's order) and line, with a passage that cannot be located after the located ones of its document; discussions at the same place keep newest activity first; it loads every page, so there is no **More discussions**, and shows the rows once they are all in. **New discussion…** at the top starts a specification-wide discussion; anchored ones start in the document (see Comment anywhere). A discussion appears once, in the first group that holds it. The core decides membership, order and paging (newest activity first, **More discussions** for the next page) and which discussions are unread; unread is a bolder title, not a badge. A row has at most two lines: the title with its age, then the agent's state in words or, when there is none, the newest message (an agent's starts with its name). The place is at the right: the requirement or file, **Whole spec**, **Private**, or that the passage is Unattached or its source unavailable. **Up** and **Down** move the selection and **Enter** or a click opens the thread.

Row status comes from the core's summaries and queue, never from timing. A mark at the start of the row shows it at a glance (a spinner while an agent works, a ring while a request waits, a dot when the discussion needs you), and a short, colored text label without a surrounding pill takes the place of the time: **Question**, **Approval**, **Review**, **Failed**, **Paused**, **Working** (a running request, which may answer or edit), **Answering** (an Ask, which only answers), **Queued**, **Queued · next** and **Queued · 3rd**. The label's tooltip gives the full wording ("Waiting for your approval", "Waits for an earlier request"). The newest message stays on the second line. Focused check: `npx vitest run src/features/discussions/rowAgentStatus.test.ts src/features/discussions/discussionRowStyles.test.ts` in `desktop/`.

**The thread.** Opening a row slides the thread in over the list, which stays mounted under it, so its scroll position and selection survive. **Back to list** (the arrow at the left of the thread's bar) or **Escape** returns to the list with the row focused. The panel's own controls sit at the right end of the list header and of the thread's bar, after a short divider and in the same order: **Pin**, **Expand** and, while the panel floats, **Close**. Expand (diagonal arrows pointing out; **Ctrl+Shift+Enter**) gives the discussion browser the document's area; it then reads **Collapse** (arrows pointing in) and returns the browser to the side panel. An expanded list is a wide, centered column. An expanded thread, with or without messages, keeps the reading width chosen in Settings, so the composer of a new discussion has the same width and edge as the one under a posted thread (`node scripts/e2e/run.mjs discussion-composer-width`). With a thread open, the expanded browser shows the list as a column beside the thread (the list header keeps the title, **New discussion** and the menu; the thread's bar keeps the panel controls), so there is no Back there and another discussion opens with one click. Escape in the expanded thread returns to the wide list, including when focus is inside the transcript or outside the panel, and Escape on the expanded list keeps that view open. An open menu, Find or dialog handles Escape first. The chat header exposes a separate **Show in document** icon for attached passages. It brings that document and passage into view while retaining the chat in the side panel; unavailable or unattached passages have no jump action. Replies and selections remain saved through navigation. Agent replies are headed **Agent** (or **‹Name›'s agent**) with the model; the time shows on hover or focus, and the provider is named only in Settings. Selecting a discussion anchored in another file switches the document tab and scrolls to the passage; its thread starts with the quoted passage, its location and **Show in document**. An agent's reply streams into the thread where it is and never switches the open thread or takes the focus. A discussion is read once its newest message has been in view, in a focused window, for about a second; selecting it or moving through the list does not read it. A thread scrolled to its end stays at its end when a message arrives or the composer under it grows, so a long discussion opened and left at its end is read (`frame-focus` scenario). A message from another day shows its date, and the tooltip has the full date and time. **Ctrl+F** with focus in the thread finds across all its messages. The thread's actions are **Rename**, **Edit comment** (only your last comment, and only until an agent has received it), **Copy complete discussion as Markdown**, **Open in window**, **Resolve** or **Reopen**, and **Delete**, which first shows how many messages and drafts go and how much history stays. A discussion that is Unattached or has an unavailable source shows why and offers **Reattach**: the document then lets you choose the block that becomes the new attachment, and the original passage stays as evidence.

**The panel's ⋯ menu** (**This specification**), under the header "Agent for this specification", holds the specification's agent mode as three choices with a second line each: **Separate sessions** (the default), **Separate sessions, edits in order** and **One session**. The checked one says "App default" when it follows Settings and "After current work" when a change waits for running work. The menu also holds **Resolve all…**, which names the number of open discussions, including unloaded pages, before it resolves them together, and **Edit history…** (see [editing coordination](agent-and-proposals.md#editing-coordination-in-the-desktop-app)). **Auto-accept edits** is a switch row for this specification: its second line says "App default: on/off" while it follows Settings › Agent › Edits, or "Overrides the app default"; **Use app default** then returns to following it. The core keeps the choice beside the specification's editing options, without pinning them: the mode and conflict handling keep following the app defaults. It resolves the choice when an edit request is admitted; a discussion's own composer choice still wins. With it on, some changes are still held for review (see [Change cards](#change-cards)). Focused check: `pwsh scripts/test-core.ps1 -p peer-spec-core specification_auto_accept`.

**File citations.** Clicking `src/app.rs:42` in a message resolves the file against that discussion's specification or project repository. Repository text files open externally; executable and launcher files are only revealed. macOS uses the saved external application: IntelliJ receives the verified line and reuses an already-open containing project when available, otherwise opens the file in LightEdit. With no saved application, the system association applies. Windows and Linux keep their system association. Specification citations open the checked document in the main reader; source-line navigation is not yet wired in the desktop app. Missing files, invalid lines, symlinks and paths outside the owning repository show a refusal. Rendering and hovering never open a file. Focused checks: `./scripts/test-core.sh -p peer-spec-core --test references`, `./scripts/test-core.sh -p peer-spec-core renderer_protocol`, `./scripts/test-core.sh -p peer-spec-desktop external_launch`, and `npx vitest run src/features/reader/tauriCitations.test.ts src/features/reader/ContentSurface.test.ts src/ipc/references.test.ts` in `desktop/`.

**Open in window.** The thread's header has an **Open in window** button. It opens the discussion in its own window (680x700, titled with the discussion's title, with the system title bar); opening the same discussion again brings its window forward. The window shows the thread over its whole height: Rename, Edit comment, Copy, Resolve or Reopen, Delete, the source evidence, and its own find bar (**Ctrl+F**, **Ctrl+G**, **Ctrl+Shift+G**; Cmd on macOS), zoom and reading position. It follows the discussion: a rename changes its title, and it closes when the discussion is deleted, when its project is closed (for a project discussion, the project that owns it; an unsent reply stays saved as its draft), or with **Ctrl+W** (Cmd+W). Show in document, Reattach and links to other documents belong to the main window. Closing the main window quits the application and closes every discussion window.

**Comment anywhere.** The gutter "+" is gone. Commenting uses a **pointer mode** chosen with the document bar's control (a comment icon and two key caps, **C** for Chat and **A** for Your agent, blue while a mode is active; no mode names are shown) or with the same keys in the document:

- With nothing selected, **C** or **A** enters Chat or Your agent pointer mode; the active key again or **Escape** leaves it. The control's buttons do the same. There is no Edit key: the agent decides whether a message asks or instructs. The control is disabled, with the reason in its tooltip, when no Markdown document is open in Read or when a viewer of a shared specification cannot comment.
- In pointer mode the pointer targets a word (over a word, text cursor), the smallest element (over empty space inside a paragraph, list item, heading, table cell or code block, a small "+") or, by dragging, a selection. A diagram is targeted whole (normal pointer). One highlight box glides between targets in 110 ms and only fades under Reduce Motion.
- With text selected outside pointer mode, a small bar over the selection offers **Chat** (C) and **Your agent** (A), and **Reference in message** (see `#` references).
- Choosing a target opens a floating composer at it with To set by the mode (C: Chat, A: Your agent) and the usual send button; **Alt+1** switches To between Chat and Your agent inside any composer, and the To chip's menu offers the rest. The target is anchored through the core's rendered-selection resolution as a passage range (or a whole diagram), and anchor storage is unchanged.
- The floating composer and selection controls cover the discussion connector wherever they overlap;
  the connector stays visible on the surrounding document. After rebuilding, open an anchored
  discussion with the connector enabled, then open a floating composer across its path. Check that
  the quote, input and controls remain unobstructed, including after scrolling.
  Focused regression: `npx vitest run src/features/discussions/DiscussionTether.test.ts src/features/reader/ContentSurface.test.ts`
  from `desktop/`.
- An anchored discussion shows in the text as its starter's pin at the end of the passage: the initials of the person who started it in a shared or joined specification (a peer's discussion always), otherwise a discussion glyph, with a quiet tint and underline on the passage and a stronger tint while its thread is open. The pin is a button named after its discussion; selecting it shows the thread in the panel. Pins are marked by state: needs you, changes to review, open, or an unposted draft.

**Composer (desktop).** Every thread has a composer under its transcript, in the panel and in the detached window; a target chosen in the document opens a floating one. A discussion with no message yet is an unposted discussion: it shows first in the list as a draft, and its first message makes it a discussion. Text is saved once typing pauses for 1 s (each keystroke restarts the wait) through the core's `save_draft` and returns after navigation and after a restart; clearing the text and leaving forgets an unposted draft. The input and its control row share one rounded frame that takes the focus ring, with Send as a small round button at the end of the row. The input grows from three to fifteen lines and then scrolls; **Enter** sends, **Shift+Enter** adds a line, and neither Enter nor Escape acts while an input method is composing. The **To** chip chooses who the next message goes to (see [Desktop message box](#desktop-message-box)). Whether Send is possible, and why not, is the core's answer (`composer_state`): the reason shows as a notice beside the draft (the agent not set up, unavailable, no model, a model it no longer advertises, an unsupported effort, a pending editing-mode change) and holds back a message to your agent only; a message to Chat always posts. Choosing a model needs the provider's model list, which starts only when you press **Choose model** or **Refresh models**. Choosing a model keeps the model menu open so you can choose its reasoning level; choosing a level closes it, and Escape or an outside press dismisses it. Home and project start composers use the same menu. The approval mode of the model's provider is its own icon button beside the model chip (see [Approvals](agent-and-proposals.md#approvals)); the model menu holds only the models, Reasoning and Refresh models. The model and **Reasoning** pop-ups save this discussion's own choice without changing the Settings defaults, and offer only the models and levels shown in Settings › Models; a picker with one choice is plain text such as "astra · low". The menu keeps one width and height whichever model is selected (it reserves the room of every level set among the models it offers, within the window, never a fixed width): **Reasoning** is always shown, a model with one level shows it as the only, selected level (read-only, not unavailable), and a saved level the model does not offer is replaced by the model's default, which the chip shows and the core runs. When models of two or more providers are shown, each group has a small provider heading (Codex, Claude Code); with one provider the menu is a plain list under **Model**. Focused check: `node scripts/e2e/run.mjs model-menu-frame`. **Refine prompt** is a quiet button over the bottom corner of the input, shown only while the input has text and is hovered or holds the focus (Tab reaches it); it rewrites the draft with your global refinement instructions in a fresh provider thread, with a cancel while it runs and **Undo refinement** until you edit. Typing `$` after whitespace offers the specification's skills at the caret (**Up** and **Down** move, **Enter** or **Tab** chooses, **Escape** hides the list); a chosen skill is a compact `$name` saved as the core's pinned Markdown link and checked again when you send. Typing `@agent` sets To to your own agent, and `@` also lists other people's agents (see Desktop message box). Where the core refuses agent runs (not set up, an untrusted project, a containment property that failed its probe) its typed reason shows and a message to Chat still posts. A send that fails with an unknown outcome is settled by the core's receipt before anything is sent again.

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
show the model. A message sent to an agent says so at the end of its name line, worded for the reader
and never with an icon: **to your agent** when the agent is yours, **to ‹Name›'s agent** when it is
someone else's, so the same message reads "to your agent" on its owner's screen and "to Jana's agent"
on everyone else's. In a shared discussion an agent's answer also says whom it replies to, **Replying
to ‹name›** (**Replying to you** on the screen of the person it answers). The core records that with
the answer and shares it, so every reader sees the answer under the same question. These names, avatars, colours and reply labels remain when sharing ends if saved messages include another person. A discussion that has only your own messages and agent replies shows no redundant reply line. While a message is hovered or focused, a small row directly below it (under your
bubble at the right, under others' at the left) shows how long ago it was written ("5 minutes ago",
the exact local date and time in its tooltip) and **Copy**, which copies the message's text as its
author wrote it, with tags as their names. The row touches its message, so the pointer can move onto
it without the row disappearing, and it sits in the space between messages without covering another
message or a card below it. Every code block, in messages and documents, shows **Copy** in its upper
right while it is hovered or focused; once the clipboard holds the text, the copy glyph turns into a
check for a moment, without words.

On macOS, Copy writes plain Unicode text through the native pasteboard, so code blocks and messages
can still be copied after their text is loaded asynchronously. It preserves whitespace and does not
interpret code as rich text. Clipboard failures remain visible. This also applies to discussion
exports, run instructions, invite links and code-version menu entries. Validate with
`./scripts/test-core.sh -p peer-spec-desktop --lib clipboard` and, from `desktop/`,
`npx vitest run src/ipc/clipboard.test.ts src/features/reader/ContentSurface.test.ts src/features/agent/RunInput.test.ts src/features/collaboration/CollaborationControls.test.ts`.

As soon as the core admits your agent's turn, **Cooking…** sits below **Agent**, aligned to the left.
"Cooking…" shimmers slowly (still with Reduce Motion). The clock starts with the first reported work
step; no start time is invented while preparing. Once steps arrive, **Cooking… 0:42 ›** opens the
reported reasoning and tool activity (click, Enter or Space). They start folded and keep your choice
as updates arrive. Short progress messages appear directly in the chat, outside the disclosure.
Active work updates keep the existing transcript, clock, reading position and change-card controls
in place; a closed disclosure retains the latest steps without rebuilding its hidden list.
When the turn ends its duration joins the
name line's metadata on the right, **Sonnet 5.5 · Low · 1m 12s ›**; clicking that opens the same steps above the answer.
A turn you stop is a regular ending, not a failure: its line becomes a muted **Stopped after 41s** (just **Stopped** when no duration was reported) under the agent's name, opening the steps when it reported any, with no red, icon or error. It stays until the next turn replaces it (`node scripts/e2e/run.mjs stop-turn`).
If the turn ends with an error, the same line turns into **Failed** (or **Interrupted**) in red,
without an icon, and opens by itself: its last row is the error in red with **Retry**, **Open settings** and
**Dismiss** under it (Retry is left to a queued request's own receipt; Dismiss only where the core allows it).
The composer then shows no failure or model caption of its own. Dismiss removes the failed line and the
discussion no longer needs you; Retry runs the turn's action again, and its new turn replaces the line. A turn the agent's context refuses (the session could not be resumed, the repository or permission settings changed, or its containment policy version is not run by this build; the run carries the core's typed `context_refused` mark) offers **Start new session** in place of Retry, since a retry would be refused again; its tooltip reads "Starts a new agent session for this discussion. It reads the whole discussion again." It ends the discussion's agent context (`reset_agent_context`), dismisses the failed line and leaves every message and run; the next turn reads the whole discussion again. A Peer Spec update that only rewords the instructions refuses nothing (see [What agents are told](agent-and-proposals.md#what-agents-are-told)). Validate with `node scripts/e2e/run.mjs context-refusal`.
Hovering or focusing an unposted own or peer turn does not treat it as a posted message with a timestamp.
Another person's answer has no steps. The thread bar lists
everyone who has written: people connected now first (with a dot), then the others (greyed), then you. A thread with saved messages from another person keeps its participant avatars after sharing ends; live presence and checkout controls remain limited to current sharing. A genuinely solo thread has no participant row or person colours.

Validation: from `desktop/`, `npx vitest run src/features/discussions src/features/reader/ContentSurface.test.ts src/features/reader/sharedRenderer.test.ts src/features/reader/workToggle.test.ts src/features/discussions/useTranscriptWork.test.ts src/features/agent/AgentRunArea.test.ts`; the copy messages: `./scripts/test-core.sh -p peer-spec-core renderer_protocol`.

## Desktop message box

One **To** chip decides who the next message goes to. There is no Comment, Ask or Edit control, no agent tag and no "@ Agent" button, and nothing else decides whether an agent runs. The chip is a compact text button with a menu headed **Send to**: **Chat** (named **Note** while only you read the discussion), **Your agent** and, in a shared discussion, every other person's agent ("Anna's agent"). Another person's agent is always listed; while it cannot be reached it is greyed out with the reason ("Anna is offline", "Anna has not brought an agent here yet"), and a message to it is refused with that reason. Agent chips use their owner's colour only in shared discussions. In a discussion only you read, Your agent is neutral like the agent's messages; Chat/Note is always neutral. Agents are named in text, never with an avatar. While To is an agent, **Answer only** (the menu form of `/ask`) is a checkbox under the list, and the chip then reads "· answer only". A project discussion always goes to your agent, so its chip offers nothing else; the start composers of Home and project pages have no chip.

The agent decides whether a message asks or instructs. A clear instruction goes straight to a change card; a question gets an answer, which may offer the change as a suggested reply (see **Suggested replies**). No tag or mode decides this: `/ask` is the one way to say "answer only, never change".

New shared discussions put the visibility and recipient selectors beside each other at the same compact
size. The visibility selector shows **Everyone** or **Only me**, with **Chat visibility** on hover and
as its accessible name. Long recipient names and the answer-only suffix truncate within the selector;
the full recipient and answer-only state remain in its accessible name and menu.
Validate with `npx vitest run src/features/composer/ComposerChoices.test.ts` from `desktop/`.

**Where To starts and how it stays.** A discussion only you read starts on Your agent. A shared one starts on Chat, or on Your agent when it was started from the document with the A key. The choice is saved with the draft and the discussion and stays through navigation and restart; sending never changes it. A saved value that is missing or no longer valid is refused with an error, not replaced by a default. When the composer is empty and the other person's agent saved as To cannot be reached (its owner offline, the agent not brought in), as when the discussion opens, To moves to Your agent; a written message keeps To and is refused with the reason. A short line beside the composer says why ("Anna is offline · switched to your agent") until your next action. The To choice stays on Your agent when someone else writes; the empty message field suggests `/chat` to reply without an agent.

**Commands and keys.** Typing `/` at the start of a message lists `/ask` (answer only, never change; it sends to your agent when To was Chat), `/chat` and `/agent` (set To), and `/compact`, which compacts your agent's context when sent on its own and posts nothing (see [Compact now](agent-and-proposals.md#compact-now-compact)); `/edit` no longer exists. An addressing command leaves the text. Typing `@` lists **Your agent** and other people's agents (they set To and leave the text) and the people who have written in a shared discussion (they insert a mention, which notifies and runs nothing); typing `@agent` and a space sets To to your agent. **Up** and **Down** move, **Enter** or **Tab** chooses and **Escape** closes the list and keeps the typed text. **Alt+1** switches between Chat and Your agent in any composer (not in a project discussion). In the document, **C** and **A** open a composer to Chat and to Your agent (see Comment anywhere).

**Placeholders.** The message box starts three lines tall and grows to fifteen. Its empty field gives guidance for the current recipient and activity: while the agent works, Enter (Return on macOS) queues a follow-up and Ctrl+Enter (⌘Return on macOS) steers it now. If the provider cannot take steering, or the turn is stopping, the field explains queuing instead. When another person wrote the latest human message in a shared discussion and To is Your agent, it says “Use /chat to reply directly without the agent”. Other states explain `/ask` for an answer only, `/agent` to allow changes or return to your agent, and Enter to continue. There is no separate switch offer or hint row.

**Play.** With To on Your agent and an empty field, Send becomes a Play button, **Continue conversation**: your agent responds to what was written since its last turn and nothing is posted. It is not offered before anyone has written, or where the composer hands its work to the specification's One session worker.

Send is an icon button (an arrow, named **Send**); its tooltip says what the message does for the chosen recipient.

Validation: from `desktop/`, `npx vitest run src/features/composer src/features/reader`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- conversations::preferences agent::composer`. On screen, after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs composer-recipient composer-play comment-anywhere` (run on Windows 2026-10-16: pass).

## Composer attachments (desktop)

Three ways add files to the message being written, and all end in the same path: **paste** (a screenshot or copied files; pasted text stays text), **drop** onto the composer box and the **paperclip** (**Attach files**, just before Send), which opens the system file dialog for several files. A pasted screenshot is named `image.png`, `image-1.png`, …; dropped and chosen files keep their names. While files are dragged over the window the box draws a quiet dashed border; over the box itself it draws the accent drop state (**Drop to attach**). An image longer than 2576 px on a side is shrunk before it is stored (PNG stays PNG; JPEG and WebP are re-encoded at high quality); the core still validates every limit (an image up to 3.75 MB, so its base64 fits Claude's 5 MB image limit, a file up to 20 MB, at most 10 attachments and 32 MB per message) and the composer says which file was refused and why, in the usual dismissable notice.

The attachments sit in a tray inside the box above the text: 48 px picture tiles and same-height file cards (glyph, name, kind and size), in a row that wraps to further rows when the panel is narrow and never scrolls sideways. A tile that is still being stored shows the chosen file with a quiet busy state; Send waits for it. The remove control (a round cross on the tile's top-right corner) shows on hover and focus; **Delete** or **Backspace** on a focused tile removes it too. Attachments belong to the draft, so they come back with it after navigation and restart, and adding or removing one never conflicts with text being saved. A message of only attachments can be sent.

When the selected model cannot read images, image tiles carry a small warning and Send is disabled with the tooltip "‹model› can't read images" (an unknown answer does not block); non-image files still work, because the agent opens them by path. The paperclip is disabled with a tooltip when the model takes no attachments at all, and in a discussion shared with you as a guest (paste and drop then show the standard notice). While a turn runs, **Steer now** is disabled for a draft or follow-up with attachments (they go with the next turn); a queued follow-up shows how many files it carries.

Validation: from `desktop/`, `npx vitest run src/features/composer`. On screen, after `pwsh scripts/run-desktop.ps1 -BuildOnly -SkipFrontend`, `node scripts/e2e/run.mjs composer-attachments composer-attachments-send` (screenshots in `.build/e2e/`; needs `fake-codex.exe`).

## Instructions sent

Each of your agent's messages offers an **Instructions sent** document icon beside **Copy message** in its hover row (also revealed by keyboard focus). It opens a read-only sheet for that exact turn; another person's agent has no local input to inspect. The composer has no persistent instructions control or run info button.

**What is sent and when** explains session setup, every-turn input, repository instructions (full on the first turn, when changed and after a compaction, otherwise a reference), the paths, web access, selected passage and review-comments note (stated when new or changed, not repeated), and context included as needed. Stable instructions are supplied when the agent's session starts; after a Peer Spec update changes them, the next turn sends the new text once (SPEC-026 D4). Folded sections show the recorded **Instructions** (on the turn that sent them, labelled "Instructions (updated this turn)" when a Peer Spec update changed them, in which case the duplicate `peerspec_instructions` entry is not listed; a later turn reads "Instructions — Unchanged since an earlier turn"), **Prompt**, the context entries that turn sent and, for a reconciliation, **Output format**, each with its size. Untrusted entries are read only when opened; **Copy** reads any unopened entries and copies the complete recorded input. A missing record and a failed read are explicit. Reading the sheet starts no agent. Settings shows no copy of the instructions.

Focused validation from `desktop/`: `npx vitest run src/features/composer/composerAdvice.test.ts src/features/composer/composerHeight.test.ts src/features/agent/RunInput.test.ts src/features/agent/AgentRunArea.test.ts src/features/discussions/transcriptMarkup.test.ts src/features/reader/sharedRenderer.test.ts src/features/reader/ContentSurface.test.ts`. The renderer contract: `CARGO_BIN="$(command -v cargo)" ./scripts/test-core.sh -p peer-spec-core renderer_protocol --lib`.

Validation: from `desktop/`, `npx vitest run src/features/agent src/features/settings`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent:: wire::`; on screen `node scripts/e2e/run.mjs agent-instructions` (run on Windows 2026-10-16: pass).

## Talking to another person's agent

In a shared discussion, another person's agent is chosen with the **To** chip. It is listed as
"‹Name›'s agent" once its owner has brought it in (the owner sent at least one message there to
their own agent); before that, and while the owner is offline, the entry is listed but unavailable,
with the reason in its tooltip. Sending a message to it runs nothing on your computer. The message
reads **to ‹Name›'s agent** on your screen and everyone else's, and **to your agent** on its owner's.

**Where a request stands.** Only the owner decides on a card; everyone else reads one quiet line
inside the question's own bubble, like a steered message:

- The owner sees a decision card under the question, styled like a suggestion's change card:
  "‹Name› asks your agent", then a split **Approve** and **Decline**. The menu of the Approve arrow
  has **Always allow ‹Name›**, which approves this request and lets ‹Name› talk to your agent
  without asking from now on (the per-person setting below).
- Everyone else reads "Waiting for ‹Owner› to approve". Once approved it reads "‹Owner› approved",
  with "on ‹branch› @‹commit›" when the owner's checkout differs from yours, while the transcript
  shows "‹Owner›'s agent · Cooking · 0:12" where the answer will appear (the owner's own turn
  time); that line leaves when the answer arrives ("Replying to you"). A declined request reads
  "‹Owner› declined" ("You declined" for the owner); an approved run that failed or was stopped
  reads "‹Owner›'s agent didn't finish", which the owner's core records with the run and tells the
  others.
- On the owner's own screen an approved request has no line: the agent's own "Cooking…" line, or
  its error, takes over.

On the owner's computer, **Let others talk to my agent** decides what happens:

- **Ask me each time** (the default): the decision card offers Approve and Decline, and the request
  counts in the owner's attention badge and the discussion's "Agent request" mark. Nothing runs
  until the owner approves.
- **Without asking**: the owner's agent starts on the message when it arrives, with the owner's
  model choice for that discussion. If the agent cannot start (for example, no model is set up),
  the request waits with Approve and Decline as with "Ask me each time" and is not started
  automatically again, also not after a restart; Approve starts it once the cause is fixed.

**What your agent reads.** Your agent reads your own messages, every agent answer, the messages of
the people allowed to talk to it without asking (the device's policy, or the person's own setting
below) and the messages of the person whose request it is answering; each turn delivers the ones it has not received yet, other people's agents' answers included (marked untrusted) and never its own. It does not read anyone
else's messages in the discussion, so **Always allow ‹Name›** also lets your agent read ‹Name›'s
messages; the menu entry says so.

While the owner's agent is cooking in that discussion, an approved request, or one that runs without
asking, waits as a follow-up ("From ‹Name›: …") and runs after the current turn; it never steers by
itself. While it cooks, the owner gets **Steer my agent** under the transcript for another person's
later message, which sends the message, attributed to its author, into the running turn with Steer
now. When the turn takes no messages, the message is added to the follow-ups instead and the owner
is told why. Once a message steered the turn, its author sees "‹Owner› steered their agent with
your message".

The owner can set **Let others talk to my agent** for one person in that person's card, opened from
their avatar in the discussion's participants ("Talk to my agent without asking"); **Always allow**
sets the same choice.

An Edit asked by someone else produces a suggestion on the owner's computer that needs the normal
review. The owner's choices and whether the agent answered travel to the other people of the share
(see [Collaboration](collaboration.md#sharing-and-joining)). A request outcome of "Didn't finish" and
an answer's "Replying to" line are kept in the schema 33 store, which older builds cannot open.

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent::requests conversations::agent_requests agent::capture`;
from `desktop/`, `npx vitest run src/features/composer src/features/discussions`. On screen, after
`pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs people-agent-requests` (needs two
apps on one computer).

## Change cards

An agent's change appears in the discussion as one change card under its answer. The header names the change ("Changed requirements.md", "Changed 3 files"), its state when it has one (Accepted, Rejected, Reverted, or why it is held) and the total "+n −m". A change to one file shows that file's lines directly under the header, with its label ("New file", "Deleted file", a rename) beside the title when the whole file changed. A change to several files lists every file as a row with its path, that label and its own "+n −m"; a click on the row opens that file's lines directly under it. The lines sit in a box of bounded height that scrolls by itself, so a large change is never cut to its first lines. One action row follows: **Accept**, **Reject**, **Refresh** (only while the core says the preview is no longer current) and **Open in review**; an accepted change offers **Revert** instead. Decisions go through the normal review and the core checks them again. Viewers and commenters of a joined specification see the card without Accept or Reject.

**Folding.** A card that waits for a decision never folds. An accepted change folds to one line (title, state and "+n −m") once someone has written after it; a click opens it again and your choice stays. A rejected change is a one-line record.

**Held changes.** With auto-accept on, two kinds of change wait for a decision, with the reason in the card's header: **Held: deletes a file** (a file is deleted or renamed) and **Held: large change** (at least a quarter of a document's lines, and at least ten lines, changed, or a comparison too large to tell). Design edits follow these same rules. Older changes already held as **Held: design document** keep their recorded reason and remain for review. The first rule that applies wins. A change from a run that did not use auto-accept is simply pending and says nothing of being held. See [Auto-accept and held changes](agent-and-proposals.md#auto-accept-and-held-changes).

**In the document.** The document shows nothing of a pending change. **Open in review** opens the review page of the change (Changes, Before, After, Current, and an **In document** button beside them). **In document** opens the first changed file at the change and starts a review: the review bar (with **Done**), the changes in the text and the overview marks appear, and J, K, A and R act on the focused change. **Done**, or deciding the last pending change, ends the review and the document shows nothing of changes again.

Validation: from `desktop/`, `npx vitest run src/features/review src/features/discussions`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- review::held review::presentation`. On screen, after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs review review-added-deleted change-card-refresh change-card-folding change-card-held` (run on Windows 2026-10-16: pass).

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
beside Chat and Your agent. The chip goes at the end of the message box of the discussion open in
the Discussions panel. It shows the passage's first words ("#retries stop on a hard…"), and hovering
it shows the whole passage. Without an open discussion the item is unavailable; its tooltip says to
open one. **Chat** and **Your agent** in that bar still start an inline discussion of the selection. The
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

Focused desktop navigation regressions: in `desktop/`, run `npm test -- src/features/discussions/DiscussionsPanel.test.ts src/features/reader/ContentSurface.test.ts src/features/reader/tauriKeyboard.test.ts src/features/composer/ComposerOptions.test.ts` for expanded-thread return, the list beside an expanded thread, the pin/expand/close controls and model-menu choice/dismissal. Real-window check: `node scripts/e2e/run.mjs discussions-panel`.


## Desktop passage navigation and code blocks

Click the quoted passage above a discussion to reveal it in the document; the thread header no
longer repeats a Show in document button. Clicking an anchored passage or its pin opens its
thread. When multiple discussions share the passage, a menu lists their titles; Up/Down, Home/End,
Enter, and Escape select or dismiss it. A whole code-block comment highlights the code block as
one element, while a comment on part of its code keeps a text passage highlight. Selecting all the
code before Chat or Your agent uses the same whole-block target without changing stored anchors.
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
src/features/review/transcriptSlots.test.ts src/features/reader/ContentSurface.test.ts
src/features/review/SuggestionCard.test.ts`. Check transcript placement and the complete review
dialog in the rebuilt app as well.

## Attachments in the transcript and their preview (desktop)

A message's attachments sit above its bubble, aligned with it (your own on the right). Images are
one picture up to 240 x 180 at its own aspect, or a two-column grid of 132 x 96 tiles: at most four,
and when there are more images the fourth tile is dimmed with "+N" (the number of images from that
tile on) and opens the preview at that image. Files are chips (glyph, name, size) under the images;
more than four collapse behind "+N files", which opens in place. Space for an image is reserved from
its recorded size, so nothing jumps while it loads. A tile whose bytes could not be loaded (for
example a shared discussion's host is offline) shows a neutral placeholder with the file name and a
tooltip, never a broken-image icon; drawing the transcript again tries it again. Agent messages show
their attachments the same way.

Clicking or pressing Enter on an image opens the preview, a native modal dialog over the whole window
(outside the sandboxed transcript frame): the image fitted to the window, previous and next buttons
and the arrow keys, a filmstrip of all the message's images, the name, pixel size and file size,
Copy image (a PNG on the clipboard), Open in default app and Close or Escape; the focus returns to
the transcript. A file chip opens the file in its default application (the host names the copy
after the attachment, and the core's executable and launcher list makes a program or script be shown
in the file manager instead of started). The frame posts `openAttachment` with the image's digest
(the `data-ps-attachment` value); `DiscussionThread` decides between the preview and the
application. Focused check, on screen with the real window (it sends messages
with attachments through the core and records the opener instead of starting an application):
`node scripts/e2e/run.mjs transcript-attachments`.
