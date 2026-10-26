# ADR-008 — Direct edits and arranging are own changes, written at once without a proposal

Status: **Proposed (2026-10-24), revised 2026-10-25.** Follows D40, D44, D48–D51 and D54; guests' own changes cut by D60.

## Context

Retyping a label, picking a colour, moving a screen or connecting a step are direct manipulation. Claude Design and
Figma apply them at once; asking an agent for each, or reviewing each in a change card, would make them pointless.
The repository invariant says canonical specification files change only through reviewed acceptance (or explicit
auto-approve); it was written for agent changes, since the app had no way for a person to edit a file. Proposals are
permanent evidence. The user wants the history of these edits limited and clearable (D48), which permanent records
cannot be.

## Decision

A person's direct edits, tweaks, canvas arrangements, undo, redo and restores are **own changes**: the core writes the
bytes at once (exact edits for HTML, a re-serialised canvas) through the same filesystem-step journal and recovery as
acceptance, and records one entry in the device's local history (ADR-009). They are not proposals and create no
change card or message. An own change has its own operation row (`own_change_operations`, like
`creation_operations`), which exists only while the write runs or waits for recovery, and holds the specification's
source reservation like an acceptance; acceptance's `source_operations` stay unchanged. Only the person's own focus
in the app triggers a write (D50), and a screen showing an agent's result takes no own changes (D51). Agent changes
keep needing reviewed acceptance; the invariant is reworded to say so. In a shared specification guests make no own
changes in this specification (D60, revised 2026-10-25): the earlier plan of a guest `OwnChange` command that the host
writes and records under the guest's name is cut; a later specification can add it.

## Alternatives

- **Accepted proposals of a new origin `own_change`** (this ADR's first version): full audit trail and Revert, but
  every gesture becomes permanent evidence that can never be limited or cleared (against D48), and the proposals
  table and every reader of `conversation_id` change.
- **Write the file directly, outside the journal**: no crash safety or recovery for a canvas or design half-written.
- **Send direct edits to the agent** (the earlier D33): slower and costlier than typing an instruction; the user chose
  direct application.

## Consequences

- One storage contract change: the `own_change_operations` table and a rebuilt `source_reservations` that may hold an
  own-change operation; older builds cannot open the upgraded store, as for every schema change.
- No settled own change keeps a reference to its objects outside local history, so clearing history frees them.
- Own changes leave no permanent record once local history drops or clears them; Git and the files are the record.
- A file changed since it was shown refuses the gesture, so a direct edit never overwrites an agent's or another
  person's change. An agent proposal for a file changed since by an own change is accepted through the change card's
  refreshed preview, as for any newer change (D54); combining both without review waits for SPEC-020 D7.
