# ADR-006 — Results in place are the agent's proposals shown on the design

Status: **Proposed (2026-10-24).** Follows D35 and D36 (round-2 questions C3 and C4).

## Context

Design tools show an agent's change where you asked for it and let you keep or drop it there. Peer Spec's invariant
is that canonical specification files change only through reviewed acceptance (or explicit auto-approve), and agent
edits already arrive as proposals derived from the agent's private copy (SPEC-016). Variations need three
alternatives at once, and choosing one must not cost another agent turn.

## Decision

A result is the pending proposal of a design request, rendered through a `ProposalAfter` view on the screen it
changes, with its changed elements outlined. Keep is Accept of the whole proposal and Undo is Reject, through the
existing commands; when the proposal changes other files, Keep opens the change card first. Variations are one
proposal whose screen holds three marked alternatives; the view serves one alternative at a time; Keep this rewrites
the private copy to the chosen alternative, re-derives the proposal and accepts it, with no turn.

## Alternatives

- **Apply the agent's edit to the file at once and offer Undo**: breaks the reviewed-acceptance invariant and
  changes files the person has not seen (rejected, D35).
- **Three proposals for three variations** (three runs or three contexts): three turns, three change cards and
  conflicts between them for one choice.
- **The interface removes the other alternatives in the file before accepting**: puts file authority in the
  interface (against the architecture boundaries) and bypasses derivation.

## Consequences

- Change cards stay the full record and the only place for per-block decisions; the result bar is a shortcut.
- Agents must follow the variation markup; when they do not, the result degrades to an ordinary one.
- Keep this changes the private copy outside an agent turn, so it is refused while a turn of that context runs.
