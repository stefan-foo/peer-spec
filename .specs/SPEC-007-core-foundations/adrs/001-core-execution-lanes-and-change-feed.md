# ADR-001 — Core execution lanes, operations and change feed

Status: **Accepted, 2026-10-05.** Proposed 2026-10-04. Moved from SPEC-004 ADR-002 when the core foundations became SPEC-007, and revised after the 2026-10-04 independent review (REV-9, REV-10, REV-32). Accepted and implemented (approved 2026-10-05).

## Context

The core holds one mutex and IMMEDIATE transactions across file walks, rendering, hashing, Git and provider work (analysis C-01). The UniFFI adapter owns a 2-worker, 16-slot fail-fast executor, scan supersession and error mapping (A-02, C-02). Interfaces poll agent runs every 300 ms, and polling stops after an error until the next load or action (A-04). A second, concurrent interface (SPEC-004) would duplicate and amplify all of this.

## Decision

Move execution policy into the core and make it adapter-neutral:

- Split `Workbench` state: one SQLite writer held only for short transactions, a two-connection read pool, an `Arc` catalog snapshot, a lock-free content-addressed object store, and per-run live state. Slow work follows prepare outside → commit inside with revalidation.
- Fix the lock order as writer → catalog → change feed. Rebuild published snapshots from the database inside the writer section, so concurrent commits cannot lose each other's updates.
- Publish change notices only after commit, carrying the committed version, with sequence numbers and `Resync` on overflow.
- Use core-owned lanes (interactive, mutation, external, control) with bounded back-pressure, `catch_unwind` per job and a control lane that always admits stop and cancel. `NotAdmitted` guarantees the request did not run, and adapters retry it transparently within stated budgets.
- Provide operation IDs with a cancellation registry usable from every interface.
- Deliver the feed to the native app through a UniFFI async long-poll whose future waits in the feed's waker list, not on a lane worker. SPEC-004 delivers it over Tauri channels.
- Adopt a stable error taxonomy including `NotAdmitted`, `Cancelled` and `OutcomeUnknown`.

## Alternatives

- Keeping executors per adapter duplicates policy and lets adapters diverge.
- A UniFFI callback interface for the native app is possible but adds foreign-trait lifetimes; the async long-poll is simpler.
- A generic event bus is excluded by AGENTS.md; the notice enum is closed.
- Publishing a snapshot derived from each scan's own base state is simpler but loses concurrent updates (REV-9).

## Consequences

This is a large refactor of the `lib.rs`, `agent/runner`, `agent/scheduling`, `repository` and `review` call paths, and it needs concurrency tests. Per-specification queue dispatchers (added upstream on 2026-10-04) stay dedicated threads, like run workers. They are woken by commits instead of a 150 ms re-check, and Activity changes are published as `EditingChanged` notices. Swift polling is removed in the same increment. Lock-hold and queue-wait measurements before and after are required evidence and confirm the numeric budgets in REQ-050.9.
