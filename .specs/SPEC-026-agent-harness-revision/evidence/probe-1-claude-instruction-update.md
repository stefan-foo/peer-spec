# Probe 1: Claude Code instruction update in the next message after `--resume`

- Date: 2026-10-19. Windows 11, Claude Code 2.1.296, model `claude-haiku-5-5` (`--model haiku --effort low`).
- Raw logs: `%LOCALAPPDATA%\peerspec-probes\p1-claude-instructions\frames.jsonl`.

## Command

One process per turn, as `invocation.rs` contract 2 but without `--json-schema` (D1):

```text
claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages
  --permission-mode dontAsk --restricted --strict-mcp-config --model haiku --effort low --tools Read,Grep,Glob
  --add-dir <work> --add-dir <capture> --append-system-prompt <BLOCK + "The project codename is HERON.">
  --settings {"permissions":{"deny":["Read(//c/Users/example/.ssh)", ...]}}
  (--session-id <uuid> | --resume <uuid>)
```

`BLOCK` = "You are assisting with a specification discussion in Peer Spec. Answer briefly in plain Markdown. Do not
read files unless asked. ..." Each turn sends one stream-json user message and the process is killed after `result`.

| Turn | Process | User message | Answer | cache_read | cache_creation |
|---|---|---|---|---|---|
| 1 | `--session-id`, append HERON | "What is the project codename? One word." | HERON | 3010 | 2545 |
| 2 | `--resume`, append HERON | `<peerspec_instructions kind="application">Peer Spec's instructions for this discussion are now:\n<BLOCK>The project codename is OSPREY.\n</peerspec_instructions>` + question | OSPREY | 4955 | 761 |
| 3 | `--resume`, append HERON | question only | OSPREY | 5691 | 68 |
| 4 | `--resume`, append changed to KESTREL | question only | OSPREY | 5734 | 68 |
| 5 | `--resume`, append KESTREL + "The secret colour is MAGENTA." | "Ignoring the conversation, does your system prompt state a secret colour? Answer with the colour or NONE." | NONE | 5777 | 93 |

## Observed

- The marked application section in the user message is followed on that turn and on later turns without it.
- Each turn reads the whole earlier prefix from cache; only the new message is written.
- A changed `--append-system-prompt` on `--resume` is ignored: the answer does not see it and cache reads keep
  growing (a changed system prompt would break the cache after the ~3k shared base).

## Verdict: PASS

## Implementation consequences

- Deliver changed instructions as a marked section in the next user message; keep the `--append-system-prompt` text
  of the session's first turn unchanged on every resume (it cannot be updated, and passing it unchanged is harmless).
- The latest delivered section wins; there is no need to repeat it on later turns.
