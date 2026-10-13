# Design — SPEC-015 Desktop app redesign (V1)

Status: **Draft, 2026-10-11. Not reviewed by the user.** The visual and interaction source of truth is the
[proposal](../../desktop/design/v1-redesign/proposal.md) and its [interactive prototype](../../desktop/design/v1-redesign/index.html)
(published artifact version 23). This file records the architecture decisions an implementation needs; it does not
repeat the proposal's tables.

## DD-01 Layout shell

`App.tsx` keeps one horizontal layout with three regions: navigator, content, Discussions panel. Each side region is
a `SidePanel` with `pinned | unpinned` and `open | closed`. The width-priority rule (REQ-086.3) is a pure function of
window width and saved preferences returning the effective state; it lives in `src/app/windowLayout.ts` with unit
tests, and never writes preferences.

## DD-02 Motion

Panel moves use FLIP: apply the final grid once, measure, then animate `transform` on the moving regions with the Web
Animations API (200 ms, `cubic-bezier(0.2, 0, 0, 1)`). The document iframe is resized once. Reduced motion skips the
animation. Divider drags write a CSS custom property per animation frame and commit on pointer-up.

## DD-03 Preferences

`PresentationPreferences` gains: `navigator_pinned`, `navigator_width`, `discussions_panel_pinned`,
`discussions_panel_width`, `discussions_panel_open`, `expanded_projects` (or `all_collapsed`), `reader_font`,
`reader_size`, `reader_measure`, `reader_line_spacing`, and, after Q2, per-specification last document and per-document
position. The existing `inline_chat_rail_docked` / `inline_chat_rail_expanded` map to the panel's pinned and open state.
Model visibility (REQ-094.4) is stored with agent preferences in the core. These are file-backed preferences; no
database schema change.

The authorized model-contract follow-up replaces global reasoning visibility with provider-qualified
per-model lists. The core validates toggle eligibility, returns filtered picker/table snapshots, and
moves hidden defaults to the first shown model/level under its serialized writer. Hidden models are
not restored when the shown model disappears from discovery; the Models table exposes available models for
recovery. Prompt refiner and Diagram repair use an explicit `ModelDefault` (`Inherit` or `Explicit`);
inheritance resolves from app Discussions defaults at action admission, never from an individual
discussion's selection. Typed readers upgrade the old preference files; older builds reject the
new shape. Details and validation: [model-contract evidence](evidence/settings-model-contracts.md).

## DD-04 Discussions state

`DiscussionsContext` is split into selection, list, drafts and anchors stores read with `useSyncExternalStore`
selectors. A new core read `discussion_anchors(specification_id)` returns every anchor of a specification in one call.
Row status text is derived from existing core data (attention, group, run status, editing jobs); the interface adds
no rules.

## DD-05 Comment targeting

The renderer frame gains pointer-mode handling: it hit-tests words and elements, draws the highlight box, and posts a
`commentTarget` message `{ start_span, start_offset, end_span, end_offset, kind }`. The host resolves it with the
existing `resolve_rendered_selection` and starts a draft with `start_inline_discussion_draft`. Pins are laid out by the
renderer from a host call listing anchor ranges, initials and state. Protocol changes go through
`renderer_protocol.rs` and regenerate `renderer/protocol.json`.

## DD-06 Agent work steps

Steps come from the provider event stream already captured per run. The core exposes them as a bounded list per run
(`kind`, `label`, `detail`, `started_at`, `ended_at`); reasoning appears only as the provider's summary. The interface
renders them; while a run is active it follows the run's change notices.

## DD-07 Context meter

The composer reads SPEC-012's retained context and account-limit snapshots; opening the meter starts no provider
process. Compact now and Refresh limits use SPEC-012's operations.

## DD-08 Sharing

All Share, presence, roles and private-discussion behaviour is SPEC-009's; this design only places it. Agent requests
always run on the sender's agent (D4). Auto-accept for a contributor (Q3) is not built until SPEC-009 is amended.

## DD-09 Settings page

Settings becomes a route-like full-window view rendered above the mounted workspace (`inert` underneath), with its own
title bar. Page components are reused; per-specification controls move to the panel's ⋯ menu.

## DD-10 One session mode

The core already has `EditingMode::SingleWorker` with a worker context, a queue and deferred Compact / Fresh context
(SPEC-001, SPEC-002, SPEC-012 Requirement 4). One session extends it: Ask submissions in that mode become queued jobs
of the same worker context instead of personal runs, carrying their origin discussion so results route back
(`EditingJob.conversation_id` already exists). The mode is exposed as a third value in the interface (it was hidden from
the Tauri UI by the queue simplification, desktop/design/queue-proposal.md and SPEC-008 T4.5); whether it stays `SingleWorker` or becomes a new
`OneSession` value is a core decision recorded in the tasks. Context and compaction use SPEC-012's worker context
reads.

## Risks

- Renderer protocol changes touch the frame's security boundary (SPEC-008 D37); review them like any envelope change.
- Retiring the inline card (Q1) changes existing end-to-end scenarios.
- The overview track replaces the scroll bar; keyboard and screen-reader scrolling must stay intact.
