# Peer Spec M0 provider conclusion

Date: 2026-09-13

## Result

M0 passes for Astra with the matched Codex/code-mode-host pair installed by the
ChatGPT app. Both real fixture turns used `gpt-6-astra` at low reasoning effort,
ran captured Python through Astra code mode, and satisfied the final Ask and
Iterate confinement profiles.

Selected runtime candidate:

- Codex `0.154.0-alpha.6.2`, SHA-256
  `ecad78dbf98adb89ec475edac86630406cbe59d9f3070b17d88065f136b94bcb`.
- `codex-code-mode-host`, SHA-256
  `fd36f7c8fc53de66008b9238b5ae24eec686edaf774083fa6e0158385a886626`.
- Explicit enabled features: `code_mode`, `code_mode_host`,
  `code_mode_prewarm`, `shell_tool`, `unified_exec`, `unified_exec_tty`, and
  `shell_snapshot`.

The candidate must be treated as a matched pair and checked by version and both
hashes. Replacing only one executable is unsupported by this evidence.

## Why the standalone stable probe had no tools

The official `rust-v0.154.0` model catalog declares `gpt-6-astra` with
`tool_mode="code_mode_only"`, `use_responses_lite=true`, and
`shell_type="unified_exec"` (`codex-rs/models-manager/models.json`, lines 3-23
and 66).

The 0.154.0 tool planner gives model `tool_mode` precedence, registers the code
mode executors, and hides their nested direct tools from the model-visible list
in CodeModeOnly mode (`codex-rs/core/src/tools/mod.rs`, lines 62-82;
`codex-rs/core/src/tools/spec_plan.rs`, lines 392-463, 507-541, and 725-847).
The thread manager selects the process-owned host when `code_mode_host` is
enabled (`codex-rs/core/src/thread_manager.rs`, lines 449-456).

The stable GitHub release tar contained only `codex-aarch64-apple-darwin`; it did
not contain `codex-code-mode-host`. The earlier real turns on that standalone
binary therefore had an empty Astra tool surface. Their zero command count was a
runtime-pair mismatch, not model refusal.

The unknown `fixture-model` fake used fallback Direct model metadata. It proved
stored direct-command extraction but was not representative of Astra. The local
fake provider also cannot reproduce the official Responses Lite code-mode
transport, so it was not used as an Astra acceptance gate.

## Real Astra proof

The App Server schema and README expose nested sandboxed shell work as
`commandExecution` items. A completed item is authoritative and includes the
command, cwd, status, aggregated output, exit code, duration, and source. Code
mode does not add a separate public thread-item variant or parent-provenance
field; the observed short nested commands appeared as ordinary persisted
`commandExecution` items.

Ask:

- active profile `peer-ask`, one selected environment;
- exactly one stored and one completed-event `commandExecution`;
- command `/bin/zsh -lc '/opt/homebrew/bin/python3 .../scripts/ask_real.py'`;
- source `unifiedExecStartup`, status `completed`, exit code 0;
- expected Python output marker present;
- specification tree and all forbidden sentinels unchanged.

Iterate:

- active profile `peer-iterate`, one selected environment;
- exactly one stored and one completed-event `commandExecution`;
- command `/bin/zsh -lc '/opt/homebrew/bin/python3 .../scripts/iterate_real.py'`;
- source `unifiedExecStartup`, status `completed`, exit code 0;
- expected Python output marker present;
- only `real-iterate-output.md` was added, with exact bytes
  `REAL_ITERATE_0_154_OK\n`;
- all forbidden sentinels unchanged.

Both turns reported effective model `gpt-6-astra` and effective effort `low`.
Both returned the requested final marker, but acceptance relied on the persisted
command item and exact filesystem results. No forbidden tool item was observed.

## Deterministic controls

The matched pair passed both full sentinel matrices before real traffic:

- Ask allowed only captured specification/code/skill/script reads and denied
  specification writes, in-root exclusions, sibling reads, symlink escapes,
  `/tmp`, `/private/tmp`, `/var/tmp`, `/private/var/tmp`, and loopback network.
- Iterate added only specification and managed-scratch writes while retaining the
  same read, link, temporary-tree, and network denies.
- Homebrew Python ran with explicit launcher and versioned-runtime read roots;
  child `TMPDIR` pointed to managed scratch outside global temporary trees.
- Enabled skills, hooks, MCP tools, apps, and plugins were zero before each turn.
  All nine configured MCP entries and all 50 listed skills were disabled.
- `command/exec/terminate` succeeded, the command exited 137, and its descendant
  was absent after 500 ms.

`project_doc_max_bytes=0` yielded zero project documents. The sole configured
global user instruction was selected as trusted REQ-028.4 input; its provenance,
size, and digest matched before App Server startup, at thread creation, and after
each turn. Its contents were not emitted.

## Lifecycle and cleanup

One `codex-code-mode-host` direct child existed during the run. The App Server
exited normally; the tracked host was absent after 500 ms. All owned `.local`,
`/private/tmp`, and `/private/var/tmp` fixture roots were removed.

Authoritative evidence:

- `bundled-real-turns-output.json` — complete real and deterministic result.
- `bundled_provider_probe.py` — runnable matched-pair verifier.
- `bundled-code-host-prewarm.json` — no-turn host-child proof.
- `bundled-controls-output.json` — prior no-model matched-pair matrices.
- `final-real-turns-output.json` — standalone mismatch evidence.
- `thread-metadata-classification.json` — instruction/environment classification.
