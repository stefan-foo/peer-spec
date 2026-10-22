# SPEC-028 — Remote reach and mobile app

Status: **Draft proposal (2026-10-22). Not authorized; no code.** Decisions D1–D13 are proposed and wait on the user
(see [Open questions](#open-questions)). Design and tasks follow once the decisions are answered. Builds on
[SPEC-009](../SPEC-009-lan-collaboration/requirements.md) (LAN collaboration: pinned device keys, pairing,
roles; implemented and not edited), [SPEC-008](../SPEC-008-tauri-desktop/requirements.md) (Tauri desktop app),
[SPEC-018](../SPEC-018-people-and-agents/requirements.md) and
[SPEC-020](../SPEC-020-agent-conversation-model/requirements.md) (people, addressing, change cards).

## Outcome and scope

You can reach your own Peer Spec from your phone while your computer is on, from anywhere, without opening router
ports, without an account and without any server holding your specifications.

1. **Reachability transport.** Two Peer Spec devices that cannot see each other on a local network connect through
   a small **relay** that forwards encrypted bytes. The encryption is SPEC-009's own: TLS 1.3 with mutual
   authentication and pinned device keys, end to end between the two devices. The relay cannot read, change or
   forge anything. A VPN address (Tailscale and similar) or a LAN address works without the relay.
2. **A minimal mobile app** (iOS and Android) that pairs with your computer and does a few things: browse your
   projects and specifications, read a specification rendered as on the desktop, read conversations, write a
   message or prompt to your agent, and see the agent work and answer. The computer does all the work: files,
   agents, providers and history stay on it. The phone shows and sends. **It works only while the computer is on,
   awake and running Peer Spec.**
3. **Later, in its own increment:** the same transport lets people join a SPEC-009 shared specification from
   outside the local network (REQ-201), with the host still the only authority.

In scope: the relay (a small stateless program, source in this repository), the transport and pairing in the core,
a *Phone access* capability and settings page in the desktop app, the remote-device message family, the mobile
app, documentation and end-to-end scenarios.

Out of scope: accounts; anything that works while the computer is off
(hosted copy, hosted agents, push notifications; Q7); editing text on the phone; accepting or applying changes on
the phone (Q4); running or reading repository code on the phone; a phone-side agent or provider; offline reading;
a tablet or desktop layout beyond a phone-sized one; remote screen or shell access; end-to-end file sync of a
folder; custom domains; the Swift app and `crates/peer-spec-ffi` (frozen).

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| SPEC-009 | Foundation. Its TLS 1.3 mutual authentication, self-signed pinned device keys, pairing with a comparison code, invitation payload, operation receipts and per-command membership checks are reused unchanged. **Overrides:** REQ-018.4 ("no relay"), REQ-024.4, the exclusions "public relay" and "cloud relay" and the protocol note that a relay "cannot appear as a transparent fallback". This specification adds a relay as an explicit, visible, opt-in path for two uses only (own devices, REQ-201). The current specification wins where they conflict. |
| SPEC-008 | The desktop app hosts Phone access (settings, status). Tauri 3 is the interface stack; mobile reuses it if the probe in T0 holds (D11). D32 (local trust model) bounds the threat model for the owner's own machine, but a phone that can start an agent is a new remote entry point and is treated as high risk (REQ-199). |
| SPEC-018, SPEC-020 | Conversations, the To chip addressing, "cooking" agent status and change cards. The phone is a remote composer and reader of these; it adds no new conversation rules (REQ-195.1). |
| SPEC-024 | HTML designs are not rendered on the phone; the phone shows "Open this design on your computer". |
| SPEC-013 | Where the project-operated default relay is hosted is decided with the first public release (Q1). |

Implemented specifications are not edited; this one wins where it conflicts.

## Findings (2026-10-22)

| # | Finding |
|---|---|
| F1 | T3 Code (open source, same problem) keeps all agents, files and sessions on the user's machine, which runs a server. Phones and browsers are clients. Off the local network, it offers a hosted tunnel service (T3 Connect) with an account, or Tailscale, or SSH. Its docs do not say whether the tunnel is end-to-end encrypted or what the hosted side can see. Source: [T3 Code remote access](https://raw.githubusercontent.com/pingdotgg/t3code/main/docs/user/remote-access.md). |
| F2 | SPEC-009 already authenticates both ends by pinned self-signed device keys inside TLS 1.3 (no certificate authority; `peerspec/1` ALPN, no plaintext fallback). A pairing comparison code is derived from the TLS exporter and both public keys, so a device that terminates TLS in the middle produces different codes on the two screens (SCN-284). A relay that only forwards bytes is therefore a device in the middle that the existing design already detects if it ever tried to read. |
| F3 | The core already has what a phone needs to read and write: the catalog view, reader, conversations, discussions, agent runs and a typed change feed with a long-poll (`Workbench::wait_for_changes`), plus JSON interface DTOs (`wire`). The phone calls the same commands the desktop interface calls; no second implementation of any rule is needed. |
| F4 | SPEC-009 listens only on deliberately selected LAN interfaces, never opens router ports and never scans. A relay is the way to be reachable without a listener: both ends dial out. |
| F5 | SPEC-009 sessions are per specification, with a host as sole authority. An own-device phone is not a collaborator: it acts as the owner on the owner's computer. It needs a device-level admission (installation-wide), not a session membership. |
| F6 | An agent can run commands on the computer under the user's policy. A phone that can send prompts is a remote way to start such a run, so device pairing, revocation and what the phone may do carry more weight than for a read-only viewer. |
| F7 | Building the iOS app needs a Mac and an Apple developer account; Android builds can run on Windows. Tauri 3 is still alpha in this repository (`@tauri-apps/api` 3.0.0-alpha.2); its mobile support must be proven by a probe before relying on it (T0, D11). |

## Decisions (proposed, waiting on the user)

| ID | Decision |
|---|---|
| D1 | **Thin phone, working computer.** The phone has no database, no agent and no provider. It renders what the computer sends and sends the user's actions back. When the computer is off, the app says so and offers nothing else. |
| D2 | **The computer runs every action as you.** A phone command is executed by the existing core command for the same action, under the same rules and checks as the desktop interface, after a check that the device is still admitted. There is no second authority path and no weaker mode. |
| D3 | **One secure session over any path.** Direct (LAN or VPN address) and relay paths carry the same TLS 1.3 mutual-authentication session with pinned keys as SPEC-009. The relay never terminates TLS and holds no key. |
| D4 | **A stateless relay, in this repository, self-hostable.** The relay stores no content and no accounts; it pairs two outbound connections and forwards bytes under per-room limits. Its source is public here so anyone can check it or run their own. The project may operate a default instance (Q1). |
| D5 | **No account in this version.** Access to the relay is by device keys the computer registered, so the relay cannot be used as an open proxy and needs no sign-in. |
| D6 | **Pair by QR code and comparison code.** The computer shows a QR code (and the same text to paste); the phone scans it; both screens show a comparison code; the person admits the phone on the computer. Same construction and lifetime as SPEC-009 REQ-084 (10 minutes, single use). |
| D7 | **The phone reads, asks and edits-by-request; it does not decide.** It may send messages and prompts (including to an agent that edits through its private copy, which produces a proposal) and stop its own run. Accepting, applying, restoring, deleting, sharing, settings and membership stay on the computer (Q4). |
| D8 | **Nothing stored on the phone but identity and drafts.** Specification text and conversations live in memory only. The device key sits in the operating system's secure storage. Unsent drafts survive restarts (AGENTS: preserve drafts). |
| D9 | **A prompt is never queued silently.** If the computer is not reachable, Send is disabled and the draft stays. A message is sent when the person presses Send while connected, with one effect per retry. |
| D10 | **Off by default, one switch.** Phone access is a capability on the computer in the pattern of SPEC-009's Collaboration switch: while off there is no relay connection and no listener; turning it on states that a paired phone can start an agent on this computer. |
| D11 | **Tauri 3 mobile for iOS and Android, after a probe.** The mobile app reuses the React/TypeScript interface components, the shared renderer and a Rust client in the core. If the probe (T0) shows Tauri mobile is not usable, the fallback is a decision for you (native Swift and Kotlin clients are the alternative). |
| D12 | **Delivered in increments.** I1 transport, pairing and Phone access on the computer, tested with a headless test phone; I2 mobile app: pair, browse, read; I3 prompts and agent status; I4 shared specifications over the relay (REQ-201), authorized separately. |
| D13 | **SPEC-009 exclusions are lifted only as stated.** The relay is used for own-device access (I1–I3) and for shared specifications the host explicitly makes reachable (I4). It is never an automatic fallback: the person sees and chooses it, and it can be turned off. |

## Terms

| Term | Meaning |
|---|---|
| Computer | A desktop installation of Peer Spec that holds the projects, files, agents and history. |
| Phone | The mobile app on iOS or Android, paired with one or more computers. |
| Phone access | The computer's capability that lets paired phones connect. Off by default. |
| Paired device | A phone whose device key the computer admitted. Installation-wide, not per specification. |
| Relay | A stateless program both ends connect out to; it forwards the encrypted session between them. |
| Path | A way the phone reaches the computer: *direct* (an address from the invitation) or *relay*. |
| Room | The relay's rendezvous for one computer. Allocated to the computer's key; no content, no account. |

## Requirements

Next free IDs before this specification: REQ-191, SCN-492.

### REQ-191: Phone access is optional and starts only when chosen

1. Peer Spec SHALL work fully without Phone access. A new installation has it Disabled (SPEC-009 REQ-043 pattern):
   no relay connection, no listener, no pairing material exists.
2. Settings SHALL have a **Phone access** page. Turning it on SHALL show once, in plain words, that a paired phone
   can read specifications and conversations and can send prompts that start an agent on this computer, and that
   the relay sees connection metadata but no content (REQ-193.1).
3. While Phone access is off, the computer SHALL NOT hold any relay connection or open any listener, and a phone
   that tries SHALL be told the computer is not reachable (REQ-198).
4. Turning it off SHALL close every phone connection and the relay connection at once, keep the list of paired
   devices and their keys, and not delete anything else. Turning it on again SHALL not need re-pairing.
5. Signing in is not required. No account, email or telephone number is asked for.
6. The page SHALL offer **Pause** for a limited time (1 hour, until tomorrow) as a shortcut for off-then-on.

### REQ-192: Reach the computer from anywhere

1. The phone SHALL reach the computer over the first path that connects, trying a direct address from the
   invitation before the relay. The path in use SHALL be visible in connection details, not in the main screen.
2. Every path SHALL carry one TLS 1.3 session with mutual authentication: the phone verifies the computer's pinned
   key before sending anything, and the computer verifies the phone's pinned key and current admission before
   serving anything (SPEC-009 §2, a `peerspec` ALPN). No path SHALL offer a plaintext, unpinned or
   relay-terminated fallback.
3. The direct path SHALL use only addresses of interfaces the person selected on the computer, with the same
   listener rules as SPEC-009 (selected interfaces only, no router ports, no scanning, no WAN exposure by default).
   A VPN address (for example Tailscale) is a direct path.
4. The relay path SHALL work with only outbound connections from both ends, over TCP port 443, so it passes
   ordinary home and mobile networks.
5. While Phone access is on and at least one device is paired, the computer SHALL keep one outbound relay
   connection, reconnecting with bounded backoff, and SHALL stop when either condition ends.
6. A prompt written while the computer is unreachable is not sent (D9). The app SHALL NOT wake the computer. A
   setting **Keep this computer awake while Phone access is on** (off by default) MAY ask the operating system not
   to sleep; the page says it uses power (Q6).
7. The phone SHALL reconnect automatically on returning to the foreground and after a change of network, without
   user action, and SHALL not retry in a tight loop.

### REQ-193: The relay forwards bytes and nothing else

1. The relay SHALL hold no specification content, conversation, key private part, account or durable record. It
   MAY see IP addresses, a room identifier, connection times and byte counts. Documentation and the Phone access
   page (behind an info popover) SHALL say so.
2. A computer SHALL register a room by proving possession of its device key. A phone SHALL be let into a room only
   with a credential the computer registered for that device; any other connection SHALL be refused by the relay
   before it reaches the computer. Revoking a device SHALL remove its credential at the relay immediately.
3. The relay SHALL enforce bounded limits per room: concurrent connections, bandwidth, idle timeout and
   connection rate. Over a limit it SHALL refuse with a typed reason, which the apps show (REQ-198). It SHALL not
   log request content, keys or credentials.
4. A relay that drops, delays, reorders or replays bytes SHALL cause a failed or reconnected session, never wrong
   content: the inner session authenticates and orders everything (SPEC-009 envelope, receipts).
5. The relay SHALL be a separate small program in this repository with its own tests, runnable by anyone. The
   address SHALL be configurable under Phone access → Advanced, with the project-operated instance as the default
   once one exists (Q1). A custom address SHALL be shown in the invitation and checked at pairing.
6. If the relay is unreachable, direct paths SHALL keep working and the apps SHALL say the relay is unreachable
   (not that the computer is off).

### REQ-194: Pair a phone

1. *Phone access → Pair a phone* SHALL show a QR code and, below it, the same invitation as text to copy. The
   invitation holds: the computer's key pin, the relay address and room hint, optional direct address hints, a
   random 256-bit single-use secret and an expiry (10 minutes). Nothing else, and no content.
2. The phone SHALL scan the code (or accept pasted text), connect, and verify the computer's key pin during the TLS
   handshake before sending the secret. A pin mismatch SHALL abort with a clear message.
3. Both screens SHALL show a comparison code derived as in SPEC-009 REQ-084. The person on the computer SHALL
   confirm the codes match, give the device a name (prefilled from the phone) and press **Admit** or **Decline**.
   Until admitted, the phone SHALL receive no content.
4. The invitation SHALL bind to the first valid pair request and device key, expire, resist replay and be consumed
   at Admit, Decline or expiry. Failed attempts SHALL be rate limited; five failures SHALL invalidate the
   invitation.
5. *Paired devices* SHALL list each device with its name, date paired, last connected time and the path last used.
   **Revoke** SHALL close its connections and remove its relay credential at once. At most five devices are paired
   at a time (Q9).
6. Pairing SHALL not require the phone and the computer to be on the same network and SHALL not require an account.
7. The phone SHALL keep its device key in the operating system's secure storage (REQ-199.1) and list each paired
   computer, with **Forget this computer** deleting the key pin and its credentials. A phone MAY be paired with
   several computers and is connected to one at a time.

### REQ-195: What the phone may do

1. A phone action SHALL run through the same core command, validation and checks as the same action on the
   computer's interface, in the owner's name, after confirming the device is still admitted. No remote-only rule or
   shortcut SHALL exist.
2. The phone MAY: list projects and specifications; read a specification's current revision and its history list;
   read conversations, discussions, change cards and proposals (read only); send a message or prompt through the
   composer (REQ-197); see agent status; stop a run that started from the phone or is the current run of the open
   conversation.
3. The phone SHALL NOT: accept, reject, apply, restore or revert anything; delete anything; change settings,
   providers, models, permission policy or trust; start or stop sharing, change membership or pair devices; open a
   file by path or read repository code; run commands; answer an agent's command-approval request. These are shown
   as "Do this on your computer" where relevant (Q4).
4. The computer SHALL send the phone only specification files and conversation data that its own interface would
   show for the project, with no absolute filesystem paths, no credentials, no provider internals and no data of
   other installations. Private conversations (SPEC-009 REQ-044) are the owner's own and are included.
5. Every request SHALL carry an operation ID; the computer SHALL give exactly one effect per ID on retry
   (SPEC-009 receipts) and SHALL check membership again on every command.
6. Revocation or Phone access turning off SHALL stop commands already received but not yet started; a started
   agent run continues on the computer like any run, and the person can stop it there.

### REQ-196: Read specifications on the phone

1. Home SHALL list the computer's projects and, within a project, its specifications, ordered as on the computer
   (`catalog_view`), with archived items hidden by default.
2. Opening a specification SHALL show its current revision rendered by the shared renderer (the same document
   presentation as the desktop, narrow layout), with the revision's identity visible and a heading outline for
   jumping. Relative links to other specifications and requirement references (`#`) open in the app.
3. When the specification changes on the computer, the phone SHALL refresh within about 2 seconds of the change
   notice while connected, keep the reading position and say what changed ("Updated just now"). It SHALL not jump
   the reader.
4. A document or conversation larger than the transfer limit SHALL load in bounded pieces, with loading and error
   states, never the whole project at once (REQ-202.2).
5. HTML designs (SPEC-024) and other file kinds the phone does not render SHALL show their name and "Open on your
   computer"; they are never executed on the phone.
6. Reading SHALL never start an agent, scan the computer outside configured roots or change anything. The reading
   position per specification SHALL be kept across navigation and app restarts.
7. Specification text and conversation text SHALL be held in memory only and discarded when the app is closed or
   the computer is forgotten (D8).

### REQ-197: Write prompts and follow the agent

1. A specification's **Conversations** list SHALL show its conversations (as on the computer, by recent activity).
   A conversation opens with its messages, the composer and the agent's status.
2. The composer SHALL send a message with the addressing of SPEC-020 REQ-128 (the **To** chip: the conversation
   participants or your agent), text only. Attachments, `@`, `/` and `#` autocomplete are not in this version (Q8).
3. **Send** SHALL be enabled only while connected. On press the message SHALL show *Sending*, then *Sent* when the
   computer confirms, or *Failed* with **Retry**; a failed send keeps the text. A retry never duplicates (REQ-195.5).
4. The computer SHALL record the phone message as the owner's, with provenance "Sent from <device name>" in its
   metadata and show it on the desktop like any message (never inferred from timing).
5. While the agent works the phone SHALL show the agent's status line as the computer does ("The agent is
   working", with elapsed time) and, when it finishes, its answer, rendered like the desktop's message. Intermediate
   reasoning and command output are not shown in this version (Q5). A change card produced by the run is shown
   read only, with "Review on your computer".
6. **Stop** SHALL cancel the current run (REQ-195.2). A disconnected phone does not stop a run; the run finishes
   on the computer and the phone shows the result on reconnect.
7. Drafts SHALL be kept per conversation across navigation, backgrounding and app restarts, and are the only
   user content stored on the phone (D8). A draft SHALL never be sent without Send.

### REQ-198: Connection states are explicit

1. The phone SHALL show exactly one connection state in a small status area and use the same words everywhere:
   *Connected*, *Connecting*, *Computer isn't reachable*, *No network*, *Relay unreachable*, *This phone was
   removed* and *Update needed*.
2. When the computer isn't reachable, a details view SHALL list the likely causes the app can distinguish: the
   phone has no network, the relay is unreachable, the computer is not connected to the relay (off, asleep, Peer
   Spec closed or Phone access off), or the invitation or credential was refused. It SHALL separate reachability
   from pairing and admission (SPEC-009 REQ-018.4).
3. *This phone was removed* SHALL appear when the computer revoked the device; the phone forgets the computer's
   credentials and offers to pair again. *Update needed* SHALL name which app is older.
4. While not connected the last content on screen SHALL stay visible, marked *Not connected*, with Send and Stop
   disabled.
5. The computer SHALL show, in Settings → Phone access and in the title bar presence area, when a phone is
   connected (device name), with **Disconnect**. It SHALL not use animated indicators.

### REQ-199: Keep the phone a safe remote

1. The device key SHALL be generated on the phone, never leave it and be kept in the iOS Keychain or Android
   Keystore. The relay credential and invitation secrets SHALL be kept the same way and never be logged.
2. Revoking a device on the computer SHALL be effective for new commands at once and for open connections within
   5 seconds. A lost phone is handled by revoking it; the page says so.
3. Neither app SHALL log keys, credentials, invitation text, or conversation or specification text.
4. The app SHALL require the device to be unlocked (the operating system's own lock) and SHALL not add its own PIN
   in this version (Q10).
5. A paired device SHALL not be able to enable collaboration, share, pair another device, open a path or reach
   anything outside REQ-195. Unknown, malformed or oversized messages SHALL fail with a typed error and close the
   connection.
6. Tests SHALL cover: a relay that tries to read or alter the session (SCN-495), replay of a pairing secret, a
   revoked device, a phone with a different key presenting a valid credential, and oversized or malformed requests.

### REQ-200: The mobile app

1. The app SHALL run on current iOS and Android versions (floors set in design) as one codebase (D11), with the
   same product name and a phone-appropriate layout; no tablet or landscape-first layout is required.
2. Navigation SHALL be: **Computers** (first run: *Pair a computer*), **Projects**, **Specifications** of a
   project, a **Specification** with *Document* and *Conversations*, a **Conversation**, and **Settings**. There
   SHALL be one primary action per screen and no feature beyond REQ-195.
3. The UI SHALL follow Apple's Human Interface Guidelines on iOS and Material guidance on Android for navigation,
   controls, spacing, keyboard handling, safe areas and gestures; sentence case labels; no persistent explanatory
   paragraphs (behind an info icon only); actionable errors stay visible (AGENTS: Native UI).
4. The app SHALL support light and dark appearance, dynamic type or font scale, VoiceOver and TalkBack, and reduced
   motion. Touch targets SHALL meet platform minimums.
5. The renderer SHALL be the shared one (`renderer/`) through its `peerSpecHost` protocol, with a mobile host shim;
   mobile adds no second Markdown renderer.
6. Settings SHALL contain only: the connected computer, its connection details (path, relay), **Forget this
   computer**, and the app version.

### REQ-201: Shared specifications over the relay (increment 4, authorized separately)

1. A SPEC-009 shared specification's host MAY make it **Reachable from the internet** in the Share dialog (off by
   default, per session). Invitations then carry the relay address, and guests outside the local network join
   through it with the same pairing, comparison code, roles, five-person limit and host authority as on a LAN.
2. The relay path SHALL be visible in the Share dialog and people popover ("Reachable from the internet"), and the
   dialog SHALL say that the host must stay on and that the relay sees metadata only.
3. Stop sharing, revocation, role changes and every SPEC-009 rule SHALL behave exactly as on a LAN. Nothing in
   SPEC-009's history, receipts, replicas or privacy rules changes.
4. A specification SHALL be shared in one place at a time.

### REQ-202: Limits, performance and compatibility

1. Proposed starting limits (service data, tuned in design): five paired devices per computer, three concurrent
   phone connections, one relay connection per computer, a 2 MiB piece per document or message request, 20
   requests per second per connection.
2. Network targets on a healthy connection through the relay: a tap on a specification shows its first screen in a
   median of 2 s; a sent message is confirmed in 1 s; a change on the computer reaches the open screen in 2 s.
   Each is measured separately (relay hop, computer, render).
3. The remote-device messages SHALL be a negotiated capability of the existing protocol family (SPEC-009 §8), so
   older apps fail with *Update needed* and never mis-parse. The relay protocol SHALL carry its own version.
4. A database change (the list of paired devices) SHALL ship with a transactional upgrade that preserves existing
   data and a note that older builds cannot open upgraded state (AGENTS: invariants); no existing wire shape,
   enum or file format changes.
5. The relay and phone SHALL add no dependency without approval (Q11).

### REQ-203: Platforms and distribution

1. The computer side SHALL be validated on Windows first (primary), then macOS and Linux as SPEC-008 reaches them.
2. The phone SHALL be validated on Android first and iOS second (Q3); iOS build and test need a Mac and an Apple
   developer account.
3. Store listings, review rules, signing and updates are a later decision with the first public release; this
   version is installed from developer builds.
4. Documentation: a feature guide under `docs/features/`, with its focused validation command, and the relay's
   README for self-hosting.

## Scenarios

| ID | Given / When / Then |
|---|---|
| SCN-492 | Phone access is off; a stranger's app connects to the relay with the computer's room hint. The relay refuses; the computer shows no connection and no listener exists. |
| SCN-493 | Phone access on, two networks, no VPN. Pairing by QR works; both screens show the same comparison code; after Admit the phone lists projects through the relay. |
| SCN-494 | The invitation expires after 10 minutes, or a second phone presents the same secret. Both are refused; nothing is admitted; a fresh invitation works. |
| SCN-495 | A test relay copies, delays, reorders and replays frames, and one run terminates TLS toward each side. Nothing is readable or changed; sessions fail or reconnect; the comparison codes differ and pairing is not admitted. |
| SCN-496 | The phone opens a specification; the owner saves a new revision on the computer. The phone refreshes within 2 s and keeps the reading position. |
| SCN-497 | The phone sends a prompt to the agent; the desktop shows it with "Sent from Alex's phone", the agent runs, and the phone shows working status then the answer. |
| SCN-498 | The phone loses signal after Send is confirmed. The run finishes on the computer; on reconnect the phone shows the answer. A prompt typed while offline stays a draft and is not sent. |
| SCN-499 | The agent's edit creates a proposal. The phone shows the change card read only with "Review on your computer"; no Accept exists. |
| SCN-500 | The owner revokes the phone while it is reading. Within 5 s it shows *This phone was removed*, forgets the computer and can no longer reach the relay room. |
| SCN-501 | The computer is closed. The phone shows *Computer isn't reachable* with the causes it can tell apart; it never claims the relay or pairing failed unless that is what happened. |
| SCN-502 | Phone access is paused for an hour. Connections close, pairing is kept, and the phone reconnects without re-pairing when it resumes. |
| SCN-503 | A phone with a different key presents another device's relay credential. The computer's TLS check refuses it; nothing is served. |
| SCN-504 | The relay is down but the phone is on a VPN. The direct path connects; the app does not report the relay as the reason. |
| SCN-505 | A malformed or 50 MiB request arrives from a paired phone. It is refused with a typed error and the connection closes; the computer is unaffected. |
| SCN-506 | A guest outside the LAN joins a host's share through the relay (I4). Roles, comparison code and host authority behave as on a LAN. |

## Open questions

| # | Question | Proposed answer |
|---|---|---|
| Q1 | Who runs the default relay, and where? The program is in this repository and self-hostable. | The project runs one default instance; decide where with the first public release (SPEC-013 Q1). Until then developer builds use a relay you start yourself. |
| Q2 | How does the relay limit usage? | Apply per-room limits without requiring an account. |
| Q3 | Which phone platform first? | Android first (builds on your Windows machine), iOS second (needs a Mac and an Apple developer account). |
| Q4 | May the phone accept or reject a change card? | No in this version: view only, "Review on your computer". Revisit after real use. |
| Q5 | Should the phone stream the agent's thinking and commands? | No: status line and the final answer. |
| Q6 | Offer **Keep this computer awake while Phone access is on**? | Yes, optional, off by default. |
| Q7 | Push notifications when an agent finishes? | Not now: they need a hosted push path (APNs and FCM) and an account-like registration. In-app only while open. |
| Q8 | Anything beyond text in the composer (attachments, `#` references, `@`)? | Not in this version. |
| Q9 | Maximum paired devices per computer? | Five. |
| Q10 | App lock beyond the phone's own lock? | No; rely on the operating system. |
| Q11 | Approve evaluating dependencies: a QR encoder (computer) and QR scan and secure-storage plugins (Tauri mobile)? | Yes, evaluate in T0 with exact versions and licences; nothing is added without your approval. |
| Q12 | Name: **Phone access** (computer setting) and **Peer Spec** (app)? | Yes. |
| Q13 | Both direct (LAN or VPN address) and relay paths in the first version? | Yes: direct is cheap and is what makes Tailscale users independent of the relay. |
| Q14 | Keep REQ-201 (shared specifications over the relay) in this specification as increment 4? | Yes, authorized only after I3 works. |
