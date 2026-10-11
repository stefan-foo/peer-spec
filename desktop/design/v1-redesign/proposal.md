# Peer Spec desktop V1: product and UX/UI refinement proposal

Design proposal, 2026-10-11. **Not authorized for implementation.** Nothing here changes code, contracts or
specifications. The interactive prototype and observations are in [index.html](index.html). Implementation needs
the user's decisions in section 10, then a specification (suggested: SPEC-015) that adopts the approved requirements.
Published prototype: [private design reference removed] (private to its owner). Specification:
[SPEC-015](../../../.specs/SPEC-015-desktop-app-redesign/requirements.md).

The proposal builds on the existing design system (`desktop/DESIGN.md`) and the earlier decisions in
`desktop/design/*.md`. Where it reverses a user decision, section 10 names the decision.

## 0. How this was produced and what it rests on

| Source | What was used |
|---|---|
| The real React interface, run in Chromium on Linux | Captured at 1440×900 and 1200×800, light and dark: Home, the tree, the reader, the Discussions view, Agent status, the palette, all 7 Settings pages, the hidden sidebar. The Tauri host was replaced by an IPC stand-in (scratch only, not committed) that returns example data from this repository's own `.specs/SPEC-014`. The core's Markdown renderer was replaced by a small stand-in, so document typography is close but not exact. |
| Code reading | `desktop/src` layout, CSS tokens, icons, contexts, frame messaging, settings pages. |
| Documents | `docs/features/*`, `desktop/DESIGN.md`, `desktop/design/*.md`, `desktop/design/swift-reference/*`, SPEC-008, SPEC-014, `todo.txt`. |
| External guidance | WinUI motion timing (83/167/250 ms, `cubic-bezier(0,0,0,1)` enter), Vercel Web Interface Guidelines (animate transform/opacity, interruptible, reduced motion, virtualize long lists, `aria-live`), Anthropic's frontend-design skill (avoid default looks, restrained motion, one or two typefaces), NN/g response-time limits (0.1 s / 1 s / 10 s). Apple HIG and Fluent 2 pages could not be fetched from this environment; statements about them are marked as general knowledge. |

Evidence labels used below: **Observed** (seen in a capture), **Code** (read in source), **Doc** (stated in project
documents), **Assumed** (not verified, needs a check in the real app).

Preview artifacts that are **not** findings: Windows caption buttons are absent in the captures (the stand-in has no
window), the Agent status popover was empty while the Discussions tab said "5 need you" (the stand-in returned an empty
bell), and a Prompts page error ("located is not iterable") came from an unmocked command.

## 1. Summary

Peer Spec's job is one loop: **read a specification, question or change part of it with an agent, review what comes
back, accept it into the file.** The current desktop app has every piece of that loop, built carefully (keyboard
support, ARIA, a sound change feed, token adoption), but the pieces are spread over too many surfaces and the layout
works against reading.

Six moves for V1:

1. **One navigator on the left, discussions on the right.** Bring back the macOS app's pinnable discussion rail as a
   right-hand Discussions panel that sits beside the document (pinned) or over it (floating). It holds the list and the
   open thread. The full-width Discussions mode stays only as "Expand thread". This removes the second left column.
2. **A quieter navigator.** Single-line rows, no repeated folder and file icons, no path line, no document rows under
   the selected specification (documents live in the document bar). Pin or unpin it; unpinned it slides over the
   content on demand.
3. **A title bar that does one job.** Breadcrumb and switcher on the left, search and agent activity on the right. The
   document tabs and Read/Source move to a document bar above the text.
4. **Motion and persistence that make the window feel solid.** Panels animate with the content (no jump), and every
   layout choice survives a restart.
5. **Agents as delegated work, not chat.** One Agent work view (needs you, ready for review, working, done), questions
   answered inline, optional plan-first, provenance on every change, built on AGENTS.md, Agent Skills and the
   spec-driven conventions people already use (section 3.4).
6. **Settings as a page, organized by what people change.** Five sections instead of seven, specification options moved
   to the specification, one place to choose models.

## 2. Current-state audit (prioritized by impact)

Severity: **P1** blocks or slows the core loop for everyone; **P2** confusing or inconsistent, worked around;
**P3** polish and debt.

### 2.1 Navigation and layout

| ID | Sev | Finding | Evidence |
|---|---|---|---|
| A-01 | P1 | Two navigation columns on the left. In the Discussions view the 310 px project sidebar sits beside a 300–340 px discussion list, so 610–650 px of the window is navigation. At 1200×800 the open thread gets about 590 px. | Observed (`c-discussions-1200-light`), Code (`App.tsx:219`, `DiscussionsView`) |
| A-02 | P1 | Discussing hides the document. Document and Discussions are two whole views; a specification-wide thread cannot be read beside the text it discusses. The macOS app keeps a pinnable rail beside the document. | Observed, Doc (`discussions-layout-2026-10-08.md` "cost accepted"), swift-reference `main-window.md` |
| A-03 | P1 | A thread has four homes: the Discussions view, the inline card under a block, the rail entry, and the detached window. Each has its own header, actions and width rules. | Doc (`discussions.md`), Code |
| A-04 | P2 | Documents are listed three times: as rows under the selected specification in the tree, as title-bar quick tabs, and in the Documents pop-up. | Observed (`s6`), Doc (experience-direction "leave in a later increment") |
| A-05 | P2 | The tree is noisy and tall. Every specification row is two lines (name and a path that repeats the name), every row carries the same folder or file glyph, and a 5-row cap plus "Show more" hides the rest. About 11 specifications fit in 900 px. | Observed, Code (`CatalogTree.tsx:463-541`) |
| A-06 | P2 | The title bar is overloaded: app name, specification name, tabs, Documents pop-up, Discussions tab, Read/Source, View menu, Agent status and caption buttons share 40 px, with seven hard-coded container breakpoints (1000 → 660 px) that drop parts silently. | Observed, Code (`WindowToolbar.css:138-186`) |
| A-07 | P2 | Hiding the sidebar is a `display:none` swap: the document jumps sideways in one frame and the toggle button moves from the sidebar to the toolbar, so keyboard focus is lost. | Code (`SplitView.css:27`, `WindowToolbar.tsx:135`) |
| A-08 | P2 | Nothing about the layout persists. Sidebar visibility, sidebar width, list width, zoom and Read/Source reset on every launch; `SplitView.onResize` exists but is unused. | Code (`App.tsx:129`, `SplitView.tsx:63`) |
| A-09 | P2 | Settings and Git are reachable only from the sidebar footer; with the sidebar hidden the gear is gone (shortcut and palette remain). | Observed (`c-sidebar-hidden`) |
| A-10 | P3 | "Needs you" is counted in three places with three meanings: Home row badge (global), Discussions tab badge (this specification), Agent status (global, runs). | Observed, Code |

### 2.2 Home and project pages

| ID | Sev | Finding | Evidence |
|---|---|---|---|
| H-01 | P2 | With nothing waiting, Home is a single composer card in the upper third of an empty canvas. There is no way back to recent work (last specifications, last documents). | Observed (`c-home-light`) |
| H-02 | P3 | The Home row's icon is the "new discussion" pencil (House is not vendored), so Home looks like an action. | Code (`Icon.tsx` `home: "NotePencil"`) |

### 2.3 Reading, discussing and reviewing

| ID | Sev | Finding | Evidence |
|---|---|---|---|
| R-01 | P2 | Reader prose is 13 px with a 720 px measure. That is UI text size, not reading size, for documents people read for long periods. | Observed, Doc (`tauri.html`) |
| R-02 | P2 | The rail collapses to 24 px markers when the margin is under 164 px, which is the common 1200×800 case, so the rail is effectively a marker strip on laptops. | Doc (`discussions.md`) |
| R-03 | P2 | Thread actions are four unlabelled icon buttons plus Resolve, right-aligned on a second header line, far from the title. Composer controls (Refine, model chip, mode pop-up) are 19–22 px and low contrast. | Observed (`c-discussions`) |
| R-04 | P2 | Discussion list rows carry one of two chat glyphs that read as decoration; kind and state already show in the badge. | Observed |
| R-05 | P2 | Review keyboard triage (J/K, A/R) is not built; review moves through `[`/`]` and buttons. Partial acceptance and three-way merge are not available (`todo.txt`). | Doc |
| R-06 | P3 | Agent mode ("At the same time / One at a time") appears in Agent status and in Settings → Agent edits, but applies to the shown specification only. | Observed |

### 2.4 Settings

| ID | Sev | Finding | Evidence |
|---|---|---|---|
| S-01 | P2 | Four of seven pages are about the agent (Agent, Agent edits, Agent safety, Prompts); people must guess which one holds a setting. | Observed (`set-*`) |
| S-02 | P2 | A global dialog shows per-specification state: "Agent edits → This specification → Agent mode". It changes with whichever specification is open behind the dialog. | Observed, Doc (settings-proposal problem list) |
| S-03 | P2 | Models are chosen in five places (Discussions default, Prompt refiner, Diagram repair, composer per discussion, worker), with a "Copy discussion default" button and a dangling note about a Single worker model that the Tauri UI no longer offers. | Observed |
| S-04 | P2 | An (i) button follows almost every row (13 on the agent pages), and control columns do not line up (pop-ups at mixed widths mid-row, switches at the right edge). | Observed |
| S-05 | P3 | 720×560 modal with its own scrolling page; a second dialog (Clear temporary files…) stacks on it. No search. The selected page fill is the heavy selection colour. | Observed, Code |
| S-06 | P3 | macOS-style pop-up buttons (blue chevron capsule) and switches on Windows look foreign next to the system caption buttons. | Observed |

### 2.5 Visual system

| ID | Sev | Finding | Evidence |
|---|---|---|---|
| V-01 | P2 | 11 px caption is the most used size (79 uses); tertiary and disabled text are 30 % alpha and fail contrast for meaningful text. | Code (`tokens.css`) |
| V-02 | P3 | Off-scale values: 26 raw radii (5, 7, 3, 2 px), three duplicated popover shadows, untokenized z-index (1000 ×4), 24 raw colours. | Code |
| V-03 | P3 | Icons are used as row decoration (folder, file, chat bubble, chevron on every palette command), while meaningful states (needs you, working, review) compete with them. | Observed, Code |
| V-04 | P3 | Tooltips are native `title` only: slow, unstyled, unavailable to keyboard users. | Code (`Button.tsx:82`) |
| V-05 | P3 | Motion exists only as 120 ms colour fades; panels, view switches and dialogs have none. | Code |

### 2.6 Performance

| ID | Sev | Finding | Evidence |
|---|---|---|---|
| P-01 | P2 | `DiscussionsContext` publishes one 70-field value; any change (selection, a draft keystroke, an anchor) re-renders the toolbar, content area, list, thread and reader. | Code (`DiscussionsContext.tsx:61-135,448`) |
| P-02 | P2 | Anchors are read one IPC call per discussion (`useSpecificationAnchors.ts:83`). | Code |
| P-03 | P2 | Document and Discussions views stay mounted and laid out (`visibility:hidden`) with their iframes; a sidebar resize lays out both. | Code (`shell.css:55-71`) |
| P-04 | P3 | Every frame envelope, including scroll and measurement messages, takes a core IPC round trip for validation. | Code (`contentFrame.ts`) |
| P-05 | P3 | Split dividers and `useElementWidth` set React state on every pointer move or resize tick. | Code |
| P-06 | P3 | The tree is not virtualized; fine today, a risk for catalogs with hundreds of rows. | Code |
| P-07 | P3 | A document with many Mermaid diagrams waits for them before first paint (4.2 s for 50 diagrams). | Doc (DESIGN.md item 59) |

### 2.7 What works and stays

- The change feed and versioned entity cache (no polling, stale-while-revalidate).
- In-document suggestions with a review bar (reviewing where the text is).
- The single Agent status item, the command palette, the file strip's quick tabs.
- Keyboard and ARIA foundations: tree semantics, roving focus, keyboard-resizable dividers, native `<dialog>`.
- Token adoption (about 450 token uses against about 56 raw spacing values), reduced-motion handling, the
  sentence-case and quiet-chrome principles of DESIGN.md.
- Settings' save rules (choices save at once, text has Revert/Save) and the Storage page's content.

## 3. Recommendations

### 3.1 Visual improvements (no behaviour change)

| ID | Change | Why |
|---|---|---|
| VIS-1 | Type scale: caption 12, UI body 13, row title 13 medium, section 12 semibold sentence case, page title 20; reader prose 15/1.6 at a 68–72 ch measure, zoom unchanged. | Legibility; reading size for documents. Fixes V-01, R-01. |
| VIS-2 | Text roles at 4.5:1 or better (tertiary ≥ 4.5:1 on its surface); disabled stays 38 % but is never used for information. | Contrast. |
| VIS-3 | One radius scale (4, 6, 8, 12) and one elevation scale (0, popover, dialog), z-index tokens (`--z-popover`, `--z-dialog`, `--z-toast`). | Removes V-02. |
| VIS-4 | Icons only where they carry meaning: state (needs you, working, review, conflict), non-Markdown document kinds, actions in icon-only buttons. Remove folder/file glyphs from rows, chat glyphs from discussion rows, chevrons from palette commands. Vendor a House glyph or drop the Home icon. | Fixes V-03, H-02, R-04. |
| VIS-5 | A styled tooltip (500 ms hover delay, immediate on keyboard focus, shows the shortcut). | Fixes V-04. |
| VIS-6 | Platform-tuned controls on Windows: pop-ups as combo boxes (chevron, no blue capsule), 32 px rows in Settings forms, switches in Fluent proportions. | Fixes S-06. |
| VIS-7 | Selection: a neutral fill for the selected row, accent only for the focus ring and the primary action. | Calmer chrome, the document stays the brightest thing. |

### 3.2 Behavioural changes to existing features

| ID | Change | Why |
|---|---|---|
| BEH-1 | Replace the Document | Discussions mode switch with the right-hand **Discussions panel** (list and thread) beside the document. Keep the full-width presentation as "Expand thread" inside the panel. | Fixes A-01, A-02. Matches the macOS rail. |
| BEH-2 | One home per thread: the panel. The inline card is retired; clicking a margin marker or highlighted passage opens that thread in the panel (pinned or floating). The detached window stays. | Fixes A-03. |
| BEH-3 | Navigator rows become single-line; the selected specification no longer expands into document rows; paths move to the tooltip and the project page. | Fixes A-04, A-05. |
| BEH-4 | Navigator and panel each have **Pinned** and **Unpinned** states. Unpinned panels slide over the content when invoked and hide again on Escape, on click outside, or when focus leaves. | The pin model the macOS app uses; gives full width to reading without losing navigation. |
| BEH-5 | Title bar: breadcrumb (project › specification; the specification opens a switcher with a filter field (Ctrl+P), the project's specifications by activity with their needs-you and changes markers, recent specifications from other projects, and Open project page, New specification…, Reveal in Explorer, Copy path), search field (opens the palette), agent activity pill, panel toggle. A 36 px document bar under it: document tabs and the Documents pop-up on the left; Read/Source, zoom and the View menu on the right. | Fixes A-06, removes the seven breakpoints. |
| BEH-6 | Agent mode and auto-accept for a specification move out of Settings into the Discussions panel's ⋯ menu ("Edits in this specification": at the same time / one at a time; "Auto-accept edits", showing whether it follows the app default). Settings › Agent › Edits keeps the app defaults. | Fixes S-02, R-06. |
| BEH-9 | The interface says "agent" (author "Agent", "The agent is working", `@agent`). The provider is named only in Settings › Agent (Provider: Codex), and model names stay as the provider reports them. | Provider-neutral before SPEC-010 adds Claude Code. |
| BEH-10 | Project actions stay in the navigator's per-project ⋯ menu (hover, focus, or context menu): New specification…, Open project page, Branches and worktrees…, Specification locations…, Visible specifications…, Rename…, Trust, Reveal in Explorer, Close project. The project page header shows only name, path and the same ⋯ menu. | Familiar, keeps the project page clean. |
| BEH-11 | Agent questions keep today's form: options stacked vertically with number keys, "Something else…" for a typed answer, "1 of 2" with Previous/Next; the question text is shown once, in the form. The Agent work popover lists the options the same way. | Familiar and scannable. |
| BEH-7 | Settings becomes a full-window page with five sections and a search field (section 6.6). | Fixes S-01, S-03, S-04, S-05, A-09. |
| BEH-8 | "Needs you" has one meaning everywhere: something waits for this person (question, suggestion to review, failed or paused run). Counts are scoped by where they sit: global on Home and the activity pill, this specification on the panel toggle. | Fixes A-10. |

### 3.3 New functionality

| ID | Feature | Why |
|---|---|---|
| NEW-1 | **Resume where you left off**: Home lists recent specifications with the last document; each specification reopens its last document, view and scroll position. Needs the DR-20 decision (persist reading positions). | Fixes H-01; long specs are read over days. |
| NEW-2 | **Review triage keys** in the document: J/K next/previous change, A accept, R reject, U undo last decision (5 s toast). | `ux-ideas` item 5, a missing piece of the core loop. |
| NEW-3 | **Comment anywhere** (section 6.7): a comment mode in which a word, a selection or any element (paragraph, list item, heading, table cell, code block, diagram) is the target; replaces the block gutter "+". | Fastest path from reading to discussing, at the granularity people mean. |
| NEW-4 | **Outline** in the document bar's View menu and as a panel tab? No: as a pop-over list from the breadcrumb's document name, with type-to-filter. | Long documents (design.md is 40 KB+). Cheaper than a third column. |
| NEW-5 | **Settings search** across labels and descriptions. | Fewer pages, findable options. |

### 3.4 Working with agents

Agent tools changed shape over 2025–2026: people delegate work that runs in the background, often several tasks at
once, and comes back as a reviewable change. The person directs and reviews. Peer Spec has most of the parts
(discussions, questions, follow-ups, steering, proposals, edit history) but presents them as chat with scattered status
(finding **G-01**, P1: badge, pill, popover and composer run line each show part of the state).

| Pattern in current tools | Where it is used (source) | Peer Spec today | V1 proposal |
|---|---|---|---|
| Inbox of agent work grouped Needs input / Ready for review / Working / Completed, with a count and notifications | Claude Code agent view (code.claude.com/docs/en/agent-view); Devin; Codex cloud tasks | Groups exist (SPEC-014) but split over Home, the Discussions tab badge and Agent status | **AGT-1** The title-bar agents pill opens one Agent work view with these groups across projects, inline answers and Stop; Home shows the same list. |
| Questions as a first-class state, answered inline | Claude Code "Needs input" peek; Devin in Slack | Question form inside the composer | **AGT-2** The form is reachable from Agent work, Home and the thread; choices as buttons; the question pins to the top of its thread. |
| Plan, then execute | Claude Code plan mode; Jules; Spec Kit and Kiro review gates (github.com/github/spec-kit) | None; creation proposals reviewed only at the end | **AGT-3** "Plan first" option for Edit requests and spec drafting: a plan card (files and sections) to Approve, Edit or Cancel. |
| Steering: queued messages retractable before read, Stop | Claude Code cloud sessions; Copilot coding agent | Follow-ups, Steer now, Stop | Keep; show queued follow-ups as removable chips under the run line until read. |
| Review-centric return, comments back to the agent | Claude Code diff comments; Copilot draft PRs; Devin Review | Accept / Reject inline, Full review | **AGT-4** "Revise" on a change sends a hunk comment to the same agent; triage keys (NEW-2). |
| Provenance of agent and human edits | Labelled replies, agent branches; no tool attributes per hunk | Edit history dialog | **AGT-5** Per-change attribution (requester, agent, model, run, accepter) and "changed since you last read" margin marks. |
| Permissions as two controls (what it may touch, when it asks) | Codex sandbox + approval policy; Claude Code permission modes | Trust, auto-approve, safety switches, run details | Show both per run and per project (with trust) on the project page; Settings keeps defaults. |
| Usage and concurrency visible | Claude Code plan limits for parallel sessions | Not shown | **AGT-6** Elapsed time and tokens per run; running count on the pill; a concurrency limit setting. |
| Quiet notifications | Devin "no nagging"; Claude Code notifies on needs input, finished, failed | In-app counts | **AGT-7** OS notification only when unfocused and something needs the person or a run failed. |

Standards to build on:

| Standard | Use in Peer Spec |
|---|---|
| AGENTS.md (Linux Foundation AAIF) | Show the project's AGENTS.md / CLAUDE.md on the project page as "Agent instructions", openable and editable. |
| Agent Skills (`SKILL.md`) | Ship spec workflows (draft, check, find ambiguities) as skills both providers load; Peer Spec already resolves `$skills`. |
| MCP | Later: expose read-a-spec and propose-a-change tools so outside agents can submit reviewable proposals. |
| ACP (Agent Client Protocol) | Candidate provider layer when SPEC-010 adds Claude Code. A core architecture decision, not UI. |
| Spec Kit, Kiro conventions | **AGT-8** "Check specification": an agent run whose findings (ambiguities, contradictions, untestable requirements, tasks without a requirement) arrive as anchored discussions. |

Source quality: Claude Code docs, the Spec Kit repository, the AAIF announcement and Zed's external-agents page were
read directly; OpenAI Codex, Copilot, Cursor, Jules, Kiro and Devin only through search summaries. Re-check before
copying any specific behaviour.

### 3.5 Sharing, presence and code

SPEC-009 (local-network sharing) has no place in the current window. V1 gives it one, without new concepts:

| SPEC-009 feature | Where it lives |
|---|---|
| Share, stop sharing, visible nearby, invitation link, Secured or Open join | **Share** button in the title bar (only when Collaboration is on); one popover; reads "Shared" while a session runs |
| Join requests and the 6-digit pairing code | Top of the same popover with Admit / Decline, and a "needs you" item in Agent work |
| People and roles (host, contributor, viewer) | Popover list with a role menu; present people as avatars in the title bar |
| Auto-accept for a guest | Under each contributor in the popover: "Auto-accept <name>'s changes" (off by default, for this session). Their agent's proposals are then accepted like the host's auto-accepted edits, keep full provenance (proposer, agent, who allowed it) and stay revertible in Edit history. Needs Q15. |
| Presence and Follow (REQ-034) | A coloured bar with the person's name beside the block they read; clicking it or their avatar follows; own scrolling stops it |
| Private conversations (REQ-044) | While sharing, the panel's + offers New discussion (shared) and New private discussion; private rows say "Private" beside their place; Make public opens the disclosure preview. Nothing about visibility shows outside a session. |
| Joining as a guest | "Shared with you" on Home lists nearby sessions with Join; an invitation link opens the same flow |

**Agent requests from several people.** Both agent modes stay (at the same time is the default; one at a time remains
a per-specification choice). Every person uses their own local agent, in a shared session as well
(SPEC-009: agent invocation, steering, questions and credentials stay local). Nobody can run work on another
person's agent, so guests never queue requests on the host's machine. A request runs on the sender's agent; its
answers and clarifying questions go back to the sender in that thread. A guest's edit comes back as a proposal from
their agent; it appears in the shared thread and in the document for the host to accept or reject, because only the
host writes the specification. The agent mode (at the same time / one at a time) and the queue apply to each person's
own agent; others' runs are shown only as information ("Avery's agent is answering").

**One session mode.** A third per-specification agent mode, beside separate sessions with edits at the same time
(default) and separate sessions with edits in order: **One session**. Every question and edit in the specification,
from any discussion, goes to one long-lived agent session that works through them in order and keeps its context, so
simple specifications are refined by one agent that remembers earlier requests and the file is not re-read for each
one. Answers and questions still return to the thread each request came from. Rows say "In session · 2nd in line";
a slim strip at the top of the list shows "One session · editing REQ-076 · 2 in line" with that session's context
pie (Compact keeps it small) and the mode menu. In a shared session each person's one session runs on their own agent
(D4). It builds on the core's existing Single worker mode, extended to take questions as well as edits.

**Agent state stays on the discussion rows.** There is no separate agent tab. Each row's status line says what the
agent is doing for that discussion, in words: "Waiting for your answer", "3 changes to review", "Editing
requirements.md · 0:12", "Answering · 0:42", "Waits for the REQ-076 edit" or "Edit queued · next", and for a guest's
edit "Milo's agent proposed 3 changes" (blue dot: changes for the host to review). The **Edits: parallel / in order** control sits in the list's
filter row; it governs edits only, and questions (Ask) always run right away. Status is coloured text with a small dot
for the two states that need the person, never filled pills; unread shows only as a bolder title, so a row never carries two dots; the title bar shows "3 need you · 3 running" as one quiet
button that opens Agent work across projects.

**Mentions.** Typing @ lists the agent, then people in the session. Each composer control answers one question:
`@agent` says who should respond, the mode control says how (Ask or Edit; mentioning the agent in Comment mode switches
it to Ask), and the model chip says which model. Only agents that are set up and shown in Settings are listed. A person mention notifies that person and adds
the thread to their "needs you". Example with Avery (viewer) and you (host) in one thread:

| Message | What happens |
|---|---|
| Avery: "Is keyset paging needed with 500 discussions?" (Comment) | No agent runs; thread participants see it unread. |
| You: "@Avery activity order changes while you scroll… @agent how much does the inbox query cost?" | Avery is notified; the question runs on your agent; the answer is labelled "Agent · for you". |
| The agent (for you) asks whether to add a scale assumption | The question goes to you, the asker, not to Avery. |
| Avery: "@agent does the Swift app page the same way?" | Runs on Avery's own agent (SPEC-009: agents stay local); labelled "for Avery"; follow-ups go to her. |
| Milo, mode set to Edit: "@agent add a sequence diagram" | Runs on Milo's own agent. Its questions go to Milo. Its result is a proposal in the shared thread and the document; only the host can accept it. |

**Agent work in a thread.** Each agent reply starts with a collapsible line summarising its work: "Worked for 41 s ·
2 files · 1 search · 1 edit". Expanded, it lists the steps on a thin timeline: Thought (the provider's reasoning
summary, italic, never raw chain of thought), Read (path and range), Searched (query, scope, match count), Ran
(command, exit status), Edited (path, +/− lines). While the agent works, the line reads "Working · 0:05" in accent
colour, the list is open, new steps slide in (160 ms) and the current step shimmers; when it finishes the list
collapses to the summary. Steps come from the provider's event stream; nothing is invented when a provider reports
less. Reduced motion: no slide or shimmer.

**Context meter.** A small pie beside the model chip in every agent composer shows the last reported context
footprint of this discussion's agent session (SPEC-012). Clicking it opens a compact card of numbers only: context
percentage with "65k / 272k" and Compact; one row per account-limit bucket with its percentage and reset time; a refresh
icon. Model and report time are in tooltips; no explanatory text. Unknown values show as unavailable, never as zero.

**Addressing the agent.** One mention, `@agent`, always meaning the sender's own agent; nobody can address someone
else's agent (to get Avery's agent's view, mention Avery). The specification's mode decides where it runs: separate
sessions continue that discussion's own session; One session joins the sender's session, and the composer shows
"Your session · 3rd" next to send. A and E in pointer mode, Ask / Edit in a composer, and the Home composer address the
agent without a mention. Agent replies carry the owner's initials and colour plus "for <name>".

**Named agents (proposed, Q7).** Besides `@agent`, a project can define a few named agents, each a small file
(`.peerspec/agents/spec-refiner.md`): name, one-line description, instructions, default model and reasoning, allowed
actions (read-only or may propose edits) and the `$skills` it uses. The format mirrors Claude Code subagents and Agent
Skills so the same files can serve both. Tagging `@spec-refiner` again in the same discussion continues that agent's
own session there (in One session mode, its one session for the specification), so each named agent keeps its own
context. Project files are shared with the team through the repository; personal agents live in the data directory.
In shared sessions everyone still runs them on their own machine. Start with two built-ins, `@agent` and `@reviewer`
(read-only: ambiguities, contradictions, untestable requirements; the Check specification action uses it), and let
people add their own; keep the @ list short and show each agent's description in it. Named agents differ from
`$skills`: a skill is a procedure used inside one request, a named agent is who answers and keeps a session.

**Code and diagrams.** A citation to a repository file (`discussions/owner.rs:41`) opens a read-only code peek in the
panel, highlighted, cited lines marked, with Open in editor; it needs a bounded core read of project files under the
same containment as agent reads (Q14). Mermaid diagrams keep pan and zoom; Source view and highlighted code blocks stay.

Not in V1: three-way merge and partial acceptance (`todo.txt`) need their own specification; multi-user presence
(SPEC-009) must fit the panel and margin markers but is not designed here.

## 4. Navigation alternatives

| Option | Shape | For | Against |
|---|---|---|---|
| **A. Navigator left, pinnable Discussions panel right** (recommended) | `[navigator] [document] [discussions panel]`, each side pinned or unpinned. Expand thread takes the document area. | Reading and discussing side by side; one column of navigation; the macOS mental model; scales from 1100 px (both unpinned) to 1920 px (both pinned). | Three regions at full width need priority rules (6.3); the inline card goes away. |
| B. Discussions inside the navigator | The tree shows the selected specification's discussions as a section. | No right panel; one sidebar. | Previously rejected (experience-direction A); mixes "where" with "what is being said"; the list is squeezed to the tree width. |
| C. Activity bar | A 44 px icon strip on the far left switches the left panel between Projects, Discussions, Review, Search. | One left panel at a time; familiar from IDEs. | Hides the tree while discussing; adds a strip of icon-only buttons; generic IDE look; the document still loses the thread. |
| D. Keep two views, auto-collapse the sidebar | Entering Discussions hides the navigator. | Smallest change. | Still hides the document; navigator disappears unexpectedly. |

**Recommended: A.** It solves A-01 to A-03 together and keeps every existing surface's content.

### 4.1 Title bar alternatives

| Option | For | Against |
|---|---|---|
| **Two bars: title bar (context) + document bar (document)** (recommended) | Each bar has one job; no breakpoint cascade; the document bar can scroll-hide later. | 36 px more chrome. |
| One bar, tabs in an overflow menu | Most vertical space. | Hides the three most used documents behind a click. |
| Tabs in the navigator | Saves both bars. | Brings back A-04. |

### 4.2 Settings alternatives

| Option | For | Against |
|---|---|---|
| **Full-window Settings page** (recommended) | Room for search and descriptions; no stacked dialogs; back returns to the exact workspace. | The workspace is out of view while changing settings. |
| Modal, regrouped (keep 720×560) | Smallest change. | Keeps S-05, stacked dialogs. |
| Separate OS window (macOS convention) | Native on macOS. | On Windows a second top-level window for settings is unusual; window management cost. |

## 5. Design language

Name for internal reference: **"Margin"**: the document is the paper, chrome is the desk around it, discussion lives
in the margin.

- **Hierarchy**: the document surface is the brightest (light) or deepest (dark) area; chrome (navigator, bars, panel)
  is one step off it, separated by 1 px lines, never by shadows. Shadows only for things that float (unpinned panels,
  popovers, dialogs).
- **Colour**: cool-biased neutrals; one accent (the platform blue) for focus, selection of the active item and the
  primary action; amber is reserved for "needs you"; green/red only inside diffs and decision states.
- **Type**: the system UI face (Segoe UI Variable on Windows, SF on macOS, the system sans on Linux); monospace for
  file names, IDs and source. No web fonts in the app.
- **Density**: 4 px grid; 28 px navigator rows; 24 px minimum hit targets (WCAG 2.2 target size); 32 px form rows.
- **Words**: sentence case, verbs on buttons ("Accept change", "Open thread"), counts with nouns ("2 need you").

### 5.1 Tokens (proposed values)

| Token | Light | Dark | Use |
|---|---|---|---|
| `--surface-paper` | `#ffffff` | `#1b1c1f` | Document, thread transcript |
| `--surface-chrome` | `#f5f6f8` | `#222327` | Navigator, bars, panel |
| `--surface-raised` | `#ffffff` | `#2b2d32` | Popovers, floating panels, dialogs |
| `--surface-hover` | `rgba(20,30,50,.05)` | `rgba(255,255,255,.06)` | Row hover |
| `--surface-selected` | `rgba(20,30,50,.12)` | `rgba(255,255,255,.09)` | Selected row |
| `--line` | `#e2e4e9` | `#33353b` | Separators |
| `--text` | `#1c1e22` | `#e7e8eb` | Primary text |
| `--text-2` | `#565b64` | `#a9adb5` | Secondary (≥ 6:1) |
| `--text-3` | `#6c717b` | `#8e939c` | Meta (≥ 4.5:1) |
| `--accent` | `#0b62d6` | `#4a9bff` | Focus, active, primary |
| `--attention` | `#a55a00` | `#f0a845` | Needs you |
| `--diff-add-fill` / `--diff-add-text` | `#e7f5ec` / `#17663a` | `rgba(63,185,107,.16)` / `#86dca8` | Inserted text |
| `--diff-del-fill` / `--diff-del-text` | `#fdecec` / `#b42318` | `rgba(248,96,86,.15)` / `#ff9e95` | Removed text |
| `--anchor` | `rgba(245,166,0,.42)` | `rgba(255,190,40,.30)` | Passage of the open thread |
| `--anchor-quiet` + `--anchor-line` | `rgba(245,166,0,.16)` + 2 px underline `rgba(190,120,0,.8)` | `rgba(255,190,40,.10)` + `rgba(240,180,60,.7)` | Other anchored passages: a tint plus an underline, so they read on white |

Type: `--text-caption: 12px/16px`, `--text-body: 13px/18px`, `--text-row: 13px/18px 500`, `--text-section: 12px/16px 600`,
`--text-title: 20px/26px 600`, `--prose: 15px/1.6`, `--prose-measure: 70ch`.
Spacing: 2, 4, 8, 12, 16, 24, 32. Radius: 4 (controls), 6 (rows), 8 (popovers), 12 (dialogs).

### 5.2 Motion tokens

| Token | Value | Use |
|---|---|---|
| `--dur-instant` | 83 ms | Press, hover-out |
| `--dur-fast` | 120 ms | Hover, tooltips, popover exit |
| `--dur-panel` | 200 ms | Panel pin/unpin, show/hide, drill-in |
| `--dur-slow` | 250 ms | Expand thread, Settings page enter |
| `--ease-enter` | `cubic-bezier(0.2, 0, 0, 1)` | Things arriving |
| `--ease-exit` | `cubic-bezier(0.3, 0, 1, 1)` | Things leaving (use `--dur-fast`/`--dur-panel` × 0.8) |
| `--ease-move` | `cubic-bezier(0.2, 0, 0, 1)` | Layout moves (FLIP) |

Reduced motion: every duration becomes 0 except opacity cross-fades, which keep 120 ms.

## 6. Core screens

The prototype in [index.html](index.html) shows each screen live (light and dark, pinned and unpinned).

### 6.1 Specification workspace (reading)

```
┌ title bar 40 ─────────────────────────────────────────────────────────────────────────────┐
│ ☰  peer-spec › SPEC-014-chat-first-discussions ▾          [ Search or run…  Ctrl K ]  ● 1 needs you  ▣ 5 │
├ navigator 248 ─┬ document bar 36 ─────────────────────────────────────────┬ panel 360 ─────┤
│ Home        3  │ README  Requirements  Design  Tasks  More ▾   Read|Source │ Discussions  ⌄ │
│ PEER-SPEC   ⋯  ├───────────────────────────────────────────────────────────┤ [Open ▾]  New │
│ SPEC-014 ● …   │                                                           │ Needs you      │
│ SPEC-013       │   # Requirements                                     ②    │  Should the …  │
│ …              │   prose 15/1.6, 70ch                                      │  Tighten REQ…  │
│ catalog-service   │   highlighted passage of the open thread                  │ Open           │
│ …              │                                                           │  …             │
│ ⑂ main   ⚙     ├── review bar (when changes) ──────────────────────────────┤                │
└────────────────┴───────────────────────────────────────────────────────────┴────────────────┘
```

- Margin markers sit in the gutter between the prose and the panel: a 2 px bar along the passage and a count bubble
  at its first line. Amber when the thread needs the person.
- **Overview track** (kept from today's app, restyled): a 14 px strip in place of the vertical scroll bar shows the
  visible part of the document and a mark for every discussion (amber = needs you, accent = changes to review, grey =
  other open threads, outlined = the open thread), a diamond for each change to review, and a coloured edge for each
  person reading in a shared session. Clicking a mark opens its thread or change; dragging the visible part scrolls.
- Comment mode (6.7) replaces the gutter "Comment" control.

### 6.2 Specification workspace (thread open)

The panel drills into the thread: header with back arrow, title, state (Open/Resolved) and one overflow menu
(Rename, Copy as Markdown, Open in window, Delete); Resolve is a labelled button. The quoted passage sits at the top
of the transcript and scrolls the document to it on click. The composer is pinned to the bottom of the panel:
text area, then one row with mode (Comment · Ask · Edit), the model chip, and Send. The chip reads
"gpt-5.5-codex · medium" and opens one menu with the model list and a Low · Medium · High reasoning control; the
choice applies to that discussion only, and the menu points to Settings › Agent for defaults. Every composer (thread,
Home, project page, the floating comment composer) has the same chip.

Suggestions from the agent show in the transcript as a compact card ("3 changes in requirements.md · Review") and in
the document as inline diffs; the review bar appears at the bottom of the document.

### 6.3 Width priority rules

Minimum document width (prose area) is 560 px. When the window shrinks:

1. A pinned panel narrows to its minimum (300 px).
2. A pinned navigator narrows to its minimum (200 px).
3. The navigator becomes unpinned temporarily (its pinned preference is kept and restored when space returns).
4. The panel becomes floating temporarily, same rule.

Growing reverses the order. The temporary state never writes the saved preference. At 1440 px both stay pinned
(248 + 360 + 832 for the document); at 1280 px both stay pinned (document 672); at 1100 px the navigator floats.

### 6.7 Comment anywhere (replaces the gutter "+")

Today a comment starts from a "+" control on a hovered block, so every comment is about a whole block. The core
already anchors finer than that: `resolve_rendered_selection` turns any rendered selection (span + offset) into exact
source coordinates, anchors are `Passage` ranges with quote and context, and relocation maps passage selections at
character level. Word, selection and element comments therefore need **no change to anchors or storage**; the work is
in the renderer and the interface.

| Gesture | Target | Anchor sent to the core |
|---|---|---|
| Comment mode on (**C**, or Comment in the document bar), pointer over a word | The word (highlighted box) | The word's range |
| Pointer mode, pointer over empty space inside an element (small "+" cursor) | The smallest element: paragraph, list item, heading, table cell, code block, quote, diagram (dashed outline) | The element's text range; a diagram stays `WholeDiagram` |
| Drag a selection (in comment mode, or the Comment/Ask chip in normal reading) | Exact selection | The selection's range |
| Click | Drops a pin and opens a small floating composer at the target: quote line, text field, Comment · Ask · Edit, the standard send button | |
| Send | The pin stays in the text as the author's avatar; the thread opens in the Discussions panel | |

- **Pins**: 20 px avatar circles at the end of the anchored range (initials, person colour; agent findings use the
  agent's mark). Ring colours: amber = needs you, accent = changes to review, primary text = the open thread. Several
  threads at one spot stack as a count.
- **Highlights**: anchored ranges are tinted quietly; the open thread's range is tinted strongly. Element anchors tint
  the element.
- **Pointer mode before selecting**: C, A or E (without a selection) chooses comment, ask or edit. The document bar
  shows a minimal control: the comment icon followed by three small key caps, C A E. The active key turns blue and the
  icon turns blue; no mode names appear. The target box is blue in every mode. A click opens the composer in that
  mode. Pressing the active key again, clicking it, or Esc leaves the mode.
- **Pointer**: no custom comment cursor. Over text the normal text cursor (the word under it is boxed); over the empty
  part of a block a small "+"; over diagrams and code the normal pointer (the whole object is outlined).
- **Target animation**: one box follows the pointer and glides between words and elements (transform and size,
  110 ms, `cubic-bezier(0.2, 0, 0, 1)`), fading in and out over 120 ms; under reduced motion it jumps and only fades.
- **Exit**: Esc cancels the draft, a second Esc leaves comment mode. Comment mode never activates on its own.
- **Mode before opening**: with text selected, a small bar offers Comment (C), Ask (A), Edit (E); in comment mode the
  same keys act on the hovered word or element. The composer opens in that mode with the same send button as every
  other composer; the mode control is the only place the mode shows. Inside any composer, Alt+1/2/3 switch mode. In review, A and R keep accept and
  reject because focus is on a change.
- **Keyboard**: in comment mode, arrow keys move the target between elements, Shift+arrows extend to words; Enter
  opens the composer.
- **Multiple people (SPEC-009)**: avatars carry presence and authorship without extra UI.
- **Renderer work**: hover targeting and pin layout run inside the renderer frame; new protocol messages
  `commentTarget` (span/offset range plus element kind) and a host call to place pins. The protocol is generated from
  `renderer_protocol.rs`, so this is a contract change with its own tests.

### 6.4 Home

Two columns at ≥ 1100 px content, one below:

- Top: the start composer with the project chooser and the model chip, and **no Comment / Ask / Edit control**. On
  Home and the project page every message goes to the agent, which does what it is told: answer, research across the
  project, or draft a new specification, which comes back as a creation proposal reviewed as a set (SPEC-014). The
  mode control exists only where the text it acts on is open: specification threads and the comment composer.
- **Needs you**: rows with kind (Question, Review, Failed, Paused), title, "SPEC-014 · peer-spec", age, and the one
  action that resolves it (Answer, Review, Retry). Enter opens it in its specification with the panel on that thread.
- **Working**: live runs with elapsed time and Stop.
- **Continue**: the 6 most recent specifications with the last document and "read 40 %" (NEW-1, needs DR-20).
- Empty state: "Nothing needs you" in one line, the Continue list stays.

### 6.5 Project page

Project header (name, path, branch with changes dot, Trust state), then two lists: specifications (name, last
activity, needs-you count, pending changes count) and project discussions (with creation proposals marked).
Git actions and Specification locations are buttons in the header, not hidden in the sidebar footer.

### 6.6 Settings

Settings takes the whole window, title bar included: Back (Esc), the title "Settings", the window buttons, then its own section list with a search field. No workspace controls (navigator, search, agent status, sharing) show while it is open; the workspace stays loaded underneath and returns exactly as it was. Sections:

| Section | Contents (existing settings) |
|---|---|
| General | Appearance; **Reading**: document font (system sans, system serif, monospace, or any installed font), size (12–22 px, default 15), line width (narrow 60 ch / medium 70 ch / wide 90 ch), line spacing (compact / comfortable), with a live preview paragraph; discussion tab layout; Collaboration |
| Agent | Provider status and Refresh models; **Models** (one table: Discussions, Prompt refiner, Diagram repair, each row model + reasoning, "Same as Discussions" as the first choice); **Edits** (Auto-accept, Conflict handling, default Agent mode for new specifications); **Safety** (MCP servers, Plugins, Skills, Web search, Check protection) |
| Prompts | Comment prompts (Ask / Request edit / Steer), Prompt refiner instructions |
| Storage and diagnostics | unchanged content |
| About | versions; network activity collapsed under "What Peer Spec connects to" |

**Advanced (collapsed): models and reasoning levels shown in pickers.** A table of the provider's models, each with
a show checkbox and its reasoning levels as toggles (for example: show only Astra, only at Low). Hidden choices
disappear from every model picker, the defaults above included; a default that becomes hidden moves to the first shown
choice; at least one model and one level stay shown. A picker left with one model and one level becomes plain text.
Stored by the core with the other agent preferences.

Rules: one form grid (label and one-line description on the left, the control right-aligned in a 240 px column);
descriptions replace most (i) buttons, (i) only where the explanation is longer than two lines; per-specification
options never appear here.

Entry points: Ctrl+, ; the palette; the title bar's app menu (… at the far left on Windows/Linux, the app menu on
macOS); the navigator footer gear stays as a shortcut.

## 7. Interaction specification

### 7.1 Transitions

| Element | Trigger | Duration / easing | Technique | Reduced motion |
|---|---|---|---|---|
| Navigator hide/show (pinned) | Toggle, shortcut | 200 ms `--ease-move` | FLIP: apply the final grid once, then animate the navigator with `transform: translateX` and the content column from its old x offset to 0. The document iframe is laid out once, at the final width. | Instant |
| Navigator peek (unpinned) | Hover the left 8 px edge for 300 ms, the toggle, or the shortcut | Enter 200 ms `--ease-enter`, exit 160 ms `--ease-exit` | Overlay with `transform`; content does not move; shadow appears with it. | Instant, opacity 120 ms |
| Pin / unpin | Pin button | 200 ms | Same FLIP as hide/show; the overlay becomes a column or the reverse without a jump. | Instant |
| Panel list → thread | Open a row | 200 ms `--ease-enter` | Thread slides in from the right by 24 px with opacity 0 → 1; list stays mounted below it (scroll kept). | Cross-fade 120 ms |
| Thread → list | Back, Escape | 160 ms `--ease-exit` | Reverse. Focus returns to the row. | Cross-fade |
| Expand thread | Expand button, Ctrl+Shift+Enter | 250 ms `--ease-move` | FLIP of the panel to the document area; document fades to 0 and is `inert`. | Instant |
| Margin marker → thread | Click, Enter | Panel opens (pinned: immediate; floating: 200 ms); document scrolls the passage into the upper third with `scroll-behavior: smooth` (300 ms max). | | No smooth scroll |
| Document switch (tabs) | Click, Ctrl+Tab | 0 ms for content; tab indicator slides 120 ms | Indicator is a `transform`ed bar. | Indicator jumps |
| Popover / menu | Open, close | 120 ms enter (scale .98 → 1, opacity), 83 ms exit | `transform-origin` at the anchor. | Opacity only |
| Dialog | Open, close | 160 ms enter, 120 ms exit | Opacity + 8 px rise; backdrop opacity. | Opacity only |
| Settings page | Open, Back | 250 ms | Workspace scales .985 and fades under the page; page fades in. Back reverses; workspace state is never unmounted. | Instant |
| Review decision | Accept/Reject | 120 ms | Diff block collapses its height with a FLIP; toast with Undo for 5 s. | Instant, toast stays |

Rules: animate only `transform` and `opacity` (plus the one-time grid change); every transition is interruptible
(a second toggle mid-animation reverses from the current position); no animation on initial render; no animation
during window resize or divider drags.

### 7.2 Resizing

- Dividers: 1 px line, 8 px hit area, double-click resets to the default, arrow keys move 8 px (Shift 32 px).
- Navigator 200–360 (default 248). Panel 300–520 (default 360). Expanded thread uses the document area.
- During a drag, widths are written to a CSS variable on `requestAnimationFrame`; React state and the saved preference
  update on pointer-up.
- Width priority rules in 6.3 run on window resize and never animate.

### 7.3 Keyboard

| Action | Windows / Linux | macOS | Note |
|---|---|---|---|
| Toggle navigator | Ctrl+B | ⌃⌘S | Replaces Ctrl+Alt+S (Alt chords clash with menu mnemonics). |
| Toggle Discussions panel | Ctrl+Shift+D | ⇧⌘D | Existing chord, new meaning. |
| Expand / restore thread | Ctrl+Shift+Enter | ⇧⌘↩ | |
| Move between regions | F6 / Shift+F6 | same | Navigator → document bar → document → panel → title bar. |
| Search / palette | Ctrl+K | ⌘K | Also the title-bar field. |
| Search projects | Ctrl+Shift+F | ⇧⌘F | Replaces Ctrl+Alt+F. |
| Next / previous change | J / K | same | Only while focus is in the document. |
| Accept / reject change | A / R | same | Only in the document, with a focused change. |
| Undo last decision | Ctrl+Z | ⌘Z | While the toast shows. |
| Back from thread | Escape | same | Then Escape closes a floating panel. |
| Settings | Ctrl+, | ⌘, | |

Every command with a shortcut appears in the native menu and the palette with its shortcut.

### 7.4 Loading and empty states

- Keep the previous content while a newer version loads (existing behaviour); show a 2 px progress line under the
  document bar only after 300 ms.
- Skeleton rows only for a first load that takes longer than 300 ms; never for refreshes.
- Opening a document: the title, document bar and outline appear immediately; Mermaid diagrams render after first
  paint into placeholders sized from the last known size (cached per diagram digest), so nothing jumps.
- Agent runs: "Codex is working · 0:42" with the streamed text; a stalled run (no output for 60 s) says so.
- Empty panel: "No discussions yet. Select text in the document to comment, or start one below."

### 7.5 Persistence

Stored by the core in `presentation.json` (extends `PresentationPreferences`; no database schema change):

| Field | Scope | Default |
|---|---|---|
| `navigator_pinned`, `navigator_width` | per window kind | true, 248 |
| `discussions_panel_pinned`, `discussions_panel_width`, `discussions_panel_open` | per window kind | true, 360, true |
| `reader_prose_size`, `reader_zoom` | app | 15, 100 % |
| `expanded_projects` | app | all expanded |
| per specification: last document, last view (Read/Source), panel state (list or thread id) | per specification | first document |
| per document: scroll position (block anchor + offset) | per document, last 200 | top |

The existing `inline_chat_rail_docked` and `inline_chat_rail_expanded` fields map to the panel's pinned and open
state; reusing them avoids two meanings for one control.

## 8. Performance requirements

| ID | Requirement | Target |
|---|---|---|
| PERF-1 | Split `DiscussionsContext` into selection, list, drafts and anchors stores read through `useSyncExternalStore` selectors; typing in the composer re-renders only the composer. | React Profiler: 0 renders outside the composer per keystroke. |
| PERF-2 | One core read for a specification's anchors (`discussion_anchors(specification_id)`). | 1 IPC call per refresh instead of N. |
| PERF-3 | Navigator and panel transitions lay out the document once. | 0 forced layouts in the animation frames (Performance panel). |
| PERF-4 | Divider drags write a CSS variable per animation frame; no React state per pointer move. | 60 fps on a 2 MB document. |
| PERF-5 | Frame messages that only report scroll or measurement are validated in the host window (schema and limits from `protocol.json`) without an IPC hop; everything else keeps the core check. Needs a security review (SPEC-008 D37). | |
| PERF-6 | Expanded-thread mode unmounts nothing but sets `content-visibility: hidden` on the hidden document layer. | |
| PERF-7 | Virtualize the navigator above 300 visible rows. | |
| PERF-8 | Mermaid renders after first paint into sized placeholders. | First text paint of a 2 MB document under 1 s. |

## 9. V1 implementation plan

Order matters: each phase is shippable and demonstrable on its own.

### Phase 0: foundations (no layout change)

| ID | Requirement | Acceptance | Main files |
|---|---|---|---|
| V1-VIS-01 | Adopt the tokens of 5.1 and 5.2 in `tokens.css` and `platform.css`; map old names to new ones; remove raw radii, shadows, z-index and colours. | Grep finds no raw colour, radius or z-index outside `tokens.css` (theme swatches excepted). Contrast check of every text role on its surfaces ≥ 4.5:1. | `src/theme/*`, feature CSS |
| V1-VIS-02 | Icon rules of VIS-4; vendor House (or remove the Home icon). | Tree rows, discussion rows and palette commands render no decorative glyph. | `components/icons/*`, `CatalogTree.tsx`, `DiscussionRow`, `CommandPalette.tsx` |
| V1-VIS-03 | Tooltip component (VIS-5) used by `IconButton`. | Keyboard focus shows the tooltip with the shortcut. | `components/` |
| V1-PER-01 | Persist navigator visibility and width, panel width, Read/Source and zoom through `presentation_preferences` (7.5). | Restart restores each value. Core test for the new fields' round trip and for unknown values. | core `preferences`, `SplitView.tsx`, `App.tsx` |
| V1-MOT-01 | FLIP navigator hide/show (7.1) with focus moving to the remaining toggle. | Performance trace shows one layout; focus stays on a toggle; reduced motion is instant. | `SplitView`, `WindowToolbar` |
| V1-PERF-01 | PERF-1, PERF-2, PERF-4. | As in section 8. | `DiscussionsContext.tsx`, `useSpecificationAnchors.ts`, core |

### Phase 1: navigator and title bar

| ID | Requirement | Acceptance |
|---|---|---|
| V1-NAV-01 | Single-line rows (28 px): project headers with the name only, no leading chevron or folder glyph (a small caret appears at the right on hover and stays, rotated, while collapsed; a collapsed project shows its specification count) and a trailing ⋯ on hover/focus/selection; specification rows with name and one trailing state mark, the same marks as the discussion list: amber dot = something needs you, blue dot = changes to review, spinner = agent working; counts and wording in the tooltip, not as number badges. Paths in the tooltip. | 20 or more specifications visible at 900 px window height. |
| V1-NAV-06 | A collapse-all / expand-all button in the navigator header (two chevrons pointing in, or out); collapsed projects show their specification count; the choice persists with the other expanded-project state. | One click collapses every project; a second expands them back. |
| V1-NAV-02 | Remove document rows from the tree. | Selecting a specification never adds rows. |
| V1-NAV-03 | Pinned / unpinned navigator with peek (7.1), Escape and click-outside to close, F6 reachable. | e2e: unpin, peek by hover and shortcut, select a specification, the overlay closes. |
| V1-NAV-04 | Title bar per BEH-5; document bar with tabs, Documents pop-up, Read/Source, zoom, View menu. Remove the seven toolbar breakpoints. Nothing in the title bar ever wraps: items are single-line, and as width shrinks the search field narrows to "Search" (min 120 px), the working pill drops its word ("2"), then the breadcrumb truncates the specification name. Layout follows the window width, never the page or a parent. | No toolbar item disappears or wraps between 900 and 1920 px. |
| V1-NAV-05 | App menu (…) in the title bar on Windows/Linux holding Settings, Git branches and worktrees, Add project, Quit. | Settings reachable with the navigator hidden. |

### Phase 2: Discussions panel

| ID | Requirement | Acceptance |
|---|---|---|
| V1-PNL-01 | Right-hand panel with **one list for global and anchored discussions** (SPEC-014 `All` scope; kind is a row property: anchored rows show their location, global rows say "Whole specification"; a Place filter offers All / This document / Whole specification), groups Needs you / Open, Show menu for Resolved, start field for a specification-wide discussion and thread (drill-in), pinned or floating, resizable 300–520. | e2e at 1200×800, 1440×900, 1920×1080: the document stays visible beside the panel; width rules of 6.3. |
| V1-PNL-02 | Margin markers and passage highlight in the document; marker click opens the thread in the panel and scrolls the passage into view. | e2e: marker opens the right thread; Escape returns to the list with the row focused. |
| V1-PNL-03 | Retire the inline card and the Document/Discussions mode; keep "Open in window"; add Expand thread. | No code path renders `InlineDiscussionCard`; the Discussions tab is removed from the strip; Ctrl+Shift+D toggles the panel. |
| V1-PNL-04 | Thread header per 6.2 (labelled Resolve, one overflow menu) and composer row (mode, model, Send) at 24 px targets. | |
| V1-PNL-05 | Agent mode for the specification in the panel's header menu (BEH-6). | Settings no longer shows "This specification". |
| V1-AGT-01 | Agent work view from the title-bar pill (AGT-1, AGT-2): groups across projects, inline answers, Stop, queued follow-ups removable until read. Replaces the Agent status popover; Home reuses the list. | e2e with a question, a pending proposal and two runs: answering inline resolves the question without opening the thread. |
| V1-AGT-05 | Agent state on discussion rows and the Edits mode control in the filter row (3.5). | Rows show the states listed in 3.5 in both modes; questions never show as queued. |
| V1-COL-01 | Sharing in the title bar, presence, Shared/Private, "Shared with you" on Home (3.5); after SPEC-009 P0–P6. | e2e with two app instances: invite, admit by code, follow, private row hidden from the guest. |
| V1-COL-02 | Requests run on the sender's own agent; answers and questions go to the sender's thread; guests' edits arrive as proposals the host reviews. | A guest's Ask question appears only in the guest's thread. |
| V1-CODE-01 | Code peek for repository citations (Q14). | Citation opens the file at the line; files outside the project are refused. |
| V1-AGT-02 | Run usage and concurrency (AGT-6), quiet OS notifications (AGT-7). | Notification appears only while the window is unfocused. Needs core data for token usage (SPEC-012 overlap). |

### Phase 3: Home, review and Settings

| ID | Requirement | Acceptance |
|---|---|---|
| V1-HOME-01 | Home per 6.4 (Needs you with inline action, Working with Stop, Continue). | e2e home scenario with a question, a review and a run. |
| V1-REV-01 | Review triage keys (NEW-2) with Undo toast. | e2e: J moves to the next change, A accepts it, Ctrl+Z restores it. |
| V1-SET-01 | Settings page per 6.6 with search. | All 19 inventory settings of `settings-proposal.md` are reachable; search finds each by label. |
| V1-NEW-01 | Comment anywhere (6.7): comment mode, word/element/selection targets, floating composer, avatar pins; retire the gutter "+". Renderer protocol additions. | e2e: comment on a word, a list item and a selection; each anchor round-trips through `resolve_rendered_selection` and survives an edit above it. |
| V1-NEW-02 | Resume (NEW-1), only after the DR-20 decision. | Restart reopens the last document at its block. |
| V1-AGT-03 | Plan first (AGT-3), Revise on a change (AGT-4), per-change provenance (AGT-5). Needs core contracts; design before build. | |
| V1-AGT-04 | Check specification (AGT-8) as a shipped skill plus anchored findings. | |

Validation per phase on Windows: `npm run typecheck`, `npm run lint`, `npm test` in `desktop/`; focused core tests with
`pwsh scripts/test-core.ps1 -p peer-spec-core <filter>` for preference fields; `node scripts/e2e/run.mjs <scenario>`
after `pwsh scripts/run-desktop.ps1 -BuildOnly`, with new scenarios `navigator`, `discussions-panel`, `settings-page`.
Every visual claim needs a capture of the real window at 1200×800 and 1440×900 in both appearances.

## 10. Decisions needed

| # | Decision | Recommendation |
|---|---|---|
| Q1 | Replace the Document | Discussions views (user decision D9, 2026-10-08) with the right-hand pinnable panel plus Expand thread? | Yes (option A). |
| Q2 | Retire the inline card (one thread home)? | Yes; markers open the panel. |
| Q3 | Remove document rows from the navigator? | Yes. |
| Q4 | Two bars (title bar + document bar)? | Yes. |
| Q5 | Settings as a full-window page with five sections? | Yes. |
| Q6 | Persist reading positions (DR-20) and recent specifications? | Yes, in `presentation.json`, last 200 documents. |
| Q7 | Composer mode names: keep "Comment · Ask · Agent" or rename "Agent" to "Edit"? | "Edit": it says what the agent will do. |
| Q8 | Shortcut changes (Ctrl+B, Ctrl+Shift+F) replacing Alt chords? | Yes. |
| Q9 | Reader prose size 15 px default? | Yes, with a setting. |
| Q11 | Adopt the agent-work model (AGT-1 to AGT-8), with Plan first and provenance as core contract work? | Yes; AGT-1, 2, 6, 7 in V1, the rest designed in V1 and built after. |
| Q12 | Evaluate ACP as the provider layer before SPEC-010 builds a Claude Code adapter? | Yes, as a short core investigation. |
| Q13 | (Decided 11 Oct) Everyone uses their own local agent in shared sessions; guests' edits arrive as proposals for the host. | Recorded. |
| Q14 | Add a read-only code peek for repository citations? | Yes, bounded core read with agent-read containment. |
| Q15 | Let the host auto-accept a contributor's changes (per person, per session)? SPEC-009 REQ-019.2 allows only host acceptance and asks for a separately reviewed change for delegated apply. | Yes, off by default, with provenance and revert. |
| Q10 | Which specification carries this work? | A new SPEC-015 "Desktop V1 refinement"; SPEC-014 stays as background. |
