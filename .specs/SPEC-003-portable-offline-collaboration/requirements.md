# Requirements: Windows and offline collaboration

## Purpose and delivery boundary

This is v3 of three separately reviewed delivery specifications:

1. v1 delivers the local macOS SwiftUI/AppKit agent workbench.
2. v2 adds macOS LAN collaboration and shared-reader cursors.
3. v3 adds a separately designed Windows-native application and editable offline reconciliation.

This document does not authorize implementation. It reuses the product's stable requirement IDs only for the future Windows portion of REQ-024 and the offline-work portion of REQ-027. [V1 REQ-030](../SPEC-001-local-macos-workbench/requirements.md#req-030-review-comments-inside-the-app) owns in-app Review comments and explicitly defers the external Codex bridge. This v3 document defines that deferred extension without redeclaring REQ-030 as an owned heading.

## Glossary

- **App copy**: a complete, verified local specification snapshot retained by the application.
- **R/L/H**: the shared base revision (**R**), a private local revision (**L**) and the host's current revision (**H**).
- **Contribution**: a human-reviewed candidate derived from reconciliation and submitted for ordinary shared proposal acceptance.

## Requirements

### REQ-024: Deliver a future Windows-native application

> **Transferred, 2026-10-04.** Windows delivery is now owned by [SPEC-008](../SPEC-008-tauri-desktop/requirements.md), which the user selected as a Tauri 2 application for Windows, Linux and macOS (decisions D1–D12 there). The criteria below are retained as history; criteria 1–2 are superseded by SPEC-008 D1, and criterion 4 moves to the planned SPEC-009.

**User story:** As a Windows user, I want a native application with behavior compatible with the approved delivery scope, so that I can take part without relying on a macOS application or development tooling.

#### Acceptance criteria

1. WHEN Windows delivery is separately approved, THE product SHALL use a Windows-native UI design reviewed for that delivery; it SHALL NOT inherit a Tauri, React, Rust or macOS UI implementation mandate from earlier planning.
2. THE Windows design review SHALL select and prove the exact UI/runtime stack before implementation. WinUI 3 is a candidate, not a selected implementation decision.
3. THE Windows application SHALL inherit the v1 local project/specification catalog behavior, including configured project-tree scanning with `.specs` and `specs` as defaults and project/specification filtering. It SHALL preserve approved local reading, human review and personal-agent boundaries when no Codex installation or provider is available; ordinary reading and human comments SHALL remain usable.
4. WHEN LAN collaboration is enabled on Windows, THE product SHALL use the reviewed manual secure-enrollment flow, current permission checks and contextual Windows LAN/firewall help; it SHALL NOT use a peer mesh, cloud relay, server authority or automatic merge as a substitute.
5. THE Windows delivery SHALL validate its own installer, signing, upgrade, local storage, filesystem and permission behavior on supported Windows targets before claiming compatibility with the macOS deliveries.

### REQ-027: Continue private offline work and reconcile it with the host

**User story:** As a Contributor who loses the host connection, I want to continue on a private branch and later reconcile it safely, so that offline work is retained without silently changing shared source.

#### Acceptance criteria

1. WHEN v2 has supplied a complete verified app copy, THE v3 application SHALL keep that copy readable offline; it SHALL not create a successor host, mesh authority or hidden shared write.
2. A Contributor SHALL be able to create an editable private branch from R and retain ordered local revisions, timestamps and exact bytes through restart while H is unavailable.
3. WHEN the host returns, THE product SHALL compare R, the selected L and current H. Compatible results and conflicts SHALL remain reviewable; timestamps SHALL not choose a winner.
4. BEFORE a contribution reaches shared source, THE product SHALL require human review of the exact merged result, current Contributor permission and current host/path constraints. Shared source SHALL change only through the established proposal acceptance path.
5. Reconciliation SHALL preserve uncaptured local work, private chats and agent transcripts. It SHALL support included human contribution assets, including binary files, create/delete/rename operations, and cross-platform path/case/collision conflicts without silently replacing either side.
6. IF a base, host revision, permission, artifact or disk outcome is unavailable or uncertain, THEN THE product SHALL preserve R/L/H evidence and block ready publication with an explicit reason.
7. During private-branch reconciliation, agent answers and external Codex review-bridge results SHALL remain staged review content. They SHALL not apply a contribution, expand its scope or bypass current shared acceptance. This restriction does not change the separately authorized v1/v2 host global-iteration direct-write path.

## Deferred external Codex review-bridge extension

The v3 extension begins only after the user explicitly selects one specification and immutable review capture from the v1 Review comments flow and chooses **Enable connection**. It is not a LAN route, a Codex UI scrape, an automatic listener or a general remote-agent API.

1. The app SHALL bind a separate loopback service only to `127.0.0.1`, using the first free port in 4173–4175. It SHALL not replace an occupied listener, select another port silently, mount on the LAN listener or advertise through discovery. If all three ports are busy, it SHALL retain the prepared capture and report the blocker.
2. Each enabled connection SHALL use a random 256-bit bearer token bound to the local participant, current app boot, one capture/specification, allowed result kind and one-hour expiry. The app SHALL retain only its token hash, invalidate all tokens at restart and on expiry/role/session revocation, and require a fresh explicit enablement rather than automatically reopening the bridge.
3. The token SHALL allow only bounded reads of that frozen capture and private staging of a structured result. The bridge SHALL expose no source-apply, proposal-accept, resolve, membership, arbitrary-path, LAN-mount or peer-proxy operation.
4. A staged result SHALL remain private until the local user reviews its replies, evidence, changes and audience. Publication SHALL recheck the capture digest, source/message versions, current membership/role and source/path grants; a resulting source proposal SHALL still require ordinary current proposal acceptance.
5. The external skill may receive a user-only local descriptor, but tokens/descriptors SHALL stay outside source, shared history, backups, logs and diagnostics. External provider attribution is declared by the enabling participant; private backend transcripts and IDs are not published.

## Explicit exclusions

This v3 scope excludes a mesh, automatic host election, cloud/server authority, cloud sync, automatic conflict resolution, automatic shared writes, remote control of another participant's agent, and automatic publication of external review results. The bridge does not provide direct source authority. These exclusions do not remove the separately authorized v1/v2 host global-iteration direct-write path. V3 also does not select the Windows stack or authorize implementation.

## Acceptance scenarios

These cases retain their existing IDs; local-only adaptations and deferred extensions are recorded in [traceability](../../TRACEABILITY.md).

| ID | Given | When | Then |
|---|---|---|---|
| SCN-030 | Multicast is blocked but an approved direct route exists | A Windows guest uses the host's manual invitation and opens LAN setup | The same verified admission can proceed, help shows Windows instructions, and the app neither changes the network profile nor claims that all empty discovery results have this cause (REQ-017/018/019). |
| SCN-059 | The last shared revision is R and the host is offline | Bozidar applies two reviewed changes in Work locally and restarts | His local revisions and times remain available, shared R is unchanged and no successor host exists (REQ-013/027). |
| SCN-060 | Local work L and returned host revision H descend from R with compatible edits | The Contributor reconciles L with H | The preview contains both sets of edits; publication produces a proposal against H and source changes only after explicit shared acceptance (REQ-006/027). |
| SCN-061 | Local L and host H make different edits to the same base passage | The Contributor reconnects with a later device timestamp than the host | Both changes and base R remain visible as a conflict; the later timestamp grants no overwrite authority and acceptance remains blocked until resolution/review (REQ-016/027). |
| SCN-062 | A project folder contains uncaptured edits while its app has local revisions | A newer shared revision downloads after reconnect | The shared app copy updates independently, project writes remain paused and neither the uncaptured files nor private revisions are overwritten (REQ-013/027). |
| SCN-063 | A contribution was prepared by a Contributor who is now a Viewer | Its publication reaches the returning host | The host refuses publication under the current role while retaining already-held shared history and private local work on the originating device (REQ-019/027). |
| SCN-064 | Local snapshot L was submitted and the Contributor has since created L2 | The acknowledgement confirms acceptance of exactly L | Only L is marked integrated; L2 remains private work and project synchronization is checked separately (REQ-020/027). |
| SCN-065 | A reviewed reconciliation targets host H and local L | The local head advances to L2 before Publish proposal freezes the reviewed submission | The stale local publication is rejected with L2 and the preview retained; a refreshed comparison requires fresh consent (REQ-008/027). |
| SCN-074 | A scoped external Codex capture for spec A already has a staged result | The external skill retries the identical submission after losing its response | The same private result is returned without duplicate storage, a shared reply, a source write or resolution (REQ-020/030). |
| SCN-075 | An external review result is retained locally but the host is absent or the contributor was downgraded | The user tries to publish its source proposal | Publication is blocked with the result preserved; reconnect or token renewal does not queue acceptance or restore old permissions (REQ-013/019/030). |
| SCN-076 | A valid external capture token belongs only to spec A | Its holder requests a file from spec B | The request returns no B content or metadata and does not broaden the capture (REQ-019/023/030). |
