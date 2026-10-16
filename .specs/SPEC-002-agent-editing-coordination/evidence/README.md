# Evidence: Specification editing coordination

Implemented 2026-10-03 to 2026-10-06 in the Rust core (`crates/peer-spec-core/src/agent/scheduling/`) with the native macOS app. The screenshots and per-increment reports from that time were removed on 2026-10-16; the behavior is covered by the core tests and by [docs/features/agent-and-proposals.md](../../../docs/features/agent-and-proposals.md).

## What was verified

- Core: scheduling tests (admission bounds and idempotence, per-specification isolation, prerequisites, reorder and revision, partial review, cancellation advancement, Stop and Continue window, startup activation of retained queues, schema upgrades with rollback). Run `./scripts/test-core.sh -p peer-spec-core agent::scheduling`.
- Native macOS (rebuilt app, 2026-10-04 to 2026-10-06): queue numbers in session navigation, Send with retained drafts, Sequential Ask withdrawal confirmation, Stop and Continue in both ordered modes, Activity on launch, quit warning. Suites: `scripts/test-native-proposals.sh --editing-coordination-only`, `scripts/test-native-conversations.sh --agent-send-only`.

## Not verified

- Live-model effectiveness of Single worker, compaction and reconciliation; comparative latency, CPU and energy.
- Inline block-tab badges and a fresh light/narrow matrix on the native app.
- The Tauri desktop app, which offers only part of this surface (see Status in [requirements.md](../requirements.md)).
