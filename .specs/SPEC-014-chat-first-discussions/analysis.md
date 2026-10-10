# Analysis — SPEC-014 Chat-first discussions and specification drafting

Status: 2026-10-08. Code was read on branch `feature/SPEC-004-tauri-desktop` (with a merge in progress); nothing was run. Paths are relative to `crates/peer-spec-core/src/` unless they start with `desktop/` or `crates/`. Line numbers are approximate where marked `~`. The product research is in [discussions-direction.md](../../desktop/design/discussions-direction.md); this file records what the code does now, after SPEC-008 T3.1, and what each requirement must change.

## 1. What exists after SPEC-008 T3.1

### Discussions and lists

- `conversations.specification_id` is `NOT NULL`, `scope` is checked to `global`/`inline` (`conversations.rs:25`); drafts likewise (`:46`). Read state is `conversations.read_message_version`; there is no separate read table (`conversations.rs:725`).
- `start_chat_draft` requires a registered specification (`conversations.rs:235`); `post_submission` creates the conversation from the draft's specification (`:560`, insert `:601`).
- `DiscussionSummary` already has `last_activity_at`, `preview` (author and up to 120 characters) and `attention` (`conversations/summaries.rs:185-208`). `DiscussionListScope` has `Global`, `Inline`, `All` (`conversations.rs:116`). `DiscussionFilter` has All, NeedsAttention, Open, Unread, Unattached, Resolved (`summaries.rs:45`).
- Attention is derived on every read, never stored, in the priority Question, Review, RunFailed, QueuePaused (`summaries.rs:66`, SQL `:103-125`). There is no derived "working" state (active run or queued request) on the summary.
- `discussion_summaries(specification_id, scope, filter, sort, cursor)` and its `batch()` are single-specification (`summaries.rs:311`, `:373`); page size 50 with an opaque keyset cursor (`:35`, `:237-277`). **There is no cross-specification query**; the only cross-specification activity data is `specifications.last_activity_at` (`storage.rs:581`), maintained by baseline triggers joined through `conversations.specification_id` (`storage.rs:87-95`).
- The change feed is in memory (last 1024 notices, `change_feed.rs:57`). `DiscussionAttentionChanged { specification_id }` (`:137`) is per specification; `publish_attention` only publishes per specification (`summaries.rs:439`).

### Tauri interface

- Home (`desktop/src/features/home/HomeView.tsx`) shows "Start a discussion", an "In" specification chip and the composer, plus New specification…; posting creates a specification discussion and opens it (`desktop/src/app/App.tsx:175-180`). The chip defaults to the specification last viewed in the window. Not built: a cross-specification list and reopening the last specification on launch (`HomeView.tsx:14-18`, `desktop/DESIGN.md` item 62).
- The Discussions pane sits beside the reader (default 640 px, 480-960) with a list column (260 px) and a thread (`App.tsx:305-313`, `DiscussionsPanel.tsx`). In narrow windows the sidebar gives way (`desktop/src/app/discussionsRoom.ts`). Rows show kind icon, time, location, preview and an attention badge (`DiscussionRow.tsx`, `discussionModel.ts:196-219`). Selecting a located block row opens its block's card (`selectAtPassage`).
- The bell (`desktop/src/features/agent/NotificationInbox.tsx`) lists agent completions of the current session only.
- Swift mirrors the new summary fields by hand but lacks `NeedsAttention` and does not expose `All` (`crates/peer-spec-ffi/src/domain_rules.rs:~30-45`, `:236-254`).

### Agent context

- `RepositoryContext` resolves the root (Git root, else project folder, else specification folder) and sets the working directory to the canonical specification folder (`agent/repository.rs:8`, `:49`); the Codex thread uses it as cwd (`agent/providers/codex/thread.rs:199`).
- `discover_skills(spec_id)` goes through `skill_context`, which requires an active, trusted specification (`agent/skills.rs:108`, `:168-213`; `projects.rs:441`). `discover_refinement_skills(None, …)` already discovers personal skills without a specification (`agent/skills.rs:68-102`): the only spec-less precedent.
- The capture manifest carries `specification_id` and copies the whole specification folder into the run (`agent/capture.rs:~35-90`, `build()` `:684`); `freeze_prepared` loads the specification (`:524`).
- Skill mentions are Codex-shaped (`[$name](<path#peer-skill=digest>)`, `skill_mentions.rs:89`), and discovery calls `providers::codex::skills::discover_at` directly (`agent/skills.rs:226-240`), outside the `ProviderKind` seam (`agent/providers.rs:30`).

### Proposals and source changes

- The output contract allows edits of existing files only: each edit has `relative_path`, `expected_revision` and one of `staged_file`, `replacements`, `after_source` (`agent/output.rs:76`, structs with `deny_unknown_fields` `:17-62`). The prompt says "Only existing captured Markdown/configuration text files are supported" (`agent/capture.rs:908`).
- `prepare_publication` rejects any path outside the captured inventory: "New, renamed or deleted files require a scope-preview workflow that is not yet available." (`review.rs:492`). `ProposedEdit` and `Replacement` have no representation for an absent base (`review/types.rs:5`).
- `proposals.specification_id` is `NOT NULL` (`review/persistence.rs:11`); `group_digest` covers the specification and root identity (`review.rs:~660`).
- `source_changes::apply` requires every target to exist and replaces in place under a specification reservation (`review/source_changes.rs:95`, `:~125`, `:164`). Source history is the `source_operations.journal` plus append-only `operation_steps`.
- Auto-approve is frozen at admission (`agent/capture.rs:547`) and applied in `output::commit` (`agent/output.rs:289-440`).

### Specification creation

- `preview_creation` / `create_specification` (`lib.rs:344`, `:363`) call `creation::preview` (`creation.rs:41`: root must be configured, folder depth 1, no reserved names, existing destination is a conflict) and `creation::create` (`creation.rs:202`).
- `create` reserves in one writer transaction (`creation_operations` row and a `Reserved` step, `:233-262`), then journals parent creation, a staging folder `<root>/.peer-spec-create-<opid>`, **one `README.md`** (`:35`, `:~395`), publish by `rename_no_replace` (`:~365`) and registration (`:~448`).
- Recovery treats any stage content other than the README as "contains files the creation did not write" and offers Discard (`creation.rs:~500-640`; blockers `recovery.rs:224`, discard `:298`).
- Discovery registers a folder under a root that contains at least one Markdown file (`catalog.rs:~240-330`), so a created folder without `README.md` is still discovered.

### Storage

- `SCHEMA_VERSION` is 13: baseline 11 plus `upgrade_to_12` and `upgrade_to_13`, all pending steps in one immediate transaction (`storage.rs:30-37`, `:256`). A newer store is refused (`:134`).
- `specification_id` is also denormalized in `agent_reservations` (`NOT NULL`, `agent/persistence.rs:27`), `source_operations`, `source_reservations`, `editing_*`, and inside the run snapshot, capture and proposal evidence JSON, some of it digest-bound.

## 2. Gap per requirement

| REQ | Gap | Owner |
|---|---|---|
| 076.2 | No saved "last specification per window" preference. | Tauri host settings |
| 076.3-4 | Drafts and posting require a specification. Start drafts are window-lifetime only in Home today. | `conversations.rs`, Home |
| 077.1 | No cross-specification query; cursor encodes one specification. | `conversations/summaries.rs` |
| 077.2 | No derived "working" state; group placement is new. | `summaries.rs`, `agent/scheduling/presentation.rs`, `agent/follow_ups.rs` |
| 077.5 | Attention notice carries a specification id; project discussions have none. | `change_feed.rs` |
| 078 | Bell is session-only and completion-based. | `desktop/src/features/agent` |
| 079.1 | `specification_id NOT NULL` and the scope check. | schema 14 upgrade |
| 079.3-5 | Run cwd, capture manifest, reservations and skill discovery assume a specification. | `agent/repository.rs`, `agent/capture.rs`, `agent/skills.rs`, `agent/persistence.rs` |
| 079.6 | Project removal must cover project discussions. | `projects.rs`, `conversations/deletion.rs` |
| 080.1-2 | Output contract and publication accept existing files only. | `agent/output.rs`, `review.rs`, `review/types.rs` |
| 080.5 | Review has no absent-base presentation or destination plan for proposals. | review presentation, Tauri review UI |
| 080.6-7 | Creation stages and recovers exactly one README. | `creation.rs`, `journal.rs`, `recovery.rs` |
| 080.8 | Source history starts at the first replacement; no creation baseline. | `review/source_changes.rs`, `source_operations` |
| 081 | No transition of `specification_id` from absent to a value; denormalized copies in runs and proposals. | schema, `conversations.rs`, `review/persistence.rs` |
| 082 | `source_changes::apply` replaces existing files only. | `review/source_changes.rs` |
| 083.2 | FFI records mirrored by hand; Swift lists per specification. | `crates/peer-spec-ffi` |

## 3. Contract surfaces that change

- **Database schema** (schema 14): nullable or project-scoped discussion ownership, a `project` kind or nullable specification on drafts, proposals and reservations, and whatever records creation proposals and their acceptance. Older builds cannot open it (REQ-083.1).
- **Provider output contract**: a creation form in `output::schema()`, new prompt text at `capture.rs:908`, and the receipt digest encoding.
- **Proposal evidence and digests**: a creation proposal's group digest must cover project, root and destination instead of a specification (`review.rs:~660`; SPEC-007 REQ-049.5 versioned encoding).
- **Creation journal and recovery**: step kinds and classification for several files.
- **Change feed**: notices for project discussions and inbox groups.
- **Tauri commands and generated bindings** (`desktop/src/generated/bindings.ts`, `COMMANDS` and capabilities), **wire shape pins** (`wire/tests.rs`) and **Swift FFI** records.
- **Renderer protocol**: message HTML resolves references per specification (`references.rs:174`, `:222`; `renderer_protocol.rs:23`). Whether project discussions need a protocol change is unconfirmed; first design question for REQ-079.2.

## 4. Design questions for the design phase

1. Discussion ownership: nullable `specification_id` plus `project_id`, or a third scope `project`. Either way drafts, reservations and proposals follow.
2. Moving into the created specification (REQ-081) without rewriting digest-bound evidence: evidence of earlier runs and the creation proposal records the project; only live ownership columns change, once, in the registration transaction.
3. Capture for project runs (REQ-079.5): which inventory is frozen (configured roots' listing, cited files) so proposals stay verifiable without copying the repository.
4. Creation proposal staging: reuse `proposals/<…>` staged files per file; limits per file and per proposal.
5. Multi-file creation journal: one `Staged` step per file or a manifest digest; recovery must keep accepting a fully staged, journalled publish (REQ-080.7).
6. Inbox query performance: one indexed query over `conversations` with derived state subqueries, or a maintained summary table; SCN-269 sets the bar.
7. Whether skill discovery moves behind the provider seam now (SPEC-010 needs it).

## 5. Risks

- **Schema and contracts.** Project scope touches the most central table and several digest-bound records; mistakes break old evidence. Mitigation: transactional upgrade with data-preservation tests (SCN-281) and no rewrite of evidence.
- **Review burden.** Generated specifications are long; all-or-nothing review may push users to reject whole drafts. Mitigation: reviewing in the real reader with quoting into the thread (mockups, review option C); per-file acceptance stays a later refinement.
- **Source authority.** Multi-file creation widens recovery classification that expects one README today (REQ-080.7, SCN-277).
- **Two apps.** The Swift app must open the upgraded store and ignore project discussions until it adopts them (REQ-083.2, SCN-282).
- **Ceremony.** A chat-first Home may push every idea toward a specification; P1 keeps plain project discussions first-class.
- **Unverified base.** SPEC-008 T3.1 (Home, one list, attention) is implemented but not verified on screen; SPEC-014 builds on it.

## 6. UI options

The [mockups](mockups/index.html) compare three options for each surface and mark a recommendation: Home, specification discussions, reviewing a new specification and navigation with the bell. They reuse the app's tokens, components and Phosphor icons; glyphs not vendored yet (House, Tray, FilePlus, FolderDashed, ArrowLeft) are stand-ins in `mockups/assets/extra-icons.js`.
