# ADR-002 — The agent tag replaces the Comment mode in the message box

Status: **Superseded by SPEC-020 (2026-10-16): D1 and D2 replace the agent tag, Ask/Edit control, dimmed state and bubble labels by one To chip.** What this ADR still established: the Comment mode is gone from the interface, and mentions store identities and are drawn per reader. Kept as the record of the first design (implemented 2026-10-15).

## Context

The message box offers Comment, Ask and Edit, and it remembers the choice per discussion. In a shared discussion this
mixes two questions: who the message is for, and what the agent should do.

A reply meant for a person can still go to the agent, because the box stayed on Ask. Nothing in a sent
message says who it was for.

## Decision

- **Who** is the agent tag:
  - tagged means your agent takes part;
  - untagged means a plain message (stored as today's Comment / Post).
- **What** is Ask or Edit, which apply only while the agent is tagged.
- **Defaults:** your agent is tagged alone and in private discussions; nothing is tagged in shared discussions.
- **Follow-ups:** after a tagged send the tag stays on. When someone else writes, it stays on but dims ("Still
  asking your agent") instead of switching off, so follow-ups never need a re-tag and a reply to a person is still
  noticed before sending.
- **Shortcuts:**
  - `@agent`, `/ask` and `/edit` become the tag;
  - `@`, `/` and `#` open one autocomplete list;
  - the tag is a chip in the bar; choosing your agent from `@` also puts an inline token where you typed it, kept in
    sync with the chip (deleting either removes both). `/ask`, `/edit` and the chip add no token.
  - tokens store identities and are drawn per reader ("@agent", "@Alex's agent", "@Jana"), as link-coloured text
    with no icon, like GitHub's `@copilot`; no older-version fallback.
  - `/edit`, and the first message that brings your agent into a shared discussion, start with the agent tag.
- **Markers:** a sent message shows a small "Asked agent" / "Edit by Jana's agent" label at the top of its bubble,
  a waiting line until the answer arrives, and the send button says "Ask agent" / "Edit with agent" while tagged.
  The ›_ glyph is used only in the agent avatar.
- **Other people's agents:** they can only be requested or, while cooking, steered by their owner with your message.
  Nobody runs another person's agent (SPEC-009 D13).
- **Model picker:** unchanged.

## Consequences

- One mental model for working alone and shared. The difference is only the default.
- Submission keeps `SubmitMode {Post, Ask, Agent}`; no core rule changes for the tag itself.
- Markers on sent messages need the intent on each message. For other people's messages this is a capability-gated
  wire field, and it may need a nullable local column (design §4.4).
- Rejected alternatives:
  - an automatic switch back to Comment, or untagging when someone replies (a re-tag after every reply);
  - `@ask` / `@edit`;
  - the agent guessing the action from the wording;
  - a private side panel.
