# ADR-002: self-signed device identity, pinned keys and deliberate pairing

Status: **Accepted and implemented (2026-10-16 review).** Records user decision D6 (2026-10-08). It replaced the CSR enrollment and host-issued client certificates of the earlier plans. The device key is kept in the owner-only `user-key` file of the data directory instead of the OS credential store (see decision 1).

## Context

LAN collaboration needs a peer to know which device it talks to before it sends source or history, over TLS 1.3 on a network that is untrusted (shared Wi-Fi, guest networks, discovery by multicast). The earlier plan had each guest send a certificate signing request, and the host act as a small certificate authority that issued a session-scoped client certificate after approval. The user decided on 2026-10-08 that certificates are generated and managed by the apps and never by people, simplified the design to self-signed device certificates with pinned keys, and added discovery, a Secured and an Open join mode, the invitation link as a fallback, and known people.

Constraints that apply: the core owns TLS for both apps (REQ-074), the Tauri app on Windows is the primary app (D3), standard threads and no async runtime are preferred, new dependencies need approval under the SPEC-008 gate, no custom cryptography is allowed, and the local trust model treats the user's own machine and global configuration as trusted (SPEC-008 D32).

## Decision

1. **Identity is a key.** Each data directory generates one key pair and a self-signed certificate (ECDSA P-256). The device identity is the SHA-256 pin of the public key. The private key lives in the owner-only `user-key` file of the data directory (changed 2026-10-13 from the OS credential store: both apps on a Mac share a data directory, and the local trust model of SPEC-008 D32 applies). Agents are denied reading it; copying it to another computer makes that computer the same person. Certificates carry no names, roles or session data and are not trusted for their validity dates.
2. **Pinning replaces issuing.** On Admit the host records the guest's key pin with the member and role; the guest records the host's pin. Data connections use TLS 1.3 mutual authentication in which each side accepts only the pin it expects, through verifiers built on the TLS library's signature checks. Enrollment and data stay on separate listeners and ALPN stays `peerspec/1`. There is no plaintext or unchecked fallback.
3. **Joining.** Discovery (`_peerspec._tcp`) advertises only a label, host display identity, session identifier, protocol major and a mode hint, and runs only while the host has Visible nearby on and the guest's Join sheet is open. The invitation link, carrying the host pin and a single-use secret, is the fallback for other subnets, VPNs and blocked multicast.
4. **Secured and Open per session.** In a Secured session a first-time pairing shows the same six-digit code on both screens. It is derived with HMAC-SHA-256 from the TLS exporter value, both key pins, the session, the authoritative mode and two committed nonces, so an interposed device produces differing codes. It is a comparison for people, never transmitted, typed, stored or accepted as a credential. An Open session shows no code and relies on the host seeing the name, device and fingerprint and pressing Admit (trust on first use). The default is Secured.
5. **Known people.** An admitted key is remembered under its name on the host, and the host key on the guest. A known person rejoins with one click, no code and no host Admit (D9); the host sees who joined and can remove or forget them. A known name with a different key is a visible warning and never silent trust; a changed host key stops the guest before it sends anything. Either side can forget an entry; revoking a member keeps its existing session meaning.
6. **Names are labels bound to verified keys, never proof of identity.** A company certificate authority is out of scope.

## Alternatives considered

| Alternative | Why not |
|---|---|
| **CSR-issued client certificates** (the 2026-10-05 plan) | The host would run a mini certificate authority: CSR parsing, issuance, profile, expiry, rotation and revocation, plus a dependency able to sign and parse requests. It adds no security the pinned key does not give, because the role and membership are host records checked on every operation and never taken from a certificate. More code on the security path for the same authentication. |
| **Company or organisation CA** | Needs infrastructure and people to issue certificates, which D6 excludes; Peer Spec is used by a few people on a LAN with no shared administrator. Out of scope, not forbidden for a later specification. |
| **TOFU only** (accept the first key silently) | On shared Wi-Fi the first contact is exactly when an attacker can interpose. It is kept only as the explicit Open mode, where the host still sees and admits the requester, and as the way a first key is seen in discovery. The Secured mode and the invitation pin exist to close that gap. |
| **Display names, host names or mDNS names as identity** | Trivially spoofable (SCN-012) and not unique. Names are labels attached to a verified key and a mismatch is a warning. |
| **Typed PIN or password (bearer code or PAKE)** | A short bearer code can be guessed or replayed; a PAKE needs a new protocol dependency and review. The comparison code is not entered anywhere and grants nothing by itself. |
| **One fresh key per session or per host** | Hosts could not recognise a returning person, which removes one-click rejoin (D6d). One key per data directory lets different hosts correlate a device; the label remains a label. |
| **RFC 7250 raw public keys instead of certificates** | `rustls` exposes the API, so `rcgen` would be unnecessary. D6 chose certificates and their tooling support (inspection with common TLS tools). |
| **OS-native TLS (Schannel, Network.framework) or hardware non-exportable keys** | Native TLS would give three implementations behind one protocol, against REQ-074. Non-exportable keys are not available through the same path on every OS. P-256 keeps the Secure Enclave and CNG open for a later hardening. |

## Consequences

- The private key bytes are loaded from the `user-key` file into process memory to run handshakes and are then zeroized. Any process of the same OS user can read the file, in line with the local trust model; this is weaker than a non-exportable key and the specification claims nothing more.
- The pin verifiers are security-critical custom code on top of the TLS library's primitives. They are small and have negative tests (wrong pin, correct pin with bad signature, unknown key on the data listener).
- The comparison code construction (commit and reveal of nonces added to the TLS exporter value) is a protocol design that has had no independent cryptographic review. Without the nonce commitment an interposed device could search for a handshake whose code matches; with it, a single attempt succeeds with probability about 10^-6, and attempt limits and backoff bound the search.
- A Secured session depends on two people actually comparing the screens. The app gates Admit on both screens having shown the code but cannot verify the human step, and the wording says so.
- Known-people and known-host entries are non-secret trust records. A known person's key skips the comparison code and the host Admit (D9), so the host's data directory is trusted as a whole.
- A lost or replaced device key requires pairing again. Hosts and guests need Forget controls and a visible key-change warning flow.
- The discovery label and session identifier are visible to the local network by design while Visible nearby is on.
- Dependencies: `rustls` (with the `ring` provider, TLS 1.3 only), `rcgen` and `mdns-sd`, approved under D7 with exact versions pinned in `Cargo.lock` and recorded in `supply-chain/approvals.toml`.

## Verification

Core tests cover pairing with matching and differing codes (SCN-283/284), Open (SCN-285), known-people rejoin (SCN-286), name and host key change (SCN-287/288), forget and revoke (SCN-289), the invitation pin check before the secret (SCN-290), advertisement content (SCN-291), same-key retry and foreign-key denial (SCN-049/050) and no content before Admit (SCN-012). Real-computer runs on Windows, macOS and Linux are still owed (see [tasks](../tasks.md)).
