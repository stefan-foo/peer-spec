# PeerSpec native macOS collaboration increment design

Status: **Future v2 scope, after v1 design acceptance; not implementation-ready or approved.** This increment selects native macOS LAN boundaries for the V2 stage in [requirements](requirements.md). It extends the proposed [v1 local workbench](../SPEC-001-local-macos-workbench/design.md) and does not replace its source, agent, recovery or proposal contracts.

## Selected approach

Use SwiftUI for the application scene graph, navigation, settings and document-reading views. Use focused AppKit bridges where SwiftUI lacks a required native capability: NSWindow/NSPanel lifecycle, menus, accessibility focus and native view integration. Security/Keychain and Foundation file coordination belong to native identity/source modules, not AppKit or UI state. Keep source, session, persistence and network authority in a native domain layer, not in view state.

The host owns one canonical specification root. A guest owns a durable replica under app storage and may independently enable the existing checked project-copy materialization. Canonical source remains the only collaboration authority. The separate v1 local source writer continues to own inline acceptance, global-iteration journalling, Keep/Undo and recovery.

## Components and boundaries

| Boundary | Native owner | Contract |
|---|---|---|
| macOS application | SwiftUI scenes plus AppKit adapters | Local reading, chat, review, presence/follow and lifecycle. Views send typed commands and never write files or network records directly. |
| Project/source | Native source service | Canonical host inventory and checked writer; guest immutable replica; optional checked project copy. |
| Session authority | Host session service | Membership, sequence assignment, deduplication, event publication, source-mutation reservation and stop/share state. |
| Transport | Network.framework boundary | Bonjour discovery, peer-authenticated encrypted LAN channels, bounded event stream and immutable file transfer. |
| Device identity | Keychain-backed identity service | Device key/certificate material and invitation/enrollment records; never paths, provider tokens or chat data. |
| Presence | Ephemeral session channel | Source-anchor cursor updates and Follow availability; no persistence, outbox or authority. |
| Agent integration | Existing local App Server adapter | Personal local agents. Inline is read-only; host global write remains the v1 folder-granted profile. No LAN agent endpoint. |

## Local delivery

Local starts with no listener, discovery or provider process. The user opens canonical project files, uses SwiftUI reading/chat/review scenes and retains local drafts/history according to the base specification. The source reader exposes stable file and source-anchor identities required later by presence; it does not use screen coordinates as shared state.

The app stores local settings, device identity, session metadata, durable replica manifests, ordered events and drafts in per-user app storage. Keychain stores device secrets. The selected storage engine, migrations and filesystem recovery are v1 base decisions and need a macOS proof before release.

## LAN delivery

The host explicitly starts discovery or sharing for one specification. Bonjour discovery provides untrusted reachability hints only. A direct invitation/manual join uses the same device enrollment and host-admission path. After peer authentication and role admission, the host sends a manifest-bound snapshot and ordered events; the guest verifies files before activating the revision.

The protocol has three channels:

1. **Enrollment**: invitation/request, device proof and host approval. It exposes no specification content before admission.
2. **Durable review**: ordered commands and events for chat, proposals, run status and source revisions. Every command includes session/device identity, operation identity and expected state where applicable.
3. **Immutable transfer**: manifest-addressed source/history objects with size, hash and completeness checks.

V2 owns the transport, TLS/device enrollment, protocol bounds and replay contract. V1 supplies only local source/context/storage contracts; it has no peer listener, certificate or transport limits. Before v2 implementation, its design review must pin and prove the Network.framework protocol framing, trust/enrollment, resource bounds and compatibility on actual macOS devices.

## Guest replicas and checked project copies

Each admitted guest persists complete verified replicas and received history independent of a live host connection. Chat drafts/outbox persist locally. On host stop, the guest sees the last complete revision and paused session state; it does not create a new authority or replay uncertain source actions.

Keep in project is an opt-in materialization from verified app storage to a local selected folder. It compares each target to the last materialized base, creates/deletes/renames only manifest-owned paths and pauses on divergence, failed write or unknown result. The guest's project files never upload automatically. Independently writable offline branches and their R/L/H reconciliation are explicitly deferred to SPEC-003.

## Host global iteration interaction

Only the host starts Run iteration. Before its agent can write, the v1 source service records its root/folder grant, exclusions, baseline, local read/write context grants, personal effective Automatic setting and a per-specification mutation reservation. V2 adds the selected live-derived-output audience grant before results using repository/skill context are shared with peers. Verified saves publish live SourceRevision events while the run is Running. Inline Ask and skill runs remain read-only proposals requiring ordinary acceptance.

Manual runs reach Awaiting review after writers stop. Keep records retention of already-saved revisions; Undo checks current bytes and appends an inverse revision. Automatic is personal, persisted and initially off; it suppresses the final Keep prompt only for a known terminal outcome, including a clearly labelled known partial result. Unknown source state stays in recovery and keeps the reservation. Neither mode starts a run, approves implementation or authorizes a guest agent.

Live-derived output may be shared only from canonical specification input or the host's remembered selected repository/skill context grant. The grant records immutable scope identities/digests; new scope requires another host decision. Raw clones, private transcripts, credentials and packages remain local.

## Presence and Follow

PresenceUpdate is an ephemeral authenticated record containing a connection generation, monotonic presence sequence, shared revision ID, file ID and source-byte focus/optional selection range. The host rejects stale, malformed, unavailable or out-of-scope records and rate-bounds accepted updates. Presence carries no source text. Guests map it only against a complete verified revision; otherwise they display synchronizing.

Follow is local view state. The follower explicitly selects an active participant, tracks that participant's verified source anchor across files in the same specification and shows a persistent stop control. Own scroll/navigation/source selection ends Follow before the local action; pointer movement and reply editing do not. Follow ends on disconnect, revocation, target leaving the shared reader, invalid anchor, different specification or restart. It has no event-history, model or source-write effect.

## Correctness properties and validation

- Only a host-approved, authenticated device can receive session source/history; discovery provides no access. Validates REQ-018/019.
- A guest activates only a complete manifest-verified revision and cannot become canonical by disconnecting. Validates REQ-019/020.
- Host global iteration preserves the v1 reservation, live verified history and Keep/Undo recovery semantics. Validates REQ-019/020.
- Presence is same-specification, verified-source-anchor and ephemeral. Follow cannot alter source, agents, drafts or another member's view. Validates REQ-034.
- Portable guest/project copies survive host stop without silently uploading or overwriting divergent project bytes. Validates REQ-020.

Validation must include a five-person macOS LAN session, host stop/restart, discovery absent/manual join, certificate/admission failure, corrupted/incomplete replica, slow guest catch-up, role change during a global iteration, source-mutation conflict, known partial/unknown agent write states, and presence/follow across differing layouts and revisions.

## Deferred work

SPEC-003 owns Windows, independently editable offline branches/reconciliation and the external review bridge. Relay/server hosting, automatic host election and implementation execution are outside the three-stage scope. If macOS proof disproves the selected native enrollment, storage or transport boundary, revise this design before implementation.
