# SPEC-010 design — Claude Code provider

Status: increment 1 (E13) designed and implemented 2026-10-10. Later increments are not designed.

## 1. Increment 1 shape

Claude Code is a third `ProviderKind` variant, `ClaudeCode` (stored id `claude`, E11), with its own module `crates/peer-spec-core/src/agent/providers/claude/`. The neutral run, capture, continuity, output and review paths are unchanged; the provider is reached only through `ProviderKind` dispatch (runner, choice, composer, refinement, steering, configuration).

| Module | Responsibility |
|---|---|
| `providers/process.rs` | Shared NDJSON process owner, extracted unchanged from `codex/transport/process.rs` and made generic over the line type. Codex builds its `app-server --stdio -c ...` command and passes it in; behavior and bounds are unchanged. |
| `claude/executable.rs` | Executable resolution without a shell (saved path, `~/.local/bin`, `PATH`, Homebrew, WinGet links; `claude` + OS suffix only), `claude --version` (minimum `2.1.293`), `claude auth status` (decodes only `loggedIn`, `authMethod`). |
| `claude/models.rs` | Curated allowlist tested with 2.1.293: `claude-opus-5-5`, `claude-sonnet-5-5`, `claude-haiku-5-5`; efforts low, medium, high, xhigh, max. |
| `claude/invocation.rs` | Contract 1 command line and environment (below). |
| `claude/stream.rs` | Output decoding: strict `system/init` and `result`, tolerant otherwise; preview from the `StructuredOutput` tool's partial JSON (`output::preview`). |
| `claude/turn.rs` | One turn: refusals, continuity, process, stream, Stop, containment record. |

## 2. Invocation contract 1

One process per turn, current directory and `TMPDIR`/`TEMP`/`TMP` = run scratch:

`claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --permission-mode dontAsk --restricted --strict-mcp-config --model <id> --effort <level> --tools Read,Grep,Glob --add-dir <spec dir> --add-dir <repo root> --add-dir <capture> --append-system-prompt <policy instructions> --json-schema <capture output schema> --settings {"permissions":{"deny":[Read(//p), Read(//p/**) per denied location]}} (--session-id <uuid> | --resume <id>)`

Environment: `DISABLE_TELEMETRY=1`, `DISABLE_ERROR_REPORTING=1`; nothing else changed. Never `--bare`, `--dangerously-skip-permissions`, `--no-session-persistence`, `--fallback-model`.

Input: one `user` line with the turn prompt and each `additional_context()` entry as a marked section `<name kind="application|untrusted">…</name>`. Request edit uses a Claude variant of the action text (`ProviderKind::stages_files() == false`): replacements or `after_source`, never `staged_file`; project creation returns every file as `source`.

## 3. Session start and result

`system/init` must report the expected session id, the admitted model id exactly, `permissionMode` `dontAsk`, tools within Read/Grep/Glob/StructuredOutput, an empty `mcp_servers`, only `path: builtin` plugins, and a version at least the minimum. Anything else refuses the turn naming what was found (REQ-065.5, REQ-066.3). Hooks are not reported in `init`; `--restricted` excludes user, project and local hooks, managed hooks remain an unverified gap.

`result`: `is_error=false` gives `structured_output` (else `result` text) to `FinalOutput::parse`; an error result fails the turn with its subtype and terminal reason.

## 4. Continuity

The fence (`continuity::pending`) is set before the process starts and cleared if the process fails to start or to accept the message. At a verified `init`: a new session is bound (`continuity::bind`) with a boundary `{provider, contract, policy_version, working_directory, repository_root, settings_digest}`, then `continuity::acknowledged` records the posted messages. A resumed session must have an equal boundary, else `continuity::refused()`. A context bound to Codex is refused for a Claude turn (existing provider check); seeding a new Claude context from the posted discussion (REQ-065.3) is a later increment.

## 5. Stop

A stop sends `{"type":"control_request","request_id":…,"request":{"subtype":"interrupt"}}`, waits up to 5 s for the error `result`, then the process tree ends through the shared owner. The run settles as Stopped.

## 6. Containment record

`RunContainment::new(ClaudeCode, policy, matrix, integrations)`: file tools DeniedReads and ScratchOnlyWrites, integrations DisabledIntegrations, all `ProviderEnforced`, `probed: false`; no shell rows; MCP servers, plugins and web search Disabled. The live deny-read probe for Claude Code is deferred.

## 7. Settings and interfaces

`settings.toml` `[provider.claude]` (`enabled`, optional `executable_path`), written only when not default (E12). Workbench: `claude_code_settings`, `save_claude_code_settings`, `claude_code_status(cancellation)`; `discover_agent` lists Claude models only while it is on; `configure_agent` accepts a Claude default model while it is on. Composer readiness is the allowlist while on, else unavailable; installation and sign-in are checked when a turn starts (no process from rendering). Admission refuses a Claude model while Claude Code is off.

Tauri: commands `claude_code_settings`, `save_claude_code_settings`, `claude_code_status`; Settings → Agent has a Claude Code row (switch, optional path, Check, state); the composer picker keys models by `provider:id`. The FFI maps `ProviderKind::ClaudeCode`; the Swift app is not updated in this increment.

## 8. Not yet

Steering (`ProviderKind::steer_turn() == Unavailable`, refused with a notice), question forms, `$` skills, prompt refinement, compaction, reconciliation, usage reporting, write tools, caching the version and sign-in checks by binary identity (REQ-069.1; each turn checks again, about 0.6 s), a Codex on/off switch, Swift UI.

## 9. Optional providers (increment 2, E14)

Core: `CodexSettings { enabled, executable_path }` in `[provider.codex]`, always written beside `[provider]` (whose `executable_path` stays as a mirror for older builds and is not read for resolution once the section exists). `persistence::codex_executable` is the one place that resolves the Codex executable from these settings (saved path, else detection); `settings_at`, discovery, containment, skills and the composer use it. `save_configuration` pins an `executable_path` only when it names another executable than the one resolved, so choosing a model never pins a detected Codex. `Workbench::codex_settings` and `save_codex_settings` mirror Claude Code's pair. `codex::executable::require_enabled` is the single refusal (`Unavailable`, "Codex is turned off ..."); it guards admission (`PreparedChoice::resolve`), `configure_agent`, the runner's dispatch of a queued job, prompt refinement, skill discovery and mention validation, and the containment read; the composer reports `ProviderUnavailable` (no provider on, or a turned-off Codex) without a new wire reason, so the FFI is unchanged.

`discover_agent` skips a turned-off Codex entirely (no resolution, process or cache write) and reports `providers: Vec<ProviderStatus>` (`provider`, `enabled`, `executable_path`, `version`, `InstallState`; `ClaudeCodeState` and `ClaudeCodeStatus` became `InstallState` and `ProviderStatus`). Codex's version comes from the `userAgent` of its `initialize` response, so detection costs no extra process; Claude Code's costs `--version` and `auth status` (about half a second), run once per discovery. The Tauri command `claude_code_status` was removed (Settings reads `providers`); `codex_settings`, `save_codex_settings` and `choose_program_file` (native file dialog, `rfd`) were added.

Interface: Settings → Agent shows one `ProviderSection` per provider. Not covered: caching the checks by executable identity (the launch discovery already runs them in the background), a Swift UI.
