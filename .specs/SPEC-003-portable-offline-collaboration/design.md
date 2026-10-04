# Design: Windows and offline collaboration boundary

## Status

Future delivery design, pending separate v3 Windows-native UI review. It is deliberately not implementation-ready because the Windows UI/runtime stack has not been selected. No implementation is authorized.

> **Transferred, 2026-10-04.** Windows delivery, including the Windows UI/runtime stack decision, is now owned by [SPEC-004](../SPEC-004-tauri-desktop/requirements.md): the user selected one Tauri 2, React/TypeScript and Rust application for Windows, Linux and macOS (SPEC-004 D1). The Windows statements below, including "Windows-native delivery decision" and the statement that Tauri, React and Rust are not mandated, are retained as history and superseded by SPEC-004. Windows LAN enrollment and invitation move to the planned SPEC-005. This specification keeps the offline-branch reconciliation (REQ-027) and the external review bridge.

## Scope

v3 follows the v1 local macOS workbench and v2 macOS LAN/cursor delivery. It adds Windows-native delivery, editable offline branches with reviewed R/L/H reconciliation, and the external-Codex bridge deferred by [v1 Review comments](../SPEC-001-local-macos-workbench/requirements.md#req-030-review-comments-inside-the-app). V1 continues to own local workbench behavior, project-tree scanning/filtering and in-app Review comments; v2 continues to own macOS LAN transport, admission and shared-reader presence.

## Goals

- Retain a complete, verified app copy for offline reading after v2 synchronization.
- Let a Contributor create private local revisions without creating shared authority.
- Reconcile R/L/H deterministically enough to present a human-reviewed candidate.
- Preserve explicit proposal acceptance and current host permissions for shared changes.
- Give Windows users contextual native enrollment and LAN support guidance.

## Non-goals

- Selecting or implementing a Windows UI/runtime stack in this specification.
- Porting the macOS UI by assuming UI-framework equivalence.
- Mesh leadership, server/cloud synchronization, CRDT editing or automatic merge/publication.
- Letting private-branch agents or the optional review bridge write source directly.

## Architecture boundary

```mermaid
flowchart LR
  R[Verified shared base R] --> L[Private branch L]
  R --> H[Current host H]
  L --> C[Human-reviewed candidate]
  H --> C
  C --> P[Ordinary proposal acceptance]
  P --> S[New shared revision]
```

The application stores immutable app-copy revisions and private branch ancestry separately. A returning host remains the only shared authority. Reconciliation produces a candidate, conflicts or an explicit blocker; it does not mutate H. A separate, current host-side proposal acceptance is the only path from candidate to a new shared revision.

## Windows-native delivery decision

The v3 review must choose the Windows-native UI/runtime stack after evaluating native accessibility, packaging/signing, local storage, filesystem semantics, provider integration and the v2 protocol boundary. WinUI 3 is the candidate to evaluate. Tauri, React and Rust are not mandated by this specification, and no cross-platform UI reuse is assumed.

The selected Windows application must present the existing admission and manual invitation flow with contextual Windows firewall/network help. Windows support is not inferred from macOS proof. The delivery preserves per-action authorization, verified snapshot transfer and local-provider ownership; no listener, server or external agent endpoint is broadened for Windows.

## Offline branch lifecycle

1. Start only from a complete verified R retained by the app.
2. Save private L revisions with exact file bytes, file identity, ancestry and local recorded time.
3. On reconnect, obtain verified current H and recheck membership before preparing reconciliation.
4. Compare R/L/H by file identity and bytes, then present compatible results or structured conflicts.
5. Let a human decide every text overlap, deletion/edit, rename/add, binary replacement, path-case collision or missing artifact conflict.
6. Freeze the exact reviewed candidate as a contribution against H.
7. Recheck current permission, H and grants. Publish it as an ordinary proposal; acceptance remains a separate fresh action.

No clock timestamp chooses content. An acknowledgement integrates only the submitted L/candidate, never a newer local head. Uncertain recovery, missing R/H, revoked membership or an invalid artifact leaves all available evidence intact and blocks publication.

## Files and cross-platform rules

Reconciliation operates on manifest-owned specification paths only. It must preserve text encodings and binary bytes, distinguish Unicode/case-normalized names, reject ambiguous Windows/macOS path aliases, and surface collisions rather than choosing a path. Human-authored assets may be included in a reviewed contribution if their exact bytes, path and size validate. Agent output remains proposal text; it cannot upload binary replacement content or construct a source plan.

## Agent and review-bridge boundary

During private-branch reconciliation, local agents inspect approved context and return answers or proposals. Their private transcripts, credentials and tool output remain local. The separately authorized v1/v2 host global iteration retains its existing specification-folder direct-write authority and post-edit review; v3 does not narrow or extend that authority.

The v3 external Codex bridge is capture-scoped and stage-only. After explicit user enablement, it binds a separate service to `127.0.0.1` on the first free port in 4173–4175. It never replaces an existing listener, silently chooses another port, mounts on the LAN listener or advertises through discovery. A fresh 256-bit bearer token is bound to the current app boot, enabling participant, one capture/specification, allowed result kind and one-hour expiry; restart, expiry, disablement or role/session revocation invalidates it.

The bridge exposes only bounded frozen capture reads and private structured-result staging. It has no direct source-write, acceptance, resolution, membership, arbitrary-path or peer-proxy endpoint. A local reviewer must inspect staged output before publication. Publication rechecks the capture digest, source/message versions, current role and current source/path grants; a resulting proposal still needs ordinary acceptance. The bridge does not receive raw repository trees, private transcripts or provider IDs, and it cannot turn an external result into a local or shared write.

## Error handling and observability

Show explicit states for incomplete app copy, host unavailable, history mismatch, current-role denial, stale H, unresolved conflict, external disk divergence and recovery required. Record source/reconciliation identities and bounded diagnostics without logging private paths, prompts or provider credentials. Do not claim successful replication, merge or acceptance until the relevant verified operation completes.

## Verification outline

- Windows-native stack selection and packaging/security proof are prerequisites for v3 implementation.
- Exercise manual enrollment, firewall denial and protocol refusal on actual Windows targets.
- Exercise R/L/H compatible text, conflict, delete/edit, rename/case collision, binary asset, stale head, permission downgrade, restart and recovery cases.
- Prove private-branch agent output and bridge results stay staged and cannot create a shared write outside the inherited host global-iteration authority.

## Open decision requiring review

Select the Windows-native UI/runtime stack and supported Windows target matrix in a separate v3 design review. Until then, v3 has no implementable module layout, dependency set or platform package plan.
