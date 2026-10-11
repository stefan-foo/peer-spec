# ADR-001: host-ordered shared review with verified replicas

Status: **Proposed, 2026-10-02; amended 2026-10-05.** Review decision only; implementation is not authorized or confirmed.

Amendment, 2026-10-05: SPEC-002 and SPEC-003 merged into SPEC-009, and collaboration now covers both the native macOS app and the Tauri app (requirements D1, D2). The decision below is unchanged except that the transport is core-owned TLS/TCP for both apps instead of native Network.framework, and the authority fence lives in each operating system's credential store instead of only the macOS Keychain. "Phase 2" means the LAN milestones P0–P6; "SPEC-003" means milestones P7–P8 of SPEC-009.

## Context

Peer Spec's canonical files and checked proposal/source journals are owned by its reusable Rust core. Phase 2 connects native macOS apps for concurrent discussion, personal agent proposals, accepted source changes and live presence. The user confirmed this scope and requested optional activation/deactivation. Independent offline editing belongs to SPEC-003.

## Decision

Use one host authority per explicitly shared specification and a durable ordered application-event log. Guests retain verified source/review projections, submit authenticated commands and never become a new authority automatically. All source decisions use the existing checked writer/recovery boundary. Keep presence transient and provider execution personal. Separate proposal permission from apply authority: Contributors publish/review, while only the host accepts source changes or restores revisions. Host-only apply is the Phase 2 default; delegation is outside this increment.

Collaboration is a built-in optional capability, disabled by default. The core owns activation, admission and cancellation; native Settings exposes it independently of provider setup. Enabling is distinct from starting a session. Deactivation fences networking while retaining local data and source recovery.

The wire protocol carries explicit versioned application contracts independently of SQLite, UniFFI, local filesystem identity and provider messages. Core-owned TLS/TCP, shared by both apps, is the Phase 2 transport baseline; protocol/identity proof precedes production implementation. See [design](../design.md) and [protocol](../protocol.md).

Personal conversations remain owner-only within a shared specification. Their owner may publish the full reviewed posted conversation to the entire session audience, including future admitted members; it then follows ordinary public rules. Publication is one idempotent host operation with new shared evidence/bindings, never disclosure of private provider state or permission for direct source writes. Share/Resume waits for private canonical writes and source review/recovery to settle before reviewing a fresh baseline.

Protect resumable authority with a security fence in the OS credential store outside app backups, paired with SQLite through a fail-closed intent/commit/finalization protocol. An old guest checkpoint is not proof that restored membership is current. Ended sessions retain operation receipts; a fresh explicit device/operation-scoped grant may disclose only historical outcomes without reviving old membership or replaying commands.

The initial two-person pilot retains live host-agent writes with verified v1 iteration/Keep/Undo/recovery, truthful audience consent and visible unreviewed/live states. These prerequisites must pass before pilot completion. Full history/restore and project-copy delivery remain later work.

## Alternatives and consequences

CRDT/OT text replication would add an editor/convergence model outside the confirmed workflow. Shared filesystem or database replication would bypass domain ownership. Automatic failover would require additional authority/consensus and recovery decisions; it is not implied by retaining guest copies.

Share/Join discloses the reachable-LAN and available-host requirement; no relay or automatic handover exists. Publication consent explicitly includes future admitted participants and cannot recall downloaded copies. Host disconnection pauses shared decisions. It does not prevent offline reading or draft preparation. Host durable acknowledgement is independent of guest receipt, so acknowledged host data still depends on the host's durable storage; guest copies are not a write quorum or automatic disaster recovery service. Guest checkpoints protect their retained history, while the independent host fence protects membership continuity across supported app-data restores. Missing or uncertain continuity requires new authority/admission. A coordinated rollback of app state and credential store is outside resumable backup support and requires the documented fresh-authority procedure; the design does not claim hardware-backed rollback detection.

A security transition interrupted before its SQLite commit may conservatively retire an otherwise usable epoch; this favors refusing old access over restoring potentially revoked membership. P0 must prove platform behavior before this decision can be accepted. Historical receipt recovery is unavailable when the original evidence/device proof is lost; the UI retains uncertainty rather than guessing success or failure. Full conversation publication requires bounded verified history, so an oversized or incomplete import is refused rather than truncated.

This choice lets the native macOS app and the Tauri app join the same session through one core implementation, without promising a text coeditor or shared offline merge. Required migrations introduce authenticated provenance and shared receipts without faking local agent runs or weakening existing source checks.

## Verification

Prove identical retry effects, history-prefix and authority-fence checks, ended-session receipt authorization, exact source acceptance/recovery, complete-revision activation, current-role enforcement, private conversation/capture/publication boundaries, all-participant agent continuity and deactivation fencing. Meet measured interactive/transfer budgets on actual computers for each supported target, including mixed native/Tauri sessions; a proposed ADR or passing document lint is not that evidence. Full delivery and approval gates are in [tasks](../tasks.md).
