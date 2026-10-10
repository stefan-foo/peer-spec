# Design — SPEC-014 Chat-first discussions and specification drafting

Status: **Proposed 2026-10-08, not reviewed by the user.** Implementation proceeds on it under D7 (the user authorized work on the proposed defaults P1–P4 while unavailable); every decision below stays revisable when the user reviews. Inputs: [requirements](requirements.md) (D1–D7, P1–P4), [analysis](analysis.md), [discussions direction](../../desktop/design/discussions-direction.md), [experience direction](../../desktop/design/experience-direction-2026-10-08.md) (in progress, not decided), [SPEC-007](../SPEC-007-core-foundations/design.md) and [SPEC-008](../SPEC-008-tauri-desktop/design.md) (both frozen background), the project [engineering rules](../../AGENTS.md). Architecture decision: [ADR-001](adrs/ADR-001-discussion-owner-and-creation-proposals.md). Work is planned in the [tasks](tasks.md).

Code facts were re-read on `feature/SPEC-004-tauri-desktop` at `214de31` (plus the uncommitted `waiting_discussions` work of the Home worker). Paths are relative to `crates/peer-spec-core/src/` unless they start with `crates/`, `desktop/` or `macOS/`.

**User decisions of 2026-10-08 after D7 (recorded as D8 and D9 in the requirements by the coordinator):** (D8) Home has no destination pop-ups and no start composer for now: Home is the "Waiting for you" strip, New specification…, the Home row with its count and reopening the last specification per window (REQ-076.2). A specification discussion is started only inside a selected specification. REQ-076.3 and 076.4 are deferred, and project discussions have **no interface entry point yet**: their core design below stands, they are ordered after the inbox and the durable bell, and their entry point waits for a user decision (gate G2 in the tasks). (D9) Specification discussions take the whole content area when shown: a full-width discussions view (list and thread) replacing the reader, not a pane beside the reader and not a margin.

**UI shape pending the experience direction.** Sections marked so describe only what the interface must be able to do. The core contracts (§3–§8) do not depend on any layout choice.

## 0. Decisions

| ID | Decision | Section |
|---|---|---|
| DD-01 | A discussion has exactly one **owner**: a specification or a project. The store keeps two nullable columns (`specification_id`, `project_id`) with a check that exactly one is set; the core's rules use a `DiscussionOwner` enum. A project discussion is stored with scope `global` and never has an anchor. The kind (project, specification, block) is derived: owner Project → project discussion; owner Specification with scope Global or Inline → specification or block discussion. `DiscussionScope` keeps its two values. | §3.1 |
| DD-02 | Schema 14 (task T4) rebuilds `conversations`, `drafts` and `agent_reservations` with nullable owner columns, following SQLite's table-rebuild procedure inside the existing single upgrade transaction. Schema 15 (task T6) adds the creation-proposal records. A release store at 13 upgrades through 14 and 15 in **one** immediate transaction (`storage::upgrade` runs all pending steps before `user_version` is set), which is how REQ-083.1 is met. | §3.2, §6.6 |
| DD-03 | Evidence is never rewritten. Run snapshots, captures, proposals and creation proposals keep the owner they were made under. Only the live ownership columns (`conversations`, the discussion's `drafts`) change, once, when a discussion moves (§8). | §3.4, §8 |
| DD-04 | Project runs start in the repository root (Git root above the project folder, else the project folder) with that as working directory, under the unchanged containment policy, and require a trusted, open project. The capture copies no source: it freezes the project, its identity, its configured roots and the discussion. | §4 |
| DD-05 | Agent mode in a project discussion keeps the action intent `RequestEdit`; the owner selects the output contract. Specification runs keep today's contract byte for byte; project `RequestEdit` runs use the **creation** form. `AgentActionIntent` gains no variant (no FFI or Swift change). Until T6 lands, Agent mode in a project discussion is refused with a typed error. | §4.5, §6.1 |
| DD-06 | Creation proposals live in their own table `creation_proposals`, not in `proposals`. Edit proposals keep `specification_id NOT NULL`, their digest encoding and every reader of them; creation proposals have their own digest domain (`creation-proposal-group`, `digest-v2`), their own status set (Pending, Created, Rejected, Superseded) and are applied through the creation journal, never through `source_operations`. | §6 |
| DD-07 | A discussion holds at most one Pending creation proposal (partial unique index). A new creation proposal in a discussion that has one must name it as predecessor; publication marks the predecessor Superseded in the same transaction. Only Pending proposals can be created or rejected. | §6.4 |
| DD-08 | A creation proposal carries a single-line title. Create specification sets it as the manual title, exactly as Add specification does today; the user may change the folder name in review, not the title (REQ-080.5). | §6.1, §7 |
| DD-09 | Creation proposals are never applied automatically (P3): the capture of a project run records `automatically_apply_edits = false` regardless of preferences, and no code path calls creation from run completion. | §6.5 |
| DD-10 | One creation path. `creation::create` takes a **manifest** of files (path, object digest); Add specification passes a one-file manifest (`README.md`), Create specification passes the proposal's files. The `creation_operations.readme_digest` column becomes a `manifest` column in schema 15, back-filled for existing rows. | §7.1 |
| DD-11 | Multi-file staging journals one `StageIntent`/`Staged` pair per file and a new `FolderIntent`/`FolderCreated` pair per subfolder inside the stage, then `Verified` for the complete stage, then the unchanged publish and settle steps. Recovery finishes only a stage that is complete, verified and has `PublishIntent`; abandons a stage that holds only its own journaled entries; offers Discard for anything else. | §7.2, §7.3 |
| DD-12 | The discussion moves into the created specification inside `creation::register`'s transaction: catalog row, manual title, settle steps, proposal → Created, conversation and its drafts → owner Specification. While a creation of a proposal is `preparing`, runs in its discussion, Reject, new revisions and deletion of the discussion are refused, so recovery can always complete the move. Create specification is refused while the discussion has an active run. | §8 |
| DD-13 | The inbox (T1) is one indexed query over `conversations` with the existing derived subqueries; there is no maintained summary table. Project discussions join it through `projects` (T4). The "Ready for review" rule gains Pending creation proposals, owned by the creation-proposal module. | §5 |
| DD-14 | The bell is a core read of the same state (P4): Needs input and Ready for review, then open discussions with an unread agent reply (unread and the newest message is an agent's). A bulk `mark_discussions_read` with observed versions implements Mark replies read. No notification table. | §5.3 |
| DD-15 | Change notices identify the owner: the generalized group notice of T1 carries a `DiscussionOwner`; creation-proposal changes get `ChangeKind::CreationProposalChanged`. The FFI mirrors new notice variants and the Swift app ignores them (as it does `FollowUpsChanged`). | §5.2, §6.7 |
| DD-16 | FFI compatibility (REQ-083.2): records the Swift app can receive for project-owned data after a move become optional (`AgentRun.specification_id`, `ShutdownRun.specification_id`); records Swift only obtains through specification-scoped calls keep `specification_id: String` and convert with `TryFrom`, refusing a project-owned value with a typed failure. Swift source changes are limited to compile fixes and are verified in a Mac session. | §9.3 |
| DD-17 | Message citations in project discussions resolve against the repository root; a cited file inside a registered specification of the same project resolves to that specification. The renderer protocol does not change (citations carry only path and line). | §4.6 |
| DD-18 | Skill discovery for a project uses the repository root as discovery working directory (project and personal skills). It stays a direct Codex call; moving discovery behind the provider seam belongs to SPEC-010. | §4.4 |
| DD-19 | Interface state stays in the interface: the last specification per window (REQ-076.2) is kept with the window state under the data directory (SPEC-008 D25). When a start composer returns (REQ-076.4, deferred by D8), its draft identity per destination is kept the same way; the draft text is a durable core draft once it has content, so a lost mapping never loses text. | §10 |
| DD-20 | REQ-082 (new files in an existing specification) is a later, separately authorized increment (T11, Q5 open). Its outline is in §11; nothing in T3–T8 depends on it. | §11 |
| DD-21 | Order (D8): the durable bell for specification discussions (T3) follows the inbox (T1) directly; project discussions (T4 core) come after it. Every project-discussion core increment is testable through core and host tests without an interface entry point; interface tasks for project discussions and creation review (T5, T8) wait for the user's entry-point decision (gate G2). | tasks |

Rejected alternatives (one line each):

- A third scope value `project` in `DiscussionScope`: changes an enum both bindings switch on exhaustively (Swift has ten such switches) for no information the owner columns do not already carry.
- A hidden placeholder specification per project to hold project discussions: hides missing data behind a fake record; runs would capture a folder that does not exist.
- A separate `project_conversations` table: duplicates messages, drafts, read state, deletion and every list rule.
- Creation proposals in `proposals` with a nullable specification: rebuilds the table, changes `ProposalSummary.specification_id` for every edit-proposal consumer in both apps, and mixes two application paths behind one status set.
- Flattened untagged `owner` enum on the DTOs: no precedent for `serde(flatten)` with specta in this repository and every TypeScript consumer would need narrowing anyway; the two-column DTO mirrors the store.
- A maintained inbox summary table updated by triggers: duplicates derived state (attention is "never stored", `summaries.rs`) for a size the query handles (§5.4).
- Editing an already shipped upgrade step to add creation tables later: stores already at 14 would never receive them.

## 1. Overview

```mermaid
flowchart LR
  H[Entry point: pending user decision, D8] -- post with project only --> PD[Project discussion]
  PD -- Comment / Ask --> R1[Run from repository root]
  PD -- Agent --> R2[Run with creation contract]
  R2 --> CP[(creation_proposals: Pending)]
  CP -- Reject --> RJ[Rejected]
  CP -- revision --> SUP[Superseded + new Pending]
  CP -- Create specification --> J[Creation journal: reserve, stage N files, verify, publish]
  J --> REG[Register transaction: catalog row, proposal Created, discussion owner -> specification]
  REG --> SD[Specification discussion, later turns in the specification]
  IN[Inbox query + groups] --- PD
  IN --- SD
  IN --> B[Bell / Home strip]
```

Increments, in order (tasks.md): T1 inbox groups (in progress), T2.1 Home (in progress), T2.2 the full-width specification discussions view, T3 durable bell, T4 project discussions core (schema 14, posting, Comment and Ask from the repository root, inbox extension), T5 project discussions in the interface (waits for G2), T6 creation proposals, T7 Create specification and the move, T8 creation review in the interface (waits for G2), T9 macOS compatibility session, T10 documentation and evidence; T11 (REQ-082) later.

## 2. What stays unchanged

- Edit proposals, `source_operations`, `source_reservations`, editing queues (`editing_*`), Activity and every specification-scoped command keep their schema, contracts and behavior. Project runs never enter an editing queue (REQ-080.9, SPEC-002).
- The containment policy, provider seam (`ProviderKind`), run lifecycle (questions, steering, stop, follow-ups, title generation) are reused per run; they key on the run and the discussion, not on a specification, except where §4 says.
- The renderer protocol and `renderer/protocol.json` do not change (§4.6).
- `specifications.last_activity_at` keeps its triggers; for a project discussion they update nothing (`WHERE id=NULL`), which is correct.

## 3. Discussion ownership (REQ-079.1, 079.2, 079.6, 083.1)

### 3.1 Model

```rust
/// Who a discussion (and its drafts and runs) belongs to. Exactly one.
pub enum DiscussionOwner {
    Specification { specification_id: String },
    Project { project_id: String },
}
```

- `conversations.rs` owns the type; `serde` derives (externally tagged), `specta` derive under the feature, `Deserialize` with unknown fields refused (it is a command input).
- `Conversation`, `Draft`, `DiscussionSummary` (and the inbox row of T1): `specification_id: Option<String>` and a new `project_id: Option<String>`, mirroring the store; each gets `fn owner(&self) -> DiscussionOwner`, total because rows come from the checked store. On the wire both fields are always present (`null` for none), per `crate::wire`.
- `AgentRun` (persisted as `agent_runs.snapshot` JSON): `specification_id: Option<String>` and `#[serde(default)] project_id: Option<String>`. Every existing snapshot deserializes unchanged; `AgentRun::owner()` returns `RecoveryRequired` for a snapshot with neither or both, which no build writes. Specification-only code paths (scheduling, edit publication, workers) call a `require_specification()` that refuses a project run with `Conflict("This action needs a specification discussion.")`, never a default.
- `project_id` means "owned by this project" and is set only for project discussions. Where a row lives (the project of a specification discussion, the specification title) is inbox presentation (§5), not ownership.

### 3.2 Schema 14 (task T4)

Upgrade `upgrade_to_14` in `storage.rs` delegating to `conversations::upgrade_to_14` and `agent::upgrade_to_14`:

```sql
-- conversations: same columns and defaults as today, plus project_id; specification_id nullable.
specification_id TEXT REFERENCES specifications(id),
project_id TEXT REFERENCES projects(id),
...
CHECK((specification_id IS NULL) <> (project_id IS NULL)),
CHECK(project_id IS NULL OR scope='global')
-- indexes: conversations_specification (unchanged), new
CREATE INDEX conversations_project ON conversations(project_id,ordinal) WHERE project_id IS NOT NULL;

-- drafts: the same two owner columns and checks; drafts_specification, drafts_conversation kept, new
CREATE INDEX drafts_project ON drafts(project_id) WHERE project_id IS NOT NULL;

-- agent_reservations: specification_id nullable, project_id added, exactly-one check;
-- agent_personal_reservation and agent_reservations_specification kept, new agent_reservations_project.
```

Rebuild procedure (SQLite "making other kinds of table schema changes"), because a `NOT NULL` cannot be dropped in place:

1. `foreign_keys` cannot change inside a transaction, so `storage::upgrade` sets `PRAGMA foreign_keys=OFF` before it opens its transaction whenever a pending step rebuilds a table (schema 14), and restores `ON` after commit or rollback. `Store::open` sets `foreign_keys=ON` before calling `upgrade` today; the order stays, `upgrade` owns the temporary switch.
2. Per table: create `<table>_v14`, `INSERT … SELECT` every row (owner columns copied; `project_id` NULL), `DROP TABLE <table>`, `ALTER TABLE <table>_v14 RENAME TO <table>`, recreate the table's own indexes and triggers (`conversation_version`). Triggers on other tables whose bodies name `conversations` (`specification_message_activity`, `specification_resolution_activity`, follow-up, question and steering triggers) must survive: the rename runs with `PRAGMA legacy_alter_table=ON` for the duration of the step (restored after), or those triggers are dropped and recreated from their existing definitions; the upgrade test (below) decides which, and the step's comment records it.
3. `conversations` and `drafts` keep their `AUTOINCREMENT` high-water marks: copy `sqlite_sequence.seq` for the table to the rebuilt one, so deleted ordinals are never reused.
4. Before commit: `PRAGMA foreign_key_check` must return no row and `PRAGMA quick_check` must return `ok`; otherwise the step returns `RecoveryRequired` and the whole upgrade rolls back, leaving schema 13 unmodified.

Tests (`storage` and `baseline_store` integration test): a populated schema-13 store (specification and block discussions, drafts with and without a conversation, messages and versions, resolution events, runs with reservations, follow-ups, questions, steering, proposals, deletions) upgrades with every row, ordinal and `sqlite_sequence` value preserved and every trigger still firing (post a message, check `specifications.last_activity_at` and `conversations.version`); an injected failure in the step leaves `user_version=13` and the data unchanged; a store at 14 opened by a build with `SCHEMA_VERSION=13` is refused as newer (SCN-281).

### 3.3 Operations on project discussions (REQ-079.2)

| Operation | Change |
|---|---|
| `start_chat_draft(owner, draft_id)` | Takes `&DiscussionOwner`. A project owner requires a registered, open project; scope is Global. Same transient-then-durable rules as today. |
| `list_drafts(owner, after_id)` | Takes the owner. |
| `post_submission` | Creates the conversation from the draft's owner columns. |
| Reply drafts, rename, resolve/reopen, read state, correct message, copy as Markdown, delete (preview and delete) | Keyed by conversation; audit each for specification assumptions (export names the project label for a project discussion). `resolve_discussions(specification_id, …)` (bulk) stays specification-only. |
| `discussion_summaries(specification_id, …)` | Unchanged, specification-only; project discussions are listed by the inbox (§5). |
| `remove_project` | Also refuses while a run of a project discussion holds a reservation (`agent_reservations.project_id`), and hides project discussions with the project (records kept; re-adding the same folder reopens them, as for specification discussions). |
| Startup recovery of runs | Handles project runs (owner from the snapshot); a failure is a `RecoveryScope::Discussion` blocker, as today. |

### 3.4 What is not rewritten

Captures (`agent_captures.manifest`, digest over the stored text), admissions, run snapshots, proposals and creation proposals keep their stored JSON and digests. New fields are additive with `serde(default)`; old JSON round-trips because verification compares digests of stored text, never of re-serialized values.

## 4. Agent context for project discussions (REQ-079.3–079.5, 083.3)

### 4.1 Repository context

`RepositoryContext::resolve_project(project_path, project_identity)` (new, `agent/repository.rs`): opens the project root by identity, walks its ancestors for `.git` exactly like `resolve` (same refusal for an irregular `.git` entry), uses the Git root or else the project folder as `root`, and sets `working_directory = root`. `verify()` is unchanged (equal paths satisfy `starts_with`). The Codex thread uses `working_directory` as cwd (`agent/providers/codex/thread.rs`), so no provider change.

### 4.2 Admission checks

`freeze_prepared` (`agent/capture.rs`) branches on the conversation owner:

- Project: `projects.opened=1` (same Conflict text as a closed project), `projects::require_trusted_project` (same `ProjectNotTrusted` guidance, SCN-273), no `editing_specs` lookup, `automatically_apply_edits=false` (DD-09), `PrepareWorkerRequest` refused (`InvalidInput`, worker requests belong to editing queues), `RequestEdit` refused until T6 with `InvalidInput("Agent mode in project discussions creates specifications; it is not available yet.")` and from T6 on routed to a personal run (never `enqueue_queued`).
- A run in a discussion whose creation proposal has a `preparing` creation is refused (`Conflict`, DD-12).
- Specification: unchanged.

`agent_reservations` rows of project runs carry `project_id`.

### 4.3 Capture (REQ-079.5)

`Manifest` gains `#[serde(default)] project: Option<ProjectCapture>` and `specification_id` becomes `Option<String>` with `serde(default)` (old manifests have a string):

```rust
struct ProjectCapture {
    project_id: String,
    project_identity: String,
    /// Configured specification roots at admission (project-relative), in configuration order.
    roots: Vec<String>,
    /// The discussion's Pending creation proposal, if any (T6): ID and its files copied to
    /// capture/creation/<path> so the agent can revise them.
    pending_creation: Option<CapturedCreation>,
}
```

- `build` for a project run copies no source inventory (`sources` empty); it writes `turn-context.json`, creates `scratch/`, and (T6) copies the pending creation proposal's files from the object store. The 200 MiB source limit does not apply; the copied proposal is bounded by the proposal limits (§6.2).
- The captured roots and project identity are what publication checks a destination against (§6.2), together with a live preview. The files the agent cites resolve against the live repository (§4.6); the capture does not freeze repository bytes, exactly as for specification runs (`RepositoryContext` "repository bytes are not captured").

### 4.4 Skills (REQ-079.4)

`skill_context` takes `&DiscussionOwner`. For a project: trusted check, `RepositoryContext::resolve_project`, project label as catalog name, discovery at the repository root, so Codex reports `repo` skills of that repository and personal skills; `skill_read_roots` from the repository root. `discover_skills`, `validate_skill_mentions` and `discover_refinement_skills` take the owner (`discover_refinement_skills(None, …)` keeps its global behavior). Mentions are validated and pinned at send as today (`skill_mentions.rs` unchanged).

### 4.5 Prompt and output contract selection

- `Capture::additional_context`: project runs get a project scope sentence ("This discussion belongs to the project <label>; no specification exists yet. The repository is read-only; source paths are repository-relative.") instead of the specification and inline-source parts.
- Output schema per turn (`output::schema_for(owner, intent)`): Specification → today's `schema()`. Project + `Answer` → today's schema; a non-null `proposal` fails the run as it does for Answer today. Project + `RequestEdit` → `creation_schema()` (§6.1).

### 4.6 Citations (REQ-079.2, DD-17)

`resolve_reference(owner, reference, cancellation)`: the specification branch is today's code; the project branch resolves relative paths against the repository root only (no specification base, no bare-filename inventory search), with the same escape, symlink, excluded-directory, size and reveal-only rules, then maps a target inside a registered specification of the same project to `ReferenceTarget::Specification`. The FFI keeps its specification signature and wraps `DiscussionOwner::Specification`. Citation HTML carries only path and line (`renderer_protocol.rs` `CITATION_*`), so the protocol does not change.

## 5. Inbox, notices and bell (REQ-077, REQ-078)

### 5.1 Inbox (T1 in progress; T4 extends it)

T1 (Codex, `codex/inbox-groups`) delivers, for specification and block discussions: a derived `DiscussionGroup` (NeedsInput, ReadyForReview, Working, Unread, Recent) on `DiscussionSummary`, a cross-specification keyset-paged inbox query replacing `Workbench::waiting_discussions`, per-group counts and a generalized group-change notice. This design does not change T1's shape; T4 extends it:

- Rows: `conversations c LEFT JOIN specifications s ON s.id=c.specification_id JOIN projects p ON p.id=COALESCE(c.project_id,s.project_id)` for project-owned and project specifications, plus the existing path for standalone specifications (no project). Visibility: specification discussions of the published catalog (T1's rule) and project discussions of published (opened) projects.
- Row presentation adds where the row lives: `project_id`, `project_label`, `specification_title: Option<String>` (the inbox row wrapper T1 defines; `WaitingDiscussion` today carries `specification_title`).
- Project filter (REQ-076.5): `c.project_id=?1 OR s.project_id=?1`.
- Groups for project discussions use the same rule; QueuePaused never applies (no queue). "Ready for review" gains `EXISTS(SELECT 1 FROM creation_proposals cp WHERE cp.conversation_id=c.id AND cp.status='Pending')` (T6 adds it; the SQL fragment is a constant of the creation-proposal module, like `CURRENT_OUTSTANDING_PROPOSAL` of `review::presentation`).
- Unposted drafts first in Recent (REQ-077.3) include project drafts.
- Listing reads no source file (REQ-077.6): the Unattached state is never computed by the inbox.

### 5.2 Notices (REQ-077.5)

T1's generalized notice must identify where the change happened; T4 makes it carry `owner: DiscussionOwner` (or, if T1 already keys it by conversation, adds the owner beside it), and every publisher of attention or group changes (`publish_attention` and its callers in runs, questions, proposals, follow-ups, queue) computes groups by owner. The deduplication map in `ChangeFeed` stays per conversation. The FFI mirrors the variant; Swift keeps reacting to the specification case only.

### 5.3 Bell (REQ-078, DD-14; task T3, before project discussions)

- `DiscussionSummary.has_unread_agent_reply: bool`: unread and the newest message's actor is not `local-human` (derived in the same projection as `preview_author`).
- `Workbench::bell(limit) -> BellPage { items, attention_count }`: inbox rows in NeedsInput and ReadyForReview (group order, newest first), then open rows with `has_unread_agent_reply`, from one read transaction. `attention_count` (NeedsInput + ReadyForReview) is also the Home count (REQ-078.1). Resolved discussions never appear.
- `Workbench::mark_discussions_read(targets: Vec<ReadTarget { conversation_id, message_version }>)`: one transaction, each target marked read up to its observed version (a newer message keeps it unread), mirroring `resolve_discussions`' observed-version rule. Mark replies read passes the bell's unread rows.
- Attention leaves when its cause is resolved because it is derived; nothing is stored, so restart keeps the bell (SCN-271).

### 5.4 Performance (SCN-269)

One query, keyset cursor over (group rank, activity, ordinal) as T1 defines. T4 adds the partial index `conversations_project` (schema 14). Acceptance: the SCN-269 shape (two projects, eight specifications, 120 open discussions, two project discussions) pages without gaps or duplicates while discussions change; T4 records in its status the time of one page over a generated store of 5,000 discussions on the Windows host. A maintained table is reconsidered only if a page exceeds 100 ms there.

## 6. Creation proposals (REQ-080.1–080.5, 080.9, 083.3)

### 6.1 Output contract (creation form)

```json
{"type":"object","additionalProperties":false,"required":["answer","creation"],"properties":{
  "answer":{"type":"string"},
  "creation":{"anyOf":[{"type":"null"},{"type":"object","additionalProperties":false,
    "required":["rationale","predecessor_id","title","root","folder","files"],"properties":{
      "rationale":{"type":"string"},
      "predecessor_id":{"type":["string","null"]},
      "title":{"type":"string"},
      "root":{"type":"string"},
      "folder":{"type":"string"},
      "files":{"type":"array","items":{"anyOf":[
        {"type":"object","additionalProperties":false,"required":["relative_path","staged_file"],"properties":{
          "relative_path":{"type":"string"},
          "staged_file":{"type":"object","additionalProperties":false,"required":["relative_path","digest"],
            "properties":{"relative_path":{"type":"string"},"digest":{"type":"string"}}}}},
        {"type":"object","additionalProperties":false,"required":["relative_path","source"],"properties":{
          "relative_path":{"type":"string"},"source":{"type":"string"}}}
      ]}}}}]}}}
```

- Decoded by a new `CreationOutput` (`deny_unknown_fields`, `required_option`), parallel to `CompletedOutput` in `agent/output.rs`; `staged_file` reuses `text_edits::StagedFile` and `read_staged` (regular, no-follow files under the run's `scratch/proposals/`).
- Receipt digest domain `agent-creation-result`: answer, then the optional creation (rationale, predecessor, title, root, folder, then each file's path and either its staged path and digest or its source). Stored in `agent_result_receipts.digest` with `creation_proposal_id` (schema 15) instead of `proposal_id`.
- Prompt (`additional_context`, project `RequestEdit`): "Action: Propose a new specification. Write each file in {scratch}/proposals/ and return staged_file with its SHA-256, or return small files as source. root must be one of: <captured roots>. folder is one new folder name under root following this repository's convention; Peer Spec checks only that it is new. Paths are relative to the new folder; subfolders such as adrs/ are allowed. Markdown or text files only, at most 2 MiB each and 4 MiB in total, at least one Markdown file. Nothing is written until the user creates the specification. <When a pending creation proposal exists:> Its files are in {capture}/creation/; a revision must set predecessor_id to <id>. Return creation: null when no specification should be proposed."
- SPEC-010 adds the same contract for Claude Code through the provider seam (REQ-083.3); the contract is provider-neutral JSON, only the transport of the schema is per provider.

### 6.2 Validation before publication (REQ-080.2, SCN-275)

`creation_proposals::prepare_publication` (new module `review/creation.rs`, owned by `review`), run with nothing held, then `publish_prepared` in a short writer transaction, the same split as `review::prepare_publication`/`publish_prepared`:

1. Run: completed or applying, discussion live, capture digest verified, capture owner is a project, intent `RequestEdit`.
2. Title: single line, 1–1,024 bytes (the `creation::create` rule).
3. Root: in the captured roots and in the project's current roots.
4. Folder: `creation::preview(project, captured identity, root, folder)` with nothing held: depth-1 name, not reserved or skipped, not `.peer-spec-create-*`, destination absent, project identity unchanged. Its `PreparedCreation.parents` become the proposal's observed destination plan.
5. Files: 1 to `files::INVENTORY_LIMIT` entries; each `relative_path` parses as `SpecPath` (relative, no `..`, no empty or reserved components, at most 20 levels), no component `files::skipped`, unique under case folding, no path that is a prefix folder of another file; kind Markdown or SourceText; UTF-8 without NUL; at most `files::TEXT_LIMIT` (2 MiB) each and 4 MiB in total; at least one Markdown file (discovery registers only folders with Markdown, `files::inspect_candidate_with_cancellation`).
6. Staged files: path under `scratch/proposals/`, digest equals the read bytes.
7. Predecessor: if the discussion has a Pending creation proposal, `predecessor_id` must equal it; a non-null predecessor must belong to this discussion and have been captured (`ProjectCapture.pending_creation`).

Every failure fails the run with a typed error naming the check (`InvalidInput`, `Conflict` for an existing destination, `Limit`), and nothing is published, including the answer (the existing atomic rule, `uncaptured_predecessor_refuses_publication_without_partial_answer`). File bytes are installed as objects (`ObjectStore::install`) before the publication transaction, as for edits.

### 6.3 Evidence and digest

```rust
pub(crate) struct CreationProposal {           // creation_proposals.evidence (immutable)
    summary: CreationProposalSummary,          // id, predecessor_id, conversation_id, project_id, run_id,
                                               // rationale, title, root, folder, group_digest, after_message_id
    project_identity: String,
    parents: Vec<(String, Option<String>)>,    // observed plan at publication
    files: Vec<CreationFile>,                  // relative_path, digest, size; sorted by path
}
```

`group_digest` = `digest-v2` domain `creation-proposal-group`: proposal ID, predecessor, run, conversation, project, project identity, title, rationale, root, folder, then each file (path, digest). `load` verifies the digest and `digest_version`, as `review::persistence::load` does. The record never changes after insert; status and decision live in columns.

### 6.4 Status, supersede and decisions

| Status | Set by | Meaning |
|---|---|---|
| Pending | publication | Can be previewed, created or rejected. |
| Superseded | publication of its revision, same transaction | Read-only history; its revision replaces it (SCN-279). |
| Rejected | `reject_creation_proposal(id)` | Decision recorded with time; nothing on disk. |
| Created | `creation::register` (§8) | `specification_id` and `decided_at` set. |

Reject, revisions and Create require Pending and no `preparing` creation of that proposal. A deleted discussion's Pending proposal cannot be created (`require_live`).

### 6.5 Never automatic (P3, SCN-280)

`ProjectCapture` runs record `automatically_apply_edits=false`; `output::commit` publishes creation proposals and never calls creation. A test runs a project `RequestEdit` with auto-approve on in settings and in the discussion preferences and asserts a Pending proposal and an unchanged project folder.

### 6.6 Schema 15 (task T6)

```sql
CREATE TABLE creation_proposals (
  ordinal INTEGER PRIMARY KEY AUTOINCREMENT,
  id TEXT NOT NULL UNIQUE,
  conversation_id TEXT NOT NULL REFERENCES conversations(id),
  project_id TEXT NOT NULL REFERENCES projects(id),
  run_id TEXT NOT NULL UNIQUE REFERENCES agent_runs(id),
  predecessor_id TEXT REFERENCES creation_proposals(id),
  evidence TEXT NOT NULL CHECK(json_valid(evidence)),
  status TEXT NOT NULL CHECK(status IN ('Pending','Created','Rejected','Superseded')),
  specification_id TEXT REFERENCES specifications(id),
  decided_at TEXT,
  digest_version INTEGER NOT NULL CHECK(digest_version=2),
  CHECK((status='Created') = (specification_id IS NOT NULL))
);
CREATE INDEX creation_proposals_conversation ON creation_proposals(conversation_id,ordinal);
CREATE UNIQUE INDEX creation_proposals_one_pending ON creation_proposals(conversation_id) WHERE status='Pending';
ALTER TABLE agent_result_receipts ADD COLUMN creation_proposal_id TEXT REFERENCES creation_proposals(id);
ALTER TABLE creation_operations ADD COLUMN manifest TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(manifest));
ALTER TABLE creation_operations ADD COLUMN creation_proposal_id TEXT REFERENCES creation_proposals(id);
ALTER TABLE creation_operations ADD COLUMN specification_id TEXT REFERENCES specifications(id);
UPDATE creation_operations SET manifest=json_array(json_object('relative_path','README.md','digest',readme_digest));
ALTER TABLE creation_operations DROP COLUMN readme_digest;
```

The new journal step kinds `FolderIntent`/`FolderCreated` (§7.2) need no DDL (`operation_steps.kind` is free text); schema 15 is what registers them, because older builds refuse the store before reading a step (the SPEC-008 T1.10 precedent). Discussion deletion removes nothing from `creation_proposals` (evidence stays, like `proposals`). Tests: upgrade from 14 with creation rows of every state; back-filled manifest equals the old README digest; a pre-15 interrupted README creation still classifies identically after the upgrade.

### 6.7 Core API and notices

- `list_creation_proposals(conversation_id) -> Vec<CreationProposalSummary>` (with status), `read_creation_proposal(id) -> CreationProposalDetail { summary, status, files: Vec<CreationProposalFile { relative_path, source, html: Option<String>, revision }>, plan }`. `html` is `reader::render_message(&source)` for Markdown, as `ProposalFile.after_html` is today; image references in proposed files render as unavailable (no specification identity yet).
- `preview_creation_proposal(id, folder: Option<String>) -> CreationPlan` (reuses `creation::preview` and the `creation_previews` map; `folder` overrides the proposed name, REQ-080.5). A conflict names the folder: the preview's message becomes "The folder <root>/<folder> already exists or is a link. Choose a new folder name." (also for Add specification).
- `reject_creation_proposal(id)`.
- `ChangeKind::CreationProposalChanged { conversation_id, proposal_id }` (not versioned) after publication, supersede, reject and create; group notices as §5.2.
- Run receipts in the transcript: `AgentRunSummary`/answer receipts gain `creation_proposal_id` beside `proposal_id`, so the thread places the creation card where the answer is.

## 7. Create specification (REQ-080.6–080.8)

### 7.1 Manifest and record

`CreationRecord` replaces `readme_digest` with `manifest: Vec<ManifestEntry { relative_path, digest }>` (sorted by path), and gains `creation_proposal_id: Option<String>` and `conversation_id: Option<String>`. Add specification builds `[README.md → digest(initial_readme(title))]` and installs that object first; Create specification uses the proposal's files (objects already installed at publication). `Workbench::create_specification_from_proposal(proposal_id, folder, plan_id) -> SpecificationRow` loads the Pending proposal, requires the plan from `preview_creation_proposal` for that proposal and folder, and calls `creation::create` with title, manifest and origin.

Reservation transaction (extends today's): project generation and identity, no creation in progress in the project, no Git checkout running, and for an origin: proposal Pending, discussion live and owned by this project, no reservation of a run in the discussion (DD-12). It inserts the `creation_operations` row with manifest and origin and the `Reserved` step.

### 7.2 Steps

| # | Intent (before) | Filesystem step | Completion (after) |
|---|---|---|---|
| 1 | `Reserved` (with the row) | — | — |
| 2 | `ParentIntent{p}` per absent parent | create parent | `ParentCreated{identity}` (unchanged) |
| 3 | `StagingIntent{<stage>}` | create `<root>/.peer-spec-create-<op>` | `StagingCreated{identity}` (unchanged) |
| 4 | `FolderIntent{<stage>/<dir>}` per subfolder, parents first | create folder | `FolderCreated{identity}` (new kinds) |
| 5 | `StageIntent{<stage>/<path>}` per file, manifest order | exclusive create, write object bytes, `sync_all`, sync folder, close | `Staged{identity, digest}` |
| 6 | — | reopen every staged file through the stage handle and compare digests and identities | `Verified` (existing kind) |
| 7 | `PublishIntent{target}` | `rename_no_replace(stage → folder)`, sync parent | `Published{identity}` (unchanged) |
| 8 | `SettleIntent`/`Settled` with registration (§8) | — | — |

Files are closed before publish (Windows refuses to rename a folder with an open file inside, `creation.rs`). Parents are verified before step 3 and after steps 6 and 7, as today.

### 7.3 Recovery classification (REQ-080.7, SCN-277)

`observe` generalizes from "only the README" to "only the manifest":

| Observation | Outcome |
|---|---|
| The destination's identity is the journaled stage identity | Register (with the move, §8), `complete`. |
| The stage exists with its journaled identity; its tree is exactly the manifest's folders and files (OS metadata ignored); every file matches its digest and journaled `Staged` identity; `Verified` and `PublishIntent` are journaled; the destination is absent | Publish, register, `complete`. |
| The stage exists and holds only entries the creation journaled (a subset of the manifest, each file matching its journaled identity, partial or unverified files allowed when their `StageIntent` is journaled), and publication is not complete | Remove those files, then journaled folders deepest first, then the stage; `abandoned`. |
| Neither stage nor own destination exists | `abandoned`. |
| Anything else: an unjournaled entry, a replaced stage, a file whose identity differs from its journal, a destination with another identity, an unobservable project | `failed` with the diagnostic; Discard offered. |

`discard` removes only entries the third row would remove and keeps anything else as found (REQ-049.3 unchanged). A `failed` creation never fences its project (only `preparing` does); its proposal stays Pending, so the user can create again after Discard or with another folder. Fault-point tests (`journal::faults`) crash before and after every row of a three-file creation with one subfolder and assert the table above at the next start.

### 7.4 Source history (REQ-080.8)

The completed `creation_operations` row (manifest digests, `creation_proposal_id`, `specification_id` set at registration) and its steps are the specification's first history entry; the proposal links the run. `Workbench::specification_origin(specification_id) -> Option<SpecificationOrigin { creation_proposal_id, conversation_id, run_id, files: Vec<(relative_path, revision)> }>` exposes it. Later edit proposals capture the same digests as their base, so history is continuous.

## 8. Moving the discussion (REQ-081)

Inside `creation::register`'s transaction, after the catalog row and manual title, when the record has an origin:

```sql
UPDATE conversations SET specification_id=?spec, project_id=NULL
 WHERE id=?conversation AND project_id=?project;          -- exactly one row, else RecoveryRequired
UPDATE drafts SET specification_id=?spec, project_id=NULL
 WHERE conversation_id=?conversation;
UPDATE creation_proposals SET status='Created', specification_id=?spec, decided_at=<now>
 WHERE id=?proposal AND status='Pending';                 -- exactly one row
UPDATE specifications SET last_activity_at=(latest message recorded_at of the discussion) WHERE id=?spec;
UPDATE creation_operations SET specification_id=?spec, state='complete' WHERE id=?op;
```

- Moves happen only from the project into the specification its own proposal created, and only once: after the update the owner is a specification, and no API moves a specification discussion (REQ-081.2).
- Identity, messages, runs, proposals, captures and evidence are untouched; old run snapshots keep `project_id` (DD-03). The `conversation_version` trigger advances the discussion's version, so `ConversationChanged` follows; `CatalogChanged`, `CreationProposalChanged` and the group notices for both owners are published after commit.
- Later turns run as specification turns (REQ-081.4): admission reads the current owner. The provider thread (`agent_contexts`) of the discussion is kept; the new turn's capture and cwd are the specification's.
- The created specification's editing row is made by the existing `editing_spec_created` trigger.
- After success the interface selects the specification, opens `requirements.md` if present, else the first Markdown file of the inventory, and shows the moved discussion first in its list (REQ-081.3; UI shape pending).

## 9. Interfaces and contracts

### 9.1 Core public API (new or changed)

| Task | API |
|---|---|
| T3 | `has_unread_agent_reply`; `bell(limit)`; `mark_discussions_read(targets)` (specification and block discussions; project rows join through T4's inbox extension without API change). |
| T4 | `DiscussionOwner`; `start_chat_draft(owner, id)`, `list_drafts(owner, after)`, `discover_skills(owner)`, `validate_skill_mentions(owner, body)`, `discover_refinement_skills(Option<owner>)`, `resolve_reference(owner, reference)`; owner fields on `Conversation`, `Draft`, `DiscussionSummary`, `AgentRun`, shutdown items; inbox owner extension and project filter; group notice with owner. |
| T6 | `list_creation_proposals`, `read_creation_proposal`, `preview_creation_proposal`, `reject_creation_proposal`; `ChangeKind::CreationProposalChanged`; receipts with `creation_proposal_id`. |
| T7 | `create_specification_from_proposal(proposal_id, folder, plan_id)`, `specification_origin(specification_id)`. |

Each new DTO derives `Serialize` and `specta::Type` under the feature; inputs derive `Deserialize` with `deny_unknown_fields`; each wire shape is pinned in `wire/tests.rs`.

### 9.2 Tauri host

Commands forward to the core on the lane the FFI uses (`crates/peer-spec-desktop/src/commands/discussions.rs`, `composer.rs`, `review.rs`, `specifications.rs`); each new name is added to `commands/names.rs`, `capabilities/main.json` and `lib.rs`, and the bindings are regenerated with `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1 cargo test -p peer-spec-desktop bindings`. Changed commands take `owner` instead of `specification_id` (compatibility with older Tauri builds is not a concern, D7).

### 9.3 FFI and Swift (REQ-083.2, SCN-282)

- `AgentRun.specification_id` and `ShutdownRun.specification_id` become `Option<String>` (a moved discussion shows its earlier project runs). The one Swift comparison (`ConversationWorkspace.swift:109`) compiles with optional promotion; any other compile error is fixed minimally.
- `Conversation`, `Draft`, `DiscussionSummary`, `ShutdownDraft`: `specification_id: String` kept; `From` becomes `TryFrom`, refusing a project-owned value with the failure of `WorkbenchError::Unavailable("Project discussions are available in the desktop app.")`. FFI functions keep their specification signatures and wrap `DiscussionOwner::Specification`.
- New `ChangeKind` variants are mirrored; Swift ignores them. Creation proposals are not exposed through the FFI; Swift does not show creation cards in a moved discussion's transcript (accepted until native adoption, D4).
- `mac-session.md` of SPEC-008 is not edited (frozen); T9 lists the Swift checks in this specification's evidence.

## 10. Interface (UI shape pending the experience direction)

Only capabilities are fixed here; layout follows the experience direction once decided.

- **Home (T2.1, in progress; D8):** the "Waiting for you" strip from the inbox, New specification…, the Home row with its count (`bell().attention_count`, REQ-078.1) and the last specification per window reopened at launch (REQ-076.2, DD-19). No destination pop-ups and no start composer (REQ-076.3 and 076.4 deferred).
- **Specification discussions (T2.2, D9):** shown as a full-width discussions view (list and thread) that replaces the reader while open; a new specification discussion is started there, only with a specification selected. Block discussions keep their in-document card. The core already serves this (`discussion_summaries` with both scopes, groups from T1).
- **Bell (T3):** reads `bell()` and offers Mark replies read; whether it stays a bell or becomes the experience direction's single agent-status item is a layout choice.
- **Project discussions (T5, waits for gate G2):** an entry point that creates a project discussion (none exists after D8), the project discussion thread (full width, like specification discussions under D9), inbox rows showing where they live; Agent mode hidden until T6 is in.
- **Creation review (T8, waits for G2):** the proposal card in the thread; a review that shows every proposed file rendered and as source, the destination plan (resolved path, parents to create, conflict), an editable folder field re-previewed by the core, Create specification and Reject; after creation select the specification and open `requirements.md` (§8).

## 11. Later increment: new files in an existing specification (REQ-082, T11, not authorized)

Outline only, for Q5. The edit contract gains a `new_file` form (`relative_path`, `staged_file` or `source`) beside edits; `prepare_publication` accepts paths absent from the capture inventory under the same path, kind and size rules as §6.2; `Replacement` gains an absent base (`before_digest: None`) with a matching `digest-v2` encoding change (new `digest_version`); `source_changes::apply` installs absent targets by stage plus `rename_no_replace` with new journal rows, and recovery treats an installed new file like an installed replacement whose original is absent (Revert removes it only when its identity matches). Schema: `proposals.digest_version` check widened. Nothing in T3–T8 depends on it.

## 12. Answers to the analysis questions (analysis §4)

1. **Ownership:** nullable `specification_id` plus `project_id` with an exactly-one check, scope unchanged (DD-01); drafts and reservations follow; edit proposals unchanged, creation proposals separate (DD-06).
2. **Move without rewriting evidence:** only `conversations` and the discussion's `drafts` change owner, in the registration transaction (DD-03, DD-12, §8).
3. **Capture for project runs:** project, identity, configured roots and the pending creation proposal's files; no repository bytes (§4.3). Destination checks combine captured roots with a live preview.
4. **Staging:** the run's `scratch/proposals/` staged files (existing `read_staged`) or inline source; existing limits, 2 MiB per file, 4 MiB per proposal, at most 2,000 files (§6.2).
5. **Multi-file journal:** one `StageIntent`/`Staged` per file, `FolderIntent`/`FolderCreated` per subfolder, `Verified` before publish, manifest in the operation row (DD-10, DD-11, §7).
6. **Inbox performance:** one indexed query with derived subqueries; measured, no summary table (DD-13, §5.4).
7. **Skill discovery behind the provider seam:** not now; SPEC-010 (DD-18).

## 13. Compatibility, migration and rollout

- Schema 14 (T4) and 15 (T6) are transactional upgrades preserving every row; a release store at 13 upgrades through both in one transaction (DD-02). Older builds, Tauri and native, refuse an upgraded store as newer, unmodified (`StoreGeneration::Newer`).
- The native macOS app built from the same core opens the upgraded store and shows specification and block discussions as before (DD-16, SCN-282). It must be rebuilt with the core; a native build from before schema 14 refuses the store. Verified in a Mac session (T9).
- Codex is the only provider with the creation contract until SPEC-010 (REQ-083.3).
- Project discussions and creation proposals stay local (REQ-079.7); nothing is exposed to SPEC-009 sharing.
- Feature docs: `docs/features/discussions.md` (project discussions, inbox, bell), `agent-and-proposals.md` (project runs, creation proposals), `projects-and-catalog.md` (Create specification from a proposal, its recovery), each with its focused validation command.

## 14. Risks

| Risk | Mitigation |
|---|---|
| The table rebuild breaks triggers, foreign keys or ordinals of the most central tables | §3.2 procedure; upgrade test over a populated store with every dependent trigger exercised; `foreign_key_check` and `quick_check` before commit; rollback leaves schema 13. |
| `Option` owner fields spread `require_specification()` calls through scheduling and review | Compile-guided; typed refusal instead of defaults; tests that a project run never reaches an editing queue. |
| Multi-file recovery misclassifies a user's file in the stage as the creation's | Identity and digest per file from the journal; anything unjournaled fails to Discard, which keeps it. |
| Agents produce long specifications that are rejected whole | Revisions in the same discussion (DD-07); per-file acceptance stays out of scope (D3). |
| T1 lands a notice or row shape that does not fit owners | T4 adapts T1's shape (§5.2); T1's author is told the owner requirement. |
| Swift compile breaks on FFI changes, unverifiable on Windows | Minimal FFI changes (DD-16); T9 Mac session; reported as not run until then. |
| UI direction changes after core work | Core contracts are layout-independent; UI tasks are thin and marked pending. |
