# Probe 7: does Codex name threads by itself?

- Date: 2026-10-19. Windows 11, codex-cli 0.160.0 app-server, `gpt-6-luna`, effort low.
- Raw logs: `%LOCALAPPDATA%\peerspec-probes\p2-codex-instructions\frames.jsonl` (same session as probe 2).

## Observed

- `thread/start` response: `thread.name` = null.
- Three completed turns in one process, then 15 s of waiting: no `thread/name/updated` notification
  (`ThreadNameUpdatedNotification {threadId, threadName}` exists in the schema).
- `thread/read` after the turns: `thread.name` = null. After a cold `thread/resume` and a fourth turn: still null,
  no notification. The rollout has no name record.
- The protocol has `thread/setName` (`ThreadSetNameParams`) for a client-set name.

## Verdict: No — Codex app-server does not auto-generate a thread title (PASS as a probe; answer is "no")

## Implementation consequences

- Peer Spec cannot rely on Codex for a discussion title; it must derive or ask for its own. It may push its title to
  Codex with `thread/setName` if wanted (not needed for Peer Spec's own UI).
