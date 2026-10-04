# ADR-004 — One agent containment policy with a per-provider enforcement matrix

Status: **Proposed, 2026-10-04; second revision by the user on 2026-10-04 after the [independent review](../../REVIEW-SPEC-004-SPEC-006.md) (REV-1, REV-2, REV-3, REV-30).** The enforcement mechanism depends on increment-0 proofs P1 and P2. Implementation is not authorized.

## Context

Agents currently read every file the user can read, while MCP servers, plugins and web search are enabled by default and run outside Codex's command sandbox with network access and no approval (analysis S-01). The shipped probe covers shell commands only, exists only for macOS, and requires reads outside the repository to succeed (`policy.rs:188-191`), so any read hardening would be reported as a failed proof (F-02). Peer Spec will be sold to teams, and agents are required on every OS.

The first revision assumed that no provider has an OS sandbox on Windows. The review showed this is true for Claude Code but stale for Codex, which documents native Windows sandbox modes. It also showed that Claude Code's OS sandbox covers shell commands only, never its file or web tools, on any OS. A single per-OS label therefore misstates both providers.

## Decision

- **One policy on every OS:** reads except a deny list of credential locations and the Peer Spec data directory; writes only to run scratch; no network for agent commands; MCP, plugins/apps and web search off by default with explicit, recorded opt-in.
- **Pre-approved fallback (D5b):** if Codex cannot enforce the deny list inside broad reads (proof P1), reads are limited to the repository, specification, skill roots and user-added folders for every provider on every OS, with the deny list still applied inside them.
- **Enforcement matrix:** for each provider, OS, tool class (shell commands, file tools, web tools, integrations) and property, the probe records whether the property is OS-enforced, provider-enforced or unavailable.
  - A turn starts only when every required property of every enabled tool class is OS- or provider-enforced and passed the probe.
  - A tool class that cannot meet a property is removed from the run. If the provider cannot run without it, the turn is refused, naming the property.
- **Labels:** runs and Settings show the matrix, and each run shows its weakest label. Provider-enforced properties link to the documented residual risk.
- **Inverted probe:** the shipped probe helper requires that denied reads fail, and never requires reads outside the allowed scope to succeed.
- **Codex on Windows:** OS-enforced only if a Codex Windows sandbox mode passes P2. If Codex cannot meet the policy on an OS, that OS's release decision returns to the user.
- **Process ownership:** provider process trees are owned by the core on every OS (process groups, PDEATHSIG/pidfd, Job Objects) with bounded teardown. Signals go only to unreaped groups. On Windows only native executables are launched.

## Alternatives

- **OS-keyed label (first revision):** simple, but wrong for Codex on Windows and for Claude Code's file tools everywhere.
- **Scoped reads always:** stronger, but loses broad context the user chose, and is unnecessary if P1 passes. It is kept as the D5b fallback.
- **App-owned outer sandboxes:** these conflict with Codex's own sandbox on macOS (SPEC-001 ADR-003 investigation).

## Consequences

- Existing users lose agent access to credential locations, or to everything outside the scope under D5b. Integrations become opt-in, with a visible notice.
- The README policy statement changes.
- Provider updates rerun the probe automatically.
- Claude Code runs are labeled provider-enforced at best, because its file tools are never OS-sandboxed (SPEC-006).
- Codex availability on Windows depends on P2.
