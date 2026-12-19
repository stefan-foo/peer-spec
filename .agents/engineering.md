# Engineering rules

## Scope and specifications

Use [sdd-new](skills/sdd-new/SKILL.md) to plan a change in `.specs/` and [sdd-implement](skills/sdd-implement/SKILL.md) to implement an approved plan. Neither skill authorizes a push.

- Work in reviewable increments. A plan authorizes no implementation or dependency installs. Fixes, refactors and small features need no new specification.
- For work tied to a specification, use the one the user names under `.specs/`. Ask if the work depends on an unidentified spec. Read its design and tasks, preserve IDs and update tasks and evidence for the active increment. Leave implemented specifications frozen.
- Search with `rg --files --hidden -g '!.git' -g '!.build' -g '!vendor'`. Read the relevant area of the [feature guide](../docs/features/README.md).
- Follow existing Rust and TypeScript patterns. Document ownership, isolation and invariants on Rust production types. Explain side effects, errors and cancellation for non-obvious operations.

## Core and platform boundaries

- Start at `Workbench` in `crates/peer-spec-core/src/lib.rs` for the SQLite writer, catalog and agent runtime. Keep file authority, provider processes and validation in the core.
- Model finite states with enums and absence explicitly. Bound asynchronous work and support cancellation. Avoid detached tasks, unchecked unwrapping and unsafe thread-safety declarations. Document safety contracts for necessary platform FFI.
- Preserve source bytes, identities, wire formats and provider messages. Coordinate changes with consumers, compatibility checks and tests.
- A change to `SCHEMA_VERSION` in `storage.rs` needs a transactional migration from the previous version, data preservation tests and a warning that older builds cannot open upgraded state.
- Never infer writes, provider completion or authorship from timing. Keep source history, run evidence and proposal evidence immutable.
- Local discussions edit canonical files with Git snapshots, review and guarded Undo. Preserve acceptance boundaries for isolated alternatives and joined specs. Save a person's edits immediately and retain local history.
- Rendering must never start agents, listeners, scans outside configured roots or destructive actions. Preserve drafts and reading positions through navigation.

## Interface

- Inspect the existing screen and shared components first. Follow [desktop conventions](../desktop/DESIGN.md) and platform conventions, including native dialogs, shortcuts, focus and reduced motion.
- Keep navigation, settings, composers and decision controls in the desktop interface. The sandboxed renderer communicates through `window.peerSpecHost.post(name, payload)`.
- Use sentence case, semantic colors and shared controls. Keep required decisions and actionable errors visible. Put optional explanations in an info popover.
- Verify the rebuilt window with the real toolbar at representative sizes, themes and content states. Check clipping, overflow, resizing, keyboard navigation and accessibility. Report any unverified states.
