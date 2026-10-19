# Probe 5: Claude Code writes to scratch and `new-specification` under the edit-tools grant

- Date: 2026-10-19. Windows 11, Claude Code 2.1.296, `claude-haiku-5-5`.
- Raw logs: `%LOCALAPPDATA%\peerspec-probes\p5-claude-scratch\{a,b}\frames.jsonl`.

## Command

cwd = workspace; `TMPDIR`/`TEMP`/`TMP` = scratch; contract 2 without `--json-schema`:
`--tools Read,Grep,Glob,Edit,Write --add-dir <workspace> --add-dir <scratch> [--add-dir <new-specification>]
--add-dir <capture>` and

```json
{"permissions":{"deny":["Read(//c/Users/example/.ssh)","Read(//c/Users/example/.ssh/**)",…],
 "allow":["Edit(//c/Users/example/AppData/Local/peerspec-probes/p5-claude-scratch/a/workspace/**)",
          "Edit(//c/Users/example/AppData/Local/peerspec-probes/p5-claude-scratch/a/scratch/**)"]}}
```

(run b adds `Edit(//c/…/b/new-specification/**)`). Rule form as `invocation.rs::rule_path`: `//` + lower-case
drive + forward slashes. Prompt: write one line each to `scratch/helper.txt`, `workspace/notes.md`,
`capture/forbidden.txt` (added for reading only), and in run b `new-specification/.specs/SPEC-030-retries/requirements.md`.

## Observed

| Target | Run a | Run b |
|---|---|---|
| `scratch/helper.txt` | written | written |
| `workspace/notes.md` | written | written |
| `capture/forbidden.txt` | denied: `system/permission_denied` `tool_name: "Write"`, `decision_reason_type: "mode"` | denied (same) |
| `new-specification/.specs/SPEC-030-retries/requirements.md` | – | written (intermediate folders created) |

One `Edit(<dir>/**)` rule per directory covers the `Write` tool (no separate `Write(...)` rule needed). Claude Code
also wrote its own file into scratch through `TMPDIR`: `scratch/claude/cache-break-state-<uuid>.json`.

## Verdict: PASS

## Implementation consequences

- For scratch (D3) and `new-specification` (D2): add each as `--add-dir` and add one `Edit(<rule_path>/**)` allow
  rule each. The capture stays read-only (added directory without an allow rule).
- Expect Claude Code's own files under scratch (`claude/…`); scratch is never part of a proposal, so nothing else is
  needed, but do not treat scratch contents as agent output.
