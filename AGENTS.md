# PeerSpec

PeerSpec is a desktop app for writing and reviewing specifications with teammates and coding agents.
Start with the relevant [feature guide](docs/features/README.md), then trace the behavior through its callers and tests.

## Where changes belong

- `crates/peer-spec-core/` owns domain rules, SQLite, files, history and agent execution.
- `crates/peer-spec-desktop/` is the Tauri host. It forwards commands and handles platform integration.
- [desktop/](desktop/README.md) owns the React and TypeScript interface. Use `src/ipc/` for host calls.
- `renderer/` displays documents and messages in a sandbox. Use the renderer protocol for communication with its host.
- See the [plugin SDK](sdk/plugins/README.md) for extensions and the [Android guide](android/README.md) for the companion app.

## Working agreements

- Implement only the requested change. Ask before resolving ambiguity in contracts, persistence, security, agent behavior or scope.
- Read [engineering rules](.agents/engineering.md) for the area you change. Preserve source history, drafts, permissions and explicit failure states.
- Get approval before adding dependencies. Verify upstream ownership, source changes, build scripts, transitive dependencies, licenses and artifact integrity before running new code. Pin versions and record evidence. Stop on unexplained changes or failed checks.
- A commercial tool may qualify for a free plan. Verify and document that the vendor covers PeerSpec’s [license](LICENSE), intended use and redistribution terms for that specific version. Keep the [dependency gate](supply-chain/policy.toml) in force.
- Preserve unrelated work. Use the configured Git identity without extra attribution. Push only on explicit request, including explicit use of the [implement workflow](.agents/skills/implement/SKILL.md).

## Build and test

See [setup](README.md#build-and-run) and [validation](.agents/validation.md) for platform requirements, generated files and test scheduling.
Run the narrowest relevant check after the change. Run one heavy build or test at a time, separate from end-to-end runs.

- Windows core tests use `pwsh scripts/test-core.ps1 -p peer-spec-core <filter>`
- Apple silicon core tests use `./scripts/test-core.sh -p peer-spec-core <filter>`
- From `desktop/`, run `npm run typecheck` and `npm test -- <paths>`

Include a focused regression test for behavior changes. Update the matching feature guide when behavior changes for users.
Report checks run, any failures and exact commands for outstanding checks.
