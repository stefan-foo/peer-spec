# Real Codex discussion naming probe

Date: 2026-09-22

The prior deterministic provider fixtures proved handling of supplied names, not automatic title generation. The native walkthrough used a seeded provider title and must not be interpreted as evidence that Codex generated it.

A real App Server run used Peer Spec's configured executable, `/Applications/ChatGPT.app/Contents/Resources/codex` (`0.155.0-alpha.9.2`), configured model `gpt-5.6-sol`, and low reasoning effort. It used a persistent disposable thread, read-only sandbox, disabled MCP/plugin integrations, and a synthetic one-sentence-answer request. No repository content was supplied. This tests provider naming behavior, not the complete production Ask permission profile.

Observed results:

- `thread/start`: `thread.name` was null.
- The real model turn completed successfully.
- `thread/read` immediately after completion and again after 15 seconds: `thread.name` remained null; `thread.preview` contained the original prompt.
- No `thread/name/updated` event arrived before an explicit naming request.
- Calling `thread/name/set` with a test title emitted `thread/name/updated` with `threadName`, and the following `thread/read` returned that title.

The installed schema exposes `threadName` for the notification. [Official App Server documentation](https://learn.chatgpt.com/docs/app-server) documents setting names and hydrating `thread.name` after a title has been set; it does not establish automatic title generation for this client.

Conclusion: Peer Spec can import an available provider name, but must not promise an automatically generated name from its existing start/turn flow. In the tested run, the first-message fallback is required. Generating a concise model-written title would require an explicit generation contract; the name-update listener alone does not provide it. The 15-second observation is a bounded test, not proof of all future provider behavior.

A read-only aggregate check of current local Peer Spec state found 20 inline discussions with non-placeholder, fallback-owned titles and none with provider-owned titles. No user discussion contents were logged or changed.

Reproduction script and sanitized result remain in ignored `.build/codex-name-probe/probe.py` and `.build/codex-name-probe/result.json`. Two initial probe launches failed before model execution because the probe's MCP override keys were quoted incorrectly; the corrected launch produced the results above. No additional product code change was made during this investigation.
