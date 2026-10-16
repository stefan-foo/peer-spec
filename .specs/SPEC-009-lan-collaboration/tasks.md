# SPEC-009 delivery record and open work

Status (2026-10-16 review): the v1 five-person per-specification Share is built and merged to main for the Tauri app on Windows. This file replaces the original P0–P8 plan, whose P2–P4 were superseded by the work packages below and whose P5–P8 were deferred or dropped (D14). Inputs: [requirements](requirements.md), [design](design.md), [protocol](protocol.md), [ADR-001](adrs/001-host-ordered-review.md), [ADR-002](adrs/002-self-signed-pinned-identity-and-pairing.md), [behavior manifest](gwt.yaml). New dependencies and any work beyond the open items below need the user's authorization.

## Delivered

| Package | Delivered |
|---|---|
| P0 foundation | Control-protocol codec with golden vectors (`collaboration/protocol/`), `mdns-sd` discovery, device identity, pinned TLS 1.3, the pairing code and invitations, enrollment, admission and connection groups over real listeners, validated on Windows. |
| P1 capability | Optional Collaboration capability and lifecycle (disabled by default, generation fence, Settings switch, schema 17 trust stores). |
| WP-A transport | `host`, `guest`, `group`, protocol interfaces (`RoleResolver`, `CommandSink`, `EventApplier`), command lane, event fan-out, Resume/Snapshot, object serving, presence relay, `MemberRole::{Viewer, Commenter, Editor}`, guest link worker with reconnect. |
| WP-B host share domain | Share, Stop, access list, command handler, share hub, people (schema 21). |
| WP-C guest replica | Join, materialization, event apply, outbox, pending and rejected states (schema 22). |
| WP-D Tauri and UI | Share dialog, Join, pairing code, avatar row, attribution, message states. |
| WP-E peer proposals | Editors' agent edits applied by the host, automatic or held (schema 23). |
| WP-F people and attribution | Message authorship and shared posting (schema 20). |
| WP-G same context (D16) | Presence repository state, checkout link, replica agent capture, divergence warning (schema 24). |
| WP-H follow-ups | Transient receipt retry, Retry on a message not sent, host-only deletion of shared discussions, atomic admission, bounded provider check, pruning of join slots. |

Later specifications extended the same machinery: [SPEC-018](../SPEC-018-people-and-agents/requirements.md) (people, requests to another person's agent, typing and cooking lines), [SPEC-019](../SPEC-019-guest-change-cards/requirements.md) (guest change cards), plus rejoin of retained sessions, match-version, join-expiry and the title-bar controls described in [collaboration](../../docs/features/collaboration.md).

## Validated

Core tests under `collaboration`, `conversations`, `agent`, `repository`, `storage`, `review` and `people`; the desktop library tests; the frontend typecheck, lint and Vitest; and end-to-end runs of the real Windows app with two instances on one machine (`share`, `share-join`, `match-version` and the people scenarios). Commands: see [collaboration](../../docs/features/collaboration.md).

## Open work (none authorized)

1. **Physical validation.** Two physical computers, then five people; measure the REQ-041 budgets (comment delivery within 200 ms, join within 3 s) and the network conditions: firewall prompts and profiles, multicast absence (the invite-link fallback) and access-point isolation. Screens not yet checked on screen: Paused, Ended and Reconnecting, a Viewer's screens, resuming after the host restarts.
2. **Known gaps.** Creation proposals have no origin tag; avatar code context is matched by display name; a checkout linked with Choose folder… is not a registered project, so the project trust gate does not apply to it; Delete still shows on a joined project's page (the core refuses it).
3. **macOS.** The core transport, protocol, storage and discovery contain no Windows-specific code but have not run there. Needed: the Tauri bundle's `NSLocalNetworkUsageDescription` and `NSBonjourServices` (`_peerspec._tcp`) keys and help text for a denied permission; checking that `mdns-sd`'s socket on port 5353 coexists with `mDNSResponder`; an end-to-end driver, because the CEF/CDP runner cannot drive WKWebView; core tests on a Mac (`./scripts/test-core.sh -p peer-spec-core collaboration`). Ad-hoc signatures may ask for the Local Network permission again after each build.
4. **Linux.** The core has no Linux platform module yet (SPEC-008 T1.6), so there is no Linux Tauri app; collaboration there follows that work, then a build and run script, the CEF runner check, firewall help for `ufw` and `firewalld`, and checking that port 5353 is shared with `avahi-daemon`.
5. **Deferred features (D14).** Authority restore fence, receipt-only recovery, Make public, cursors and Follow, optional checked project copies, guest history restore, offline branches and reconciliation, the external review bridge. Each needs its own authorization and design.
6. **Cryptographic review.** The pairing-code construction (commit and reveal of nonces added to the TLS exporter value) has not had an independent review (OQ-7).
