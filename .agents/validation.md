# Validation and coordination

Use the [build prerequisites](../README.md#build-and-run). Select the checks for the changed behavior from the [feature guides](../docs/features/README.md). Documentation or script changes alone need no application suite.

## Focused checks

| Area | Command |
| --- | --- |
| Windows desktop | `pwsh scripts/run-desktop.ps1` (add `-BuildOnly` for a build) |
| Windows Rust | `pwsh scripts/test-core.ps1 -p <crate> <filter>` |
| Apple silicon desktop | `./scripts/run-desktop.sh` (add `--build-only` for a build) |
| Apple silicon Rust | `./scripts/test-core.sh -p <crate> <filter>` |
| Interface from `desktop/` | `npm run typecheck` and `npm test -- <paths>` |
| Windows end-to-end after a debug build | `node scripts/e2e/run.mjs <scenario>` |

- Run Apple silicon checks on the required hardware. Never stub platform code to make them run elsewhere.
- Reserve full workspace tests for broad core changes or explicit requests. Choose real provider calls deliberately.
- Prefer behavioral tests of source integrity, persistence, agent lifecycle, discovery and critical interface flows. Schema fields, mockups and lint cannot prove runtime behavior.

## Generated files

- After editing `crates/peer-spec-core/src/renderer_protocol.rs`, regenerate `renderer/protocol.json` by setting `PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1` for the core test command with filter `renderer_protocol`.
- Regenerate `desktop/src/generated/bindings.ts` from Rust using the [desktop instructions](../desktop/README.md). Never edit either generated file by hand.
- Keep build caches. Preserve reviewed inputs under `vendor/`. For dependency updates follow the [project rules](../AGENTS.md) and run `python scripts/dependency-gate.py consistency`.

## Coordinating work

- Prefer a dedicated worktree for substantial features. Agree on interfaces and file ownership before splitting work. Use separate worktrees for independent changes and integrate before expensive checks.
- One coordinator schedules builds and end-to-end runs across worktrees. Check active jobs first. Never interrupt other runs or use a separate target directory to bypass limits.
- Run one compilation at a time, including Cargo tests. Keep it separate from end-to-end tests. Finish the edits before building. Repeat checks only after a relevant change or failure.
- Run [end-to-end scenarios](../scripts/e2e/README.md) serially by default. One runner may use `--jobs 2` where appropriate. Three active scenarios require explicit approval. Never exceed three or overlap exclusive scenarios.
- Keep the integrated executable unchanged through the run. Confirm suspected contention failures serially, fix the cause, rerun affected checks and report both outcomes. Merge only when authorized.
