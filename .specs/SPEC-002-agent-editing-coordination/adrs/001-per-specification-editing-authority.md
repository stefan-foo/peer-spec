# ADR-001 — Per-specification editing authority and isolated worker context

Status: **Accepted and implemented, 2026-10-03.** Amended 2026-10-05: restored queues activate automatically on launch (no manual Pause); error holds remain.

## Context

A specification request can update several documents. One application-wide queue blocks unrelated specifications, while filename ownership does not capture cross-document dependencies. Personal Ask history also cannot implicitly become input to a shared specification worker. Existing provider capacity and checked source journals already own process and file authority.

## Decision

Keep scheduling, immutable job input, context and source settlement in Rust. Give each specification its own selected/effective mode, generation and ordered queue. Keep Parallel sessions as default; activate mode changes after existing queued/provider/review/recovery work settles without restart, and activate eligible restored queues on launch while error holds wait for explicit Resume. Share the existing four-provider capacity across independent eligible specification heads.

Single worker uses an isolated specification-owned context and exact explicitly submitted instructions, selected refinement and checked source/receipt evidence. New explicitly submitted ordered work receives bounded originating-chat context at dispatch; choosing a mode alone does not submit context. Older admissions retain their frozen scope until explicitly updated. The worker does not automatically summarize or accept autonomous agent-generated delegations. Personal Ask remains independently bound. Conflict handling and source approval are captured separately, with one scope-limited child turn for opted-in overlap.

## Consequences

- Queue ownership and recovery work across cooperating instances sharing one data directory; external writers still require byte/identity checks.
- Source review and partial acceptance hold the ordered specification without consuming a provider slot or blocking another specification's queue.
- Schema 10 and regenerated typed UniFFI contracts require a matched release; older binaries refuse upgraded state. Schema 9 development databases missing the fairness column are repaired transactionally without deleting retained work.
- Worker reuse can reduce repeated inspection, but its model quality and throughput are unmeasured. Context rotates from verified receipts rather than treating provider memory as source authority.
- Future LAN delegation or automatic discussion summaries require a separate input/publication/authority decision; replicated queue state must not silently invoke a provider.

## Related records

- [Native macOS first](../../SPEC-001-local-macos-workbench/adrs/001-native-macos.md) and [reusable Rust core](../../SPEC-001-local-macos-workbench/adrs/002-reusable-rust-core.md), retaining their existing status.
- [App-owned agent tools](../../SPEC-001-local-macos-workbench/adrs/003-app-owned-agent-file-tools.md), explicitly rejected; shell/scripts remain available within the current scratch write boundary.
- [Design](../design.md), [evidence](../evidence/README.md).
