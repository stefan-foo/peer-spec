# SPEC-010 design — Claude Code provider

Status: increments 1 (E13) and 2 (E14) are designed, implemented and merged to main (checked against the code on 2026-10-16). This document describes the current design; the history of the first invocation contract and the research behind it was removed. Later increments are not designed.

## 1. Shape

Claude Code is the `ProviderKind::ClaudeCode` variant (stored id `claude`, E11) with its own module `crates/peer-spec-core/src/agent/providers/claude/`. The neutral run, capture, continuity, output and review paths are unchanged; the provider is reached only through `ProviderKind` dispatch (runner, choice, composer, steering, configuration).

| Module | Responsibility |
|---|---|
| `providers/process.rs` | Shared NDJSON process owner, generic over the line type, used by Codex and Claude Code. |
| `claude/executable.rs` | Executable resolution without a shell (saved path, `~/.local/bin`, `PATH`, Homebrew, WinGet links; `claude` + OS suffix only), `claude --version` (the minimum equals `TESTED_VERSION`, now `2.1.296`), `claude auth status` (decodes only `loggedIn`, `authMethod`). |
| `claude/models.rs` | Curated allowlist tested with the tested version: `claude-opus-5-5`, `claude-sonnet-5-5`, `claude-haiku-5-5`; efforts low, medium, high, xhigh, max. |
| `claude/invocation.rs` | Invocation contract 2 and the per-turn `Grant`. |
| `claude/stream.rs` | Output decoding: strict `system/init` and `result`, tolerant otherwise; preview from the `StructuredOutput` tool's partial JSON. |
| `claude/turn.rs` | One turn: refusals, continuity, process, stream, Stop, containment record. |
| `claude/usage.rs` | Usage and rate-limit capture from the run's own stream (SPEC-012). |

## 2. Invocation contract 2

One process per turn, started without a shell in the run's working directory (the agent workspace when the run holds one, else the repository context), `TMPDIR`/`TEMP`/`TMP` in the run scratch:

`claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --permission-mode dontAsk --restricted --strict-mcp-config --model <id> --effort <level> --tools <grant tools> --add-dir <repository root> --add-dir <capture> --append-system-prompt <instructions> --json-schema <output schema> --settings <grant settings> (--session-id <uuid> | --resume <id>)`

Environment: the user's own, plus `DISABLE_TELEMETRY=1` and `DISABLE_ERROR_REPORTING=1`. Never `--bare`, `--dangerously-skip-permissions`, `--no-session-persistence`, `--fallback-model`; no authentication or configuration-location variable is set or removed (REQ-064.5). An explicit `dontAsk` is mandatory because telemetry off otherwise selects the classifier-based `auto` mode.

The `Grant` (SPEC-016) chooses the tools and settings per turn, so a changed setting applies from the next turn, also to a resumed session:

| Grant | Tools | Settings |
|---|---|---|
| Read-only (a run without a workspace, such as a project discussion) | Read, Grep, Glob | deny `Read` rules for the policy's credential locations |
| Edit tools (a run in an agent workspace) | Read, Grep, Glob, Edit, Write | the same deny rules plus one `Edit` allow rule for the workspace; edits elsewhere are refused (a junction, another case, an 8.3 name or another separator spelling of a path outside it is refused) |
| Commands (Allow Claude Code to run commands on, the default) | the edit tools and Bash | with a command sandbox (macOS Seatbelt) Claude Code's sandbox is required, only sandboxed commands run and writes outside the workspace and temporary folders are denied; without one (Windows) Bash is allowed outright and runs unconfined, labelled Not sandboxed |

`--restricted` stays in every grant: it ignores user, project and local settings files (their hooks, MCP servers and `env` blocks), confines the file tools to the working directories and refuses bypass permissions. Managed settings still apply; what they add shows in `system/init` and refuses the turn.

Input: one `user` line with the turn prompt and each `additional_context()` entry as a marked section `<name kind="application|untrusted">…</name>`. A turn in a workspace edits files there and the core derives the proposal from the workspace (SPEC-016); project creation returns every file as `source`.

## 3. Session start and result

`system/init` must report the expected session id, the admitted model id exactly, `permissionMode` `dontAsk`, tools within the grant's tools plus StructuredOutput, an empty `mcp_servers`, only `path: builtin` plugins, and a version at least the minimum. Anything else refuses the turn naming what was found (REQ-065.5, REQ-066.3). Hooks are not reported in `init`; `--restricted` excludes user, project and local hooks, and managed hooks remain an unverified gap.

`result`: `is_error=false` gives `structured_output` (else `result` text) to `FinalOutput::parse`; an error result fails the turn with its subtype and terminal reason.

## 4. Continuity

The fence (`continuity::pending`) is set before the process starts and cleared if the process fails to start or to accept the message. At a verified `init` a new session is bound (`continuity::bind`) with a boundary of provider, contract version, policy version, working directory, repository root and settings digest, then `continuity::acknowledged` records the posted messages. A resumed session must have an equal boundary, else `continuity::refused()`. A context bound to Codex is refused for a Claude turn; the user starts a new agent context explicitly (seeding a new Claude context from the posted discussion, REQ-065.3, is not built).

## 5. Stop and steering

A stop sends `{"type":"control_request","request_id":…,"request":{"subtype":"interrupt"}}`, waits up to 5 s for the error `result`, then the process tree ends through the shared owner. The run settles as Stopped. Steer now reaches a running turn when the session reports message lifecycle events (`msg_lifecycle_v1`); a session that does not has it disabled with the reason (SPEC-016).

## 6. Containment record

`RunContainment::new(ClaudeCode, policy, matrix, integrations)`: file tools DeniedReads and writes confined to the workspace, command rows by grant (Seatbelt-confined on macOS, Not sandboxed on Windows), integrations Disabled, `ProviderEnforced`, `probed: false`. A live deny-read probe for Claude Code does not exist.

## 7. Settings and interfaces

`settings.toml` `[provider.claude]` (`enabled`, optional `executable_path`, `commands`) beside `[provider.codex]` (E12, E14); every provider is optional and a turned-off provider starts no process, discovery or check. `discover_agent` lists every provider's installation as `AgentSetup.providers` (state, executable, version; Claude Code's costs `--version` and `auth status`, about half a second, run once per discovery) and lists Claude models only while it is on. Composer readiness is the allowlist while on, else unavailable; installation and sign-in are also checked when a turn starts (no process from rendering). Admission refuses a Claude model while Claude Code is off with the typed `Unavailable` error.

Tauri: commands `claude_code_settings`, `save_claude_code_settings`, `codex_settings`, `save_codex_settings`, `choose_program_file` (native file dialog); Settings → Agent shows one `ProviderSection` per provider (switch, state with version, program with Find automatically, Choose… and Reset to automatic, models, sign-in guidance); the composer picker keys models by `provider:id`. The native macOS app and the FFI are not maintained and get no Claude Code support.

## 8. Not delivered

Question forms, `$` skills, prompt refinement, compaction, reconciliation, seeding a Claude context from another provider's discussion, caching the version and sign-in checks by binary identity (REQ-069.1; each turn checks again), a live deny-read probe, and macOS and Linux validation. Open proofs behind them: whether project `CLAUDE.md` and skills can load without project hooks (REQ-066.3), skill enumeration, headless compaction (REQ-067.9), a structured reconciliation decision (REQ-067.10), and Windows deny-rule coverage for every category.

## 9. Provider facts and constraints

Verify against the installed version before relying on a detail.

- **Terms (E1, REQ-064).** Running Claude Code inside a product requires accepting Anthropic's Commercial Terms: the binary stays unmodified, no authentication method is removed or restricted, each end user signs in with their own credentials. A product may say in plain text that it runs Claude Code and may not use Anthropic names or logos in product or feature names. Hence Peer Spec never passes `--bare` (it disables subscription sign-in).
- **Enforcement (E3).** The OS sandbox (Seatbelt, bubblewrap) covers shell commands only; file tools, MCP servers and hooks run outside it. On native Windows commands are unsandboxed. Read and Edit deny rules cover the file tools and recognised shell readers, not scripts that open files. `Write(...)` path rules are ignored; `Edit(...)` rules govern writes.
- **Project configuration.** Under `-p`, project hooks, the settings `env` block, `apiKeyHelper` and `.mcp.json` servers take effect without a trust dialog; `--restricted`, `--strict-mcp-config` and `system/init` verification keep them out. Managed settings outrank `--settings`.
- **Models and sign-in (E9).** No model listing exists; the `initialize` control response lists `opus`, `sonnet`, `haiku` with efforts, which fixed the allowlist. `claude auth status` prints JSON with `authMethod` and exits 1 when signed out.
- **Sessions.** `--resume <id>` continues a session; transcripts stay under `~/.claude/projects/` for 30 days by default. `system/init.capabilities` advertises `interrupt_receipt_v1`, `interrupt_cancel_queued_v1` and `msg_lifecycle_v1`.
- **TasteCode reference (E10).** TasteCode (Apache-2.0, TypeScript) runs Codex, Claude Code and Grok. Ideas used: agent engines are separate from model connections; one adapter per protocol family; providers report capabilities and the UI never fakes an unsupported control; provider-specific fields are capability-gated options, not shared thread fields. Only its documents were read; consult its Claude Code adapter as evidence when a proof misbehaves, not as a replacement for the proof.
