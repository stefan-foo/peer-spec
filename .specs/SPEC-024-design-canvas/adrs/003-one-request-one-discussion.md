# ADR-003 — One design request is one discussion; place 1 is its anchor

Status: **Proposed (2026-10-22), revised 2026-10-24 and 2026-10-25.** Follows D17, D28, D30, D31, D52 and D53.

## Context

A design request carries up to 24 places (each with its own words), an optional note and a picture per screen (since
D44 tweaks and direct edits are written at once and are not part of a request), and is answered by one agent run. Discussions today have exactly one anchor (`discussion_anchors`), which
the Discussions panel, relocation, reattachment and sharing use. Inline discussion drafts are transient until their
text is non-empty (`discussions.rs:139-200`, `conversations.rs:805-813`), so they cannot hold places kept before a
message is typed. Since round 2 the words are typed in the comment-anywhere composer opened at the selection (D30),
which already writes an inline draft once there is text.

## Decision

Kept places live in a durable **design draft** per person and design or canvas, not in a discussion draft. The
selection dialog keeps the composer's inline draft for the words being typed at the current selection; Another place
moves those words into the design draft. Sending creates the discussion in one transaction, taking the dialog's
inline draft (or materialising one when the field is empty): its anchor is place 1's element anchor, or a
whole-design anchor on the document's first start tag when there is no element (D28; also areas, since sketches are cut, D58). All
places of a request are in one specification (D52). The places and the size are stored with the posted message
(`design_requests`, `design_places`); the pictures are the message's attachments, with their screen and role in
`design_pictures` (D53). Places are relocated with the same anchor code when shown, and drawn as numbers that open the discussion. A
reply in the thread is text only; new places start a new request.

## Alternatives

- **One discussion per place**: one run would answer in several threads and the shared message has no home (rejected
  by the user, D17).
- **Multi-anchor discussions** (several rows in `discussion_anchors`): touches every reader of a discussion's place
  (panel ordering, tether, reattachment, sharing) for a design-only need.
- **Places on the inline discussion draft**: the draft disappears when its text is empty and its anchor is fixed when
  created, so places kept before words and renumbering would both break.
- **A separate request bar with its own text field** (the first draft): a second way to write a message beside the
  comment box people already use; replaced by D30.

## Consequences

- The discussion is listed at place 1's element ("‹n› places") or as "Whole design"; moving or deleting that element
  affects the listing, not the other places.
- Renumbering before send is free: the anchor is chosen only at send.
- A new submit command (`submit_design_request`) shares the identity rules and acting code of `submit_and_act`;
  `SubmitRequest` is unchanged. The composer gains a design mode (an aside slot and a submission override) instead of
  a second composer.
