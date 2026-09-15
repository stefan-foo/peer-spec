# Session reliability correction — 2026-09-15

## Root causes and changes

1. `agent/policy.rs` required exact verified executable hashes. A harmless Codex update therefore disabled execution. Compatibility now uses protocol setup and a disposable runtime permission proof; repository/capture reads, managed scratch writes and denied source writes, sibling/link/temp escape and networking remain checked. An incompatible security boundary still refuses execution.
2. `agent/capture.rs` supplied file locators while continuity marked discussion messages delivered. The model could miss unread content. Actual selected text and discussion grounding now enter the turn payload directly, with the selected request last and background explicitly identified. Old file-only continuity receipts resend grounding once.
3. `agent/continuity.rs` conflated mutable model/effort/executable/instruction changes with security identity, and setup failures could leave unnecessary uncertainty. Continuity now preserves repository and permission boundaries while permitting compatible settings changes. Definitive rejected setup clears its fence; ambiguous delivery never retries automatically.
4. Native conversation controls targeted the latest comment and offered no steering. Any posted human comment can now be selected for Ask agent, Request edit or live Steer agent. Posting alone does not invoke the provider. Durable UUID receipts distinguish queued, sending, delivered, rejected and uncertain steering.
5. Questions assumed one blocking callback. Independent retained dialogs now support RPC `item/tool/requestUserInput` and true async `agentMessage` items. Options, descriptions and permitted free text use explicit submission. Async replies become human comments and use live steering only when explicitly submitted during the run. Terminal Post answers starts no agent.
6. Transport ordering and errors needed separate treatment: retryable errors remain under Codex control; terminal-before-steering-ack retains confirmed output; unsupported callbacks receive rejection; diagnostics omit raw private stderr/payloads. Native errors show readable messages and Retry Save appears only for unsaved input.

## Protocol evidence

The installed generated schemas distinguish `ToolRequestUserInputParams.isBlocking` from `AgentMessage.delivery = "async"` and `questions: [{title, options}]`. Deprecated `autoResolutionMs` does not define question mode.

Primary source comparison: [Codex regular question handler](https://github.com/openai/codex/blob/main/codex-rs/core/src/tools/handlers/request_user_input.rs), [Codex async question handler](https://github.com/openai/codex/blob/main/codex-rs/core/src/tools/handlers/request_user_input_async.rs), and [CodexMonitor app-server integration](https://github.com/Dimillian/CodexMonitor/blob/main/src-tauri/src/backend/app_server.rs). The reference patterns support correlated protocol responses and explicit lifecycle cleanup; they do not justify copying different permission policies.

Default collaboration mode can emit nonblocking regular RPC questions even when the prompt calls them synchronous. Blocking presentation and lifecycle are tested with protocol fixtures; live Default-mode observations must not be reported as real Plan-mode blocking acceptance.

## Persistence

Schema 1 upgrades through schema 2 to schema 3; schema 2 upgrades directly to 3. Transactions add steering records, question resolution and answer delivery/message receipts without deleting discussion history. Existing answer receipts migrate to uncertain because past provider receipt cannot be reconstructed. Uncertain input is never automatically resent.

## Validation

Final checkpoint results are recorded below after integration. Earlier live checks passed two-turn process/reopen conversation continuity and the installed runtime permission proof. A live regular-plus-async question run exposed stale retained question metadata blocking terminal publication; that defect required correction before acceptance could be claimed.

Final local checks passed:

- Offline workspace tests, with the 31-second delayed-response test excluded from the final repeat after it passed separately. No failed tests remain.
- Four deterministic JSONL cases through actual terminal-result publication: overlapping RPC/true-async questions, matched and lost steering acknowledgements, terminal-before-ack, duplicate async completion, informational async messages, regular response acknowledgement and continuity receipts.
- Schema 1 and schema 2 upgrade fixtures preserve existing messages and runs.
- Seven focused question tests include live async post-and-queue and terminal idempotent post without a provider worker.
- Native conversation driver: selected-comment paging/selection, steering state, sync/async question liveness, terminal answer publication refresh, readable errors, inert posting, autosave/restart and existing conversation checks. This is programmatic native validation, not a physical UI walkthrough.
- Complete offline Apple Silicon release build, generated UniFFI bridge, bundled resources and ad-hoc signature verification. Output: `.build/Peer Spec.app`.
- `git diff --check`.

Live acceptance passed after the terminal-state correction: `real_codex_questions_and_explicit_steering`, 51.10 seconds, bundled `codex-cli 0.154.0-alpha.6.2`, `gpt-6-astra` with low reasoning. The run emitted an actual regular RPC question and an actual async message question; submitted answers, a separately posted steering comment and the source sentinel all appeared in the completed response. The explicit steering receipt was Delivered. Disposable state/source fixtures were cleaned. Blocking=true was not emitted in Default mode; its behavior remains covered by deterministic and native tests rather than live Plan-mode acceptance.

No universal guarantee is made for future incompatible App Server changes. Compatible updates no longer fail solely because the executable hash or patch/minor version changed; protocol/security incompatibility and uncertain delivery remain explicit refusals. No dependency was added and nothing was pushed.
