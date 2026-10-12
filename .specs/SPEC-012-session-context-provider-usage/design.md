# Design: Session context and provider usage (core and desktop)

Status: **Increment 1 approved (2026-10-12).** The user approved Increment 1 and answered every open question on 2026-10-12 (see [User decisions](#user-decisions-2026-10-12)). Increment 2 still needs its own approval.

This design resolves [design-proposals.md](design-proposals.md) for the Rust core and the Tauri desktop. The macOS Swift exposure is a later task (T-M1). It is split in two increments so the first one can ship without a database change:

- **Increment 1** (approved): read-only context meter and account limits. No schema change, no standalone provider work.
- **Increment 2** (needs separate approval, changes the schema): standalone Compact now for an idle Codex context, with persisted observations and receipts.

Notation: `R<n>.<m>` is requirement *n*, acceptance criterion *m* of [requirements.md](requirements.md). `REQ-095` is [SPEC-015](../SPEC-015-desktop-app-redesign/requirements.md); `REQ-068.4` is [SPEC-010](../SPEC-010-claude-code-provider/requirements.md). SPEC-015 T12 is delivered by tasks T1 to T11 below.

## User decisions (2026-10-12)

Binding. They replace the draft's proposed answers where they differ.

| ID | Decision |
|---|---|
| U1 | Increment 1 is approved with **no database schema change**. The latest context observation is stored in the run snapshot under `$.context_usage`, like `$.work_steps` (D4). Account limits are held in memory. |
| U2 | **Limits refresh automatically when the user opens a usage view** (the composer pie popover or Settings › Agent limits). The core offers one bounded, cancellable "refresh limits" operation that the interface calls on open; repeated opens within a core-owned interval reuse the in-flight or fresh result. Rendering alone never starts a process; opening the view is the user's action. An explicit Refresh stays. After a restart limits are empty until the first open refreshes them. |
| U3 | **Codex limits**: `account/read` is an auth gate (the e-mail is never surfaced or logged), then `account/rateLimits/read` on the app-server, with no thread. `rateLimitsByLimitId` per bucket, falling back to the legacy `rateLimits`; `limitId`/`limitName`, `planType`, `primary`/`secondary` windows (`usedPercent`, `windowDurationMins`, `resetsAt` in Unix seconds). `ordinaryUsageAllowed` is reported as is, with nothing inferred from percentages. Any null field is unavailable. Non-ChatGPT auth (API key, Bedrock) means limits are unavailable. Sparse `account/rateLimits/updated` notifications are **merged** into the held snapshot. `account/usage/read` "estimated" values are never used as limits or cost. |
| U4 | **Claude Code limits come only from the user's own runs** (REQ-068.4 stays): the streamed `rate_limit_event` (status, `resetsAt`, `rateLimitType`, utilization when present) and the `result`/`assistant` `usage` and `modelUsage[...].contextWindow`, each with its observation time, otherwise unavailable. No credentials, account endpoints, side process or transcript estimates. Field names, casing and units are uncertain in 2.1.293: parsing is tolerant into typed values, unknown shapes become unavailable (never zero) and fixture tests cover them. Capture runs before the early `Line::WorkSteps` return in `claude/stream.rs`. |
| U5 | **Claude Code's pie shows an approximate fill**: the reported last-request footprint against the reported context window, flagged `approximate` in the core type. |
| U6 | **In One session mode a discussion's reading is the shared worker session's context**, resolved in the core read. |
| U7 | **Compact now is not in Increment 1.** Capability `compact_now: Unavailable(NotYetSupported)` lets the interface show it disabled with a tooltip. |
| U8 | **Verification uses fixtures only.** No real provider turns are run; the user's normal work verifies the numbers later. Real-provider verification is labeled "pending: user's real runs" in the evidence. |

## Repository facts this design relies on

Verified in the source on 2026-10-12. The proposal's baseline table predates them (it names schema 9; the store is at schema 26: baseline 11 plus 15 upgrade steps in `storage.rs`).

| Fact | Where | Consequence |
|---|---|---|
| No usage, limits or context-window code exists in core, FFI, desktop or Swift. | grep for `tokenUsage`, `rateLimits`, `modelContextWindow`, `rate_limit` | Everything is new. The only mention is the `rate_limit_event` stub in `stream.rs` tests and `tools/fake-claude`. |
| `ProviderKind` is a closed enum with per-method `match` (`Capability` is `Available` or `Unavailable`). | `agent/providers.rs` | Usage support is one more method on the enum, not a trait. |
| A snapshot key outside `AgentRun` already exists: `$.work_steps` in `agent_runs.snapshot`. `persistence::save` re-applies it after each serialization of `AgentRun`, `work_steps` reads it with `json_extract`, and writes call `publish_run`, which raises `RunChanged`. | `agent/persistence.rs` (`save`), `agent/work_steps.rs` | Precedent for storing a per-run observation with **no schema change**, no `AgentRun`/FFI/binding change, and free change notices. |
| `AgentRun` has no `deny_unknown_fields`; `agent_contexts(conversation_id, context_id)` names a discussion's current personal context and is deleted by reset. | `agent/types.rs`, `agent.rs` (reset) | A reset drops the current context id, so observations of the old id stop being returned (R2.4) without any cleanup code. |
| One session is `editing_specs.effective_mode = 'SingleWorker'`; its Asks and Edits run in `editing_specs.worker_context_id`, whose runs carry that `context_id` in any discussion of the specification. A mode change or a configuration change rotates or clears the worker context. | `agent/scheduling/state.rs`, `agent/scheduling/context.rs` | The One session read (U6) resolves the worker context id and looks for observations across the specification's discussions. |
| Codex frames are filtered by `threadId` then `turnId` before `handle_notification`. `thread/tokenUsage/updated` carries both, so it reaches the notification handler; `account/rateLimits/updated` has no `threadId` and is dropped by the thread filter today. Frames already received are drained before a turn is judged settled. | `providers/codex/session.rs` (`handle_provider_frame`, `drive`) | Context usage needs one new match arm. Account updates need a branch before the thread filter. |
| A model-free Codex metadata process already exists: `policy::discover` spawns `Transport` (which runs `initialize`), sends requests and terminates. `discover_agent` runs it on `Lane::External` as a cancellable operation. The transport's startup trace records only frame metadata (`frame_detail`), never a result body. | `providers/codex/policy.rs`, `providers/codex/diagnostics.rs`, `agent.rs`, desktop `commands/composer.rs` | Refresh limits copies this shape; the account response is never written to a trace or log. |
| `stream.rs` returns `Line::WorkSteps` early for any main-conversation `assistant` line that has tool blocks, and maps `rate_limit_event` and unknown lines to `Line::Other`. `Finished` keeps no usage. | `providers/claude/stream.rs` (`line`, `finished`) | Claude usage capture must happen before that early return, or it misses most assistant messages. |
| `ChangeKind` is matched exhaustively in the FFI crate; the desktop maps notices to entities in `entityCache.ts` (not exhaustively: an unmapped kind has no effect). | `peer-spec-ffi/src/changes.rs`, `desktop/src/app/entityCache.ts` | A new notice kind needs a matching FFI variant (compile) and a desktop mapping in the UI task. |
| Desktop commands are listed in `commands/names.rs`, registered in `lib.rs`, granted in `capabilities/main.json`, typed in `bindings.rs`, and wrapped by hand in `desktop/src/ipc/`. | `crates/peer-spec-desktop` | Fixed checklist per new command (T9). |
| The installed Claude Code 2.1.293 bundle contains a `rate_limit_event` carrying `rate_limit_info` (`status`, `resetsAt`, `rateLimitType`, optional `utilization`, overage fields) and a `result.modelUsage` schema with `contextWindow`. | strings of `claude.exe`, not a live run | Shape evidence only; parsing is tolerant (U4) and real values are pending the user's runs (U8). |
| The Codex 0.160.0 schema (generated with `codex app-server generate-json-schema`) confirms `ThreadTokenUsage`, `GetAccountResponse` (`apiKey`, `chatgpt` with `email` and `planType`, `amazonBedrock`), `GetAccountRateLimitsResponse` (`rateLimits`, nullable `rateLimitsByLimitId`, `ordinaryUsageAllowed`, `accountId`) and the sparse `AccountRateLimitsUpdatedNotification`. | [evidence/provider-protocol.md](evidence/provider-protocol.md) | The parsers follow these field names; any field outside them is ignored. |
| Lane `External` has two threads. | `execution.rs` | A coalesced refresh must not hold a lane thread while it waits for another refresh (D5). |

## Decisions

### D1 Increment split and coverage

| Requirement | Increment 1 | Later |
|---|---|---|
| R2.1, R2.3, R2.4 meter, honest unknowns, historical labels | Yes (reset invalidates; model change flagged; observation time always shown) | |
| R2.2 cumulative and category counts shown separately | Yes (optional disclosure in the popover) | |
| R5.1 to R5.4 account limits, scope, stale and failed reads | Yes (Codex read on open; Claude Code as reported in runs) | Persistence across restart (Increment 2) |
| R5.5 reached-limit state shown, no side effects | Yes | |
| R6.1, R6.2, R6.3 bounded reads, scoped notifications, coalescing | Yes. R6.1 is refined by U2: opening a usage view is the user's action that refreshes. | |
| R1.1 personal context identity, provider, model, observation time | Yes (inside the popover); One session shows the shared worker context (U6) | |
| R1.4 absence explicit, opening creates nothing | Yes | |
| R3.1 to R3.5 Compact now | No (`compact_now: Unavailable(NotYetSupported)`, U7) | Increment 2 |
| R6.4 maintenance in shutdown and recovery | No maintenance exists yet | Increment 2 |
| R7.2 migration of context/maintenance persistence | None needed | Increment 2 |
| R1.2, R1.3, R4 worker inspector, known inputs, deferred controls | No | A separate increment after approval; not required by REQ-095 |
| R7.3, R7.4 native controls and acceptance | Desktop window checks only | macOS (T-M1) |

### D2 Per-provider usage capability (R2.3, R5.3, REQ-068.4, U7)

In `agent/providers.rs`, beside `Capability`:

- `UsageSupport { Reported, Partial, NotReported }`: how completely a provider reports one figure.
- `UsageActionSupport { Available, Unavailable { reason: UsageActionUnavailable } }` with `UsageActionUnavailable { NotYetSupported, NotOfferedByProvider }`: whether the interface may offer a usage action.
- `ProviderKind::usage()` returns `UsageCapabilities { provider, context_footprint, context_window, account_limits, refresh_limits, compact_now }`.
- The test-only `Fake` provider reports `NotReported` for all and `Unavailable(NotOfferedByProvider)` for both actions, which proves neutral handling like its existing capability rows.

| Provider | Footprint | Window | Account limits | Refresh limits | Compact now |
|---|---|---|---|---|---|
| Codex | Reported (`tokenUsage.last.totalTokens`; interpretation pending the user's real runs) | Partial (`modelContextWindow` is nullable) | Reported (`account/rateLimits/read`) | Available | Unavailable (NotYetSupported) |
| Claude Code | Partial (approximate, D6) | Partial (`result.modelUsage[model].contextWindow` when present) | Partial (only `rate_limit_event`s seen in the user's runs) | Unavailable (NotOfferedByProvider; REQ-068.4) | Unavailable (NotYetSupported) |

The capability decides what the interface may offer. Values a provider did not report stay unavailable (`None` or a typed gap); they are never zero, estimated, or taken from a hard-coded model table (R2.3).

### D3 Normalized core types (specta-derived like `RunWorkStep`)

Context usage lives in `agent/usage.rs`, account limits in `agent/limits.rs` (both declared in `agent.rs` and re-exported from `peer_spec_core::agent`).

Context (`agent/usage.rs`):

- `TokenCounts { input, cached_input, cache_write_input, output, reasoning_output, total }`, each `Option<u64>`, as the provider reported them; `None` is unavailable. `cached_input` and `cache_write_input` are parts of `input`, and `reasoning_output` is part of `output`; none is added to a total (R2.2). For Claude Code `input` is the sum of the three reported input counters (D6) and `total` is unavailable.
- `ContextObservation { context_id, run_id, model: ModelRef, observed_at, footprint_tokens, window_tokens: Option<u64>, approximate, last: TokenCounts, cumulative: Option<TokenCounts> }`. `footprint_tokens` is the provider's last-request footprint; `cumulative` (Codex thread totals) is never the numerator (R2.1). `window_tokens` is `Some` only when positive. `approximate` is true for Claude Code (U5). `observed_at` is a UTC timestamp (`2026-10-12T10:08:03Z`).
- `ContextScope { Personal, SharedWorker { specification_id } }`: whose context the reading is (U6).
- `ContextState { NoContext, NotReportedYet, Reported(ContextObservation), Unreadable }`. `Unreadable` is a stored observation the core cannot decode; it is shown as unavailable, never as zero.
- `UsageGap { ProviderDoesNotReport, WindowUnknown, NoRunYet, InvalidReport }`.
- `ContextUsage` (the read result): `conversation_id`, `scope`, `context_id: Option<String>`, `provider: Option<ProviderKind>`, `capabilities: Option<UsageCapabilities>`, `state`, `percent_used: Option<u32>` (rounded, may exceed 100; the interface clamps only the drawing), `gap: Option<UsageGap>`, `selected_model_differs: bool`.

Account limits (`agent/limits.rs`):

- `ProviderLimits { provider, scope: LimitsScope::AccountWide, state: LimitsState, last_failure: Option<LimitsFailure>, refresh: UsageActionSupport, refreshing: bool }`.
- `LimitsState { Unread, Unsupported, NotSignedIn, NotSubscription(NonSubscriptionAuth), Read(LimitsSnapshot) }` with `NonSubscriptionAuth { ApiKey, AmazonBedrock, NoOpenAiAuth }`: API key and Bedrock never show an allowance (R5.3, U3).
- `LimitsSnapshot { source: LimitsSource { AccountRead, ReportedInRuns }, read_at, fresh_until, stale: Option<StaleReason>, ordinary_usage_allowed: Option<bool>, buckets: Vec<LimitBucket> }`.
- `LimitBucket { id: Option<String>, label: Option<String>, plan_type: Option<String>, status: Option<LimitStatus>, observed_at, windows: Vec<LimitWindow> }`; `LimitStatus { Allowed, Warning, Reached { reason: Option<String> } }`.
- `LimitWindow { slot: LimitWindowSlot { Primary, Secondary, Reported }, used_percent: Option<u32>, duration_minutes: Option<u64>, resets_at: Option<String>, reported_utilization: Option<f64> }`. Bucket ids, labels and plan types are kept verbatim (bounded); durations and resets stay `None` when unreported; percentages are never added across windows or buckets (R5.2). `reported_utilization` carries Claude Code's `utilization` exactly as reported because its scale is unverified (U8); `used_percent` stays unavailable for Claude Code until the user's runs confirm the scale.
- `StaleReason { RefreshFailed, ProviderSettingsChanged }`. Freshness lives in the core: `LIMITS_FRESH_FOR = 60 s`; `fresh_until = read_at + LIMITS_FRESH_FOR`. The interface only compares its clock to `fresh_until` and `resets_at`; time passing never edits usage (R5.4).
- `LimitsFailure { kind: LimitsFailureKind { Disabled, NotInstalled, ProviderFailed, Malformed }, detail, at }`. `detail` is bounded to 512 bytes, passes the diagnostic `Redactor`, and is built from Peer Spec's own messages (method names, RPC codes), never from a response body, so it holds no credential, token or e-mail (R7.2). A cancelled refresh records no failure.

Validation before publishing: counts must be non-negative integers; a window must be positive or it is `None`; `used_percent` outside 0 to 100 becomes `None`; identifiers and labels are bounded (256 bytes); bucket count is bounded (32). A footprint above the window stays numerically visible.

### D4 Where the latest observation lives (no schema change, U1)

- **Context observation**: stored in the run snapshot under `$.context_usage`, written with `json_set` and published with `publish_run` (so it raises `RunChanged`), exactly like `work_steps`. `persistence::save` re-applies `$.context_usage` as it does `$.work_steps`; a regression test proves a terminal or stale-preview save keeps it.
- **Read** `Workbench::context_usage(conversation_id)`:
  1. **One session** (U6): when the discussion's specification has `editing_specs.effective_mode = 'SingleWorker'`, the scope is `SharedWorker` and the context is `editing_specs.worker_context_id`; observations are searched across the specification's discussions.
  2. Otherwise the scope is `Personal` and the context is the discussion's `agent_contexts.context_id`; observations are searched in that discussion's runs (index `agent_runs_conversation`, newest ordinal first).
  3. No context id means `NoContext`. A context with runs but no observation means `NotReportedYet` (the provider is that of the context's newest run). Replacement by reset or worker rotation therefore invalidates the meter by construction (R2.4).
  4. `selected_model_differs` is true when the discussion saved an explicit composer model that differs from the observation's model (a later turn would continue with another model, so the reading is historical). It is false in One session, whose worker context rotates when its configuration changes, and when the discussion follows the Settings defaults.
- **Account limits**: in memory only, in a `ProviderLimitsStore` held by `CoreState` as a leaf lock beside `ProviderCache`. One entry per provider holds the state, the last failure, a private account identity (the `chatgptAccountId` from `account/read` or the `accountId` of the limits response, never exported or logged; never the e-mail), the time of the last completed attempt and the in-flight refresh's cancellation. A read that returns another account replaces the previous snapshot; a failed read after an account change clears it (R5.4). Saving a provider's settings marks its snapshot `Stale(ProviderSettingsChanged)` and clears the throttle, so the next open reads with the new settings. The store is empty after restart (U2); no poll, listener or timer starts a read.

Compatibility: no schema version change. A build without this feature opens the store; its `save` drops `$.context_usage` from a snapshot it rewrites (the same accepted behavior as any unknown key), which loses the observation, never corrupts the run. A build with it reads older snapshots as `NotReportedYet`. Existing contracts stay as they are: `AgentRun`, existing FFI records and the `bindings.ts` types of existing commands. Additive changes: the new types, three commands, and the `ChangeKind::ProviderLimitsChanged` variant (desktop `ChangeKind` union and FFI enum gain one case).

### D5 Codex (R2.1 to R2.4, R5.1 to R5.5, R6.1 to R6.3, U2, U3)

- **Context**: a `thread/tokenUsage/updated` arm in `handle_notification`, decoded in `providers/codex/usage.rs`. The `threadId` and `turnId` filters already guarantee the observation belongs to this run's context. Observations coalesce in memory and persist at the existing 250 ms work-step interval and again before the terminal save, so a streaming turn writes few rows. An invalid update is dropped without failing the turn and the previous observation stays. An update that arrives after the process is terminated is lost (documented risk).
- **Refresh limits** `Workbench::refresh_provider_limits(provider, trigger, &Cancellation)`, run on `Lane::External` as a cancellable operation (the `discover_agent` pattern). `trigger` is `LimitsRefresh::Opened` (a usage view opened) or `LimitsRefresh::Requested` (the explicit Refresh):
  - **Coalescing**: one read at a time per provider. A call while a read is in flight returns the held limits at once with `refreshing: true` and holds no lane thread; the in-flight read's settlement publishes `ProviderLimitsChanged`, and the interface re-reads. An `Opened` call within `LIMITS_FRESH_FOR` of the last completed attempt (success or failure) returns the held limits without starting a process. `Requested` bypasses that interval but still joins an in-flight read.
  - **Read**: refuses a provider whose `refresh_limits` is unavailable (Claude Code) with `InvalidInput` before anything starts; records `Disabled` when Codex is off and `NotInstalled` when its executable cannot be resolved. Otherwise it spawns `Transport` once in `agent-setup`, calls `account/read` with `refreshToken: false` and then `account/rateLimits/read` (params `null`), each with a 15 s deadline (`LIMITS_READ_TIMEOUT`, a dedicated entry in `setup_timeout`), and terminates the process (also on cancel and failure). It never calls `thread/*` or `turn/*`, activates no skill and starts no login.
  - **Auth gate**: `account: null` with `requiresOpenaiAuth` → `NotSignedIn`; without it → `NotSubscription(NoOpenAiAuth)`; `apiKey` → `NotSubscription(ApiKey)`; `amazonBedrock` → `NotSubscription(AmazonBedrock)`; `chatgpt` → read limits. Any other shape → `Malformed` failure. The e-mail field is never deserialized.
  - **Cancellation**: the caller's operation token cancels the read; `Workbench::close` refuses later reads (`Closed`), cancels an in-flight read and waits for it to end within its close bound. A cancelled read keeps the previous state, records no failure and does not count as an attempt.
- **Mapping**: prefer `rateLimitsByLimitId` when non-null (an empty map stays empty; the map key is the bucket id); use the legacy `rateLimits` only when the map is absent or null, so the mirror bucket is not shown twice. `limitName` → label, `planType` → plan type, `rateLimitReachedType` → `Reached { reason }` (null → status unavailable), `primary`/`secondary` → windows (`usedPercent` 0 to 100, else unavailable; `windowDurationMins`; `resetsAt` Unix seconds → UTC). `ordinaryUsageAllowed` is copied as is. Credits, reset credits, spend control and upsell banners are ignored in this increment.
- **Opportunistic updates** (U3): during a turn, `account/rateLimits/updated` is routed before the thread filter and **merged** into the held `AccountRead` snapshot: the bucket named by `limitId` (or the only bucket when `limitId` is null) takes every non-null field of the update; null fields keep the previous value, as the schema instructs. An update for an unknown `limitId` adds that bucket. With no held snapshot, or a null `limitId` and several buckets, the update is ignored (the next open refreshes). A merge publishes `ProviderLimitsChanged`; it never starts a read and cannot fail the user's turn.

### D6 Claude Code (REQ-068.4, U4, U5)

- **Context**: `Stream` records, before the early return for tool lines, the `usage` of the last main-conversation `assistant` message (`parent_tool_use_id` null) and, at `result`, the `modelUsage` map. The footprint is that request's reported prompt size: `input_tokens + cache_read_input_tokens + cache_creation_input_tokens` (arithmetic over reported counters, not an estimate), flagged `approximate` (U5). A missing or non-integer counter makes the footprint unavailable and nothing is recorded. The window is `contextWindow` of `modelUsage[<effective model>]` (or of the single key whose name before `[` is that model); otherwise `None`, and the read reports `WindowUnknown`. `result.usage` aggregates several requests and is not used. The observation is recorded once, when the `result` line arrives.
- **Limits**: `rate_limit_event` becomes `Line::RateLimit`, merged into the Claude Code entry of `ProviderLimitsStore` (`source: ReportedInRuns`) with the observation time of the event: bucket id from `rateLimitType` (opaque, no fixed window names), status (`allowed` → `Allowed`, `allowed_warning` → `Warning`, `rejected` → `Reached`, anything else unavailable), `resetsAt` (seconds, or milliseconds when above 10^11), and `utilization` as `reported_utilization`. Each field is read from `rate_limit_info` (or `rateLimitInfo`, or the event itself) in camelCase or snake_case. An event with none of these fields is ignored. There is no Refresh limits for Claude Code, no extra process and no account command.
- **Provider-neutral guard**: Claude values never pass through Codex mapping code, and the capability table above is the only place that says what each provider reports.

### D7 Change notices and reads (R6.2)

- Context usage needs no new notice: the observation write raises `RunChanged` for its run. The interface re-reads `context_usage` on `RunChanged` of a run of the discussion, on `ConversationChanged` (reset), and on `EditingChanged` of its specification (One session rotation).
- Limits add `ChangeKind::ProviderLimitsChanged { provider }` (not versioned, re-read on receipt), published when a refresh starts and settles, when a notification or Claude event merges, and when settings mark the snapshot stale. The FFI crate gains the matching variant; Swift consumption is T-M1.
- Reads (`context_usage`, `provider_limits`) run on `Lane::Interactive` and start no process. Refresh runs on `Lane::External`.

### D8 Tauri commands and bindings

Commands (module `commands/usage.rs`): `context_usage(conversation_id) -> ContextUsage`, `provider_limits(provider) -> ProviderLimits` (reads the store), `refresh_provider_limits(operation_id, provider, trigger) -> ProviderLimits` (cancellable under `operation_id`, External). Per command: `commands/names.rs`, `lib.rs`, `capabilities/main.json` (`allow-…`), `bindings.rs` types, regenerated `desktop/src/generated/bindings.ts` (`PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1`), and a wrapper in `desktop/src/ipc/usage.ts`. A core error maps to the existing `WorkbenchFailure`.

### D9 Desktop interface (REQ-095, R2, R5, R7.3; built by the UI task)

- **Composer pie** (`features/composer`, next to the model chip): a small pie of `percent_used`, clamped for drawing, with an accessible text value ("Context 62 percent used" or "Context usage unavailable"). Unknown shows an empty outlined pie, never a zero fill (REQ-095.2). Claude Code readings are labeled approximate.
- **Popover** (existing popup component): tokens of the window (or "tokens, window unknown"), approximate percentage, model, report time, "Shared session" in One session, the historical label when `selected_model_differs`, an optional counts disclosure, a disabled **Compact now** with a tooltip (U7), then **Account limits** rows (bucket label or id, used percent, window length, local reset time, "Last reported" or "Stale") and **Refresh limits**. Opening the popover calls `refresh_provider_limits(…, Opened)` (U2); Refresh calls it with `Requested`. Refresh is disabled with a tooltip when the capability is unavailable (Claude Code). Optional explanation sits behind the existing `InfoButton`; failures stay visible beside the action.
- **Settings › Agent**: an "Agent limits" section in `AgentPage` using the same rows; opening it refreshes with `Opened`, its Refresh uses `Requested`. Sentence case, no persistent explanatory paragraphs.
- State follows the `useRunWork` / `useCoalescedRead` pattern; a composer keystroke does not re-render the pie (REQ-098.1). `entityCache.ts` maps `ProviderLimitsChanged` to a provider-limits entity.

### D10 Increment 2 (separate approval; proposals in `design-proposals.md` remain the starting point)

Standalone Compact now for an idle personal Codex context (R3, R4.3 is moot until worker support, R6.4, R7.2). Summary only, to be designed in a follow-up once the user's runs settle the interpretation points:

- A transactional upgrade from schema 26 to 27 adds a context-observation row per context and a maintenance receipt/claim table, with an older-builds-cannot-open note (`storage.rs` `UPGRADES`), and writes the claim before the mutating request.
- Reuse `CompactionProgress` in `providers/codex/compaction.rs` (request acknowledgement, matching `contextCompaction` item and successful turn), a context-resume path that fabricates no `AgentRun`, shared provider capacity, checked shutdown, no automatic resend after restart.
- Account limits persistence across restart can ride the same migration if the user asks for it.

## Data flow (Increment 1)

```mermaid
flowchart LR
    CX[Codex turn: tokenUsage/updated] --> A[codex/usage.rs decode and validate]
    CN[Codex turn: account/rateLimits/updated] --> M[merge sparse update]
    CL[Claude stream: assistant usage, result, rate_limit_event] --> B[claude/usage.rs capture]
    A --> S[(agent_runs.snapshot $.context_usage)]
    B --> S
    B --> L[ProviderLimitsStore, memory]
    M --> L
    O[Usage view opened or Refresh] --> R[refresh_provider_limits: coalesce, account/read, account/rateLimits/read]
    R --> L
    S -->|RunChanged| W[Workbench.context_usage: personal or One session]
    L -->|ProviderLimitsChanged| P[Workbench.provider_limits]
    W --> T[Tauri commands] --> U[Composer pie, popover, Settings > Agent]
    P --> T
```

## Risks

- **Occupancy semantics (Codex)**: `last.totalTokens` as the footprint is a product interpretation of a schema field. It is pending the user's real runs (U8). If they disagree, the pie becomes a plain "last reported tokens" figure and REQ-095's percentage wording changes before acceptance.
- **Claude Code figures**: the footprint sum is approximate (U5); `utilization` is kept as reported and not shown as a percentage until the user's runs confirm its scale; field names and units are parsed tolerantly and anything else is unavailable.
- **Late usage**: a final usage update after process termination is lost; the previous observation stays and is not mislabeled.
- **Refresh limits starts the provider program** (no model, no thread) when a usage view opens (U2). It needs a signed-in Codex and can time out; failures are visible and keep the last good data. Opens are throttled by `LIMITS_FRESH_FOR`.
- **Sparse merge**: an update with a null `limitId` is attributed only when one bucket is held; otherwise it waits for the next refresh.
- **Older builds** drop `$.context_usage` when they rewrite a snapshot (loss of a derived value only).
- **Windows-only validation** here: the macOS FFI mapping cannot compile on this host and is unvalidated until the macOS session builds it.

## Open questions

All resolved on 2026-10-12 (U1 to U8):

1. Claude Code chats: show the approximate fill from the reported last-request size against the reported window, flagged approximate (U5).
2. One session: the pie shows the shared worker session's context, resolved in the core read, in Increment 1 (U6).
3. Compact now: shown disabled with a tooltip through `compact_now: Unavailable(NotYetSupported)` (U7).
4. After restart: limits are empty until the first usage view opens and refreshes them (U2).
5. Verification: fixtures only; real-provider figures are labeled "pending: user's real runs" (U8).
