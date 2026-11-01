# ADR-001 — A side chat forks the parent's provider session when it can

Status: **Proposed (2026-10-31).**

## Context

A side chat must know the parent discussion. Peer Spec already has two ways to give a new agent session a
discussion's history:

- resuming the discussion's own provider session (`continuity::load`);
- sending the whole transcript as untrusted context (`capture::untrusted_entries`). Side asks do this (`asks.rs`).

Resuming the parent's session for a side chat would change the parent's session. Sending the transcript costs a full
prompt and loses the provider's cached conversation start.

Codex (`thread/fork`) and Claude Code (`--resume <id> --fork-session`) can copy a session under a new id. The copy
keeps the parent's history, and the provider can reuse its cached prefix. The parent session is unchanged. ACP and
OpenCode, as driven by Peer Spec, have no fork.

## Decision

A side chat's first agent turn forks the parent's provider session when:

- the provider can fork;
- the parent's session would be resumed by the same provider and policy version;
- the specification is not in One session mode;
- the parent is not busy.

Otherwise the side chat starts a new session that receives the parent's transcript. The same happens when the
provider explicitly rejects the fork before any response. The transcript is captured at admission in every case, so
this fallback never changes frozen evidence. A fork response that fails verification is a context refusal, not a
fallback.

A typed `ProviderKind::fork_session(&ProtocolContract)` capability, beside `steer_turn`, says which installed providers
can fork. Codex reports it per install. Claude Code reports it only after the recorded probe (SPEC-033 D18). The fork is bound only to the side chat's own agent context. The record of which start was used
(`side_chats.context_start`) is evidence and is never used to infer anything else.

## Consequences

- There is a new provider request path per provider (Codex `thread/fork`, Claude Code fork arguments). Each needs tests
  with the fake provider and one deliberate real-provider check.
- Two starts mean two behaviors to test. The transcript start reuses the existing capture path, so only the parent
  entry and the preamble are new.
- If a provider later stops supporting fork, side chats still work through the transcript start.
- One session mode gains nothing from forks, by design.
