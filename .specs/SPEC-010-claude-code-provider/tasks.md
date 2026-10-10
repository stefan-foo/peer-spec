# SPEC-010 tasks

## Increment 1 (E13) — implemented 2026-10-10

| Task | State | Covers |
|---|---|---|
| T1.1 Extract the shared NDJSON process owner from the Codex transport; Codex unchanged | Done | E2 |
| T1.2 `ProviderKind::ClaudeCode` (`claude`, "Claude Code"), compact and steering unavailable, FFI mapping | Done | E11, SCN-255 |
| T1.3 `[provider.claude]` settings section, workbench read/save/status | Done | E12, REQ-063.1 |
| T1.4 Executable, version and sign-in detection | Done | REQ-063.2, REQ-064.1–2, SCN-186–187, SCN-242 |
| T1.5 Model allowlist through `listed_models`, admission and composer readiness | Done | E9, REQ-065.1–2 |
| T1.6 Invocation contract 1, stream decoder, init verification | Done | REQ-064.5, REQ-066.3, REQ-066.5, REQ-068.1, SCN-196, SCN-240–241, SCN-244 |
| T1.7 Turn driver: streaming, resume, Stop by interrupt, containment record, read-only Request edit instructions | Done | REQ-067.1–2, REQ-067.7 |
| T1.8 Portable `fake-claude` and end-to-end tests | Done | REQ-070.1 |
| T1.9 Tauri commands, Settings row, provider-keyed composer picker, bindings | Done | REQ-063.2, REQ-065.2 |
| T1.10 Feature doc entry | Done | — |

## Validation record — increment 1

Run on Windows 11 on 2026-10-10 (private target dir `peerspec-target-wpK`):

- `cargo build -p peer-spec-core --bin fake-claude --bin fake-codex`, then `cargo test --locked -p peer-spec-core --lib -- agent`: 285 passed, 0 failed, 11 ignored (includes the moved process-owner tests and the Codex suites).
- `cargo test --locked -p peer-spec-core --lib -- agent::providers::claude`: 12 passed (unit and `fake-claude` end-to-end: contract and resume, init refusals, malformed output, Stop, signed out, off and too old).
- `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1 cargo test -p peer-spec-desktop --lib -- bindings`, then `cargo test --locked -p peer-spec-desktop --lib`: 47 passed.
- `cargo check --locked -p peer-spec-ffi`: passed. `cargo fmt --all -- --check`: clean.
- `desktop/`: `tsc --noEmit -p .` clean; `vitest run src/features/settings src/features/composer`: 100 passed; eslint and prettier clean on changed files.

Real provider (deliberate, bounded; Claude Code 2.1.293 signed in with claude.ai; account not printed or stored), using the contract-1 flags from a scratch script:

1. New session with `haiku`, `--restricted`, `--json-schema`, stream-json input: login works under `--restricted`; `init` reported model `claude-haiku-5-5`, `permissionMode` `dontAsk`, tools Glob/Grep/Read/StructuredOutput, no MCP servers, two built-in plugins (`path: builtin`), capabilities including `interrupt_receipt_v1` and `interrupt_cancel_queued_v1`; the model used Glob and Read in an `--add-dir` directory; `result` success with `structured_output` matching the nested `anyOf` schema; partial output arrived as `input_json_delta` of the StructuredOutput tool. 8 s.
2. `--resume <same id>` with `claude-haiku-5-5`: `init` echoed the session; the answer recalled the first turn. 4.9 s.
3. New session, interrupt control request after the first stream event: `control_response` success (`still_queued: []`), then `result` `error_during_execution`, `terminal_reason` `aborted_streaming`, exit 1.

Also read without a model turn: the `initialize` control response lists `opus`, `sonnet`, `haiku` (resolved `claude-*-5-5`) with efforts low…max, which fixed the allowlist.

Not validated: macOS and the Swift app (FFI enum gained `ClaudeCode`; Swift does not switch on it exhaustively, but no Swift build ran), Linux, the real CLI through the Rust driver (only the fake), managed settings with hooks or MCP (SCN-240 is proven with the fake only), whether `Read` deny rules in `//c/...` form match on Windows (no deny-read probe), Desktop UI in the running app (no screenshot run).

## Increment 2 (E14) — implemented 2026-10-11

| Task | State | Covers |
|---|---|---|
| T2.1 `[provider.codex]` settings (enabled, executable), legacy files read unchanged | Done | E14 |
| T2.2 Typed refusal of a turned-off Codex at every start (admission, dispatch, refinement, skills, containment, composer) | Done | E14, REQ-063.1 |
| T2.3 `AgentSetup.providers`: every provider's installation from the launch and manual discovery; Codex version from `initialize` | Done | E14, REQ-063.2 |
| T2.4 Settings → Agent: one section per provider, native file picker, Reset to automatic | Done | E14 |
| T2.5 Toolbar presentation toggle, Home icon, composer Send and Refine buttons (desktop/DESIGN.md 84) | Done | |

Validation (Windows 11, 2026-10-11, private target dir `peerspec-target-wpS`): `cargo test --locked -p peer-spec-core --lib -- agent`: 297 passed, 11 ignored, 1 failed (`codex::diagnostics::trace_is_private_bounded_and_marks_truncation`, a timing-sensitive trace test that passes alone and in a filtered run; unrelated to this increment); the new `provider_settings` and `persistence` tests pass. `cargo test -p peer-spec-desktop --lib` (bindings regenerated, then checked): 47 passed. `cargo check -p peer-spec-ffi` and `cargo fmt --all -- --check`: clean. `desktop/`: `tsc`, eslint and `vitest run src/features/settings src/features/composer src/app src/components` (234 passed) clean. On screen: `node scripts/e2e/run.mjs agent-providers settings toolbar home reader` passed (screenshots in `.build/e2e/`). Not validated: macOS and the Swift app (the FFI maps `AgentSetup` by field and gained nothing), Linux, a real sign-in flow of Claude Code in the running app (it was signed in on the test machine), the file dialog (the harness cannot drive native dialogs).
