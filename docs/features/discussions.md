# Discussions

Global and inline discussions, composers, drafts, transcripts and notifications.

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

## Notifications

The toolbar notification bell counts unread agent completions across loaded discussions for the current app session. Clicking a completed answer or suggestion opens its originating discussion and reveals an attached source passage, including across specifications. Show in document explicitly scrolls to the selected inline thread, including when reopening it. Opening a chat clears its notifications, and completions arriving while its editor is open do not notify. Clear all empties the inbox. Notifications do not accept proposals or resolve discussions; OS banners and notification history across restart are not included.

## Comment, Ask and Agent modes

The compact composer offers **Comment**, **Ask**, and **Agent** in Parallel and Sequential; Single worker labels its editing action **Submit work**. Comment saves only; Ask posts a personal answer request; the editing action submits the exact draft under the specification's execution mode. In Parallel sessions, Ask and Agent can steer an active personal run. Single worker submissions use separate worker context and leave a personal Ask running. Switching the composer action applies to the next submission; a submitted message keeps its captured action and target. Steering never starts another turn after completion: if the turn ended first, nothing is posted, the draft is kept and the reason is shown. Send is one core command, so a retried or interrupted send posts at most once; see [sending from the composer](agent-and-proposals.md#sending-from-the-composer). Sender icons and subtle separators identify messages. Drag the inline card's right edge to widen it; its width is retained while browsing discussions in that reader.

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

## Discussions in the desktop app

The desktop app (`desktop/`) shows the same discussions beside the reader. The **Discussions** toolbar button shows or hides the pane; Escape closes it. The list on the left has **Global** and **Inline** scopes and a **Show** filter (All, Open, Unread, Unattached, Resolved; Open by default). The core orders, filters and pages it: newest activity first, an unread dot for messages not yet read, and **More discussions** for the next page. Each inline row says whether the core still finds its passage (Attached, Unattached or Source unavailable). Opening a discussion marks its messages as read.

The open discussion on the right shows its transcript in one document, so **Ctrl+F** (while focus is in the pane) finds across all messages, selection works across messages, and each discussion keeps its reading position while you look at another. Actions: **Rename** (the pencil), **Edit comment** (only your last comment, and only until an agent has received it), **Copy complete discussion as Markdown**, **Resolve** or **Reopen**, **Show in document** (inline, attached) and **Delete**, which first shows how many messages and drafts go and how much history stays. **Resolve all** names the number of open discussions in the scope, including unloaded pages, before it resolves them together.

An inline discussion shows a marker on its block in the reader. Selecting the marker (or **Show in document** in the pane) opens the **inline card**: a floating card under the block, at the block's left edge, 440 px wide by default. It moves with the block while you scroll and is clipped by the reader instead of being kept inside it; it is hidden while none of it is visible and returns with its block. Several discussions on a block appear as tabs above the thread (**New discussion on this block** is disabled until composing exists). The card's header has Close, Resolve or Reopen, Delete, **Show in Discussions pane** and **Open in window**; its transcript is at most 250 px tall. Drag the card's right edge, or focus it and use the arrow keys, to change its width (minimum 420 px, kept for the window). Escape (while focus is in the card), the close button or the block's marker closes the card; Escape and the close button return focus to the marker. The pane keeps its own selection; the card and the pane can show different discussions. An inline discussion that is Unattached or has an unavailable source shows why and offers **Reattach**: the reader then offers the discussion control on each block, and the block you choose becomes the new attachment (the original passage stays as evidence).

**Open in window.** The thread's header in the pane and the card's header have an **Open in window** button. It opens the discussion in its own window (680x700, titled with the discussion's title, with the system title bar); opening the same discussion again brings its window forward. The window shows the pane's thread over its whole height: Rename, Edit comment, Copy, Resolve or Reopen, Delete, the source evidence, and its own find bar (**Ctrl+F**, **Ctrl+G**, **Ctrl+Shift+G**; Cmd on macOS), zoom and reading position. It follows the discussion: a rename changes its title, and it closes when the discussion is deleted, when its project is closed, or with **Ctrl+W** (Cmd+W). Show in document, Reattach and links to other documents belong to the main window, so the detached window offers none of them. Closing the main window quits the application and closes every discussion window.

Not in the desktop app yet: starting a discussion, composing, sending and agent runs (next increments), tab wrapping and queue badges on the tabs, clickable file citations in messages and the inline discussion rail. Validate with `npm test` in `desktop/` (`blockPlacement.test.ts`, `discussionModel.test.ts`, `transcriptMarkup.test.ts`, `entityCache.test.ts`, `windowRoute.test.ts`), `cargo test -p peer-spec-desktop` (capability test for the discussion window) and `cargo test -p peer-spec-core renderer_protocol`; neither the pane, the card nor the detached window has been checked on screen.

