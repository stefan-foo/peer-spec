# ADR-004 — The app, not the agent, renders the result for the look-again pass

Status: **Proposed (2026-10-22).** Follows D12 and D14.

## Context

Agents edit designs blind unless they can render them. Providers differ: some can run a browser through commands or
MCP tools, others cannot, and Peer Spec has no tool channel into the providers' turns. Users should see the same
behaviour whatever provider they use.

## Decision

After an Agent turn on a design request completes and changed the design or a file it loaded, the core asks the host
to render the agent's private copy at the request's size; the host captures it; the core posts the image as a message
and starts exactly one follow-up turn. The core owns eligibility, state (`design_checks`), timeouts and recovery; the
host owns rendering and pixels. The pass runs before queued follow-ups and never chains.

## Alternatives

- **Give agents a browser tool** (an MCP server or command): provider-specific, needs network or a local server the
  sandbox may block, and leaves providers without tools behind.
- **Leave it to the user's review**: the user still reviews; this pass catches obvious breakage before review.
- **Repeat until the agent says it is fine**: unbounded cost; one pass is the decided bound.

## Consequences

- One extra model turn per Agent edit on a design while the switch is on (default on).
- A pass that cannot render (no window, timeout, platform) is visible as skipped, never silent.
- Messages need an author that is neither a person nor an agent: a new `Actor::PeerSpec`, a contract change to the
  stored actor, bindings and collaboration events.
- Queued follow-ups wait for the pass without blocking the worker: settling is deferred while a check is pending and
  runs again when it ends. The look-again turn is recorded per run, so it never triggers a pass, also after a restart.
- The look-again turn revises the pending proposal like any follow-up; if that proposal was decided meanwhile, its
  edits form a new one.
