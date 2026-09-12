# ADR-003 — App-owned agent file operations

Status: **Rejected by the user, 2026-09-13.** Shell execution, including Python and script-dependent skills, must remain available. This alternative is preserved as investigation history and must not be implemented.

## Problem and evidence

Codex 0.154.0 permits temporary-directory reads/writes outside the selected grant despite explicit denies. An outer Seatbelt sandbox prevents the inner sandbox from starting (exit 71). The current shell-based provider profile therefore fails M0.

A controlled fake Responses endpoint verified another configuration: no execution environments, empty integrations and supported capability disables. The model request then exposed only the app-owned callback, `request_user_input`, and logical `skills.list/read`. Undeclared shell, patch and browser calls were rejected by the router. All bundled skill entries were disabled using their runtime-discovered paths. This proves the exact binary/configuration tool contract, not a real model run. Residual skill-tool access bounds are still under investigation. Evidence: `/private/tmp/peer-spec-m0-provider/MOCK-RESPONSES.md`.

## Proposed responsibility boundary

Retain local Codex App Server for account/model selection, model transport, conversation turns and clarification. Configure no execution environment and no general shell, filesystem, browser, MCP, app or plugin executor. Rust owns the permitted file operations and exposes a small set of typed dynamic tools. No local listener is added to the application.

- Ask can list/read bounded immutable source, repository, selected-skill and discussion captures using capture-relative IDs. It can submit structured proposal data for later human acceptance. It cannot write canonical source.
- Iterate can additionally read current specification files and submit explicit create/replace/delete/rename operations within its recorded folder grant/exclusions. Each operation names expected bytes/identity (or expected absence), and the Rust file boundary revalidates paths, links, size and current state. New files within that grant need no extra filename permission.
- Iteration writes take effect during the run, after the durable baseline/reservation exists. Existing exact-byte journal/history/recovery and Keep/Undo rules apply. A callback result reports only observed committed or explicitly failed/unknown outcomes.
- Every callback carries the live run/capture/lifecycle identity. A closed or cancelled run cannot authorize another write. Stop revokes callbacks, drains any already-started file operation to a known or recovery state, and terminates/reaps its owned provider.
- Skills are captured instructions/resources. Skills that require scripts, shell commands or unavailable connectors are explicitly unsupported; the app never enables an executor to satisfy them.

`request_user_input` remains a bounded host callback. The residual logical `skills.list/read` tools are acceptable only if source inspection/runtime tests prove they cannot read outside the fixed captured resources or access another executor; otherwise this alternative also fails M0. All unrelated inventories remain disabled and verified before a turn. Pin the provider binary/configuration and reject unverified versions.

## Consequences and acceptance

The Rust core becomes the single file-operation authority instead of delegating writes to provider shell processes. Native UI, reusable core, local Codex account/model use, direct iteration editing and post-edit Keep/Undo remain. General coding-agent shell behavior is intentionally unavailable within Peer Spec. No database or deployed contract migration exists yet.

Affected areas: selected design agent/profile and iteration ownership sections, M0/M3/M5 tasks, proposed native ADR, Rust agent/file/workbench boundaries, typed App Server callbacks and focused protocol/file-operation tests. Product requirements remain unchanged if the stated bounds and direct-edit behavior are proven.

Before production adoption: user selects this change; resolve remaining skill-tool bounds; prove Ask/Iterate with actual captured context and hostile scope/link/temporary-path attempts; prove stale callback rejection and Stop; run a scoped real provider turn without treating a mock as model-service evidence. Keep the original failed profile unavailable.
