# PeerSpec macOS collaboration increment tasks

Status: **Future v2 milestone plan.** These are review milestones only. They authorize no dependency installation, coding or network/model run and require the implemented/accepted v1 baseline before v2 implementation.

## Stage 1 — V1 local workbench prerequisite

1. Review the accepted v1 local source, persistence and App Server boundaries that this increment reuses; record macOS-specific proof gaps.
2. Reuse v1 SwiftUI/AppKit reader, chat, review, local-agent and local global-iteration contracts; do not reopen or reimplement them here.
3. Verify v1 source-anchor identities survive reader layout changes and are sufficient for v2 presence mapping.

Exit evidence: accepted v1 implementation verifies a stable local source-anchor and agent/source boundary for v2 integration.

## Stage 2 — V2 host-led macOS LAN review

1. Implement and test opt-in Bonjour discovery, direct invitation/manual join, device enrollment, host admission and per-session roles.
2. Implement ordered review events, manifest-verified replica transfer, bounded catch-up, revocation and host-stop pause behavior for up to five members.
3. Integrate the v1 host global iteration boundary: live verified revisions, source-mutation reservation, manual Keep/checked Undo, personal Automatic, and the new v2 selected live-derived-output audience grant.
4. Implement transient source-anchored cursor updates and local Follow behavior.

Exit evidence: five macOS participants complete SCN-025, SCN-038, SCN-041, SCN-085 through SCN-093 and SCN-096 through SCN-099 without host-election or remote-agent control.

## Stage 3 — V3 portable collaboration handoff

1. Hand off the v2 durable guest app/project-copy baseline, offline reading, draft/outbox preservation and paused-session behavior to SPEC-003.
2. Keep independently editable offline branches/reconciliation, Windows and external Codex bridge out of v2 implementation and plan them only in SPEC-003.

Exit evidence: SPEC-003 accepts the v2 guest-copy, source-authority and context-publication contracts without reopening v1/v2 ownership.

## Dependencies and review gate

V2 depends on accepted PeerSpec v1 local source/recovery, agent-policy, persistence and native UI contracts; V2 must select and prove its own transport/enrollment decisions. V3 depends on V2's verified replica and source-authority contracts. V2 implementation begins only after the local v1 baseline is implemented/accepted and the user reviews and approves this increment design.
