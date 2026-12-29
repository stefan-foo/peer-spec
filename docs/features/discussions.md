# Discussions

Global and inline discussions, composers, drafts, transcripts and notifications. Discussions live in the Discussions panel of the desktop app.

## Inline anchor relocation

Inline discussions retain their location across atomic saves, accepted proposals, and edits around unchanged passages. Rust uses retained source revisions, exact quotes/context, and bounded diff mapping to relocate them. Edited passages and diagrams now follow a unique replacement block between unchanged Markdown landmarks, with character-level mapping for passage selections. Ambiguous duplicates, competing replacements and deleted selections remain unattached with their original evidence; reopening existing discussions recomputes their attachment without a data migration.

## File citations in messages

A Markdown link to a whole file, such as `[Design](design.md)`, keeps its label and opens the file at the beginning. Plain words like “Design” stay plain text. The usual file access checks apply when you click the link. Verify with `pwsh scripts/test-core.ps1 -p peer-spec-core --lib whole_file_message_links` and, in the built desktop app, `node scripts/e2e/run.mjs context-refusal`.

File citations such as `payload-contract.md:723` and `tasks.md:87` in formatted messages are clickable. Specification documents open at the cited line: in Read the cited passage is shown a third of the way down the reader and briefly highlighted (a blank line shows the passage next to it), in Source the line itself; repository code opens in the application selected from the reader's Open menu. VS Code and IntelliJ receive the line number; other applications open the file. Missing or ambiguous references report an error and require a qualified path. Citations resolve current saved content, not historical agent evidence.

## Global discussion titles

Global discussion titles are optional. The first posted message supplies a short provisional title; an available Codex thread name replaces it. While the title is still the provisional one, the agent's first reply can set it: the turn context offers the optional `set_reply_metadata` tool for a concise title, which the core adopts when the final answer is posted (Codex's own thread name takes the same path; whichever arrives first wins). A title the person set, with **Rename**, is never replaced by a later reply. Focused validation: `node scripts/e2e/run.mjs discussion-title`. Explicit Rename remains authoritative.

## Suggested replies (desktop)

An agent may use the optional `set_reply_metadata` tool to supply up to three short replies the person is likely to send next (for example "Yes, make this change" after it offers to do something). Answers and streaming previews are ordinary text; the app does not parse or remove metadata comments. The core validates and freezes the typed hints before publication and stores replies with the message. Existing historical replies are unchanged. While that answer is the discussion's latest message, its owner sees the first reply as placeholder text in the empty composer addressed to their own agent. No reply buttons appear under the answer. **Tab** copies the suggestion into the editable draft and keeps focus there; it does not send. **Enter** then sends normally, using the composer's current model and reasoning level. Existing draft text is preserved, and Shift+Tab keeps normal focus navigation. A new message or a running turn removes the suggestion; other people's replies and composers addressed to Chat or another agent do not offer it. Focused validation: `npx vitest run src/features/composer/SkillInput.test.ts src/features/discussions/transcriptMarkup.test.ts` in `desktop/`; on Windows, `node scripts/e2e/run.mjs suggested-replies`.

## Options in answers (desktop)

An agent can offer a choice as cards (SPEC-034 D10). It writes one fenced block of the language `peer-spec-options` in its answer, holding JSON; only `options` and each `title` are required:

```peer-spec-options
{"question": "Which send button?", "multiple": false, "options": [
  {"title": "Solid", "description": "Filled with the accent colour.", "preview": "<button>Send</button>"},
  {"title": "Outline"}]}
```

The transcript shows the question, if any, and 2 to 4 quiet cards: a title, an optional line of text and an optional preview, a small piece of HTML and CSS shown in a frame with `sandbox=""` (no scripts, forms or navigation, no network, an opaque origin; the preview takes no pointer or focus). On your own agent's latest answer the cards are controls: a card sends **Option 2 — Outline** at once as your next message, followed by the option’s preview HTML in a fenced `html` block when it has one; with `"multiple": true` cards toggle and **Send** sends the chosen ones as a list. **Something else…** moves the focus to the composer. After a choice the cards stay, read-only, with the chosen ones marked; older answers, other people's agents' answers and a running turn's preview show the cards without controls. One choice per answer: the core checks again that the answer is still the latest (`send_option_choice`) and records the choice with its receipt. For a larger set the agent writes an HTML page into the specification and the block is `{"page": "proposals/buttons.html"}` (optional `title`, `description`, `question`); the card opens the page in the design view once it is in the specification. Arrow keys move between cards; Enter or Space chooses. In a design discussion the previews show in the design’s context (see [Designs](design.md#options-in-a-design-discussion)). A block that breaks the format (more than 4 options, a page outside the specification, unknown fields, a second block) stays a visible code block whose tooltip says why. Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core options_block`, `pwsh scripts/test-core.ps1 -p peer-spec-core an_option_choice_is_sent_once`, `pwsh scripts/test-core.ps1 -p peer-spec-core renderer_protocol`; on Windows, `node scripts/e2e/run.mjs options`.

## Streaming answers

Discussion answers now appear progressively in the live response area while Codex works. The answer text is shown as it arrives (the desktop app renders it as Markdown, see [the agent's work](agent-and-proposals.md#durable-agent-status-in-the-desktop-app)); a completed answer and the changes the agent made in its copy still pass the existing publication checks.

## Project discussions

A discussion can belong to a project instead of a specification (SPEC-014 REQ-079). The core drafts, posts, replies to, corrects, renames, resolves, marks read, exports (naming the project) and deletes project discussions, and hides them while their project is removed; Ask turns run from the repository root (see [project discussion turns](agent-and-proposals.md)), Agent mode proposes a new specification for review (see [creation proposals](agent-and-proposals.md#creation-proposals-from-project-discussions-core-and-host)). Once created through the core, a project discussion appears in Home's **Waiting for you** and in Agent Status like any other (same groups, counts, Resolved filter and group notices); its row names the project where a specification's name would be, and the project filter of the inbox returns its project discussions with its specifications' discussions. It leaves the inbox when its project is removed and returns when the same folder is added again. In the desktop app a project discussion starts from Home's start composer or a project's page and opens on that project's page (see **Home and project pages** below). Validate with `pwsh scripts/test-core.ps1 -p peer-spec-core --test conversations project_discussions`, `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- conversations::inbox agent::project_run_tests` and `pwsh scripts/test-core.ps1 -p peer-spec-core storage::tests`.

## Discussions in the desktop app

The desktop app (`desktop/`) keeps discussions beside the document: the navigator is on the left, the document in the middle and the **Discussions panel** on the right. There is no Document | Discussions switch, no card under a block and no discussion column in the document's margin; SPEC-015 retired them. Every thread has one home, the panel, and **Expand** gives the open thread the document's area.

**Opening and pinning.** The **Discussions** button at the end of the title bar (a right-panel icon, filled while the panel is open, with a small amber count of discussions that need you) and **Ctrl+Shift+D** show and hide the panel. The panel has no pin: it takes layout width beside the document while the window is wide enough, and otherwise floats over the document's right side, with a **Close** button and Escape to dismiss it. Drag its divider to give discussions up to 1600 px while the document has room. Double-click the divider or focus it and press Enter to restore the saved width to 360 px. A narrow window shows as much of that width as fits. Whether the panel is open and how wide are saved in the core's presentation preferences and survive restart. Wider saved widths load at the new maximum; widths below 300 px remain invalid. The navigator has its own width range (see [Projects and catalog](projects-and-catalog.md#navigator-desktop)). Focused core validation: `pwsh scripts/test-core.ps1 -p peer-spec-core panel_widths_clamp_on_load` and `pwsh scripts/test-core.ps1 -p peer-spec-core layout_and_reading_preferences`.

**Width priority.** The document keeps at least 560 px. When the window is narrower than the columns beside the document need, the app takes room in a fixed order: the panel narrows to 300 px, then the navigator to 200 px, then the navigator opens over the content on demand instead, then the panel floats. Widening the window reverses the order. This changes only what the window shows; the saved width choices are unchanged.

**The list.** The panel lists the specification's global and anchored discussions of every file in one list, grouped **Needs you** (the core's NeedsInput group: a question waits for your answer, a run failed, or the editing queue is paused on a request), **Open** and, when **Status** is **Open and archived**, **Archived** (the core calls these discussions resolved). To archive a discussion without opening it, point at its row and press the **Archive** button that takes the place of its time or status; an archived row offers **Unarchive** the same way. **Place** narrows the list to **All places**, **This document** or **Whole specification**. One **Filter** menu beside **New discussion…** holds the three choices (**Show**: Open or Open and archived; **Place**; **Order**), stays open while you set several, and reads **Filter · N** while N of them are not at their defaults. **Order** sorts each group by **Last activity** (the default, newest first) or **Document order**: specification-wide discussions first, then passages by document (in the document switcher's order) and line, with a passage that cannot be located after the located ones of its document; discussions at the same place keep newest activity first; it loads every page, so there is no **More discussions**, and shows the rows once they are all in. **New discussion…** at the top reopens the specification’s latest unposted global draft, including its saved text and attachments. After you post it, the next **New discussion…** starts a fresh global draft. Inline drafts and side chats stay separate. The action opens the composer (the header has no second control for it); an empty list says **No discussions yet** only while Status and Place are at their defaults, **No discussions in this document** for This document, and **No discussions match these filters** otherwise; anchored ones start in the document (see Comment anywhere). A discussion appears once, in the first group that holds it. The core decides membership, order and paging (newest activity first, **More discussions** for the next page) and which discussions are unread; unread is a bolder title, not a badge. A row has at most two lines: the title with its age, then the agent's state in words or, when there is none, the newest message (an agent's starts with its name). The place is at the right: the requirement or file, **Whole spec**, **Private**, or that the passage is Unattached or its source unavailable. **Up** and **Down** move the selection and **Enter** or a click opens the thread.

Row status comes from the core's summaries and queue, never from timing. A mark at the start of the row shows it at a glance (a spinner while an agent works, a ring while a request waits, a dot when the discussion needs you), and a short, colored text label without a surrounding pill takes the place of the time: **Question**, **Approval**, **Review**, **Failed**, **Paused**, **Working** (a running request, which may answer or edit), **Answering** (an Ask, which only answers), **Queued**, **Queued · next** and **Queued · 3rd**. The label's tooltip gives the full wording ("Waiting for your approval", "Waits for an earlier request"). The newest message stays on the second line. Focused check: `npx vitest run src/features/discussions/rowAgentStatus.test.ts src/features/discussions/discussionRowStyles.test.ts` in `desktop/`.

**The thread.** Opening a row slides the thread in over the list, which stays mounted under it, so its scroll position and selection survive. **Back to list** (the arrow at the left of the thread's bar) or **Escape** returns to the list with the row focused. The panel's own controls sit at the right end of the list header and of the thread's bar, after a short divider and in the same order: **Expand** and, while the panel floats, **Close**. Expand (diagonal arrows pointing out; **Ctrl+Shift+Enter**) gives the discussion browser the document's area; it then reads **Collapse** (arrows pointing in) and returns the browser to the side panel. An expanded list is a wide, centered column. An expanded thread, with or without messages, keeps the discussion width chosen in Settings (Fit window by default, the centred fluid column of the project pages), so the composer of a new discussion has the same width and edge as the one under a posted thread (`node scripts/e2e/run.mjs discussion-composer-width`). With a thread open, the thread is the centred reading column of the expanded browser and the list stays in a column at its right end, where the panel normally is (the list header keeps the title, **New discussion** and the menu; the thread's bar keeps the panel controls), so there is no Back there and another discussion opens with one click. The sidebar icon in the thread's bar (**Hide discussions** / **Show discussions**, **Ctrl+Alt+B**, Cmd+Option+B on macOS, also in the View menu) hides that column so the thread has the whole area, and shows it again; the choice is kept with the window layout on this device (a presentation preference of the core, followed by every window) and choosing a discussion never changes it. In a narrow window (the panel under 880 px) the list is closed until you ask for it, floats over the thread below its bar, and closes after you choose a discussion or press Escape, which leaves the saved choice alone (`node scripts/e2e/run.mjs discussions-panel`). Escape in the expanded thread returns to the wide list, including when focus is inside the transcript or outside the panel, and Escape on the expanded list keeps that view open. An open menu, Find or dialog handles Escape first. The chat header exposes a separate **Show in document** icon for attached passages. It brings that document and passage into view while retaining the chat in the side panel; unavailable or unattached passages have no jump action. Replies and selections remain saved through navigation. Agent replies are headed **Agent** (or **‹Name›'s agent**) with the model; the time shows on hover or focus, and the provider is named only in Settings. Selecting a discussion anchored in another file switches the document tab and scrolls to the passage; its thread starts with the quoted passage, its location and **Show in document**. An agent's reply streams into the thread where it is and never switches the open thread or takes the focus. A discussion is read once its newest message has been in view, in a focused window, for about a second; selecting it or moving through the list does not read it. A thread scrolled to its end stays at its end when a message arrives or the composer under it grows, so a long discussion opened and left at its end is read (`frame-focus` scenario). A message from another day shows its date, and the tooltip has the full date and time. **Ctrl+F** with focus in the thread finds across all its messages. The thread's actions are **Rename**, **Edit comment** (only your last comment, and only until an agent has received it), **Copy complete discussion as Markdown**, **Open in window**, **Archive** or **Unarchive**, and **Delete**, which first shows how many messages and drafts go and how much history stays. A discussion that is Unattached or has an unavailable source shows why and offers **Reattach**: the document then lets you choose the block that becomes the new attachment, and the original passage stays as evidence.

**The panel's ⋯ menu** (**This specification**), under the header "Agent for this specification", holds the specification's agent mode, the only place that offers it, as three choices without descriptions: **Separate sessions** (the default), **Separate sessions, edits in order** and **One session**. The checked one says "App default" when it follows Settings and "After current work" when a change waits for running work. The menu also holds **Archive all…**, which names the number of open discussions, including unloaded pages, before it resolves them together, and **Edit history…** (see [editing coordination](agent-and-proposals.md#editing-coordination-in-the-desktop-app)). Whether agent changes apply automatically is each discussion's own [access](agent-and-proposals.md#access) (SPEC-035); the specification's **Auto-accept edits** switch was removed.

**File citations.** Clicking `src/app.rs:42` in a message resolves the file against that discussion's specification or project repository. Repository text files open externally; executable and launcher files are only revealed. macOS uses the saved external application: IntelliJ receives the verified line and reuses an already-open containing project when available, otherwise opens the file in LightEdit. With no saved application, the system association applies. Windows and Linux keep their system association. Specification citations open the checked document in the main reader; source-line navigation is not yet wired in the desktop app. A file outside the owning repository shows its checked path with **Open in native app** and **Cancel**. Opening requires that separate choice each time; launchers offer only **Reveal in Finder**, **Reveal in Explorer** or **Reveal in file manager**. Confirmation resolves the original link again and requires the same path. Missing files, invalid lines and symlinks still show a refusal. Rendering and hovering never open a file. Focused checks: `./scripts/test-core.sh -p peer-spec-core --test references`, `./scripts/test-core.sh -p peer-spec-core renderer_protocol`, `./scripts/test-core.sh -p peer-spec-desktop external_launch`, and `npx vitest run src/features/reader/tauriCitations.test.ts src/features/reader/ContentSurface.test.ts src/ipc/references.test.ts src/features/reader/useFileReference.test.ts src/features/reader/DocumentReader.test.ts` in `desktop/`. The host confirmation gate is covered by `./scripts/test-core.sh -p peer-spec-desktop --lib commands::references::tests`.

**Open in window.** The thread's header has an **Open in window** button. It opens the discussion in its own window (680x700, titled with the discussion's title, with the system title bar); opening the same discussion again brings its window forward. The window shows the thread over its whole height: Rename, Edit comment, Copy, Archive or Unarchive, Delete, the source evidence, and its own find bar (**Ctrl+F**, **Ctrl+G**, **Ctrl+Shift+G**; Cmd on macOS), zoom and reading position. It follows the discussion: a rename changes its title, and it closes when the discussion is deleted, when its project is closed (for a project discussion, the project that owns it; an unsent reply stays saved as its draft), or with **Ctrl+W** (Cmd+W). Show in document, Reattach and links to other documents belong to the main window. Closing the main window quits the application and closes every discussion window.

**Comment anywhere.** The gutter "+" is gone. Commenting uses a **pointer mode** chosen with the document bar's control (a comment icon and two key caps, **C** for Chat and **A** for Your agent, blue while a mode is active; no mode names are shown) or with the same keys in the document:

- With nothing selected, **C** or **A** enters Chat or Your agent pointer mode; the active key again or **Escape** leaves it. The control's buttons do the same. There is no Edit key: the agent decides whether a message asks or instructs. The control is disabled, with the reason in its tooltip, when no Markdown document is open in Read or when a viewer of a shared specification cannot comment.
- In pointer mode the pointer targets a word (over a word, text cursor), the smallest element (over empty space inside a paragraph, list item, heading, table cell or code block, a small "+") or, by dragging, a selection. A diagram is targeted whole (normal pointer). In Your agent mode a click on a rendered Mermaid diagram also names the point and a drag the box you pointed at (fractions of the diagram, with its drawn size); the discussion stays anchored to the whole diagram, the composer's quote reads "point on diagram" or "area on diagram", and your agent receives the point or box with the anchor. The keyboard and Chat still target the whole diagram. One highlight box glides between targets in 110 ms and only fades under Reduce Motion.
- With text selected outside pointer mode, a small bar over the selection offers **Chat** (C) and **Your agent** (A), and **Reference in message** (see `#` references).
- Choosing a target opens a floating composer at it with To set by the mode (C: Chat, A: Your agent) and the usual send button; **Alt+1** switches To between Chat and Your agent inside any composer, and the To chip's menu offers the rest. The target is anchored through the core's rendered-selection resolution as a passage range (or a whole diagram), and anchor storage is unchanged.
- The floating composer and selection controls cover the discussion connector wherever they overlap;
  the connector stays visible on the surrounding document. After rebuilding, open an anchored
  discussion with the connector enabled, then open a floating composer across its path. Check that
  the quote, input and controls remain unobstructed, including after scrolling.
  Focused regression: `npx vitest run src/features/discussions/DiscussionTether.test.ts src/features/reader/ContentSurface.test.ts`
  from `desktop/`.
- An anchored discussion shows in the text as its starter's pin at the end of the passage: the initials of the person who started it in a shared or joined specification (a peer's discussion always), otherwise a discussion glyph, with a quiet tint and underline on the passage and a stronger tint while its thread is open. The pin is a button named after its discussion; selecting it shows the thread in the panel. Pins are marked by state: needs you, changes to review, open, or an unposted draft.

**Composer (desktop).** Every thread has a composer under its transcript, in the panel and in the detached window; a target chosen in the document opens a floating one. A discussion with no message yet is an unposted discussion: it shows first in the list as a draft, and its first message makes it a discussion. Text is saved once typing pauses for 1 s (each keystroke restarts the wait) through the core's `save_draft` and returns after navigation and after a restart; clearing the text and leaving forgets an unposted draft. The input and its control row share one rounded frame that takes the focus ring, with To at the start of the row and, at its end, the context meter, Attach (the paperclip), the model chip and Send as a small round button. The input grows from three to fifteen lines and then scrolls; **Enter** sends, **Shift+Enter** adds a line, and neither Enter nor Escape acts while an input method is composing. The **To** chip chooses who the next message goes to (see [Desktop message box](#desktop-message-box)). Whether Send is possible, and why not, is the core's answer (`composer_state`): the reason shows as a notice beside the draft (the agent not set up, unavailable, no model, a model it no longer advertises, an unsupported effort, a pending editing-mode change) and holds back a message to your agent only; a message to Chat always posts. Choosing a model needs the provider's model list, which starts only when you press **Choose model** or **Refresh models**. Choosing a model keeps the model menu open so you can choose its reasoning level; choosing a level closes it, and Escape or an outside press dismisses it. Home and project start composers use the same menu. The approval chip was removed with the approval modes; the discussion's Access menu (see [Access](agent-and-proposals.md#access)) arrives with SPEC-035 T5. The model menu holds only the models, Reasoning and Refresh models. The model and **Reasoning** pop-ups save this discussion's own choice without changing the Settings defaults, and offer only the models and levels shown in Settings › Models; a picker with one choice is plain text such as "astra · low". The menu keeps one width and height whichever model is selected (it reserves the room of every level set among the models it offers, within the window, never a fixed width): **Reasoning** is always shown, a model with one level shows it as the only, selected level (read-only, not unavailable), and a saved level the model does not offer is replaced by the model's default, which the chip shows and the core runs. When models of two or more providers are shown, each group has a small provider heading (Codex, Claude Code); with one provider the menu is a plain list under **Model**. Focused check: `node scripts/e2e/run.mjs model-menu-frame`. **Refine prompt** is a quiet button in its own slot at the bottom of the input's end, beside the text and its scroll bar rather than over them, shown only while the input has text and is hovered or holds the focus (Tab reaches it); it rewrites the draft with your global refinement instructions in a fresh provider thread, with a cancel while it runs and **Undo refinement** until you edit. Typing `$` after whitespace offers the specification's skills at the caret (**Up** and **Down** move, **Enter** or **Tab** chooses, **Escape** hides the list); a chosen skill is a compact `$name` saved as the core's pinned Markdown link and checked again when you send. Typing `@agent` sets To to your own agent, and `@` also lists other people's agents (see Desktop message box). Where the core refuses agent runs (not set up, an untrusted project, a containment property that failed its probe) its typed reason shows and a message to Chat still posts. A send that fails with an unknown outcome is settled by the core's receipt before anything is sent again.

**New discussion** resumes the same global draft in every window. When an older store contains several global drafts, it opens the newest saved one and preserves the others. Starting an inline discussion or side chat keeps the global draft and any reply drafts in posted discussions. **Add screen** opens a global draft that already contains text, attachments or selections for you to finish. Send or clear it before starting the screen request. Inline discussions and side chats share their existing replacement behavior with each other. Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --test conversations a_new_specification_draft` and `node scripts/e2e/run.mjs discussions`.

**Edit** on a waiting request or follow-up saves your draft, then brings the message back into it.
The composer is read-only during this step. Taking a message back cancels a running prompt refinement.
Opening a newer draft or bringing a message back clears **Undo refinement** for the previous text.
Check this in `desktop/` with `npx vitest run src/features/composer/composerSession.test.ts`.

Agent work steps, questions, run details, Stop, steering, the editing queue, review and Agent work are in [Agent runs in the desktop app](agent-and-proposals.md#agent-runs-in-the-desktop-app). Not in the desktop app yet: the list's file filter, the sharing interface of SPEC-015 REQ-093, deleting an unposted draft (clear its text instead).

Validate with `npx vitest run src/features/discussions src/features/composer src/features/reader src/app` in `desktop/`, `cargo test -p peer-spec-desktop` (capabilities, the composer wire test and the bindings check) and `cargo test -p peer-spec-core renderer_protocol wire`. On screen, after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs discussions-panel discussions comment-anywhere` covers the panel, its width priority, threads, pointer modes and pins, and a point and a box on a Mermaid diagram (`comment-anywhere`).

**Rows that explain themselves.** The core derives a row's preview, last activity and attention from stored state (`DiscussionSummary.last_activity_at`, `preview`, `attention`; `DiscussionFilter::NeedsAttention`) and announces a change with `DiscussionGroupChanged`, so the list re-reads without polling; times update once a minute from one shared clock. Validate with `cargo test -p peer-spec-core --lib -- conversations::summaries wire:: agent::scheduling::presentation`.

After **Retry**, the discussion follows the replacement run through startup, live progress and its posted answer. **Agent work** shows elapsed time from that run’s first reported step. Verify this flow with `node scripts/e2e/run.mjs retry-work-trace`.

**Home and project pages (SPEC-014 D11, SPEC-015 REQ-096).** The navigator's first row, **Home**, shows the start page. Everything typed on Home or on a project page goes to the agent, which may answer or draft a new specification: there is no Comment, Ask or Edit control. The start composer is a card with the placeholder "Message", the project chooser (a small bordered chip), the model chip (the provider's model name and the reasoning level, "GPT-5.5 Codex · Medium": a long name ends in an ellipsis, the level never does), Refine, `$` skills of the chosen project and Send. Text can be written before a project is chosen, but Send stays disabled and says "Choose a project to send"; each project keeps its own unsent start text (the core's draft) through navigation and restart. If opening the project composer fails, choose **Retry** to reopen its saved draft. Home has no count line (the title bar and the sidebar badge show the counts). From 1100 px of content width Home has two columns (Needs you and Working beside Shared with you and Continue); below that, one column. Home shows, from the top: the start composer; **Needs you**, each item with the one action that resolves it (the core's NeedsInput group, the same count as the title bar and the specification marks); **Working**, each row with its elapsed time and what the agent is doing now ("reading storage.rs"), with Stop; **Continue**, the recently read specifications, which open at the document and position you left; and **Shared with you**, the nearby shared sessions with **Join**. A project page (choose a project row in the navigator, or **Open project page** in its ⋯ menu) shows the project's name (its folder is the tooltip) and ⋯ menu, the project composer, its specifications with their state marks (nothing for a project without any), and the **Project discussions** with their creation proposals. A project discussion opens on its project page over the whole width with the standard thread under a **Back to <project>** icon button (Esc). While a thread loads, its composer is already at the bottom, and a transcript that takes longer than a moment to appear says **Loading discussion…** where it will show (a document says **Loading document…**). A row on Home, on a project page or in Agent work opens its discussion where it lives: a project discussion on its project page, a specification discussion in the Discussions panel with it selected, an anchored one at its passage. Rows are one tab stop: arrow keys, Home and End move, Enter or a click opens, and **Show all N** expands a list in place. When the app opens a window it reopens the specification last shown there if the catalog still lists it and its folder is available, and shows Home otherwise. Validate with `npx vitest run src/features/home src/features/composer src/features/discussions src/features/projects` in `desktop/`; on screen, `node scripts/e2e/run.mjs home project-discussions`. The `home` scenario injects a single failed draft read and checks that **Retry** restores the saved text.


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

A newly admitted turn shows **Preparing agent session…** below **Agent**. As soon as the run identifies its provider, the label names it, for example **Preparing Claude Code session…**. It changes to **Cooking…** when the turn is running. The clock begins with the first reported work step. A failed or interrupted turn shows its outcome even while its details are unavailable.
"Cooking…" shimmers (still with Reduce Motion). Every other wait has one of the same few forms: a thin bar along the top of a pane that loads, "Working…" or "Cooking…" shimmering text for an agent's work, a softly pulsing dot where there is no room for text (a specification's mark in the navigator, a discussion row, the One session strip), a determinate bar for downloads and Git operations, and plain words such as "Saving…" or "Checking…" for a short state, where an icon button fades its icon while it waits. None of them is a spinning circle. The clock starts with the first reported work
step; no start time is invented while preparing. Once steps arrive, **Cooking… 0:42 ›** opens the
reported reasoning and tool activity (click, Enter or Space). They start folded and keep your choice
as updates arrive. Short progress messages appear directly in the chat, outside the disclosure.
Active work updates keep the existing transcript, clock, reading position and change-card controls
in place; a closed disclosure retains the latest steps without rebuilding its hidden list.
When the turn ends its duration joins the
name line's metadata on the right, **Sonnet 5.5 · Low · Worked for 1m 12s ›**; clicking that opens the same steps above the answer.
Only the agent's last message of the turn is posted as the answer; the messages it wrote earlier in
the turn (between its tool calls) are kept in the steps, in order, as plain rows in the text colour
(not italic, no verb), so the answer never starts with "Now check the variant." (SPEC-034 D5).
This includes the progress updates Claude Code sends between tool calls; only reasoning is folded.
A turn you stop is a regular ending, not a failure: its line becomes a muted **Stopped after 41s** (just **Stopped** when no duration was reported) under the agent's name, its steps open by themselves when it reported any (your fold is kept), with no red, icon or error; its last message stays muted below. It stays until the next turn replaces it (`node scripts/e2e/run.mjs stop-turn`).
If the turn ends with an error, the same line turns into **Failed** (or **Interrupted**) in red,
without an icon, and opens by itself: its last row is the error in red with **Retry** and
**Dismiss** under it when available, and **Open settings** when the provider needs setup. A retryable ordered request shows **Retry** in the transcript. It runs the request again at its queue position. After dismissing a personal failure, you can press **Continue conversation** in the empty composer. The open transcript shows the new turn starting and its live progress, even before the agent writes an answer. Focused Windows checks are `node scripts/e2e/run.mjs dismiss-play-trace queued-retry-trace`.
The composer then shows no failure or model caption of its own. Dismiss removes the failed line and the
discussion no longer needs you; Retry asks the core to run the turn's action again (`retry_failed_run`), resending your message, and its new turn replaces the line. Once the discussion went on (a newer turn, such as an automatic retry or a follow-up), that newer turn replaces the failed line and Retry is refused with the reason. The failed line offers Retry and Dismiss; **Start new session** only when the agent's context was refused, and **Open settings** only when the provider is not set up. A turn that fails for a reason that may pass is retried on its own until it gets through or you stop it (see [Model capacity and retry](agent-and-proposals.md#model-capacity-and-retry)). Focused check: from `desktop/`, `npx vitest run src/features/discussions/useTranscriptFailure.test.ts src/features/discussions/useTranscriptWork.test.ts`. A turn the agent's context refuses (the session could not be resumed, the repository, permission or integration settings changed, or its containment policy version is not run by this build; the run carries the core's typed `context_refused` mark) is retried on its own at once in a new agent session, which reads the whole discussion again; a follow-up waiting for it is delivered the same way (since 2026-11-02). Only when that retry is refused too, or the action already used its automatic retry, does the failed line offer **Start new session** in place of Retry, since a retry would be refused again. It ends the discussion's agent context (`reset_agent_context`), dismisses the failed line and leaves every message and run; the next turn reads the whole discussion again. A PeerSpec update that only rewords the instructions refuses nothing (see [What agents are told](agent-and-proposals.md#what-agents-are-told)). Validate with `node scripts/e2e/run.mjs context-refusal`.
Hovering or focusing an unposted own or peer turn does not treat it as a posted message with a timestamp.
Another person's answer has no steps. The thread bar lists
everyone who has written: people connected now first (with a dot), then the others (greyed), then you. A thread with saved messages from another person keeps its participant avatars after sharing ends; live presence and checkout controls remain limited to current sharing. A genuinely solo thread has no participant row or person colours.

Validation: from `desktop/`, `npx vitest run src/features/discussions src/features/reader/ContentSurface.test.ts src/features/reader/sharedRenderer.test.ts src/features/reader/workToggle.test.ts src/features/discussions/useTranscriptWork.test.ts src/features/agent/AgentRunArea.test.ts`; the copy messages: `./scripts/test-core.sh -p peer-spec-core renderer_protocol`.

## Desktop message box

Changing a discussion's model or reasoning level also sets the initial choice for new discussions
on this device, including project chats, specification chats, inline discussions and side chats.
The choice survives restarting the app. Existing discussions and saved drafts keep their own
choices. Access settings remain independent.
Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- conversations::preferences::tests conversations::side_chats::tests`.

One **To** control decides who the next message goes to. There is no Comment, Ask or Edit control, no agent tag and no "@ Agent" button, and nothing else decides whether an agent runs. It is the grey part of the send pill (see **The composer row**): a compact text button with a menu headed **Send to**: **Chat** (named **Note** while only you read the discussion), **Your agent** and, in a shared discussion, every other person's agent ("Anna's agent"). Another person's agent is always listed; while it cannot be reached it is greyed out with the reason ("Anna is offline", "Anna has not brought an agent here yet"), and a message to it is refused with that reason. Agent chips use their owner's colour only in shared discussions. In a discussion only you read, Your agent is neutral like the agent's messages; Chat/Note is always neutral. Agents are named in text, never with an avatar. While To is an agent, **Answer only** (the menu form of `/ask`) is a checkbox under the list, and Send shows a question mark in place of the arrow while it is on. A project discussion always goes to your agent, or to its [second agent](#a-second-agent), so its chip offers nothing else; the start composers of Home and project pages have no chip.

The agent decides whether a message asks or instructs. A clear instruction goes straight to a change card; a question gets an answer, which may offer the change as a suggested reply (see **Suggested replies**). No tag or mode decides this: `/ask` is the one way to say "answer only, never change".

New shared discussions put the visibility and recipient chips beside each other at the same compact
size. The visibility chip shows **Everyone** or **Only me** and opens a menu with the choice checked, with **Chat visibility** on hover and
in its accessible name. Long recipient names truncate within the selector; the full recipient and the
answer-only state remain in its accessible name and menu. In answer-only mode the selector keeps naming
the agent, and Send shows a question mark in place of the arrow.
Validate with `npx vitest run src/features/composer/ComposerChoices.test.ts` from `desktop/`.

**Where To starts and how it stays.** A discussion only you read starts on Your agent. A shared one starts on Chat, or on Your agent when it was started from the document with the A key. The choice is saved with the draft and the discussion and stays through navigation and restart; sending never changes it. A saved value that is missing or no longer valid is refused with an error, not replaced by a default. When the composer is empty and the other person's agent saved as To cannot be reached (its owner offline, the agent not brought in), as when the discussion opens, To moves to Your agent; a written message keeps To and is refused with the reason. A short line beside the composer says why ("Anna is offline · switched to your agent") until your next action. The To choice stays on Your agent when someone else writes; the empty message field suggests `/chat` to reply without an agent.

**Commands and keys.** Typing `/` at the start of a message lists `/ask` (answer only, never change; it stays in the message and sends to your agent when To was Chat), `/chat` and `/agent` (set To), and `/compact`, which compacts your agent's context when sent on its own and posts nothing (see [Compact now](agent-and-proposals.md#compact-now-compact)); `/edit` no longer exists. `/chat` and `/agent` leave the text. Typing `@` lists **Your agent** and other people's agents (they set To and leave the text) and the people who have written in a shared discussion (they insert a mention, which notifies and runs nothing); typing `@agent` and a space sets To to your agent. **Up** and **Down** move, **Enter** or **Tab** chooses and **Escape** closes the list and keeps the typed text. **Alt+1** switches between Chat and Your agent in any composer (not in a project discussion). In the document, **C** and **A** open a composer to Chat and to Your agent (see Comment anywhere).

**Placeholders.** The message box starts three lines tall and grows to fifteen. Its empty field reads "Message", or "Note" when To is Chat and only people read the message. What Enter (Return on macOS) and Ctrl+Enter (⌘Return on macOS) do, queue a follow-up or steer the running turn, is in Send's tooltip. There is no separate switch offer or hint row.

**Play.** With To on Your agent and an empty field, Send becomes a Play button, **Continue conversation**: your agent responds to what was written since its last turn and nothing is posted. It is not offered before anyone has written, or where the composer hands its work to the specification's One session worker.

Send is an icon button (an arrow, named **Send**); its tooltip says what the message does for the chosen recipient.

**The composer row.** The thread composer has matching side and bottom insets in a narrow panel, with no divider above it; in a wide thread it remains within the discussion width. Its input and surrounding padding use the transcript’s background, so the composer is one surface in light and dark appearances. From the start: **Attach**. At the end: the context ring, the **Access** chip (the mode's icon; its tooltip names the mode and, in a specification's discussion, the specification changes; its menu is described under [Access](agent-and-proposals.md#access)), the model chip ("Haiku 5.5 · Very high", the reasoning level always whole; a name the provider lists under a short alias shows as in the picker even when the discussion saved the full identifier), and the send pill. Answer-only Send uses a plain, rounded question mark without a surrounding circle. The pill joins **To** (grey) and **Send** (accent) in one rounded shape; the start composers of Home and project pages have no To, so Send stays a round button. The recipient segment keeps **Your agent** in full, with room around its name; the controls wrap when the row gets tight. Longer recipient names use an ellipsis only when the available space requires it, and the chip's accessible name keeps the whole recipient. Models are matched by identifier or by the full identifier an alias resolves to (`AgentModel.resolved_id`).

Focused icon and approval-menu checks: from `desktop/`, `npx vitest run src/features/composer/ComposerApprovals.test.ts src/components/MenuButton.test.ts src/features/composer/ComposerChoices.test.ts`.

Validation: from `desktop/`, `npx vitest run src/features/composer src/features/reader src/features/discussions/composerSurface.test.ts`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- conversations::preferences agent::composer`. On screen, after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs composer-recipient composer-play comment-anywhere composer-mode-toggle` (run on Windows 2026-10-16 with the since-removed `composer-approvals`: pass).

## Local dictation

Select words in the message box and choose **Dictate**. **Listening** appears beside two controls. The highlighted stop square finishes dictation and replaces the selected words with the transcript. With an empty selection, speech is inserted at the cursor. The X cancels dictation and keeps the original draft. Review or edit the text before choosing **Send**. Changing the draft or leaving the composer discards a pending recording so a late result cannot overwrite another edit.

Dictation uses an installed on-device speech pack for the device language. Windows can also use a matching installed Windows speech recognizer. With neither available, the microphone is disabled. Hover over it or focus it with the keyboard for directions to **Settings → General → Dictation**. There you can see the active recognizer and its language, install an available speech pack, or check again after adding speech recognition through Windows language options. Recording starts only when you choose **Dictate**, and stops after one minute.

Focused interface checks from `desktop/` are `npx vitest run src/features/composer/localDictation.test.ts src/features/composer/useComposerDictation.test.ts`. Run `node scripts/e2e/run.mjs dictation` from the repository root for the mounted selection, cancellation and draft-switching checks.

## Composer attachments (desktop)

Three ways add files to the message being written, and all end in the same path: **paste** (a screenshot or copied files; pasted text stays text), **drop** onto the composer box and the **paperclip** (**Attach files**, just before the model), which opens the system file dialog for several files. A pasted screenshot is named `image.png`, `image-1.png`, …; dropped and chosen files keep their names. While files are dragged over the window the box draws a quiet dashed border; over the box itself it draws the accent drop state (**Drop to attach**). An image longer than 2576 px on a side is shrunk before it is stored (PNG stays PNG; JPEG and WebP are re-encoded at high quality); the core still validates every limit (an image up to 3.75 MB, so its base64 fits Claude's 5 MB image limit, a file up to 20 MB, at most 10 attachments and 32 MB per message) and the composer says which file was refused and why, in the usual dismissable notice.

The attachments sit in a tray inside the box above the text: 48 px picture tiles and same-height file cards (glyph, name, kind and size), in a row that wraps to further rows when the panel is narrow and never scrolls sideways. A tile that is still being stored shows the chosen file with a quiet busy state; Send waits for it. The remove control (a round cross on the tile's top-right corner) shows on hover and focus; **Delete** or **Backspace** on a focused tile removes it too. Attachments belong to the draft, so they come back with it after navigation and restart, and adding or removing one never conflicts with text being saved. A message of only attachments can be sent.

When the selected model cannot read images, image tiles carry a small warning and Send is disabled with the tooltip "‹model› can't read images" (an unknown answer does not block); non-image files still work, because the agent opens them by path. The paperclip is disabled with a tooltip when the model takes no attachments at all, and in a discussion shared with you as a guest (paste and drop then show the standard notice). While a turn runs, **Steer now** is disabled for a draft or follow-up with attachments (they go with the next turn); a queued follow-up shows how many files it carries.

Validation: from `desktop/`, `npx vitest run src/features/composer`. On screen, after `pwsh scripts/run-desktop.ps1 -BuildOnly -SkipFrontend`, `node scripts/e2e/run.mjs composer-attachments composer-attachments-send` (screenshots in `.build/e2e/`; needs `fake-codex.exe`).

## Instructions sent

Each of your agent's messages offers an **Instructions sent** document icon beside **Copy message** in its hover row (also revealed by keyboard focus). It opens a read-only sheet for that exact turn; another person's agent has no local input to inspect. The composer has no persistent instructions control or run info button.

**What is sent and when** explains session setup, every-turn input, repository instructions (full on the first turn, when changed and after a compaction, otherwise a reference), the paths, web access, selected passage and review-comments note (stated when new or changed, not repeated), and context included as needed. Stable instructions are supplied when the agent's session starts (OpenCode and other ACP agents, which have no session instructions, get them at the start of the context's first message); after a PeerSpec update changes them, the next turn sends the new text once (SPEC-026 D4). Folded sections show the recorded **Instructions** (on the turn that sent them, labelled "Instructions (updated this turn)" when a PeerSpec update changed them, in which case the duplicate `peerspec_instructions` entry is not listed; a later turn reads "Instructions — Unchanged since an earlier turn"), **Prompt**, the context entries that turn sent and, for a reconciliation, **Output format**, each with its size. Untrusted entries are read only when opened; **Copy** reads any unopened entries and copies the complete recorded input. A missing record and a failed read are explicit. Reading the sheet starts no agent. Settings shows no copy of the instructions.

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
now. When the turn takes no messages, or runs in a mode other than Ask (a turn keeps its access to
the end, so another person's message never reaches a turn that Full access or Auto review lets act
without asking), the message is added to the follow-ups instead and the owner is told why. Once a message steered the turn, its author sees
"‹Owner› steered their agent with your message".

A follow-up kept for another person's request remembers whose it is, and so does the message that
posts it, so its turn runs as that person's request: it runs in Ask, and
commands the discussion allows (**Allow for this discussion**) still ask the owner with an approval
card, which then offers only Allow and Deny. Follow-ups and messages stored before schema 49 read as
the owner's own (the upgrade needs a restart, which holds every waiting follow-up until the owner
sends it). **Schema 49** adds the nullable `requested_by` of follow-ups and messages in one
transactional upgrade from schema 48 that keeps every row; older builds cannot open the upgraded
store. Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core requests` and
`pwsh scripts/test-core.ps1 -p peer-spec-core approvals` (macOS: `./scripts/test-core.sh` with the
same arguments).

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

## A second agent

A discussion can have a second agent beside its main one: Codex or Claude Code, with a model and level of its own. It follows the discussion, usually says nothing, and changes no file. Without one, and again after it is removed, a discussion behaves as it always did. The host commands are `set_second_agent`, `remove_second_agent`, `continue_agent_exchange`, `second_agent_allowed` and `set_second_agent_allowed`; in the desktop app the model menu of the message box brings one in.

- **Adding and removing.** Where a discussion can have a second agent, the model menu ends with **Add a second agent**, a submenu with the same choice of model and reasoning level, with the Codex and Claude Code models. With one, that line is **Second agent** with its model's name; its submenu changes the model or level and ends with **Remove second agent**. The message box itself stays the same.
- **Turning it off.** Settings → Agent → **Allow a second agent**. While it is off nothing offers a second agent, and a discussion that has one behaves as with one agent: what the two were doing stops, nothing is read and no message can be sent to it. Its messages stay. Turned on again, the discussion has the same second agent, in the same session.
- **In the discussion.** **To** lists the second agent by its model's name. It looks like another person in the discussion, not like your agent, which stays **Agent** and looks as it does alone: its messages are bubbles at the left with an avatar, in violet (teal if your own colour is violet), under its model's name, and a message sent to it reads **to ‹model›** in that colour, as does **To**. The same avatar in the thread's bar shows that it is there while it says nothing. An answer of your agent to it says **Replying to ‹model›**. In the list of discussions, over a side chat and in the copied Markdown it is **Second agent**. Its steps are not shown: one line says that it is reading, answering or waiting for you, and Stop stops it (**Stop ‹model›**); when both agents work, Stop stops the main one, or the second one while To is the second agent. A failed answer to the person stands under that person's message, a failed reading at the end. When the exchange waits for the person, the transcript ends with **Let them continue**.

- **Reading.** When the main agent has finished an answer and nothing is queued behind it, the second agent reads that answer once, with the files the turn changed and a bounded diff. It either writes a message or stays silent. Silence, an empty phrase such as "nothing to add" and a repeat of its own earlier message leave nothing in the discussion. A reading that fails posts nothing either, but the person is told until they dismiss it or a later run of the second agent ends well. It cannot be retried. Where it cannot even start, for example because its provider was turned off, the exchange waits for the person instead.
- **Its messages** are ordinary agent messages under its own model's name. They are posted only when its run has ended well and the answer it read is still the latest one, unchanged. They do not take the place of the main agent's suggested replies.
- **The exchange.** The main agent answers such a message by itself, without changing files, and the second agent reads that answer. This goes on until the second agent has nothing to add. After five of its messages the exchange waits, and the person can let it continue. A message of the person ends it and goes first: whatever the two do by themselves at that moment is stopped, and the message is neither queued behind it nor added to it. If that takes longer than 20 seconds the app says so and keeps the draft. Stop, removing the second agent, a failure and a restart end or pause it too. After Stop, a failure or a restart nothing resumes by itself. An answer of the main agent that failed is shown with its error, without **Retry**, until it is dismissed or something newer happens; the person can let the two continue.
- **Writing to it.** A message can be addressed to the second agent. It answers that one, also while the main agent works. The main agent does not answer it, never acts on it as a request, and receives the message and the answer with its next turn. The message reaches the second agent, with the model it had when the message was sent, or stays a draft. **Retry** of a failed answer is answered by the second agent again, and is refused once that agent is gone; what the two do by themselves is never retried by hand.
- **Its session.** The second agent keeps one provider session per discussion. The first run receives the discussion within the usual limits, later runs only what is new. Another model of the same provider takes the session over; another provider starts anew. A session the provider lost is replaced and receives the discussion again: at once for a message of the person, otherwise with the next answer. Removing the second agent ends its session; its messages stay, and the next message goes to the main agent.
- **Capacity.** A reading starts only while at least three of the ten run slots stay free; otherwise it is skipped, not queued. It never holds up the main agent. Sending a message, deleting the discussion, creating a specification from its proposal, closing the project and repository operations stop a reading, or the main agent's answer to the second one, instead of waiting for it. Opening the delete dialog stops nothing.
- **Where.** The person's own private discussions, also project ones. Not in shared specifications, side chats, unposted drafts, or the One session and Sequential editing modes. A fork keeps the messages and starts with one agent.

The records are in the store since schema 56, the setting since schema 57 ([storage](settings-and-storage.md#storage)). Validate with `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- companion second_agent` (macOS: `./scripts/test-core.sh` with the same arguments).

## Design discussions

A design request (see [Designs](design.md#selecting-and-requests)) is an ordinary discussion with your agent. Its row in the Discussions panel names the design's first place's element and "‹n› places" when the request has several, or "Whole design" when the first place is the whole screen. The design draws the open discussion's numbered places and a small marker at the first place of each other discussion; a number or marker opens that discussion, and opening a discussion from the panel shows its places. The words typed in the selection dialog are the discussion's message; unsent words stay with their element until you send or delete them.

When an element of a discussion can no longer be found in the design, the discussion shows as unattached. **Reattach** waits for a click on an element of the open design and anchors the discussion there, as a new version of its anchor; the earlier anchor stays in its history.

Focused checks: `node scripts/e2e/run.mjs design-select design-request`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- anchors:: discussions::`.

## Change cards

An agent's change appears in the discussion as one compact change card under its answer (SPEC-035 D8, after the Codex app, Cursor, Claude Code and GitHub). The header names the change ("3 files changed"), gives the total "+n −m" in green and red, and shows its state when it has one (Accepted, Rejected, Undone, or why it is held). On the right are the actions: **Accept**, **Reject**, **Refresh** (only while the core says the preview is no longer current) and **Review** for a change that waits; **Undo** and **Review** for an applied one. Below the header is one row for each changed file: its icon, the file name with its folder dimmed, "+n −m" and a small mark for an added (A), deleted (D) or renamed (R) file. The card lists four files and then "n more". Clicking a row opens the review page on that file; the card shows no lines of its own. Decisions go through the normal review and the core checks them again. Viewers and commenters of a joined specification see the card without Accept or Reject.

**Folding.** A card that waits for a decision never folds. An accepted change folds to one line (title, state and "+n −m") once someone has written after it; a click opens it again and your choice stays. A rejected change is a one-line record.

**Held changes.** With auto-accept on (the discussion applies specification changes directly), two kinds of change wait for a decision, with the reason in the card's header: **Held: deletes a file** (a file is deleted or renamed; the card then omits its own "Deleted file" label) and **Held: large change** (at least a quarter of a document's lines, and at least ten lines, changed, or a comparison too large to tell). Design edits follow these same rules. Older changes already held as **Held: design document** keep their recorded reason and remain for review. The first rule that applies wins. A change from a run that did not use auto-accept is simply pending and says nothing of being held. See [Auto-accept and held changes](agent-and-proposals.md#auto-accept-and-held-changes).

**In the document.** The document shows nothing of a pending change. **Review**, or a file's row, opens the review page of the change (see [Reviewing suggestions](agent-and-proposals.md#reviewing-suggestions-in-the-desktop-app)), whose file header has an **In document** button. **In document** opens the first changed file at the change and starts a review: the review bar (with **Done**), the changes in the text and the overview marks appear, and J, K, A and R act on the focused change. **Done**, or deciding the last pending change, ends the review and the document shows nothing of changes again.

Validation: from `desktop/`, `npx vitest run src/features/review src/features/discussions`; `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- review::held review::presentation`. On screen, after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs review review-added-deleted change-card-refresh change-card-auto-accept` (run on Windows 2026-10-16: pass).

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

The title bar has one agent status button replacing the bell and Activity button. It reads "N need you · N working" and opens **Agent work** (see [Durable agent status in the desktop app](agent-and-proposals.md#durable-agent-status-in-the-desktop-app)). **Needs you** uses Home's row component and joins the core's NeedsInput and ReadyForReview groups; **Working** uses the core's Working rows and count; **Replies** lists unread agent replies. Choosing a row uses the same path as Home, opening a project discussion on its project page, a specification discussion in its specification and a block discussion at its passage. A reply never opens a discussion or takes focus by itself.

Pending proposals and unread agent replies survive reopening the same data directory. "Needs you" counts only NeedsInput, shared by the status button, Home, the navigator's marks and the panel's group; unread human comments do not appear as replies. **Mark replies read** sends observed message versions to one atomic core command, preserving newer replies. Archiving a discussion removes it from the bell. Reading the popover acknowledges nothing.

For the shown specification only, the footer offers Agent mode, Pause / Resume and Edit history… (the retained queue/history dialog); the Discussions panel's ⋯ menu holds the same mode and Edit history…. Reduce Motion uses a static glyph while Working.

Focused validation: `core-test-a.ps1 -p peer-spec-core --lib conversations::` (includes summaries, inbox and the SCN-271 same-directory reopen test), `core-test-a.ps1 -p peer-spec-core --lib change_feed`, `core-test-a.ps1 -p peer-spec-core --lib wire`; in desktop, `npm run typecheck`, `npm run lint` and `npx vitest run src/features/agent src/features/editing src/features/home src/app`. The toolbar e2e assertion checks one agent item, no bell and no Activity button. `node scripts/e2e/run.mjs toolbar` shows the idle item and its empty popover; rows and restart persistence not seen on screen.

## Message attribution and delivery

Transcript and Home previews use the core's person identity: your human comments say **You**,
remote comments name their author, and another person's agent answer says, for example,
**Codex · Alex**. Direct correction requires the core's editable message and own-human identity.
The human actor kind alone does not identify a message as yours.

Shared-message delivery shows **Sending…** until host confirmation, or **Not sent** after rejection.
Conversation notices refresh these states even when the message version has not changed.
Displaying received state does not start discovery, a listener or a provider.

Focused desktop navigation regressions: in `desktop/`, run `npm test -- src/features/discussions/DiscussionsPanel.test.ts src/features/reader/ContentSurface.test.ts src/features/reader/tauriKeyboard.test.ts src/features/composer/ComposerOptions.test.ts` for expanded-thread return, the list beside an expanded thread, the pin/expand/close controls and model-menu choice/dismissal. Real-window check: `node scripts/e2e/run.mjs discussions-panel`.


## Desktop passage navigation and code blocks

In Read, if your selection starts or ends inside text that Markdown changed for display, PeerSpec
includes the whole affected part when you start or reattach a discussion or reference the passage.
For example, selecting part of an inline code span includes the entire span and its backticks.
Surrounding plain text keeps your exact selection. Use Source to select part of the Markdown itself.

Click the quoted passage above a discussion to reveal it in the document; the thread header no
longer repeats a Show in document button. Clicking an anchored passage or its pin opens its
thread. When multiple discussions share the passage, a menu lists their titles; Up/Down, Home/End,
Enter, and Escape select or dismiss it. A whole code-block comment highlights the code block as
one element, while a comment on part of its code keeps a text passage highlight. Selecting all the
code before Chat or Your agent uses the same whole-block target without changing stored anchors.
Run `./scripts/test-core.sh -p peer-spec-core --test reader_selection` on macOS. From `desktop/`, run
`npm test -- src/features/reader/anchoredSpans.test.ts src/features/reader/DocumentReader.test.ts src/features/reader/sharedRenderer.test.ts`.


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
its transcript. Older applied changes open as summary records. **Show changes** loads that card's
file details and Undo availability. **Review exact source** opens the retained version. Missing-message
records and history beyond the renderer's placement bound remain in the history footer, with
**More suggestions** when another page is available. Record heights follow wrapping and notices
without discarding keyboard focus during pane resizing.

The exact-source review keeps Close and decision controls outside its scrollable body, including
when notices are long or the window is short. Focused checks from `desktop/`: `npm test --
src/features/review/transcriptSlots.test.ts src/features/reader/ContentSurface.test.ts
src/features/review/SuggestionCard.test.ts`. In the rebuilt Windows app, run
`node scripts/e2e/run.mjs change-card-auto-accept` to check the applied-change summaries, expansion, and Undo.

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

## Reply to an excerpt (desktop)

Selecting text inside one posted message of a discussion (your own, your agent's, another person's or their agent's) shows a small bar over the selection with **Reply** and **Start a side chat** (inside a side chat, **Reply** only). The bar shows in the panel thread, the expanded browser and discussion windows. It shows no bar for a selection that crosses messages or leaves a message body, for text of a running agent turn, of reported activity (thoughts, commands and other steps; the agent's commentary between them can be selected once its turn is posted), quote cards, side-chat links, the name line or the hover row, or for a reader who may not write in the discussion; a reader who may write but may not start discussions sees **Reply** only. The excerpt is the selected text with its whitespace collapsed, up to 4,000 characters; above that both actions are disabled with the tooltip "Select less text to reply". The bar leaves when the selection is cleared, scrolls out of view or the thread changes, and stays through a streamed update that keeps the selection. From the keyboard, Tab from the transcript reaches the bar, and Enter or Space chooses an action. Choosing one never starts an agent.

**Reply** opens a small box at the excerpt (two lines, clipped) with a field that has the focus. **Enter** or **Add** adds the reply to this thread's message box, **Shift+Enter** inserts a line, and **Escape**, **Cancel** or a click outside closes the box without adding anything; Escape closes only the box, never also the thread or a side chat. The note may be empty, which adds the excerpt alone. The box stays inside the thread and flips above the excerpt when there is no room below.

Each added reply is a chip in the message box's attachments row, showing the excerpt (two lines) over the note ("No note" when empty), in the order they were added. Pressing a chip edits its note in the same box (**Save**); its cross (**Remove excerpt**) takes it off. A message holds at most 20 excerpt replies, and at the limit **Reply** is disabled with the reason in its tooltip. Chips are part of the draft: a draft with only chips is saved and can be sent, and the chips survive navigation, restart and discussion windows. They work for every To value and with Answer only, travel with a queued follow-up, a steering message and **Send now**, and come back into the message box when a message is withdrawn. After sending, the message box starts empty.

A sent message shows each excerpt reply as a quote card above its text, inside the bubble (above the text of an agent answer), with the note below the quote. Clicking a card, or pressing Enter on it, scrolls to the source message and briefly highlights the excerpt there; when the excerpt is no longer found in that message, the whole message is highlighted. When the source message was withdrawn, the card keeps its excerpt and note, reads "Message withdrawn" and is not a link. Excerpt replies are stored with the message and are immutable: **Edit comment** keeps them. **Copy** and **Copy complete discussion as Markdown** write each one as a Markdown quote followed by its note, before the message text. The agent receives the excerpt replies of the message that triggers its turn and of earlier messages, each as the source message's author, the excerpt and the note, as untrusted context. In a shared discussion they reach every participant with the message (see [collaboration](collaboration.md)).

Validation: core, `pwsh scripts/test-core.ps1 -p peer-spec-core excerpt_replies`; from `desktop/`, `npx vitest run src/features/composer src/features/discussions/messageSelectionModel.test.ts src/features/discussions/transcriptMarkup.test.ts src/features/reader/messageReplies.test.ts`; on screen, after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs message-reply` (screenshots in `.build/e2e/message-reply/`; needs `fake-codex.exe`).

## Fork a discussion (desktop)

**Fork from here**, the branch button beside **Copy** in the hover row of every agent answer, starts a new discussion from that point. The new discussion holds a copy of every message up to and including the answer, opens in place of the current one with its empty message box focused, and is independent from then on: nothing you or your agent do in it changes the original. In a discussion window it opens in a window of its own; if you opened another discussion before the fork was ready, it waits in the list. A side chat cannot be forked, and neither can a person's message.

After the copied messages, a line reads **Forked from ‹title›** and opens the original; when that was deleted it reads **Forked from a deleted discussion**. The branch icon before the title in the thread's bar opens the original too, and the lists mark a fork with the same icon. A copy keeps its author, time, attachments and quoted excerpts and cannot be edited. The agent's recorded work, its instructions and its review cards stay with the original. A fork is **Only me** when the original is, when its specification or project is or was shared, or when one of the copied messages is another person's or was posted at their request.

The first request in a fork continues a copy of the agent session that wrote the answer, cut right after it, so the agent knows everything it knew at that point and the provider can reuse its cache. This needs the same provider and a session PeerSpec can still resume, and works with Codex (when its app server can fork at a turn), Claude Code and OpenCode 1. In every other case (another provider, OpenCode 2, an answer the provider no longer has, a session the provider refuses to copy, a Claude Code answer from before this version or from before its session was compacted) the agent starts a new session that receives the copied messages. A specification in One session mode answers a fork in its shared session, which also knows what was said after that point. The store records how a fork's own session started, with the reason. The database upgrade to schema 55 adds the forks; older builds cannot open an upgraded store.

Validation: core, `./scripts/test-core.sh -p peer-spec-core fork_start` (three more tests, `real_codex_`, `real_claude_` and `real_opencode_fork_ends_with_its_answer`, are ignored by default and run the installed programs); from `desktop/`, `npx vitest run src/features/discussions`.

## Side chats (desktop)

**Start a side chat** in the selection bar opens a new discussion about the excerpt, linked to its parent discussion, the parent message and the excerpt. It is a saved discussion of the same specification or project and can do everything a discussion of its kind can, including proposing changes; it has no document anchor of its own and the document shows no pin for it. It starts with To **Your agent**, the last saved discussion model (the parent's model when no model choice has been saved on this device), the parent's access choices, and its message box focused. In a shared specification it starts as **Only me**, with the usual visibility selector until its first message; elsewhere it uses the usual default, and a side chat of an Only me discussion is always Only me. An empty side chat is forgotten when it is closed or left; with text, chips or attachments it is a saved draft, listed under its parent like other unposted discussions. A side chat cannot be started inside a side chat.

A side chat shows beside its parent thread, which stays readable and usable, as a small floating card with rounded corners and the floating shadow. It is 320 px wide and 480 px tall at first, at least 280 x 320 px, and never taller than its area minus 12 px insets; dragging its outer edge or its top edge resizes it, and the size is remembered for later side chats on this device. Beside the Discussions panel it floats over the document, 8 px from the panel, with its bottom lined up with the panel's bottom, so its message box sits on the same line as the parent's; the document does not move and the panel keeps its width. In a discussion window it floats over the right part of the window, 12 px from the edges. In the expanded browser it is a full-height column in the empty margin right of the reading column, so it covers nothing; when the margin is too narrow, the reading column moves left and then narrows, down to 360 px. Where the card cannot fit at its minimum size without covering the whole parent, the side chat replaces the parent thread, and its bar shows a back link with the parent's title; the back link, Back or Escape shows the parent scrolled to the parent message.

The card has no Pin, Float, Expand or Open in window control. It is dismissed with **Close side chat** (the cross, or **Escape** while focus is in it), which never deletes it; **Open in window** and the other discussion actions stay in its ⋯ menu. Clicking the document or the parent does not close it, and the parent and the side chat keep their own scroll position, composer and draft. At most one side chat is shown in a window: opening another replaces it. Opening a discussion never opens its side chats; one shows only after a direct action on it (**Start a side chat**, a side-chat link, its list row or a notification), closes when the open thread changes to another discussion, and is not reopened by navigating back or by a restart. Opening a side chat from the list or a notification opens its parent beside it. When the parent was deleted, the side chat opens alone and its bar reads **Parent deleted**. The side chat starts with the excerpt as a quote under the parent's title; clicking it scrolls the parent to the message and highlights the excerpt.

The parent message ends with one link per side chat the reader may see, **Side chat · ‹title›**, with a mark when the side chat needs you; with more than three it shows three and **N more side chats**, which lists the rest. An Only me side chat shows its link only to its owner, and an unposted one shows none. In the discussion list a side chat's row sits directly below its parent's row, indented and hanging from it by a tree line, ordered by last activity under a parent; the chevron under the parent's mark (or **Left** and **Right** on the selected row) hides and shows its side chats, which stay hidden while you open threads and come back, except one that is selected; when the parent is in another group, filtered out, deleted or on a later page, it is a normal row with "Side chat of ‹Parent title›" (or "Side chat · parent deleted") as its place. A side chat is independent of its parent: resolving, reopening, renaming or deleting one does not change the other, and the parent's delete dialog says how many side chats stay.

The side chat's agent continues from a copy of the parent's agent session when the provider can fork one (Codex; Claude Code only if verified with the installed program) and the parent has an open, resumable session of that provider with no turn running; the fork copies the parent session as it is when the request is sent, and the parent is never changed. Otherwise (OpenCode, a specification in One session mode, a busy or unresumable parent, a provider that rejects the fork) the agent starts a new session that receives the parent's messages, with their excerpt replies, followed by the side chat's own. In both cases the first turn tells the agent that this is a side chat about the excerpt, that the parent will not see its answers and which working directory it works in. A fork response that fails verification ends the turn with **Start new session** instead of falling back silently. The side chat's agent has no write access to the parent's private working copy. The store records how each side chat's context started (`forked`, or `transcript` with the reason). In a shared specification, a side chat posted as Everyone carries its link to every participant, while an Only me side chat, its link and its excerpt never leave the device; a peer on an older build is refused with "Update PeerSpec to join".

Validation: core, `pwsh scripts/test-core.ps1 -p peer-spec-core side_chats` and `... side_chat_start`; from `desktop/`, `npx vitest run src/features/discussions/discussionsViewModel.test.ts src/features/discussions/sideChatModel.test.ts src/features/composer`; on screen, after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs message-reply side-chat` (screenshots in `.build/e2e/`; needs `fake-codex.exe`).
