# SPEC-009 design: LAN collaboration and offline contributions

> **Revised 2026-10-10.** The [2026-10-10 revision](revision-2026-10-10.md) (decisions D10–D15: per-specification Share, Viewer/Commenter/Editor, automatic agent edits for Editors, own-agent mentions, v1 deferrals, five-person v1 work packages) takes precedence where this document differs.

Status: **Proposed for review. Planning only.** LAN design revised 2026-10-02; merged with the former SPEC-003 design and made cross-platform 2026-10-05 (requirements D1, D2). The user confirmed shared discussions, personal agent proposals, accepted source changes and live presence. Simultaneous document typing is outside this increment. This plan updates the existing Phase 2 boundary; it does not authorize implementation or claim that pending v1 features are complete.

Alignment, 2026-10-08 (requirements D3, D4, D6): the Tauri app on Windows is the primary app and evidence is gathered Windows first (D3). Identity is a self-signed device key pinned by the other side instead of CSR-issued client certificates, with discovery, Secured and Open sessions and known people (D6; [ADR-002](adrs/002-self-signed-pinned-identity-and-pairing.md)). Project discussions and creation proposals are shared like specification discussions, with private agent discussions kept local (D4; REQ-085). Schema numbers follow the current store (see Persistence). Open questions are listed in the requirements; where this design depends on one it says so.

Review reconciliation, 2026-10-02: the user selected owner-only conversations with full reviewed publication into an ordinary public discussion, session-wide consent including future admissions, settlement before sharing private source work, and newly authorized recovery of ended-session receipts. These decisions are incorporated below; technical design, ADR and behavior-manifest review remain pending.

## Reading order and decisions

1. [Requirements](requirements.md): behavior, scope and measurable latency budgets.
2. [Analysis](analysis.md): current code evidence, application research and alternatives.
3. This document: architecture, workflow, persistence and integration.
4. [Protocol](protocol.md): trust, framing, command/event rules, transfer and reconnect.
5. [Delivery plan](tasks.md): ordered increments and proof gates.
6. [SPEC-008](../SPEC-008-tauri-desktop/design.md): the Tauri app, the core execution lanes and change feed (ADR-002), the platform module (ADR-006) and the dependency gate (ADR-005) that this design builds on.
7. [ADR-001](adrs/001-host-ordered-review.md): proposed durable authority decision; [ADR-002](adrs/002-self-signed-pinned-identity-and-pairing.md): proposed identity and pairing decision (D6); [dependency shortlist](dependency-shortlist.md): versions and gate evidence awaiting approval; [GWT](gwt.yaml): selected failure/lifecycle scenarios, human meaning review pending.

All architecture views are embedded below and use the element/dependency registers in this document. There are no separate diagram sources. Implementation blockers are P0 transport/identity/codec proof and dependency review, the v1 capabilities needed by each increment, and explicit Phase 2 implementation authorization. P0 is a bounded proof milestone, not permission to build the entire phase.

## Selected approach

One app hosts one canonical specification and sequences its shared review operations. Another app joins into an independent durable replica and works in the same native reading/discussion/proposal UI. Host-only acceptance is the default for this increment: guests can propose and review, while the host person accepts proposals and restores revisions. No delegated apply setting is included. Source changes become shared only through the host's existing checked source writer or verified observation of canonical saves. Each person's agent runs locally and keeps its own context, settings and credentials.

Use a Rust-owned session runtime in the shared core for both apps. The core owns TLS 1.3 over TCP, with separate reliable connections for control/events, immutable objects and disposable presence, and DNS-SD discovery. Each installation has one self-signed device key; a host pins an admitted guest's key and a guest pins the host's, so no certificate is issued or managed by people (D6). Device keys and the authority fence use each operating system's credential store through the core's platform module (SPEC-008 ADR-006). The native macOS app and the Tauri app present the same core session; neither contains networking or collaboration rules (requirements D2, REQ-074). The 2026-10-02 plan put Network.framework and Keychain handles in Swift; that boundary would not serve the Tauri app and is superseded. Keep discovery untrusted, host admission explicit and reconnect automatic only inside an already active session. The [protocol](protocol.md) defines application semantics independently of native transport handles or local filesystem IDs.

Start with one host and one guest; retain the established release limit of one host and four guests. A session is one shared specification, never the whole project; per D4 its disclosure may add that project's discussions and creation proposals (the project space, REQ-085; OQ-1), but no sibling specification or repository content. Multiple sessions use isolated identities, membership and bounded resources. Only the currently viewed shared reader emits presence. One canonical root cannot have competing active hosts in the same installation, including through overlapping project/worktree registrations.

Share/Join states that live collaboration needs the host to remain available on a reachable LAN. Manual join bypasses discovery only; it cannot bypass firewalls or access-point isolation. No cloud collaboration service, relay, peer election, remote agent endpoint, remote shell, Git synchronization, raw database replication or automatic implementation is included. Offline reading and private drafts remain useful; independently editable offline source and reconciliation are milestone P7 ([Offline branches](#offline-branches-and-reconciliation)).

## Workflow in both apps

The workflow below is the same in the native macOS app and the Tauri app. Each app follows its own presentation conventions (SPEC-008 REQ-057): native SwiftUI/AppKit controls on macOS, and the Tauri app's settings, sheets and menus on each target. "Native sheet" below means the app's own dialog, not a web page from the renderer.

**Activate/deactivate:** Settings → Capabilities exposes a persistent **Collaboration** switch, off initially, in an app-capabilities group separate from Codex's MCP/Plugins/Skills switches. It is available even when provider settings fail or no provider exists. Activation enables Share/Join controls only; no networking or permissions prompt occurs until the user starts a session. Deactivation ends hosted sessions, leaves joined sessions, cancels discovery/connections/reconnect/Follow and hides active collaboration controls. Retained shared copies remain readable through the retained-specification list. Local authoring, drafts, history and already admitted source recovery survive. Re-enable returns to idle; previous sessions never restart automatically. This is a built-in module lifecycle, not a general plugin loader.

Persist the capability choice and generation in a core-owned collaboration settings record, independent of agent settings. Deactivation first closes runtime admission, then records the disabled state/session endings and cancels platform work; if persistence fails, stay disabled in memory and show the failure. Startup always begins without network activity even if the stored choice is enabled. Serialize activation changes across workbench instances and fence late callbacks with the capability/session generation. Recheck the gate at command admission, connection effects, incoming packets and queued delivery. Network shutdown does not cancel or falsely undo a canonical write already admitted by the source owner.

**Share:** the specification action menu opens a native sheet with the public label, current verified files, posted-history disclosure preview, the project discussions and creation proposals to include (D4), the join mode (Secured by default, or Open) and Invite/Visible nearby choices. Drafts/private provider data never appear in that export. Existing agent-derived history requires review before export. A new session begins with this explicit shared baseline; pre-session private source history remains local. Required source evidence for a published proposal/anchor must also be included or publication is unavailable. New members receive the session's existing shared history, as disclosed by admission.

Share/Resume checks the source owner before activating any source publication path. A private writer, pending manual Keep/Undo or unresolved recovery blocks sharing with a specific explanation; it is not automatically stopped or adopted. After settlement, capture and review a fresh baseline for newly private work. Serialize the transition with source reservations and recheck source identity/bytes before activating the session. Host restart first settles its existing source journal; reconnecting a guest never authorizes a writer. Source observation cannot bypass this gate by labelling a still-private run's saves as external edits.

**Join:** the Join sheet browses for nearby sessions while it is open (discovery starts only here) and offers Paste invitation as the fallback for other subnets, VPNs or blocked multicast. A first-time join to a Secured session shows the same six-digit code on the guest and the host, worded as a comparison ("Do these codes match?") with Codes differ available to the guest; the host's Admit is enabled only once the host has the code on screen. An Open session shows no code and says plainly that the connection is not checked against interception. The host sees the guest's name, device fingerprint and route and chooses the role once. A person the host already knows joins with one click, no code and no Admit (D9); the host sees a Joined notice with the remembered name and role and can remove or forget them. A remembered name with a different key shows a warning and never gains trust silently; a changed host key stops the guest before it sends anything. Collaboration settings list known people and known hosts with Forget. Nearby discovery alone cannot establish trust, and invitations carry the host key pin and a single-use secret. A joining guest sees progress while its complete snapshot is verified, then reads the shared specification without selecting a project folder. No provider setup blocks human collaboration.

**Work together:** a compact participant/session control shows Sharing, Connected, Reconnecting, Syncing or Paused with an accessible label. Participants expose role and Follow actions. Comments appear locally as pending, then reconcile to the host result without moving selection. The guest can create global/inline discussions, run their own agent and publish a reviewed result. Shared proposals name submitter, agent provenance and acceptor separately. Only the host exposes Accept and Restore; guests see that host acceptance is required. The host reviews and applies an accepted proposal; every member receives the verified result.

**Private conversation → Make public:** New discussion remains shared; New private conversation creates an owner-only thread against the same verified source. Show Private or Shared beside its title in the list, inline presentation and detached window. The same applies to project discussions (global placement only, no anchor) and the creation proposals made in them (D4, REQ-085). A private thread has local messages/agent results and private proposals, without a private source branch or direct canonical writes. Its title, anchor, activity and objects are excluded from other participants' state. Privacy is independent of Global/Inline placement.

Make public explicitly says “Share with this session and future participants” and explains that downloaded copies cannot be recalled. It previews the full posted conversation and required evidence, with visible agent answers and an explicit audience of current and future host-admitted members. The preview excludes drafts, credentials and provider internals. Only the owner submits it while connected; role checks cover every included actionable proposal. Freeze the exact publication and block further posted-history mutations until its outcome is reconciled, while preserving editable unsent drafts and staging later agent results locally outside the frozen posted history. Show Publishing or Publication outcome unknown if the reply is lost; do not falsely promise continued privacy. After commitment, bind the existing local presentation to the shared identity and use normal public-discussion behavior. There is no private toggle or mixed-visibility continuation afterward. Public deletion cannot recall other devices' copies, and private provider continuity is never converted into shared data.

Explicit mentions resolve to admitted member IDs and feed the recipient's local activity/read state without invoking an agent. Deduplicate activity by shared event identity across replay. Citations to shared files bind shared revision/file/byte evidence; private checkout citations disclose only reviewed relative reference and declared revision evidence, never a host filesystem path. A missing or mismatched local repository mapping reports its limit rather than fetching private host source. Historical scenario labels such as “Ask my Codex” or “@ask” mean the current explicit local agent action; they do not mandate restoring an obsolete composer UI.

**Stop and reconnect:** transient loss retains the last verified document and all drafts. Presence expires; Follow stops. Small outstanding human comments can resume automatically after authenticated catch-up; consequential review/source actions need fresh submission. Stop sharing ends the session without waiting for guests. App restart shows retained sessions as paused and requires Resume/Join; it does not start a listener on launch. An explicitly ended session is never silently reopened.

For an uncertain operation in an ended session, Recover outcome starts a separate receipt-only connection after both sides explicitly enable it and the host approves a fresh restricted grant. It returns the retained outcome for the original operation identity, not a new attempt or source/history download. No reconnect timer starts it. Missing host evidence, denied authorization or lost original device proof leaves the outcome unknown. See protocol section 6 for its bounds and authentication.

**Keep in project:** a secondary opt-in action materializes verified files into a user-selected destination. Existing bytes must match the recorded materialization base. Divergence pauses this copy while the app replica continues normally. This is never a two-way upload path.

Use each app's existing controls, sentence case, semantic colors, keyboard navigation and screen-reader labels (VoiceOver, Narrator, Orca). Put optional help in the established info popover (`InfoHelp` in the native app); keep permission errors, stale review decisions and recovery actions visible. Preserve the reader toolbar's current document actions and available space. Full workbench checks must cover inline overlays, detached discussions, small windows, long participant names, light/dark appearance, Reduce Motion and keyboard/IME precedence. This plan makes no claim of rendered UI validation.

## Architecture model

Peer Spec remains one application domain deployed on several computers, with a host authority and guest projections. Each participant runs either the native macOS app or the Tauri app; both embed the same Rust core and speak the same protocol. There is no new autonomous domain service or distributed database. Domain invariants stay in Rust's conversations/review/files owners; the session component authenticates/routes operations and sequences committed outcomes.

| ID | Type / responsibility | Allocation |
|---|---|---|
| AUTHOR, REVIEWER | People who explicitly share, discuss and review a specification | Host and guest computers |
| PS | Software system: Peer Spec collaborative specification workbench | All participating installations |
| H, G | Container instances: a Peer Spec app with the Rust core, either the native macOS app (Swift UI) or the Tauri app (React UI) | Host computer, each guest computer |
| HD, GD | Data stores: local SQLite plus immutable objects; HD owns shared event order, GD retains its verified projection/private drafts | `~/.peerspec` or selected data directory on each computer |
| SRC | Data store: canonical host specification files | Host-selected project folder |
| COPY | Data store: optional checked guest project copy | Guest-selected folder |
| HK, GK | Platform stores: private device keys and authority restore fence (certificates are derived from the key and need no store) | Each OS's credential store: Windows Credential Manager (`CredWriteW` through `windows-sys`), macOS Keychain, and on Linux the Secret Service (OQ-6). The store holds key bytes that the core loads into memory for handshakes; it is not a non-exportable hardware key |
| HA, GA | External systems/processes: independently configured local agent providers | Respective participant's machine; provider may contact its own service |
| LAN | External infrastructure: reachable local network and untrusted DNS-SD hints | No Peer Spec server infrastructure |

### Dependency register — target unless marked as-is

This register owns the directional relationships. Runtime rows follow message/data direction; capability rows show consumer→provider dependency. HD/GD include distinct private and shared record groups, not one shared database file.

| ID | Kind / direction | Capability or data; mechanism | Authority / contract | Guarantees and evidence | View |
|---|---|---|---|---|---|
| D1 | Interaction: AUTHOR→H, REVIEWER→G | Explicit Share/Join/review/follow commands in either app | User intent; typed core API (UniFFI or Tauri commands) | No view-triggered listener/agent; REQ-018/034 | Context/container |
| D2 | Capability: G→H | Admission, ordered shared decisions, authorized objects; TLS/TCP | Host Rust session; Peer Spec wire contract | Current role checks, no election, bounded retry; REQ-019/020/042 | Container/runtime |
| D3 | Runtime: H→G | Durable events/receipts and verified manifest objects; separate TLS/TCP paths | Host committed log/source publication | At-least-once delivery, one durable effect, complete revision activation | Container/runtime |
| D4 | Runtime: H↔G | Same-specification presence fan-out; dedicated TLS/TCP path | Each participant owns its location; host validates | Latest-value, expires, no history or replay | Container |
| D5 | Persistence: H→HD, G→GD | Transactional commands/receipts/checkpoints and immutable objects; local SQLite/files | Rust storage | FULL commit, no network waits in transaction; existing local owner, extended target | Container/runtime |
| D6 | Capability: H→SRC | Read/capture/checked apply/inverse/observe; descriptor-relative filesystem access | Existing Rust files/review owners | Exact bytes/identity, durable reservation and recovery; as-is extended to shared publication | Container/runtime |
| D7 | Capability: G→COPY | Optional materialization; checked filesystem writes | Guest Rust replica/materialization owner | Last-base comparison; divergence never uploads or overwrites | Container |
| D8 | Capability: H→HK, G→GK | Device key for TLS identity and the authority fence through the OS credential store | Core platform module (SPEC-008 ADR-006); Rust pairing policy | Private keys stay local; trust/admission remain distinct | Container |
| D9 | Capability: H→HA, G→GA | Explicit personal Ask/Agent; local provider protocol | Existing Rust agent owner | No network command can launch/steer the other provider; as-is local boundary | Context/container |
| D10 | Infrastructure: H→LAN, G→LAN | User-started DNS-SD discovery and reachable IP endpoints | Core transport and discovery; discovery untrusted | No relay, port forwarding, firewall bypass or subnet scanning | Context |
| D11 | Code: native presentation→UniFFI→Rust session/domain; Tauri presentation→Tauri app crate→Rust session/domain | Typed values, cancellation and change-feed notices | Rust definitions; generated Swift consumers and Tauri command types | No FFI or Tauri command struct becomes wire schema; both apps consume the same core API | Table only: internal code dependency, not a C4 container |

### C4 System Context — Peer Spec LAN collaboration — target

Boxes identify their C4 type. Arrows name the interaction; LAN discovery carries no content authority. Agents remain independent local integrations.

```mermaid
flowchart LR
  AUTHOR["Person: author<br/>Shares and reviews canonical specification"] -->|Shares and decides changes| PS["Software system: Peer Spec<br/>Shared specification review on participant computers"]
  REVIEWER["Person: reviewer<br/>Discusses, proposes and follows"] -->|Joins and contributes review| PS
  PS -->|Discovers and reaches invited peers| LAN["Infrastructure: local network<br/>Untrusted discovery and encrypted transport"]
  PS -->|Runs only the invoking user's explicit request| AG["External systems: personal agents HA / GA<br/>Answer and propose with local context"]
```

### C4 Container — host and guest instances — target

H and G are instances of either Peer Spec app, not independent services; a session can mix the two apps. SQLite and content objects are grouped by ownership. D4 is bidirectional presence; all source authority remains at H.

```mermaid
flowchart LR
  AUTHOR["Person: author"] -->|App commands| H["Container H: Peer Spec host<br/>Rust authority; native or Tauri UI"]
  REVIEWER["Person: reviewer"] -->|App commands| G["Container G: Peer Spec guest<br/>Verified replica; native or Tauri UI"]
  G -->|D2: commands and requests, TLS 1.3 / TCP| H
  H -->|D3: committed events and objects, TLS 1.3 / TCP| G
  H <-->|D4: ephemeral presence, separate TLS / TCP| G
  H -->|D5: commits log and evidence| HD[("Store HD: SQLite and objects")]
  G -->|D5: commits projection and drafts| GD[("Store GD: SQLite and objects")]
  H -->|D6: captures and applies checked changes| SRC[("Store SRC: canonical files")]
  G -->|D7: materializes only unchanged base| COPY[("Store COPY: optional project files")]
  H -->|D8: obtains TLS identity| HK[("Platform store HK: OS credential store")]
  G -->|D8: obtains TLS identity| GK[("Platform store GK: OS credential store")]
  H -->|D9: explicit local request| HA["External process HA: host agent"]
  G -->|D9: explicit local request| GA["External process GA: guest agent"]
```

## Implementation ownership

The following are planned areas, not files claimed to exist. Use concrete modules; no generic networking framework or command bus.

| Owner | Planned change |
|---|---|
| `crates/peer-spec-core/src/collaboration/` | Persistent optional-capability gate, session/pairing policy (device identity, pin verifiers, join modes, comparison code, known people and known hosts), wire codec and version negotiation, authorization, sequence/receipts, shared publication projection, replica state, object scheduling and presence validation. TLS connections, listeners and DNS-SD discovery for both apps. A bounded session runtime owns lifecycle and cancellation. |
| `crates/peer-spec-core/src/platform/` (SPEC-008 ADR-006) | Credential-store access for device keys and the authority fence on macOS, Windows and Linux; interface enumeration for deliberate LAN binding. Domain modules call these functions only. |
| Existing `conversations.rs` and discussion modules | Conversation visibility next to the existing `DiscussionOwner { Specification | Project }`, frozen publication and local-to-shared identity binding; every shared record, snapshot, filter and publication path takes the owner, not a specification identifier; transaction-scoped mutations with typed actors, current versions and shared receipts. Preserve local drafts and posting side effects. |
| Existing `agent/capture.rs`, `agent/review_comments.rs` and continuity owner | Filter captures by visibility and authorized context; include all eligible human actors by message ID/version rather than `local-human`. Preserve private provider history and reviewed-output classification. |
| Existing `review/` (including SPEC-014's `review/creation.rs`), `creation.rs`, `files.rs`, source/history owners | Typed proposal provenance for change and creation proposals, remote proposal validation, host-only Create specification through the existing journalled creation, target-scoped acceptance, operation journal/recovery and verified revision publication. The session never writes canonical files directly. |
| Existing `storage.rs` plus collaboration storage module | Migrations, shared log/receipt/checkpoint tables and object reachability. One serialized database writer remains. |
| `crates/peer-spec-ffi/src/collaboration.rs` | Typed commands, result snapshots and change-feed notices for the native app. Regenerate bindings through `scripts/build-app.sh`. |
| Tauri app crate and React interface (SPEC-008 layout) | The same commands and change-feed notices for the Tauri app; session presentation, Share/Join/participants/Follow, connection errors and OS-specific firewall/network help. No collaboration rule in TypeScript. |
| `macOS/PeerSpecApp/Features/Collaboration/` | `@MainActor` native session presentation, Share/Join/participants/Follow and connection errors, including macOS Local Network permission help; integrates current reader/discussion/project screens. |
| Existing renderer/source mapping | Convert local reader intent to validated UTF-8 source anchors; render remote cursors from complete verified revisions. JavaScript never opens sockets, admits members or changes source. |

Do not occupy the core's bounded execution lanes (SPEC-008 ADR-002, delivered by SPEC-007) with indefinite receive loops or subscription waits. The dedicated session runtime publishes bounded immutable updates through the core change feed, which both apps consume. Coalesce presentation changes for the next frame; durable records are never coalesced away. Slow subscribers reload a snapshot after a generation gap. Network waits, object hashing and bulk reads must occur outside the serialized writer. Source preparation retains a durable reservation while slow I/O executes; finalization rechecks under the writer. This focused integration work is necessary to keep shared comments usable during source activity.

## Persistence and compatibility

Add records scoped by shared session ID, authority epoch and local specification binding:

| Records | Invariant / lifecycle |
|---|---|
| Device identity, known people and known hosts | The public identity record (`key_pin`, creation time) next to the credential-store key; `known_people` (host side) and `known_hosts` (guest side) with bounded entries. Non-secret trust records, outside the authority fence; they never grant membership by themselves. |
| Sessions, memberships, pairing receipts | Host identity, join mode, current role/generation, member `key_pin`, start baseline, disclosure policy, active/paused/ended state. A process lease fences concurrent local host instances; platform restore fence must verify before admission. |
| Authority restore fence | Credential-store record outside app backups, bound to store/host/session/epoch and security generation/digest; paired with SQLite security state through the fail-closed intent protocol below. |
| Conversation visibility and publication | Owner-only or shared binding independent of Global/Inline and of the discussion owner (specification or project); shared project-space membership of the session; exact reviewed publication object, operation receipt and local-to-shared ID mapping. Private provider/run records are never shared projection rows. |
| Historical receipt grants | Fresh device-bound, operation-scoped, expiring grants for read-only outcome recovery; no resurrection of old membership or shared-object access. |
| Collaboration settings | Enabled flag and lifecycle generation, installation-local and independent of provider preferences. Initial state is disabled; an enabled preference never starts a session on launch. |
| Shared events and operation receipts | Ordered immutable encoded events plus typed projection, operation input digest, authenticated actor and terminal/pending result. Commit related domain changes and publication obligation in the same SQLite transaction. |
| Source publications | Manifest/parent/provenance and source-operation association; unique terminal publication per operation. Preserve captured raw bytes. |
| Replica checkpoints and transfer state | Last verified event sequence/hash, currently active complete revision, staged manifests/chunks and session/object reachability. Event receipt and active source head are distinct. |
| Local outbox / private drafts | Frozen explicitly submitted payload and operation ID; newer draft versions remain independent. No raw credentials/provider context or presence in an outbox. |
| Materialization bases | Destination identity and exact last written path→digest inventory, with an independent recoverable file journal. |

Use a schema increment from the version current at implementation (`SCHEMA_VERSION` in `storage.rs`). Stale facts corrected 2026-10-08: the SPEC-007 baseline was schema 11, the store is at schema 15 (SPEC-014 T1 took 14 and T4 took 15), and SPEC-014 T6 (creation proposals) takes 16, so SPEC-009's first migration is schema 17 or later. Re-read `SCHEMA_VERSION` and SPEC-014's tasks when the work starts, because other specifications may take numbers first. The upgrade is transactional and preserves existing data. Both apps open the same schema, so one migration serves both. Test migration of current supported state, rollback on failure and old-binary refusal. Preserve local IDs, bytes, message versions, pending proposals, private drafts and source journals. No fresh-state reset is authorized. New sessions/epochs/network file IDs are independent of inode IDs, local catalog IDs, absolute paths and FFI enums.

Migrate existing conversations, project discussions and creation proposals as local and undisclosed. Use an explicit owner-only binding for personal conversations; only reviewed Share/Make public creates a shared binding. Private ownership is installation-local, not proof of a person's legal identity. Import public IDs independently of local conversation/run IDs, preserving local provenance mappings without sending them. Public message authors derive from the admitted publisher and declared historical provenance; claimed agent execution remains a claim.

### Authority continuity across restore

Keep a per-authority security fence in the OS credential store outside `~/.peerspec` and app backup exports. It binds the host/store/session/epoch to a monotonically advanced security generation and deterministic digest of membership, roles, credential bindings and session-ended state. For each change to that security state, first close affected admission/delivery, persist a credential-store intent containing prior and proposed generation/digest, commit the matching SQLite security transaction, then finalize the fence before acknowledging or reopening access. Do not hold the SQLite writer while waiting for the credential store; a durable session security transition reservation serializes competing commands. Ordinary chat/source commits do not require a credential-store update.

On startup/Resume, a finalized fence must match the database. A pending intent can finalize only when the database contains its exact proposed transaction; a database still at the prior state is ambiguous between interrupted work and rollback and cannot resume the old authority. Missing/unreadable/mismatched state fails closed before any admitted-data listener or queued send. Retire that epoch and require fresh disclosure/admissions while retaining local source journals and historical evidence. Revocation/Stop/deactivation stays closed in memory even if storage fails; it cannot be reported durably complete until the fence settles. A local source operation already admitted still settles through its source owner.

This supports app-database/file restoration while retaining the current platform fence. A coordinated rollback of both database and credential store cannot be detected by comparing those same restored values. Whole-machine/identity restoration is therefore not a supported resume: the documented restore procedure retires the old authority and enrolls members anew. P0 must prove the supported crash/restore paths with the real credential store on each target; do not claim protection against a malicious host, a copied whole-machine identity or arbitrary platform rollback.

Replace the required local-only proposal origin with a tagged origin: `LocalRun` or `PeerPublication`. Creation proposals (SPEC-014 T6, `creation_proposals`) get the same tag and the same rule, so a guest-published creation proposal never needs a fabricated local run. Keep the local run reference required for `LocalRun`; store authenticated submitter/shared publication and claimed agent evidence for `PeerPublication`. Update serialized proposal evidence, digest versioning, queries and FFI deliberately; preserve original legacy digest verification and recovery records. The existing source journal still references a real proposal. Do not import the guest's provider state or invent an `agent_runs` row. An uploaded proposal is validated against retained shared source/captured discussion evidence and revalidated for acceptance on the host.

Private-to-public proposals use new reviewed shared evidence and shared conversation bindings, including when published by the host. Preserve the original immutable private run/capture/proposal locally; do not relabel its digest or export its private foreign keys. Historical proposal state remains explicit, and stale source/discussion evidence cannot become acceptable through publication. Subsequent public replies invalidate public proposals through the ordinary shared transaction; retained private evidence is not a second mutable public discussion.

Guest shared projections use the existing reader/discussion value contracts through explicit session bindings. Do not register a replica as a writable canonical project merely to reuse a view. Source writes, local Git actions and project-copy writes check the binding's authority. Personal composer settings, read state, prompts, repository mapping and provider continuity remain local.

Events and receipts remain for the retained session's lifetime, including after Stop; replay uses bounded pages and checkpoints without discarding deduplication evidence. A checkpoint is a verified view at a sequence, not deletion of older review history. Objects remain pinned by shared history, source journals, proposals and active transfers. Explicit local session deletion warns that it removes future receipt recovery and cannot erase other members' copies; unresolved source recovery evidence remains protected. Low disk space pauses admission/publication with visible recovery; it never claims a successful commit or deletes required evidence to make room.

## Significant runtime journeys

### Runtime 1 — join a complete baseline — target

```mermaid
sequenceDiagram
  participant G as G: guest app
  participant H as H: host app
  participant HD as HD: host storage
  participant GD as GD: guest storage
  G->>H: Enrollment TLS with device key proof, pair request, nonce commitment
  H-->>G: Mode and host nonce, then the comparison code on both screens in a Secured session
  H->>HD: Commit explicit admission, member key pin and known-people entry
  H-->>G: Same membership result on an identical retry
  G->>H: mTLS Hello and snapshot request
  H-->>G: Checkpoint at sequence S and manifest/object references
  G->>H: Request authorized missing object chunks
  H-->>G: Bounded verified-content transfer
  G->>GD: Verify complete snapshot, durably activate checkpoint
  G->>H: Subscribe after S with checkpoint hash
  H-->>G: Ordered events S+1 onward
```

Snapshot creation pins its sequence and all required objects in one consistent view; changes during transfer remain available after S. A sequence gap requires catch-up, not guessed application. GD can receive later chat events while the current source revision still downloads; source-linked UI remains unavailable until its exact bytes verify.

### Runtime 2 — accepted source and lost acknowledgement — target

```mermaid
sequenceDiagram
  participant G as G: guest app
  participant U as U: host user
  participant H as H: host Rust authority
  participant HD as HD: host storage
  participant SRC as SRC: canonical files
  U->>H: Accept exact reviewed guest proposal, operation K
  H->>HD: Check role, preview and reservation; persist K and journal
  H->>SRC: Recheck and apply journal-owned file changes
  H->>HD: Commit verified revision, event and K result once
  H-->>U: Durable local outcome for K
  H--xG: Source publication lost with connection
  G->>H: Reconnect; catch up from verified checkpoint
  H-->>G: Original ordered source publication; no new acceptance
```

The filesystem and SQLite are not one atomic transaction. A crash between apply and finalization uses existing all-before/all-after/mixed recovery; mixed or externally changed state stays reserved and never emits a successful source event. Membership revocation is ordered against operation admission: unadmitted commands fail, while an already admitted source operation must settle safely and retain the actor who authorized it.

### Runtime 3 — lag, reconnect and rollback detection — target

```mermaid
sequenceDiagram
  participant G as G: guest app
  participant GD as GD: guest storage
  participant H as H: host app
  G->>GD: Retain last complete revision and checkpoint N/hash
  Note over G,H: Link fails; presence expires; Follow stops
  G->>H: mTLS reconnect with N/hash and pending operation IDs
  alt Same authority and matching prefix
    H-->>G: Operation outcomes and bounded missing events/objects
    G->>GD: Commit contiguous verified progress
  else Restored or conflicting authority history
    H-->>G: History mismatch / new session required
    Note over G,GD: Preserve newer replica and private input; no automatic merge
  end
```

## Agent output and source concurrency

Current v1 agents inspect live repository context. A shared human message does not make the subsequent agent stream safe to broadcast. Each participant explicitly starts their own local run against a verified shared source base; optional repository grounding uses only their local mapping and records revision/evidence differences. Guests without a checkout can use a dedicated app-owned capture with no repository mapping; provider setup remains explicit. No host repository is fetched to satisfy a guest agent request.

Publish a reviewed answer/proposal through a distinct shared command. Share only the result and the minimal source/discussion/provenance evidence required for review. Keep prompts, provider IDs, raw tool output, question drafts and credentials private. A new shared-only context may opt into publishing its final validated output; a resumed context with private history still requires review. Provisional answer streaming remains local in Phase 2. Public run status is minimal and tied to an explicitly shared run.

Apply owner/visibility filtering before collecting discussion bodies, titles, anchors and object references, not after prompt assembly or in Swift alone. This covers project captures (`ProjectCapture`, SPEC-014) and their pending creation proposals the same way as specification captures. Shared-only captures contain shared discussions exclusively. Personal captures may use their owner's private material and authorized shared content, but remain private-context runs. A global iteration may use private grounding only under an audience grant that names that actual context. Every publication/audience choice explicitly includes future admitted members; a grant never changes a private conversation's visibility.

Replace actor-string filtering in incremental provider continuation with typed human provenance and a captured message-ID/version set. An explicit follow-up includes eligible replies from all shared participants, including replies received during disconnection, without treating every peer message as a provider invocation. Duplicate delivery does not duplicate input; corrected versions follow the existing correction/context-reset rules. When continuity cannot represent the captured version set truthfully, require an explicit context reset rather than omit peer replies or silently reuse stale input.

Live host-agent writes remain required for the initial two-person pilot. The reader and history label running, awaiting review, retained, undone and recovery states; verified bytes do not imply human approval. External saves remain visibly attributed as unknown external changes. Only the host can start an iteration or Keep/Undo it. Before direct writes in a shared session, the audience grant must cover all context actually available, including earlier provider context and enabled evidence sources; a selected-folder label cannot constrain a provider that has wider access. If that cannot be established, require a fresh bounded context or keep the action in the private read-only proposal workflow. No agent is stopped or invoked merely because a peer connects/disconnects. Stopping sharing stops distribution; local iteration/recovery still settles under v1 rules.

Private conversations expose Ask and proposal preparation, not Run iteration into canonical shared files. A host wishing to iterate uses the ordinary shared iteration entry and its audience grant; Make public itself neither starts that action nor accepts a proposal. Restarting sharing after a private run uses the settled-baseline gate above.

Preserve the existing affected-file acceptance rule: unrelated source changes need not invalidate an exact preview. Changed target bytes, discussion revisions, proposal versions or role/reservation state require reevaluation; relocated previews require renewed consent. Full restore uses the whole current revision. Keep, Undo and restore append attributed history and never rewind shared messages, membership or event order. Shared continuation of a discussion preserves v1's proposal invalidation rule, so a concurrent acceptance cannot revive a proposal rejected by a committed reply.

## Cross-platform considerations

- **Credential store per OS.** The Windows build uses Credential Manager (primary target, D3). Keychain items are bound to the signing identity of the app that created them, so the native app and the Tauri app on macOS may not share an item unless both are signed into one access group. If they cannot share it, the identity is per app and REQ-074.5 applies: the other app reports that re-enrollment is required. Windows and Linux stores have their own availability limits (for example a locked or missing Secret Service on a minimal Linux session); an unavailable store blocks hosting and joining with a visible reason and never falls back to keys in the data directory.
- **Discovery and permissions.** macOS requires the Local Network permission and the bundle's Bonjour declarations in each app. Windows Defender Firewall asks on the first listener and blocks inbound traffic on Public networks by default; Linux may run `ufw` or `firewalld`. Each app explains its own OS's steps and never changes firewall rules or the network profile itself.
- **Files.** Session file IDs, not paths, identify files. A participant whose file system cannot represent a path (case or Unicode alias, reserved Windows names, trailing dots or spaces) still keeps the bytes in its app copy; only Keep in project and reconciliation report the conflict (REQ-074.4).
- **Exclusive data directory.** On macOS both apps can use `~/.peerspec`, but only one at a time (SPEC-008 D4). Collaboration state belongs to the data directory, so retained sessions move with it; the credential-store identity may not (above).
- **Dependencies.** The core needs a TLS implementation, self-signed certificate generation and DNS-SD. The shortlist (`rustls` with `ring`, `rcgen`, `mdns-sd`; Windows credential access through the existing `windows-sys`; macOS Keychain; Linux per OQ-6) with versions, licenses and gate evidence is in the [dependency shortlist](dependency-shortlist.md) under the SPEC-008 dependency gate (ADR-005). None is approved by this design, and no custom cryptography is allowed: the pairing code uses only SHA-256 and HMAC from the TLS stack (protocol section 2.5, OQ-7).

## Offline branches and reconciliation

This section is the former SPEC-003 design boundary (REQ-027), delivered as milestone P7.

```mermaid
flowchart LR
  R[Verified shared base R] --> L[Private branch L]
  R --> H[Current host H]
  L --> C[Human-reviewed candidate]
  H --> C
  C --> P[Ordinary proposal acceptance]
  P --> S[New shared revision]
```

The application stores immutable app-copy revisions and private branch ancestry separately. A returning host remains the only shared authority. Reconciliation produces a candidate, conflicts or an explicit blocker; it does not mutate H. A separate, current host-side proposal acceptance is the only path from candidate to a new shared revision. Mesh leadership, server or cloud synchronization, CRDT editing and automatic merge or publication are out of scope.

1. Start only from a complete verified R retained by the app.
2. Save private L revisions with exact file bytes, file identity, ancestry and local recorded time.
3. On reconnect, obtain verified current H and recheck membership before preparing reconciliation.
4. Compare R/L/H by file identity and bytes, then present compatible results or structured conflicts.
5. Let a human decide every text overlap, deletion/edit, rename/add, binary replacement, path-case collision or missing artifact conflict.
6. Freeze the exact reviewed candidate as a contribution against H.
7. Recheck current permission, H and grants. Publish it as an ordinary proposal; acceptance remains a separate fresh action.

No clock timestamp chooses content. An acknowledgement integrates only the submitted L/candidate, never a newer local head. Uncertain recovery, missing R/H, revoked membership or an invalid artifact leaves all available evidence intact and blocks publication.

Reconciliation operates on manifest-owned specification paths only. It must preserve text encodings and binary bytes, distinguish Unicode/case-normalized names, reject ambiguous Windows/macOS/Linux path aliases, and surface collisions rather than choosing a path. Human-authored assets may be included in a reviewed contribution if their exact bytes, path and size validate. Agent output remains proposal text; it cannot upload binary replacement content or construct a source plan.

During private-branch reconciliation, local agents inspect approved context and return answers or proposals. Their private transcripts, credentials and tool output remain local. The host global iteration keeps its specification-folder direct-write authority and post-edit review; P7 neither narrows nor extends it.

Show explicit states for incomplete app copy, host unavailable, history mismatch, current-role denial, stale H, unresolved conflict, external disk divergence and recovery required. Record source/reconciliation identities and bounded diagnostics without logging private paths, prompts or provider credentials. Do not claim successful replication, merge or acceptance until the relevant verified operation completes.

P7 needs its own reviewed source-journal and merge design before implementation; this section is the boundary that design must keep.

## External review bridge

This is the former SPEC-003 bridge design, delivered as milestone P8. It is capture-scoped and stage-only. After explicit user enablement, it binds a separate service to `127.0.0.1` on the first free port in 4173–4175. It never replaces an existing listener, silently chooses another port, mounts on the LAN listener or advertises through discovery. A fresh 256-bit bearer token is bound to the current app boot, enabling participant, one capture/specification, allowed result kind and one-hour expiry; restart, expiry, disablement or role/session revocation invalidates it. The core owns the bridge listener, so it behaves the same in both apps.

The bridge exposes only bounded frozen capture reads and private structured-result staging. It has no direct source-write, acceptance, resolution, membership, arbitrary-path or peer-proxy endpoint. A local reviewer must inspect staged output before publication. Publication rechecks the capture digest, source/message versions, current role and current source/path grants; a resulting proposal still needs ordinary acceptance. The bridge does not receive raw repository trees, private transcripts or provider IDs, and it cannot turn an external result into a local or shared write.

## Validation and release boundaries

Tests follow [requirements](requirements.md) and the exact [protocol rules](protocol.md), not isolated widget behavior. Core collaboration tests run on all three targets, as SPEC-008 REQ-073 requires for core guarantees. Add deterministic two-replica tests for duplicate/reordered/lost messages, recovery at every source-journal boundary, snapshot/live-event races, actor spoofing, permission changes, object traversal, corrupt/incomplete transfers, old host backup, protocol mismatch and private context leakage. Extend local proposal/conversation tests where ownership changes.

Measure with the real signed apps on two physical computers and then five participants, covering each SPEC-008 D2 target and mixed native/Tauri sessions. Per D3 the Tauri app on Windows is measured first (Windows to Windows, then Windows with macOS and Linux), and the native macOS app and the remaining targets follow. Verify macOS 14 compatibility and Local Network permission behavior on supported newer systems, Windows Defender Firewall prompts and network profiles, and Linux firewall and Secret Service availability; distinguish denial, multicast absence and AP isolation. Ad-hoc development signatures may not provide stable permission identity across builds; establish appropriate signing identities for repeatable pilot/distribution validation without claiming the current local builds already have them. Manual invite works when multicast is unavailable but direct reachability exists; no protocol can fix an isolated Wi-Fi network.

Instrument local monotonic timestamps at input, queue, host commit, send, receive, guest persistence and rendered presentation. Record payload sizes, lag, queue depths, invalid-frame counts and recovery status using non-content diagnostics. Never log source/chat text, invitations, key material, personal names or absolute paths. Use an ephemeral measurement correlation ID rather than a persistent device fingerprint in exported telemetry.

See tasks P0–P6 for the required order. The two-person pilot ends only after shared proposals, safe acceptance, reconnect and native rendering pass. The pilot also requires live host iteration, Keep/Undo and source recovery with actual-context audience consent; absent v1 prerequisites block that exit. The full LAN release adds the five-person envelope, complete historical browsing/restore, optional checked project copies and all retained acceptance scenarios. Passing a manifest lint, a synthetic transport benchmark or an app build alone proves none of these release outcomes.
