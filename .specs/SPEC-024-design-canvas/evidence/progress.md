# SPEC-024 implementation progress

- T1.1 — done — `pwsh scripts/test-core.ps1 -p peer-spec-core -- files:: review:: agent::workspace reader spec_references new_specification` — 207 passed, 0 failed (desktop typecheck not run: no node_modules in the worktree)
- T1.2 — done — `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::source_map` — 8 passed, 0 failed (20 edge-input table cases with served-copy round trip); `cargo clippy -p peer-spec-core --lib --tests` clean for design/
