# SPEC-015 — Desktop app redesign (V1)

Status: **Requirements drafted 2026-10-11 for the user's review. Not approved, not authorized.** Built from the
redesign proposal and prototype in [desktop/design/v1-redesign](../../desktop/design/v1-redesign/proposal.md) and the
user's decisions recorded below, made while reviewing the prototype on 2026-10-11. Live prototype (private to its owner, comments
go to Claude): [private design reference removed]; the same page is
[desktop/design/v1-redesign/index.html](../../desktop/design/v1-redesign/index.html) in the repository. Design and tasks are drafts beside
this file; implementation starts only after the user approves the requirements and authorizes a task.

## Outcome and scope

The Tauri desktop app keeps every capability it has and becomes calmer and faster to work in: one navigator on the
left, the document in the middle, discussions in a pinnable panel on the right; comments can target a word, an
element or a selection; agent work is visible as state on discussions and as steps inside threads; Settings is a full
page; sharing a specification on the network (SPEC-009) has a home in the title bar.

In scope: the Tauri interface (`desktop/`), the core preferences it needs, and the renderer protocol additions for
comment targeting. Out of scope: three-way merge and partial acceptance (`todo.txt`, a separate specification), new
providers (SPEC-010), the updater (SPEC-013), the native macOS app (it adopts this later, as with SPEC-014).

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| [SPEC-008](../SPEC-008-tauri-desktop/requirements.md) | Background. Its desktop shell, design system and contracts stay; this specification changes layout and presentation. |
| [SPEC-014](../SPEC-014-chat-first-discussions/requirements.md) | Background. Home, project discussions, creation proposals and the inbox groups stay. D9 (Document and Discussions as two whole views) is superseded by D1 here. |
| [SPEC-009](../SPEC-009-lan-collaboration/requirements.md) | Its sharing features get their interface here (REQ-093). Agents stay local (D4). Per-contributor auto-accept (Q3) would change SPEC-009 REQ-019.2 and needs its own reviewed change. |
| [SPEC-012](../SPEC-012-session-context-provider-usage/requirements.md) | The context meter (REQ-095) presents SPEC-012's context and account-limit data under its honesty rules. |

## Decisions

### Recorded with the user — 2026-10-11 (prototype review)

| ID | Decision |
|---|---|
| D1 | Discussions move to a **pinnable panel on the right** of the document, like the macOS app's rail; no second navigation column on the left. The full-width view remains as Expand thread. |
| D2 | Agent edits keep both modes; **at the same time stays the default** and one at a time stays available per specification. The design is not built around a single worker. Questions (Ask) always run right away, in either mode. |
| D3 | Agent state is shown **on the discussion rows** in words, not in a separate agent tab. |
| D4 | **Everyone uses their own local agent**, in shared sessions as well. Nobody runs work on another person's agent; a guest's edit arrives as a proposal for the host. |
| D5 | **Settings is a full page** that takes the whole window, title bar included, with no workspace controls. |
| D6 | Home and the project page have **no Comment / Ask / Edit control**: everything typed there goes to the agent, which may answer or draft a new specification. |
| D7 | Project actions live in the navigator's **per-project ⋯ menu**; the project page header stays minimal. |
| D8 | The interface says **"agent"**; the provider is named only in Settings › Agent. |
| D9 | Comment targeting uses a **pointer mode chosen with C, A or E**, shown as a minimal control (comment icon plus three key caps, blue when active), with native cursors (text cursor over words, a small "+" over blocks) and no mode names. |
| D10 | The wording is **"auto-accept"** (not "apply without review"). The host wants to auto-accept a contributor's changes (see Q3). |
| D11 | Reading font, size, line width and line spacing are **user settings**. |
| D12 | Which models and reasoning levels appear in pickers is an **advanced setting**, collapsed by default. |
| D13 | Agent questions keep the **vertical option list** of today's form. |
| D14 | Status uses **coloured text and at most one dot per row**, never filled pills; unread is a bolder title. |
| D15 | The navigator has a **collapse-all / expand-all** button. |
| D16 | Add a third per-specification agent mode, **One session**: every question and edit in the specification goes, in order, to one long-lived session on the side that keeps its context. The user wants to test whether it saves context and tokens for simple specifications. It complements D2; it does not replace the default. |

### Open questions for the user

| ID | Question | Proposed default |
|---|---|---|
| Q1 | Retire the inline discussion card so each thread has one home (the panel)? | Yes. |
| Q2 | Persist reading positions and recent specifications across restarts (SPEC-008 DR-20)? | Yes, last 200 documents, in `presentation.json`. |
| Q3 | Allow the host to auto-accept a contributor's changes, per person and per session? SPEC-009 REQ-019.2 allows only host acceptance. | Yes, off by default, with provenance and revert; needs a SPEC-009 amendment. |
| Q4 | Replace Alt shortcuts (Ctrl+Alt+S, Ctrl+Alt+F) with Ctrl+B and Ctrl+Shift+F? | Yes. |
| Q5 | Add a read-only code peek for repository citations? | Yes, bounded core read with agent-read containment. |
| Q6 | Evaluate the Agent Client Protocol as the provider layer before SPEC-010 builds a Claude Code adapter? | Yes, as a short core investigation outside this specification. |
| Q7 | Add named agents (for example `@spec-refiner`, `@reviewer`): project or personal files with instructions, model, allowed actions and skills, each keeping its own session per discussion (or per specification in One session mode)? | Yes, as a later increment after REQ-091 and REQ-099: two built-ins (`@agent`, read-only `@reviewer`), files in `.peerspec/agents/` in a Claude Code subagent-compatible format, a short @ list with descriptions. |

## Terms

- **Navigator**: the left column of projects and specifications.
- **Discussions panel**: the right column holding the discussion list and one open thread.
- **Pinned / unpinned**: a pinned side column takes layout width; an unpinned one slides over the content on demand.
- **Pointer mode**: the state entered with C, A or E in which the pointer targets a word, an element or a selection for a new comment, question or edit request.
- **Target**: what a new discussion is anchored to: a word, a selection, or an element (paragraph, list item, heading, table cell, code block, diagram).
- **Work steps**: the provider-reported steps of an agent turn: reasoning summary, reads, searches, commands, edits.

## Requirements

### REQ-086: One navigator, discussions on the right

1. The window SHALL show the navigator on the left, the document in the middle and the Discussions panel on the right. The Document | Discussions view switch SHALL be removed (D1).
2. The navigator and the Discussions panel SHALL each be pinned or unpinned. An unpinned navigator SHALL open over the content on the shortcut, its toolbar button, or a 300 ms hover at the window's left edge, and close on Escape, outside click or focus leaving it. An unpinned panel SHALL float over the document's right side.
3. WHEN the window is too narrow to keep the document at least 560 px wide, the app SHALL temporarily narrow the panel to 300 px, then the navigator to 200 px, then unpin the navigator, then float the panel, and SHALL restore them in reverse order as space returns, without changing the saved pin preferences.
4. Expand thread SHALL let the open thread take the document area; Escape or the same control SHALL restore it.
5. Pinned states, widths, and whether the panel is open SHALL persist through the core's presentation preferences and survive restart.

### REQ-087: A quieter navigator

1. Project headers SHALL show the project name only, a trailing ⋯ menu on hover, focus or selection, and a small caret on hover that stays visible while collapsed; a collapsed project SHALL show its specification count (D7).
2. Specification rows SHALL be single lines with at most one trailing state mark: amber dot (needs you), blue dot (changes to review) or spinner (agent working). Counts and wording SHALL appear in the tooltip (D14).
3. Selecting a specification SHALL NOT add document rows to the navigator.
4. The project ⋯ menu SHALL offer New specification…, Open project page, Branches and worktrees…, Specification locations…, Visible specifications…, Rename…, trust, Reveal in the file manager and Close project.
5. The navigator header SHALL offer collapse all / expand all; the expanded state SHALL persist (D15).

### REQ-088: Title bar and document bar

1. The title bar SHALL hold the navigator toggle, an app menu (Settings, Git branches and worktrees, Add project, Quit) on Windows and Linux, the breadcrumb (project › specification switcher), a search field that opens the command palette, the agent status button, sharing controls when collaboration is on, the panel toggle and the window buttons.
2. The specification switcher SHALL offer a filter, the project's specifications with their state marks, recent specifications from other projects, and project actions.
3. A document bar under the title bar SHALL hold the document tabs, the Documents pop-up, the comment control, Read | Source, zoom and the View menu.
4. No title-bar or document-bar item SHALL wrap; as width shrinks the search field SHALL shorten (minimum 120 px), the agent status SHALL shorten to counts, then the specification name SHALL truncate.
5. Settings SHALL be reachable while the navigator is hidden.

### REQ-089: Discussions panel and list

1. The panel SHALL list a specification's global and anchored discussions in one list, grouped Needs you then Open, with Resolved behind the status filter, and a place filter (all places, this document, whole specification).
2. Each row SHALL be at most two lines: title and age; then either the agent status in words or the last message, with the place (requirement, file or "Whole spec", and "Private") at the right.
3. Agent status SHALL read in words, for example "Waiting for your answer", "3 changes to review", "Editing requirements.md · 0:12", "Answering · 0:42", "Waits for the REQ-076 edit", "Edit queued · next", or for another person "Ana's agent is answering" (D3).
4. Opening a row SHALL show the thread in the panel with back navigation; Escape SHALL return to the list with the row focused.
5. The panel's ⋯ menu SHALL hold this specification's agent mode (separate sessions with edits at the same time, separate sessions with edits in order, or one session; REQ-099), Auto-accept edits (showing whether it follows the app default), Resolve all… and Edit history… (D2, D10).
6. Selecting a thread anchored in another file SHALL switch the document tab and scroll to the passage.

### REQ-090: Comment anywhere

1. The gutter "+" control SHALL be replaced by pointer mode: C, A or E with nothing selected SHALL enter comment, ask or edit pointer mode; the active key again or Escape SHALL leave it (D9).
2. In pointer mode, hovering a word SHALL target the word, hovering empty space inside an element SHALL target the smallest element, and dragging SHALL target the selection. One highlight box SHALL glide between targets (110 ms) and only fade under reduced motion. The pointer SHALL be the text cursor over words, a small "+" over blocks and the normal pointer over diagrams and code.
3. With text selected outside pointer mode, a small bar SHALL offer Comment (C), Ask (A) and Edit (E).
4. Choosing a target SHALL open a floating composer at it in the chosen mode, with the standard send button; Alt+1/2/3 SHALL switch mode inside any composer.
5. Every target SHALL be anchored through the existing rendered-selection resolution as a passage range (or a whole diagram), with no change to anchor storage.
6. Anchored discussions SHALL appear in the text as the starter's avatar pin at the end of the range, with a quiet tint and underline on the range, and a stronger tint for the open thread.

### REQ-091: Agent work visible

1. The title bar SHALL show one agent status button ("3 need you · 3 running") opening Agent work across projects; the counts SHALL use one definition of "needs you" everywhere.
2. Each agent reply SHALL begin with a collapsible work line summarising duration and steps; expanded, it SHALL list the provider-reported reasoning summary, reads, searches, commands and edits. While running it SHALL show elapsed time and the steps as they arrive. Nothing SHALL be shown that the provider did not report.
3. Agent questions SHALL show options stacked vertically with number keys, a free-text option and question navigation (D13), answerable from the thread, Home and Agent work.
4. A request SHALL run on the sender's own agent; its answers and questions SHALL go to the sender in that thread (D4).
5. Addressing the agent SHALL use one mention, `@agent`, which always means the sender's own agent; there SHALL be no way to address another person's agent. Where it runs SHALL follow the specification's agent mode: in separate sessions it continues that discussion's session; in One session it joins the sender's one session (REQ-099). WHILE the mode is One session, the composer SHALL show the destination and place in line next to send.
6. Pointer modes A and E and the Ask / Edit mode SHALL address the agent without a mention; on Home and the project page every message addresses the agent (D6).
7. Agent replies in a thread SHALL carry their owner's mark (initials and colour) and "for <name>", so several people's agents in one thread stay distinguishable.

### REQ-099: One session mode

1. The user SHALL be able to choose One session as a specification's agent mode, and as the default for new specifications in Settings › Agent › Edits (D16).
2. WHILE a specification is in One session mode, every Ask and Edit submitted from any of its discussions SHALL be delivered, in submission order, to one persistent agent session for that specification and that person; no other session SHALL run for that specification's questions or edits.
3. Each answer, clarifying question and proposal SHALL be posted to the discussion its request came from and attributed to that request; the session's other discussions SHALL NOT receive it.
4. Discussion rows SHALL show the request's place in the session ("In session · editing requirements.md", "In session · 2nd in line"), and the list SHALL show a strip with the session's current request, queue length, context meter and the mode menu.
5. The session SHALL keep its context between requests until the user compacts it, starts it fresh, or changes the mode; Compact and Start fresh SHALL be available from the strip's context meter (SPEC-012 rules apply).
6. Stopping the current request SHALL NOT discard queued requests; removing a queued request SHALL be possible until the session has read it.
7. In a shared session (SPEC-009) each person's One session SHALL run on their own agent (D4).
8. Switching mode while requests are queued SHALL keep them and run them under the new mode; switching while a request runs SHALL take effect after it finishes.

### REQ-092: Review in the document

1. Pending changes SHALL show inline in the document with Accept and Reject; a review bar SHALL show position and count.
2. J / K SHALL move between changes and A / R SHALL accept or reject the focused change while focus is in the document; Ctrl+Z SHALL undo the last decision while its 5-second notice shows.

### REQ-093: Sharing (SPEC-009 interface)

1. WHILE collaboration is enabled, the title bar SHALL show Share; while sharing it SHALL show present people's avatars and read "Shared".
2. The Share popover SHALL show join requests with the pairing code and Admit / Decline, people with roles, visible nearby, join mode, Copy invitation link and Stop sharing.
3. A person reading in the session SHALL show as a named bar beside the block they read; selecting it SHALL follow them.
4. While sharing, New discussion SHALL offer shared or private; private rows SHALL say "Private".
5. A guest's edit SHALL arrive as a proposal shown in the shared thread and the document, accepted or rejected by the host (D4). IF Q3 is approved, the host MAY auto-accept a named contributor's changes for the session, with provenance and revert.
6. Home SHALL list nearby sessions under "Shared with you" with Join.

### REQ-094: Settings

1. Settings SHALL be a full page with its own title bar (Back, title, window buttons), section list and search (D5).
2. Sections SHALL be General (appearance, reading, collaboration), Agent (provider, default models, models, edits, safety), Prompts, Storage and diagnostics, About.
3. Reading SHALL offer font, size (12–22 px, default 15), line width and line spacing, with a live preview, applied to documents and messages (D11).
4. Agent › Models SHALL list the provider's models, each with a show toggle and its reasoning levels as chips, and SHALL choose which models and reasoning levels appear in pickers; at least one of each SHALL stay shown; a picker with one choice SHALL render as plain text (D12).
5. Agent › Edits SHALL hold Auto-accept agent changes, conflict handling and the default edit mode for new specifications.
6. Per-specification options SHALL NOT appear in Settings.

### REQ-095: Context meter

1. Every agent composer SHALL show a small pie of the discussion's last reported context use; selecting it SHALL show tokens used of the window, the approximate percentage, model and report time, Compact now, and account limits as reported with reset times and Refresh limits (SPEC-012).
2. Unknown values SHALL show as unavailable, never zero or estimated.

### REQ-096: Home and project page

1. Home SHALL show the start composer (project chooser, model, send; no mode control, D6), Needs you with the one action that resolves each item, Working with Stop, Continue (recent specifications) and Shared with you.
2. The project page SHALL show the name, path and the project ⋯ menu, the project composer, the specification list with state marks, and project discussions with creation proposals.

### REQ-097: Visual system and motion

1. Text roles SHALL meet 4.5:1 contrast; reader prose SHALL default to 15 px; UI captions SHALL be at least 12 px.
2. Colour, radius, elevation and z-index SHALL come from tokens only.
3. Icons SHALL appear only for state, non-Markdown kinds and icon-only buttons with tooltips; tooltips SHALL appear on hover after 500 ms and on keyboard focus.
4. Panel moves SHALL animate with the content using transform only (FLIP) in 200 ms, lay out the document once, be reversible mid-way and be instant under reduced motion.
5. The document's scroll bar SHALL be replaced by an overview track showing the visible part, discussion marks by state, changes and readers.

### REQ-098: Performance

1. A composer keystroke SHALL re-render only the composer.
2. A specification's anchors SHALL load in one core read.
3. Divider drags SHALL not set React state per pointer move.
4. Panel transitions SHALL not force layout inside animation frames.

## Acceptance scenarios

| ID | REQ | Given | When | Then |
|---|---|---|---|---|
| SCN-296 | 086 | A 1200×800 window with both columns pinned | The user opens a thread | The document stays visible beside the panel at ≥ 560 px |
| SCN-297 | 086 | Both columns pinned | The window narrows to 1100 px | The navigator unpins temporarily; widening restores it; saved pins unchanged |
| SCN-298 | 087 | Three expanded projects | The user selects collapse all | All projects collapse with their counts; a restart keeps them collapsed |
| SCN-299 | 089 | Edit mode one at a time, two edits submitted | The list renders | One row reads "Editing …", the other "Edit queued · next"; questions are never queued |
| SCN-300 | 090 | Reading, nothing selected | The user presses A, hovers a word and clicks | A composer opens in Ask mode anchored to that word; the anchor round-trips through rendered-selection resolution |
| SCN-301 | 091 | An agent turn running | Steps arrive | The work line shows elapsed time and the steps; on completion it collapses to the summary |
| SCN-302 | 093 | A shared session with a guest | The guest's agent proposes changes | The host sees "<name>'s agent proposed N changes" and accepts or rejects them; the guest's questions never reach the host |
| SCN-303 | 094 | Models shows only Astra at Low | A composer opens | The model control reads "Astra · Low" as plain text |
| SCN-305 | 099 | One session mode, an edit running | The user asks a question in another discussion | The question queues in the same session, the row reads "In session · 2nd in line", and the answer is posted in the asking discussion |
| SCN-306 | 099 | One session mode with three answered requests | The user opens the strip's context meter and compacts | The session keeps running with a smaller reported context; history stays |
| SCN-304 | 095 | No usage reported yet | The user opens the context meter | Fields show unavailable, not zero |

## Out of scope

Three-way merge and partial acceptance; new providers; the updater; macOS native adoption; multi-person editing of
the same text; plugin marketplaces.
