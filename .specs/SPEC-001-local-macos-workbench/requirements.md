# SPEC-001 — Local macOS specification workbench

Status: **Selected for implementation by the user, 2026-09-12. V1 M0–M5 authorized; verification pending.** This is Peer Spec v1. It supersedes the local portion of the former combined specification. Existing requirement/scenario IDs are retained; [traceability](../../TRACEABILITY.md) assigns later collaboration and portability work.

## Outcome and scope

One person uses a native macOS app to find project specifications, read them, discuss them with their local agent, accept small suggestions and run broader specification iterations with checked rollback. Files are canonical in their project from creation. The local agent may contact its configured model service; **local-only** means no peer sessions, collaboration server, discovery advertisements or hosted cloud application.

V1 includes projects/tree search, Markdown/Mermaid reading and messages, anchored discussions, local Chat/Review, Codex model/skill controls, clarification, proposals, direct global iterations, history and recovery. V2 adds shared review and cursors. V3 adds Windows, independently editable offline copies/reconciliation and the external review bridge. General human text coediting, automatic implementation and app-enforced specification phases are outside v1.

### Product workflow clarification — 2026-09-13

The primary review experience is MR-comment-style discussion of the specification. A user opens a discussion at a passage or diagram, asks the local agent a question, continues the conversation in that thread, and reviews any resulting proposed changes before approving them. The document and the discussion remain available together. A source-only selection followed by a separate human-chat screen does not satisfy this workflow.

The same specification also has global discussions for questions and changes that are not tied to one source range. A global discussion can address the whole specification, produce reviewable proposals, and initiate a new whole-specification iteration. Selected or all open inline and global discussions can supply the captured input for that iteration. “Global” means this specification, not all opened projects or an unrestricted agent scope.

These clarifications define required v1 behavior, not a claim that the current implementation provides it. Agent conversations, proposal approval and discussion-driven iterations must be verified as connected user workflows.

## Terms

| Term | Meaning |
|---|---|
| Project | A named local folder with configured specification discovery directories. It is not itself a specification or source-write grant. |
| Specification | A canonical folder of specification documents/assets, with associated local chats, discussions and history. |
| Discussion | A durable conversation with either inline source scope or global specification scope. It supports human replies and explicit local-agent turns. |
| Inline discussion | A thread anchored to a passage or diagram, opened and continued in the document review context, like an MR comment thread. |
| Global discussion / Chat | A named discussion belonging to one specification as a whole, without requiring a source selection. It can contain questions, proposals and requests for a new iteration. |
| Proposal | Immutable suggested source changes requiring explicit acceptance before files change. |
| Iteration | An explicitly started local agent run allowed to edit one specification folder, reviewed afterward. |
| Keep / Undo | Retain already-written iteration changes, or apply a checked inverse as a new revision. |

## Requirements

### REQ-001: Open and navigate a specification

1. The app SHALL open existing local specification folders and present their supported documents/assets, outline and exact source without generating a website.
2. Selecting another project, specification, file, chat or view SHALL preserve the original reading position, draft and run binding. Specifications no longer present on disk SHALL leave the main tree and remain accessible in a separate archive with retained local history and a Locate action. Ordinary branch checkout, merge and external removal SHALL reconcile current discovery without missing-path error banners. Returning verified identities SHALL reuse their history; recreated folders with a different identity SHALL remain separate from archived history.
3. A folder SHALL have one canonical local specification identity. Opening the same folder through discovery or Open SHALL focus the existing record rather than create duplicate history.

### REQ-002: Render documents with source access

1. The reader SHALL support Markdown headings, links, lists, tables, code fences and Mermaid, and preserve inspectable original source. Unsupported or malformed content SHALL show a specific limitation and available source.
2. Selection and diagram discussion anchors SHALL identify the exact file revision/source location, independently of screen coordinates or rendered line wrapping.
3. Rendering SHALL not execute source-provided scripts, native commands or network requests. Local assets SHALL resolve only inside the specification's approved inventory.
4. The reader SHALL support zoom for diagrams, documents and text through native controls, keyboard shortcuts and supported magnification gestures. Zoom SHALL preserve source identities and discussion anchors. Native SF Symbols SHALL identify common actions with accessible names.
   A pinch beginning over a diagram SHALL zoom only that diagram throughout the gesture. Each diagram SHALL provide native Zoom In, Zoom Out and Fit controls, retain a stable viewport, and support panning when enlarged. Diagram magnification SHALL preserve the point under the gesture where pan bounds permit, leave surrounding text unchanged, and update the existing SVG without reparsing or rerendering Mermaid. Ordinary document magnification SHALL use one gesture owner without feeding each in-progress scale back through SwiftUI.
5. In addition to existing Markdown and images, the reader SHALL open `.config`, JSON and YAML configuration files as inert, inspectable source text. Other new document formats, including PDF and Office previews, are deferred by the user’s narrowed request on 2026-09-14. Archives, executables and unsupported binary files SHALL not be decoded as text.

### REQ-003: Keep discussions and chats durable

1. Users SHALL create global discussions without requiring a title, and anchored inline discussions, write/correct their own messages and retain attributed version history. An unnamed discussion SHALL receive a bounded title from its first message, which an available Codex thread name MAY replace. Explicit Rename SHALL retain precedence over provider names. Posting a comment SHALL never invoke an agent.
2. Inline, docked and detached discussion views SHALL share one draft/thread identity. Restart, navigation and late replies SHALL not clear a newer draft or duplicate a submission.
3. Opening an inline or global composer SHALL not store an empty draft or conversation. A draft SHALL become durable only when its comment body contains non-whitespace text; a title alone SHALL not persist it. Clearing an unposted draft's body SHALL remove its saved draft content and unsubmitted anchor records. The open composer MAY retain its identity and selection in memory for continued typing. Clearing an unsent reply SHALL discard its unsubmitted saved text while preserving posted messages, submission receipts and required discussion evidence. The first submitted message and title SHALL commit together. Storage failure SHALL preserve visible input and report that it is unsaved.

4. Normal background draft saving SHALL remain unobtrusive: typing SHALL not repeatedly display save-status labels or shift the composer. Actual save failures SHALL remain visible.
5. Hovering or keyboard-focusing a source-backed Markdown block SHALL expose an accessible plus action in the left gutter. Activating it SHALL open an unsubmitted native discussion composer beneath that block in document flow. Paragraphs, headings, list items, code blocks and diagrams SHALL use their smallest safe block; tables SHALL use a whole-table block. Hovering SHALL not persist a draft, post a message or invoke an agent. Document changes SHALL invalidate stale creation callbacks.
6. Users SHALL delete an individual inline or global discussion, including an unposted draft, through a native action and a confirmation of its current scope. Deletion SHALL remove its messages, message versions and drafts from the live workspace. Immutable agent/proposal/source-history evidence SHALL remain retained and be identified in the confirmation; this action SHALL neither remove nor reverse source changes. Active requests and pending source recovery SHALL block deletion. A stale confirmation SHALL require a fresh preview, and late callbacks SHALL not recreate the deleted discussion. This narrower action does not replace complete local-session cleanup in REQ-031.
7. The discussion browser SHALL use the main content area with the discussion list on the left and the selected discussion on the right. Both global and inline threads SHALL remain readable and editable there. Located inline threads SHALL offer an explicit Show in document action. Unattached threads SHALL retain original evidence and reattachment. Closing the browser SHALL return to the reader. A separate window SHALL remain an optional secondary action.

8. The Comment/Ask/Agent selector SHALL use text-only choices at the same compact native size as the model/reasoning controls. Vertical scrolling over a formatted message SHALL scroll the conversation rather than an individual message viewport. A scroll that starts over proposal content or another independently scrollable control SHALL remain with that control instead of being captured by the discussion transcript. Scrolling through loaded messages SHALL retain their rendered views and measured heights to avoid blank-content flicker and scrollbar jumps; horizontal code/table scrolling SHALL remain available.

9. The Discussions browser SHALL list both global and inline discussions newest first, including after restart and across pages. New composers SHALL appear at the top; saved drafts SHALL retain their first durable creation order when edited or replied to.

10. Users SHALL resize the discussion list with its native divider, retaining its current default width and usable space for the conversation. The discussion header SHALL show a leading, wrapping title above grouped actions and retained source details. Show in document SHALL remain directly accessible for attached inline discussions. Narrow layouts SHALL preserve all actions without clipping the title or composer.

### REQ-004: Ground answers in captured context

1. Ask SHALL capture its originating messages, selected source revision and permitted repository evidence. Replies SHALL retain references to that exact context.
2. References SHALL distinguish verified correspondence to inspected bytes from the truth of an agent's explanation. Missing or mismatched evidence SHALL remain explicit.
3. An answer SHALL change no source unless a separate proposal is accepted or the user explicitly started an iteration.
4. Both inline and global discussions SHALL support explicit Ask and follow-up agent turns in the same originating thread. Agent answers, questions, failures and proposed changes SHALL remain associated with that thread; switching views SHALL not redirect the result. A global Ask SHALL capture the permitted specification context without requiring a fabricated passage anchor.

5. A user SHALL post a comment before invoking Ask agent or Request edit as separate discussion actions. Ask agent SHALL request an answer; Request edit SHALL request reviewable suggested changes without granting source writes. The action SHALL capture the displayed posted discussion revision when clicked; later comments SHALL remain outside that request. Agent preparation and execution SHALL leave drafting, posting and navigation available. Only conflicting agent launches SHALL be disabled. Refining a suggestion SHALL retain its exact identity, allow a human comment first, and require a separate Request edit action. A completed edit request without a proposal SHALL explicitly report that no changes were suggested.

6. Completing an agent answer or edit request SHALL add one in-app notification linked to its originating discussion unless a shared editor for that discussion is already open. A native bell SHALL show the unread count across loaded specifications. Selecting a notification SHALL open that discussion, reveal its verified source passage when attached, and clear that discussion's notifications. Opening any inline, browser or detached discussion editor SHALL clear its notifications; completions received while an editor remains open SHALL not enter the inbox. Users SHALL be able to clear all notifications without deleting discussions or allowing previously observed completions to reappear. Global or unattached discussions SHALL open in the discussion browser. Opening the inbox SHALL not mark every result read. This increment retains notifications for the current window lifetime; operating-system banners and restart-persistent notification history are outside this increment.

7. File-and-line citations in formatted discussion messages SHALL be clickable. References to supported documents in a registered specification SHALL open that document in Peer Spec's source view and reveal the current cited line. Repository code references SHALL open in the saved external application, with line navigation for supported editors. Resolution SHALL use the originating discussion's repository, reject ambiguous or unavailable targets and path escapes, and preserve drafts. A citation SHALL remain a current-file locator rather than verified historical evidence. Rendering a message SHALL not inspect referenced files or launch applications.

### REQ-005: Present exact proposed changes

1. A proposal SHALL show exact before/after source, rationale, affected files and discussion references. Rendered previews SHALL supplement the source diff. Inline suggestions and full review SHALL support diffs throughout the supported editable-document size, without rejecting a comparison solely because it exceeds 2,000 lines. Bounded matching MAY produce broader replacement blocks but SHALL NOT omit source changes.
2. Proposal versions SHALL be immutable; revised suggestions SHALL create another identifiable version. Rejection SHALL preserve the discussion/history and change no files.
3. Explicit Request edit turns in either discussion scope MAY produce proposals; Ask agent SHALL return an answer without publishing a proposal. Each proposal SHALL be accessible from its originating thread with its exact diff, rationale and pending/accepted/rejected/conflicted state. Continued conversation SHALL be able to produce a revised proposal version without replacing the earlier evidence.

4. When a proposing run completes and publishes its proposal, the visible chat and specification reader SHALL automatically load the diff and native Accept, Accept all, Reject and Resolve controls, including when its conversation has never been opened. Opening the conversation and manual Refresh SHALL not be prerequisites. Confirmed decisions SHALL update all shared presentations and refresh affected source immediately; application errors SHALL remain readable and actionable.

### REQ-006: Accept independent or coherent changes

1. Each displayed changed block SHALL offer Accept for only that block. Accept all SHALL accept all remaining changes in the displayed proposal across its files. Accepted blocks SHALL remain applied when remaining changes are rejected or superseded by continued discussion. This user clarification of 2026-09-22 replaces whole-proposal-only acceptance for existing-file suggestions.
2. Acceptance SHALL name the displayed version/group/digest and expected source revision, plus the exact block identity for partial acceptance. It SHALL apply only that reviewed scope after current-file checks, never another unseen proposal version.
3. Acceptance, source persistence and discussion resolution SHALL be separately observable. Failed/unknown application SHALL not be labelled Saved.
4. Users SHALL be able to inspect and explicitly accept or reject a proposal from its discussion workflow without copying the proposed edits into an external tool. Viewing a diff or sending another reply SHALL not approve changes. After acceptance the reader SHALL show the verified saved result, while the originating discussion and proposal history remain available.

### REQ-007: Enforce the source-write boundary

1. Initial Create, explicit proposal acceptance and explicit Run iteration SHALL be distinct write authorizations. Ask, selecting a skill, replying or resolving SHALL not grant canonical file writes.
2. Writes SHALL stay inside the chosen specification folder and exclusions. Path escapes, alias/link hazards, unrelated project/code changes and overwritten creation destinations SHALL be refused.
3. The app SHALL use saved disk bytes as source authority, preserve encoding/line endings and retain recovery evidence. Unsaved external-editor buffers SHALL not be assumed saved.
4. New proposal applications SHALL keep temporary and displaced files under `.peer-spec` inside the authorized specification folder, excluded from document discovery and source captures. After a durable verified applied or unchanged-source failure outcome, the app SHALL remove only journalled redundant files whose identities and retained bytes verify, then remove their empty operation directory. Interrupted cleanup SHALL retry on restart or source recovery; unresolved operations, changed or unknown files and retained source history SHALL remain protected. Existing adjacent `.peer-spec-apply-…` files are outside automatic cleanup and migration by user decision on 2026-09-17.

### REQ-008: Detect stale and conflicting edits

1. The app SHALL recheck source/evidence identities immediately before applying a proposal, restore or inverse. Proposal checks SHALL cover only affected files; edits, additions or removals in other documents SHALL neither block acceptance nor produce a warning. Changed affected files SHALL support a warned current preview with relocated, non-conflicting line changes when correspondence is unambiguous. Accept SHALL name that exact preview and recheck its current identities and bytes. Overlap, ambiguity, missing/invalid source or exceeded matching bounds SHALL refuse the whole group. Original proposal evidence and actual application before/after bytes SHALL remain retained.
2. Concurrent external edits SHALL not be overwritten by blind rollback, restore or inferred acceptance. An unresolved physical state SHALL block further application source mutations.

### REQ-009: Preserve discussion anchors

1. An anchor SHALL retain its source revision, range/diagram source and context. Relocation SHALL require a unique verified mapping.
2. Ambiguous duplicate quotes, uncertain renames or removed selections SHALL produce an unattached discussion with its original evidence, never a guessed attachment. Rewritten selections SHALL retain attachment when their replacement block has a unique structural correspondence. Explicit reattachment SHALL retain attribution/history.
3. Edits before or after an unchanged selection SHALL preserve attachment when exact text and retained revision evidence identify one location. An atomic file replacement at the same path inside the verified specification SHALL NOT itself detach discussions. Repeated quotes MAY attach through unique unchanged context or a bounded diff that preserves and distinguishes every occurrence; a changed number of previously repeated quotes SHALL remain uncertain. Renames SHALL still require verified file identity. Relocation SHALL preserve original evidence and SHALL NOT authorize source writes.
4. Edited passages and whole diagrams SHALL retain their discussion when unique unchanged Markdown blocks delimit exactly one old and one current block of the same kind. A single-block document MAY establish that correspondence without surrounding blocks. Whole-diagram attachment SHALL follow the complete current Mermaid block; passage ranges SHALL map through bounded character edits within the corresponding block. Competing replacement blocks, deleted targets, changed block kinds and exhausted matching budgets SHALL remain unattached. Reopening existing discussions SHALL apply this recovery without changing thread identity, original evidence or explicit reattachment history.

### REQ-010: Resolve discussions explicitly

1. Resolve/reopen SHALL be separate, attributed actions against the latest observed message version. An agent outcome or Keep decision SHALL not resolve a discussion implicitly.
2. A new human reply SHALL reopen a resolved discussion. A stale resolve command SHALL preserve the newer reply and report the conflict.

### REQ-011: Run an iteration on request

1. The local owner SHALL be able to start an iteration from a broad prompt in a global discussion or from selected/all-open inline and global discussions belonging to the specification. It SHALL use that person's chosen local agent/model and one captured scope.
2. Later comments SHALL remain outside the capture and visible as newer work. Results SHALL explain actual changes, unanswered questions and partial outcomes.
3. A global iteration SHALL use direct editing and post-edit review under REQ-033, without requiring every saved change to be an inline proposal.
4. A global discussion SHALL expose an explicit Run iteration action. Before starting, the app SHALL present the target specification, instruction and selected discussion versions. The user SHALL be able to continue ordinary discussion without granting source writes; a message that merely mentions an iteration SHALL not start one.
5. The run and its result SHALL remain linked to the originating global discussion, with references to the captured inline/global discussions and their outcomes. The user SHALL be able to continue that global conversation and explicitly request a subsequent iteration against a fresh source/context capture.

### REQ-012: Make agent continuity explicit

1. Each chat/discussion SHALL have a separately bound product-owned agent context. The app SHALL distinguish continuing one such context from starting a new context with selected prior messages.
2. Unavailable original Codex conversations SHALL not block local work or be silently substituted. Provider-private identifiers and histories SHALL not be exposed as document content.
3. Context/profile changes SHALL be validated before another turn; cache reuse SHALL not be promised from merely retaining a conversation ID.
4. Successive explicit Ask actions in the same validated context SHALL resume one persisted Codex thread across App Server processes without replaying already-delivered discussion history. Continuity SHALL not expire with elapsed time. A failed continuation SHALL retain the run/input without automatic replacement. A definitive rejection or failure before submission MAY be retried against the same thread; uncertain input delivery or incompatible security boundaries SHALL require an explicit new context.
5. Ask and Request edit MAY share a thread with validated compatible instruction/tool settings and unchanged source-write and filesystem permission boundaries. Direct-write iteration SHALL use a separate context/thread. Clarification answers SHALL remain in the current live turn and the existing one-active-turn reservation SHALL remain enforced.
6. Thread start/resume SHALL allow up to 300 seconds with responsive cancellation; initialization/simple metadata SHALL use shorter bounded deadlines. Setup timeout diagnostics SHALL identify the phase. An active model turn SHALL have no fixed answer timeout.

### REQ-013: Preserve local work through interruption

1. Available source/history and human messages SHALL remain usable without an agent connection. Pending drafts, outcomes and recovery records SHALL survive restart.
2. An uncertain message/agent/file operation SHALL reconcile its existing identity before retry. Restart SHALL not automatically invoke an agent or repeat file changes.
3. V1 SHALL use no peer replica or distributed outbox. Durable guest copies and catch-up are the explicit v2 extension.

### REQ-014: Bound background work

1. Discovery SHALL stay within configured project directories and use change notifications, bounded work and explicit refresh. Search SHALL filter the local catalog without scanning source bodies or invoking an agent.
2. Inactive document renders, cancelled work and closed provider runs SHALL release owned resources. No global polling loop or automatically started model/network service SHALL run while idle.
3. The v1 native verification fixture SHALL demonstrate responsive navigation/search and bounded parsing, source capture, history and provider output under the limits in the design.

### REQ-015: Stop agent activity deliberately

1. Stop SHALL cancel the originating run and terminate/reap its owned writer processes before the final source inventory is trusted.
2. Closing the last application window/quitting SHALL stop owned provider activity and preserve pending review/recovery. No implicit background agent SHALL remain.

### REQ-016: Keep desktop interaction concise

1. Read, Chat and Review SHALL use concise native controls, keyboard navigation and accessible names. Frequent actions such as Resolve/Reopen SHALL be small directly accessible buttons. The discussion gutter icon SHALL handle expand/collapse without a duplicate collapse action; overflow menus SHALL contain secondary actions. Document markers SHALL locate attached discussions without guessing unattached positions.
2. Enter SHALL submit the displayed ready composer action once; open-picker selection/IME composition SHALL take precedence and Shift+Enter SHALL insert a newline. Escape SHALL close the focused transient interaction first.
3. History order SHALL use recorded sequence/revision relationships, not wall-clock ordering. Displayed dates SHALL use local formatting with precise time/zone in details.
4. File/project opening and specification creation SHALL be available in native menus rather than a row of persistent document-toolbar icons. The sidebar SHALL offer a compact Projects header with accessible add and overflow controls. Discussion gutter actions SHALL use clearly legible symbols, consistent click targets, and visible focus/selected states in light and dark appearance.

### REQ-017: Use native appearance and local settings

1. V1 SHALL use macOS-native windows, project sidebar, menus, settings, file panels, focus, contextual actions and accessibility. System appearance, semantic colors and readable text sizing SHALL be respected.
2. Model/reasoning choices, appearance, discovery roots and Automatic SHALL be personal persistent settings. Empty model shortlists SHALL be valid for human-only use. Model and reasoning selection SHALL use compact native menus directly beside Ask agent and Request edit, without model-description text, a settings dialog or a separate Apply action. An unsupported prior reasoning selection SHALL use the selected model’s advertised default; the displayed choice SHALL remain explicitly adjustable.
3. Application state SHALL use OS application-support locations, credentials the provider's supported account flow/OS credential facilities, and canonical files their project folders.
4. A compact native Appearance choice SHALL offer System, Light and Dark, persist locally, and default to System. It SHALL apply to existing and newly opened native windows, sheets, popovers, menus, source editors, composers, document/message/proposal renderers, diagrams, syntax colors and diff surfaces. System SHALL follow macOS appearance changes without restarting. Changing appearance SHALL preserve drafts, source selection, reading position and active request bindings.

### REQ-021: Use the local Codex integration

#### Comment prompts and direct comment actions — approved 2026-09-15

- The compact composer SHALL offer Note, Discuss and Propose changes modes, replacing per-comment agent action buttons. Note SHALL save a human message without starting an agent. Discuss SHALL post then request an answer; Propose changes SHALL post then request a reviewed edit. The selected mode SHALL be captured on submission and SHALL remain switchable between messages in the same discussion. Sender icons, subtle message separators and compact spacing SHALL remain visible.
- Provider Settings SHALL offer editable Ask, Request edit and Steer templates, preview, and draft-only default restoration. Saving SHALL work without a discovered provider. Rust SHALL validate named variables and atomically persist templates in the application data directory's `prompts.json`, independently of SQLite settings.
- Templates SHALL include `{{comment}}` exactly once and MAY include `{{repository_path}}` and `{{specification_path}}`. Unknown or incomplete variables SHALL fail validation. Substitution SHALL be single-pass. Invalid saves SHALL preserve the previous configuration and visible draft. Missing configuration SHALL select documented defaults; invalid or unsupported configuration SHALL report an error.
- Admitted actions and queued steering SHALL retain their rendered wording even if settings change. The selected comment SHALL occur once in user input. Necessary supporting source/discussion context SHALL use the provider's separate context field; permissions, runtime paths and response schema SHALL remain structured configuration. Unsupported separate-context protocols SHALL prevent submission rather than silently omit grounding.

1. Ask agent and Request edit actions on posted discussions, and explicitly submitted skill/iteration actions, SHALL invoke only the configured local provider. Quoted, pasted, replayed or merely displayed command text SHALL be inert.
2. The app SHALL discover the configured local provider and supported models/reasoning when the app opens, without blocking document use or starting an agent turn. A native refresh action SHALL retry discovery. It SHALL retain selected/effective settings per run and report unsupported choices without silent substitution.
3. Read-only Ask and specification-scoped global write SHALL have separately enforced execution profiles. A provider whose required policy cannot be enforced SHALL remain unavailable, with the draft and human workflow preserved.

### REQ-022: Inspect the live repository automatically

1. Agents SHALL be able to inspect the entire live repository containing the specification, including uncommitted and untracked files, without a manual path/commit or instruction selection. Use the nearest enclosing Git repository; a non-Git project uses its registered project folder, and an independent non-Git specification uses its own folder.
2. Codex SHALL own global and applicable project instruction discovery and precedence. Start from the specification directory so parent instructions apply; nested repository instructions remain available through normal provider inspection. Peer Spec SHALL NOT implement an AGENTS.md scanner or require an instruction toggle/context reset.
3. Repository inspection SHALL remain read-only for Ask and Request edit. Capture the specification and posted discussion as the exact proposal base, but do not describe live repository evidence as an immutable snapshot. Preserve checked proposal acceptance; access to repository code SHALL NOT grant authority to modify it. Web search and any skills, apps, plugins, or MCP servers enabled by the user's Codex configuration remain available; their results are untrusted input and do not expand filesystem or source-write authority.

### REQ-023: Treat content as untrusted

1. Files, generated text, Markdown, Mermaid and skill instructions SHALL not gain application authority merely by being rendered or read. The renderer SHALL have no filesystem/shell/provider command bridge.
2. Each run SHALL have verified path/read/write bounds and fixed supported tools. Required unavailable connectors/scripts SHALL be explicit; the app SHALL not install or enable them to satisfy an agent request.
3. Logs and diagnostics SHALL omit credentials and document/private transcript contents. Local deletion SHALL not claim forensic erasure.

### REQ-025: Review useful rounds

1. Users SHALL filter open/unattached discussions, inspect unread activity and refer to existing discussions from chats without copying their history.
2. A captured review round SHALL report handled/skipped/incomplete items and preserve later replies. A portable summary, if requested, SHALL be written only through accepted proposals or an authorized iteration.

### REQ-026: Inspect history and checked restoration

1. History SHALL retain initial source, accepted groups, stable external/iteration batches, checked inverses and restores with parent revision, action and reliable actor/provenance. Unknown external authors SHALL remain unknown.
2. The first page SHALL show ten source steps with older pages available. Comparing/viewing history SHALL not change source, hide later discussions or truncate retained history.
3. Restore SHALL preview one complete before/after file-set plan, recheck the current base and apply it as a new revision. No-op restore SHALL add no source step. Keep SHALL not duplicate a source write.

### REQ-028: Organize projects and create files immediately

1. **Add project** SHALL select a local folder and label, and **Add specification** SHALL preview its exact configured destination and initial files. Git and Codex SHALL not be required for either action.
2. Create SHALL exclusively create a new destination and a UTF-8 README with the supplied title; it SHALL not overwrite a folder. Those files SHALL be canonical immediately, without a later export step.
3. Add specification SHALL use an explicit title and name without requiring a task ID or a task-ID convention. The specification is created as its canonical folder-backed unit. Existing folders SHALL not be renamed. Project labels/catalog placement SHALL not move source directories. (User clarifications, 2026-09-13.)
4. Skills and user instructions SHALL guide phases. The app SHALL not enforce requirements/design/tasks approvals or launch implementation; implementation can continue externally from the same files.
5. Each opened project row SHALL provide a visible three-dot menu containing Rename and Close Project, also accessible by keyboard and the native context menu.
6. Rename SHALL change only the application's displayed project label and persist it across restart. It SHALL preserve the folder path, canonical identity, configured discovery directories, specifications and associated history; it SHALL not rename the source folder.
7. Close Project SHALL remove that project and its child rows from the opened-project tree and stop its discovery watches/scans. It SHALL preserve source files, saved discovery settings and retained specification/discussion/run history. In-flight catalog callbacks SHALL not reopen it. Unsaved input SHALL be saved or visibly block removal with a recovery action; active runs and pending source recovery SHALL not be silently discarded. Closing a project SHALL not authorize source deletion or session deletion.
8. Re-adding the same verified project folder SHALL restore its retained identity, label, discovery settings and specification histories without duplicates. Removing or renaming one project SHALL not change another project's selection, drafts or running work.

### REQ-029: Discover skills and ask clarifying questions

1. Typing `$` in a native discussion composer SHALL show a floating skill suggestion list outside the comment card's clipping boundary, preferably above the composer and below it when window space requires, within the same window and without opening a dialog, moving input focus or changing the chat layout; subsequent text SHALL filter it. Opening a composer SHALL prepare skill metadata quietly and retain the catalog across picker dismissal; the picker SHALL NOT display a loading message. Picker rows SHALL display skill names without the `$` trigger character. Project skills SHALL appear first with the project name beside them; personal and other origins SHALL be clearly labeled. The picker SHALL show descriptions on one line with trailing ellipsis, retain name matches as each further character is typed (for example `$spec-` → `$spec-n` → `$spec-new`), show discovery failures, retain distinct same-name skills by path, support arrow keys, Enter/Tab selection and Escape dismissal, and SHALL NOT execute a selected row. Selecting a skill SHALL retain its exact identity through draft saving and submission.
2. Submission SHALL capture exact selected resources, origin, source/chat context and execution profile. Missing/disabled/changed resources SHALL preserve the draft and require refreshed selection.
3. Skill turns SHALL obey the selected Ask/iteration boundary, with no promise that arbitrary installed skills are compatible. Dependencies outside the captured scope SHALL require an explicit scope change.
4. A pending provider clarification SHALL appear in its originating chat and await explicit submitted answers. Timeout, restart or a preselected option SHALL not answer it or grant permissions; a dead request SHALL reject late answers.

### REQ-030: Review comments inside the app

1. Review comments SHALL run a local global iteration over selected/all-open captured inline and global discussions from the target specification, classify clarification versus supported change and expose actual source changes and per-discussion outcomes.
2. Latest-agent discussions SHALL be skipped as Awaiting reviewer unless explicitly continued. Replies SHALL append once against captured message versions; newer human replies SHALL remain newer work.
3. Keep/Undo and explicit resolution SHALL retain their separate meanings. The external Codex review connection is a v3 extension; v1 SHALL not open that listener or depend on another app's private UI.

### REQ-031: Manage retained local session data

1. Users SHALL browse current/archived specifications and retained chats/runs. Archive SHALL keep data; Delete local session SHALL preview its precise application-data scope.
2. Deletion SHALL stop owned activity, protect pending source recovery and data referenced by other retained sessions, and prevent late callbacks from recreating deleted records.
3. Project source, provider-owned history/credentials and separately saved backups SHALL remain outside local session deletion. Cleanup/reclamation SHALL resume safely after interruption and report pending failures.

### REQ-032: Format agent messages

1. Chat and discussion agent messages SHALL render full Markdown, tables and syntax-highlighted fenced code, with source/copy access and retained attribution. Mermaid fences SHALL use the same constrained diagram renderer as documents.
2. Invalid, incomplete or oversized diagrams SHALL show their source and a specific limitation while the rest of the reply remains usable. Rendering SHALL never run an agent or change specification files.
3. Narrow windows, text scaling and keyboard access SHALL preserve readable content and accessible controls; overflow SHALL not clip essential actions.

### REQ-033: Edit and review local global iterations

1. Run iteration SHALL record its identity, baseline, folder grant/exclusions, context and effective review mode before enabling direct canonical writes. Allowed new/renamed/deleted files inside that scope SHALL need no per-filename prompt.
2. Verified saved batches SHALL update the local reader/history during the run, visibly Running or Awaiting review. The app SHALL distinguish observed saves from a completed result and shall not infer authorship from watcher timing.
3. Manual mode SHALL offer exact differences, Keep changes and checked Undo afterward. Stop/failure SHALL retain visible partial files and review; Undo SHALL append an inverse and preserve unrelated work/history.
4. Initially-off personal Automatic SHALL persist across projects/restarts, apply only to subsequently explicitly started runs and omit the final Keep prompt for known verified terminal results. It SHALL not start runs, accept inline proposals, change phases or bypass unknown-state recovery.
5. A persistent per-specification source-mutation reservation SHALL span run, manual review and recovery. Reading/messages/Ask/new proposals SHALL continue; acceptance/restores/another iteration SHALL require fresh submission after the reservation ends. Restart SHALL never silently choose Keep or restart the agent.

### REQ-035: Discover specifications in a project tree

1. V1 SHALL show a native expandable **Project → Specification** sidebar. Adding/reopening a project SHALL automatically scan its configured relative discovery directories, initially **`.specs` and `specs`**, and display eligible specifications without manual per-spec registration.
2. Users SHALL be able to replace/add/remove discovery directories per project. Scans SHALL run on add/open, relevant filesystem change and explicit Refresh; missing directories SHALL remain uncreated and shall not prevent the other configured roots from being scanned.
3. Candidate boundaries, deduplication and limits SHALL follow the design's deterministic discovery contract. Overlapping roots SHALL not create duplicate specs. An inaccessible root SHALL show an explicit per-root error; a failed/partial scan SHALL not erase known rows or their history.
4. Discovery SHALL be read-only, bounded to the selected project and configured roots, and SHALL not follow escaping links, scan unrelated repositories or invoke a provider. Add/remove/rename on disk SHALL update the tree while preserving stable identity where verifiable.
5. Specification names SHALL follow the verified folder name until explicitly named by the user. The specification row SHALL offer Rename; saving a name, even the current folder name, SHALL persist that manual choice across discovery and restart without changing source files. The title supplied during creation SHALL count as a manual name.

### REQ-036: Filter the project tree

1. A native sidebar search field SHALL search all projects and specifications together, with no scope selector. Its position SHALL remain fixed when the query has no matches. Matching SHALL be case/diacritic-insensitive against display names and project-relative spec paths, using the design's stated token rules.
2. A matching specification SHALL retain its project parent for context. Project matches SHALL expose their specifications as defined for the selected scope. Filtering SHALL not open files, change the active document, start a scan/model or discard drafts.
3. Matching parents SHALL expand while filtering; clearing search SHALL restore the previous expansion state. No matches SHALL show an empty result and Clear action. Keyboard selection and Enter SHALL open the chosen result without intercepting composer input.

### REQ-037: Maintain understandable modular code

1. Implementation SHALL follow the selected language's idioms with cohesive responsibilities, explicit state ownership and testable boundaries. Source/persistence/provider behavior SHALL not live in view code or generic helper containers.
2. Production types SHALL have concise class/type-level documentation describing role, lifecycle, ownership and important contracts. Public/non-obvious methods SHALL document side effects/errors where needed; self-explanatory lines/accessors SHALL not receive narration.
3. Each delivered increment SHALL meet the root [engineering instructions](../../AGENTS.md), focused behavioral checks and documented native verification. Speculative abstractions and unfinished future-platform code SHALL not be part of v1.

### REQ-038: Deliver the native macOS baseline

1. V1 SHALL be a SwiftUI/AppKit macOS application with a reusable Rust core, targeting macOS 14 or later on Apple Silicon for the first local pilot. A contained WebKit renderer SHALL not own application navigation or privileged behavior.
2. Before a pilot, the built app SHALL demonstrate native keyboard/focus/accessibility, light/dark/text sizing, local project discovery, agent lifecycle and source recovery on the declared target. CLI checks or mockups SHALL not be reported as native proof.
3. Windows support, cross-platform distribution and Intel validation SHALL not be implied by this first pilot. No peer listeners, mDNS, certificates, invitations, People/cursor UI or remote project copies SHALL be implemented in v1.

### REQ-039: Review inline and global discussions in context

1. From the rendered document, users SHALL be able to start or reopen an inline discussion on a passage or whole diagram. The app SHALL expose a left-gutter discussion icon that expands the thread below its verified passage/block within the document scroll flow. Pending additions/removals SHALL appear at their changed document passages with small native Accept and Reject controls, independently of whether the discussion is expanded. A floating dialog SHALL not be required for this workflow. Users SHALL continue the same thread through its ordinary composer; opening a separate generic chat or switching to raw source SHALL not be required.
2. Existing inline discussions SHALL have discoverable document markers and a discussion list. Selecting a marker/thread SHALL reveal its verified current anchor; unattached discussions SHALL retain original evidence and an explicit unattached state without a guessed position.
3. Each specification SHALL expose its named global discussions without requiring a selected document, text range or diagram. The UI SHALL distinguish global discussions from inline threads, retain their separate identities, and allow both to use the same agent, proposal and iteration contracts.
4. Inline, docked and detached presentations SHALL be alternate views of the same discussion. Moving among them SHALL preserve draft input, thread identity, agent binding, history and originating source/specification scope. The native UI SHALL own composers and decision controls.
5. The user SHALL be able to select inline and global discussions for a whole-specification iteration from the review workflow, inspect the captured set before starting, and return from the result to each original thread. Open/resolved state, proposal acceptance and iteration Keep/Undo SHALL remain distinct decisions.

## Acceptance scenarios

These cases retain their existing IDs; local-only adaptations and deferred extensions are recorded in [traceability](../../TRACEABILITY.md).

| ID | Given | When | Then |
|---|---|---|---|
| SCN-001 | A rendered requirement and an associated repository | The reviewer asks why a retry rule exists | An anchored answer cites inspected evidence, retains the question, and changes no source (REQ-003/004/007). |
| SCN-002 | A wording proposal independent of other work | The reviewer accepts its exact version | Only its specification edits apply; other proposals remain pending and its discussion remains open (REQ-005/006/010). |
| SCN-003 | One rule change also requires a design and YAML update | The reviewer reviews one member edit | The UI identifies all three edits and permits only acceptance of the whole group (REQ-006). |
| SCN-004 | A proposal based on an earlier file revision | An external editor saves that file before acceptance | Acceptance is blocked, current/base/proposed content remains inspectable, and regeneration requires new acceptance (REQ-008). |
| SCN-005 | Two matching passages exist after a rewrite | The original quote cannot be uniquely resolved | The original discussion is retained as unattached until explicitly reattached (REQ-009). |
| SCN-006 | Three open discussions were captured for an iteration | A fourth comment arrives during that iteration | The result reports the original three; the fourth stays open and outside that capture (REQ-011). |
| SCN-007 | The original Codex conversation is unavailable to the local integration | The reviewer asks again | Continuation fails with its captured input retained; only an explicit Start new agent context action permits a separate thread and clearly described context transfer (REQ-012). |
| SCN-125 | A discussion has a persisted Codex thread with a validated read-only boundary | The workbench reopens and the user posts a follow-up and selects Ask | The same provider thread resumes with only new human content and current grounding; immutable capture remains complete and source stays unchanged (REQ-012). |
| SCN-008 | A group contains a path outside the selected specification | The agent returns the proposal | The product rejects the proposal and applies no source edit (REQ-007). |
| SCN-009 | A diagram has changed since it was discussed | The reviewer reopens its discussion | Both historical diagram source and current file remain available without a guessed node mapping (REQ-002/009). |
| SCN-010 | A model connection fails during an answer | The reviewer retries | Saved messages and drafts survive; the UI prevents an unnoticed duplicate request (REQ-003/013). |
| SCN-011 | Discovery is off | The app opens a local specification | No advertisement, LAN listener or Codex process starts (REQ-014/018). |
| SCN-020 | A local document includes script markup and a command-like instruction | It renders and is supplied to an agent | Neither rendering nor received text gains native or agent authority (REQ-022/023). |
| SCN-027 | Alice selects a passage and starts an inline discussion draft | She detaches it, returns to the passage through the Discussions window and sends | One anchored message is saved with the same draft/context identity; no text is lost, no duplicate is posted and posting starts no agent (REQ-003/016/021). |
| SCN-029 | A draft is visible and the local database cannot commit because storage is full | Alice sends a message | No durable local acknowledgement is issued; available text is retained with an unsaved/pending error, and retry cannot duplicate a later committed message (REQ-013/020). |
| SCN-031 | Alice has different drafts in chats A and B | She switches to B while a reply for A arrives | Each history/draft/reading position remains separate; A gains unread activity without moving the reply or stealing focus in B (REQ-003/016/020). |
| SCN-033 | A message contains @ask inside a quote, code block, pasted text or a received/replayed record | It is composed, rendered or edited without selecting a local Ask action | No agent runs; posting is independent and a separate Ask agent or Request edit action is required (REQ-004/021/023). |
| SCN-035 | A draft is using IME composition or has the model menu open | The user presses Enter, then completes selection and later presses Enter in the ready composer | The first Enter commits/selects without posting; the later Enter submits the displayed action once. Shift+Enter inserts a newline (REQ-016/021). |
| SCN-037 | A draft selects a model that is then hidden or removed locally | The user saves the shortlist or refreshes the catalogue | The draft remains, a new run requires an explicit available choice, and a running request keeps its captured configuration. An empty shortlist does not block human messages (REQ-017/021). |
| SCN-043 | A prepared source apply has all target files at its recorded after hashes but no final DB outcome | The local app restarts | Recovery finalizes that operation once before allowing source mutations; no duplicate file application occurs (REQ-006/013/020). |
| SCN-046 | A specification lives below a repository containing uncommitted code and nested AGENTS.md files | The user asks a question or requests a specification edit | Codex loads applicable instructions and can inspect the whole live repository without manual context selection; repository writes remain denied and proposed specification changes require checked acceptance (REQ-022/023). |
| SCN-047 | The configured Codex schema lacks restricted read roots | The user submits Ask | The draft is preserved and agent execution is unavailable with a compatibility diagnostic; human conversation still works (REQ-013/021/022/038). |
| SCN-054 | Twelve source steps and their artifacts are retained | A member opens History and requests older entries | The first page shows the newest ten and the next page exposes the other two; opening an old entry changes no source and deletes no history (REQ-013/026). |
| SCN-055 | A saved specification file changes outside the application with no reliable author evidence | The host captures a verified new revision | History shows External change with unknown author and the exact difference; neither the host nor an agent is invented as its author (REQ-026). |
| SCN-066 | Project A has an existing local spec and an unused previewed destination for another spec | The user chooses Add specification and Create | The new spec's initial canonical file exists immediately in the project folder with private app history; no export, provider, listener or change to another specification is required (REQ-001/028). |
| SCN-067 | Another process occupies the previewed new-spec destination before creation commits | The user submits Create | Creation refuses the collision and preserves the existing directory, other specs and the user's draft; retry cannot manufacture duplicate specs (REQ-007/028). |
| SCN-068 | Personal and Project skills have the same name | The user selects the Project entry and submits it | Only that captured local skill is invoked in the originating spec/chat with the chosen model; the personal skill and other local run contexts remain unused (REQ-021/029). |
| SCN-070 | A selected skill changes on disk or loses a required resource before submission | The user submits its old draft selection | The draft remains, the changed/unavailable selection is explained, and no silent replacement or broader access occurs (REQ-022/029). |
| SCN-071 | A skill run asks a clarification in Chat A | The user switches to Chat B and later answers the pending question | The answer resumes only the original live request in A, with no new source/tool permission; a canceled or superseded request cannot consume it (REQ-021/029). |
| SCN-072 | Two open discussions exist and the latest reply on D1 is from an agent | The local owner starts global Review comments for All open without explicitly continuing D1 | D1 is reported as awaiting reviewer action without another reply; D2 is assessed against captured source and produces a reply, supported direct edits or an explicit blocker; neither discussion resolves automatically (REQ-011/030/033). |
| SCN-077 | Several retained sessions include an archived local session with retained chats and an unavailable older source body | The user opens it from Session history while offline | Saved transcripts, times and positions are available; the missing body is labelled and no agent or network activity starts (REQ-031/013). |
| SCN-078 | A local session contains private drafts, an active run and retained history | The user confirms its current Delete local session preview | Local work and retained records are deleted after owned activity stops; a late result cannot recreate them; other sessions and project files remain intact (REQ-031). |
| SCN-079 | A local specification session has an unresolved prepared source application | Its owner requests deletion | Deletion waits for source recovery and a fresh scope confirmation; it cannot erase the recovery journal or report a completed source change (REQ-031/007). |
| SCN-080 | Sessions A and B reference the same immutable object | The user deletes local session A | A's records and exclusive objects are removed while B and the shared object remain usable (REQ-031). |
| SCN-081 | Session records were deleted but disk cleanup is interrupted | The app restarts | Cleanup resumes from its durable state without resurrecting the session; freed and pending space are reported separately (REQ-031/014). |
| SCN-082 | An agent message contains a Markdown table, fenced code and valid supported Mermaid | A participant opens it in Chat or its inline discussion | The formatting and diagram render with original text/source available, preserving attribution and making no source edit or model request (REQ-032). |
| SCN-083 | An agent message contains an invalid Mermaid block or executable markup | The app renders the message | The unsafe content executes nothing, the diagram limitation is visible with inspectable source, and the rest of the message remains usable (REQ-023/032). |
| SCN-086 | A manual iteration has written and recorded its verified local changes and awaits review | The local owner chooses Keep changes | The review decision is recorded, source actions resume and no duplicate file write or source-history step is created (REQ-026/033). |
| SCN-087 | A manual iteration awaits review and its files still match the verified run result | The local owner chooses Undo iteration | The recorded iteration changes are reversed as a new source revision, while messages, previous revisions and unrelated files remain intact (REQ-026/033). |
| SCN-088 | A manual iteration awaits review and an external editor has changed an affected file | The local owner requests Undo iteration | The app preserves the external edit and presents comparison/recovery instead of restoring the old file blindly or claiming successful Undo (REQ-008/026/033). |
| SCN-090 | The local owner enabled automatic mode, restarted the app and opened a different specification | The local owner explicitly starts and completes a global iteration | The remembered personal mode retains its changes without a final Keep prompt; history and checked rollback remain available (REQ-017/033). |
| SCN-091 | A manual global iteration has saved verified edits and is still running | The local owner stops the run | Partial files and run history remain visible with a stopped outcome and Keep/Undo review; no automatic rollback or completed claim occurs (REQ-011/033). |
| SCN-092 | A local iteration has a declared specification-folder grant and exclusions | The agent creates a new allowed requirements file inside it | The file is captured and shown live in the local reader/history without another filename approval; the grant still excludes escaping paths and repository implementation code (REQ-007/023/033). |
| SCN-094 | Specification files exist in the project and no app phase-approval record exists | The user continues implementation from the separate Codex GUI | No app phase gate or export is required, and the app has neither launched nor authorized that implementation (REQ-028). |
| SCN-095 | Personal automatic mode is enabled and an inline agent suggests a wording change | The reply appears in its discussion | The source remains unchanged and the suggestion awaits ordinary acceptance (REQ-006/007/033). |
| SCN-102 | Project Alpha has specifications in both `.specs` and `specs` | The user adds Alpha | Both sets appear beneath Alpha automatically without manual per-spec registration, source writes or a model turn (REQ-028/035). |
| SCN-103 | Alpha has a `.specs` directory and no `specs` directory | Its automatic scan runs | Existing specifications appear; the absent root remains uncreated and does not suppress the successful scan (REQ-035). |
| SCN-104 | Alpha uses the default discovery roots and also has specs under `planning/features` | The user replaces Alpha’s roots with `planning/features` | Only the new configured scope is scanned; existing source/history is retained and no directory is moved (REQ-035). |
| SCN-105 | The tree contains Payments → Retry policy and Accounts → Registration | The user filters Projects with `payments` | Payments and all its spec rows remain; Accounts is filtered out without changing the active content (REQ-036). |
| SCN-106 | The tree contains Payments → Retry policy and Accounts → Registration | The user filters Specifications with `RETRY` | Retry policy and its Payments parent remain; matching ignores case and unrelated sibling/project rows are hidden (REQ-036). |
| SCN-107 | Retry policy is open with an unsent reply and the tree has user-selected expansion state | The user enters a query that matches nothing | The tree shows No matches and Clear; the open document/draft remain intact and clearing restores prior expansion state (REQ-003/036). |
| SCN-108 | A project has configured root `specs` and a populated catalog | The user also configures its descendant `specs/team` | Configuration is rejected with the conflicting roots identified; the previous catalog/history remains intact and no overlapping specification authorities are created (REQ-001/035). |
| SCN-109 | Alpha is open with a watched configured root | An external editor creates or renames an eligible spec folder | A bounded automatic rescan updates the tree; a verified rename preserves identity/history and an unverifiable replacement does not inherit old authority (REQ-001/035). |
| SCN-110 | A project retains known spec rows and one root becomes unreadable or exceeds the scan limit | The next automatic scan runs | Successful roots update; the affected root reports its error/partial state and known history is not erased as if a complete empty scan succeeded (REQ-014/035). |
| SCN-111 | A configured discovery root contains a symlink to an unrelated project | Discovery examines the root | It does not follow the link or include unrelated specs, and no broader agent/context grant is created (REQ-023/035). |
| SCN-112 | An old catalog scan is running while the user changes the configured roots and search query | The old scan finishes after the newer generation | Its stale results are discarded; the tree reflects current configuration/query and keeps current drafts and selection (REQ-035/036). |

| SCN-113 | A rendered passage or whole diagram is visible | The user starts an inline discussion, submits Ask and asks a follow-up | The document remains visible with one source-bound thread containing both human questions and the real agent replies; no source writes occur (REQ-003/004/039). |
| SCN-114 | An agent proposes an edit in an inline discussion | The user inspects the exact diff and accepts the displayed version | Only the accepted group changes, the reader reflects verified saved bytes, and proposal/thread history remains without implicit resolution (REQ-005/006/010). |
| SCN-115 | A pending proposal is visible in either discussion scope | The user requests a revision or rejects it | Source stays unchanged; any revised proposal gets a new immutable version and earlier evidence is retained (REQ-004–007). |
| SCN-116 | A specification is open with no passage selected | The user creates a global discussion and submits a specification-wide Ask | The same named global thread receives the agent answer using captured permitted specification context, without a fabricated source anchor (REQ-003/004/039). |
| SCN-117 | A global discussion contains a request to improve the specification | The user first sends it as an ordinary message, then explicitly submits Run iteration with a reviewed instruction/scope | The message alone grants no writes; explicit submission starts one bound whole-spec iteration and retains its results and Keep/Undo state in that discussion workflow (REQ-007/011/033). |
| SCN-118 | Two inline threads and a global discussion are open | The user starts an iteration over the reviewed selected set and another reply arrives afterward | Only the captured versions belong to the run; results link to their original threads, the later reply remains newer work, and a subsequent iteration requires a fresh explicit capture (REQ-011/025/030/039). |
| SCN-119 | An inline thread contains an unsent reply and an active Ask | The user docks or detaches it and navigates to another document | The same draft and thread survive; the late response stays with its origin and returning to the thread reveals its verified anchor or explicit unattached evidence (REQ-001/003/009/012/039). |
| SCN-123 | An edit request has captured three posted comments and is running | The user posts a later comment | Posting succeeds independently, the request retains its original capture, and no additional agent starts (REQ-003/004). |
| SCN-124 | An explicit Ask agent request is running | The provider returns a proposed source change | The result is refused atomically; no answer/proposal is published and source stays unchanged (REQ-004/005/007). |
| SCN-120 | An opened project has saved discussions and configured discovery directories | The user chooses Rename from its visible three-dot menu and restarts | The new label persists, while source paths/bytes, project/spec identities, settings and histories are unchanged (REQ-028). |
| SCN-121 | A project has a watched catalog and retained discussions | The user chooses Remove from Opened Projects, restarts and later re-adds the same verified folder | Its rows/watches stay removed until explicit reopening; re-adding restores the same identity/settings/history without deleting source or duplicating sessions (REQ-028/035). |
| SCN-122 | A project has unsaved discussion input, an in-flight scan or pending work | The user requests Remove from Opened Projects | Unsaved input is saved or removal is visibly blocked; late scans cannot restore the row, pending work/recovery is preserved, and other projects remain unchanged (REQ-013/015/028/031). |

## Source-attached discussion overlay — 2026-09-14

Opening an inline discussion or draft overlays following content directly below the commented block, aligned to its full width. The card stays attached to the block while the document scrolls; it does not float at a fixed viewport position or move beside/above the source. Offscreen clipping preserves that relationship. Add scroll extent only after the document so the final block's discussion can be reached without moving existing content. The transcript scrolls independently. Use compact controls and a short composer without repeating the visible source excerpt. Close, resolve, delete, message actions and shared drafts remain available. This supersedes the earlier fixed-viewport overlay interpretation; proposal diff placement is unchanged.

### Reader and discussion presentation clarification — 2026-09-14

Background changes SHALL NOT repeatedly reload an open document. Unrelated repository or specification-file events SHALL leave its displayed revision unchanged. A changed open file SHALL show a concise notice with an explicit Reload action. Existing missing-source reconciliation and explicitly accepted proposal refresh remain applicable. Custom discussion headers SHALL use the native macOS close control at the upper left. Comment input SHALL grow with wrapped text through fifteen visible lines before scrolling; short discussion transcripts SHALL occupy their measured content height, with bounded scrolling for longer content.

### Message corrections and provider progress — 2026-09-14

Expose a direct Edit last message action for the latest human comment before agent admission. Once an agent captures a message or responds after it, corrections require a new message; retain existing version history. Rust rejects stale correction attempts against captured messages, including while preparation is pending. Decode schema-wrapped commentary for display and keep incomplete structured commentary private; progress never commits an answer or proposal. Existing persisted formats remain unchanged.

### Authorized session reliability correction (2026-09-15)

Posting a comment SHALL never start or steer an agent. Users SHALL select any posted human comment for Ask agent, Request edit, or explicit Steer agent while a turn is running. Other discussion messages are background, not independent requests for an answer. Steering SHALL target the observed live provider turn and retain exact message/version and delivery status; retries SHALL reconcile the same identity. Completion races SHALL not start a new turn. Model/effort changes and compatible runtime updates SHALL preserve thread identity. Actual message text SHALL be delivered in protocol input, independently of file reads. Required filesystem restrictions SHALL remain enforced across updates.

Agent questions SHALL support blocking and asynchronous modes, concurrent requests, visible option descriptions and explicit answer submission. Async questions SHALL remain answerable while the agent runs. Provider resolution, completion and interruption SHALL disable late RPC responses while preserving drafts. True async message questions SHALL allow explicit answers to be posted after completion without invoking an agent. During a live turn, explicit answers SHALL use correlated steering, with confirmed and uncertain delivery represented separately. Retryable provider errors SHALL not terminate a turn or cause duplicate client submission.

### Adjustable inline discussion width — approved 2026-09-15

The inline discussion card SHALL provide a draggable right edge and keyboard/accessibility width adjustment. The preferred width SHALL remain selected while browsing discussions in the reader, clamp to available reader space and preserve the source anchor and automatic content height.

In an active run, Discuss and Propose changes SHALL deliver the submitted comment as steering to the run captured at submission. Comment SHALL remain save-only. If that run finishes before delivery, the application SHALL report the delivery outcome and SHALL NOT implicitly start another run.

### Compact sender wrapper and mode labels — 2026-09-15

Display the composer modes as Comment, Ask and Agent. Ask retains answer behavior; Agent retains reviewed edit behavior. Place the sender avatar to the left inside the same rounded wrapper as its metadata and message body, eliminating the separate avatar-height header row. Retain font-relative content padding and measured renderer height.

### Session chat choices and provider defaults — 2026-09-15

Each discussion SHALL autosave its Comment/Ask/Agent mode, model and reasoning effort, shared only by presentations of that discussion and restored across navigation and app restarts. Changing one discussion SHALL NOT change another discussion or its captured active action. New discussions SHALL start in Comment using provider defaults until they acquire their own model selection. Metadata refresh SHALL preserve selections, including unavailable models, without silently substituting another model. Provider Settings retains Inline Chat, Capabilities, Prompts and Diagnostics; explicit defaults remain separate from discussion choices. Empty unposted composers SHALL remain transient until they acquire nonblank content. Quit SHALL flush pending choices; a failed save SHALL preserve them visibly and prevent successful close acknowledgement. Existing discussions with no saved choices SHALL recover their latest requested model and reasoning from retained run history where available; previously unsaved modes SHALL initially use Comment. Restoring choices SHALL never start a provider turn. This persistence correction was requested on 2026-09-18.

### On-demand unresolved review comments — approved 2026-09-16

A global Ask or Agent request SHALL make the target specification's unresolved, posted inline/global discussions and notes available for on-demand reading. Other discussion bodies SHALL NOT be injected into the prompt automatically. The current conversation SHALL retain its existing continuity behavior. Resolved/deleted discussions, other specifications and unposted drafts SHALL be excluded. Each action SHALL freeze the eligible discussion/message/resolution versions and historical anchor evidence; later changes SHALL require a subsequent action. The agent SHALL receive a compact lookup instruction and read the snapshot when the user references comments. If the bounded lookup cannot include all eligible input, it SHALL report unavailability explicitly without presenting a partial set as complete or preventing unrelated conversation.

In Agent mode, an instruction such as “review my unresolved comments and refine the spec” SHALL support one reviewed proposal across existing supported specification files. Canonical source SHALL remain unchanged until explicit Accept. Ask SHALL remain answer-only. Neither lookup, proposal creation nor acceptance SHALL resolve discussions implicitly. Direct-write iterations and Keep/Undo remain separate, deferred work for this request.

### Catalog, efficient proposals and native interaction — approved 2026-09-16

- Agent SHALL support command-produced scratch files identified by path and SHA-256, and compact exact text replacements against captured source. Full replacement text SHALL remain compatible. No representation SHALL bypass proposal review, source revision checks, acceptance or grouped recovery. Canonical files SHALL remain read-only during proposal generation.
- Each project SHALL initially show at most five specifications, followed by Show more when needed. Search SHALL include all specifications; a selected specification SHALL remain visible.
- Projects SHALL support Last update time, Last activity and Manual order with native drag ordering. Specifications SHALL support Last update time, Last activity and alphabetical ascending/descending. Native menus SHALL mark the selected option; order choices SHALL persist across restart.
- Update time SHALL use filesystem modification metadata, independently from activity. Activity SHALL include posted messages, corrections, agent answers and resolution changes, excluding reading and unsent drafts. Project dates SHALL aggregate available specifications.
- Command-F SHALL follow tree/reader focus. Document search SHALL support next/previous and Escape; source mode SHALL use native text finding. Text selection at either document edge SHALL scroll and extend in that direction, accelerate within a bound, and stop on release/cancellation.
- Inline discussion opening and project expansion SHALL use brief native transitions, respect Reduce Motion and preserve source geometry. The save-only mode SHALL be named Comment.
- Agent replies SHALL have a Copy action. Discussion Copy SHALL export all posted current message versions plus original inline evidence as readable Markdown, excluding unposted drafts and runtime metadata; limits SHALL report an error instead of a partial export.
- New and touched interface text SHALL use sentence case, as specified in AGENTS.md.

### Question navigation and comment visibility — approved 2026-09-17

Each agent question request SHALL display one question at a time with Previous/Next arrow controls and its position in the request. Selecting an option or pressing Return on a nonempty custom answer SHALL advance to the next question, retaining answers when navigating back. The final answer SHALL remain available for explicit Send answers or Post answers. Opening an inline comment SHALL scroll only as needed to reveal its measured card beneath the source block, including large diagrams; subsequent manual scrolling SHALL remain under user control.

Question forms SHALL appear only for unanswered live requests in the current active run. Successful submission, provider resolution/timeout, completion, stop, failure or interruption SHALL remove the form from the discussion composer. This also applies to true async message questions and supersedes their earlier post-completion presentation. Retained drafts and posted answer messages SHALL remain stored; a failed submission while the request remains live SHALL keep its form and error available.

### Suggestion continuation and history — approved 2026-09-18

Posting a new human message SHALL reject all outstanding suggestions in that discussion in the same durable transaction and collapse their presentation. Other discussions SHALL remain unaffected. Retried message receipts SHALL NOT reject suggestions published after the original submission. An already prepared source operation SHALL retain recovery authority. Merely editing an unsent draft SHALL NOT reject a suggestion.

Each suggestion SHALL appear after its originating agent answer, or the last message at publication when no answer exists, before later continuation messages. Accepted and rejected suggestions SHALL default to a compact, expandable history row without Accept/Reject actions. Full retained review SHALL remain accessible. Acceptance and message posting SHALL NOT implicitly resolve the discussion.

### Inline prompt refinement — approved 2026-09-18

The Refine control SHALL be a small native button without a settings shortcut. Settings → Prompt refiner SHALL offer skill selection even when no specification is selected. Optional details SHALL appear on info-icon hover or activation. The prompt MAY include one `{{comment}}` placeholder; the draft SHALL replace it or, when absent, be appended once. Duplicate placeholders SHALL be rejected so the draft is never inserted twice.

Every discussion composer SHALL offer a compact Refine action for its unsent draft. Personal global settings SHALL select custom refinement instructions, explicit skills through the existing skill-aware editor, and an independent model/reasoning choice; no per-discussion refinement model is required. A refinement SHALL run asynchronously only after an explicit click, replace the unchanged draft on verified completion, and leave sending to the user. It SHALL NOT post a message, steer an active conversation agent, modify source files or change the discussion's model. Cancellation, failure, invalid output, intervening edits, submission and session closure SHALL preserve the current draft and prevent late replacement. The user SHALL be able to undo the latest replacement until editing the draft. Explicit skill selections in the original draft SHALL be preserved without activation by refinement.
