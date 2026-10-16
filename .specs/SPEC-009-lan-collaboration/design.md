# SPEC-009 design: LAN collaboration

Status: **Implemented and merged to main for the Tauri app on Windows (2026-10-16 review).** This document describes the design as built from the 2026-10-10 decisions (D10–D16); the earlier planning design (Network.framework in Swift, host-only acceptance, restore fence, receipt recovery, Make public, Follow, offline branches, the review bridge and the C4 views of that plan) was removed because the built design and the code replaced it. User-visible behavior is in [collaboration](../../docs/features/collaboration.md); the wire rules are in [protocol](protocol.md); [requirements](requirements.md) hold the decisions and [tasks](tasks.md) the open work. Decisions on architecture: [ADR-001](adrs/001-host-ordered-review.md), [ADR-002](adrs/002-self-signed-pinned-identity-and-pairing.md); the Tauri app, the core execution lanes and change feed, the platform module and the dependency gate come from [SPEC-008](../SPEC-008-tauri-desktop/design.md).

## 1. Approach

One app hosts one canonical specification and sequences its shared review operations; up to four guests join into independent durable replicas and work in the same reading, discussion and proposal UI. Source changes become shared only through the host's checked source writer. Each person's agent runs locally with its own context, settings and credentials.

A Rust-owned session runtime in the shared core owns TLS 1.3 over TCP, with separate connections for control and events, immutable objects and disposable presence, and DNS-SD discovery. Each data directory has one self-signed device key (the `user-key` file); a host pins an admitted guest's key and a guest pins the host's, so no certificate is issued or managed by people (D6). The interface presents the core session and holds no networking or collaboration rule. Discovery is untrusted, host admission is explicit (or a known person's key, D9) and reconnect is automatic only inside an already active session.

A session is one shared specification, never the whole project; its disclosure may add that project's discussions and creation proposals (REQ-085), but no sibling specification or repository content. Multiple sessions use isolated identities, membership and bounded resources. One canonical root cannot have competing active hosts in the same installation. Share/Join states that live collaboration needs the host to remain available on a reachable LAN; manual join bypasses discovery only. No cloud service, relay, peer election, remote agent endpoint, remote shell, Git synchronization or raw database replication exists.

## 2. Names

| Concept | Name |
|---|---|
| Global setting | Settings → Collaboration switch (off by default; no listener, browser or connection while off) |
| Per-specification action | **Share** button in the title bar; dialog **Share "‹specification›"** with **People with access**, **General access** (`Only people with access` / `Anyone nearby can ask to join`), **Copy invite link**, **Apply agent edits automatically**, footer **Stop sharing** |
| Roles | **Viewer**, **Commenter**, **Editor**; the host is **Owner** |
| Join | **Join…** (nearby list) and **Join with link** |
| Leaving | **Leave** (guest), **Stop sharing** (host), **Remove** (host removes a person) |
| Presence | Avatar row next to Share; tooltip "‹Name› · viewing ‹file›" |
| Agent message | "‹Agent› · ‹Name›'s agent"; own messages "You" |
| Message states | **Sending…**, **Not sent**, **Retry** |

## 3. Architecture

1. **One host session per shared specification.** Each Share starts a `HostSession` with its own session ID, listeners, membership and event log. Pairing and known people are shared across sessions on the device. Per-specification roles come from the share's access list through a `RoleResolver`. At the limit (two shared specifications × four guests × three connections) the host holds 24 sockets.
2. **Project discussions** are included in every session of that project: the host emits project-discussion events into each active session of the project, and a guest that holds both specifications applies them once because shared IDs are the host's IDs. Two different hosts' copies of one project are separate project spaces.
3. **Guest replica.** A joined specification is written to `<data>/replicas/<session>/` and registered in the catalog as an ordinary specification of an app-owned replica project, bound by `replica_bindings` to its session, so the reader, discussions and local agents work unchanged. `collaboration::replica::authority(spec)` returns `Local` or `Replica{session}`; the source-write boundary in `review.rs` sends replica edits to the host as a `ProposeEdit` command instead of writing files. Only applying host events writes replica files.
4. **Authorship.** A `people` table holds the local person and remote people by key pin and label. `messages.person_id` and `message_versions.person_id` name the human author, or the owner of the agent for provider messages. The `actor` kind (`local-human` / `<provider>:<model>`) is unchanged. Correcting a message requires `is_own_message`.
5. **Replication.** Guest-created conversations and messages use guest-generated UUIDs that the host keeps, so a pending row and its committed row share one ID; replicated rows use the host's recorded time. A guest's comment runs the normal local posting path, is marked `sync = pending`, goes through `replica_outbox`, and becomes `committed` or `rejected` from the receipt. The host command handler calls the existing domain functions inside one writer transaction and appends the event in the same transaction; the host's own changes become events through the share hub after commit.
6. **Wire.** Control: `Hello`, `Resume{last_seq,last_hash}`, `Snapshot{seq,hash,files,conversations,messages,members}`, `EventBatch` (tail and live), `Receipt`. Objects: `ObjectRequest{digests}` → `ObjectChunk` stream. Presence: `PresenceUpdate` and `PresenceState`. Commands: `PostMessage`, `CreateDiscussion`, `RenameDiscussion`, `ResolveDiscussion`, `ReopenDiscussion`, `PublishAnswer`, `ProposeEdit{edits[relative_path, expected_revision, after_source], rationale}`.
7. **Storage.** Transactional upgrades added `people`, `messages.person_id` and `messages.sync`, `shares`, `share_access`, `share_events`, `share_receipts`, `replica_bindings` and `replica_outbox` (schemas 19 to 24 for the v1 packages; later specifications added more, so read `SCHEMA_VERSION` in `storage.rs`). Known people and known hosts are bounded (1,000 each) non-secret trust records. Older builds cannot open upgraded state.
8. **Presence and code context (D16).** Presence is in memory only. The host shares its repository identity (root commit); each member's branch, HEAD commit and uncommitted flag travel with presence; the divergence rule and the checkout link live in the core (`code_context`, `local_code`) and Git runs through the core.

### Ownership

| Owner | Responsibility |
|---|---|
| `crates/peer-spec-core/src/collaboration/` | `lifecycle` (capability gate and generation), `identity`, `tls`, `transport`, `discovery`, `pairing`, `enrollment`, `invitation`, `trust` (known people and hosts, roles), `group`, `host`, `guest`, `hosting`, `share` (contracts between transport, share domain and replica), `replica` (join, sink, outbox), `presence`, `code_context`, `local_code`, `activity`, `protocol/` (codec and golden vectors). One thread per connection; no async runtime; sockets are non-blocking with bounded retries. |
| `conversations`, `discussions`, `review`, `agent` | Visibility, authorship, typed human provenance, owner/visibility filtering of captures, replica authority in the source-write boundary. |
| `storage.rs` | Migrations and the serialized writer. |
| `crates/peer-spec-desktop` and `desktop/src/features/collaboration/` | The same commands and change-feed notices; Share, Join, people, attribution, message states, firewall and network help. No collaboration rule in TypeScript. |

The session runtime never occupies the core's bounded execution lanes with receive loops; it publishes bounded updates through the change feed, coalesces presentation changes and never coalesces durable records away. Network waits, hashing and bulk reads run outside the serialized writer.

## 4. Journeys

**Join.** The guest connects to the enrollment listener with its device key, sends a pair request with a nonce commitment; the host answers with the mode and its nonce, both screens show the comparison code in a Secured session, the host commits explicit admission (or admits a known person directly), the guest opens the control connection and sends `Hello`/`Resume` or a snapshot request, the host answers with a checkpoint at sequence S and object references, the guest requests missing objects, verifies the complete snapshot and activates it durably, then subscribes after S with the checkpoint hash. Snapshot creation pins its sequence and objects in one consistent view; a sequence gap means catch-up, never guessed application.

**Accepted edit and lost acknowledgement.** An Editor's `ProposeEdit` reaches the host, which checks role and base digests per touched file, applies it through the checked source writer (all files or none), commits the verified revision, event and the operation's receipt once, and publishes it to every member. A retry of the same operation returns the stored receipt. The filesystem and SQLite are not one atomic transaction: a crash between apply and finalization uses the existing all-before/all-after/mixed recovery, and mixed state stays reserved and never emits a successful source event.

**Reconnect.** A guest retains its last complete revision and checkpoint, reconnects with the last sequence and hash and receives the missing events or a new snapshot; a host behind the guest's checkpoint or presenting a different hash gives `HistoryMismatch` and the guest keeps its newer data.

## 5. Agent output and source concurrency

Each participant starts their own local run against the verified shared source; code context uses only their own linked checkout (D16). Shared messages never cause an agent to run on receipt or replay. A person's agent answer is posted as a distinct shared record by its owner; prompts, provider IDs, raw tool output and credentials stay private. Owner/visibility filtering applies before collecting discussion bodies, titles, anchors and object references for a capture, not after prompt assembly; shared-only captures contain shared discussions exclusively. An Editor's agent edit follows D12: the host applies it when every touched file is unchanged since the edit's base and refuses it as out of date otherwise, without partial application. Shared continuation of a discussion keeps the proposal invalidation rule, so a concurrent acceptance cannot revive a proposal rejected by a committed reply. Stopping sharing stops distribution; local recovery still settles.

## 6. Cross-platform

- **Device key.** The `user-key` file (see ADR-002); there is no OS credential-store dependency.
- **Discovery and firewalls.** Windows Defender Firewall asks on the first listener and blocks inbound traffic on Public networks by default; macOS needs the Local Network permission and Bonjour declarations in the bundle (not set in the repository today); Linux may run `ufw` or `firewalld`. The app explains and never changes firewall rules or network profiles. mDNS uses `mdns-sd` in pure Rust; the VPN and virtual-interface filter lists the macOS and Linux names.
- **Files.** Session file IDs, not paths, identify files. A participant whose file system cannot represent a path still keeps the bytes in its app copy.
- **Exclusive data directory.** Collaboration state belongs to the data directory, so retained sessions move with it.
- **Platform status.** Everything above runs on Windows. macOS needs the Local Network keys, a build script and an end-to-end driver (the CEF-based runner does not work on WKWebView); Linux needs the SPEC-008 Linux platform module first. Details in [tasks](tasks.md).

## 7. Dependencies

Approved under D7 and the SPEC-008 dependency gate: `rustls` 0.23.45 (default features off; `ring`, `std`; TLS 1.3 only), `ring` 0.17.14, `rcgen` 0.14.10 (`crypto`, `ring`, `zeroize`), `zeroize` 1.9.0 and `mdns-sd` =0.21.4 (default features off); `rustls-webpki` and `rustls-pki-types` are used through rustls. No custom cryptography: the pairing code uses only SHA-256 and HMAC from the TLS stack.

## 8. Design rationale from shipped products

The host-authoritative model follows these rules, taken from Zed, VS Code Live Share, Figma multiplayer, Linear's sync engine and Replicache:

1. One writer: the host sequences everything, and guests send requests, never state.
2. Every guest request carries `(member, op)`; the host deduplicates and returns the stored receipt.
3. An agent edit carries its base; a stale edit is refused with a typed reason and the agent runs again. No CRDT: agent edits are whole-region replacements the host orders.
4. Join is a snapshot plus the tail; reconnect sends `last_seq`.
5. Presence stays out of the log: latest value only, throttled, droppable.
6. Every per-peer queue is bounded; on overflow the guest is disconnected and resynchronizes.
7. The host authorizes every request by role. The Share dialog and role names follow Google Docs; general access follows AirDrop's receiving options.

## 9. Validation boundary

Core collaboration tests run deterministic two-workbench cases (duplicate, reordered and lost messages, snapshot/live races, actor spoofing, permission changes, object traversal, corrupt transfers, protocol mismatch, private context leakage). End-to-end runs of the real app with two instances on one machine cover `share`, `share-join` and `match-version` (`node scripts/e2e/run.mjs …`). Still to do: two physical computers, then five people, the REQ-041 budgets, network conditions (firewall prompts and profiles, multicast absence, access-point isolation), and macOS and Linux. Measurement uses local monotonic timestamps at input, queue, host commit, send, receive, guest persistence and render, with non-content diagnostics only: never source or chat text, invitations, key material, personal names or absolute paths.
