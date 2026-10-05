# Design proposal: Session context and provider usage

Status: **Preliminary proposal for review, 2026-10-04. Requirements approval pending.**

The user confirmed a usage meter and known inputs with explicit unavailable details. This document supplies the requested design proposal before the formal requirements gate. It recommends one direction and evaluates alternatives; it does not replace the later approved `design.md` or authorize implementation.

## Proposed experience

Add a small **Context 62%** button to the shared discussion status area above the composer, beside existing activity feedback. It opens a native **Session context** popover. Avoid adding another main-workbench toolbar control or crowding the existing approval/model/reasoning/send row. At narrow widths, the context button keeps its accessible name and can use a compact gauge icon/value; run status and Stop remain reachable. Unknown usage reads **Context —** with an accessible “Context usage unavailable” value. An unbound discussion shows **No agent context** in the inspector.

The popover has three compact sections:

| Section | Example presentation | Meaning |
| --- | --- | --- |
| Context | Personal chat · Codex · effective model; approximate meter; “155,000 of 250,000 tokens”; “Last reported at 14:32” | Latest provider observation for this context, labeled historical when necessary |
| Known inputs | Last submitted message/version; captured specification revision/files; selected skills; instruction-source paths; on-demand discussion/source grounding | Evidence of app-supplied input and availability, without claiming a complete provider prompt or read log |
| Actions | **Compact now**, **Start new agent context**, **Provider usage…** | Explicit context maintenance/reset and navigation to account usage |

Values above are illustrative fixture data, not observed account/model usage or a model-limit promise. Show input/output/cache/reasoning and provider cumulative totals in an optional disclosure, with their scope stated. The main meter uses the provider's latest footprint, never its cumulative total. Long paths belong in a scrollable disclosure with selectable text. Use one small accessible info popover for the approximate-meter and compaction explanation. Failures and uncertainty stay visible beside actions.

**Start new agent context** reuses the existing explicit personal-reset operation. Explain that it replaces future provider continuity while retaining local history; it does not invoke a model. Preserve the current action's availability and source guarantees. Compact now is disabled with a visible reason while busy, unsupported or unbound; lack of a usage metric alone does not disable a verified compaction capability.

In Single worker **Activity**, turn the existing Worker context affordance into a popover with the same meter/details component and an explicit **Specification worker** heading. Its actions are **Compact now**, **Compact before next request** and **Fresh context for next request**. Show an existing pending next-request command separately. The originating chat continues to show its personal context, even when its composer is preparing/submitting a worker handoff. Immediate worker maintenance requires a settled worker and no unsettled jobs or pending mode switch; it never pauses/resumes work itself.

Add **Provider usage** to Settings, using whichever native navigation implementation is current when this increment is implemented. Show Codex, authentication mode, account-wide bucket/window rows, **Last updated**, and **Refresh limits**. A Session/Worker context link opens that same page; it does not refresh implicitly. Keep authentication, executable and model settings under their existing owners. No account email or credential is needed on the usage page. Use provider labels plus duration for windows, for example “Primary · 5 hours” only when the duration actually equals five hours. Preserve bucket IDs where labels are absent.

The Settings page contains quota data shared with other clients. The context popover contains one context's usage. Compaction can consume provider usage and does not restore a subscription allowance. Optional explanations state these limits without persistent instructional paragraphs.

## Repository baseline and fit

| Evidence | Observed behavior and implication |
| --- | --- |
| [`agent/types.rs`](../../crates/peer-spec-core/src/agent/types.rs), [`continuity.rs`](../../crates/peer-spec-core/src/agent/continuity.rs) | `AgentRun.context_id` is a product identity; provider thread IDs stay private. `agent_continuity` retains verified boundaries and pending-delivery fences. Inspector/maintenance must resolve authority in Rust. |
| [`runner.rs`](../../crates/peer-spec-core/src/agent/runner.rs) | Each explicit run owns a short-lived transport, creates/resumes verified continuity and then submits `turn/start`. There is no existing permanently connected usage monitor to reuse. |
| [`runner/session.rs`](../../crates/peer-spec-core/src/agent/runner/session.rs) | Frames are filtered by thread/turn before ordinary notification handling. Account events have a different scope and cannot be added below that thread filter. Automatic compaction items are currently recorded for non-personal contexts. |
| [`runner/context.rs`](../../crates/peer-spec-core/src/agent/runner/context.rs), [`prompt_protocol.rs`](../../crates/peer-spec-core/src/agent/prompt_protocol.rs) | Worker compaction already checks installed schema and waits for request acknowledgement, matching item and matching successful turn. Extract/reuse that contract for standalone maintenance rather than treating `{}` as success. |
| [`scheduling/context.rs`](../../crates/peer-spec-core/src/agent/scheduling/context.rs), [`scheduling/commands.rs`](../../crates/peer-spec-core/src/agent/scheduling/commands.rs) | Single worker contexts rotate on configuration, settled-job count, selected inactivity or explicit fresh input. Deferred context actions are captured by future submission, independently of private Ask history. |
| [`AgentComposer.swift`](../../macOS/PeerSpecApp/Features/Agent/AgentComposer.swift), [`AgentControls.swift`](../../macOS/PeerSpecApp/Features/Agent/AgentControls.swift), [`EditingActivity.swift`](../../macOS/PeerSpecApp/Features/Agent/EditingActivity.swift) | Shared composers already adapt their control rows; Activity has explicit deferred worker context controls. Extend those owners with shared presentation rather than a new screen-wide control system. |
| [`AgentPresentation.swift`](../../macOS/PeerSpecApp/Features/Agent/AgentPresentation.swift), [`ProviderSettingsView.swift`](../../macOS/PeerSpecApp/Features/Agent/ProviderSettingsView.swift) | Personal context reset and retained Settings navigation already exist. The new page must preserve drafts and immediate-save versus Save behavior. Coordinate its section addition with SPEC-011's proposed navigation changes. |
| [`storage.rs`](../../crates/peer-spec-core/src/storage.rs), [`agent/persistence.rs`](../../crates/peer-spec-core/src/agent/persistence.rs) | Current schema version is 9; active reservations reference agent runs/discussions. Standalone maintenance needs durable ownership/recovery without inventing a chat run or source capture. |

Direct source search found no handlers/types for `thread/tokenUsage/updated`, `account/rateLimits/read`, `modelContextWindow` or `cachedInputTokens` in the inspected core/FFI/native source. Existing debug-only `provider-context.json` is diagnostic input evidence; it is neither a complete provider prompt nor a product context viewer, and scratch cleanup may remove it. Reuse retained admission/capture/boundary/message evidence instead. Missing cleaned-up detail remains unavailable.

See [local protocol evidence](evidence/provider-protocol.md) for schema verification. The current public app-server documentation describes manual compaction progress through normal turn/item events, token notifications and account-limit reads; its latest surface must not substitute for checking the selected executable. [Official OpenAI documentation](https://developers.openai.com/codex/app-server).

Keep existing [Rust/native ownership](../SPEC-001-local-macos-workbench/adrs/002-reusable-rust-core.md) and [per-specification editing authority](../SPEC-002-agent-editing-coordination/adrs/001-per-specification-editing-authority.md). Both files currently say Proposed while recording earlier user selections; this proposal does not promote their status. Immediate worker compaction adds a separate explicit operation alongside SPEC-004 Requirement 5; it does not reinterpret the deferred command as immediate.

## Recommended technical direction

### Provider evidence and normalized snapshots

Keep finite, typed product records in Rust, exported through matched UniFFI records. Suggested responsibilities, to finalize after requirements approval:

- **Context snapshot**: personal/worker target, local context ID/revision, last effective model, continuity/maintenance state, latest observed usage, retained known-input references and pending worker action.
- **Context usage**: latest and provider cumulative token breakdown, optional positive window size, originating run/maintenance identity, effective model and observed time. Preserve provider counts rather than recomputing additive totals.
- **Provider limits**: ephemeral provider/authentication generation, optional opaque account binding retained only in Rust, normalized buckets/windows, read time, freshness and typed unavailable/failure state. No credentials/email/raw auth response in product snapshots or logs.
- **Maintenance receipt**: stable caller operation ID, target/context revision, observed lifecycle IDs, phase, before/after observations and typed terminal/recovery outcome. Maintenance is separate from `AgentActionIntent`, proposal publication and editing settlement.

Codex-first normalization uses the installed schema's `thread/tokenUsage/updated.tokenUsage.last.totalTokens` as an **approximate last reported footprint** and `modelContextWindow` as its denominator. Display `tokenUsage.total` separately as the provider's cumulative total for that thread, without promising it covers deleted/replaced contexts or every client. This numerical mapping is a proposed product interpretation: schema shape is verified, but live occupancy semantics remain to be established with the selected provider before claiming accurate acceptance evidence. If live observations do not support that interpretation, the finalized design must choose a truthful “last reported tokens” presentation and update the percentage requirement before approval, rather than silently substitute a counter.

Validate nonnegative counters, a positive supplied denominator and bounded identifiers before publication. Preserve a footprint above the denominator numerically; clamp only the visual bar. Do not add cache/reasoning subset counts to totals. A context/model change invalidates the old meter; before/after compaction observations require matching context, model and event provenance. Successful compaction without new telemetry says **Compacted · Usage not yet reported** and retains the previous value as historical.

Account reads prefer a non-null `rateLimitsByLimitId` map and use the legacy single bucket only when the map is absent/null. An explicitly empty map remains empty. Treat notification payloads as sparse bucket updates: merge only supplied fields into the matching baseline; nullable metadata does not automatically clear prior observations. Because windows/limit states may be ambiguous, mark the snapshot for an authoritative refresh rather than mixing contradictory reset epochs. Do not infer a safe available allowance from a sparse notification. Validate supported percentages/durations/timestamps; invalid fields become unavailable with a diagnostic. Remaining percentage is bounded `100 − usedPercent`; do not add percentages across windows/buckets. Exact additional provider fields stay out of the first UI unless required to explain a reported reached limit.

Account data remains in memory and is unavailable after restart until an explicit read or an authorized provider lifecycle supplies it. Key it to the configured executable, effective backend/authentication mode and connection generation; bind to the returned account ID when supplied without exporting it. Each new metadata connection validates its account before publishing. Clear older data on detected identity change, and do not merge account snapshots across unverified connections. An undetected external account switch leaves only a timestamped historical observation until refreshed, never an assertion about the currently selected account.

### Reads without hidden agent work

Opening native views reads local snapshots only. **Refresh limits** starts one bounded Rust-owned metadata subprocess using the configured executable: initialize, `account/read` with refresh disabled, compatible `account/rateLimits/read`, then checked termination. It never calls `thread/start`, `thread/resume` or `turn/start`, activates a skill or performs login. Use a 15-second request deadline and at most one metadata read per configured provider per workbench; compatible simultaneous requests share its result. Cancellation terminates the owned process without discarding a previous valid snapshot. Cross-process metadata work must have a bounded admission rule in the finalized design; a second cooperating instance receives Busy rather than creating unbounded subprocesses.

During an explicitly authorized chat/worker/maintenance lifecycle, collect supported usage notifications and perform at most one account-limit baseline read during setup. A metadata failure cannot prevent the user's otherwise valid turn. Route account updates before thread filters, context usage by verified thread/context/model generation, and compaction events by their lifecycle owner. Telemetry remains advisory; it cannot satisfy pending-delivery fences or establish source completion.

No recurring network poll, app-start provider, background listener or timer-created subprocess is proposed. At 60 seconds after an account read, label it **Last reported**; refresh failure or a passed reset time labels it **Stale** immediately. The time threshold describes freshness, not account reset or provider availability. Local countdown rendering never launches a read. A real provider turn remains the authority on admission/errors; a stale gauge does not block sends, auto-retry or switch models.

### Standalone compaction lifecycle

```mermaid
sequenceDiagram
    actor Author
    participant Native as Native context inspector
    participant Core as Rust context authority
    participant Provider as Codex app-server
    Author->>Native: Compact now
    Native->>Core: Operation ID + target + observed context revision
    Core->>Core: Atomically claim target and shared capacity
    Core->>Provider: Resume same thread with verified boundary
    Core->>Core: Persist pending-maintenance fence
    Core->>Provider: thread/compact/start
    Provider-->>Core: RPC acknowledgement
    Provider-->>Core: Matching turn + contextCompaction item lifecycle
    Provider-->>Core: Successful turn completion
    Core->>Core: Commit receipt, settle fence and release claim
    Core-->>Native: Compacted; new usage if reported
```

Require an existing verified binding. Resume without assembling/submitting new human input, creating a scratch source proposal or changing permissions, model selection or saved instruction authority. Reuse policy checks and boundary verification through a context-resume contract that does not require fabricating an `AgentRun`/discussion capture. A missing thread refuses maintenance and offers the existing explicit fresh-context recovery.

The proposed state sequence is **Admitted → Resuming → Requested → Compacting → Completed**. Refusal before a mutating RPC is **Rejected**. A definitive compact rejection settles its fence safely; loss after a mutating resume/compact request, conflicting lifecycle IDs, timeout or cancellation with no authoritative settlement becomes **Recovery required**. A process exit alone cannot prove that the remote/provider context was unchanged. Use explicit provider interruption where available and checked process termination; preserve uncertainty until verified recovery or explicit fresh-context replacement. No automatic resend after restart.

Persist claims/fences before the corresponding mutating request. Request ID, thread ID, maintenance turn and item IDs must correlate, including events that arrive before the RPC acknowledgement. Reuse and extend `CompactionProgress`, testing reordered/duplicate/unrelated frames. Do not count automatic mid-turn compaction as completion of a separate manual request. Record automatic compaction against both personal and worker contexts as provider-observed maintenance history without triggering another action.

Maintenance claims use existing OS lease/owner concepts and the shared four-provider capacity, with a context-specific exclusion checked by sends, reset, worker dispatch/mode selection and deletion. Source proposal decisions remain independent and source writes remain unchanged. Do not hold a SQLite transaction while waiting on a provider. If capacity or target is busy, return Busy and require another explicit click; do not queue a surprise compaction. Worker admission requires the queue to be fully settled, and does not consume or clear an existing deferred action.

### Persistence and compatibility cost

A standalone operation cannot be represented safely by an informational Swift flag. The recommended design adds durable context observations/maintenance receipts and claims in Rust storage, with a transactional schema upgrade from version 9. The precise table/index/foreign-key layout, integration with existing `agent_reservations`, version number and older-version upgrade chain must be selected in `design.md` after requirements approval. Legacy observations start unknown; do not backfill inferred token counts from transcripts or scratch logs. Persist at most the latest usage observation per context plus explicitly retained maintenance receipts; do not store every streaming event. Retention/deletion must follow the owning discussion/specification without modifying source history or provider-owned storage.

This adds new typed core/UniFFI snapshot and maintenance methods, regenerated by `scripts/build-app.sh`. Provider IDs/auth details remain Rust-private. Match app/core/bindings in one release; older binaries will refuse the upgraded database, and no downgrade claim is proposed. No new external dependency, provider message format, source-writing permission or peer wire protocol is needed. This is a material persistence/lifecycle extension even though its UI is small.

## Alternatives evaluated

| Alternative | Evaluation |
| --- | --- |
| Estimate usage from local characters, model-name lookup or cumulative totals | Reject: provider-held tool history/instructions, compaction and cache accounting make this a misleading occupancy meter. Explicit unknown values satisfy the confirmed scope. |
| Send `/compact` as an ordinary prompt or silently create a fresh thread | Reject: the former can become a normal instruction; the latter loses identity. Reuse the verified compaction RPC lifecycle. |
| Keep a permanent app-server solely to poll limits | Reject for this increment: it changes startup/shutdown/process ownership and creates hidden background work. Opportunistic events plus explicit model-free refresh fit current transports. |
| Offer only deferred compaction everywhere | Existing worker behavior stays useful, but it does not let a user compact an idle personal session now. Recommend a separate explicit maintenance operation. |
| Add multiple provider adapters now | Defer: only the current Codex integration has been inspected. Use independent finite capability states without a speculative plugin/framework hierarchy. |

## Acceptance evidence and later dependencies

These obligations map the proposal to requirements; they are not an approved task list.

| Requirements | Focused evidence required |
| --- | --- |
| 1–2 | Normalize real/versioned schema fixtures; distinguish latest versus cumulative/subset tokens; unknown/negative/oversize data; wrong context/model and late updates; retention after restart/reset/scratch cleanup; known-input submitted/available/uncertain labels. |
| 3–4 | Transcript-driven compaction with acknowledgement only, success, duplicate/reordered/wrong item/turn events, rejection, active-context refusal, cross-instance claim, capacity full, cancellation/crash before/after send, unresolved fences, unchanged source/history/drafts, unchanged deferred commands and queue state. |
| 5–6 | Multi-bucket/legacy/empty/sparse account fixtures, malformed fields, API-key/unauthenticated cases, auth generation/account switching, passed reset/stale/failed reads; subprocess capture proves view opens create no processes and Refresh limits submits no thread/model request; concurrent refresh, timeout, cancellation and checked shutdown. |
| 7 | Transactional old-state migration and rollback on failure, legacy unknown telemetry, maintenance lease recovery, regenerated FFI round trips, native shared session state and actual-app acceptance. |

Use existing continuity, session-protocol and scheduling test patterns under `crates/peer-spec-core/src/agent/`; select narrow filters through `scripts/test-core.sh -p peer-spec-core <filter>`. Extend the native conversation/activity/settings drivers with a focused context/usage mode rather than running every suite. Build the matched complete app with `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh` when implementing native changes.

Actual-app acceptance should inspect 900 × 600 and 1280 × 820 windows, a 420-point floating conversation where space permits, inline/global/detached discussions, long effective model/paths/bucket labels, active run status/Stop, open outline/discussions and the Activity queue/review area. Check light/dark, keyboard focus, accessible gauge values, VoiceOver action labels, visible help popover, scrollable details and unavailable/busy/recovery states. Preserve the neighboring approval/model/reasoning/send controls and drafts/reading positions. Drawings and builds alone are not acceptance evidence.

Before final design approval, validate latest-token occupancy semantics with intentional provider observation or a version-matched primary implementation contract, and finalize metadata identity/claim rules and the transactional migration. Any model-backed live compaction verification must be selected explicitly because it consumes provider usage. This planning run did not start a model, read account limits, compact an actual session, run product tests or inspect the proposed controls in a rebuilt app.
