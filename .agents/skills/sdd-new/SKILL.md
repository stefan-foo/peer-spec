---
name: sdd-new
description: Create a reviewable, implementation-ready SDD change under the repository's specification root without implementing code.
---

# Plan an SDD Change

Read the [SDD lifecycle](references/lifecycle.md) before selecting or changing the phase. Create the marker before drafting. When a user commissions multiple drafts for later review, keep each at requirements and distinguish candidate design from accepted decisions.

Create the complete planning set for one change, then stop before implementation. This skill authorizes planning artifacts only, even when the original request also asks for implementation. A later `/sdd-implement` invocation starts implementation.

## Select the Change

- Use the SDD root documented by the repository. Otherwise prefer an existing `.specs/`, then `specs/`, `docs/specs/`, or `.docs/specs/`; create `.specs/` only when none exists.
- Name a new directory `<task-id>-<feature-name>`. Infer the task ID only from reliable request or repository context. Ask when it is uncertain or already used.
- If the request identifies an existing change, follow its lifecycle and revise only the authorized artifacts. Do not create a duplicate.
- Do not initialize or manage an OpenSpec store unless the user separately requests native OpenSpec interoperability.

## Build the Planning Set

1. Clarify ambiguity that materially affects scope, observable behavior, compatibility, persistence, security, or acceptance criteria.
2. Inspect relevant source, tests, configuration, documentation, architecture, and nearby specifications before drafting. Distinguish observed behavior from assumptions.
3. Write `requirements.md`. Read [requirements phase](references/lifecycle.md#requirements-phase) before this phase.
4. Write `analysis.md` only when investigation is needed. Read [analysis phase](references/lifecycle.md#analysis-phase) before this phase.
5. After requirements approval, write one selected approach in `design.md`. Read [design phase](references/lifecycle.md#design-phase) before this phase.
6. Put qualifying new architecture decisions in task-local `adrs/` as `Proposed`; link accepted global decisions instead of copying them.
7. After design approval, write `tasks.md`. Read [tasks phase](references/lifecycle.md#tasks-phase), reread the approved requirements and design from disk, and cover every implementation and verification obligation.
8. Add `gwt.yaml` only when behavior is costly to reconstruct. Preserve stable IDs. If the optional `sdd_gwt` tool is available, run its `lint` and `gaps` checks. Otherwise report both checks as outstanding.

Dependencies enable later artifacts; they do not justify drafting against stale content. Reread completed dependencies from disk before creating each dependent artifact. Preserve repository-defined approval gates.

## Complete

Verify every created path and report the change directory, artifacts, proposed ADRs, assumptions, unresolved questions, task dependencies, and current approval state. Do not implement code or silently advance past an unresolved gate.
