# ADR-002: One changes viewer for every source of change

Status: Proposed (2026-10-24), recorded with the user's decisions D6 to D8.

## Context

The app already shows an agent's changes in the reader with a floating review bar (Change N of M, previous and next,
Reject, Accept, Accept all, Done), in change cards and in a full review dialog. Version 2 also needs to show uncommitted
work and commits. The user asked for a comparator like an editor's, to click a file to see its changes, and for the
agent's changes to use the same format.

## Decision

A single `ChangesViewer` renders a file's changes in the reader with two layouts (Inline, Side by side) from the
existing bounded proposal diff, with the review bar's pill shape. Sources differ only in their badge and buttons:
`Uncommitted` (Commit…, Done), a commit (Done) and `Agent` (Reject, Accept, Accept all, Done, with today's keys). The
full review dialog and change cards open it instead of drawing their own diff. The layout choice is stored once.

## Consequences

- One place to maintain diff presentation; side by side is presentation only and adds no decision semantics.
- The review code is touched (ProposalDiff, ReviewBar, FullReviewDialog, ChangeCard); acceptance, revert and holds keep
  their behaviour, protected by the existing review tests plus new layout tests.
- Git sources read blobs from Git objects (a commit against its parent, the working tree against HEAD), so no checkout
  is needed to view history.

## Rejected

A separate Git diff view (two formats to learn and maintain), keeping the agent's cards as they are (the user wants
one format), a third-party diff component (a new dependency needing approval, and it would not match the app's tokens).
