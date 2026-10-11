# Discussions direction: chat-first home and specifications from chat

Status: research and proposal for discussion, 2026-10-06. Nothing here is authorized or implemented, and no specification was edited. Code behaviour was traced by reading, not reproduced. External product claims come from a web survey on the same date; claims marked (snippet) rest on search results only.

## Summary

- Today every discussion belongs to exactly one specification, and the list is a per-specification pane split by a Global/Inline toggle and one status filter, ordered by message activity only.
- Comparable tools converge on three ideas: a home composer that starts work before you choose a destination, an inbox grouped by "needs me" (needs input, ready for review, working, done), and a named, explicit step that turns a chat into a durable artifact in the repository.
- Proposed direction: a Home surface with one composer and a cross-specification inbox; one discussion list with scope as a row property, not a mode; the inline card stays as the in-document surface; the full-width pane goes away.
- "New specification from chat" needs core capabilities that do not exist: discussions without a specification (project scope), proposals that create files and folders, and attaching the originating chat to the new specification.
- First increment: Home with a specification picker on the composer plus a core "needs attention" filter, inside the existing schema; the project-scope and new-specification work belongs in a new specification (suggested SPEC-014).

## Today's model and its problems

### What exists

- **Data model.** A discussion has a mandatory `specification_id` and a scope of `global` or `inline` (`crates/peer-spec-core/src/conversations.rs:24-34`; drafts the same at `:45-51`). "Global" means specification-wide; nothing is project-wide or app-wide.
- **List rules in the core.** `discussion_summaries` returns one page per specification and scope, ordered by `LatestActivity`, `NewestCreated` or `OldestCreated`, filtered by All, Open, Unread, Unattached or Resolved (`conversations/summaries.rs:1-24, 35-53`). A summary row carries title, resolved, unread and ordinals, but no timestamp, preview, run state, pending proposal or pending question (`summaries.rs:74-90`).
- **Swift.** The Discussions pane replaces the reader when shown: `WorkbenchDetail` puts `DiscussionNavigator` in a `ZStack` instead of the reader, sliding in from the trailing edge (`macOS/PeerSpecApp/Features/Reader/DocumentViews.swift:13-24`). The navigator is a list with New, Resolve all, a Global/Inline segmented control and a "Show" menu (`Conversations/DiscussionNavigator.swift:20-58, 189`). Separately, the reader's inline rail has its own filter vocabulary, All/Unresolved/Resolved (`Reader/ReaderDiscussionRail.swift:42-44`; `docs/features/reader.md` "Scroll overview and inline-discussion rail").
- **Tauri.** The pane sits beside the reader (480-960 px) and pushes the sidebar out in narrow windows (`desktop/DESIGN.md` "Window layout", narrow windows; `src/app/discussionsRoom.ts`). Without a selected specification it says "Select a specification to see its discussions" (`desktop/src/features/discussions/DiscussionsPanel.tsx:50-51`). Inline discussions open as a card under their block with tabs per block (`docs/features/discussions.md:71`).
- **Composer and skills.** `$` after whitespace opens the skill picker; a chosen skill is stored as a digest-pinned Markdown link and re-validated at send (`crates/peer-spec-core/src/skill_mentions.rs:1-17`; `docs/features/agent-and-proposals.md` "Skill selection"). Discovery is per specification (`agent/skills.rs:108`); only prompt refinement lists personal skills without a specification.
- **Agent runs and proposals.** Runs start from the specification directory (`docs/features/agent-and-proposals.md:22`). Agent proposals may only change existing captured Markdown or configuration files: "Only existing captured Markdown/configuration text files are supported" (`crates/peer-spec-core/src/agent/capture.rs:908`; also `agent-and-proposals.md:44`).
- **Creating specifications.** Add specification creates a new depth-1 folder under a configured root holding only a `README.md` with the title, through a journalled, previewed, exclusive operation (`crates/peer-spec-core/src/creation.rs:1-21`, `lib.rs:322-365`; `desktop/src/features/projects/NewSpecificationDialog.tsx`). It knows nothing about `.specs/<ID>/` numbering or the requirements/design/tasks layout.
- **Notifications.** The bell counts unread agent completions for the current app session only; there is no history across restart (`docs/features/discussions.md:31`).

### Problems

1. **The pane is a mode, not a place.** On the Mac it hides the document it discusses (`DocumentViews.swift:13-24`); in Tauri it competes with the sidebar for width (`DESIGN.md` narrow windows). Users switch modes to read a reply and switch back to check the passage.
2. **Scope is a toggle, so nothing shows "everything open in this specification".** Global and Inline are separate lists (`DiscussionNavigator.swift:53-55`); Resolve all and paging are per scope. A reviewer working through feedback must look in two lists, and selecting a thread silently flips the toggle (`DiscussionNavigator.swift:116-130`).
3. **Filters answer storage questions, not user questions.** Open, Unread, Unattached and Resolved are single-select. The questions that matter while working with agents (which threads wait for me, which proposals need review, which runs failed or ask a question) are not filters; they are scattered between the bell, Activity and per-thread receipts. Unposted drafts only appear under All and Open (`DiscussionList.tsx:51`).
4. **Three vocabularies.** Pane "Open", rail "Unresolved", bell "unread completions"; the Swift reference already lists missing last-activity time and previews as an improvement (`desktop/design/swift-reference/conversations-review.md` §19.8).
5. **Ordering is one-dimensional.** Latest message first is fine for chat, but agent state (waiting for review, needs input, running) does not influence order, and rows have no time or preview to judge staleness.
6. **No entry point before a specification exists.** Every discussion, skill catalogue and agent run needs a `specification_id`. Ideas, cross-specification questions and "draft me a spec" have nowhere to live except a throwaway README specification.
7. **Agents cannot create the files a new specification needs.** The proposal contract is existing-file only (`capture.rs:908`), so an `$sdd-new` style skill can at best edit the README. Skills that normally write files directly (as SDD skills do in a terminal) conflict with Peer Spec's read-only containment and reviewed acceptance.

## Patterns from comparable products

### Entry points

- Claude Code desktop: every conversation is a session bound to a project folder, started with "New session"; `/` invokes skills and `@` attaches files; Chat, Cowork and Code are separate tabs (https://code.claude.com/docs/en/desktop). The CLI resumes with `--continue`, `--resume`, `--from-pr` (https://code.claude.com/docs/en/sessions).
- Claude.ai Projects bundle instructions, knowledge and the chats started in them (https://support.claude.com/en/articles/9517075-what-are-projects).
- Kiro: a "+" under Specs chooses Feature or Bugfix, then requirements-first or design-first; chat can switch between default, Spec, Plan and Bug Fix agents without losing context (https://kiro.dev/docs/specs/, https://kiro.dev/docs/ide/chat/).
- GitHub Spec Kit: no app; a sequence of skills in the agent's own chat (`/speckit-constitution`, `-specify`, `-plan`, `-tasks`, `-implement`), each reviewed before the next (https://github.com/github/spec-kit).
- ChatPRD: chat-first; "Writing mode" or "write a document" opens a document panel beside the chat (https://www.chatprd.ai/docs/writing-documents).
- Linear has no chat entry: you delegate an issue or @mention an agent in a comment; the human stays owner (https://linear.app/docs/agents-in-linear).

Pattern: one obvious "start" composer, scoped to a project, with skills and mentions as the steering mechanism; the document-anchored entry (comment on a block) remains a second, contextual entry.

### From chat to durable artifact

- Kiro writes `requirements.md`, `design.md`, `tasks.md` in the repository; tasks carry status (https://kiro.dev/docs/specs/). Spec Kit writes under `.specify/` (https://github.com/github/spec-kit).
- Cursor Plan mode asks questions, writes a Markdown plan, then "Build"; "Save to workspace" moves the plan into `.cursor/plans/` (https://cursor.com/docs/agent/plan-mode).
- ChatPRD streams into a side panel with version history recording who produced each version (https://www.chatprd.ai/docs/writing-documents).
- Claude Code renames a session after the plan it accepted, and links sessions to the PRs they create (https://code.claude.com/docs/en/sessions, https://code.claude.com/docs/en/common-workflows).

Pattern: the chat stays a thread; the artifact is created in a named, visible step, lives in the repository, and the thread is linked to it (title, back-reference).

### Reviewing agent writes

- Approve a plan before any edit (Claude Code plan mode, https://code.claude.com/docs/en/common-workflows; Cursor, https://cursor.com/docs/agent/plan-mode).
- Codex app review pane: diff scopes including "last turn", stage or revert per file and hunk, and inline line comments sent back as guidance (https://learn.chatgpt.com/docs/code-review?surface=app).
- ChatPRD separates targeted "edit" (before/after) from "rewrite" (https://www.chatprd.ai/docs/writing-documents); Kiro and Claude Code offer rewind and checkpoints (https://kiro.dev/docs/ide/chat/).

Pattern: Peer Spec's reviewed proposals already match the strongest of these; the gap is creation (new files) and hunk-level partial acceptance, not the review principle.

### Organising and filtering threads

- Claude Code agent view groups sessions by state, most urgent first: Pinned, Ready for review, Needs input, Working, Completed; each row has a one-line summary that shows the blocking question or result, a peek panel to reply inline, and a toggle between state and directory grouping (https://code.claude.com/docs/en/agent-view).
- The Claude Code session picker scopes to the current worktree and widens to all projects; rows show title, time since last activity and branch (https://code.claude.com/docs/en/sessions). The desktop sidebar filters by status and project, archives, and sends an OS notification when a session finishes unseen (https://code.claude.com/docs/en/desktop).
- Linear surfaces delegated work in "My issues" and views filtered by delegate (https://linear.app/docs/agents-in-linear).

Pattern: the primary order is "what needs me", then recency; scope (project, document) is a grouping or filter, not a separate list; rows explain themselves with time and a one-line state.

### Attaching context

- Claude Code skills: `SKILL.md` in project or personal scope, invoked as `/name args`; `disable-model-invocation` makes side-effecting skills manual only (https://code.claude.com/docs/en/skills).
- Kiro steering files (`.kiro/steering/`) with always, file-match, manual and auto inclusion; `#file`, `#steering` mentions (https://kiro.dev/docs/steering/).
- Spec Kit's constitution and Linear's workspace and team guidance give project-wide rules.

Pattern: the project is the context boundary; skills carry procedures; explicit mentions attach documents.

### Known pain points

- Generated spec Markdown is long and costly to review; one developer preferred reviewing code (secondary sources: https://daily.dev/posts/understanding-spec-driven-development-kiro-spec-kit-and-tessl-wbu9w3aj6, https://codemyspec.com/blog/spec-kit-vs-kiro).
- Ceremony does not scale down: a small fix became 4 stories and 16 criteria in Kiro (same sources). Peer Spec should keep plain discussions as the default and make "promote to specification" explicit.

## User needs and jobs

Jobs, in the order a spec author meets them:

1. **Start from an idea.** "I have a rough idea and want to think it through with an agent before I know which specification, or whether a new one, it belongs to."
2. **Draft a specification.** "Turn this conversation into `.specs/<ID>/` using my project's SDD skill and conventions, without the agent writing files I have not seen."
3. **Refine sections.** "Comment on a block, ask why, request an edit, review it in place." (Exists; the inline card is the right surface.)
4. **Work through review feedback.** "Show me every open thread of this specification, global and inline, and what each waits for." (`$review-comments` and "Review unresolved comments" exist; the list does not support the sweep.)
5. **Track decisions.** "Find where a decision was made and link it to an ADR or requirement." (Today only by search inside a thread.)
6. **Hand off.** "Mark the specification ready, and give the implementation agent the context." (Out of scope here; note only.)

Needs specific to creating a specification from chat:

- **Choosing the project and location** before anything is written; the folder must be inside a configured root (`creation.rs` preview rules).
- **Choosing the ID.** Numbering is a project convention (for example `SPEC-0NN-slug`), not a core rule; the skill proposes it, the core checks the folder is new and exclusive, the user confirms or edits it.
- **Invoking the skill** with `$` (Codex) or `/` (Claude Code, SPEC-010), with arguments, from a composer that has no specification yet, so skill discovery must work per project.
- **Streaming draft preview.** See the requirements take shape while the agent works, as in ChatPRD's side panel, without anything reaching disk.
- **Review before write.** One proposal that creates several files and a folder, reviewed as a set (accept all, or reject), recorded in source history like any acceptance; partial acceptance is a later refinement.
- **Resume later.** The draft conversation survives restart like any draft; an unaccepted creation proposal stays pending and visible in "Needs review".
- **History.** After acceptance the conversation becomes the new specification's first global discussion (or is linked to it), so the specification's history starts with the conversation that produced it.

## Proposed direction

### Information architecture

- **Home.** A new top-level destination (the sidebar's first row, and the content shown when no specification is selected) with:
  - one composer: "Start a discussion…", with a destination chip (project, or project and specification), the mode menu, model, and `$`/`/` skills; Enter starts the discussion and opens it in place;
  - an inbox below it, across specifications of the open projects, grouped by what needs the user: **Needs input** (agent question, failed or stopped run, refused send), **Ready for review** (pending proposal), **Working** (active or queued run), **Unread**, then **Recent**; Resolved is a filter, not a group.
- **Three discussion kinds, one model.** Project discussions (new; no specification yet), specification discussions (today's Global), and block discussions (today's Inline). Kind is a row property with its icon and location ("requirements.md · Lines 21-28"), never a separate list.
- **Specification view.** The reader stays primary. The right-hand surface becomes one list for the specification (all kinds together, grouped like Home) with an open thread replacing the list in the same column, back-arrow style, instead of a list-plus-thread split. Block discussions still open as the inline card under the block; selecting one in the list scrolls the reader and opens the card rather than duplicating the thread. This replaces both the full-width pane and the separate inline rail; the detached window stays for long threads.
- **Filters and ordering, all in the core.**
  - Group or filter by state: needs input, ready for review, working, unread, open, resolved; plus kind and document as secondary filters; text search across titles and messages.
  - Order within a group by latest activity, with the time shown on the row and a one-line preview or state summary (for example the pending question).
  - Unattached becomes a row badge and a "Needs input" reason ("passage changed, reattach"), not a top-level filter.
  - One vocabulary: Open and Resolved everywhere (drop "Unresolved").
- **Notifications** become a view of the same inbox state rather than a separate session-only list; persisting them follows from the inbox being derived from durable run, proposal and question state.

### New specification from chat, end to end

1. On Home, the user picks a project in the composer chip and types, for example, `$sdd-new a cross-platform updater with postpone and disable`.
2. The core creates a **project discussion** (no specification) and starts an Ask or Agent turn whose working directory is the project's repository, with project and personal skills discovered for that project.
3. The agent asks clarifying questions in the thread (existing question forms) and streams answers. When ready it returns a **creation proposal**: a destination folder (for example `.specs/SPEC-014-updater/`) under a configured root, and the files with their contents, produced in the run's scratch folder as today's staged files are.
4. The thread shows the proposal as a suggestion card; the full review shows each new file rendered and as source, plus the destination plan from the existing creation preview (parents to create, exclusivity). The user can edit the folder name, then Accept or Reject. Requests for changes go back into the same thread and produce a revised proposal (existing predecessor chain).
5. **Accept** runs one journalled operation: the existing exclusive creation (reserve, stage, publish, register) extended from "README only" to "the reviewed file set", then records source history for every file. Nothing reaches disk before Accept; auto-approve, if allowed at all for creation, is a separate explicit opt-in.
6. On success the project discussion is **moved into the new specification** as its first specification discussion (or linked, see question 4), its title becomes the specification title, and the reader opens the new requirements file.
7. Later skills (`$sdd-plan`, `$sdd-tasks`) run as ordinary Agent turns in specification discussions and propose edits; adding a file to an existing specification (`design.md` after `requirements.md`) uses the same "create file" proposal capability.

Core capabilities that are missing (all in the Rust core, no new frameworks):

- **Project-scoped discussions:** nullable `specification_id` with a `project_id`, or a `project` scope; ordering, filters, drafts, read state and deletion must cover it. This is a schema change: a transactional upgrade, and older builds cannot open upgraded state.
- **Project-scoped agent context:** skill discovery, containment captures and the run working directory for a project, not a specification (`agent/skills.rs:108`, `agent-and-proposals.md:22`).
- **File-creating proposals:** the agent output contract (`capture.rs:908`), proposal persistence and staging, diff presentation for absent bases, and acceptance through the creation journal rather than replacement of existing files; recovery classification for a partially published file set.
- **Discussion re-homing:** moving or linking a discussion from project to specification, keeping its messages, runs and evidence immutable.
- **Inbox state:** a cross-specification summary query with derived attention state (pending question, pending proposal, failed or refused run, active or queued run) and last-activity timestamps and previews on `DiscussionSummary`.

### Fit with the queue redesign

- The queue proposal (`desktop/design/queue-proposal.md`) keeps parallel editing, pauses visibly on failure with Retry, and drops Single worker from the Tauri interface. Its "visible paused state" and per-request Retry are exactly the "Needs input" group on Home: the inbox should read the same core presentation fields rather than build its own.
- A creation proposal has no specification yet, so it cannot join a specification's editing queue. It should run like Ask/Parallel (immediately, within the four-provider limit) and serialise only on its destination folder through the creation reservation.
- Taking inspiration from how Claude Code queues messages typed while the agent works (queue decision 5) fits the chat-first composer: a message sent while a turn runs is queued in that thread and shown as pending in the transcript.

## Incremental plan

### Small and valuable now (Tauri, existing schema)

1. **Home with a specification picker.** When no specification is selected, show the composer with a specification chip; sending creates a global discussion in the chosen specification and opens it. Uses existing `newDiscussion`, drafts and `submit_and_act`; no contract change. Also a "New specification" button on Home that opens the existing Add specification dialog.
2. **One list per specification.** Show global and inline discussions together, kind as a row icon and location. Needs a core list option for "all scopes" (additive DTO change; Swift keeps its toggle).
3. **Rows that explain themselves.** Add last-activity time and a one-line preview to `DiscussionSummary` (additive field).
4. **"Needs attention" filter.** A core-derived filter for pending proposal, pending question and failed or refused run, ahead of the queue redesign's typed pause kinds.

Items 2-4 are additive core and FFI changes (Rust owns the rule; both bindings regenerate). Placement: as desktop improvements under SPEC-008 (like the numbered list in `desktop/DESIGN.md` "Improvements over the Swift app") if you accept additive core fields there; otherwise as the first increment of the new specification.

### Needs a new specification (suggested SPEC-014, "Chat-first discussions and specification drafting")

- Project discussions and project-scoped agent context (schema upgrade).
- File-creating proposals and multi-file creation through the creation journal.
- Re-homing a discussion into the specification it created.
- Cross-specification inbox with state groups, search, and durable notifications.
- Replacing the Swift full-width pane and inline rail with the single list plus card, in both apps.

Overlaps to record there: SPEC-010 (`/` skills and Claude Code sessions must work in project discussions; E4 mentions only `$`), SPEC-011 (toolbar places "discussion access"; a Home destination changes it), SPEC-012 (session context inspection must cover project discussions), SPEC-009 (LAN sharing of project discussions and creation proposals needs protocol work), SPEC-002 and the queue redesign (creation proposals stay outside the per-specification queue). SPEC-011 and SPEC-012 do not already cover this direction.

### Risks

- Schema and contract: project scope and file-creating proposals change the database schema, the provider output contract and the FFI; older builds cannot open upgraded state.
- Review burden: generated specifications are long; without per-file or per-section acceptance, users may reject whole drafts or switch on auto-approve.
- Source authority: creating several files atomically extends the creation journal's recovery classification, which today expects exactly one README.
- Two apps: the Swift app would keep the old pane until SPEC-014 lands in both, so behaviour diverges for a while.
- Ceremony: a chat-first home may push every idea toward a full specification; keeping plain discussions first-class mitigates this.

## Questions for the user

1. Should Home be the default view on launch, or only shown when no specification is selected?
2. Should project discussions (no specification) exist at all, or must every chat pick a specification, with "new specification" as the only project-level action?
3. Who chooses the specification ID: your skill (following the project's convention), Peer Spec (a configurable pattern), or you in the review step?
4. After creation, should the conversation move into the new specification or stay a project discussion with a link?
5. Is all-or-nothing acceptance of a new specification acceptable at first, or do you need per-file acceptance from the start?
6. Should the full-width Discussions pane disappear in the Swift app as well, or is this direction Tauri-first?
7. Do increments 2-4 above fit under SPEC-008 as desktop improvements, or should everything start under the new SPEC-014?

## User decisions (2026-10-06)

- Home shows only when no specification is selected; otherwise the app reopens the last specification.
- A chat that creates a specification moves into that specification, where the user may keep refining it.
- A skill-drafted specification reaches the repository as one creation proposal (folder and files) reviewed and accepted or rejected as a set, through the existing review-before-write path.
- Plan and build this in a new SPEC-014, Tauri first; the Swift app follows later. Small additive list improvements (last activity, preview, needs-attention filter) may land under SPEC-008 now.
