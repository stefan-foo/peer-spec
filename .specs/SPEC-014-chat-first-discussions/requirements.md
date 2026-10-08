# SPEC-014 — Chat-first discussions and specification drafting

Status: **Requirements drafted 2026-10-08 for the user's review. Not approved, not authorized; design and tasks not started.** Built from the research and user decisions in [discussions-direction.md](../../desktop/design/discussions-direction.md) (2026-10-06), the current code (see the [analysis](analysis.md)) and the UI options in [mockups/](mockups/index.html). The design starts after the user approves these requirements, answers the open questions and picks the UI options.

## Outcome and scope

A spec author can start from an idea before a specification exists, talk it through with an agent in a project discussion, and turn that discussion into a new specification on disk through one reviewed creation proposal. Home becomes the place to start work and to see, across all specifications, which discussions wait for the user. The Tauri desktop app delivers it first; the native macOS app keeps working against the upgraded store and adopts the interface later (D4).

In scope:

- Home with a start composer and a cross-specification inbox grouped by what needs the user.
- Project discussions: discussions that belong to a project and to no specification yet.
- Agent context for project discussions: working directory, containment and skills of the project.
- Creation proposals: an agent proposes a new specification folder with several new files; the user creates it or rejects it as a set.
- Moving the originating discussion into the specification it created.
- One grouping and vocabulary for discussions on Home, in the specification view and in the bell.

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| [SPEC-008](../SPEC-008-tauri-desktop/requirements.md) | Prerequisite. Its task T3.1 delivered, in code and not yet verified on screen, the increments this specification builds on: row activity time, preview and attention (`DiscussionSummary.last_activity_at`, `preview`, `attention`; `DiscussionFilter::NeedsAttention`), one list per specification (`DiscussionListScope::All`) and a Home with a specification chip (`desktop/DESIGN.md` items 60 and 62). Its follow-ups (D42, schema 13) and queue simplification (D41) apply unchanged. |
| [SPEC-007](../SPEC-007-core-foundations/requirements.md) (implemented, frozen) | Rules this specification keeps: domain rules live in the core (REQ-047.1); every filesystem step of a creation is journalled first and recovery classifies every crash point (REQ-049.2, 049.3, 049.7); submit-and-act is one idempotent command (REQ-054.1). Its documents are not edited. |
| [SPEC-002](../SPEC-002-agent-editing-coordination/requirements.md) (implemented) | Editing queues are per specification. Creation proposals have no specification yet and run outside them (REQ-080.9). |
| [SPEC-010](../SPEC-010-claude-code-provider/requirements.md) (proposed) | Claude Code must support project discussions and the creation output contract. Its REQ-067.5 already lists `$` skills "for the project and personal scope", which fits REQ-079.4. Skill invocation stays `$`; SPEC-010 does not define `/`. |
| [SPEC-012](../SPEC-012-session-context-provider-usage/requirements.md) (proposed) | Session context inspection must cover project discussions when both are delivered. |
| [SPEC-011](../SPEC-011-macos-interface-alignment/requirements.md) (proposed) | Its toolbar keeps "discussion access"; Home adds a destination it does not describe. Recorded for the native adoption increment. |
| [SPEC-009](../SPEC-009-lan-collaboration/requirements.md) (proposed) | Sessions share one specification. Project discussions and creation proposals are shared in a session (SPEC-009 D4, REQ-085); private agent discussions stay local (REQ-079.7). |

## Decisions

### Recorded with the user — 2026-10-06 (discussions-direction.md)

| ID | Decision |
|---|---|
| D1 | Home shows only when no specification is selected; otherwise the app reopens the last specification. |
| D2 | A chat that creates a specification moves into that specification, where the user may keep refining it. |
| D3 | A skill-drafted specification reaches the repository as one creation proposal (folder and files), reviewed and accepted or rejected as a set, through the existing review-before-write path. |
| D4 | This work is planned in SPEC-014, Tauri first; the Swift app follows later. |
| D5 | Small additive list improvements (last activity, preview, needs-attention filter) may land under SPEC-008. *Done in SPEC-008 T3.1, 2026-10-06 to 2026-10-08.* |

### Recorded with the user — 2026-10-08

| ID | Decision |
|---|---|
| D6 | Home is option **C, the start page** of the [mockups](mockups/01-home.html): a calm start with the destination, the composer, skill suggestions for the destination and a short "Waiting for you" strip. This answers Q4 for Home. The other mockup options (specification discussions, review of a new specification, navigation) are **not chosen**: the user asked for a rethink of the in-app experience across the board instead. |
| D8 | Home has **no destination pop-ups and no start composer** for now (supersedes the composer part of D6). A specification ("global") discussion exists only within a specification; its start field shows only once a specification is selected. Home is the "Waiting for you" strip, New specification… and the Home row with its count; REQ-076.2 (reopen the last specification) stands. REQ-076.3–076.5 and the Home entry point of project discussions (REQ-079) are deferred until the user decides where project discussions start. |
| D9 | The current Discussions pane (a list of all discussions beside the reader) takes so much space that the specification becomes unusable; the user does not want it. The specification discussions layout is **to be redesigned**: a full-content-area discussions view is one option; the native app's side rail (chats of the shown file beside the text) and its scroll-bar markers showing where discussions are (useful later with several people) are to be kept in mind. Block discussions keep their inline card. Direction A of `desktop/design/experience-direction-2026-10-08.md` is not adopted as is. |
| D11 | (2026-10-08, afternoon; answers G2, supersedes the composer part of D8) Home **shows the start composer** again, Claude Code/Codex style: a project selector below or beside the field lists **every loaded project** (no "Recent" section) and ends with **Open project…** (the existing Add project flow). Send stays disabled until a project is chosen. Choosing a project row in the sidebar (not one of its specifications) selects that project in the composer and shows its **project page** — Home scoped to the project (REQ-076.5) with the composer and New specification…. Posting creates a project discussion (REQ-076.3 with a project destination only; specification discussions keep starting inside their specification). REQ-076.3–076.5 are back in scope; T5 and T8 are unblocked. Agents create specifications through creation proposals (T6, T7). |
| D12 | (2026-10-08) The Codex provider's model discovery **starts asynchronously when the app launches**, so the first composer never asks to load models. This overrides SPEC-008 REQ-057.5 for the desktop app; rendering a view still starts nothing. |
| D13 | (2026-10-08) LAN collaboration (SPEC-009) is the most central feature: designs here should leave room for several people (owners, attention, rail marks) without showing peer UI before invitations exist. |
| D10 | (2026-10-08, later) The native app's **discussion rail** is ported to the Document view: it takes little space, shows clearly where discussions are and gives easy access to them. The Document/Discussions views of `desktop/design/discussions-layout-2026-10-08.md` stay: the rail is the in-document overview, the Discussions view the full list of every discussion. |
| D7 | The user authorized starting SPEC-014 implementation while asleep, without answering the open questions. Work proceeds on the proposed defaults P1–P4 below as the safest reading; each stays revisable. Compatibility with older Tauri builds is not a concern (pre-release); schema upgrades stay transactional (AGENTS.md). |

### Proposed defaults awaiting confirmation

These follow the safest reading of the direction. Each becomes a decision when the user confirms it, or changes the requirements below.

| ID | Proposed default | Question |
|---|---|---|
| P1 | Project discussions are first-class: they may stay project discussions indefinitely (ideas, cross-specification questions) and are not only a step toward a new specification. | Q1 |
| P2 | The skill proposes the folder name, following the project's own convention; Peer Spec enforces only that it is a new depth-1 folder under a configured root; the user can edit the name in review. Peer Spec has no numbering rule. | Q2 |
| P3 | Creation proposals are never applied automatically, even with auto-approve on. | Q3 |
| P4 | The bell lists the same durable state as the inbox (attention items and unread agent replies) instead of session-only completions, so it survives restart without a new notification store. | Q6 |

## Terms

| Term | Meaning |
|---|---|
| Project discussion | A discussion that belongs to a project and to no specification. New in this specification. |
| Specification discussion | A discussion about a whole specification. Today's "global" scope. |
| Block discussion | A discussion anchored to a passage of a document. Today's "inline" scope. |
| Home | The main area while no specification is selected: a start composer and the inbox. Scoped to one project when a project is selected. |
| Inbox | Discussions across specifications and project discussions of open projects, grouped by what needs the user. |
| Inbox group | One of Needs input, Ready for review, Working, Unread, Recent, in that order. |
| Creation proposal | An agent proposal that creates a new specification folder with a set of new files. |
| Create specification | The user action that accepts a creation proposal. |

## Requirements

### REQ-076: Start from Home

1. WHILE no specification is selected, the main area SHALL show Home: a start composer and the inbox (D1).
2. WHEN the app opens a window, it SHALL reopen the specification last selected in that window if it is still available, and SHALL show Home otherwise (D1).
3. The start composer SHALL have a destination: a project, or a project and one of its specifications. Posting with only a project SHALL create a project discussion; posting with a specification SHALL create a specification discussion. Either way the new discussion SHALL open.
4. The start composer SHALL offer the same modes, model controls, refinement and `$` skills as a thread composer for the chosen destination. Its unposted draft SHALL be kept per destination through navigation and restart.
5. WHEN a project is selected without a specification, Home SHALL be scoped to that project: the composer's destination is that project and the inbox shows only its discussions.
6. Home SHALL keep offering New specification…, which opens the existing Add specification dialog.

### REQ-077: See what needs me across specifications

1. The core SHALL list discussions across every specification and the project discussions of the open projects, optionally limited to one project, with keyset paging. Each row SHALL carry what a specification row carries today (kind, title, location, last activity, preview, attention, unread, resolved) plus its project and, if any, its specification.
2. The core SHALL place each open discussion in exactly one inbox group, the first that applies:
   - **Needs input**: an agent question waits for an answer, the newest run failed or was interrupted, or the discussion holds a paused queue.
   - **Ready for review**: a proposal or creation proposal is pending.
   - **Working**: a run is active, or a request or follow-up is queued.
   - **Unread**: the discussion has unread messages.
   - **Recent**: any other open discussion.
3. Within a group, rows SHALL be ordered by latest activity, newest first. Resolved discussions SHALL appear only under the Resolved filter. Unposted drafts SHALL appear first in Recent.
4. Grouping, ordering and filtering SHALL be core rules (SPEC-007 REQ-047.1). The specification view's discussion list SHALL use the same groups and the same filter vocabulary: Open and Resolved everywhere (no "Unresolved").
5. The change feed SHALL announce a change of a discussion's group for project discussions as well as for specification and block discussions, so Home, the bell and the specification list update without polling.
6. Listing the inbox SHALL NOT read source files of every specification; a state that needs file reads (for example unattached passages) is shown when the specification is opened, not used for grouping.

### REQ-078: Bell from the same state

1. The bell SHALL list the discussions in Needs input and Ready for review, then the discussions with unread agent replies, from the same core state as the inbox (P4). Its count, and the Home count, SHALL be the number of discussions in Needs input and Ready for review.
2. The bell's contents SHALL survive restart. An attention item SHALL leave the bell when its cause is resolved (answered, reviewed, retried, resolved discussion); an unread reply SHALL leave it when read or when the user chooses Mark replies read.
3. Selecting a bell row SHALL open the discussion where it lives: a project discussion on Home, a specification discussion in its specification, a block discussion at its block.

### REQ-079: Discuss a project before a specification exists

1. A discussion SHALL belong to one project and to at most one specification of that project. A project discussion SHALL have no anchor.
2. Project discussions SHALL support what specification discussions support except anchors and specification document references: drafts, posting, Comment, Ask and Agent turns, agent questions, follow-ups, stop and steer, rename, resolve and reopen, delete, read state, copy as Markdown and open in window.
3. An agent turn in a project discussion SHALL run from the project's repository folder (its Git root, else the project folder) under the same containment policy as other runs, and SHALL require a trusted project as runs do today.
4. Skill discovery for a project discussion SHALL list the project's skills and the user's personal skills; `$` mentions SHALL be validated and pinned at send as today.
5. A project discussion's run SHALL not capture a specification folder. What it captures SHALL be enough to check a creation proposal's destination and to resolve the files the agent cites.
6. Removing a project from the catalog SHALL handle its project discussions as it handles the discussions of its specifications.
7. Until SPEC-009 delivers sessions, project discussions and creation proposals SHALL stay local. SPEC-009 D4 (2026-10-08) decides they are shared in a session like specification discussions (SPEC-009 REQ-085); private discussions with agents stay local unless published.

### REQ-080: Create a specification from a reviewed proposal

1. An Agent turn in a project discussion MAY end with a creation proposal: a destination folder name under one of the project's configured specification roots and a set of new files with paths relative to that folder (subfolders such as `adrs/` allowed), staged in the run's scratch folder.
2. Before publishing a creation proposal, the core SHALL check that the destination is a new depth-1 folder under a configured root with a valid name, that every path is relative without traversal, links or duplicates, that every file is Markdown or supported text, and that the files fit the existing per-file and per-proposal limits. A failed check SHALL end the run with a typed error and publish nothing.
3. A creation proposal SHALL be immutable evidence like other proposals. A revision produced in the same discussion SHALL name its predecessor and supersede it.
4. Nothing SHALL be written to the project before the user chooses Create specification. Creation proposals SHALL NOT be applied automatically (P3).
5. Review SHALL show every proposed file rendered and as source, and the destination plan: the resolved path, the parent folders to create and any conflict. The user MAY change the folder name before creating; the core SHALL check the new name again.
6. Create specification SHALL create the folder and every file as one exclusive, journalled operation that extends the existing specification creation: reserve, stage all files, verify them, publish without replacing anything, register the specification. Every filesystem step SHALL be journalled before it happens (SPEC-007 REQ-049.7). Reject SHALL record the decision. Acceptance is all or nothing (D3).
7. Recovery SHALL classify every crash point of a multi-file creation: finish a publish that was fully staged and journalled, abandon an unpublished stage, and offer Discard for anything else. A failed creation SHALL NOT block other creations or project removal (SPEC-007 REQ-049.2, 049.3).
8. The created files SHALL become the new specification's first source history, linked to the creation proposal and its run.
9. Creation proposals SHALL run outside the per-specification editing queue. If the destination exists when the user chooses Create specification, the operation SHALL fail with a conflict naming the folder and leave the proposal pending.

### REQ-081: Move the discussion into the new specification

1. WHEN Create specification succeeds, the originating project discussion SHALL become a specification discussion of the new specification in the same transaction as registration (D2). Its identity, messages, runs, proposals and evidence SHALL stay unchanged.
2. A discussion SHALL move only from its project into the specification its own creation proposal created, and only once. Moving between specifications is not offered.
3. After creation the interface SHALL select the new specification, open its `requirements.md` (or its first Markdown file) and show the moved discussion first in its list.
4. Later turns in the moved discussion SHALL run with the specification's context, as any specification discussion does.

### REQ-082: Add files to an existing specification *(proposed scope, Q5)*

1. An Agent turn in a specification discussion MAY propose new files inside the specification folder together with edits to existing files, so later skills can add `design.md` or `tasks.md`.
2. New files SHALL be reviewed, accepted and recovered with the same rules as edits, and SHALL NOT replace an existing file.

### REQ-083: Keep the store and both apps consistent

1. The schema change SHALL be one transactional upgrade from schema 13 that preserves existing data; older builds SHALL refuse the upgraded store (AGENTS.md invariant).
2. The rules of REQ-077 to REQ-082 SHALL live in the core and reach the Tauri app through its commands and the Swift app through mirrored FFI types. The Swift app SHALL keep working on an upgraded store, showing specification and block discussions as today, until it adopts Home and project discussions (D4).
3. The creation output contract SHALL be part of the provider seam, delivered for Codex first; SPEC-010 adds it for Claude Code.

## Acceptance scenarios

| ID | REQ | Given | When | Then |
|---|---|---|---|---|
| SCN-265 | 076.1, 076.3 | No specification is selected and the start composer's destination is the project peer-spec only | The user posts "What should SPEC-014 cover?" in Ask mode | A project discussion is created in peer-spec, opens on Home and the agent answers from the project's repository folder. |
| SCN-266 | 076.2 | SPEC-013 was selected when the app quit | The app starts | SPEC-013 opens; if it is unavailable, Home shows. |
| SCN-267 | 076.4 | An unposted start draft exists for peer-spec | The user selects a specification, quits, restarts and returns to Home | The draft is still there for peer-spec. |
| SCN-268 | 077.2 | One discussion has a pending proposal and an agent question; another has a running turn and unread messages | Home lists the inbox | The first is in Needs input only; the second is in Working only. |
| SCN-269 | 077.1, 077.3 | Two projects hold 120 open discussions across eight specifications and two project discussions | The user scrolls the inbox | Rows arrive page by page in group order and newest activity within a group, without duplicates or gaps. |
| SCN-270 | 077.5, 078.1 | A run in a project discussion finishes with a question | — | The discussion moves to Needs input on Home and appears in the bell without a refresh. |
| SCN-271 | 078.2 | The bell lists a pending proposal and an unread agent reply | The user restarts the app | Both are still listed; after the user rejects the proposal and reads the reply, the bell is empty. |
| SCN-272 | 079.3, 079.4 | peer-spec is trusted and has the project skill `sdd-new` | The user types `$` in a project discussion | `sdd-new` and the personal skills are offered, and the turn runs from the repository root under the containment policy. |
| SCN-273 | 079.3 | The project is not trusted | The user sends an Agent turn in a project discussion | The turn is refused with the same guidance as for an untrusted specification. |
| SCN-274 | 080.1, 080.4, 080.5 | A run in a project discussion ends with a creation proposal for `.specs/SPEC-014-chat-first-discussions/` with three files | The user opens the review | Each file shows rendered and as source with the destination plan, and the project folder is unchanged on disk. |
| SCN-275 | 080.2 | The agent proposes `../outside.md` or a destination that already exists | The run completes | No proposal is published; the run reports which check failed. |
| SCN-276 | 080.6, 081.1, 081.3 | A creation proposal is pending | The user chooses Create specification | The folder and files appear together, the specification is registered, the discussion becomes its first specification discussion with its history, and the reader opens `requirements.md`. |
| SCN-277 | 080.7 | The app stops after two of three files were staged, or after publish but before registration | The app restarts | Recovery abandons the unpublished stage or finishes registration, and any other state offers Discard; other creations are not blocked. |
| SCN-278 | 080.9 | A creation proposal targets `SPEC-014-x`, and the user creates that folder by hand | The user chooses Create specification | Creation fails with a conflict naming the folder; nothing is overwritten and the proposal stays pending; renaming the folder in review then succeeds. |
| SCN-279 | 080.3 | The user asks for changes to a pending creation proposal in its discussion | The agent answers with a revised proposal | The revision names its predecessor, the old one is superseded, and only the revision can be created. |
| SCN-280 | 080.4 | Auto-approve is on | A run ends with a creation proposal | The proposal waits for review; nothing is written. |
| SCN-281 | 083.1 | A schema 13 store with discussions, drafts and proposals | The upgraded app opens it | All data is preserved and older builds refuse the store. |
| SCN-282 | 083.2 | The store holds project discussions | The Swift app opens it | It works as before and lists specification and block discussions without errors. |

## Out of scope

- Accepting a creation proposal per file or per section (D3; a later refinement).
- Renaming or deleting files through proposals.
- Numbering rules for specification IDs in Peer Spec (P2).
- Discussions without a project, and discussions spanning projects.
- Sharing project discussions or creation proposals over the LAN (SPEC-009).
- Native macOS adoption of Home and project discussions (D4; a later increment or a follow-up specification).
- Tracking decisions to ADRs and handing a specification to an implementation agent (direction jobs 5 and 6).
- Full-text search across messages (Q7).

## Open questions for the user

1. **Q1 Project discussions as a lasting place.** May a project discussion stay a project discussion indefinitely (P1), or must every project discussion lead to a specification?
2. **Q2 Specification ID.** Is P2 right: the skill proposes the folder name by the project's convention, you may edit it in review, and Peer Spec checks only that the folder is new?
3. **Q3 Auto-approve.** Is it right that creation proposals never apply automatically (P3)?
4. **Q4 UI options.** Which options do you choose in the [mockups](mockups/index.html): Home (A composer over inbox, recommended), specification discussions (A one column, recommended), review of a new specification (C read it in the reader, recommended), navigation (A Home row and project-scoped Home, recommended)?
5. **Q5 New files in existing specifications.** Should REQ-082 be part of SPEC-014 so later skills can add `design.md` and `tasks.md` through proposals, or a later specification? Without it, the skill flow stops after the first creation.
6. **Q6 Bell.** Is P4 acceptable: the bell shows attention items and unread replies from durable state, replacing today's session-only completion list?
7. **Q7 Search.** Should text search across titles and messages be part of SPEC-014 or later?
8. **Q8 Swift timing.** Should the native adoption be an increment of SPEC-014 or a separate specification after it?
