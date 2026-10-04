# Electron implementation design selection

The [existing plan](plan.md) is the selected architecture and delivery design for this change. It remains the source for ownership, platform/source/provider proof gates, feature parity and the complete V1 LAN matrix. This entry point does not duplicate or replace it.

## Authorized first increment

On 2026-10-03 the user explicitly invoked `sdd-implement` for this directory, requested incremental implementation with subagents allowed to edit code, and required preservation of the native macOS application and avoidance of risky external libraries.

This turn implements **E1A-01: baseline capture and parity ledger**. Its support tooling uses the Python standard library and installed Git/toolchain commands. It records source/build identities and existing evidence without reading personal app data, launching providers, changing product behavior, or installing dependencies. A complete Swift build and disposable-state launch provide current baseline evidence; feature-specific historical evidence remains distinguished from current observations.

E1A-01 stays incomplete until its full ledger and baseline verification pass. E1A-02 and later work are not part of this turn. Data-root policy, exact Electron/dependency versions, Windows/Linux source authority, provider confinement and content isolation remain decisions/proofs in their existing tasks; this increment does not resolve them or bypass them.

## Compatibility

No public API, source identity, SQLite schema, provider policy, Swift UI or UniFFI contract changes are selected for this increment. Existing local changes are part of the recorded working-tree baseline and must be preserved. Electron support and LAN acceptance remain pending.
