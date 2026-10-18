# T6: Claude Code model discovery against the installed program (D7, REQ-140)

A deliberate check of Peer Spec's discovery (`agent/providers/claude/discovery.rs`) against the real installed Claude
Code, after the T5 probe ([t5-claude-initialize-probe.md](t5-claude-initialize-probe.md) on the feature branch).

## Setup

| Item | Value |
|---|---|
| Date | 2026-10-18 |
| Program | `claude` 2.1.296, found by Peer Spec's own resolution (`executable::resolve`), Windows 11 Pro 10.0.26200 |
| Command | `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- preferences::model_visibility real_claude_discovery --include-ignored --nocapture` |
| Test | `agent::providers::claude::discovery::tests::real_claude_discovery` (ignored by default) |
| Invocation | Peer Spec's discovery command (`invocation::discovery_command`): a turn's leading arguments, `--tools Read,Grep,Glob`, `DISABLE_TELEMETRY=1`, `DISABLE_ERROR_REPORTING=1`; one `initialize` request; stdin closed after the answer |
| Working directory | a new empty folder outside any repository, removed afterwards |

No account data was printed or recorded: the decoder never reads the `account` member.

## Result: PASS

`source: Program`, 4547 ms from start to the end of the process tree (the answer, then the process's exit grace).

| Model id (`--model`) | Resolves to | Display name | Levels (program order) | Default (Peer Spec rule) |
|---|---|---|---|---|
| `opus` | `claude-opus-5-5` | Opus | low, medium, high, xhigh, max | high (curated) |
| `claude-fable-5-1[1m]` | `claude-fable-5-1` | Fable | low, medium, high, xhigh, max | medium (not curated) |
| `sonnet` | `claude-sonnet-5-5` | Sonnet | low, medium, high, xhigh, max | high (curated) |
| `haiku` | `claude-haiku-5-5` | Haiku | low, medium, high, xhigh, max | medium (curated) |

The program's `default` row (resolving to `claude-opus-5-5`) was dropped for `opus`, as the mapping rules say.

## Not shown

- What `system/init` reports for a turn started with an alias (`--model opus`) or the `[1m]` variant: a real turn costs
  usage and was not run. Peer Spec accepts either the listed id or its resolved model (`ClaudeModels::reported_ids`),
  so both outcomes pass the session-start check; which one the program reports is unverified.
- macOS; a signed-out program; a cold program catalog.
