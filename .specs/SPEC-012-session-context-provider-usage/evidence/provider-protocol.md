# Provider protocol evidence

Date: **2026-10-04.** Investigation only; no model or account call was performed.

## Reproducible local discovery

The PATH executable `/opt/homebrew/bin/codex` reports `codex-cli 0.152.0`. It is an inspected example, not proof of the executable currently saved in a user's Peer Spec settings.

```sh
codex --version
codex app-server generate-json-schema --experimental --out <temporary directory>
```

The actual output directory was `/private/tmp/peer-spec-context-schema-20261004`. Both commands returned exit code 0. Codex emitted a warning that it could not create PATH aliases in the restricted environment; schema generation succeeded. No installation or alias change was made.

The [generated contract summary](codex-0.152.0-contract-summary.json) extracts properties, relevant definitions and original schema SHA-256 hashes. It was generated from these files rather than inferred from online examples. It excludes account data and credential contents. Temporary full schemas are not required to consume this planning set; regenerate them for later verification.

## Observed surface

| Generated schema | Verified fields or contract | Planning implication |
| --- | --- | --- |
| `v2/ThreadTokenUsageUpdatedNotification.json` | Required `threadId`, `turnId`, `tokenUsage`; required `last` and `total` breakdowns; nullable `modelContextWindow`; input/cached/output/reasoning/total counters | Support correlated observations with unknown window size. The schema does not document exact live occupancy semantics, so the proposed percentage interpretation still needs semantic verification. |
| `v2/ThreadCompactStartParams.json`, `ThreadCompactStartResponse.json` | Required string `threadId`; object response | The request targets an existing provider thread. Response shape alone does not prove completed compaction. |
| `v2/GetAccountParams.json`, `GetAccountResponse.json` | Explicit refresh control and account/authentication result | Metadata refresh can query authentication without adding login management or exposing account email. |
| `v2/GetAccountRateLimitsResponse.json` | Required legacy `rateLimits`; nullable keyed `rateLimitsByLimitId`; optional account ID; primary/secondary windows | Distinguish missing versus empty multi-bucket data and preserve bucket identity. |
| `RateLimitWindow` definition | Required integer `usedPercent`; nullable duration and reset timestamp | Durations and reset times may be absent. No fixed window schedule is justified. |
| `v2/AccountRateLimitsUpdatedNotification.json` | Required `rateLimits` snapshot; description explicitly identifies sparse rolling updates and nullable metadata that does not clear a previous value | Merge only compatible available fields into an authoritative baseline, or request refresh. Do not blindly replace the complete account view. |
| `ClientRequest.json` | `thread/compact/start`, `account/read`, `account/rateLimits/read`, `account/usage/read` and account-management methods are advertised | Select only maintenance and read-only metadata methods for this increment; advertising management methods does not authorize their use. |
| `ThreadReadResponse.json`, `ThreadResumeResponse.json` | Inspected `Thread` properties describe history/status/identities; no explicit context occupancy snapshot in those properties | Retain live usage observations locally. Stored history reads are not a supported occupancy refresh in this inspected surface. |

Searching the generated `ClientRequest` method variants for context/compact/token/usage/account/metrics found no complete model-context read method. This is a bounded claim about 0.152.0's advertised client requests, not a guarantee about newer versions or private provider internals. Its presence/absence in logs was not investigated, and the proposal does not require reading provider-owned logs.

## Repository evidence and coverage

Codebase-memory project `peer-spec` was ready with graph generation `2026-10-04T16:50:49Z`. Targeted symbol discovery, a both-direction one-hop trace of `runner.open_thread`, an exact source snippet of `TurnSession.handle_provider_frame`, and direct reads of context/continuity/scheduling/persistence/native owners grounded the proposal. Broad ranked discovery was narrowed to exact symbols; its truncated result pages are not used for exhaustive claims.

`check_index_coverage` checked all relied-on initial source/specification paths and the core agent/FFI scope. It reported partial coverage for `EditingActivity.swift` and `ConversationWorkspace.swift`, including changed Activity metadata. Direct source reads covered those files' reported ranges and the affected controls. `.local` exists but contains no memory/business entries; no project memory was available to load. Source search included hidden paths and excluded `.git` and generated/build content where appropriate.

Direct source search across `crates/peer-spec-core/src`, `crates/peer-spec-ffi/src` and native source found no occurrences of the exact telemetry identifiers `thread/tokenUsage/updated`, `account/rateLimits`, `modelContextWindow` and `cachedInputTokens`. This supports the inspected telemetry baseline; graph absence alone was not used as proof.

## Official reference and limitations

The official app-server page was searched and fetched, then opened independently. It describes token-usage notifications, account limits and manual compaction using ordinary turn/item progress. It also identifies the item lifecycle as the replacement for the legacy compact notification. [Official OpenAI app-server documentation](https://developers.openai.com/codex/app-server).

The repository already enforces worker-compaction acknowledgement/item/turn correlation in `runner/context.rs`. The protocol summary proves advertised shapes only. It does not prove supported authentication, accurate context-percentage semantics, production event ordering, sandbox equivalence during standalone resume, quota availability, cancellation settlement or complete preservation of provider memory. These are implementation/design verification obligations, not achieved properties.

No product code, database, generated UniFFI source or provider configuration changed. No account usage was read, actual session compacted, product suite/build run, or proposed native UI rendered.

## Increment 1 implementation check (2026-10-12)

The Windows implementation host has `codex-cli 0.160.0`. `codex app-server generate-json-schema --experimental --out <temporary directory>` was run once to confirm the fields Increment 1 decodes; no account, model or thread call was made. SHA-256 of the files relied on:

| Generated schema (`v2/`) | SHA-256 | Fields decoded |
| --- | --- | --- |
| `GetAccountParams.json` | `30b545275f60975b55bd6fbaafd70f15505801d14168ee82d3931b6e93c78aab` | `refreshToken` (sent as `false`) |
| `GetAccountResponse.json` | `67ac3095b058a7d3c1627ff4dd9e52c8ee3c55f961cb1b980959ac15336d6827` | `account.type` (`chatgpt`, `apiKey`, `amazonBedrock`), `requiresOpenaiAuth`, the ChatGPT account identifier; the e-mail is never deserialized |
| `NullableGetAccountRateLimitsParams.json` | `072f813ca1c696831a7f2fbd934feaa8cad228a6b3d44a4be8877547c796341b` | none (sent as `null`) |
| `GetAccountRateLimitsResponse.json` | `cb9655e68130116f634ed9353e45b336492e6069a6628f424d1cd52e54eda0e0` | `rateLimitsByLimitId` (preferred), legacy `rateLimits` (only without the map), `ordinaryUsageAllowed`, `accountId`; per bucket `limitId`, `limitName`, `planType`, `rateLimitReachedType`, `primary`/`secondary` (`usedPercent`, `windowDurationMins`, `resetsAt`) |
| `AccountRateLimitsUpdatedNotification.json` | `37326ef0364007be0c8f92bf5cd228941b513f87266edd566d694409b5aa5b8b` | the sparse `rateLimits` snapshot, merged field by field |
| `ThreadTokenUsageUpdatedNotification.json` | `aba4f6c7e4a19b2b842c08ee793b57000c07dafd57b922ad0d8e7c76609108c2` | `threadId`, `turnId`, `tokenUsage.last`, `tokenUsage.total`, nullable `modelContextWindow` |

`account/usage/read` is not called (U3). Claude Code 2.1.293's `assistant` usage, `result.modelUsage[...].contextWindow` and `rate_limit_event` fields were not checked against a schema (none is published); the decoder accepts snake_case and camelCase, seconds and milliseconds, and treats any other shape as unavailable (U4).

All behavior was validated with the scripted `fake-codex` and `fake-claude` only. Real-provider figures, event order, Codex's `last.totalTokens` as the footprint and Claude Code's `utilization` scale are **pending: user's real runs** (T13, U8).
