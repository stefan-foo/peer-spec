# Peer Spec LAN protocol, version 1 proposal

Status: **Proposed contract, revised after review 2026-10-02 and made cross-platform 2026-10-05; not implemented or interoperability-frozen.** The native macOS app and the Tauri app implement this protocol through the shared Rust core, so one implementation serves every participant (REQ-074). Supports [requirements](requirements.md) REQ-018/019/020/034/041/042/043/044 and the [architecture](design.md). Normative words describe the implementation target. P0 must supply exact codec schemas and golden vectors, prove platform identity integration and obtain approval for any new dependency before production implementation.

## 1. Authority and lifecycle

A `session_id` identifies one explicitly shared specification and disclosure baseline. An `authority_epoch` identifies its continuous history under the pinned host identity. Neither is an IP address, a folder path or a process ID. A `member_id` binds an admitted device key to that session; names are display data. Role and membership version are host records, never trusted payload claims.

Local capability state is separate from session state: `Disabled → EnabledIdle → Active`. New installations start Disabled. Enabling only makes Share/Join available; it opens no listeners, discovery browsers or connections. Share/Join/Resume or the separately approved Recover outcome workflow explicitly starts network activity. Disabling first fences new work using a durable local capability generation, ends locally hosted sessions and leaves joined sessions, then cancels transport/discovery/subscriptions and reconnect timers. It retains local history, verified copies, drafts and private provider work. Already admitted source operations settle through recovery; deactivation cannot be reported as a source rollback. Re-enabling returns to EnabledIdle and cannot replay an outbox or reopen a session without a new explicit action. Every asynchronous callback carries the lifecycle generation; obsolete callbacks cannot revive networking or mutate session state.

Host session state: `Preparing → Sharing → Ended`; a crash/restart produces `Paused` pending explicit Resume and source/history recovery. A recoverable interruption retains the epoch only after source recovery and authority-fence verification. Explicit Stop sharing, capability deactivation or a newly created sharing session ends the old session; the next Share creates a new session and admissions. Guest state: `Joining → Syncing → Connected → Reconnecting/Paused/Revoked/Ended`. A failed join does not create a complete replica.

A local persisted host lease and OS process lock fence two instances from sequencing the same session/root. Source reservations remain separate durable records. No guest election or split-brain merge exists. A copied host data directory is not a supported active host; independent copies/forked logs require a new session. Guest checkpoints detect mismatched shared history; this is not consensus protection against a deliberately malicious host.

Before Share/Resume publishes a baseline or enables observation, the source owner must report no private canonical writer, pending manual decision or unresolved recovery. After settlement, newly private work requires a fresh disclosure preview. The transition is serialized against new private writers and checked source identity/bytes; no watcher path may publish an in-flight private run as an external save. A private conversation never authorizes direct source writes.

Before admission or queued content delivery, verify the credential-store authority restore fence against SQLite security state, independently of guest checkpoints. The fence binds store/host/session/epoch, security generation and membership/role/credential/lifecycle digest. Use the design's ordered Keychain intent → SQLite security commit → fence finalization protocol. Only an exact proposed-state match can finish a pending intent; missing, prior-only, mismatched or unreadable state closes the old authority until a new session/admission is established. A backup predating revocation cannot pass merely because the guest also supplies an old checkpoint. App backups exclude the fence; coordinated platform/credential-store rollback requires the documented new-authority restore procedure and is not claimed detectable from restored values alone.

## 2. Discovery, pairing and authentication

- DNS-SD service `_peerspec._tcp` over multicast DNS (Bonjour on macOS) advertises only a host-approved session label/display identity, protocol major and enrollment endpoint hint while Visible nearby is on. No absolute paths, source hashes, repository names, invitation secret, membership, history or provider data appear in TXT records. Scanning begins only in the enabled Join workflow. Discoveries are untrusted.
- A direct invitation is copied deliberately in the app. Its versioned payload contains session/epoch, reachable endpoint hints (IPv4/IPv6 including interface scope when required), SHA-256 host public-key pin, a cryptographically random 256-bit single-use enrollment secret and expiry. Default lifetime is 10 minutes; no short numeric bearer code and no secret in advertisements or logs. The user transfers it through a trusted channel. Paste invitation works without discovery. Endpoint selection never authorizes access based on address alone.
- A discovered session still needs the trusted invitation/pin exchange before enrollment. A familiar label or in-band certificate prompt is not sufficient. The guest verifies the host pin over TLS before sending its secret or identity request; no trust-on-first-use auto-accept is permitted. Manual connection to an IP uses the same flow.
- The guest generates/uses a device key held in its OS credential store and sends an enrollment operation UUID, signed CSR and invitation secret over the pinned TLS enrollment channel. The host atomically binds the valid invitation to that operation/CSR digest, verifies proof of possession and shows the device identity and requested role for explicit admission. At most five pending enrollment requests per session; excess requests receive a bounded failure. Before approval, only enrollment status is available.
- Approval records the member, role and enrollment receipt and issues a session-scoped client certificate for that CSR. Certificate encoding/issuance must use a reviewed implementation; keys and signing handles remain in the OS credential store. A retry with the same operation/CSR and fresh proof of possession returns the same issued public result. Different CSR/input conflicts. Expired/declined/consumed invitations cannot admit a second device. Revocation blocks retrieval/content even if an old receipt exists.
- Subsequent data connections require TLS 1.3 mutual authentication: pinned host key, valid guest certificate chain/session binding, proof of private-key possession, and current host membership checks. A certificate authenticates a device; it never freezes a role. Check membership again for each command/object request and queued send. No mutation uses TLS 0-RTT. No plaintext or unchecked-certificate fallback exists.
- Stopping visibility withdraws discovery only. Stop sharing closes all that session's connections and invalidates invitation/admission access. Revocation discards queued unsent content and closes all of the member's paths. Bytes already transmitted/downloaded cannot be recalled. A role change affects operations not yet admitted; an admitted journaled source operation must settle safely.
- Lost or unreadable credential-store identity (including an identity the other Peer Spec app on the same Mac cannot read), changed pin or expired certificate requires explicit re-enrollment. Do not recover identity from a display name, copy private keys into the SQLite database or silently trust a replacement. Rotate keys through explicit re-pairing in v1; no home-grown identity recovery protocol.

The core supplies TLS/TCP and DNS-SD on every supported target; the library choice is a P0 decision under the SPEC-008 dependency gate. Use separate enrollment and authenticated-data listeners so an unauthenticated socket cannot accidentally enter a content path. Bind only the deliberately selected reachable LAN interfaces, plus explicit loopback for test use; do not automatically expose on a VPN/WAN interface, open router ports or scan subnets. Wi-Fi client isolation, denied macOS Local Network permission, Windows Defender Firewall blocks (including Public network profiles) and Linux firewall rules are reported, not bypassed. These boundaries require actual app/OS testing on each target.

## 3. Connections and framing

After normal session admission, open three independently flow-controlled TLS/TCP connections per guest; receipt-only recovery uses the single control path defined in section 6. The control connection issues a random short-lived connection-group token bound to the authenticated member/session/epoch and capability generation; the object/presence connections must bind that token and the same certificate. The token expires after 60 seconds for attachment and is invalidated on control disconnect/revocation/deactivation. Reconnect creates a new group. One active group per member/session fences duplicate old sockets.

| Path | Contents | Priority / limits |
|---|---|---|
| Control | Hello, commands, receipts, event batches, checkpoints, heartbeat and errors | Small ordered messages; no embedded file/proposal blobs. |
| Objects | Manifest/history/proposal objects and raw file chunks | Bounded receive credits; fair per-member scheduling below control/presence. |
| Presence | Current participant reader anchor and expiry heartbeat | Latest value wins before send; no durable queue/replay. |

Each connection begins with a fixed `PSP1` preface and typed Hello within 5 seconds. ALPN is `peerspec/1`. Frames have a 4-byte unsigned big-endian length, a 1-byte message kind and that kind's bounded payload. Length includes kind, excludes its own four bytes and is checked before allocation. Control payload is UTF-8 JSON with fixed field names/enums, required fields and strict integer/string bounds. Reject duplicate JSON keys, invalid UTF-8, non-finite/overflow numbers and unknown command kinds. No compression in v1; no executable object deserialization. Object chunk frames have a fixed binary header followed by raw bytes, so large files are not base64 JSON.

Use unsigned 64-bit sequences on the wire as decimal strings to avoid native/JavaScript precision loss; reject leading signs, fractional forms and overflow. UUIDs have canonical lowercase textual form. Digests use a fixed algorithm/version and lowercase hex, never a platform `Hash` result. UTF-8 byte lengths, not user-perceived character counts, govern bounds. No received JSON becomes raw renderer HTML or SQL.

Hello negotiates `major=1`, supported minor range, required capabilities and peer receive limits. Select the highest common minor with all required features understood and limits no larger than either endpoint allows. No common major/capability means `IncompatibleProtocol` before source/history transfer. Version 1 initially requires durable review, verified objects and role enforcement; optional presence is advertised explicitly. Unknown optional Hello fields may be ignored; unknown durable event kinds pause synchronization without advancing the checkpoint. P0 freezes field tables/kind numbers; retired values are never reused.

## 4. Commands, receipts and events

Command envelope: protocol version, session/epoch, operation UUID, command kind, immutable input, expected membership version and relevant domain version/digest. Transport supplies the authenticated member; a client-supplied actor is not authoritative. `client_written_at` is optional display evidence and never resolves order/conflict. IDs and references must belong to this session.

Posted messages may include explicit `mentioned_member_ids`, bounded to current session membership. Resolve them at composition/admission rather than interpreting arbitrary display-name text as authority. Replicated mention/activity events never invoke providers; each installation keeps its own read receipts/notification dismissal state and deduplicates activity by event ID. Shared source citations use revision/file/source-byte references; reviewed repository evidence may carry a relative path and commit identity, never an absolute sender path or an automatic remote fetch instruction.

The host processes membership and durable review admission through one serialized session authority. For a supported, authorized command it validates size, scope, current role, expected domain state and mutation reservation before applying it. It persists domain changes, the terminal operation receipt and ordered shared event(s) in one SQLite transaction. Only that durable commit produces `Committed`; security-state changes also require authority-fence finalization before acknowledgement or access. A receipt for staged source work is `PendingSource`, not success. Sending/receiving TCP bytes is never a durable acknowledgement.

Deduplication key: `(session_id, authority_epoch, authenticated_member_id, operation_id)`. Compare a SHA-256 digest of a deterministic typed encoding of the immutable command input. Transport routing/group IDs and incidental JSON whitespace are excluded. P0 defines length-prefixing, fixed field order, absence versus null, sorted sets where applicable and golden vectors; do not hash client JSON strings or unordered maps. Same key/same input returns the original pending/terminal outcome. Same key/different input returns `OperationConflict`. Authorization is checked before disclosing a stored outcome; a revoked device cannot use lookup to obtain content. A role downgrade does not erase its earlier committed history.

Each committed event records session/epoch, increasing `host_seq`, event ID, previous event hash, body/object references, actor provenance and host recorded time. Hash the retained versioned event bytes with a domain-separated, length-delimited prefix and previous hash; clients verify the exact bytes, not reserialized JSON. Store the encoded bytes so software upgrades cannot change old hashes. A genesis record binds session/epoch, host key and baseline. Hashes detect corruption/history mismatch; they are not independent attestation of a malicious host's truthfulness.

Delivery is at least once. Guest application/checkpoint advancement is transactional and requires the next contiguous sequence and matching previous hash. Duplicates with identical bytes are harmless; conflicting duplicate sequence/hash pauses the session. Gaps request bounded catch-up, never speculative application. Atomic event groups representing one command are framed/identified as one bounded commit batch; oversized bodies are immutable object references. Guest state is not exposed halfway through that command's related discussion/proposal side effects.

### Private conversation publication

Owner-only conversations have no shared ID or wire presence before explicit publication; host snapshots, counts, activity and object reachability exclude them. `PublishConversation` supplies a new shared conversation ID, frozen publication digest and immutable object reference containing the full reviewed posted history, title, placement/anchor, message versions, provenance and included proposal/evidence references. Local private conversation/run IDs, drafts and provider internals are not wire references. The owner reviews every disclosed object and consents to current and future admitted members before any publication upload. Make public is not automatic outbox replay.

The local conversation owner validates the frozen preview against current versions and stages a fixed publication before sending; posted mutations wait for reconciliation, with unsent drafts preserved. The host validates the whole bounded import, current role for each included action and authorized source evidence, then commits one publication event/object reference, shared projection and operation receipt together. The same key/input returns the same public identity; different input conflicts. Receivers verify the complete import object before exposing that conversation, with no partially visible history. Failed validation or limits preserve the owner's local input without silently truncating the history. Uploaded staging is accessible only to its publisher and the validating host until commitment, never to other guests.

As with source revisions, separate durable receipt of the publication reference from activation of its complete conversation projection. Until verification, show that conversation as Syncing and keep its dependent mutations unavailable; unrelated conversations can continue applying contiguous events. Bound dependent work and reload an authorized current conversation snapshot when necessary rather than accumulating an unbounded deferred-event queue. Atomic activation must include all related imported proposal/discussion effects.

The receipt changes the local presentation binding to Shared; a lost receipt leaves a visibly uncertain publication until normal or historical lookup resolves it. Once committed it is an ordinary public discussion, with no reverse visibility operation. Private continuity/captures remain local and still make subsequent generated output review-required. Publication neither invokes an agent, accepts source changes nor resolves a discussion. Included proposals use fresh shared evidence, not relabelled private digests; stale proposals remain historical/non-acceptable. An import does not emit mention notifications as if old messages had just been posted; one publication activity is deduplicated by the publication event ID.

### Message families

| Family | Operations and result |
|---|---|
| Session | Hello/Welcome, JoinRequest/AdmissionResult, ChangeRole, RevokeMember, StopSharing, SessionState |
| Discussion | CreateDiscussion, PublishConversation, PostMessage, CorrectOwnMessage, RenameDiscussion, ResolveDiscussion, ReopenDiscussion, ResolveAllPreview/ResolveAll, DeleteDiscussion; exact current domain versions as appropriate |
| Review | PublishAnswer, PublishProposal, ReviewPreview, AcceptProposalGroup/Block, RejectProposal, RestorePreview/Restore; acceptance/restore are host-local commands only, with source change only after exact reviewed digest; guest attempts are denied |
| Host-local iteration | Start/Keep/Undo requests are local commands only; shared RunState and SourceRevision events disclose authorized results. There is no network agent execution request. |
| Replication | SnapshotOffer, GetObjectChunks, ObjectChunk, EventBatch, AppliedThrough, OperationStatus, Resume, CatchUpRequired |
| Historical outcome | ReceiptRecoveryRequest/Grant, HistoricalOperationStatus/Result; newly authorized receipt-only scope, never a session Resume |
| Transient | PresenceUpdate, PresenceLeave, Ping/Pong; no event-history entries |

### Authority matrix

| Action | Viewer | Contributor | Host |
|---|---|---|---|
| Read shared files/history; presence/Follow | Yes | Yes | Yes |
| Comment; correct own human message; reviewed read-only answer | Yes | Yes | Yes |
| Rename own discussion | Yes | Yes | Yes |
| Rename another's discussion; resolve/reopen; publish/review proposal | No | Yes | Yes |
| Accept proposal group/block; checked restore | No | No | Host-local only |
| Delete shared discussion; membership; session lifecycle | No | No | Yes |
| Run/steer own local read-only agent | Local choice | Local choice | Local choice |
| Own private conversation; Make public with human/answer history | Local ownership; publish when admitted | Local ownership; publish when admitted | Local ownership; same publication path |
| Make public including actionable proposals | No | Yes | Yes |
| Global iteration / Keep / Undo | No | No | Host-local only |

Host-only apply is the Phase 2 default; this protocol exposes no delegated apply grant. Proposal publication or review does not authorize acceptance. The host's ordinary UI commands use the same policy/commit path; local access must not bypass membership ordering or shared publication. Existing local-only work remains on the local API path. No action changes source solely because its name appears in a message.

### Representative exchange (illustrative identifiers, normative semantics)

```json
{"v":1,"session":"S","epoch":"E","op":"K","kind":"PostMessage","membership_version":"3","input":{"discussion":"D","message":"M","body":"Clarify the retry condition","client_written_at":"2026-10-02T10:10:00Z"}}
```

```json
{"v":1,"kind":"CommandResult","op":"K","state":"Committed","through_seq":"1042","result":{"message":"M","version":"1"}}
```

The authenticated guest identity becomes M's author. A retry of K after losing this result returns this same message/sequence; changing K's body returns `OperationConflict`. Identifiers S/E/K/D/M stand for real UUIDs; these examples are not codec test vectors. An unauthorized guest acceptance/restore returns a permission error before source admission. A stale host-local `AcceptProposal` returns `StaleReview` with current safe revision/preview metadata and no source mutation. Refreshing a preview requires fresh user consent and a new operation ID. Unrelated file changes do not stale a target-scoped accepted preview.

Stable failure categories: `FeatureDisabled`, `NotAdmitted`, `Revoked`, `RoleDenied`, `SessionEnded`, `IncompatibleProtocol`, `OperationConflict`, `StaleReview`, `SourceReserved`, `RecoveryRequired`, `HistoryMismatch`, `AuthorityContinuityLost`, `ReceiptUnavailable`, `InvalidFrame`, `ObjectUnavailable`, `IntegrityFailed`, `LimitExceeded`, `StorageUnavailable`, `ReachabilityFailed`. Error payloads are bounded, contain no secret/private path, and distinguish safe explicit retry from reconciliation required. A failed admission/domain validation creates no successful event.

## 5. Source publication and immutable transfer

A source revision is a complete manifest: shared specification ID, revision ID, parent revision, provenance/action, and sorted file entries containing stable session file ID, relative path, kind/encoding, byte length and SHA-256 digest. Explicit verified renames preserve a file ID; uncertain external delete/create receives a new ID. Shared IDs never expose host volume/inode values. Raw bytes preserve CRLF and encoding; valid UTF-8 is required for source anchors/text proposals. No reformatting during replication.

Retain full manifests and content-addressed file objects. Send only missing objects; a small edit normally transfers its changed file, not the entire specification. Fixed 64 KiB chunks permit verified resume; a transfer descriptor records chunk hashes and full object hash. Small Markdown files do not require binary delta algorithms. Reject bad chunks; activate only after full object length/hash, all manifest entries and durable references verify. Partial B never replaces complete A.

Objects are authorized through references reachable from that session's disclosed baseline/events/proposals/history. Knowing a digest is not authority. Validate references before exposing existence or sending bytes, including uploads and resumed chunks. Proposal uploads are staged under the authenticated member, checked against limits and admitted source evidence, then linked only after successful publication. Unreferenced upload staging expires after 24 hours of inactivity; required recovery/source objects never expire through this rule.

Reachability traversal must stop at private conversation/provider/capture bindings. A shared source object also referenced by a private thread does not make that thread or its other objects reachable. Conversation publication includes only the reviewed export closure; missing required evidence refuses the import instead of fetching arbitrary local history. Full publication objects use bounded chunk transfer like proposals, not oversized control frames.

Reject absolute/escaping paths, `.`/`..`, separators inconsistent with the format, NUL, symlinks, special/hard-linked files, duplicate paths/IDs and case/Unicode aliases that cannot be represented safely at the destination. Reserve internal `.peer-spec` and excluded repository/control paths. Never follow a received link or fetch an arbitrary URL. Apply the existing allowed-source inventory policy and rendering restrictions.

Create a snapshot at host sequence S with a consistent shared projection, complete active revision and references for the visible review state. Pin it and its objects for a bounded transfer lease (10 minutes, renewable only while making progress). Changes after S remain in the log. The guest durably activates that snapshot after verification, then applies S+1 onward. History bodies can be lazily fetched through authorized references; “received history” never claims that lazy objects are already available offline. Source activation and event receipt have separate cursors so comments continue during a large revision transfer. Download only revisions needed for the active head, explicit history or evidence; do not accumulate every obsolete intermediate full transfer in memory.

For a canonical write: reserve and persist the source operation before filesystem mutation; apply through the existing writer; verify resulting objects; atomically settle operation result, new source publication and event. A publication obligation is retained with the journal, so crash recovery can finalize exactly once. Source rollback/Undo/restore produces a new forward event and revision. No guest receipt is needed to commit or stop. External saved files are observed/captured with stable identity checks and attributed as unknown external changes, never guessed as an agent/member based on timing.

Keep in project uses a separate local journal and base manifest. Every create/replace/delete is destination-identity and before-byte checked. Failed, divergent or mixed writes pause materialization with recoverable evidence; they neither roll back the app replica nor upload local files. App-owned replica directories are not directly editable projects.

## 6. Reconnect, replay and presence

Send control heartbeat every 2 seconds while connected; mark reconnecting after 6 seconds without authenticated liveness or immediately on a known path failure. Retry at 250 ms, 500 ms, 1 s, 2 s and up to 5 s with jitter while the session is active. A positive route-restored signal triggers an immediate attempt. App restart, explicit Leave/Stop/deactivation, revocation or pin/history mismatch cancels retry. Do not busy-poll discovery or start sockets merely to trigger an OS permission prompt.

Resume supplies the session/epoch, membership version, last applied event sequence/hash, active complete revision, staged verified object progress and pending operation IDs. Verify the prefix before applying anything. A host behind the guest's checkpoint or returning a different hash gives `HistoryMismatch`; retain both sides' evidence and require a new session/admission for restored authority. A guest that missed events fetches bounded batches or a new consistent snapshot while retaining its previous complete copy and private state. Host checkpointing cannot reset sequence numbers or forget operation receipts.

Only frozen, explicitly submitted human comments may automatically resend after successful resume/current authorization, with their original operation IDs. Unknown source outcomes are looked up; they are not re-issued under new IDs. Conversation publication/proposal/resolve/restore/accept actions made offline remain private preparation and require renewed review. No replay starts an agent or applies remembered Keep/Undo. Written-local and host-committed times can both be displayed; sequence determines order.

### Ended-session receipt recovery

Stop/deactivation closes every old-session path immediately; it does not delete receipts or prevent local settlement of an already admitted source journal. Recover outcome is a new user-started workflow on both enabled installations, with pinned host verification and fresh proof of the original device key through enrollment. The host explicitly approves a short-lived `ReceiptRecovery` grant for a fixed list of original `(session, epoch, member, operation, input_digest)` tuples. A currently admitted member or old certificate has no implicit right to this grant; a previously revoked device needs fresh explicit host approval as well. Never reassign an original actor by display name or assume a new device key is the same person.

Issue a purpose-bound credential through the same proven enrollment machinery. It authenticates only a recovery grant, not session membership. Recovery opens one control connection, no object/presence connections, and no session advertisement. Grants expire after 10 minutes, are revoked on disconnect/deactivation/process restart, and are not restored from backup. They allow at most 128 fixed operation tuples, no enumeration or arbitrary lookups, and count against installation connection/control limits. Repeated status checks under a valid grant are read-only and bounded by existing frame/queue limits.

`HistoricalOperationResult` binds the original tuple/input digest to its retained PendingSource/terminal status, result IDs, committed sequence/event hash and source revision digest where applicable. It includes no message body, proposal blob, source bytes or general history access. This result reconciles an old outcome only; it is not authority to replay K under any session, accept a different preview or activate an unverified source revision. Host-local source operations settle and reconcile through the local source journal; a guest grant cannot query or assume the host actor identity. Guest receipt recovery covers its own authorized comment/proposal/conversation operations, not host acceptance or iteration. Private-to-public publication receipts likewise recover the committed conversation identity without uploading it twice.

Missing/deleted/rolled-back evidence, a missing original device key, failed authorization or an unreachable host leaves the result unknown. Do not return NotCommitted based on absence. Known retained receipts may be read under fresh authorization even when the old authority was retired, but cannot reinstate its membership or claim completeness for missing history. A newly reviewed source action is distinct and cannot be used as a substitute retry of an unresolved operation. Explicit retained-session deletion warns that future receipt lookup will be unavailable and preserves required source-recovery evidence.

### Presence and Follow

Presence fields: connection-group generation, monotonic presence sequence, session revision/file ID, validated UTF-8 focus/optional selection offsets and reader availability. No selected text, screen coordinates, private path, draft, other specification or raw provider state. Accept at most 20 updates/second/member and keep one pending latest update per member. Send a stationary-presence heartbeat every 2 seconds; expire after 6 seconds or immediately on known disconnect/revocation. Discard obsolete sequence/generation. Saturated presence queues replace unsent positions, never accumulate pointer replay.

Only map an anchor against that complete verified revision and valid source boundaries. A newer unavailable revision shows Syncing; do not draw it on old content. Follow is local state; it never copies the target's zoom, controls input, edits text or forces another person's navigation. Own scroll, explicit navigation or deliberate selection stops Follow first; pointer movement and reply typing retain it. Menu/IME Escape handling takes precedence over Stop following. Target departure/private navigation/invalid anchor or lifecycle loss ends Follow; reconnect never resumes it automatically.

## 7. Bounds and scheduling

These are initial protocol limits to prove in P0; negotiated limits can be lower and oversize reports a typed error. Domain limits remain independently enforced. Per-session buffers are not multiplied without an installation-wide cap.

| Resource | Initial bound |
|---|---|
| Active people | 5 total per session; two-person pilot first |
| Active local sessions | 4 per installation; excess Share/Join is visibly refused |
| Enrollment frame / pending requests | 16 KiB / 5 per session; 5-second handshake deadline; 10-minute invitation |
| Control frame / event batch | 256 KiB / at most 128 events and 256 KiB encoded; larger payloads use objects |
| Control queue | 1 MiB per member and 16 MiB per installation; overflow detaches that lagging member into bounded catch-up |
| Object chunk / outstanding receive credits | 64 KiB / 8 chunks per peer, 128 per installation; no whole-corpus buffers |
| Presence frame / queue | 4 KiB / one pending latest value per member; 20 Hz maximum |
| Source inventory | Existing 2,000 files/200 MiB; 2 MiB text, 20 MiB asset |
| Human comment / answer / proposal object | 64 KiB / 256 KiB / 4 MiB, also subject to existing domain validation |
| Conversation publication | 16 MiB encoded history/evidence index, at most 1,000 messages; referenced source/proposal objects retain their own bounds; oversize refuses the full import |
| Receipt recovery | 128 exact tuples per 10-minute grant; one control connection; at most 4 recovery/session contexts combined per installation |
| Local comment outbox | 1,000 operations or 16 MiB per session; refuse more pending submissions while preserving composer text |
| Incomplete object staging | 256 MiB per peer, 1 GiB per installation; disk availability checked before credit admission |
| Speculative gap buffering | No unbounded out-of-order buffer; fetch contiguous events or snapshot |

Object transfer yields to interactive work and uses fair scheduling across peers. Disconnect/lag of one guest cannot grow the host queue indefinitely or delay another's durable receipt. A missing/corrupt durable event pauses that replica rather than skipping it. Cancellation releases sockets, credits and unpinned temporary buffers; it does not delete retained evidence or mark source work complete.

## 8. Proof and evolution

P0 must provide field/kind tables, typed codecs and cross-language golden fixtures for Hello, enrollment, all command/event envelopes, manifests, chunk headers, digests and errors. Include malformed/duplicate/unknown-field cases and 64-bit boundary values. Validate parsers with bounded generated/adversarial inputs and deterministic fragmentation/coalescing; security or state authority must not depend on TCP read boundaries.

Exercise crash-before/after-commit, lost receipt, duplicate input conflict, changed role while queued, snapshot race, interrupted chunks, disk-full, bad hash, renamed/case-colliding paths, host backup rollback, deactivation with queued callbacks, sleep/wake, IPv6 and a slow guest. Use real physical computers for each target, and mixed native/Tauri sessions, for TLS identity, OS permission, rendering and latency acceptance; a loopback test cannot establish those properties. Golden fixtures run on all three targets and must produce identical bytes and digests.

Wire versions, local database schema versions, provider versions and app-binding (UniFFI, Tauri command) versions evolve independently. The native app and the Tauri app negotiate like any other peers; a version difference between them is handled by Hello, never by a side channel. Preserve exact historical event bytes/digest formats. A breaking semantic change needs a new protocol major or explicitly negotiated capability; never silently reuse an old event kind. QUIC, text coediting and public relays require separate review and cannot appear as transparent fallbacks. Independently editable offline branches (P7) add their messages through a negotiated capability after their own review.
