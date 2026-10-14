# ADR-001 — Presence is served from memory with its own change notice

Status: **Proposed, 2026-10-15.** Part of SPEC-018. The user approved the direction (trade freshness for resources;
no database reads for presence).

## Context

Presence (open file, repository state, and soon agent activity and typing) reaches the interface through
`ChangeKind::ShareChanged`. That notice carries no payload and also stands for people, join requests and settings.

Every presence change therefore makes each window re-read `share_status` and `replica_status`: 7–10 IPC calls and
10–20 SQL statements, plus broad re-renders (analysis §3). The hosting runtime also polls SQLite about 10 times a
second per share while idle. The host drops presence updates that arrive inside its 200 ms window.

## Decision

- Presence becomes a separate, in-memory concern:
  - a versioned `ChangeKind::PresenceChanged { specification_id, version }`;
  - a `Workbench::presence_status` read served from memory;
  - no presence fields in `share_status` or `replica_status`.
- Presence is never read from or written to SQLite.
- The host keeps the latest value per member instead of dropping updates.
- Agent activity and typing are edge-triggered presence fields behind a negotiated capability. Typing is debounced
  (3 s refresh, 5 s expiry); elapsed time is counted on the receiver.

## Consequences

- Each presence change costs about one in-memory read and a narrow re-render.
- The generated bindings change (fields move from `share_status` and `replica_status` to `presence_status`). The FFI
  must map the new notice to a no-op.
- Presence can be up to about a second late, and a vanished peer can linger up to the idle limit (6 s once expiry is
  implemented).
- A second push channel (a Tauri event per presence change) was rejected: it saves one round trip at the cost of a
  second mechanism and ordering problems with `ShareChanged`.
- Delta messages were rejected: whole states are small and rare.
