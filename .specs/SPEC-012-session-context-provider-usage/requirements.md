# Requirements Document: Session context and provider usage

Status: **In progress (2026-10-16 review): Increment 1 is implemented and merged to main; Increment 2 is not authorized.** Increment 1 (approved by the user on 2026-10-12, decisions U1 to U8 in the [design](design.md#user-decisions-2026-10-12)) delivers the read-only context meter (R2), Codex account limits with Refresh limits (R5, R6.1 to R6.3) and Claude Code usage from the user's own runs in the Tauri desktop app, with no schema change; it is tracked in [tasks](tasks.md). Not delivered and not authorized: Compact now (R3, R6.4 and the persistence of R7.2), Single worker context controls and known inputs (R1.2, R1.3, R4), and real-provider verification of the figures (T13, pending the user's runs). The macOS Swift exposure is dropped: the native app and the UniFFI crate are no longer maintained. This document stays the full requirement set; the design says which parts each increment covers.

## Introduction

Authors cannot currently inspect session token usage or provider account limits in Peer Spec. Personal discussion contexts and specification worker contexts are separate, and worker compaction currently runs before a later explicit job. This change provides context inspection, explicit immediate compaction and account-limit visibility in the desktop application, starting with the existing Codex integration and including Claude Code usage from its own runs.

Scope includes global, inline and detached personal discussions and the Single worker context in Activity. It excludes a full model-visible prompt dump, automatic model/provider switching, new provider integrations, autonomous compaction, billing history, credit purchases/reset redemption, login management and Electron presentation. A future provider must advertise each capability independently; unsupported metrics and operations remain explicit.

## Glossary

- **Personal context**: The provider continuity bound to one local discussion, shared by its native presentations.
- **Worker context**: The specification-owned continuity used by Single worker, separate from every originating personal discussion.
- **Reported context footprint**: A provider's latest token-usage observation for a context. It is a historical estimate of occupancy, not a guaranteed count of the next assembled prompt or a cumulative usage total.
- **Known inputs**: The app's captured source, posted input/delivery evidence, selected skills, grounding and instruction-source evidence for a submitted action. Available/readable files are not proof that a provider read them.
- **Account limits**: Provider-reported metered buckets and quota windows shared by the connected account; they cannot be attributed solely to one Peer Spec discussion.
- **Maintenance operation**: An explicitly admitted context-compaction lifecycle, independent of posting a message or requesting source edits.

## Requirements

### Requirement 1: Inspect the correct context

**User Story:** As an author, I want to inspect the context used by my chat or worker, so that I understand what is continuing and what I am compacting.

#### Acceptance Criteria

1. WHEN the user opens Session context from a discussion, THE app SHALL identify that discussion's personal context, provider, last effective model, continuity state and most recent observation time; all presentations of the same discussion SHALL show the same core-owned state.
2. WHEN the user opens Worker context in Single worker Activity, THE app SHALL identify the specification-owned worker separately from the originating personal chat and show pending next-request context actions; selecting either inspector SHALL NOT switch the other's context.
3. WHEN known inputs are inspected, THE app SHALL distinguish captured source and input actually submitted to the provider from material available for on-demand reading and delivery that remains uncertain; unposted drafts and unrelated private discussions SHALL NOT be represented as submitted context.
4. IF no provider thread, retained input evidence or supported context metric exists, THEN THE app SHALL identify that absence explicitly; opening an inspector SHALL NOT create/resume a thread, submit input or require debug diagnostics.

### Requirement 2: Report context usage honestly

**User Story:** As an author, I want a readable context meter, so that I can decide when to compact without confusing it with account usage.

#### Acceptance Criteria

1. WHEN a valid provider usage observation and matching positive context-window size are available, THE app SHALL show the last reported footprint, context-window size and approximate percentage used, with model and observation provenance; cumulative usage SHALL NOT supply the occupancy numerator.
2. WHEN the provider supplies cumulative or token-category usage, THE inspector SHALL present it separately with its reported scope; cached input and reasoning output SHALL NOT be added again to totals that already contain them.
3. IF counts are invalid or the window is unknown, THEN THE app SHALL show unavailable fields without inventing zero usage, estimating from characters or selecting a hard-coded model limit; a footprint exceeding the window SHALL remain visible without overflowing the visual meter.
4. WHEN compaction, context replacement, a model change or restart makes the prior footprint historical, THE app SHALL label or invalidate it appropriately and SHALL NOT claim a new footprint until matching provider evidence arrives.

### Requirement 3: Compact an idle context explicitly

**User Story:** As an author, I want Compact now, so that I can reduce a long session's context without sending another task.

#### Acceptance Criteria

1. WHEN the user invokes Compact now for a bound, compatible idle personal context or a settled Single worker context, THE core SHALL admit one correlated maintenance operation against the observed context identity and revision, expose progress and provide explicit cancellation without posting a message, enqueuing an edit or applying source changes.
2. WHILE the context has an active turn, pending delivery, maintenance or unresolved continuity, THE core SHALL refuse immediate compaction with an actionable reason; worker compaction SHALL also require no unsettled editing jobs or pending mode transition. Sending, resetting or dispatching against the same context SHALL NOT race admitted maintenance.
3. WHEN compaction is reported, THE app SHALL acknowledge success only after the request acknowledgement and the matching completed compaction item and successful maintenance turn; acknowledgement alone or elapsed time SHALL NOT imply completion.
4. IF compaction is unsupported, definitively rejected, cancelled, interrupted or has an uncertain outcome, THEN THE app SHALL preserve history/drafts, distinguish safe refusal from uncertain continuity, retain recovery evidence and prevent blind retry or ordinary continuation through an unresolved fence. It SHALL NOT silently replace the context or submit an editing turn.
5. WHEN compaction completes, THE app SHALL retain context identity, permissions, discussion/source history and outstanding review decisions; it SHALL show observed before/after usage when available without promising reduced usage, complete preservation of provider memory or restored account quota.

### Requirement 4: Preserve deferred worker context controls

**User Story:** As an author, I want immediate and next-request maintenance to be distinct, so that inspecting context does not change queued work.

#### Acceptance Criteria

1. WHEN the user selects Compact before next request or Fresh context for next request, THE app SHALL retain SPEC-002's existing behavior: capture the command for a later explicit worker submission without starting a provider immediately or rewriting previously admitted jobs.
2. WHEN either deferred action is pending, THE worker inspector SHALL identify its timing and distinguish it from an admitted or completed Compact now operation.
3. WHEN immediate worker maintenance completes or fails, THE core SHALL leave a previously selected deferred command and queue state unchanged; immediate maintenance SHALL neither resume a paused queue nor satisfy an editing prerequisite.

### Requirement 5: Show provider account limits

**User Story:** As an author, I want provider usage windows and reset times, so that I can plan work around account limits.

#### Acceptance Criteria

1. WHEN supported account-limit data is available, THE app SHALL show the connected provider's metered buckets, percentage used/remaining, reported window duration, reset time in the user's local timezone and last successful observation time, and SHALL identify the scope as account-wide.
2. WHEN several buckets are reported, THE app SHALL preserve their identifiers and labels without adding their percentages together, displaying a legacy mirror twice or assuming fixed five-hour/weekly windows; unknown durations or reset times SHALL remain explicit.
3. IF limits are unsupported, unauthenticated, inaccessible, malformed or unavailable, THEN THE app SHALL identify the condition without substituting zero usage, reading credentials or scraping provider websites/logs. API-key mode SHALL NOT be presented as a ChatGPT subscription allowance.
4. WHEN an observation becomes stale, refresh fails or a reported reset time passes, THE app SHALL retain the last successful data with its historical status and visible failure where applicable; time passing SHALL NOT reset usage locally. Account/provider changes SHALL prevent displaying the previous account's data as current.
5. WHEN a limit is reached, THE app SHALL show the provider's reported limit state and available reset information; the display SHALL NOT purchase/redeem credits, notify another person, change model/provider, replay failed input or infer successful provider admission.

### Requirement 6: Bound reads and preserve provider lifecycle

**User Story:** As an author, I want usage information without background agent work, so that inspection remains predictable.

#### Acceptance Criteria

1. WHEN an inspector or Settings usage page opens, THE app SHALL read the app's retained snapshots without starting a provider process, thread or model turn. An explicit Refresh limits action MAY start a bounded model-free metadata read using the configured executable and current authentication.
2. WHILE an explicitly authorized provider lifecycle is active, THE core SHALL accept supported usage/limit notifications only for their proper context or account scope, coalesce redundant observations and prevent delayed events from updating a replaced context or provider identity.
3. WHEN Refresh limits is repeated or multiple windows request it, THE core SHALL coalesce compatible reads, expose cancellable progress/failure and bound concurrent metadata work; no permanent polling process or listener SHALL be introduced.
4. WHEN the app stops or closes active work, THE maintenance lifecycle SHALL participate in checked cancellation/shutdown and existing shared provider-capacity enforcement; restart SHALL recover abandoned maintenance without replaying it or automatically resuming queued work.

### Requirement 7: Preserve contracts and demonstrate native usability

**User Story:** As an author, I want context controls that fit the existing workbench, so that I can use them without losing drafts or changing source authority.

#### Acceptance Criteria

1. WHEN any new control is used, THE app SHALL preserve drafts, reading position, source authority, captured approval, personal/worker isolation and review decisions; provider compaction SHALL NOT remove local discussions, source history or proposals.
2. WHEN context/maintenance persistence and native bridge contracts are introduced, THE release SHALL transactionally migrate existing state and regenerate matched bindings, retain old histories with unknown telemetry, refuse unsupported database versions and recover uncertain maintenance across cooperating app instances. Telemetry caches SHALL contain no credentials, account email or copied hidden provider prompt.
3. WHEN the controls are presented, THE app SHALL use native, sentence-case, keyboard-accessible controls, semantic colors and accessible textual values; optional explanation SHALL use an accessible info popover while actionable failures remain visible.
4. WHEN implementation is accepted, THE rebuilt production app SHALL demonstrate global/inline/detached discussions and Single worker Activity at representative narrow/default sizes, light/dark appearances and keyboard/VoiceOver access, including unknown/stale data, active compaction, long labels and visible neighboring controls. Evidence SHALL distinguish actual-app checks from planning diagrams and automated fixtures.
