# Conversations and Review: UI/UX reconstruction reference (native macOS app)

Source of truth for a React/Tauri reimplementation. Paths are relative to `macOS/PeerSpecApp/Features/` unless stated. `File:line` citations refer to the repository state when written. SwiftUI sizes are points (1 pt ~ 1 CSS px). Where SwiftUI uses system defaults (`.controlSize(.small)`, `.font(.caption)`), approximate macOS values are: caption 10, callout 12, body 13, headline 13 semibold, subheadline 11, caption2 ~10 lighter; small controls ~19-20 high.

Screenshots reviewed (all dark mode): `.specs/SPEC-001-local-macos-workbench/evidence/screenshots/` `composer-refinement/*`, `error-presentation/conversation-editor.png`.

---

## 1. Surfaces overview

| Surface | Host | Code |
|---|---|---|
| Discussions pane (list left, thread right) | Slides in from the right in main content; Esc or toolbar button closes | Conversations/DiscussionNavigator.swift:20 |
| Inline discussion card | Floating card under the commented block in the reader | Reader/ReaderDiscussionOverlay.swift:60-150, Reader/DocumentViews.swift:458 |
| Inline chat rail (inline thread list + overview track) | Right edge of reader, floating or docked | Reader/ReaderDiscussionRail.swift:60-240 |
| Detached discussion window | 680x700 window | Conversations/ConversationViews.swift:434 |
| Suggestion (proposal) card | In transcript, after the message that produced it | Review/InlineProposalSuggestion.swift |
| Full review window | 880x680, min 620x420, title "Suggested changes" | Review/ProposalReviewSession.swift:256-260 |
| Reader-placed suggestion actions | Under the changed block in the document | Reader/ReaderProposalFlow.swift:127-170 |
| Recovery blocker notices | Persistent, non-modal | Review/RecoveryBlockerViews.swift |

Shared editor `ConversationEditor` (ConversationViews.swift:45) has presentations `.standard` (navigator, detached window) and `.inline` (card). Vertical stack spacing 8 (standard), 6 (inline) (line 57).

---

## 2. Discussions list (navigator)

Horizontal split. Left pane min 180, initial 260 (divider positioned via AppKit, DiscussionNavigator.swift:91,162); right pane min 340; split min height 400. Left padding 12, right padding 16, vertical spacing 10 (lines 22, 90, 94, 109).

| Element | Spec | Line |
|---|---|---|
| Title "Discussions" | headline | 23 |
| Button row (spacing 8) | `New` (`square.and.pencil`, tooltip "New global discussion") and `Resolve all` (`checkmark.circle`); small, labelled (icon + text). Resolve all tooltip "Resolve all open global/inline discussions in this specification"; disabled while resolving | 24-52 |
| Scope | Segmented control, labels hidden: `Global` / `Inline` (default Global) | 53-55 |
| Status filter | Menu popup labelled "Show": All, Open, Unread, Unattached, Resolved (default Open) | 56-58, 189-199 |
| List | Sidebar-style selectable list; empty: "No discussions" with `bubble.left.and.bubble.right` | 59-77 |
| Footer | Plain button "More discussions" only when the core has another page; selection unchanged on load | 78-88 |

Order is core-owned: newest activity first, unposted composers on top (docs/features/discussions.md). Changing scope/filter reloads page 1. Selecting a thread flips the segment to its scope (127-129).

Row (`DiscussionRow`, 203-290): HStack spacing 8, v-padding 3, selected background accent 16%, radius 5 (243).

| Part | Detail |
|---|---|
| Leading icon | accent; secondary if resolved; orange if unattached/source unavailable (266-275) |
| Line 1 | title, 1 line, fallback "Untitled discussion" (217) |
| Line 2 | caption secondary, 1 line, parts joined by " · ": `Open`/`Resolved`, `Unread`, and for inline `Attached`/`Unattached`/`Source unavailable` (277-289) |
| Trailing (in order) | queue badge, spinner (small 16x16, tooltip "Codex is working"), unread dot (blue 8x8) (225-239) |
| A11y | one combined element: "title, status, Queued position N, Codex is working" (244-245) |

Row icons by kind (256-264): global `bubble.left.and.bubble.right`; inline `text.bubble`; unattached `link.badge.plus`; source unavailable `exclamationmark.triangle`.

Right pane: failure notice on top, then `ConversationEditor` or empty "Choose a discussion" (94-107). Pane disabled while closing/suspended (113).

Queue badge (Agent/QueuedSessionBadge.swift): caption2 monospaced digits medium, secondary, h-pad 5, min 18x18, capsule fill secondary 14%; tooltip "Queued, position N".

### 2.1 Inline chat rail (document side)

(ReaderDiscussionRail.swift)
- Docked column 254 (line 62); floating list width 220; card default width 440 (min 420, resizable; min height 320) (73-76, 109).
- Overview strip: width 28, trailing pad 4, regular material, radius 8, 8% stroke (170-171). Holds toggle (28x28; `sidebar.right` open / `text.bubble` closed; tooltips "Collapse inline chats" / "Show inline chats (N)"), a vertical track with marks (8 wide) showing thread positions in the document, and the unresolved count (caption2).
- List header: menu "Filter inline chats" (width 100: All / Unresolved / Resolved), count (caption), pin toggle (`pin`/`pin.fill`, accent when docked, "Dock inline chats"/"Float inline chats"). Panel: regular material, radius 12 floating (0 docked), 12% stroke, shadow r8 y3 10% (233-240).
- Row: title (2 lines), caption "Line N" / "Lines A-B" + " · Open|Resolved", spinner, 6x6 accent unread dot; selected accent 14%, radius 7 (276-295). Tooltip "Click to open or close. Double-click or Shift-click to show in document."
- Empty: "No inline chats in this document" / "No <filter> inline chats" (callout secondary, pad 12).
- Motion: 0.18 s ease slide from trailing edge + opacity; Reduce Motion -> opacity only (125-131). Esc closes the open chat first, else collapses the rail (136-139).

---

## 3. Discussion header (standard presentation)

ConversationViews.swift:58-137; header controls `.controlSize(.small)`.

| Row | Content |
|---|---|
| Title | Unposted: rounded text field "Title (optional — uses Codex's name when available)". Posted: headline title (max 2 lines, tooltip) + `pencil` "Rename discussion"; rename mode: field "Discussion title" + `Save`/`Cancel` (Enter submits) |
| Actions (one row, stacked if narrow) | left: `Show in document` (`text.viewfinder`, only attached inline threads; "Open this discussion at its passage in the document"). Right: toggle `chevron.left.forwardslash.chevron.right` (Show message source), `doc.on.doc` (Copy complete discussion as Markdown), bordered resolve/reopen icon (`checkmark.circle`/`arrow.uturn.backward`), destructive `trash` (tooltip becomes "Stop the active Codex Ask before deleting this discussion" during a run), `ellipsis` borderless menu |
| `ellipsis` menu | First messages / Next messages (if paged), divider, Copy discussion, Start new agent context ("Keep posted history for the next Ask in a new Codex conversation. No agent starts now."), Open in window (`arrow.up.forward.app`) |
| Source disclosure (inline) | Disclosure "Source: <relative path>" (callout): selected source (monospaced body), "Original revision: ..." caption, status (`link` "Attached to current source" / `link.badge.plus` "Unattached: <reason>" / warning "Source unavailable: ..."), icon buttons `scope` Reveal source (disabled unless attached) and `link.badge.plus` Reattach ("Select a new passage to reattach this discussion") (104-136) |
| Divider | after header (138) |

Unattached reasons (ConversationViews.swift:470-483): "the file's identity could not be verified"; "the file is not the one that was discussed"; "the current source could not be read as valid text"; "the original range is not valid in the saved source"; "the discussed text was removed"; "the discussed text now appears N times"; "the surrounding text changed"; "the passage could not be relocated within the search limit".

### Attachments of selections (anchors)
An inline thread attaches to a rendered source block, not a free text selection. In the reader, hovering a block reveals a 26x26 gutter button (speech bubble + plus, 16 px SVG, stroke 1.8, radius 7, hover tint LinkText 12%, aria-label/title "Start discussion on block", focusable with 2 px outline) (renderer/reader.css:244-345; renderer/renderer.js:814-819). Existing threads are 26x26 markers with a count badge (min 14, 10 px bold, LinkText fill); focused marker is filled LinkText; focused source block gets a 2 px 72% LinkText outline, offset 3, radius 4, 9% tint (reader.css:332-350). The card keeps the exact selected source and original revision as evidence; relocation is core-owned.

Several threads on one block show a tab strip (DocumentViews.swift:545-640): pills caption, h-pad 9, v-pad 5, radius 7, label max 150; selected accent 18% fill + 70% accent border, others primary 5.5%; queue badge; 7x7 unread dot; bordered small `plus` "New discussion on this block". Two layouts: horizontally scrolling with chevron arrows (24 wide, 0.18 s ease-in-out scroll) or wrapped rows (max 112 high). A11y "title, discussion i of n, Queued position N, unread".

---

## 4. Inline discussion card

Reader/ReaderDiscussionOverlay.swift:60-150; DocumentViews.swift:458-515.

| Property | Value |
|---|---|
| Position | x = block left; y = block bottom + 8; tracks scrolling; clipped, not clamped |
| Width | initial min(block width, max(420, 2/3 block width)); resizable by 12 px invisible right-edge handle (arrow keys too; a11y "Discussion width"); width retained per reader |
| Height | content-measured; compact transcript max 250 |
| Surface | window background, radius 12 continuous, 1 px separator 70%, shadow r9 y-2 14% |
| Open animation | y -8 -> 0 in 0.12 s ease-out + fade 0.10 s; none under Reduce Motion |
| Header | h-pad 10, v-pad 7, bg primary 2.5%; close, caption heading ("Line 4"/"Lines 4-9"), Resolve/Reopen, Delete, `ellipsis`; borderless small |
| Body | divider, `.inline` editor with padding 10; Esc closes |

---

## 5. Transcript

Conversations/ConversationTranscript.swift. Native scroll view; content stack h-padding 10, v 4 (35-36); auto-hide vertical scroller. Inline height min(250, content). Reading position (message + offset) retained and restored; opens at bottom; explicit reveals (find, notifications) set it (66-85, 245-260).

Messages are full-width left-aligned cards (not left/right bubbles). Row (`ConversationMessageRow`, 330-425):

| Part | Spec |
|---|---|
| Card | background primary 4.5%, radius 10, outer v-pad 5, a Divider overlay at the top of every message but the first (418-423) |
| Avatar | 24x24 circle (scales with type), accent 14% fill, caption-semibold accent glyph: `person.fill` human, `sparkles` provider; left pad 10, top 8 |
| Header (spacing 6, h-inset 12, top 8) | author callout semibold ("You" or capitalised provider such as "Codex", ConversationSession.swift:550); time caption secondary (short locale time, tooltip medium date + long time, 560-585); spacer; borderless icons |
| Header actions | `doc.on.doc` Copy message ("Copy message as Markdown"; failure "The clipboard could not accept this message."), `arrow.turn.down.right` Copy into worker draft (Single worker only; "Copy this posted input into an editable worker request; no job is submitted"), `ellipsis` Edit comment (only the editable last human message) |
| Body | Rendered Markdown in WebKit (`native-message-body`): padding 0.7em/0.9em, line-height 1.5, transparent bg (renderer/reader.css:66-77); `file.md:723` citations are links to the line. Source mode: read-only monospaced 13, inset 12 |
| Spacing | 5 above/below + divider |

Edit message sheet (ConversationViews.swift:203-231): width 440, pad 16, "Edit message" headline, editor height 110, pad 8, radius 8, text background + separator stroke, notice on error, `Cancel` left / `Save` (prominent) right; not dismissible while saving.

Paging (standard): row with `ellipsis` menu, `arrow.left.to.line` First messages (when paged), spacer, `chevron.right` Next messages (150-180). "More suggestions" small button after the last message when more proposal versions exist.

Empty: standard "No Messages Yet" (`bubble.left`, large dim icon, bold title); inline shows nothing.

Live run (composer area): spinner + status caption; streamed provisional answer in scroll box max 150, selectable, a11y "Codex provisional response" (AgentComposer.swift:49-61). Status labels (11-23): Preparing Codex, Codex is working, Waiting for your answer, Completed, Stopped, Failed, Interrupted, Queued, Applying changes; tooltip "<model> · <effort>". Finished edit run without proposal: `text.badge.xmark` "No changes were suggested" (caption secondary).

---

## 6. Composer

AgentComposer.swift:38-166. Vertical stack, spacing 8 (6 inline). Order: editing receipt (e.g. "Queued · Queue position 1  Run now  Show activity", caption, right aligned, see `composer-refinement/sequential-queued-receipt.png`); recovery blockers; settings failure notice; run status / streamed text / error; question form; pending agent action notice with borderless `Retry agent action` (`arrow.clockwise`, "Retry the retained agent action without posting another comment") and `Retire agent action` (`xmark`, "Discard this retained action and capture a newer one explicitly"); refinement banner `Refining suggestion` (`arrow.triangle.branch`, caption) with `xmark` cancel ("Cancel refinement; keep your draft"); steering lines (caption: "Steering comment #N: ..." 2 lines, "Steering: <status>", `Check steering delivery`); refinement failure; send-unavailable information notice (+ `Show activity` in Agent mode when editing settings missing); text input; control row.

Steering statuses: Queued, Sending, "Delivered to Codex", Rejected, "Delivery uncertain — check before another action" (238-247).

### 6.1 Text input (ConversationViews.swift:308-421, Agent/SkillCompletion.swift:218-247)

| Property | Value |
|---|---|
| Surface | text-background colour, radius 8 continuous, 1 px separator at 75% |
| Font | body 13 |
| Inset | 8 all round (+ ~5 line padding) |
| Height | grows: min 2 lines (1 while skill popup open), max 15 lines then scrolls; height = lines x line height + 16 |
| Placeholder | none; a11y labels "Message"/"Comment" |
| Enter / Shift+Enter | send / newline; never while IME composing |
| Esc | in the Discussions pane dismisses the pane (not during IME or when the popup consumed it) |
| Clipboard | plain text only; mentions copy/paste as canonical Markdown |
| Disabled | while posting/closing |

Drafts autosave from the first non-whitespace char; unsent text survives application errors (`error-presentation/conversation-editor.png`); save failure shows notice + `Retry save`.

### 6.2 Control row (AgentComposer.swift:148-215)

One row (spacing 8): `[Refine/undo] ...spacer... [agent controls] [mode menu] [send]`; when narrow the agent controls move to a second right-aligned row. All small.

| Control | Spec |
|---|---|
| Refine | bordered small "Refine" ("Refine this draft using your global instructions and model"), disabled with empty draft. Running: mini spinner ("Refining prompt") + `xmark` ("Cancel prompt refinement and keep the draft"). Done: `arrow.uturn.backward` "Undo refinement" until draft changes. Result replaces the draft in place (DraftRefinement.swift:72-98) |
| Mode | pop-up showing current mode text: `Comment`, `Ask`, `Agent` (`Submit work` in Single worker); tooltip is the send help; disabled while a message is pending |
| Send | prominent small icon button: `arrow.up` (send), `play.fill` ("Continue conversation" when draft empty and a comment is selected), `stop.fill` ("Stop Codex" during a run). Tooltip "<help> (Enter); Shift–Enter adds a line". Blue ~22x22 pill, dim when disabled |

Mode help text (ConversationSession.swift:15-21, 529-548): Comment "Save a note without starting Codex"; Ask "Post your message and ask Codex to discuss it"; Agent "Post your message and ask Codex to propose changes for review"; queued: "Queue this chat for editing" / "Queue this chat for the specification's worker" / "Update this queued chat without changing its position"; paused: "New edits are paused until existing work finishes or is resolved. Ask remains available."; selected comment: "Ask Codex about the selected comment" / "Ask Codex to propose changes from the selected comment"; active run: "Post and steer the current Codex turn; its discussion or proposal mode stays unchanged".

Agent controls (AgentControls.swift), spacing 6, shown when mode != Comment or a run is active; disabled while discovering, running or closing:

| Control | Spec |
|---|---|
| Edit approval (Agent mode only) | icon-only pop-up: `hand.raised` (Review changes) / `checkmark.circle` (Auto-approve changes); tooltip "Agent edit approval for this session: ..." |
| Model | before discovery: button `cpu` + name ("Choose model"), "Loading models…", tooltip "Load available Codex models". After: pop-up with text (1 line, middle truncation), tooltip "Choose a model for this message"; menu = radio list of model names, divider, `Refresh models` (`arrow.clockwise`) |
| Reasoning | appears when a model is selected; pop-up text capitalised effort ("High", or "Reasoning"); items = model's supported efforts; tooltip "Choose reasoning effort" |

These are standard small macOS pop-up buttons (~19 high, text + tiny chevron: "Comment ˅" in screenshots). Choices autosave per discussion without changing provider defaults.

Info (i) popover (Agent/InfoHelp.swift; used in Settings/Activity, not in the composer): `info.circle` secondary, pad 2; opens on hover and click; arrow bottom; callout text selectable, width 280, pad 12; a11y label=title, hint=details.

---

## 7. Skill completion (type `$`)

Agent/SkillCompletion.swift, SkillCompletionList.swift, SkillCompletionPopup.swift, SkillMentionProjection.swift.

Trigger: caret-local token starting with `$` after start/whitespace, chars letters/digits and `-_:./`; trailing token chars after the caret are replaced too (SkillCompletion.swift:9-25). Catalog is discovered quietly when the composer opens (no loading message); ranking is core-owned and asynchronous; shown results persist until the newest arrives.

| Property | Value | Line |
|---|---|---|
| Container | same-window overlay (not clipped by cards, no layout shift), popover vibrancy, radius 6, 1 px separator 60% | List:19-25, 83 |
| Placement | above field by default (6 gap), below if more room; aligned to caret x (inset 0 if field < 320 else caret x clamped to field width - 300); width = field - inset - 4; clamped to window with 8 margin; hidden if < 24 high | Popup:60-93; Completion:211 |
| Height | min(260, max(54, rows x 48 + 8 + (44 if diagnostics))) | Completion:68 |
| Row | height 46, gap 2, side padding 10; line 1: name (13 medium) left + origin right (caption secondary, max 45%); line 2: description (caption secondary, truncated); tooltip = skill path | List:30-31, 162-194 |
| Selected row | accent-tinted rounded highlight (blue in screenshot) |
| Origin | project name (e.g. "example-storefront") or "Personal"; project skills first |
| Empty | "No matching skills" |
| Diagnostics | caption secondary, max 3 lines, tooltip full, below list (<= 44) |
| Keys | Up/Down wrap; Enter/Tab select (Shift passes through); Esc dismisses until the token changes; while pending, Enter/Tab are consumed so a slow catalog cannot submit | Completion:154-170 |
| Mouse | click selects without moving focus; wheel over popup never scrolls the discussion |
| A11y | table "Skills"; cells are buttons "name, origin. description" |

Chip: the selected token becomes pinned Markdown `[$name](<path#peer-skill=hash>)` + space, displayed as `$name` in accent colour with accent 10% background, tooltip = skill path; editing the name makes it plain text (SkillMentionProjection.swift:11-26). Comment mode only saves it; Ask/Agent activate via structured input; changed/missing skills produce a diagnostic, never a substitute.

---

## 8. Agent question form

Agent/AgentQuestionForm.swift. Container pad 10, radius 8, quaternary 50%. Title (subheadline medium, `questionmark.bubble`): "Answer to continue" / "Answer when ready · agent is continuing" / "Answer requested" / "Retained question". Small nav row: `Previous` (`arrow.left`), "Question i of n" caption, `Next` (`arrow.right`). Option rows: radio icon (`largecircle.fill.circle`/`circle`), label medium + description caption secondary, pad 6, whole row clickable, choosing advances; text field "Your answer"/"Other answer" (Enter advances). Scrolls past 320. Footer: delivery caption, `arrow.clockwise` retry save, `stop.fill` Stop Codex, prominent `arrow.up` "Send answers"/"Post answers" ("Send these saved answers to the current question" / "Post these answers as a comment. This does not start the agent.").

---

## 9. Find in discussion

Conversations/ConversationFind.swift:183-220. Bar above the transcript: rounded field "Find in discussion" (Enter = next), status caption (max 120, 2 lines: "Searching…", "No matches", errors), `chevron.up` Previous match, `chevron.down` Next match, `xmark` Close find; small; auto-focus. Case-insensitive across all pages (100 ms debounce), wraparound, highlights rendered text or Markdown source. Shortcuts: Ctrl+F and Cmd+F; Esc closes Find first. Error "The discussion changed during search. Try Find again."

---

## 10. Notices, empty, loading and error states

`InlineNotice` (App/InlineNotice.swift) is the one non-modal feedback component.

| Property | Value |
|---|---|
| Layout | HStack spacing 8: severity icon, optional bold title, message; callout text, selectable, fully wrapped |
| Box | pad 10, radius 6, bg primary 3.5%, 1 px border = accent 24% (65% in increased-contrast) |
| Error | `exclamationmark.circle.fill`; light rgb(.62,.25,.24), dark rgb(.88,.57,.55) |
| Warning | `exclamationmark.triangle.fill`; light rgb(.53,.37,.16), dark rgb(.85,.69,.43) |
| Information | `info.circle.fill`, secondary |
| Text | always primary; severity also in icon and a11y label "Error: title. message" |

Application banner: notice in scroll (max 150) + borderless `xmark` Dismiss, pad 12, window-background fill (InlineNotice.swift:86-112).

| State | Presentation |
|---|---|
| No discussions | "No discussions" + `bubble.left.and.bubble.right` |
| No selection | "Choose a discussion" |
| No messages | "No Messages Yet" + `bubble.left` |
| Loading transcript | content hidden until all messages are measured; no skeleton |
| Loading models | button text "Loading models…" |
| Loading suggestion | small spinner in the card |
| Posting | composer disabled |
| Run active | status row + Stop |
| Send blocked | information notice with the core's reason beside a non-empty draft |
| Save failure | error notice + `Retry save` |

Wording comes from the core (`WorkbenchErrorPresentation.describe`), which also picks severity.

---

## 11. Review: suggestions (proposals)

### 11.1 Card in transcript (Review/InlineProposalSuggestion.swift)

Container pad 8, bg primary 2.5%, radius 7, 1 px separator stroke, v-margin 4 (84-87).

Header: plain toggle (caption): `chevron.down`/`chevron.right`, title ("Suggestion" or "Applied changes" once accepted), status (Pending/Accepted/Rejected/Conflict, secondary), "· N file(s)"; right: borderless `arrow.up.left.and.arrow.down.right` "Full review" ("Full diff, source and preview"). Starts collapsed when decided or when the core says so; user choice wins; deciding or continuing the discussion collapses again. Decided cards read detail only on expand.

Expanded body: rationale (callout, selectable) -> source notice ("N block(s) accepted" caption; warning "Changed since this suggestion: <paths>. The diff shows non-conflicting changes at their current lines.") -> per file label (`doc.text` + path, caption) and per block a diff box + right-aligned small `Accept` (`checkmark`, "Accept only this changed block") -> decision row (outstanding only): `Refresh` left ("Check current files and recalculate non-conflicting changes"); `Reject` (`xmark`, "Reject this suggestion without changing source files") and `Accept all` (`checkmark`, prominent, "Accept all remaining changes in this suggestion, across all files") right -> `Resolve`/`Reopen` ("Change discussion status without accepting or rejecting source changes") -> warning notice (diagnostic) / error notice. All controls small; disabled controls show the blocker as tooltip.

Blocker texts (Review/ProposalPresentationText.swift:29-37): "This suggestion has already been accepted or rejected."; "A source change for this suggestion is still being applied."; "A source change for this suggestion needs recovery before anything else can be decided."; "No current preview is available. Refresh the suggestion to recalculate it."

Semantics: Accept block applies one block; Accept all applies all remaining across files; Reject keeps already-accepted blocks; Accept never resolves the discussion; posting another message rejects outstanding suggestions (history stays, no controls); Accept binds to the exact previewed bytes, target changes need Refresh. Refinement is started from the composer (`ConversationSession.refine`), the card has no Refine button.

### 11.2 Reader-placed actions (Reader/ReaderProposalFlow.swift:127-170)

Under the changed block: caption "Suggestion", `Full review` icon ("Review all changed files"), spacer, spinner while deciding, `Reject` (`xmark`+text), `Accept all` (text), `Accept` (`checkmark`, prominent, block level), Resolve, notices. Small, v-pad 8; disabled while deciding or when Reject is blocked (a running source operation blocks every decision). Unplaceable suggestions appear in a bar (bar material, rows 72 high: notice + `Full review`) with reasons (ProposalPresentationText.swift:48-73), e.g. "The proposal is based on an older document revision. Refresh the proposal before placing it.", "This suggestion exceeds the inline content limit. Review its exact source in full review."

### 11.3 Diff presentation (Review/ProposalDiff.swift:116-195)

Monospaced system font (inline 12, full review 13, zoom 10-28), read-only selectable, horizontal scroller auto-hide, inset 12, find panel on. One text row per line:

`<before# %5d> <after# %5d> <sign> <text>[  ⏎ CRLF | no newline]`

| Kind | Sign | Text colour | Row background |
|---|---|---|---|
| Context | space | label | none |
| Removed | `−` (U+2212) | systemRed | red 16% |
| Added | `+` | systemGreen | green 16% |

Two line-number gutters (original numbers), distant passages as separate blocks, line endings visible, whole-line backgrounds (no word-level). Inline block height = min(180, max(56, rows x 18 + 24)). A11y "Proposal line diff. Plus marks added lines and minus marks removed lines." Diff is core-computed (2 MiB doc limit, 250 ms budget, broader replacement blocks when hard).

### 11.4 Full review window (Review/ProposalReviewView.swift)

Window 880x680, min 620x420, content pad 14, spacing 10; cannot close during a decision.

| Region | Spec |
|---|---|
| Header | status label + icon headline (Pending `doc.badge.ellipsis`, Accepted `checkmark.circle`, Rejected `xmark.circle`, Conflict `exclamationmark.triangle`); "N files" caption when > 1; spacer; "Revised suggestion" caption if it has a predecessor; 8-char id (caption monospaced, selectable) |
| Rationale | up to 4 lines, tooltip full |
| Selectors | file popup (relative paths), segmented view: Changes, Before, After, Current (only when a current file exists), Preview (only with rendered HTML), zoom group `minus.magnifyingglass`/`plus.magnifyingglass` (Cmd-, Cmd+; step 1; default 13) |
| Content | Changes = scrollable per-block diff with per-block Accept (when not decided); Before/After/Current = exact source; Preview = rendered after document (assets: "Assets are not included in this proposal preview. Exact source remains available."); framed by a 1 px separator rectangle |
| Fallbacks | "Large Comparison" (`doc.on.doc`) with core diagnostic; "Current file is not UTF-8" (`doc.badge.ellipsis`, "The original bytes are retained. This text view cannot decode them."); "No current file" (`doc.badge.minus`, "The file was absent when the conflict was recorded."); spinner while computing |
| Footer | spinner left while deciding; right: `Reject` (`xmark`), `Refresh`, `Accept all` (`checkmark`, prominent); hidden once decided |

Selection resets to first file + Changes when the proposal changes.

---

## 12. Confirmation dialogs

| Dialog | Text | Buttons |
|---|---|---|
| Delete discussion (native alert sheet, warning; Conversations/DiscussionDeletion.swift:25) | Title `Delete “<title>”?` (or "untitled discussion"). "This <global/inline> discussion's N messages and M drafts will be deleted. Source files stay unchanged. Retained history: X agent runs, Y suggestions, Z source operations." | `Delete` (destructive), `Cancel` |
| Delete unposted draft | "This unposted <scope> draft has no posted messages. Source files stay unchanged." | same |
| Deleted elsewhere | "Close deleted discussion?" "This <scope> discussion has already been deleted. Close its remaining editors and discard any input still shown here? Source files stay unchanged." | `Discard and close` (destructive), `Cancel` |
| Recovery action (confirmation dialog, RecoveryBlockerViews.swift:67) | section 13 | action (destructive role for Revert/Discard), `Cancel` |
| Quit with work in flight (docs/features/agent-and-proposals.md) | lists running work | `Keep working`, `Stop sessions and quit` / `Quit anyway` |
| Run now (Sequential) | conflict warning (`composer-refinement/sequential-run-now-warning.png`) | |

---

## 13. Recovery blockers

Review/RecoveryBlockerViews.swift, RecoveryBlockerText.swift. Persistent, never modal, grouped by scope (specification top of reader, project overview, discussion composer). Per blocker: warning `InlineNotice` (title + core diagnostic + guidance), optional error notice "The action did not finish", row of bordered small action buttons, `Show activity` for Activity-only blockers, mini spinner while resolving. Badge on catalog rows: orange `exclamationmark.triangle.fill`, "Needs recovery. Select it to review the options."

| Blocker | Title | Guidance | Actions |
|---|---|---|---|
| Partly applied | "Source change partly applied" | "Some files of an accepted change were installed before it was interrupted. Complete the change, revert it, or keep the files as they are and release the specification." | Complete, Revert, Abandon (keep files) |
| Unobservable | "Source change needs a decision" | "Peer Spec cannot tell which files were installed. You can keep every file as it is and release the specification." | Abandon (keep files) |
| Creation failed | "Specification creation failed" | `Creating "<dest>" did not finish. Discard the failed creation to clear this notice.` | Discard |
| Run unrecovered | "A Codex run could not be recovered" | "Peer Spec tries to recover it again at the next launch. Open Activity to see the state of the request." | Show activity |
| Queue not restored | "The editing queue could not be restored" | "The queue stays paused. Open Activity to review it, then resume it when you are ready." | Show activity |

Confirm titles: "Complete this source change?", "Restore the original files?", "Keep the files and release the specification?", "Discard this failed creation?". Bodies state exact disk effects (RecoveryBlockerText.swift:123-139): Complete installs remaining files; Revert swaps installed files back and removes temp files; Abandon touches no file, may leave mixed content, "This cannot be undone."; Discard removes only the private staging folder holding only the generated README.md. A refused action keeps its notice with the core's reason.

---

## 14. Tokens summary

| Token | Value |
|---|---|
| Radii | 5 row selection; 6 notice, skill popup; 7 suggestion card, tabs; 8 composer input, question form, edit box; 10 message card; 12 inline card, rail |
| Paddings | message header inset 12; transcript h 10; composer inset 8; notice 10; suggestion 8; inline editor 10; pane 12 left / 16 right; full review 14 |
| Surfaces | message primary 4.5%; suggestion primary 2.5% + separator; notice primary 3.5% + tinted border; card header primary 2.5%; selected row accent 16-18% |
| Dots | unread blue 8 (list), accent 7 (tabs), accent 6 (rail) |
| Control size | small everywhere in composer, headers, review actions |
| Motion | all animations skipped/reduced under Reduce Motion |
| Dark mode | semantic colours; notice accents have explicit dark variants |

---

## 15. Keyboard and accessibility

| Input | Action |
|---|---|
| Enter / Shift+Enter | send / newline |
| Esc | skill popup, then find, then discussion pane/card; rail closes chat before collapsing |
| Up/Down, Enter/Tab | skill popup |
| Ctrl+F, Cmd+F | find in discussion |
| Cmd-, Cmd+ | zoom diff (full review) |
| Left/Right on card edge handle | resize inline card |
| Click / double-click or Shift-click rail row | open/close / show in document |

Accessibility: every icon button has label + tooltip; rows are single combined elements with status; notices announce severity; stable identifiers (`composer-mode`, `post-comment`, `stop-codex`, `codex-model-picker`, `codex-reasoning-picker`, `accept-block-<id>`, `suggestion-toggle-<id>`, `discussion-find`); Dynamic Type for avatar and body inset; skill popup exposes table/button roles.

---

## 16. Animation inventory

| Element | Animation |
|---|---|
| Inline card open | y -8 -> 0, 0.12 s ease-out, fade 0.10 s |
| Rail list/card toggle | 0.18 s ease-in-out slide from trailing + opacity |
| Rail card selection | 0.18 s ease-out |
| Tab arrows | 0.18 s ease-in-out scroll |
| Discussions pane | slide from right |
| Suggestion expand/collapse | none (instant) |
| Spinners | indeterminate small/mini |

---

## 17. Icon inventory

| SF Symbol | Meaning | Phosphor (regular) | Lucide |
|---|---|---|---|
| square.and.pencil | New discussion | note-pencil | square-pen |
| checkmark.circle | Resolve / auto-approve | check-circle | circle-check |
| arrow.uturn.backward | Reopen / undo refinement | arrow-u-up-left | undo-2 |
| bubble.left.and.bubble.right | Global discussion | chats | messages-square |
| bubble.left | No messages | chat | message-square |
| text.bubble | Inline discussion | chat-text | message-square-text |
| link.badge.plus | Unattached / reattach | link-break | unlink |
| link | Attached | link | link |
| exclamationmark.triangle(.fill) | Warning / source unavailable / needs recovery | warning | triangle-alert |
| exclamationmark.circle.fill | Error | warning-circle | circle-alert |
| info.circle(.fill) | Info | info | info |
| person.fill | Human avatar | user | user |
| sparkles | Agent avatar | sparkle | sparkles |
| doc.on.doc | Copy | copy | copy |
| pencil | Rename | pencil-simple | pencil |
| trash | Delete | trash | trash-2 |
| ellipsis | More actions | dots-three | ellipsis |
| chevron.left.forwardslash.chevron.right | Message source | code | code-xml |
| arrow.up.forward.app | Open in window | arrow-square-out | external-link |
| text.viewfinder | Show in document | crosshair-simple | scan-text |
| scope | Reveal source | crosshair | crosshair |
| arrow.left.to.line | First messages | arrow-line-left | arrow-left-to-line |
| chevron.right / chevron.left | Next / scroll tabs | caret-right / caret-left | chevron-right / chevron-left |
| chevron.down / chevron.up | Expand, find next/prev | caret-down / caret-up | chevron-down / chevron-up |
| arrow.up | Send | arrow-up | arrow-up |
| stop.fill | Stop Codex | stop | square |
| play.fill | Continue conversation | play | play |
| arrow.clockwise | Retry / refresh | arrow-clockwise | rotate-cw |
| xmark | Cancel / reject / close | x | x |
| checkmark | Accept | check | check |
| arrow.triangle.branch | Refining suggestion | git-branch | git-branch |
| cpu | Model | cpu | cpu |
| hand.raised | Review changes approval | hand-palm | hand |
| arrow.up.left.and.arrow.down.right | Full review | arrows-out-simple | maximize-2 |
| doc.text | File in diff | file-text | file-text |
| doc.badge.ellipsis | Pending / not UTF-8 | file-dashed | file-clock |
| doc.badge.minus | No current file | file-minus | file-minus |
| text.badge.xmark | No changes suggested | list-x | list-x |
| plus.magnifyingglass / minus.magnifyingglass | Zoom | magnifying-glass-plus / -minus | zoom-in / zoom-out |
| plus | New discussion on block | plus | plus |
| questionmark.bubble | Agent question | chat-circle-dots | message-circle-question |
| arrow.left / arrow.right | Question nav | arrow-left / arrow-right | arrow-left / arrow-right |
| circle / largecircle.fill.circle | Radio | radio-button / circle | circle / circle-dot |
| pin / pin.fill | Dock rail | push-pin | pin |
| sidebar.right | Collapse rail | sidebar-simple | panel-right |
| gutter SVG (custom) | Start discussion on block | chat-circle-text | message-square-plus |

---

## 18. Reconstruction checklist

- Keep Comment/Ask/Agent semantics, tooltips, and the single send/continue/stop button; never send on Enter during IME composition.
- Textarea: 2-15 line auto-grow, 8 px padding, radius 8, 1 px separator at 75%.
- Skill popup: window-level layer, above/below rule, 46 px rows + 2 gap, max 260, never steals focus.
- Messages: full-width cards with 24 px avatar, name + time, always-visible borderless icons.
- Suggestions: collapsible; decision availability and blocker text come from the backend, not computed in the UI.
- Diff: monospace, two line-number gutters, red/green 16% row backgrounds, visible line endings.
- One notice component with icon + text; destructive actions get exact-scope confirmations.

---

## 19. UX improvement opportunities (suggestions only, not current behaviour)

1. Message actions are always visible on every card; consider revealing on hover/focus (keeping keyboard focus) to cut noise.
2. The composer has no placeholder; add mode-specific placeholders ("Add a note", "Ask about this", "Describe the change").
3. Send is an up arrow in every mode; show the mode on the button (label on wide layouts) and style Stop distinctly.
4. Suggestion cards cannot start a refinement directly; add a `Refine` action next to Reject.
5. Diff could add intra-line highlights, collapsible context and a side-by-side mode on wide windows; add a non-colour cue beyond the sign column and tune the 16% tints for light theme.
6. Info popovers open on hover and click, which is hard to dismiss; use click/focus with Esc.
7. Skill popup: add a key-hint footer, highlight the matched substring, hover highlight.
8. Discussions list: show last-activity time and a one-line preview; the unread dot alone is easy to miss.
9. Add a short explanation (i) for reasoning effort and show the effective model in the send tooltip.
10. Transcript is blank until all messages are measured; use a skeleton or progressive render.
11. "Resolve all" has no confirmation although it touches every page; confirm with a count.
12. Recovery: list which files were installed before a destructive Revert/Abandon choice.
13. Add keyboard shortcuts for Accept all / Reject / next block in full review, and Cmd+Enter as alternate send.
