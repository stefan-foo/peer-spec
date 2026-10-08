# Implementation Tasks — SPEC-014 Chat-first discussions and specification drafting

## Status, scope and inputs

- Status: **Proposed worklist, 2026-10-08.** Schema numbers: T1 took schema 14 (inbox indexes), so T4 is schema 15 and T6 schema 16 wherever this plan and the design say 14 and 15. Not reviewed by the user. Under D7 the user authorized implementation on the proposed defaults P1–P4 while unavailable; tasks run in the order below, one vertical increment at a time, and each stays revisable at the user's review. The schema 14 and 15 upgrades are part of that authorization only as transactional, data-preserving upgrades (AGENTS.md).
- Revised the same day for the user's decisions D8 and D9 (recorded in the requirements by the coordinator): Home has no start composer or destination pop-ups (REQ-076.3, 076.4 deferred); specification discussions take the whole content area; project discussions keep their core design, come after the inbox and the bell, and have no interface entry point until the user decides one (gate G2).
- Inputs: [requirements](requirements.md) (D1–D9, P1–P4), [design](design.md) (decisions DD-01–DD-21), [ADR-001](adrs/ADR-001-discussion-owner-and-creation-proposals.md), [analysis](analysis.md), [experience direction](../../desktop/design/experience-direction-2026-10-08.md) (not decided), [SPEC-007](../SPEC-007-core-foundations/requirements.md) and [SPEC-008](../SPEC-008-tauri-desktop/tasks.md) (read-only background).
- Baseline: `214de31` on `feature/SPEC-004-tauri-desktop`. Code references were verified against it (design header).
- Boxes: **Implemented** means code written and its listed Windows checks passed. **Verified on Windows** means the listed interface or end-to-end checks passed on screen. **Verified on macOS** means the listed macOS commands passed in a Mac session. A task is done when every listed box is checked. Each task updates this file's status bullets with what ran, what did not and the exact command still to run.
- Sizes: S (under half a day), M (about a day), L (two to three days), XL (more; split before starting).
- **D12 provider at launch (2026-10-08).** *Implemented; verified on Windows (Settings only).* The host starts one model discovery after the workbench opens (launch, Retry, Start fresh) on the core's external lane (`Workbench::discover_agent_at_launch`, `agent/launch_discovery.rs`); `close` cancels it. Windows adopt it through `latest_agent_setup` (waits without a lane thread, starts nothing); Refresh models stays manual and replaces the latest result. Same increment, bug fix: the composer reported "Codex is unavailable" while discovery found Codex, because only discovery resolved a saved Codex app path whose version an update replaced; `persistence::settings_at` now applies the one executable rule for every reader and writers keep the saved path. Ran: `core-test` `launch_discovery persistence:: composer:: agent::providers::codex::executable` (29 passed; renamed test rerun, 3 passed), host `test -p peer-spec-desktop --lib` (45 passed, bindings unchanged), `cargo fmt --all -- --check`, `npm run typecheck`, `npm run lint`, `npx vitest run src/features/composer src/features/settings` (92 passed), `node scripts/e2e/run.mjs settings` on the debug build (Agent page showed Codex Ready with a time, no Refresh pressed; first run failed once on "did not exit within 20 s of Ctrl+Q", the rerun passed). Not run: a composer on screen right after launch; macOS (no FFI or Swift change). Follow-up the same day: `close` waits, within its bound, for the cancelled launch discovery (whose transport kills the provider tree) to settle (`close_ends_a_running_launch_discovery_and_its_provider`); a saved path that cannot be resolved is the composer's `ProviderUnavailable` reason, not an error (`an_unresolvable_saved_executable_is_a_provider_reason_not_an_error`). Core 24 passed; `settings` e2e passed 3 of 3; quitting right after the window rendered exited in under 1 s twice. The earlier 20 s Ctrl+Q failure did not recur; a Ctrl+Q sent before the interface renders (or on a refusal screen) is not handled, a harness timing hazard. The e2e harness still uses the installed Codex: a pre-written `settings.toml` makes the new data folder "not a data folder", so a fake-provider default needs a launch option.

### Gates

- **G1 Design review.** *Open.* The user has not reviewed design.md; D7 lets T1–T4 and T6–T7 proceed. A review that changes a decision updates the affected tasks before they continue.
- **G2 Project discussion entry point.** *Decided (D11, 2026-10-08): Home start composer with a project selector and the project page.* Formerly open (D8): No interface path creates a project discussion. T5 and T8 wait for the user's decision; T4, T6 and T7 are core and host work, testable without it.
- **G3 REQ-082 scope.** *Open (Q5).* T11 is not authorized.
- **G4 Mac session.** T9 needs an Apple Silicon Mac; until then every macOS box stays open and is reported as not run.

### Validation commands (Windows host)

| Purpose | Command |
|---|---|
| Focused core tests (loads MSVC and the reviewed SQLite; run alone, the target dir is shared) | `pwsh scripts/test-core.ps1 -p peer-spec-core <filter>` |
| Core integration test file | `pwsh scripts/test-core.ps1 -p peer-spec-core --test <file>` |
| Host crate tests (close any running Peer Spec app first: the CEF build step copies `libcef.dll` into the shared target) | `pwsh scripts/test-core.ps1 -p peer-spec-desktop --lib` |
| Regenerate TypeScript bindings, then rerun the host tests | `$env:PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1; pwsh scripts/test-core.ps1 -p peer-spec-desktop --lib bindings` |
| FFI compiles (host, and for macOS with the stub SQLite environment used in SPEC-008 C4) | `cargo check -p peer-spec-ffi` and `cargo check -p peer-spec-ffi --target aarch64-apple-darwin` |
| Formatting | `cargo fmt --all -- --check` |
| Interface (in `desktop/`) | `npm run typecheck`, `npm run lint`, `npx vitest run` |
| End-to-end on the debug app | `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs <scenario>` |
| macOS (Mac session only; report as not run elsewhere) | `./scripts/test-core.sh -p peer-spec-core <filter>`, `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh`, `./scripts/test-native-<area>.sh` |

Run each check once after the task's final coherent edit (AGENTS.md "Validation"); never hand-edit `desktop/src/generated/bindings.ts` unless the regeneration cannot run, and then say so.

## Increment 1 — Inbox, Home and bell (specification discussions)

### T1 Inbox groups and the cross-specification inbox query

- [ ] Implemented
- [ ] Verified on Windows
- [x] Implemented (2026-10-08, merge 77b3cee)
- Status 2026-10-08: **implemented** by Codex (`10e153c`, merged in `77b3cee`). `Workbench::discussion_inbox(project_id, DiscussionInboxFilter, cursor) -> DiscussionInboxPage` (rows with project and specification ids and titles, keyset cursor over group rank, activity and ordinal, per-group counts and `waiting_for_you_count` = NeedsInput + ReadyForReview, one read snapshot); `DiscussionSummary.group: Option<DiscussionGroup>` (none when resolved); `DiscussionGroupChanged { project_id, specification_id }` replaced `DiscussionAttentionChanged` and also covers Working changes. **Schema 14** = two indexes for the inbox (transactional upgrade from 13, no row rewritten). Consequently the project-discussion rebuild planned below as "schema 14" (T4) becomes **schema 15** and the creation records (T6) **schema 16**; read the numbers in T4, T6 and design §3.2, §6.6 accordingly. Unposted drafts are not listed (they are not discussions yet). Checks (Codex, Windows): 62 focused core tests (inbox, summaries, change feed, wire, follow-ups, queue presentation, upgrade and rollback), host 43 incl. bindings, FFI check, interface typecheck, lint and 26 tests; inbox statement ~8.5 ms over 301 discussions and 300 jobs. Not run: macOS. Swift follow-up: `mac-session.md` §27. The specification view's list adopts `group` with T2.2.
- Objective (REQ-077.1–077.4, 077.6 for specification and block discussions): a derived `DiscussionGroup` on `DiscussionSummary` (NeedsInput, ReadyForReview, Working, Unread, Recent; first that applies), a cross-specification keyset-paged inbox query with an optional project filter replacing `Workbench::waiting_discussions` (uncommitted Home work in `conversations/summaries.rs`), per-group counts, a generalized group-change notice replacing `DiscussionAttentionChanged`, and the specification list using the same groups and Open/Resolved vocabulary.
- Requirement passed to T1's author (design §5.2): the notice must be able to identify a project owner later (carry the conversation and its owner, or be extended in T4 without changing its meaning). Unposted drafts first in Recent.
- Traceability: REQ-077.1–077.4, 077.6; SCN-268, SCN-269 (specification part).
- Size: L.

### T2.1 Home: waiting strip, Home row and last specification

- [ ] Implemented
- [ ] Verified on Windows
- Status 2026-10-08: **in progress** (UI worker; uncommitted changes in `desktop/src/features/home/` (`HomeView.tsx`, `home.css`, `homeModel.ts`, `WaitingStrip.tsx`, `useWaitingDiscussions.ts`), `desktop/src/ipc/discussions.ts`, `crates/peer-spec-desktop/src/commands/discussions.rs`, `scripts/e2e/scenarios/home.scenario.mjs`). Scope reduced by D8 on 2026-10-08.
- Status 2026-10-08 (end-to-end check): `node scripts/e2e/run.mjs home` passes on Windows (debug app, CEF), and its screenshots (`.build/e2e/home/01-home.png`, `02-reopened-on-specification.png`, `03-home-again.png`) show Home with its Home row selected and no document tools in the title bar, the reopened window on its last specification with its project expanded, and Home again after the Home row. Fixed on the way: a restored specification was hidden in a collapsed project, and a saved specification that is listed but unavailable was overwritten with Home. Not shown on screen: the "Waiting for you" strip and the Home row count (the fixture runs no agent, so nothing waits). The Home glyph is still the `NotePencil` stand-in: Phosphor's `House` is not among the vendored glyphs. Boxes stay open.
- Objective (D6 as narrowed by D8): Home shows the "Waiting for you" strip from the inbox (T1 query once merged; `waiting_discussions` until then), New specification… (the existing Add specification dialog), the Home row in the sidebar with its count, and reopens the specification last selected in each window when it is still available (REQ-076.2, DD-19: window state under the data directory). No destination pop-ups, no start composer, no skill chips (REQ-076.3, 076.4 deferred).
- Owned: `desktop/src/features/home/*`, the window-state persistence for the last specification, `scripts/e2e/scenarios/home.scenario.mjs`.
- Validation: interface checks; `node scripts/e2e/run.mjs home` (strip, Home row count, relaunch reopens the last specification, Home after that specification is removed).
- Traceability: REQ-076.1, 076.2, 076.6, 077.1 (presentation); SCN-266.
- Size: M.

### T2.2 Specification discussions layout (redesign)

- [ ] Implemented
- [ ] Verified on Windows
- Status 2026-10-08: not started. The user reopened the layout (D9 revised): the shape comes from `desktop/design/discussions-layout-2026-10-08.md` (in progress), which must keep a view of all discussions, consolidate today's surfaces, and weigh the native rail and its scroll-bar markers. The objective below is the full-width option, kept as one candidate.
- Status 2026-10-08: increment 1 of the layout document's Option 1 implemented in the desktop interface (DESIGN.md improvement 67): Document and Discussions views of the content area, switched by the file strip's trailing Discussions tab (needs-you count) and Ctrl+Shift+D, each keeping its state; one list (Needs you, Open without those, Resolved via Show; both scopes, every file) beside one thread, the first row selected, a start field for specification-wide discussions (D8); block threads quote their passage with Show in document (Alt+Enter); the card's action is Open in Discussions; one column below 760 px of content. Removed: the pane beside the reader, "Choose a discussion", the `ShownAtPassage` state, the sidebar ejection (`discussionsRoom.ts`) and the toolbar toggle. Checked: `npm run typecheck`, `npm run lint`, `npx vitest run src/app src/features/discussions src/features/home src/features/reader` in `desktop/`. Not run: `node scripts/e2e/run.mjs discussions home` (the discussions scenario was rewritten for the acceptance checks) and any on-screen check, so the boxes stay open. Not built: the list's file filter, Ctrl+Tab into Discussions, Ctrl+1/Ctrl+2 back to Document, F6, scroll-bar marks (increment 2). Swift: `mac-session.md` §28.
- Status 2026-10-08 (end-to-end check): `node scripts/e2e/run.mjs discussions` passes on Windows (debug app, CEF; window 1200 x 800, then emulated 1500 x 1000 and 900 x 700), and the screenshots `.build/e2e/discussions/01-document.png` to `07-discussions-900-thread.png` show the checks of the layout document: no column beside the reader, the sidebar kept, the reader's prose 720 px wide, one list with both kinds of discussion and the thread beside it, the block thread's passage with Show in document opening the card under its block, the reading position kept across two Ctrl+Shift+D, the 1500 px thread text capped at 720 px and centred, and one column with Back to list at 900 px. Changed after the first run: the reader's text column and the thread's text are capped at 720 px (`renderer/hosts/tauri.html`, `discussions.css`), and a closed card frame's last message no longer shows a "message was rejected" banner after Show in document. Not captured: light and dark appearance of the Discussions view, and a thread with a Question (the fixture runs no agent). Limit found: with keyboard focus inside the reader's frame the keyboard-only shortcuts (Ctrl+K, Ctrl+Shift+D, Ctrl+Tab) do not reach the app, because the frame is sandboxed and the renderer protocol has no key message; the harness moves focus to the page before it sends a shortcut. Boxes stay open.
- Status 2026-10-08: increment 2 (scroll-bar marks) implemented in the desktop interface (DESIGN.md improvement 69): a 14 px overview track beside the Document view's scroll bar from the shared renderer's `scrollOverview` extents, now enabled with each passage's last span (no protocol change): a bar per open block discussion (a dot when its core group is NeedsInput or ReadyForReview) and a diamond per placed suggestion slot, buttons named after their discussion or suggestion, a track label counting both; a click reveals the card or slot, a wheel over the track scrolls the reader. Same change: experience direction increment 5, the core's `outstanding_proposals` read feeding the review collector and the file strip's change dots. Checked on Windows: focused core tests (`outstanding_proposals`, `review::presentation`, `wire`), host tests with regenerated bindings, FFI check, interface typecheck, lint and `npx vitest run src/features/review src/features/reader src/app`, and `node scripts/e2e/run.mjs review reader` on screen (dark appearance, 1500 x 1000; `review` passed four runs in a row). Not checked: light appearance, reader zoom other than 100 %, Reduce Motion on screen (the marks have no animation), per-file discussion counts on the strip's tabs (not built). Swift: `mac-session.md` §30.
- Status 2026-10-08 (discussion rail, D10): Document shows the native rail as the in-document overview (DESIGN.md improvement 71; the Discussions view stays the full list): the shown file's block discussions in the margin right of the 720 px text, level with their blocks and stacked without overlap, scrolling with the text in the content surface's scroll content; glyph (kind or attention), one-line title and unread dot, the whole title and lines on hover or focus; click, Enter or Space opens the card at the block without moving the reading position; one tab stop with Up/Down/Home/End; a sticky toggle hides it for the window; markers only (24 px) in a margin under 184 px. The renderer's marker extents (`scrollOverview`) feed it; `renderer/renderer.js` now reports them as soon as overview reporting is enabled. Checked: `npm run typecheck`, `npm run lint`, `npx vitest run src/features/reader src/features/discussions` in `desktop/`; `node scripts/e2e/run.mjs discussions` passes on Windows, with `.build/e2e/discussions/01b-1200-rail.png` and `01b-1200-rail-card.png` (markers at 1200 x 800) and `05a-1500-rail.png` and `05a-1500-rail-card.png` (titled entry at 1500 x 1000, card opened from it). Not captured: light appearance of the rail, several discussions stacking on screen, Reduce Motion. Not built: Swift's status filter, pin/dock, queue position and working spinner per entry. Merged with increment 2 (improvement 69): the rail and the overview track read one `scrollOverview` report through one parser (`desktop/src/features/reader/scrollOverview.ts`), enabled once with each passage's last span; the rail places entries at each extent's start. With overview reporting on, `renderer/hosts/tauri.html` keeps the frame's horizontal scroll bar visible (the host scroller keeps the vertical one). Checked after the merge: `npm run typecheck`, `npm run lint`, `npx vitest run` in `desktop/`, and `node scripts/e2e/run.mjs discussions review reader toolbar` on Windows (rail and track side by side in `.build/e2e/discussions/05a-1500-rail.png`, `01b-1200-rail.png` and `.build/e2e/review/01b-overview-marks.png`, no overlap). Not seen on screen: a document wider than the frame with overview reporting on.
- Candidate objective: when shown, the specification's discussions take the whole content area: one list (specification and block discussions together, grouped as T1 defines, Open/Resolved filter) and the selected thread, replacing the reader until closed; the reader returns with its reading position kept. A new specification discussion starts here (only with a specification selected). Block discussions keep their in-document card; selecting one in the list returns to the reader at its block. Remove the pane beside the reader and its width rules (`desktop/src/app/discussionsRoom.ts`, `App.tsx` layout).
- Owned: `desktop/src/features/discussions/*`, `desktop/src/app/App.tsx` layout parts, `desktop/DESIGN.md` entry, `scripts/e2e/scenarios/discussions.scenario.mjs`.
- Contracts: none in the core (uses `discussion_summaries` with both scopes and T1 groups).
- Validation: interface checks; `node scripts/e2e/run.mjs discussions` at 1200 x 800 and 1500 x 1000 (list and thread fill the content area, reader returns at the same position, a block row opens the card at its block); `docs/features/discussions.md` updated.
- Traceability: D9; REQ-077.4 (presentation).
- Depends on: T1 for groups (can start on the current list). Size: M.

### T3 Durable bell from inbox state

- [ ] Implemented
- [ ] Verified on Windows
- Status 2026-10-08: core and host `bell` / atomic `mark_discussions_read`, the unread agent
  reply summary flag and FFI mapping built; no schema change. Direction C replaces the bell
  and Activity with Agent Status, shared Home rows/count, durable replies, Working / Stop,
  shown-specification mode and Pause / Resume, and an Edit history dialog. Session completions
  removed. Regression tests include SCN-271 reopening the same data directory and observed
  versions; toolbar e2e asserts one agent item (no bell, no Activity) and screenshots the
  open popover. Windows checks passed: core `--lib -- conversations:: change_feed wire`
  (46, incl. the five `bell_tests`, SCN-271 reopen), `peer-spec-desktop --lib` (45, bindings
  regenerated), `check -p peer-spec-ffi`, typecheck, lint, Vitest agent/editing/home/app (118).
  Seen on screen only empty (idle glyph and popover with no rows, `.build/e2e/toolbar/
  01-toolbar.png`, `01b-agent-status.png`); toolbar passed once, then failed in later runs at
  steps unrelated to the status (Ctrl+Tab, Home after restart), and `home` fails clicking the
  collapsed fixture specification after restart. Working, Needs you, Replies rows, Stop and
  restart persistence **not seen on screen**. Swift adoption recorded in mac-session.md §31.
- Objective (REQ-078, P4, design §5.3, DD-14): the bell lists the same durable state as the inbox, survives restart and empties when causes are resolved or replies are read.
- Core (`conversations/summaries.rs`, owner of list rules):
  1. `DiscussionSummary.has_unread_agent_reply: bool`: unread and the newest message's actor is not `local-human`, derived in the summary projection beside `preview_author`.
  2. `Workbench::bell(limit: u32) -> BellPage { items, attention_count }`: open inbox rows in NeedsInput then ReadyForReview (group order, newest activity first), then open rows with `has_unread_agent_reply` not already listed, read in one read transaction; `attention_count` = NeedsInput + ReadyForReview over the whole inbox (also the Home count). Reads no source file.
  3. `Workbench::mark_discussions_read(targets: Vec<ReadTarget { conversation_id, message_version }>)`: one writer transaction; each discussion is marked read up to its observed version only; a deleted or unknown target fails the whole call with `NotFound` (same rule as `resolve_discussions`). Publishes `ConversationChanged` per changed discussion and the group notice.
- Contracts: `DiscussionSummary` gains a field (wire pin in `wire/tests.rs`); new `BellPage`, `ReadTarget` (`deny_unknown_fields`); FFI: map `has_unread_agent_reply` into its `DiscussionSummary` record (Swift ignores it); `bell` and `mark_discussions_read` are not exposed to Swift.
- Host: commands `bell`, `mark_discussions_read` (`commands/discussions.rs`, `names.rs`, `capabilities/main.json`, `lib.rs`), bindings regenerated.
- Interface (UI shape pending the experience direction): the bell (`desktop/src/features/agent/NotificationInbox.tsx`) lists `bell()` rows with Mark replies read; the session-only completion list is removed; the Home row count uses `attention_count`; refresh on the group notice and `ConversationChanged`.
- Tests (core): a pending proposal and an unread agent reply are listed and stay after reopening the workbench from the same data directory; rejecting the proposal and marking the reply read empties the bell (SCN-271); a reply posted after the observed version stays unread; resolved discussions never appear; a human's unread message is not an agent reply. Interface: Vitest for the bell model.
- Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core conversations::summaries`, `pwsh scripts/test-core.ps1 -p peer-spec-core wire`, host tests with bindings regeneration, `cargo check -p peer-spec-ffi`, interface checks; on screen: restart keeps the bell.
- Docs: `docs/features/discussions.md` (bell from durable state).
- Traceability: REQ-078.1–078.3 (078.3 for specification and block discussions); SCN-271; SCN-270 bell half (project part in T4).
- Depends on: T1. Size: M.

## Increment 2 — Project discussions (core first; interface waits for G2)

### T4 Project discussions: ownership, posting and Ask/Comment turns from the repository root

- [x] Implemented (2026-10-08, T4a–T4c)
- [ ] Verified on macOS (FFI and native app compile; T9)
- Status 2026-10-08: **T4a implemented** (steps 1–3, 6, 8 for conversations and drafts, 9 for drafts); **T4b** (steps 4–5: runs, skills, citations) and **T4c** (step 7: inbox and notices) are open. Schema numbering: T1 took 14, so this rebuild is **schema 15** (`storage::upgrade_to_15`, delegating to `conversations::upgrade_to_15` and `agent::upgrade_to_15`), and the creation records of T6 become schema 16. Store: `conversations`, `drafts`, `agent_reservations` rebuilt with nullable `specification_id`, `project_id`, the exactly-one and `project_id IS NULL OR scope='global'` checks and the partial owner indexes; `storage::upgrade` switches foreign keys off around a rebuilding transaction and runs `foreign_key_check` and `quick_check` before commit; `storage::rebuild_table` keeps the `sqlite_sequence` mark and renames under `legacy_alter_table=ON`, so the triggers of other tables that name `conversations` survive unchanged (the upgrade test compares every trigger). Core: `DiscussionOwner` (externally tagged, unknown fields refused); `Conversation`, `Draft`, `DiscussionSummary`, both deletion previews and `ShutdownDraft` carry `specification_id: Option` and `project_id: Option` with `owner()`; `start_chat_draft(&owner, id)` (a project must be registered and opened), `list_drafts(&owner, after)`, posting takes the draft's owner; reply drafts, correction, rename, read, resolve, export ("Project: <label>") and deletion work for project discussions; `remove_project` also refuses while a reservation names the project, and a removed project's drafts are refused until it is added again. Ask, Agent and steering in a project discussion are refused with `Unavailable("Ask and Agent turns in project discussions are not available yet.")` before anything is posted; specification-only paths (composer state, editing queue, anchors) call `require_specification()` (`Conflict`). Project discussions get no group notice and are not in the inbox until T4c. FFI: signatures unchanged, `TryFrom` refusing project-owned values (`mac-session.md` §32); no Swift edit. Host: `start_chat_draft` and `list_drafts` take `owner`; bindings regenerated; interface compile fixes only (no UI). Checks (Windows): `core-test-b.ps1 -p peer-spec-core --lib -- storage conversations projects change_feed wire` 96 passed; `--test baseline_store --test conversations --test agent_runs` 6, 20 and 5 passed (6 ignored as before); host `test -p peer-spec-desktop --lib` 45 passed with regeneration; `test -p peer-spec-ffi --lib` 1 passed; `cargo fmt --all -- --check`; `npm run typecheck`, `npm run lint`, `npx vitest run` (450 tests). Not run: macOS (`./scripts/test-core.sh -p peer-spec-core storage conversations`, `build-app.sh`), `cargo check -p peer-spec-ffi --target aarch64-apple-darwin`, `--test project_trust`, `--test references`, the 5,000-discussion inbox measurement (T4c).
- Status 2026-10-08: **T4b implemented** (steps 4–5: runs, skills, citations); **T4c** (step 7: inbox and notices) is open. Core: `RepositoryContext::resolve_project` (Git root above the project folder, else the folder; root = working directory) and `resolve_owner`; `AdmissionContext` prepared per owner; `freeze_prepared` branches on the owner (project: opened project, no editing lookup, `automatically_apply_edits=false`, `PrepareWorkerRequest` refused, `RequestEdit` refused with `InvalidInput("Agent mode in project discussions creates specifications; it is not available yet.")`); admission checks `require_trusted_project` before the lease and any provider (`ProjectNotTrusted`, SCN-273); `act()`, `begin_agent_action` and follow-ups never queue a project run (Agent-mode follow-ups are refused when kept); capture `Manifest.specification_id: Option` (`serde(default)`) and `project: Option<ProjectCapture>` (project id, identity, label, roots; `pending_creation` is left to T6); `build` copies no source for a project run; a `peerspec_project` scope context replaces the specification parts; reservations carry `project_id`. `AgentRun` and `ShutdownRun`: `specification_id: Option`, `project_id: Option` (`serde(default)` on the snapshot), `AgentRun::owner()` and `require_specification()` on specification-only paths (queue wake-up, reconciliation, edit publication in `review.rs`); `publish_run`, run settlement and spawn failure skip editing notices for a project run (group notices for project discussions stay T4c). Steering and follow-ups prepare their repository by owner. Skills: `discover_skills(&owner)`, `validate_skill_mentions(&owner, …)`, `discover_refinement_skills(Option<&DiscussionOwner>)` (project: trust check, discovery at the repository root, project label as origin). Citations: `resolve_reference(&owner, …)`; the project branch resolves repository-relative (or absolute inside the repository) paths only, with the same escape, excluded-directory, symlink and launcher rules, and maps a file inside a registered specification of the same project to `ReferenceTarget::Specification`. FFI: `AgentRun.specification_id` and `ShutdownRun.specification_id` are `Option<String>`; skills, refinement and reference functions wrap `DiscussionOwner::Specification`; no Swift edit (`mac-session.md` §33). Host: `discover_skills`, `validate_skill_mentions`, `discover_refinement_skills` (optional) and `open_reference` take `owner`; bindings regenerated; interface IPC wrappers keep their specification signatures and pass a specification owner; `quitFlow.test.ts` fixture gains `project_id`. Tests: `agent::project_run_tests` (fake provider: Ask cwd = Git root above the project, capture without source, reservation and manifest name the project, Agent mode refused for submissions and follow-ups, question answered, follow-up delivered as the next turn, Stop, steering an ended turn starts a new turn, no editing job; startup recovery interrupts an unowned project run; project and personal skills discovered at the repository root with `fake-codex`, and a `$` mention validates and is refused after its package changes), `agent::repository` (Git root above; plain folder; replaced folder refused), `tests/project_trust.rs` (untrusted project: Ask refused with `ProjectNotTrusted`, nothing posted, skills refused), `tests/references.rs` (project citations), `tests/conversations.rs` (Agent mode typed refusal; untrusted Ask), FFI `a_run_maps_its_optional_specification`. Checks (Windows): `core-test-b.ps1 -p peer-spec-core --lib -- agent conversations references projects wire` 312 passed, 1 failed (`scheduling_session_pending_mode_allows_waiting_chat_updates_and_personal_ask_only`, its 5 s `await_terminal` deadline under the parallel load; passed alone), 11 ignored; `--test agent_runs --test conversations --test project_trust --test references` 5 (6 ignored), 20, 2 and 6 (1 ignored) passed; `cargo fmt --all -- --check`; host `test -p peer-spec-desktop --lib` 45 passed with regeneration; `test -p peer-spec-ffi --lib` 2 passed; `npm run typecheck`, `npm run lint`, `npx vitest run` (456 tests). Not tested: provider title adoption in a project run (conversation-keyed, unchanged code path). Not run: macOS (`./scripts/test-core.sh -p peer-spec-core project_run_tests repository references`, `build-app.sh`), `cargo check -p peer-spec-ffi --target aarch64-apple-darwin`, end-to-end (no scenario calls a changed command).
- Status 2026-10-08: **T4c implemented** (step 7: inbox and notices); **T4 complete**. Core: the shared summary projection (`conversations/summaries.rs` `SUMMARY_ROWS`) left-joins `specifications` and joins the project by `COALESCE(c.project_id,s.project_id)`, so rows carry where they live: `project_id` (owning project, else the specification's), `project_title` (the project's label) and `specification_id`/`specification_title` absent for a project discussion; `DiscussionInboxRow` and `BellPage` keep their shape (bindings regenerated for doc comments only). Membership (`inbox::IN_CATALOG`, one JSON document of published specifications and published projects) adds the project discussions of opened projects to `discussion_inbox` and `bell`; the published catalog lists opened projects only, so a removed project's discussions leave and return with it. The project filter matches both owners; ordering, cursor, counts and the Resolved filter are unchanged in meaning. Still one statement per page: the query plan uses a multi-index OR over `conversations_specification` and the schema-15 partial index `conversations_project` (asserted, no `SCAN c`). Notices: `conversations::publish_groups(state, &DiscussionOwner, conversation)`; every publisher (discussion changes, runs incl. questions, follow-ups, proposals, the editing queue) passes the owner, and a project discussion publishes `DiscussionGroupChanged { project_id: Some(project), specification_id: None }` (shape unchanged, meaning documented). Interface: Home and Agent Status rows already fall back to the project label for a null specification title (Vitest added); choosing a project row opens nothing (G2, comment updated). FFI and Swift unaffected (no FFI type changed; no `mac-session.md` section). Tests: `inbox_tests` SCN-269 shape with two project discussions (NeedsInput and Working + unread, SCN-268 with project rows) paging without gaps or duplicates while a listed discussion receives a message between pages, project filter returning both owners, closed project hiding both; query plan with project discussions; `agent::project_run_tests::a_project_question_reaches_the_inbox_and_the_bell_through_an_owner_notice` (fake provider: a question → NeedsInput in the inbox and `bell()`, owner notice; answered → Unread reply, attention 0; SCN-270); `tests/conversations.rs::project_discussions_join_the_inbox_and_follow_their_project` (row presentation, project filter, Resolved, `remove_project` hides and re-adding returns); wire pin of a project inbox row. **Measurement** (design §5.4, Windows host, debug test build, `conversations::inbox::tests::inbox_page_over_five_thousand_discussions --ignored`): 5,001 discussions (4,001 specification over four specifications of two projects, 1,000 project, a run in every fourth): inbox pages 1–3 88.5, 68.0 and 66.7 ms; project filter 40.1 ms; `bell(50)` 70.0 ms. Under the 100 ms threshold, so no maintained table; the first page is close to it in a debug build. Checks (Windows): `core-test-c.ps1 -p peer-spec-core --lib -- conversations:: change_feed wire agent::` 303 passed, 1 failed (`provider_cache::tests::discovery_runs_once_for_consecutive_turns_with_the_turn_integration_switches`: Windows sharing violation copying the fake provider under parallel load; passed alone), 12 ignored; `--lib -- provider_cache::tests::discovery_runs_once conversations::inbox --include-ignored` 8 passed; `--test conversations` 21 passed; `cargo fmt --all -- --check`; host `test -p peer-spec-desktop --lib` 45 passed with regeneration; `test -p peer-spec-ffi --lib` 2 passed; `npm run typecheck`, `npm run lint`, `npx vitest run` (457 tests). Not run: macOS (`./scripts/test-core.sh -p peer-spec-core inbox project_run_tests`), end-to-end (no interface path creates a project discussion).
- Objective (REQ-079.1–079.6, 083.1 for schema 14, 083.2; design §3, §4, §5.1, §5.2; DD-01–DD-05, DD-16–DD-18): a discussion owned by a project can be drafted, posted, commented on, asked about (Ask turns run from the repository root), listed in the inbox and bell, notified, renamed, resolved, read, exported and deleted; Agent mode is refused until T6. Everything is reachable through core and host commands; no interface entry point (G2).
- Owned modules: `conversations.rs` (`DiscussionOwner`, schema 14 part, drafts, posting), `conversations/{drafts,deletion,export,snapshot,summaries}.rs`, `storage.rs` (`upgrade_to_14`, foreign-key handling in `upgrade`), `agent/persistence.rs` (`agent_reservations` rebuild, snapshot owner), `agent/types.rs` (`AgentRun` owner fields, `require_specification`), `agent/repository.rs` (`resolve_project`), `agent/capture.rs` (`ProjectCapture`, project build, admission checks, project prompt), `agent/output.rs` (`schema_for`), `agent/submission.rs` (routing by owner), `agent/skills.rs` (owner-based `skill_context`), `agent/shutdown.rs`, startup run recovery, `references.rs` (owner-based `resolve_reference`), `projects.rs` (`remove_project`), `change_feed.rs` and the T1 inbox/notice code (owner extension), FFI crate, host commands.
- Steps (in this order; run the named tests after the last step only):
  1. **Schema 14** exactly as design §3.2: rebuild `conversations`, `drafts`, `agent_reservations` with nullable `specification_id`, new `project_id`, exactly-one checks, `project_id IS NULL OR scope='global'`, the partial indexes `conversations_project`, `drafts_project`, `agent_reservations_project`; `storage::upgrade` switches `foreign_keys` off around its transaction when a pending step rebuilds, keeps `sqlite_sequence` high-water marks, preserves dependent triggers (choose `legacy_alter_table=ON` for the rename or drop and recreate them; record which in the step's comment), and runs `foreign_key_check` and `quick_check` before commit. `SCHEMA_VERSION` becomes 14.
  2. **Owner types:** `DiscussionOwner` (externally tagged, `Deserialize` with unknown fields refused, `specta`); `Conversation`, `Draft`, `DiscussionSummary`: `specification_id: Option<String>`, `project_id: Option<String>`, `owner()`; `AgentRun`: `specification_id: Option<String>`, `#[serde(default)] project_id: Option<String>`, `owner()` (RecoveryRequired for neither or both), `require_specification()` used by every specification-only path (scheduling, workers, edit publication, refinement). No defaults.
  3. **Drafts and posting:** `start_chat_draft(owner, draft_id)` (a project owner requires a registered, opened project), `list_drafts(owner, after_id)`, `post_submission` creating the conversation with the draft's owner. Reply drafts, rename, resolve, read state, correction, export (project label), deletion audited for specification assumptions.
  4. **Runs:** `RepositoryContext::resolve_project`; `freeze_prepared` owner branch (opened project, `require_trusted_project`, no editing lookup, `automatically_apply_edits=false`, `PrepareWorkerRequest` refused, `RequestEdit` refused with the design §4.2 message); `act()` never enqueues a project run; `Manifest.specification_id: Option` with `serde(default)` and `project: Option<ProjectCapture>`; `build` copies no source for project runs; the project scope prompt; `agent_reservations.project_id`; startup recovery, stop, steering, questions, follow-ups and title generation work for project runs.
  5. **Skills and citations:** `discover_skills(owner)`, `validate_skill_mentions(owner, …)`, `discover_refinement_skills(Option<&DiscussionOwner>)` (design §4.4); `resolve_reference(owner, …)` (design §4.6).
  6. **Project removal:** `remove_project` also refuses while a project run holds a reservation; project discussions hide and reappear with their project.
  7. **Inbox and notices:** extend T1's query to project discussions of opened projects (design §5.1), row presentation `project_id`, `project_label`, `specification_title: Option`; project filter matches both owners; the group notice carries the owner (design §5.2); every attention/group publisher handles a project owner. `bell()` (T3) includes project rows without API change.
  8. **FFI (DD-16):** `AgentRun.specification_id` and `ShutdownRun.specification_id` become `Option<String>`; `Conversation`, `Draft`, `DiscussionSummary`, `ShutdownDraft` convert with `TryFrom` refusing project-owned values (`Unavailable("Project discussions are available in the desktop app.")`); FFI functions keep specification signatures and wrap `DiscussionOwner::Specification`; new notice variants mirrored. Fix only what the Swift sources need to compile (expected: none beyond optional comparison at `ConversationWorkspace.swift:109`); list every Swift edit in the status.
  9. **Host:** `start_chat_draft`, `list_drafts`, `discover_skills`, `validate_skill_mentions`, `discover_refinement_skills`, `resolve_reference` take `owner`; regenerate bindings; adjust the interface's compile errors mechanically (`draft.specification_id` users in `features/composer/`, `features/agent/agentNotifications.ts`, `features/discussions/DiscussionWindow.tsx`, `features/home/WaitingStrip.tsx`) without adding UI.
- Tests:
  - `storage`/`--test baseline_store`: populated schema-13 store upgrades with every row, ordinal, `sqlite_sequence` value and trigger preserved (post a message afterwards: `specifications.last_activity_at` and `conversations.version` advance); an injected failure rolls back to 13 unchanged; `foreign_key_check` clean; a 14 store is refused by a 13 build (SCN-281 for 14).
  - Check constraints refuse a row with both or neither owner and a project row with scope `inline`.
  - With the fake provider (`agent::providers::fake`): posting with a project owner creates a project discussion; an Ask turn's provider cwd is the repository root (Git root above the project; project folder without Git) and its capture holds no source (SCN-265 core part); an untrusted project refuses Ask with `ProjectNotTrusted` before any provider starts (SCN-273); Agent mode is refused with the typed error; a project run never creates an editing job; stop, steer, a question and a follow-up work in a project discussion.
  - Skill discovery for a project lists `repo` and personal skills and a `$` mention validates at send (SCN-272 core part, with the fake discovery used by existing skill tests).
  - Citations: a repository-relative path resolves; `../` outside the repository and symlinks are refused; a path inside a registered specification of the project resolves to `ReferenceTarget::Specification`.
  - Inbox: SCN-269 shape with two project discussions pages without gaps or duplicates while a discussion receives a message between pages; a project run finishing with a question moves its discussion to NeedsInput, publishes the owner-carrying notice and appears in `bell()` (SCN-270, SCN-268 with project rows); the project filter returns both owners of that project; a removed project's discussions disappear and return when it is added again.
  - FFI: conversion tests for the `TryFrom` refusals and optional run specification.
  - Measurement: time of one inbox page over a generated store of 5,000 discussions, recorded in this status (design §5.4).
- Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core storage conversations agent references projects change_feed wire` (narrow further if one module fails), `pwsh scripts/test-core.ps1 -p peer-spec-core --test baseline_store`, `--test conversations`, `--test agent_runs`, `--test project_trust`, `--test references`; `cargo fmt --all -- --check`; `cargo check -p peer-spec-ffi` (host and `aarch64-apple-darwin`); host tests with bindings regeneration; `npm run typecheck`, `npm run lint`, `npx vitest run`. macOS: not run until T9.
- Docs: `docs/features/discussions.md` (project discussions exist in the core, no entry point yet), `docs/features/agent-and-proposals.md` (project runs: cwd, trust, skills, no Agent mode yet).
- Traceability: REQ-079.1–079.6, 077.1–077.5 (project part), 078 (project rows), 083.1 (schema 14), 083.2; SCN-265 (core), 268, 269, 270, 272 (core), 273, 281 (14).
- Depends on: T1 merged (the inbox extension builds on it), T3. Size: XL by scope; split if needed into T4a (steps 1–3, 6, 8 for conversations and drafts, 9 for drafts), T4b (steps 4–5, runs and skills) and T4c (step 7, inbox and notices), each passing its own tests. Start with T4a.

### T5 Project discussions in the interface

- [ ] Implemented
- [ ] Verified on Windows
- Status 2026-10-08: **waits for G2** (D8: no entry point decided). UI shape pending the experience direction.
- Objective: an entry point the user chooses that creates a project discussion; the project discussion thread full width (like specification discussions under D9) with Comment and Ask (Agent hidden until T6); `$` skills of the project; inbox and bell rows that show where a discussion lives and open project discussions where they live (REQ-078.3); copy as Markdown and open in window.
- Owned: `desktop/src/features/discussions/*`, `features/home/*`, `features/composer/*` as the entry point requires; e2e scenario named after the entry point.
- Validation: interface checks; e2e scenario posting a Comment in a project discussion and finding it in the inbox (Ask needs a real provider: manual check, recorded in `evidence/`).
- Traceability: REQ-079.2 (interface), 078.3 (project rows); SCN-265, SCN-272 (interface).
- Depends on: T4, G2. Size: M.

## Increment 3 — Specifications from discussions

### T6 Creation proposals: contract, validation, evidence and decisions

- [ ] Implemented
- [ ] Verified on macOS (FFI compile; T9)
- Objective (REQ-080.1–080.5, 080.9, 083.3; design §6; DD-05–DD-09): an Agent turn in a project discussion may end with a creation proposal that is validated, staged as objects, recorded as immutable evidence, superseded by revisions, previewable against the live project and rejectable; nothing reaches the project folder.
- Owned modules: `storage.rs` (`upgrade_to_15`), new `review/creation.rs` (records, validation, publication, presentation, `PENDING_CREATION_PROPOSAL` SQL fragment), `review.rs` (re-exports and API), `agent/output.rs` (`CreationOutput`, `creation_schema`, receipt digest `agent-creation-result`, commit path), `agent/capture.rs` (`ProjectCapture.pending_creation` and copying its files to `capture/creation/`, creation prompt), `agent/submission.rs` and `capture.rs` (allow `RequestEdit` for project owners), `journal.rs` (register `FolderIntent`/`FolderCreated` names for T7), `creation.rs` (conflict message naming the folder; preview reused), `conversations/summaries.rs` (ReadyForReview includes Pending creation proposals), `change_feed.rs` (`CreationProposalChanged`), FFI (mirror the notice only), host commands.
- Steps:
  1. **Schema 15** exactly as design §6.6 (`creation_proposals` with the one-pending partial unique index; `agent_result_receipts.creation_proposal_id`; `creation_operations.manifest` back-filled from `readme_digest`, then `readme_digest` dropped; `creation_proposal_id`, `specification_id` columns). `creation.rs` reads and writes `manifest` instead of `readme_digest` (a one-entry manifest for Add specification) in this task, so the code stays consistent with the schema; the multi-file journal is T7.
  2. **Contract:** `creation_schema()` and `CreationOutput` per design §6.1; `schema_for(owner, intent)` selects it for project `RequestEdit`; receipt digest and replay reconciliation like `CompletedOutput`.
  3. **Validation and publication** per design §6.2 (all seven checks, typed errors naming the check, no partial answer) and §6.3 (evidence, `creation-proposal-group` digest, `load` verifying digest and `digest_version`); predecessor and supersede per §6.4 in the publication transaction.
  4. **Capture for revisions:** the Pending proposal's ID and files in `capture/creation/<path>`, its ID in the prompt.
  5. **API:** `list_creation_proposals`, `read_creation_proposal` (files with source, Markdown HTML via `reader::render_message`, revision; plan), `preview_creation_proposal(id, folder)`, `reject_creation_proposal(id)`; run receipts carry `creation_proposal_id`; notices per design §6.7.
  6. **Never automatic:** project captures record `automatically_apply_edits=false`; no path from run completion to creation.
- Tests (fake provider):
  - A run returning three files (one staged, two inline, one under `adrs/`) publishes a Pending proposal whose evidence verifies, whose objects hold the exact bytes, and the project folder is unchanged (SCN-274 core part).
  - Each failing check fails the run, publishes nothing and names the check: `../outside.md`, absolute path, duplicate path differing by case, file-and-folder clash, non-text kind, NUL byte, over 2 MiB, over 4 MiB total, no Markdown, root not configured, existing destination, reserved folder name, staged path outside `proposals/`, digest mismatch, missing predecessor while one is Pending (SCN-275).
  - A revision names its predecessor: the old one becomes Superseded in the same transaction and only the revision is Pending (SCN-279); a second Pending without predecessor is refused.
  - Auto-approve on in settings and preferences: the proposal waits; nothing written (SCN-280).
  - The discussion is in ReadyForReview and in `bell()` while Pending; Reject records the decision and removes it.
  - `preview_creation_proposal` with an edited folder re-checks it; a folder created by hand makes the preview fail with a conflict naming it (SCN-278 preview part).
  - Upgrade 14 → 15 with creation rows in every state; back-filled manifest equals the README digest; an interrupted pre-15 README creation classifies as before.
  - Receipt replay of the identical result reconciles; a different result for the same run is refused.
- Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core review::creation agent::output agent::capture creation storage conversations::summaries change_feed wire`, `--test baseline_store`, `--test agent_runs`; `cargo fmt --all -- --check`; `cargo check -p peer-spec-ffi` (host and `aarch64-apple-darwin`); host tests with bindings regeneration; interface typecheck (no UI yet).
- Docs: `docs/features/agent-and-proposals.md` (creation proposals, limits, never automatic).
- Traceability: REQ-080.1–080.5, 080.9, 083.1 (schema 15), 083.3 (Codex); SCN-274 (core), 275, 278 (preview), 279, 280.
- Depends on: T4. Size: L.

### T7 Create specification: multi-file journalled creation, recovery and the move

- [ ] Implemented
- [ ] Verified on macOS (T9)
- Objective (REQ-080.6–080.9, REQ-081; design §7, §8; DD-10–DD-12): Create specification writes the reviewed folder and files as one exclusive, journalled operation, registers the specification and moves the originating discussion into it in one transaction; recovery classifies every crash point; Add specification uses the same path with a one-file manifest.
- Owned modules: `creation.rs` (manifest, origin, steps, observe/classify/discard generalization, `register` with the move), `journal.rs` (`FolderIntent`/`FolderCreated` kinds), `recovery.rs` (blocker text for multi-file creations; actions unchanged), `lib.rs` (`create_specification_from_proposal`, `specification_origin`; `create_specification` builds a one-file manifest), `review/creation.rs` (status Created), `conversations.rs` (owner move helper used by `register`), `agent/capture.rs` (admission refused while a creation of the discussion's proposal is `preparing`), `conversations/deletion.rs` (deletion refused likewise), host commands, FFI only if a mirrored type changes.
- Steps:
  1. `CreationRecord.manifest` and origin (`creation_proposal_id`, conversation from the proposal); reservation checks per design §7.1, including no run reservation in the discussion.
  2. Steps 2–7 of design §7.2: folders inside the stage parents first (`FolderIntent`/`FolderCreated`), one `StageIntent`/`Staged` per file with identity and digest, bytes from the object store, files closed before publish, `Verified` after rereading every staged file, unchanged publish.
  3. Recovery and Discard per design §7.3.
  4. `register`: catalog row, manual title from the record, settle steps, and for an origin the statements of design §8 in the same transaction (exactly-one-row checks, `RecoveryRequired` otherwise), `creation_operations.specification_id`; after commit publish `CatalogChanged`, `CreationProposalChanged` and group notices for both owners (`ConversationChanged` follows from the version trigger).
  5. Guards while `preparing`: run admission in the discussion, Reject, new revisions and discussion deletion refused with `Conflict`.
  6. `create_specification_from_proposal(proposal_id, folder, plan_id) -> SpecificationRow` (the plan must come from `preview_creation_proposal` for that proposal and folder); `specification_origin(specification_id)`.
- Tests:
  - Create from a three-file proposal with `adrs/`: folder and files appear together with exact bytes, the specification is registered with the proposal's title, the proposal is Created, the discussion is a specification discussion of the new specification with the same ID, messages, runs and evidence (capture and proposal digests verify), its drafts moved, and `specifications.last_activity_at` is its latest message time (SCN-276 core part).
  - A later Ask in the moved discussion runs with the specification's cwd and capture (REQ-081.4); a second move is impossible (no API; the update requires a project owner).
  - The destination created by hand before Create: conflict naming the folder, nothing overwritten, proposal still Pending; Create with another folder then succeeds (SCN-278).
  - Create while a run of the discussion holds a reservation: `Conflict`, nothing reserved.
  - Fault points before and after every journal row of that creation, then reopen: stage with two of three files and no `PublishIntent` → abandoned with the stage removed; published but unregistered → registered and moved; fully staged, verified and `PublishIntent` but not renamed → published and registered; an extra user file in the stage → failed with Discard, Discard keeps the user file; other creations in another project proceed and project removal is not fenced by the failed one (SCN-277).
  - Add specification still creates `README.md` with the escaped title, through the same manifest path (existing creation tests unchanged).
- Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core creation recovery journal review::creation conversations`, `--test project_lifecycle`, `--test workbench_flows`, `--test baseline_store`; `cargo fmt --all -- --check`; `cargo check -p peer-spec-ffi`; host tests with bindings regeneration.
- Docs: `docs/features/projects-and-catalog.md` (Create specification from a proposal, recovery), `docs/features/discussions.md` (the discussion moves into the specification).
- Traceability: REQ-080.6–080.9, 081.1, 081.2, 081.4; SCN-276 (core), 277, 278.
- Depends on: T6. Size: L.

### T8 Creation review in the interface

- [ ] Implemented
- [ ] Verified on Windows
- Status 2026-10-08: **waits for G2** (a creation proposal comes from a project discussion, which has no entry point yet). UI shape pending the experience direction (its proposal: proposed files in the reader with a creation bar).
- Objective (REQ-080.5, 081.3): the creation proposal card in the thread; a review showing every proposed file rendered and as source with the destination plan (resolved path, parents to create, conflict); an editable folder field re-previewed by `preview_creation_proposal`; Create specification and Reject; Superseded and Rejected proposals read-only; after Create select the new specification, open `requirements.md` or else its first Markdown file, and show the moved discussion first in its list.
- Owned: `desktop/src/features/review/*` (creation review), `features/discussions/*` (card), `ipc/review.ts`; e2e scenario if the harness can reach a proposal without a provider, otherwise a manual check in `evidence/`.
- Validation: interface checks; SCN-274 and SCN-276 on screen; the project folder is unchanged before Create.
- Traceability: REQ-080.5, 081.3; SCN-274, 276 (interface), 278 (folder edit).
- Depends on: T7, T5, G2. Size: M–L.

## Increment 4 — Compatibility and closure

### T9 macOS compatibility session

- [ ] Verified on macOS
- Objective (REQ-083.2, SCN-282, SCN-281 on macOS): on an Apple Silicon Mac, build the native app from the SPEC-014 core, open a store upgraded by the Tauri app that holds project discussions, a Pending and a Created creation proposal and a moved discussion; the native app lists specification and block discussions as before, opens the moved discussion with its earlier project runs, and shows no error; an older native build refuses the store unmodified.
- Commands: `./scripts/test-core.sh -p peer-spec-core storage conversations creation review::creation`, `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh`, `./scripts/test-native-<area>.sh` for discussions and agent areas (per `docs/features/discussions.md` and `agent-and-proposals.md`). Record results and any Swift fixes in `evidence/macos-compatibility.md`.
- Depends on: T7, G4. Size: S–M (Mac time).

### T10 Documentation and evidence

- [ ] Implemented
- Objective: after T7 (and again after T8), check that `docs/features/discussions.md`, `agent-and-proposals.md` and `projects-and-catalog.md` describe the delivered behavior with their focused validation commands; record per scenario what was verified, how and where in `evidence/scenarios.md`; update this file's traceability.
- Size: S.

## Later

### T11 New files in an existing specification (REQ-082)

- [ ] Implemented
- Status: **not authorized** (G3, Q5 open). Outline in design §11: a `new_file` edit form, absent bases in `Replacement` with a new `digest_version`, installation by stage plus `rename_no_replace` with journal rows, recovery and Revert for installed new files. No earlier task depends on it.
- Traceability: REQ-082.1, 082.2. Size: L.

## Completion checks

- [ ] T1–T4, T6, T7 implemented with their listed Windows checks passing.
- [ ] T2.1, T2.2, T3, T5, T8 verified on screen on Windows.
- [ ] Schema 13 → 15 upgrade test passes, and an upgraded store is refused by an older build.
- [ ] T9 passed in a Mac session.
- [ ] Feature docs updated (T10).

## Traceability

| Requirement | Tasks |
|---|---|
| REQ-076.1, 076.2, 076.6 | T2.1 |
| REQ-076.3, 076.4, 076.5 | Deferred by D8 (core support for project-scoped inbox in T1, T4) |
| REQ-077.1–077.4, 077.6 | T1; project discussions T4 |
| REQ-077.5 | T1 (generalized notice), T4 (owner) |
| REQ-078 | T3; project rows T4, T5 |
| REQ-079.1–079.6 | T4; interface T5 |
| REQ-079.7 | T4 (no sharing surface; nothing exposed to SPEC-009) |
| REQ-080.1–080.5, 080.9 | T6; review T8 |
| REQ-080.6–080.8 | T7 |
| REQ-081.1, 081.2, 081.4 | T7 |
| REQ-081.3 | T8 |
| REQ-082 | T11 (not authorized) |
| REQ-083.1 | T4 (schema 14), T6 (schema 15) |
| REQ-083.2 | T4, T6 (FFI), T9 |
| REQ-083.3 | T6 (Codex); Claude Code in SPEC-010 |
| D9 | T2.2 |

| Scenario | Tasks |
|---|---|
| SCN-265 | T4 (core), T5 (interface; entry point per G2) |
| SCN-266 | T2.1 |
| SCN-267 | Deferred by D8 (start composer) |
| SCN-268 | T1, T4 |
| SCN-269 | T1, T4 |
| SCN-270 | T3, T4 |
| SCN-271 | T3 |
| SCN-272 | T4 (core), T5 |
| SCN-273 | T4 |
| SCN-274 | T6 (core), T8 |
| SCN-275 | T6 |
| SCN-276 | T7 (core), T8 |
| SCN-277 | T7 |
| SCN-278 | T6 (preview), T7, T8 |
| SCN-279 | T6 |
| SCN-280 | T6 |
| SCN-281 | T4, T6, T9 |
| SCN-282 | T9 |
