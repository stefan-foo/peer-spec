# Session context and provider usage

Status: **Requirements and design proposal written 2026-10-04. Core and desktop `design.md` and `tasks.md`: Increment 1 approved by the user on 2026-10-12 (decisions U1 to U8 in the design). Increment 2 (Compact now) is not authorized.**

The requested outcome is to inspect an agent session's context, compact it explicitly, and see usage limits for providers such as Codex. Originally numbered SPEC-006; renumbered SPEC-012 on 2026-10-05 by the user so that it is delivered after SPEC-008 (Tauri desktop). When implemented, it lands in both the native app and the Tauri app.

- [Requirements](requirements.md): proposed scope and observable acceptance criteria.
- [Design proposal](design-proposals.md): recommended interaction, core ownership, lifecycle, alternatives and verification obligations.
- [Design (core and desktop)](design.md): Increment 1 (read-only meter and limits, no schema change; approved) and Increment 2 (Compact now, schema change), the user decisions, per-provider table and risks.
- [Tasks](tasks.md): checkbox plan with owners and focused validation commands.
- [Protocol evidence](evidence/provider-protocol.md): local Codex schema discovery and the limits of that evidence.

The first delivery targets the maintained Swift macOS application and its existing Codex integration. The user confirmed “Usage meter and known inputs, with unavailable details explicit” on 2026-10-04. “Context” therefore means the last provider-reported token footprint plus known app-supplied inputs and continuity state. A full model-visible prompt viewer is outside this increment: the inspected protocol does not advertise that read contract. Codex-first delivery and the immediate/deferred compaction interaction remain proposals for review.

## Approval sequence

1. Confirm the scope and approve `requirements.md`.
2. Resolve the proposal into `design.md`, including the precise persistence migration and FFI contracts, and obtain design approval.
3. Reread the approved requirements/design and create `tasks.md` with implementation and verification dependencies.
4. Implement only after separate authorization.

`analysis.md` is absent. `design.md` and `tasks.md` cover the Rust core and the Tauri desktop (macOS exposure is a later task); Increment 1 is approved. Investigation and the requested preliminary approach are recorded in the proposal and evidence; they are not approved design decisions. No new ADR is selected at this gate. Later design must reference the existing Rust/native ownership and worker-isolation records without changing their recorded approval status.

The dependency order proposed for later implementation is protocol normalization and persistence → session snapshots → standalone compaction lifecycle → matched FFI/native controls → focused integration and actual-app acceptance. Account-limit reads can be developed separately once their provider identity and snapshot contracts are approved. This is a review sequence, not an authorized task plan.

This change extends SPEC-001's discussion continuity and SPEC-002's worker context controls. Immediate worker compaction is an explicit additional operation; existing Fresh/Compact commands still apply before the next submitted worker request. It introduces no other provider integration, Electron UI change, automatic compaction policy, billing dashboard or account-management action.
