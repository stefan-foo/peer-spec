# Future delivery roadmap: Windows and offline collaboration

## Status

Planning only. v1 design review precedes its implementation approval; v2 and v3 remain future deliveries. These milestones are not executable tasks and authorize no repository, dependency or product change.

## Inputs

- [v1 local macOS workbench](../SPEC-001-local-macos-workbench/requirements.md), including in-app Review comments and its deferred external-Codex bridge extension.
- v2 macOS LAN/cursor specification, including app-copy, enrollment and shared-revision contracts.
- [v3 requirements](requirements.md) and [v3 design boundary](design.md).

## Milestone V3.1: Review Windows-native product boundary

- [ ] Complete
- Outcome: A separately approved Windows UI/runtime stack, target matrix, native accessibility approach, installer/signing plan and adapter boundary.
- Traceability: REQ-024; SCN-022, SCN-030, SCN-047.
- Gate: Separate design review. WinUI 3 remains an evaluated candidate until that review.

## Milestone V3.2: Prove Windows collaboration compatibility

- [ ] Complete
- Outcome: Native Windows enrollment, manual invitation, contextual LAN help, permissions and verified app-copy transfer behave against the selected v2 protocol contract.
- Traceability: REQ-024/027; SCN-022, SCN-030, SCN-059, SCN-062.
- Gate: V3.1 approval and synthetic Windows/macOS interoperability evidence.

## Milestone V3.3: Deliver private branches and reviewed reconciliation

- [ ] Complete
- Outcome: Contributors retain L from R, compare R/L/H with H, resolve conflicts manually and publish only a reviewed candidate through ordinary current-permission proposal acceptance.
- Traceability: REQ-027; SCN-059–065.
- Gate: V3.2 app-copy/recovery contract and a reviewed source-journal/merge design.

## Milestone V3.4: Integrate staged agent and review-bridge results

- [ ] Complete
- Outcome: The deferred capture-scoped loopback bridge stages external review results privately without direct writes, scope expansion or bypassing current publication/proposal acceptance; inherited host global-iteration authority remains unchanged.
- Traceability: REQ-027; SCN-075, SCN-076.
- Gate: V3.3 and the v1 Review comments boundary; explicit loopback security/recovery design review.

## Completion criteria

- [ ] Windows support is evidenced on the reviewed target matrix and is not inferred from macOS behavior.
- [ ] Offline reading retains only verified app copies; no mesh, server authority or hidden shared write exists.
- [ ] R/L/H conflicts, path/case collisions and binary human contributions require visible human decisions.
- [ ] Contributions and staged external results respect current host permission and explicit proposal acceptance.
