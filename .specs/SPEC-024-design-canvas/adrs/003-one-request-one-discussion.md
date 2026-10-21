# ADR-003 — One design request is one discussion; mark 1 is its anchor

Status: **Proposed (2026-10-22).** Follows D17 and D28.

## Context

A design request carries up to 24 marks, a message, tweaks and a screenshot, and is answered by one agent run.
Discussions today have exactly one anchor (`discussion_anchors`), which the Discussions panel, relocation,
reattachment and sharing use. Inline discussion drafts are transient until their text is non-empty
(`discussions.rs:139-200`, `conversations.rs:805-813`), so they cannot hold marks made before a message is typed.

## Decision

Unsent marks live in a durable **design draft** per person and design, not in a discussion draft. Sending creates the
discussion in one transaction: its anchor is mark 1's element anchor, or a whole-design anchor on the document's first
start tag when there are no marks (D28). All marks, the tweaks, the size and the screenshot are stored with the posted
message (`design_requests`, `design_marks`, `evidence_images`), relocated with the same anchor code when shown, and
drawn as numbers that open the discussion. A reply in the thread is text only; new marks start a new request.

## Alternatives

- **One discussion per mark**: one run would answer in several threads and the shared message has no home (rejected
  by the user, D17).
- **Multi-anchor discussions** (several rows in `discussion_anchors`): touches every reader of a discussion's place
  (panel ordering, tether, reattachment, sharing) for a design-only need.
- **Marks on the inline discussion draft**: the draft disappears when its text is empty and its anchor is fixed when
  created, so marks before a message and renumbering would both break.

## Consequences

- The discussion is listed at mark 1's element ("‹n› marks") or as "Whole design"; moving or deleting that element
  affects the listing, not the other marks.
- Renumbering before send is free: the anchor is chosen only at send.
- A new submit command (`submit_design_request`) shares the identity rules and acting code of `submit_and_act`;
  `SubmitRequest` is unchanged.
