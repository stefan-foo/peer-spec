# Design: Session context and provider usage (core and desktop)

Status: **Draft, awaiting user approval (2026-10-12). Planning only; nothing here is authorized for implementation.**

This design resolves [design-proposals.md](design-proposals.md) for the Rust core and the Tauri desktop. The macOS Swift exposure is a later task (T-M1). It is split in two increments so the first one can ship without a database change:

- **Increment 1** (recommended first): read-only context meter and account limits. No schema change, no standalone provider work.
- **Increment 2** (needs separate approval, changes the schema): standalone Compact now for an idle Codex context, with persisted observations and receipts.

Notation: `R<n>.<m>` is requirement *n*, acceptance criterion *m* of [requirements.md](requirements.md). `REQ-095` is [SPEC-015](../SPEC-015-desktop-app-redesign/requirements.md); `REQ-068.4` is [SPEC-010](../SPEC-010-claude-code-provider/requirements.md). SPEC-015 T12 is delivered by tasks T1 to T11 below.

## Repository facts this design relies on

Verified in the source on 2026-10-12. The proposal's baseline table predates them (it names schema 9; the store is at schema 26: baseline 11 plus 15 upgrade steps in `storage.rs`).

| Fact | Where | Consequence |
|---|---|---|
| No usage, limits or context-window code exists in core, FFI, desktop or Swift. | grep for `tokenUsage`, `rateLimits`, `modelContextWindow`, `rate_limit` | Everything is new. The only mention is the `rate_limit_event` stub in `stream.rs` tests and `tools/fake-claude`. |
| `ProviderKind` is a closed enum with per-method `match` (`Capability` is `Available` or `Unavailable`). | `agent/providers.rs` | Usage support is one more method set on the enum, not a trait. |
| A snapshot key outside `AgentRun` already exists: `$.work_steps` in `agent_runs.snapshot`. `persistence::save` re-applies it after each serialization of `AgentRun`, `work_steps` reads it with `json_extract`, and writes call `publish_run`, which raises `RunChanged`. | `agent/persistence.rs` (`save`), `agent/work_steps.rs` | Precedent for storing a per-run observation with **no schema change**, no `AgentRun`/FFI/binding change, and free change notices. |
| `AgentRun` has no `deny_unknown_fields`; `agent_contexts(conversation_id, context_id)` names a discussion's current personal context and is deleted by reset. | `agent/types.rs`, `agent.rs` (reset) | A reset drops the current context id, so observations of the old id stop being returned (R2.4) without any cleanup code. |
| Codex frames are filtered by `threadId` then `turnId` before `handle_notification`. `thread/tokenUsage/updated` carries both, so it reaches the notification handler; `account/rateLimits/updated` has no `threadId` and is dropped by the thread filter today. Frames already received are drained before a turn is judged settled. | `providers/codex/session.rs` (`handle_provider_frame`, `drive`) | Context usage needs one new match arm. Account updates need a branch before the thread filter. |
| A model-free Codex metadata process already exists: `policy::discover` spawns `Transport` (which runs `initialize`), sends requests and terminates. `discover_agent` runs it on `Lane::External` as a cancellable operation. | `providers/codex/policy.rs`, `agent.rs`, desktop `commands/composer.rs` | Refresh limits copies this shape. |
| `stream.rs` returns `Line::WorkSteps` early for any main-conversation `assistant` line that has tool blocks, and maps `rate_limit_event` and unknown lines to `Line::Other`. `Finished` keeps no usage. | `providers/claude/stream.rs` (`line`, `finished`) | Claude usage capture must happen before that early return, or it misses most assistant messages. |
| `ChangeKind` is matched exhaustively in the FFI crate; the desktop maps notices to entities in `entityCache.ts`. | `peer-spec-ffi/src/changes.rs`, `desktop/src/app/entityCache.ts` | A new notice kind needs a matching FFI variant (compile) and a Swift consumer later. |
| Desktop commands are listed in `commands/names.rs`, registered in `lib.rs`, granted in `capabilities/main.json`, typed in `bindings.rs`, and wrapped by hand in `desktop/src/ipc/`. | `crates/peer-spec-desktop` | Fixed checklist per new read command (T6). |
| The installed Claude Code 2.1.293 bundle contains a `rate_limit_event` carrying `rate_limit_info` (`status`, `resetsAt`, `rateLimitType`, optional `utilization`, overage fields) and a `result.modelUsage` schema with `contextWindow`. | strings of `claude.exe`, not a live run | Shape evidence only. Field scales and the presence of events must be confirmed by fake fixtures and one deliberate real turn (Q5). |

## Decisions

### D1 Increment split and coverage

| Requirement | Increment 1 | Later |
|---|---|---|
| R2.1, R2.3, R2.4 meter, honest unknowns, historical labels | Yes | |
| R2.2 cumulative and category counts shown separately | Yes (optional disclosure in the popover) | |
| R5.1 to R5.4 account limits, scope, stale and failed reads | Yes (Codex read; Claude Code as reported) | Persistence across restart (Increment 2) |
| R5.5 reached-limit state shown, no side effects | Yes | |
| R6.1, R6.2, R6.3 bounded reads, scoped notifications, coalescing | Yes | |
| R1.1 personal context identity, provider, model, observation time | Yes (inside the popover) | |
| R1.4 absence explicit, opening creates nothing | Yes | |
| R3.1 to R3.5 Compact now | No (disabled, see Q3) | Increment 2 |
| R6.4 maintenance in shutdown and recovery | No maintenance exists yet | Increment 2 |
| R7.2 migration of context/maintenance persistence | None needed | Increment 2 |
| R1.2, R1.3, R4 worker inspector, known inputs, deferred controls | No | A separate increment after approval; not required by REQ-095 |
| R7.3, R7.4 native controls and acceptance | Desktop window checks only | macOS (T-M1) |

### D2 Per-provider usage capability (R2.3, R5.3, REQ-068.4)

Add to `agent/providers.rs`, beside `Capability`:

- `UsageSupport { Reported, Partial, NotReported }`, the three states the request names (available, partial, unavailable).
- `ProviderKind::usage()` returning `UsageCapabilities { context_footprint, context_window, account_limits }` (each a `UsageSupport`) and `ProviderKind::refresh_limits() -> Capability`.
- The `Fake` provider (test-only) reports `NotReported` for all and `Unavailable` for refresh, which proves neutral handling like its existing capability rows.

| Provider | Footprint | Window | Account limits | Refresh limits |
|---|---|---|---|---|
| Codex | Reported (`tokenUsage.last.totalTokens`, interpretation checked by Q5) | Partial (`modelContextWindow` is nullable) | Reported (`account/rateLimits/read`) | Available |
| Claude Code | Partial (see D6) | Partial (`result.modelUsage[model].contextWindow` when present) | Partial (only the last `rate_limit_event` seen in a run) | Unavailable (REQ-068.4: no side process, no account command) |

The capability decides what the interface may offer. Values a provider did not report stay `Unavailable` with a typed reason; they are never zero, estimated, or taken from a hard-coded model table (R2.3).

### D3 Normalized core types (module `agent/usage.rs`, specta-derived like `RunWorkStep`)

- `TokenCounts { input, cached_input, output, reasoning_output, total }`, all `u64`, as the provider reported them. `cached_input` and `reasoning_output` are subsets and are never added to `total` (R2.2).
- `ContextObservation { context_id, run_id, model: ModelRef, observed_at, footprint_tokens, window_tokens: Option<u64>, last: Option<TokenCounts>, cumulative: Option<TokenCounts> }`. `footprint_tokens` is the provider's last-call footprint; `cumulative` is never the numerator (R2.1). `window_tokens` is `Some` only when positive. `observed_at` uses the timestamp form of `RunWorkStep`.
- `ContextUsage` (the read result): `provider`, `context: ContextState` (`NoContext`, `NotReportedYet`, `Reported(ContextObservation)`, `Unreadable(reason)`), `percent_used: Option<u32>` (rounded, may exceed 100; the interface clamps only the drawing), `gap: Option<UsageGap>`, `selected_model_differs: bool`. `UsageGap` is a closed enum: `ProviderDoesNotReport`, `WindowUnknown`, `NoRunYet`, `InvalidReport`.
- `ProviderLimits { provider, scope: AccountWide, state: LimitsState, last_failure: Option<LimitsFailure>, refreshable: bool }`. `LimitsState` is `Unread`, `Unsupported`, `NotSignedIn`, `ApiKeyMode` (no allowance shown, R5.3), `Read(LimitsSnapshot)`.
- `LimitsSnapshot { read_at, fresh_until, stale: Option<StaleReason>, buckets: Vec<LimitBucket> }`. `LimitBucket { id, label: Option<String>, windows: Vec<LimitWindow>, reached: Option<String> }`. `LimitWindow { slot, used_percent: Option<u32>, duration_minutes: Option<u64>, resets_at: Option<String> }`. Bucket ids and provider labels are kept verbatim; durations and resets stay `None` when unreported; percentages are never added across windows or buckets (R5.2).
- `StaleReason`: `RefreshFailed`, `ResetPassed`, `ProviderReportedChange`, `ExecutableChanged`. Freshness thresholds live in the core: `fresh_until = read_at + 60 s`; the interface only compares its clock to `fresh_until` and `resets_at`, and a passing time never edits usage (R5.4).
- `LimitsFailure { kind: Timeout | Rejected | Malformed | Cancelled | Busy | NotInstalled, detail, at }`. `detail` is bounded, passes the existing diagnostic redaction, and holds no credential, token or e-mail (R7.2).

Validation before publishing: non-negative integers, `window > 0`, `used_percent` 0 to 100 else the field is `None` plus `InvalidReport`, identifiers bounded (R2.3). A footprint above the window stays numerically visible.

### D4 Where the latest observation lives (no schema change)

- **Context observation**: stored in the run snapshot under `$.context_usage`, written with `json_set` and published with `publish_run` (so it raises `RunChanged`), exactly like `work_steps`. `persistence::save` is extended to re-apply `$.context_usage` as it does `$.work_steps`; a regression test proves a terminal save keeps it.
- **Read**: `Workbench::context_usage(conversation_id)` takes the discussion's current `agent_contexts.context_id`, then the newest run of that conversation (index `agent_runs_conversation`, scanned from the end) whose snapshot has `$.context_usage` for that context id. No row means `NoContext`; a context with runs but no observation means `NotReportedYet`. Replacement by reset therefore invalidates the meter by construction (R2.4); a model change is flagged through `selected_model_differs` (the observation's model against the discussion's saved composer selection, both core-owned).
- **Account limits**: in memory only, in a `ProviderLimitsStore` added to `CoreState` as a leaf lock beside `ProviderCache`. It is keyed by provider and executable identity, holds the Codex account id privately (never exported, never logged) and clears the previous snapshot when a read returns another account (R5.4). It is empty after restart; the interface shows "Not read yet" until the explicit Refresh limits (R6.1). No poll, listener or timer starts a read.

Compatibility: no schema version change. A build without this feature opens the store; its `save` drops `$.context_usage` from a snapshot it rewrites (the same accepted behavior as any unknown key), which loses the observation, never corrupts the run. A build with it reads older snapshots as `NotReportedYet`. No external contract changes: `AgentRun`, FFI records and `bindings.ts` types for existing commands stay as they are.

### D5 Codex (R2.1 to R2.4, R5.1 to R5.5, R6.1 to R6.3)

- **Context**: a `thread/tokenUsage/updated` arm in `handle_notification`, decoded in a new `providers/codex/usage.rs`. The `threadId` and `turnId` filters already guarantee the observation belongs to this run's context. Observations coalesce in memory and persist at the existing 250 ms work-step interval and again before the terminal save, so a streaming turn writes few rows. An update that arrives after the process is terminated is lost and the previous observation stays (documented risk).
- **Refresh limits**: a new `Workbench::refresh_provider_limits(provider, &Cancellation)` running on `Lane::External` as a cancellable operation (the `discover_agent` pattern). It resolves the configured executable, refuses if Codex is off or missing, spawns `Transport` once, calls `account/read` with `refreshToken: false` and `account/rateLimits/read` and terminates the process (checked, also on cancel). It never calls `thread/*` or `turn/*`, activates no skill and starts no login. Requests use a 15 s deadline (a dedicated entry in `setup_timeout`). One read at a time per provider: a second compatible call waits for the first and receives its result. One workbench holds the data-directory lock, so the in-process single flight is the whole bound; no cross-process rule is added.
- **Mapping**: prefer `rateLimitsByLimitId` when non-null (an empty map stays empty); use the legacy `rateLimits` only when the map is absent or null, so the mirror bucket is not shown twice. `account/read` supplies the authentication mode; API-key mode yields `ApiKeyMode`. The exact `Account` variants are not in the saved contract summary and are read from the installed schema in T4.
- **Opportunistic updates**: during a turn, `account/rateLimits/updated` is routed before the thread filter. Increment 1 does not merge its sparse payload: it marks the held snapshot `Stale(ProviderReportedChange)` and publishes a notice, so the user can Refresh. This follows the schema's own instruction to merge or refetch, and avoids mixing reset epochs. The notice never starts a read. A failure of any of this cannot fail the user's turn.

### D6 Claude Code (REQ-068.4)

- **Context**: `Stream` records, before the early return for tool lines, the `usage` of the last main-conversation `assistant` message (`parent_tool_use_id` null) and, at `result`, the `contextWindow` of `modelUsage[<effective model>]`. The footprint is that call's reported prompt size: `input_tokens + cache_read_input_tokens + cache_creation_input_tokens`, which is arithmetic over reported counters, not an estimate, and is labeled approximate. `result.usage` is not used as the footprint because it can aggregate several calls in a turn. The window is `None` when the key is missing, and then the percentage is `WindowUnknown`.
- **Limits**: `rate_limit_event` becomes `Line::RateLimit`, kept in `ProviderLimitsStore` with the run's time as `read_at`: bucket id from `rateLimitType` (opaque, no fixed window names), `status`, `resetsAt`. `utilization` is shown as a percentage only after its scale is confirmed (Q5); until then it stays unavailable. There is no Refresh limits for Claude Code, no extra process, and no account command.
- **Provider-neutral guard**: Claude values never pass through Codex mapping code, and the capability table above is the only place that says what each provider reports.

### D7 Change notices and reads (R6.2)

- Context usage needs no new notice: the observation write raises `RunChanged` for its run, which the desktop already follows (the `useRunWork` pattern).
- Limits add `ChangeKind::ProviderLimitsChanged { provider }` (not versioned, re-read on receipt), published after a refresh settles, a stale mark or a Claude event. The FFI crate gains the matching variant so it compiles; Swift consumption is T-M1.
- Reads (`context_usage`, `provider_limits`) run on `Lane::Interactive` and start no process. Refresh runs on `Lane::External`.

### D8 Tauri commands and bindings

Commands: `context_usage(conversation_id)`, `provider_limits(provider)` (reads the store), `refresh_provider_limits(operation_id, provider)` (cancellable, External). Per command: `commands/names.rs`, `lib.rs`, `capabilities/main.json` (`allow-…`), `bindings.rs` types, regenerated `desktop/src/generated/bindings.ts` (`PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1`), and a wrapper in `desktop/src/ipc/usage.ts`. A core error maps to the existing `WorkbenchFailure`.

### D9 Desktop interface (REQ-095, R2, R5, R7.3)

- **Composer pie** (`features/composer`, next to the model chip): a small pie of `percent_used`, clamped for drawing, with an accessible text value ("Context 62 percent used" or "Context usage unavailable"). Unknown shows an empty outlined pie, never a zero fill (REQ-095.2).
- **Popover** (native-feeling, existing popup component): tokens of the window (or "tokens, window unknown"), approximate percentage, model, report time, the historical label when `selected_model_differs`, an optional counts disclosure, a disabled **Compact now** with a tooltip until Increment 2 (Q3), then **Account limits** rows (bucket label, used percent, window length, local reset time, "Last reported" or "Stale") and **Refresh limits**. Refresh is disabled with a tooltip when the capability is Unavailable (Claude Code). Optional explanation sits behind the existing `InfoButton`; failures stay visible beside the action.
- **Settings > Agent**: a "Usage limits" section in `AgentPage` using the same rows; it reads the stored snapshot on open and refreshes only on Refresh limits. Sentence case, no persistent explanatory paragraphs.
- State follows the `useRunWork` / `useCoalescedRead` pattern; a composer keystroke does not re-render the pie (REQ-098.1).

### D10 Increment 2 (separate approval; proposals in `design-proposals.md` remain the starting point)

Standalone Compact now for an idle personal Codex context (R3, R4.3 is moot until worker support, R6.4, R7.2). Summary only, to be designed in a follow-up once Increment 1 settles Q5:

- A transactional upgrade from schema 26 to 27 adds a context-observation row per context and a maintenance receipt/claim table, with an older-builds-cannot-open note (`storage.rs` `UPGRADES`), and writes the claim before the mutating request.
- Reuse `CompactionProgress` in `providers/codex/compaction.rs` (request acknowledgement, matching `contextCompaction` item and successful turn), a context-resume path that fabricates no `AgentRun`, shared provider capacity, checked shutdown, no automatic resend after restart.
- Account limits persistence across restart can ride the same migration (Q4).

## Data flow (Increment 1)

```mermaid
flowchart LR
    CX[Codex turn: tokenUsage/updated] --> A[codex/usage.rs decode and validate]
    CL[Claude stream: assistant usage, result, rate_limit_event] --> B[claude/stream.rs capture]
    A --> S[(agent_runs.snapshot $.context_usage)]
    B --> S
    B --> L[ProviderLimitsStore, memory]
    R[Refresh limits: account/read + account/rateLimits/read] --> L
    S -->|RunChanged| W[Workbench.context_usage]
    L -->|ProviderLimitsChanged| P[Workbench.provider_limits]
    W --> T[Tauri commands] --> U[Composer pie, popover, Settings > Agent]
    P --> T
```

## Risks

- **Occupancy semantics (Codex)**: `last.totalTokens` as the footprint is a product interpretation of a schema field (the evidence says so). If a deliberate observation disagrees, the pie becomes a plain "last reported tokens" figure and REQ-095's percentage wording changes before acceptance (Q5).
- **Claude Code figures**: the footprint and `utilization` interpretations are unproven until fixtures and one real turn confirm them; until then they may only be shown as approximate or not at all.
- **Late usage**: a final usage update after process termination is lost; the previous observation stays and is not mislabeled.
- **Refresh limits starts the provider program** (no model, no thread). It needs a signed-in Codex and can time out; failures are visible and keep the last good data.
- **Older builds** drop `$.context_usage` when they rewrite a snapshot (loss of a derived value only).
- **One session mode** (SPEC-015 T18) sends Ask to the shared worker context, whose runs use another context id than the discussion's row; see Q2.
- **Windows-only validation** here: macOS commands are listed in tasks but cannot run on this host.

## Open questions

1. **Claude Code chats**: should the pie show an approximate fill from the size Claude Code reports for its last request (labeled approximate), or stay blank for Claude Code until that is proven? Proposed: show it after one verified real turn; blank before.
2. **One session mode**: when Ask messages share the specification's single worker session, should the pie show that shared session's use (what the next message will actually continue) or the discussion's own context? Proposed: the shared session, labeled as such, in a follow-up task after Increment 1.
3. **Compact now in Increment 1**: REQ-095 lists it, but it needs the database change of Increment 2. Show it disabled with a "Not available yet" tooltip, or leave it out until Increment 2? Proposed: disabled with tooltip.
4. **After restart**: account limits are blank until you press Refresh limits (nothing is saved to disk in Increment 1). Is that acceptable, or should Increment 2 remember the last reading?
5. **Verification cost**: confirming the figures needs one short real turn on Codex and one on Claude Code, each using a little of your usage. May the implementation run them once, or should it rely on recorded fixtures only and label the numbers unverified?
