# ADR-001: host-ordered shared review with verified replicas

Status: **Accepted and implemented (2026-10-16 review)** for the five-person per-specification Share (requirements D10–D16). The decision is unchanged since 2026-10-02 except as noted.

## Context

Peer Spec's canonical files and checked proposal/source journals are owned by its reusable Rust core. Collaboration connects desktop apps for concurrent discussion, personal agent proposals, edits applied by the host and presence. Collaboration is optional and independent of provider setup.

## Decision

Use one host authority per explicitly shared specification and a durable ordered application-event log. Guests keep a verified replica of the source and review projection, submit authenticated commands (each with an operation identity the host deduplicates) and never become a new authority automatically. All source changes use the existing checked writer and recovery boundary on the host. Presence is transient and provider execution is personal: nobody starts another person's agent.

Roles are Viewer, Commenter and Editor (D11). An Editor's agent edit is applied by the host at once when every touched file is unchanged since the edit's base and Apply agent edits automatically is on (D12); otherwise it is refused as out of date or held for the host's review. Only the host accepts held proposals, restores revisions or reverts applied changes.

Collaboration is a built-in optional capability, disabled by default. The core owns activation, admission and cancellation; enabling is distinct from starting a session, and deactivation fences networking while retaining local data and source recovery.

The wire protocol carries explicit versioned application contracts independently of SQLite, the interface layer, local filesystem identity and provider messages. Core-owned TLS 1.3 over TCP is the transport (see [design](../design.md) and [protocol](../protocol.md)).

Personal conversations stay owner-only within a shared specification and are never shared; making a private conversation public is deferred (D14). Share/Resume waits for private canonical writes and source review or recovery to settle before reviewing a fresh baseline.

## Alternatives rejected

CRDT/OT text replication would add an editor and convergence model outside the confirmed workflow. Shared filesystem or database replication would bypass domain ownership. Automatic failover would require authority/consensus and recovery decisions that retaining guest copies does not imply.

## Consequences

Share/Join discloses the reachable-LAN and available-host requirement; no relay or automatic handover exists. Host disconnection pauses shared decisions but not offline reading or draft preparation. Host acknowledgement is independent of guest receipt, so guest copies are not a write quorum or disaster recovery. Guest checkpoints protect a guest's retained history. Restoring the host's database after a person was removed could let that person back in; this risk is accepted for colleagues on a local network under the local trust model (SPEC-008 D32), and the host can remove the person again (D14 deferred the restore fence and receipt recovery).

## Verification

Core tests cover identical-retry effects, history-prefix checks, exact source acceptance and recovery, complete-revision activation, current-role enforcement, private conversation boundaries and deactivation fencing. Interactive and transfer budgets (REQ-041) still need measurement on physical computers. See [tasks](../tasks.md).
