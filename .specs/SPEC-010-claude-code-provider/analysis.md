# SPEC-010 analysis — Claude Code provider research

Status: **Research record, 2026-10-04; corrected the same day with the findings of the [independent review](../REVIEW-SPEC-004-SPEC-006.md) (REV-3–7, REV-16–19, REV-34, REV-35).** This is desk research of Anthropic's public documentation (`code.claude.com/docs`, `platform.claude.com/docs`). No Claude Code process was run. Items marked **Verify** must be confirmed against the installed version in the design's first proof. Documentation is paraphrased, not quoted; the source page is named for each fact.

## Documented facts used by the requirements

| Topic | Fact | Source |
|---|---|---|
| Headless use | `claude -p` runs non-interactively. `--output-format json` / `stream-json` and `--include-partial-messages` stream token deltas. The final `result` message carries session ID, usage and cost. `--input-format stream-json` accepts streamed user messages. | code.claude.com/docs/en/headless |
| Streamed input | Messages sent while a turn runs are queued and processed in order, with the ability to interrupt. A queued message starts a new turn. `system/init.capabilities` advertises interrupt support (`interrupt_receipt_v1`, `interrupt_cancel_queued_v1`). | Streaming-input and CLI reference pages |
| Capabilities | `system/init` reports `capabilities` from v2.1.205; `--permission-prompts` exists from v2.1.259. | code.claude.com/docs/en/headless |
| Sessions | `--resume <session-id>` and `--continue` resume sessions. Transcripts are kept under `~/.claude/projects/` for 30 days by default. `--no-session-persistence` exists for print mode but would prevent resuming. | Headless and data-usage pages |
| Structured output | `--json-schema` with `--output-format json` returns `structured_output`. | code.claude.com/docs/en/headless |
| Interruption | SIGINT ends the current turn gracefully; SIGTERM terminates. | code.claude.com/docs/en/headless |
| Permission prompts in print mode | With `-p`, permission prompts go to the Agent SDK host or to a `--permission-prompt-tool`; with neither they are denied. `--permission-prompts none` removes the question tool, and `dontAsk` denies it even with an allow rule. The stream-json control protocol (`control_request` / `can_use_tool`) is visible only in SDK internals and community code. | Headless and permission-modes pages |
| Permission modes | Without an explicit `--permission-mode`, `-p` starts in `default` when feature flags are fetched. On v2.1.285+ with telemetry off it starts in `auto`, which sends parts of the transcript to a classifier model. | Permission-modes page |
| Settings per run | `--settings <file-or-json>`, `--setting-sources`, `--tools`, `--allowedTools`, `--permission-mode`, `--mcp-config`, `--strict-mcp-config`, `--add-dir`. Permission rules support deny patterns such as `Read(~/.ssh/**)`. `Write(...)` and `NotebookEdit(...)` path rules are ignored; `Edit(...)` rules govern writes. | Headless, settings and permissions pages |
| What loads before trust | Under `-p`, project hooks, the settings `env` block, `apiKeyHelper` and `.mcp.json` servers take effect without a trust dialog. Documented mitigations: `--setting-sources user`, `--settings '{"disableAllHooks": true}'`, `--strict-mcp-config`, `disabledMcpjsonServers`. The project `env` block still applies under `--bare`. Managed settings outrank `--settings`. Skills from added directories load through the project setting source. | Permissions page, section on what runs before trusting a folder |
| Bare mode | `--bare` skips hooks, MCP, skills, plugins, memory and `CLAUDE.md`, and disables OAuth/keychain sign-in (API key only). Anthropic states it will become the default for `-p` in a future release. | code.claude.com/docs/en/headless |
| Sandbox scope | The OS sandbox (Seatbelt on macOS, bubblewrap on Linux) covers shell commands only. File tools, MCP servers and hooks run outside it, so a sandbox `denyRead` entry does not stop the Read tool. On native Windows, commands run unsandboxed. Default sandbox writes are the working directory, temporary directories and added directories; `allowWrite` and `denyWrite` exist. | code.claude.com/docs/en/sandboxing |
| Deny-rule coverage | Read and Edit deny rules cover the file tools and recognised shell commands (for example `cat`, `head`, `sed`, redirections), but not `grep -r` or scripts that open files. `permissions.blockReadsOutsideWorkingDirectories` exists. | Permissions page |
| Models | There is no `--list-models` and no programmatic model listing. Availability depends on the plan. `--model` and `--effort` exist. Automatic fallback exists through `--fallback-model`. | CLI reference; model-configuration page |
| Sign-in check | `claude auth status` prints JSON including `authMethod` and exits 1 when signed out. | CLI reference |
| Installation | There are native installers for Windows, macOS and Linux. Native installs auto-update in the background through a launcher symlink. npm installs are native binaries behind npm shims. | code.claude.com/docs/en/setup |
| Telemetry | `DISABLE_TELEMETRY` and `DISABLE_ERROR_REPORTING`. `DISABLE_TELEMETRY` also disables feature-flag evaluation, and the Monitor tool is unavailable with it. `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` also disables auto-update, so Peer Spec does not set it. | Data-usage and tools-reference pages |
| Legal position | Running Claude Code inside a product requires accepting Anthropic's Commercial Terms, on conditions: the binary stays unmodified; the product does not remove, disable or restrict any authentication method built into it; each end user authenticates with their own credentials. The terms do not prevent an end user from signing in to the unmodified binary with their own Claude subscription, including when a platform hosts Claude Code. Products must not offer claude.ai login or route subscription credentials for their users. | code.claude.com/docs/en/legal-and-compliance; agent-sdk overview |
| Branding | A product may say in plain text that it runs Claude Code, but may not use Anthropic names or logos in product or feature names. | code.claude.com/docs/en/legal-and-compliance |

## Constraints that shaped the decisions

1. **Credentials and terms (E1, REQ-064).** The legal position is documented, so the earlier open proof is closed. What remains is a business action: Peer Spec accepts the Commercial Terms and keeps written confirmation. Because a product must not restrict an authentication method, Peer Spec never passes `--bare` and never alters authentication or configuration-location environment (REQ-064.5).
2. **Bare mode conflicts with subscription users.** `--bare` gives isolated runs but disables subscription sign-in and would breach the authentication condition. Isolation therefore comes from the invocation contract plus `system/init` verification (REQ-066.3, REQ-066.5). When `-p` becomes bare by default, the compatibility check must detect it (REQ-064.5).
3. **No redistribution (E2).** Users install Claude Code; Peer Spec detects and launches it. No Node runtime is needed because the CLI is driven directly.
4. **Enforcement is per tool class (E3).** Claude Code's file tools are never OS-sandboxed. On Windows its shell commands are not sandboxed at all, and deny rules miss unrecognised readers, so the shell tool is unavailable there (REQ-066.2).
5. **Telemetry changes defaults (E6).** Turning telemetry off also turns off feature flags, which on recent versions changes the print-mode default to the classifier-based `auto` mode. An explicit `--permission-mode` is therefore mandatory (REQ-066.5).

## Candidate invocation contract v1

This is the starting point for the design. Each line is **Verify** until the design's first proof confirms it on the minimum and current versions.

| Part | Candidate |
|---|---|
| Mode | `-p --input-format stream-json --output-format stream-json --include-partial-messages` (plus `--verbose` if stream-json output requires it) |
| Permission mode | `--permission-mode dontAsk`: anything not explicitly allowed is denied, including the question tool (E8) |
| Setting sources | `--setting-sources user`, so project settings, project hooks and the project `env` block are excluded. User hooks are disabled with `--settings` `disableAllHooks: true`. |
| MCP | `--strict-mcp-config` with no `--mcp-config` |
| Tools | `--tools` limited to Read, Grep, Glob, Edit (and Write if needed), plus Bash on macOS and Linux only. WebFetch and WebSearch are added only when the user enables web search. |
| Permission rules (`--settings`) | Allow `Edit(<scratch>/**)`. Deny `Read(<path>/**)` for every deny-list entry. Under D5b, reads are limited to the scope (open proof 11). |
| Sandbox (`--settings`, macOS and Linux) | Enabled; `denyRead` for the deny list; writes limited to scratch and temp; no allowed network domains |
| Working directory | The run's scratch directory (REQ-067.1) |
| Model | `--model <id>` from the allowlist; `--effort <level>` where supported. Never `--fallback-model`. |
| Context | `--resume <session-id>` for continuing context. `--append-system-prompt` carries the policy description and the structured question/result protocol. |
| Environment | The user's environment, unchanged for authentication and configuration location, plus `DISABLE_TELEMETRY=1`, `DISABLE_ERROR_REPORTING=1` and `TMPDIR`/`TEMP`/`TMP` set to scratch |
| Never passed | `--bare`, `--dangerously-skip-permissions`, `--no-session-persistence`, `--fallback-model`. `--permission-prompt-tool` only if the control-protocol proof selects it. |
| Expected `system/init` | No MCP servers, plugins or hooks. Tools are a subset of the contract. Model equals the admitted model. Permission mode is `dontAsk`. `capabilities` contains every string relied on. Anything else refuses the turn (REQ-066.3). |

## Open proofs for the design

| # | Question | Requirement | Status after the review |
|---|---|---|---|
| 1 | Which interrupt capabilities are advertised, and how does a queued message after an interrupt behave in the same session? | REQ-067.3 | Behavior documented as queue-then-new-turn; **Verify** the interrupt receipt per version. |
| 2 | Can the turn end with structured questions in stream-json mode, either with `--json-schema` or a validated delimited block in the final message? Is the control protocol for the question tool usable behind feature detection? | REQ-067.4 | End-and-resume selected; the control protocol is an opt-in proof. |
| 3 | Can project `CLAUDE.md` and project skills load while project hooks, MCP servers and `env` stay excluded (for example with `--add-dir` plus sandbox `denyWrite` and `Edit` denies on the added directory)? | REQ-066.3 | Open. The fallback (Peer Spec supplies the context itself) is defined. |
| 4 | Model listing and effort in headless mode | REQ-065 | Closed: no listing exists, so a curated allowlist is used (E9). **Verify** `--effort` per model. |
| 5 | How are available skills enumerated and explicitly invoked headlessly? | REQ-067.5 | Open; Peer Spec's own skill discovery is the fallback. |
| 6 | How stable and versioned is the stream-json schema, and which `capabilities` strings are relied on? | REQ-069 | Open; minimum version at least v2.1.205. |
| 7 | Does a scratch working directory with `Edit` rules and `dontAsk` keep every write inside scratch, for file tools and for sandboxed shell? | REQ-067.1 | Mechanism defined; **Verify**. |
| 8 | Telemetry variables and their side effects | REQ-068 | Closed by documentation; side effects accepted (E6). |
| 9 | Executable discovery per installer (native, Homebrew, WinGet, npm), and resolution of the launcher link to the resolved binary | REQ-063 | Open. |
| 10 | Anthropic's position on commercial products launching a user's own signed-in installation | REQ-064.3 | Closed by documentation. The remaining gate is Commercial Terms acceptance with written confirmation. |
| 11 | Under D5b scoped reads, can reads be limited to the repository, specification and skill roots while the working directory is scratch, without granting writes to those roots? | REQ-066.1 | Open; needed only if SPEC-008 P1 selects D5b. |
| 12 | On Windows: is the shell tool removed by `--tools` without side effects, and do file-tool deny rules hold for every deny-list category? | REQ-066.2 | Open. |
| 13 | Does `system/init` report hooks and managed-setting origins clearly enough to detect them? | REQ-066.3 | Open. If not, the managed-settings check uses a known-hook probe. |
| 14 | Can a headless, resumed Claude Code session be compacted on request, and does the streamed protocol report a correlated, completed compaction that Peer Spec can tell apart from automatic compaction? | REQ-067.9 | Open, added 2026-10-05; not researched yet. Until it passes, Compact is unavailable for Claude Code. For comparison, Codex uses `thread/compact/start` with correlated turn and item events (upstream `agent/runner/context.rs`). |
| 15 | Can the reconciliation decision use the same structured-result path as proof 2 (`--json-schema` or a validated block), in the same turn as the proposed edits? | REQ-067.10 | Open, added 2026-10-05. The fallback treats a missing decision as InsufficientEvidence. |
| 16 | Which token-usage and context-window values does the streamed `result` message report per turn, and are rate-limit states reported without a separate process? | REQ-068.4 | Open, added 2026-10-05; not researched yet. Unreported values stay unavailable. For comparison, Codex reports `thread/tokenUsage/updated` with a nullable `modelContextWindow` (upstream `SPEC-012-session-context-provider-usage/evidence/provider-protocol.md`). |

## Dependency on SPEC-008 and SPEC-007

SPEC-010 needs these deliverables first:

- From SPEC-007: provider-neutral run, answer, question, steering and proposal types; `ModelRef { provider, model_id }`; the change feed for streaming; per-turn choices; the parity ledger.
- From SPEC-008: the shared probe helper with per-tool-class checks and the enforcement matrix; the portable fake-provider test pattern; process-tree ownership on all three OSes; run and queue leases on all three OSes (REQ-073.6); the provider-neutral editing types and the `compact_context` capability (REQ-062.3, design §5.6).
- From upstream (already implemented for Codex, SPEC-002-agent-editing-coordination): editing modes, the durable queue and dispatcher, worker context rotation and receipts, conflict policies and reconciliation requests. SPEC-010 adds no scheduling behavior; it supplies the Claude Code side of each provider mechanism.
