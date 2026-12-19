---
name: sdd-implement
description: Implement an approved SDD change from its requirements, design, and task plan while keeping code, tests, and planning artifacts aligned.
---

# Implement an SDD Change

Read the [SDD lifecycle](../sdd-new/references/lifecycle.md) before selecting or changing the phase. Read the marker before editing code, record the authorized start, and seal only with the required verification evidence.

Implement one approved change until its tasks are complete or work is genuinely blocked.

## Select and Check Readiness

- Use the change directory named in the request or conversation. Ask for the specification ID if the user has not named one.
- Announce the selected directory and how to override it.
- Treat an explicit `/sdd-implement` request for an unambiguous directory as implementation authorization; do not add a redundant confirmation prompt.
- Reread every existing planning artifact from disk, including task-local ADRs and `gwt.yaml` when present.
- Require testable `requirements.md` and an approved, selected `design.md`. Use `tasks.md` as the worklist when present; for an approved legacy change without one, derive a short visible worklist.
- Stop before coding when a material requirement, design decision, compatibility effect, or responsibility boundary remains unresolved.

Read [implementation phase](../sdd-new/references/lifecycle.md#implementation-phase) before editing implementation code.

## Implement

For each pending task or coherent work item:

1. State the item being implemented.
2. Inspect the owning code and established test conventions.
3. Make the smallest clear change that satisfies the approved design without weakening public contracts, persistence, transaction behavior, or out-of-scope behavior.
4. Add focused tests for the relevant success, failure, boundary, ordering, duplication, retry, or concurrency behavior.
5. Run the narrowest required verification.
6. Immediately mark the task complete only after its full objective and focused verification succeed. Leave partial, failed, blocked, or unverified work unchecked.

Continue until complete or blocked. Pause when implementation reveals a design defect, requires scope beyond the approved artifacts, or would silently narrow specified behavior. Update affected planning artifacts and obtain approval before resuming behavior-changing work.

Keep task-local ADRs `Proposed`. After GWT edits, run `sdd_gwt lint` and `sdd_gwt gaps` if the optional tool is available. Otherwise record both checks as outstanding. Native tests remain the execution authority; manifest checks do not prove semantic equivalence.

## Complete

Report the selected directory, completed and remaining tasks, changed code and tests, verification actually run, artifact updates, compatibility or rollout effects, blockers, and remaining proposed ADRs. Never archive or move the change during implementation.
