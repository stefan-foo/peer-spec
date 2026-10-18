# Probe 2: Codex per-turn instruction update

- Date: 2026-10-19. Windows 11, codex-cli 0.160.0 `app-server` (stdio JSON-RPC, `experimentalApi: true`), model
  `gpt-6-luna`, effort `low`, overrides `-c model_reasoning_effort="low" -c web_search="disabled"`.
- Raw logs: `%LOCALAPPDATA%\peerspec-probes\p2-codex-instructions\`, `p2b-codex-variants\` (frames.jsonl); rollouts
  `~/.codex/sessions/2026/10/19/rollout-*-01a15144-831e-…`, `…-01a15145-8dbd-…` (A), `…-01a15145-ae15-…` (C).
- Side finding: the user's configured default model `gpt-6-astra` is rejected for a ChatGPT account (HTTP 400,
  `turn/completed` status `failed`); `model/list` reports `gpt-6-luna` as default. Peer Spec passes the model explicitly.

## Schema (generated with `codex app-server generate-json-schema --experimental`)

`TurnStartParams.collaborationMode` (EXPERIMENTAL): `{"mode": "plan"|"default", "settings": {"model": string
(required), "reasoning_effort": ReasoningEffort|null, "developer_instructions": string|null}}`.
`TurnStartParams.additionalContext`: `{"<source key>": {"kind": "untrusted"|"application", "value": string}}`.

## Runs

Thread opened with `thread/start {"cwd","approvalPolicy":"never","sandbox":"read-only","model":"gpt-6-luna",
"developerInstructions": BLOCK+"The project codename is HERON.","ephemeral":false}`; each turn
`turn/start {"threadId","input":[{"type":"text","text":"What is the project codename? One word."}],"effort":"low",…}`.

| Run | Turn extra | Answer | last.inputTokens / cachedInputTokens |
|---|---|---|---|
| Main 1 | none | HERON | 16338 / 0 |
| Main 2 | `collaborationMode {"mode":"default","settings":{"model":"gpt-6-luna","reasoning_effort":"low","developer_instructions":BLOCK+"…OSPREY."}}` | **HERON** | 16360 / 16128 |
| Main 3 | same collaborationMode | **HERON** | 16382 / 16128 |
| Main 4 | cold process, `thread/resume` + collaborationMode KESTREL | **HERON** | 16404 / 16256 |
| A 1–3 | no thread developerInstructions; collaborationMode HERON, then OSPREY ×2 | "I can't determine it" / "Unknown" | cached 0 → 16128 |
| C 1 | none | HERON | 16341 / 0 |
| C 2 | `additionalContext {"peerspec.instructions":{"kind":"application","value":"Peer Spec's instructions for this discussion are now:\n"+BLOCK+"…OSPREY."}}` | OSPREY | 16422 / 16128 |
| C 3 | none | OSPREY | 16445 / 16256 |
| C R1 | cold process, `thread/resume` with changed `developerInstructions` (PLOVER) | OSPREY | 16468 / 16256 |
| C R2 | after cold resume, `additionalContext` KESTREL | KESTREL | 16549 / 16256 |

Token usage arrives as `thread/tokenUsage/updated` `{threadId, turnId, tokenUsage:{total:{…}, last:{inputTokens,
cachedInputTokens, cacheWriteInputTokens, outputTokens, reasoningOutputTokens}, modelContextWindow}}`.

## Rollout evidence

- collaborationMode: each turn's `turn_context` records `collaboration_mode.settings.developer_instructions` (OSPREY
  text), `thread/settings/updated` is emitted, but **no developer message is appended** to the history; the model
  never sees it in `default` mode (also not when set from the first turn, run A).
- additionalContext `application`: turn 2 appends exactly one `response_item` `{"role":"developer","content":
  [{"type":"input_text","text":"<peerspec.instructions>Peer Spec's instructions … OSPREY.</peerspec.instructions>"}]}`
  before the user message; turn 3 adds nothing; the cached prefix is kept (cachedInputTokens unchanged at ~16.1k).
- A changed `developerInstructions` on `thread/resume` is ignored (the history keeps the original).

## Verdict: FAIL for `collaborationMode.settings.developer_instructions`; PASS for `additionalContext` kind `application`

`thread/resume` of a cold thread followed by `turn/start` with collaborationMode is accepted (no error) but has no
effect on the model.

## Implementation consequences

- Do not use `collaborationMode` for instruction updates. Send a changed instruction text once, on the next turn, as
  `additionalContext {"<stable key>": {"kind":"application","value": <text>}}`; Codex wraps it as
  `<key>…</key>` in a developer message persisted in the thread. Choose the key as the tag name the model sees
  (e.g. `peerspec_instructions`).
- Keep `developerInstructions` of `thread/start` unchanged on resume; changing it does nothing.
