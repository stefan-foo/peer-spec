# SPEC-010 tasks

Status (2026-10-16 review): increments 1 and 2 done and merged to main; nothing else is authorized. Later Claude Code work landed under other specifications (SPEC-016 agent workspace and Steer now, SPEC-012 usage). Open candidates, none authorized: question forms, `$` skills, prompt refinement, compaction, reconciliation, cross-provider context seeding, a binary-identity cache for the compatibility check, a live deny-read probe, macOS and Linux validation, and the Commercial Terms acceptance.

## Increment 1 (E13) — implemented 2026-10-10

| Task | State | Covers |
|---|---|---|
| T1.1 Extract the shared NDJSON process owner from the Codex transport; Codex unchanged | Done | E2 |
| T1.2 `ProviderKind::ClaudeCode` (`claude`, "Claude Code"), compact and steering unavailable, FFI mapping | Done | E11, SCN-255 |
| T1.3 `[provider.claude]` settings section, workbench read/save/status | Done | E12, REQ-063.1 |
| T1.4 Executable, version and sign-in detection | Done | REQ-063.2, REQ-064.1–2, SCN-186–187, SCN-242 |
| T1.5 Model allowlist through `listed_models`, admission and composer readiness | Done | E9, REQ-065.1–2 |
| T1.6 Invocation contract 1 (now contract 2, design §2), stream decoder, init verification | Done | REQ-064.5, REQ-066.3, REQ-066.5, REQ-068.1, SCN-196, SCN-240–241, SCN-244 |
| T1.7 Turn driver: streaming, resume, Stop by interrupt, containment record, read-only Request edit instructions | Done | REQ-067.1–2, REQ-067.7 |
| T1.8 Portable `fake-claude` and end-to-end tests | Done | REQ-070.1 |
| T1.9 Tauri commands, Settings row, provider-keyed composer picker, bindings | Done | REQ-063.2, REQ-065.2 |
| T1.10 Feature doc entry | Done | — |

Validation (Windows 11, 2026-10-10): the `agent::providers::claude` unit and `fake-claude` end-to-end tests, the desktop bindings and frontend checks passed. A bounded real-provider run (Claude Code 2.1.293) proved login under `--restricted`, resume and the interrupt control request. Not validated: macOS, Linux, managed settings with hooks or MCP (proven with the fake only), a deny-read probe on Windows.

## Increment 2 (E14) — implemented 2026-10-11

| Task | State | Covers |
|---|---|---|
| T2.1 `[provider.codex]` settings (enabled, executable), legacy files read unchanged | Done | E14 |
| T2.2 Typed refusal of a turned-off Codex at every start (admission, dispatch, refinement, skills, containment, composer) | Done | E14, REQ-063.1 |
| T2.3 `AgentSetup.providers`: every provider's installation from the launch and manual discovery; Codex version from `initialize` | Done | E14, REQ-063.2 |
| T2.4 Settings → Agent: one section per provider, native file picker, Reset to automatic | Done | E14 |
| T2.5 Toolbar presentation toggle, Home icon, composer Send and Refine buttons (desktop/DESIGN.md 84) | Done | |

Validation (Windows 11, 2026-10-11): core agent tests, desktop bindings, frontend tests and the `agent-providers`, `settings`, `toolbar`, `home` and `reader` window scenarios passed. Not validated: macOS, Linux.
