# T14 — Steer now on the real window (2026-10-14)

Host: Windows 11 Pro 10.0.26200, debug build of the working tree on `feature/SPEC-016-agent-workspace` (after
`f5b5160`), built with `pwsh scripts/run-desktop.ps1 -BuildOnly`. Providers: the repository's `fake-codex` and
`fake-claude`; no model service.

`node scripts/e2e/run.mjs steer-now`: passed. Viewport 1200×800 (`Emulation.setDeviceMetricsOverride`).

| Capture | State |
|---|---|
| `01-steer-now-enabled-{light,dark}` | A Codex turn held running; two follow-ups (Ask, Agent), Steer now enabled on both |
| `02-sending-{light,dark}` | Steer now on the first row: **Sending**, its Edit, Steer now and Remove disabled; the second row still **Queued · Agent**; the message is not posted yet (checked through `message_page`) |
| `03-steered-message-posted` | After release: the message is posted with the row's id before the agent's answer, the row has left the list, and the remaining row started the next turn |
| `04-steer-now-disabled-claude-{light,dark}` | A fake Claude Code session without `msg_lifecycle_v1`: Steer now disabled, its tooltip is the core's reason; the running work line shows the interim text as its newest row |
| `07-full-review-renamed-{light,dark}` | From `node scripts/e2e/run.mjs review-added-deleted` (passed; that scenario's own 1500×1000 window): a pure rename in the full review shows "Content unchanged" and the file's text instead of an empty pane |

Also passed after the change: `node scripts/e2e/run.mjs one-session creation-review`.

Not checked on screen: a real Claude Code or Codex turn through the app after this change (the protocol was proven by
the probes in `../../queued-messages-probe.md`); the cancel-at-answer path (covered by core tests against the fake);
the composer's own Steer now button for a One session worker turn.
