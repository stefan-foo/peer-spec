# ADR-001 — Discussion owner columns and a separate creation-proposal store

Status: **Proposed 2026-10-08** with the [design](../design.md) (DD-01, DD-02, DD-03, DD-06, DD-16). Implementation proceeds on it under D7; revisable at the user's review.

## Context

Every discussion, draft, run reservation and proposal today names a specification (`conversations.specification_id NOT NULL`, scope `global`/`inline`; `proposals.specification_id NOT NULL`, digest-bound). SPEC-014 needs discussions that belong to a project before a specification exists (REQ-079), proposals that create a new specification folder (REQ-080), and a one-time move of the originating discussion into the created specification without rewriting evidence (REQ-081). The Swift app must keep working on the upgraded store (REQ-083.2), and SQLite cannot relax `NOT NULL` without rebuilding a table.

## Decision

1. A discussion has exactly one owner: `specification_id` or `project_id`, both nullable columns with a check that exactly one is set. Project discussions use scope `global` and never have an anchor. The core works with a `DiscussionOwner` enum; DTOs mirror the two columns. `DiscussionScope` is unchanged.
2. Schema 14 rebuilds `conversations`, `drafts` and `agent_reservations` with SQLite's documented rebuild procedure, foreign keys switched off around the single upgrade transaction and checked (`foreign_key_check`, `quick_check`) before commit.
3. Creation proposals get their own table (`creation_proposals`, schema 15) with their own digest domain and status set (Pending, Created, Rejected, Superseded) and are applied only through the creation journal. Edit proposals and `source_operations` are unchanged.
4. Evidence (captures, run snapshots, proposals, creation proposals) is immutable and keeps the owner it was made under. The move changes only `conversations` and the discussion's `drafts`, inside the registration transaction of the creation.
5. The FFI keeps its records; values Swift can see after a move (`AgentRun`, `ShutdownRun`) get an optional `specification_id`, others refuse project-owned values through `TryFrom`.

## Alternatives rejected

- A third scope `project`: changes an enum both apps switch on exhaustively, for no information the owner columns lack.
- A hidden placeholder specification per project: a fake record hiding absent data; runs would capture a folder that does not exist.
- A separate project-discussion table: duplicates messages, drafts, read state, deletion and list rules.
- Creation proposals in `proposals` with a nullable specification: rebuilds the table and changes every edit-proposal consumer in both apps, mixing two application paths under one status set.
- A flattened untagged owner enum on the wire: unproven with specta here; consumers need narrowing either way.

## Consequences

- One rebuild of three central tables; covered by an upgrade test over a populated schema-13 store, with rollback leaving it unmodified.
- Specification-only code paths call a typed `require_specification()` instead of assuming a specification; project runs can never reach editing queues or edit publication.
- Older builds (Tauri and native) refuse the upgraded store as newer. The native app rebuilt from the same core keeps working; creation proposals are invisible to it until native adoption (D4).
