# Electron desktop delivery tasks

Status: **Implementation started with bounded E1A-01 baseline preparation on 2026-10-03. All full tasks remain open; no Electron product implementation, dependency installation or platform acceptance is claimed.** Based on the [selected design](design.md) and [existing plan](plan.md), including the user's Windows-to-Windows LAN, core platform-interface, macOS preservation and Electron macOS clarifications.

Deliver one Electron codebase for Windows, Linux and macOS while maintaining the Swift macOS application. **V1 includes the local workbench and LAN collaboration across the complete same-platform/cross-platform client matrix, explicitly macOS-to-macOS, macOS-to-Windows and Windows-to-Windows.** Rust remains the single owner of domain behavior, source safety, persistence, provider orchestration and all peer communication/session logic. The existing directory name is retained.

The [immediate V1 requirements](requirements.md) govern this checklist. The 1A–1F and 2A–2F labels are implementation increments inside V1. The local gate is an internal foundation milestone; V1 completion requires both local and collaboration exits. Prove every pairing from 2A/2B onward, with macOS paths included immediately. Communication integration can proceed on proven core/security/UI contracts while remaining local UI/package work continues.

## Execution rules and inputs

- This checklist authorizes no product implementation or dependency installation. Execute only the increment the user authorizes; review and prove its prerequisites before dependent work. Keep uncommitted baseline work intact.
- Each task identifies its responsible modules, dependencies and completion evidence. Suggested new module paths are responsibilities to establish, not claims that those modules exist. No people, dates or effort estimates are assigned before the 1A proofs.
- Mark a task complete only with recorded evidence for its stated scope. An increment remains open until its full exit gate passes on all required targets. A blocker stays visible; missing functionality is not replaced by mocks or weaker permission/identity rules.
- Every coherent shared-core change includes narrow behavioral checks and relevant Swift/macOS regressions before completion. Regenerate changed UniFFI bindings, build the complete Swift app, and exercise affected native flows. Electron macOS has separate backend/package/UI checks. Preserve `.build` caches and do not run unrelated suites repeatedly.
- Keep platform differences behind focused typed contracts in their owning modules. Share the domain contract cases; add real platform-specific cases. Use traits only at actual implementation/substitution boundaries, with concrete modules/enums elsewhere. Unsupported capabilities return explicit errors.
- Put TLS/connections, peer codec/framing, admission/discovery, authorization, synchronization, receipts/retry/reconnect, transfer, replicas, publication and presence in `peer-spec-core`. Electron and Swift forward typed actions/events and present UI/platform effects. The desktop process adapter owns local IPC translation, with no duplicate peer runtime in JavaScript, Swift or `peer-spec-desktop`.
- Each evidence record names the task, build/commit and intended local changes, OS/filesystem/toolchain/provider versions, commands, results and remaining limitations. Store task evidence under this specification's `evidence/` when executing the authorized work.

Behavior inputs: [SPEC-001 requirements](../SPEC-001-local-macos-workbench/requirements.md), [design](../SPEC-001-local-macos-workbench/design.md), [current tasks/evidence](../SPEC-001-local-macos-workbench/tasks.md); [SPEC-002 requirements](../SPEC-002-live-macos-collaboration/requirements.md), [design](../SPEC-002-live-macos-collaboration/design.md), [protocol](../SPEC-002-live-macos-collaboration/protocol.md), [tasks](../SPEC-002-live-macos-collaboration/tasks.md); [SPEC-003 requirements](../SPEC-003-portable-offline-collaboration/requirements.md) and [design](../SPEC-003-portable-offline-collaboration/design.md). Preserve existing requirement/scenario IDs and state; reconcile the older platform allocation through E1A-02.

## Delivery sequence

| Increment | Demonstrable outcome | Entry dependency |
|---|---|---|
| 1A | Reviewed baseline, platform interfaces and real source/provider/renderer feasibility proofs | Authorized bounded proof and approved dependencies |
| 1B | Portable core, packaged backend, safe IPC and platform implementations | All 1A exit proofs |
| 1C | Install, navigate, search and read real project files | Relevant 1B contracts and 1B exit |
| 1D | Global/inline/detached discussions and personal agents | 1C and proven provider lifecycle |
| 1E | Checked proposals, iterations, Keep/Undo, history, Restore and recovery | 1D and verified source/persistence contracts |
| 1F | Accepted local foundation packages with Swift compatibility | 1C–1E exits; internal V1 milestone |
| 2A | Shared-core trust/protocol proofs across the full matrix | Stable required 1B/1C boundaries and bounded proof authorization |
| 2B | Enable, share, join and exchange durable comments across the full matrix | Required 1B/1C/1D contracts and all 2A proofs |
| 2C | Personal agents, reviewed publication and host-only source decisions | 2B and 1E source lifecycle |
| 2D | Presence, Follow and complete two-person interoperability | 2C |
| 2E | Shared history, host Restore and optional checked guest copies | 2D |
| 2F | Accepted V1 local and one-host/four-guest collaboration release | 2E and 1F local acceptance |
| 3 | Additional distributions, architectures and package formats | Separately approved expansion; not a prerequisite for Phase 4 |
| 4 | Private offline branches, reviewed R/L/H reconciliation and restricted external review | Phase 2 contracts and separate detailed design review |

The sections below carry the plan's increment gates. Task dependencies permit preparation against proven contracts; they never waive an earlier increment's exit or authorize the next increment.

## 1A: freeze the baseline and prove the difficult boundaries

### E1A-01: capture the working baseline and parity ledger

- [ ] Complete
- [x] Add read-only baseline capture tooling and pass its seven focused behavioral tests.
- [x] Build the complete Swift app and inspect its actual disposable-state workbench launch.
- [x] Record the parity ledger and baseline provenance, separating historical evidence from current observations.
- [ ] Complete the populated current-app feature walkthrough and record a stable baseline while preserving concurrent local work.
- Progress/evidence: [baseline preparation](evidence/baseline.md) and [parity ledger](evidence/parity-ledger.md). The checked preparation items do not complete E1A-01 or waive any 1A proof.
- Owner: Electron specification and baseline evidence; existing Swift workflows are the reference.
- Depends on: current checkout and existing requirements/design/evidence.
- Work: record the working app/build and intended uncommitted baseline without resetting it. Map every functioning feature and retained requirement/scenario to observed behavior, baseline evidence, Rust operation, Electron surface, target acceptance case, task ID and completion state. Distinguish implemented features, incomplete approved v1 work and later scope.
- Verify: review the ledger against the full feature inventory and current app; include recent worktree, storage, discussion, approval, renderer and prompt features. Explicitly identify iteration/Keep/Undo/history/recovery prerequisites and any other unfinished requirements.

### E1A-02: reconcile the specification and project boundaries

- [ ] Complete
- Owner: Electron requirements/design artifacts and directly affected existing specification/project documents.
- Depends on: E1A-01.
- Work: refine the immediate Electron V1 requirements and produce reviewable detailed design from the plan and ledger. Align SPEC-001 as the retained Swift product, SPEC-002 as the V1 shared-core collaboration behavior for the full client matrix, and SPEC-003 as subsequent offline/external review rather than deferred Windows stack selection. Update affected traceability, manifests, ADRs, README and engineering/build instructions within the adopted scope; preserve stable IDs and existing changes.
- Verify: no competing WinUI prerequisite, macOS-only transport mandate or Electron exclusion remains in the adopted delivery scope. Existing macOS authorization/evidence is not converted into Electron approval or completion. Record which revised contracts need review; run applicable document/manifest checks.

### E1A-03: freeze targets, state policy and acceptance workloads

- [ ] Complete
- Owner: platform acceptance matrix, storage compatibility decision and performance baseline.
- Depends on: E1A-01, E1A-02.
- Work: review Windows 11 x64/NTFS, Ubuntu 24.04 LTS x64/ext4 with GNOME Wayland/X11, and a proven compatible macOS 14+ Apple Silicon/APFS Electron baseline. Retain Swift's supported matrix. Decide exact OS-local data roots, Electron macOS default and any explicit same-machine Swift/Electron reuse policy; preserve `--data-directory` and existing Swift state. Read the actual supported schema/upgrade code, currently schema 8 with schema 7 upgrade, again at execution time.
- Verify: separate unproved architectures/filesystems, network/cloud roots and WSL paths from support claims. Define representative documents, catalogs, transcripts and event streams; record starting measurements and choose reviewed startup/memory/responsiveness budgets after the proofs. No copied macOS database is treated as Windows/Linux source identity, and no Swift store opens/upgrades implicitly.

### E1A-04: review and pin the minimal dependency/toolchain set

- [ ] Complete
- Owner: approved dependency register, toolchain declarations, package locks and license manifests.
- Depends on: E1A-02, E1A-03; dependency approval before installation.
- Work: review the proposed Electron/React/TypeScript, build/packaging, component, renderer, Rust binding/watcher and test choices. Select one control primitive family and packaging pipeline; add optional state/virtualization pieces only for a demonstrated need. Pin exact compatible versions, transitive locks and licenses; preserve reviewed SQLite/rendering inputs.
- Verify: lock-based cached builds are reproducible; Windows/Linux/Electron macOS builds need no Swift, and Swift builds need no Node/Electron. Record runtime/security maintenance responsibilities and the tested Electron automation combination. Proposed libraries alone are not installation authority.

### E1A-05: prove a packaged Electron-to-Rust vertical slice

- [ ] Complete
- Owner: bounded `desktop/` shell and `peer-spec-desktop` backend proof, with minimal reviewed portability adapters needed to compile it.
- Depends on: E1A-03, E1A-04.
- Work: call a real core operation through a packaged backend on every Electron OS. Exercise typed handshake, framed traffic, a large document/event workload, cancellation, backend loss and renderer reload. Measure startup, idle memory and IPC overhead. Keep proof adapters bounded; adopt them into production only after 1A passes.
- Verify: matching packaged binaries/resource paths, visible incompatible-handshake refusal before mutation, bounded queues/payloads, no startup listener/provider turn, preserved unsaved buffers and explicit unknown outcomes. A browser preview or mocked Rust response is insufficient.

### E1A-06: prove Windows source authority on NTFS

- [ ] Complete
- Owner: bounded `files`, `creation`, `review` and storage source-safety fixtures.
- Depends on: E1A-03, E1A-04.
- Work: prove held-handle persistent identities, component-wise reparse/junction refusal, exact-byte capture, exclusive creation, checked replacement and journal recovery. Exercise case/path aliases, reserved names, alternate streams, UTF-16/long paths, sharing modes, ACL retention and locked-file failure.
- Verify: real disposable NTFS files under standard-user operation; race/replacement, same-content new identity, BOM/CRLF/binary bytes, interrupted application and retained recovery. No canonicalize-then-reopen shortcut or unchecked retry may authorize a write.

### E1A-07: prove Linux source authority on ext4

- [ ] Complete
- Owner: bounded Linux implementations/fixtures in the same source owners.
- Depends on: E1A-03, E1A-04.
- Work: prove an ext4 persistent-identity/handle scheme, descriptor-relative no-follow access, exclusive creation, checked replacement, file/directory durability and crash recovery. Exercise rename/remount and inode reuse without requiring elevated normal application operation.
- Verify: real disposable ext4 tests distinguish persistent identities from mount-local device/inode numbers or path/content similarity. Unsupported identity capabilities block source support visibly; they never silently weaken the shared contract.

### E1A-08: prove Electron macOS reuse without Swift regressions

- [ ] Complete
- Owner: Darwin core adapters, Electron macOS backend/bundle proof and relevant Swift regression fixtures.
- Depends on: E1A-03, E1A-04, E1A-05.
- Work: run the existing Darwin identity/source contracts from the Electron sidecar, retain `macos-v1` identities and existing state formats, and prove backend/resource/process behavior in the macOS package. Exercise the selected data-root policy and reject simultaneous Swift/Electron ownership of the same store.
- Verify: checked bytes/replacement/recovery and external-save refresh through Electron macOS; unchanged source/history on contention. Regenerate affected bindings, build the complete Swift app and run relevant current core/native checks. Swift success does not substitute for Electron bundle proof.

### E1A-09: prove real providers and owned descendants on every target

- [ ] Complete
- Owner: `agent` policy/process proofs and actual installed provider evidence.
- Depends on: E1A-04, E1A-06, E1A-07, E1A-08.
- Work: perform one real Ask and one checked proposal flow on Windows/Linux/Electron macOS. Prove account-readable evidence, scratch-only tool writes for Ask/request-edit, integration/network restrictions, startup/setup failure and stop/descendant termination. Preserve the distinct existing direct-iteration permission profile and Swift macOS policy.
- Verify: real provider sentinel and model flows on each OS, including backend death and forbidden source writes during Ask. Job/process ownership alone is not sandbox proof. No unrestricted or WSL fallback; a failed policy proof blocks the dependent agent feature.

### E1A-10: prove UI primitives and isolated content in actual windows

- [ ] Complete
- Owner: Electron renderer/components, content surface and host adapter proof.
- Depends on: E1A-04, E1A-05.
- Work: exercise the chosen tree, keyboard/drag behavior, isolated reader, selection/inline overlay geometry, resizable panels, source view and detached conversation in production window configurations on all three OSes. Select the content-surface/CSP/message isolation design from this proof.
- Verify: malicious document HTML/SVG/scripts cannot reach application commands; sender/generation checks, safe local assets, Unicode offset round trips, focus, clipping, small windows, IME and accessibility work. Capture complete affected-window evidence and retain the WebKit renderer behavior.

**1A exit:** all ten proofs/decisions are reviewable, source/provider/isolation boundaries pass on the declared targets, and affected Swift behavior remains verified. A failed proof blocks production work in that boundary and reopens its design. No LAN subsystem is built here.

## 1B: make the core and backend portable

### E1B-01: establish focused core platform interfaces

- [ ] Complete
- Owner: owning `files`, `storage`, `agent`, `repository` and project-observation modules; core composition.
- Depends on: 1A exit, especially E1A-06, E1A-07, E1A-08, E1A-09.
- Work: define small typed contracts for persistent identity/held source access, durable settings/locking, owned processes, execution policy, Git resolution and watch subscriptions. Establish core-owned composition for the reusable V1 communication runtime and its later proven protected-state adapters. Keep review/domain decisions shared; place Windows/Linux/Darwin implementations behind their responsible boundaries. Preserve current macOS implementations while extracting the boundary.
- Verify: common behavioral cases run against each real implementation, platform-specific limitations are typed and visible, and no universal platform service, duplicated validation or widespread OS branching is introduced. Include current Swift/core regressions and document unsafe platform operations' safety contracts.

### E1B-02: add target-aware builds and platform test runners

- [ ] Complete
- Owner: Cargo workspace, SQLite/resource build scripts and native Windows/Linux/macOS runners.
- Depends on: E1B-01, E1A-04.
- Work: make Rust/SQLite build and test entry points target-aware; preserve pinned SQLite source/settings, locks, manifests and macOS build behavior. Add the backend binary target and generated-contract checks. Cache approved inputs/builds without cleaning existing `.build` output routinely.
- Verify: core/backend tests execute on real Windows/Linux/macOS runners; shared-core/FFI checks generate matching Swift bindings and build the complete app. Cross-compilation is reported separately from runtime evidence; no Unix-only safety test is silently skipped.

### E1B-03: implement portable identities and checked source access

- [ ] Complete
- Owner: `files/identity`, `files`, `creation` and `review/source_changes` platform implementations.
- Depends on: E1B-01, E1B-02.
- Work: adopt the proven Windows/Linux source primitives and retain Darwin semantics. Preserve identity format validation, held no-follow authority, exact bytes, source exclusions, exclusive creation, ACL/mode rules, journal staging and before-state checks. Reject unsupported names/capabilities explicitly.
- Verify: focused contract tests cover source replacement/races, case/name conflicts, encodings/binary bytes, locks, partial operations, remount/identity behavior and recovery. Run equivalent real filesystem cases plus current macOS source regressions; do not silently rename paths.

### E1B-04: implement durable settings, cleanup and cross-process ownership

- [ ] Complete
- Owner: `storage/settings`, `storage_maintenance`, core data-root ownership and schema owner.
- Depends on: E1B-01, E1B-02, E1B-03.
- Work: implement portable atomic personal-setting replacement, permissions/durability and identity-checked cleanup. Enforce a Rust-owned data-root lock across backend processes and the Swift in-process core, including path aliases and overlapping roots. Preserve state on ownership refusal and guard overlapping source mutations through the source owner.
- Verify: failed/partial writes, contention, crash/restart, unsafe cleanup paths and active-work exclusion preserve data. Launch two backends and Swift versus Electron macOS with the same data directory; prove one owner and no journal corruption. Preserve macOS settings/cleanup behavior.

### E1B-05: implement portable provider discovery, policy and process lifetime

- [ ] Complete
- Owner: `agent/policy`, `agent/transport/process`, capture/scratch and provider lifecycle owners.
- Depends on: E1B-01, E1B-02, E1B-03, E1B-04, E1A-09.
- Work: adopt proven platform profiles and Windows Job Object/Linux/macOS process-lifetime implementations. Resolve verified provider executables, preserve authoritative custom paths, contain temporary writes and own descendants from spawn through partial setup, cancellation, backend crash and exit.
- Verify: real setup/permission/Ask/proposal/continuation cases, malformed output, bounded queues and teardown on every target. Run relevant Swift macOS policy/process/continuity regressions. Visible provider absence does not block ordinary reading/comments.

### E1B-06: port Git execution and repository guards

- [ ] Complete
- Owner: `repository/process`, selection/deletion and repository settings.
- Depends on: E1B-01, E1B-02, E1B-03, E1B-05.
- Work: resolve a verified platform Git executable and portable hook-disable/null handling with argument arrays. Preserve repository identity, bounded output/cancellation, environment isolation, branch/worktree semantics and local-change/active-run/deletion guards.
- Verify: branch and worktree mutations on all targets; missing Git, hostile ambient Git configuration, interrupted commands, locked/main/current worktrees and tracked/untracked/ignored changes. Existing macOS repository behavior remains covered.

### E1B-07: add core-scoped observation for Electron

- [ ] Complete
- Owner: Rust project/watch subscriptions and discovery integration; retained Swift `ProjectWatchSet` adapter.
- Depends on: E1B-01, E1B-02, E1B-03.
- Work: implement Windows/Linux/macOS observation for the Electron backend, with bounded/coalesced work, stale-generation fencing and verified rescan after overflow/loss. Keep Swift FSEvents integration and core scanning contracts intact.
- Verify: atomic editor saves, missing-root reappearance, stale callbacks, watch overflow, worktree changes and root reconfiguration never broaden configured scans or authorize writes. Exercise both macOS shells' refresh paths.

### E1B-08: implement versioned desktop contracts and generated declarations

- [ ] Complete
- Owner: `peer-spec-desktop` transport DTOs, core operation mappings and generated TypeScript declarations.
- Depends on: E1B-02, E1B-03, E1B-04, E1A-05.
- Work: define Rust-owned command/result/error/event schemas, handshake/capabilities, canonical IDs/digests, decimal-string 64-bit versions, explicit absence/null and UTF-8 offsets. Generate declarations from source; runtime-validate inputs. Bound frames, outstanding requests and content/assets; paginate/chunk larger results.
- Verify: generated-output drift, malformed/oversize frames, incompatible versions, max versions, Unicode and unknown capabilities. DTOs contain no raw database/provider access or fabricated local paths/runs; local commands are not the LAN protocol.

### E1B-09: implement snapshots, subscriptions, cancellation and outcome recovery

- [ ] Complete
- Owner: Rust desktop adapter and existing core operation/outcome owners.
- Depends on: E1B-08, E1B-05, E1B-07.
- Work: provide coherent snapshot/subscription handoff, ordered bounded events, generation fencing, gap resynchronization and cancellation/deadlines. Use stable IDs and authoritative outcomes for consequential operations. Backend startup settles journals before mutations; never replay posting, provider invocation or source application blindly after a lost reply.
- Verify: event loss/backpressure, concurrent snapshots, reload, canceled/late responses, committed action with lost acknowledgement, unknown outcome and retained recovery. Acknowledged drafts survive restart; unacknowledged presentation buffers remain visibly unsaved.

### E1B-10: implement the secure Electron bridge and backend supervisor

- [ ] Complete
- Owner: `desktop/src/main`, narrow preload, resource serving and window/backend lifecycle.
- Depends on: E1B-04, E1B-08, E1B-09, E1A-10.
- Work: launch the verified packaged backend with private framed pipes and no shell/PATH lookup. Validate IPC window/frame/payload/destination, expose named methods only and deny permissions/navigation by default. Keep content surfaces separate from the app bridge; coordinate detached windows through one backend. Reload reuses that backend; quit awaits drafts and settles/cancels work with bounded visible blockers.
- Verify: forged senders/content messages, incompatible binary, backend crash, parent exit, renderer reload and multiwindow contention on all targets. No automatic provider/session restart, orphaned children or startup listener. Electron macOS bundle behavior is tested separately from Swift.

**1B exit:** real platform source/storage/discovery/draft/proposal/provider checks pass; transport/lifecycle contracts are usable and bounded; Swift bindings/build and affected native regressions pass. Core platform interfaces preserve Darwin behavior and report unsupported guarantees explicitly.

## 1C: ship navigation and reading

### E1C-01: implement the project/specification catalog

- [ ] Complete
- Owner: Electron catalog/location/settings surfaces; existing Rust catalog/project/creation operations.
- Depends on: 1B exit, E1A-01.
- Work: add/open/rename/close projects and create specifications; configure `.specs`/`specs` roots with Tab completion; show bounded discovery, search with parent context, sort/activity/manual drag order, manual spec names, archive and verified Locate. Persist selection/preferences without losing drafts.
- Verify: empty/missing/inaccessible/partial states, invalid/overlapping roots, concurrent scan changes, recreated identities and restart. Keyboard/drag interactions in actual packages preserve working selection; active agents block unsafe closure.

### E1C-02: implement branch and managed-worktree workflows

- [ ] Complete
- Owner: Electron repository controls/sheets and Rust repository/catalog operations.
- Depends on: E1C-01, E1B-06.
- Work: branch status/search, explicit fetch/checkout, managed worktree creation/opening, committed-spec preview, per-worktree subsets and guarded deletion. Preserve the current project while opening a review worktree; expose missing-Git/setup errors.
- Verify: local/remote branches, branch already checked out, detached/new-branch choices, unsaved corrections, active runs and dirty/locked/main/current checkout refusal. Deletion preserves branches and retained discussions/history; small windows and modal focus remain usable.

### E1C-03: implement the reader and shared rendering adapters

- [ ] Complete
- Owner: portable rendering assets/source-map definitions, separate WebKit/Electron host adapters and Electron reader.
- Depends on: E1C-01, E1B-08, E1B-10, E1A-10.
- Work: reuse Rust Markdown/source spans and packaged Mermaid/highlighter/assets without a copied renderer fork. Provide Read/Source, outline, source search/selection, document find/zoom, diagram viewport/error/repair entry and reading-position retention. CodeMirror remains a source presentation surface, not a source writer.
- Verify: UTF-8/UTF-16 offset round trips, BOM/CRLF, diagrams/assets, errors, selection/copy, zoom and external atomic-save refresh in Chromium and affected WebKit flows. Untrusted content remains inert; navigation keeps focus and reading position.

### E1C-04: integrate desktop menus, file dialogs and external opening

- [ ] Complete
- Owner: Electron main OS integration and Rust reference/destination validation.
- Depends on: E1C-01, E1C-03, E1B-10.
- Work: native menus/shortcuts, file dialogs, clipboard, default/saved editor selection, explicit browser opening for HTML, reveal in file manager and validated external links. Provide the OS-specific equivalents of current Swift actions, including line-aware editor destinations where supported.
- Verify: selection never launches an external app; explicit actions preserve the saved destination, validate paths and show errors. Windows/Linux/macOS package associations, Ctrl/Cmd behavior, focus and citation destinations work without development tooling.

### E1C-05: implement appearance, retained UI preferences and storage settings

- [ ] Complete
- Owner: Electron settings/presentation state and existing core preferences/storage operations.
- Depends on: E1C-01, E1C-03, E1B-04.
- Work: system/light/dark appearance, panel/reading preferences and storage usage/checked temporary cleanup. Keep source/history, drafts, proposals, Git worktrees and provider-owned external history protected. Use sentence-case labels, accessible optional-help popovers and visible actionable errors.
- Verify: restart and concurrent settings saves retain preferences, failed cleanup is visible, active work is skipped and unsupported/unavailable providers do not block settings/reading. Inspect full windows in relevant sizes/appearances on each OS.

**1C exit:** an installed app on every target adds a real project, navigates/searches/reads it, uses repository controls and reopens with retained selection/preferences. Provider absence is a working state. Shared renderer/core changes retain relevant Swift behavior.

## 1D: ship discussions and personal agents

### E1D-01: implement durable discussion and draft operations

- [ ] Complete
- Owner: Electron conversation sessions and existing Rust conversations/discussions/drafts/preferences.
- Depends on: 1C exit, E1B-09.
- Work: global/inline conversation creation, rename/delete, posted-message correction, resolve/reopen/bulk resolve, ordering/activity and versioned draft autosave. Share one conversation/draft identity across all presentations; preserve empty-draft and concurrent-message behavior.
- Verify: acknowledgement loss, navigation, reload/restart, stale corrections, batch races and concurrent windows preserve drafts/posted history and do not duplicate submissions. Empty unposted drafts follow the existing lifecycle.

### E1D-02: implement inline discussion layouts and detached windows

- [ ] Complete
- Owner: Electron discussion browser/list, inline overlays/rail/overview and main window coordination.
- Depends on: E1D-01, E1C-03, E1B-10.
- Work: source-attached conversations, floating/docked lists, status filters, verified passage marks, resize grips and explicit Show in document. Support detach/reattach with one core identity; preserve the mounted reader, reading position, draft and selected thread.
- Verify: anchors after external edits, stale/unattached threads, long content, small windows, zoom, reduced motion, keyboard grips and multiwindow focus. Inspect complete workbench layouts; opening a thread does not move source unless requested.

### E1D-03: implement streaming/formatted transcripts, search and citations

- [ ] Complete
- Owner: Electron transcript presentation, shared content adapter and Rust message/reference/search operations.
- Depends on: E1D-01, E1D-02, E1C-04.
- Work: formatted/source modes, decoded live answer text, pagination, copy, find across posted pages, match navigation and file citations. Keep loaded text/selection, reading position and accessibility stable during streaming and paging.
- Verify: large transcripts, mode changes, Unicode, missing/ambiguous references, late stream events and navigation preserve drafts and do not publish incomplete provider output. Virtualize only if measured need and selection/find/accessibility contracts pass.

### E1D-04: connect provider settings and composer actions

- [ ] Complete
- Owner: Electron provider/composer controls and Rust agent/skills/conversation preferences.
- Depends on: E1D-01, E1D-03, E1B-05.
- Work: provider discovery/configuration, model/reasoning, skills, Comment/Ask/Agent, explicit start/stop, continuation and explicit context reset. Expose app-level approval and persisted session override; capture the effective approval at admission. Preserve read-only Ask and private diagnostics.
- Verify: real comment→Ask→streamed answer→follow-up on every target, absent/incompatible provider, setup failure, stop and context refusal/reset. Reload/restart do not silently start turns or change a captured approval; proposals enter the 1E review path.

### E1D-05: connect clarification, steering and completion navigation

- [ ] Complete
- Owner: Electron question/notification surfaces and Rust live-turn/question/steering owners.
- Depends on: E1D-02, E1D-04.
- Work: blocking and asynchronous questions with accessible choices/free text, expiry and retained answer drafts; active-turn steering with exact admitted target/mode. Completion navigation opens the originating discussion/passage and clears activity according to the current behavior.
- Verify: multiple questions, terminal/expired turns, lost responses, concurrent windows, late completion and notifications across specifications. Receiving an event/notification cannot start a provider, accept a suggestion or resolve a discussion.

### E1D-06: connect prompt editing, refinement and diagram repair

- [ ] Complete
- Owner: Electron prompt/refinement/repair settings and existing Rust template/refinement/agent operations.
- Depends on: E1D-04, E1C-03, E1C-05.
- Work: editable comment prompts with validated placeholders, independent prompt-refinement/diagram-repair model settings, skill selection, draft refinement/cancel/Undo refinement and explicit Fix diagram. Configuration remains core-owned and admitted requests retain captured wording.
- Verify: invalid templates, provider absence, changing/sending a draft during refinement, cancellation, independent settings saves and checked diagram source context. Refinement requires review/send; diagram repair proposals still require acceptance.

**1D exit:** comment→Ask→question/answer if requested→streamed response→follow-up→detach/reattach→restart preserves history/drafts on every Electron target. Stop/failure, concurrent windows and lost replies pass; macOS core/provider regressions remain verified.

## 1E: complete checked editing and collaboration foundations

### E1E-01: implement exact proposal review and history presentation

- [ ] Complete
- Owner: Electron inline/full proposal review and Rust review/preview/source-diff operations.
- Depends on: 1D exit, E1B-03, E1B-09.
- Work: exact per-file/group/block diff/preview, Accept/Reject/request revision and retained suggestion history. Preserve current affected-file validation, nonconflicting relocation, refreshed warnings, continuation invalidation and decided/outstanding presentation behavior.
- Verify: changed unrelated file does not block; changed target binds the displayed preview, further changes require refresh, overlap/ambiguity blocks. Posting subsequent messages handles outstanding suggestions as currently defined; history never regains decision controls.

### E1E-02: connect checked partial/full acceptance and automatic apply

- [ ] Complete
- Owner: Rust source/review/journal owners and Electron decision controls.
- Depends on: E1E-01, E1D-04, E1B-04.
- Work: apply exact reviewed blocks/coherent groups or remaining proposal changes through the Rust writer. Preserve accepted blocks on rejection, history/reader refresh and captured app/session automatic-approval behavior. Resolve remains a discussion-status operation.
- Verify: partial acceptance, multi-file/coherent changes, duplicate/lost decision replies, stale bytes, concurrent windows and failures. Explicit review stays default; automatic apply has the same identity/version checks. No JavaScript direct-write path or weakened macOS proposal semantics.

### E1E-03: finish direct global iterations in the shared core

- [ ] Complete
- Owner: Rust agent/capture/source reservation/iteration owners, typed desktop/FFI adapters and both Electron/Swift iteration surfaces.
- Depends on: E1E-02, E1B-05.
- Work: implement unfinished global-discussion iteration entry, reviewed target/instruction and selected/all-open discussion versions, exact captures, reserved direct-write lifecycle and per-thread result linkage. Preserve the separate iteration permission policy and explicit human action.
- Verify: captured context changes, source conflicts, cancel/setup failure, external edits and incomplete provider results retain evidence and recoverable states. Prove actual iteration in all Electron targets and corresponding Swift flows; a proposed screen does not complete the core behavior.

### E1E-04: finish Keep, checked Undo, source history and Restore

- [ ] Complete
- Owner: Rust source/history/storage owners and Electron/Swift review/history surfaces.
- Depends on: E1E-03.
- Work: retain immutable before/after revisions, verified current/external revisions and human decision records. Implement Keep, exact checked inverse for Undo, history browsing and checked Restore through the same reserved writer. Expose clear pending review/recovery states.
- Verify: iteration→Keep, iteration→Undo and Restore; diverged disk, identity replacement, missing objects, repeated/lost decision replies and restart never overwrite unknown work. A captured external/current revision is not labeled human-approved.

### E1E-05: settle interrupted source operations and preserve future contract seams

- [ ] Complete
- Owner: Rust source journals/outcome recovery, domain references and desktop/FFI mappings.
- Depends on: E1E-02, E1E-03, E1E-04, E1B-09.
- Work: expose source/capture/message versions, known/unknown operation outcomes and capability states explicitly. Observe and settle interrupted writes before later mutations without rerunning the command. Model actual absence of a local project/provider run in future-facing contracts without placeholder paths, dummy runs or Phase 2 storage implementations.
- Verify: crash before/after each write/settlement boundary, partial multi-file apply, cleanup interruption, lost IPC reply and missing/changed source preserve journal evidence. Both adapters display recovery blockers and refuse new unsafe mutations; no result is inferred from timing.

### E1E-06: prove the complete local source workflow across both adapters

- [ ] Complete
- Owner: shared-core source acceptance fixtures and installed Electron/Swift workflow evidence.
- Depends on: E1E-01, E1E-02, E1E-03, E1E-04, E1E-05.
- Work: run connected real-provider proposal and direct-iteration journeys, including acceptance/rejection/revision, partial apply, stale refusal, external edits, Keep/Undo/history/Restore and application crash/recovery. Record ledger completion only for proven behavior.
- Verify: every Electron target passes; regenerate changed UniFFI bindings, build Swift and demonstrate affected existing/new native flows. New Windows/Linux support does not invalidate macOS identities, saved drafts/proposals/history or provider permissions.

**1E exit:** the complete local source lifecycle has passing end-to-end evidence on Windows/Linux/Electron macOS and the affected Swift flows. These tasks explicitly finish incomplete core work needed by Phase 2 rather than assuming it exists.

## 1F: package, preserve state and accept Phase 1

### E1F-01: deliver verifiable installed packages

- [ ] Complete
- Owner: Electron/Rust package scripts, manifests and distribution signing/integrity.
- Depends on: 1C, 1D and 1E exits; E1A-04.
- Work: build Windows installer, Linux `.deb` and AppImage where sandbox proof passes, and a distinguishable macOS Electron `.app`/selected distribution package. Bundle matching backend/resources/notices; sign Windows/nested binaries, sign/notarize Electron macOS and document Linux integrity verification. Keep Swift packaging/signing independent.
- Verify: standard-user install/launch needs no Rust/Node/Swift development toolchain. Package hashes/resources/architecture, security isolation and backend cleanup pass. Internal unsigned/ad-hoc pilots are labeled; production signatures/integrity remain a release gate. Never ship `--no-sandbox`.

### E1F-02: prove retained state, upgrades and shell coexistence

- [ ] Complete
- Owner: Rust schema/backup/recovery and ownership, installer lifecycle and Electron state paths.
- Depends on: E1F-01, E1B-04, E1A-03.
- Work: separate caches/core state and test install/upgrade/uninstall retention, explicit data-directory use, supported transactional backed-up upgrades and newer-schema refusal. Preserve existing Swift state/upgrade behavior and the selected Electron macOS default/reuse policy; start new Windows/Linux installations with independent identities/catalogs.
- Verify: interrupted migration/upgrade, application rollback, another process owning the store and unexpected termination preserve recoverable data. Exercise Swift/Electron macOS together on independent roots, plus explicit same-root refusal. No implicit cross-machine import, state reset or Swift migration occurs.

### E1F-03: accept actual desktop layout, accessibility and OS integration

- [ ] Complete
- Owner: installed Electron UI/OS acceptance and affected Swift native regression evidence.
- Depends on: E1F-01, E1F-02.
- Work: inspect complete production windows at small/large sizes, long names/paths, large content, light/dark, reduced motion, keyboard/IME, resize, selection and multiwindow states. Exercise Windows 100/150/200% scaling, Linux Wayland/X11 and macOS Retina/menus/window conventions, dialogs, clipboard and associations.
- Verify: Windows accessibility, Linux screen-reader behavior and macOS VoiceOver with visible accessible help. No clipping/truncation fix breaks neighboring controls, source width, focus, drafts or reading positions. Record unverified states explicitly and resolve regressions before acceptance.

### E1F-04: accept performance, resource bounds and runtime maintenance

- [ ] Complete
- Owner: measured workloads, bounded backend/renderer behavior and runtime/dependency release process.
- Depends on: E1F-01, E1F-03, E1A-03.
- Work: measure cold/warm startup, idle/active memory, large document/tree/transcript responsiveness, streaming/event saturation, cancellation and recovery against reviewed budgets. Verify package isolation and controlled local resources; establish reviewed Electron/Chromium/dependency patch compatibility checks.
- Verify: actual packages meet the declared workload/budgets without unbounded queues, dropped committed results, broken transcript selection or a weakened sandbox. Changes to shared Rust still pass relevant Swift/core checks.

### E1F-05: close the local parity ledger and foundation gate

- [ ] Complete
- Owner: specification acceptance/evidence ledger and shared release compatibility record.
- Depends on: E1F-01, E1F-02, E1F-03, E1F-04, E1E-06.
- Work: reconcile the local ledger and all ten Phase 1 foundation criteria in the plan. Record remaining product work separately and any explicitly agreed scope changes. Establish tested adapter/core/schema/build combinations and link the ongoing V1 protocol/protected-state/full-matrix evidence.
- Verify: usable local foundation packages exist on all three targets, Swift remains operational with preserved state, startup/view rendering creates no peer listener/session, and no incomplete requirement is marked complete. This local gate combines with E2F-02 for V1 release acceptance.

**1F / local foundation exit:** E1F-05 passes the plan's local gates. A human-only build, macOS cross-build, browser preview or incomplete Linux/macOS package does not satisfy local acceptance. Complete V1 acceptance also requires E2F-02 and the full LAN matrix.

## 2A: prove portable trust and peer contracts

SPEC-002 P0 maps here; retain its requirement/scenario IDs, protocol bounds and latency budgets. These are V1 communication tasks across the full matrix from their first proof. Begin after their specific 1B/1C contracts stabilize with authorization, alongside remaining local work; E1F-05 and E2F-02 converge at the V1 release gate.

### E2A-01: reconcile and specify the portable peer protocol

- [ ] Complete
- Owner: SPEC-002 protocol/design/ADR/manifests and `peer-spec-core` collaboration codec/golden fixtures.
- Depends on: E1A-02, E1B-01, E1B-09, E1C-03; bounded proof authorization.
- Work: specify a single core-owned peer runtime for every platform and exact wire kinds/fields/hashes/errors, canonical versions, capability negotiation, operation receipts, publication scopes, replica checkpoints and authority generations. Keep desktop IPC separate. Define typed desktop/UniFFI access without shell-owned sockets/codecs/session rules. Produce deterministic host/replica golden and malformed-input vectors with injectable loss/fragmentation.
- Verify: existing scenarios survive platform reconciliation, including private publication and ended-session receipt recovery. Review draft codec contracts; final freeze also requires E2A-02/E2A-03 proof results. No custom crypto or source behavior change is inferred from a codec fixture.

### E2A-02: prove TLS, admission and bounded traffic across clients

- [ ] Complete
- Owner: `peer-spec-core` collaboration transport/admission and thin desktop/UniFFI proof adapters.
- Depends on: E2A-01, approved networking dependencies and usable installed proof packages.
- Work: prove the same core TLS 1.3/mTLS, pin/invitation/device binding, roles/revocation and separately bounded control/events, object transfer and ephemeral presence across every pair in the E2D-02 matrix, with both host directions. Include Swift macOS↔Swift macOS, each macOS shell↔Windows, Electron macOS pairings and Windows↔Windows in the initial proof set.
- Verify: actual installed client connections on independent machines for all matrix pairs; wrong pin, expiry, foreign/retried admission, pre-admission disclosure, malformed/oversize traffic, incompatible capability, IPv4/IPv6, loss and bulk/slow-peer interference. No platform pairing requires a relay or separate peer implementation. Keep inactive/startup fixtures free of listeners/discovery.

### E2A-03: prove protected keys and independent authority fencing

- [ ] Complete
- Owner: Rust security lifecycle and focused Windows/Linux/macOS protected-state interfaces.
- Depends on: E2A-01 and approved platform-store dependencies.
- Work: prove protected device keys plus authority-restore continuity through OS-specific stores, independent of the app database. Exercise ordered intent/SQLite/finalization on database-only restore, revocation/Stop, interrupted security transitions, locked/missing store and reinstall; define whole-profile/OS restore limits. Cover Electron sidecar and Swift access on macOS.
- Verify: failed/unavailable/rolled-back continuity denies old-authority resume or explicitly retires it; no plaintext/keyring fallback or encryption-only fence. SCN-145/146 retain their failure guarantees. Keep secrets out of UI/logs/captures/backups; review final protocol/store decisions with E2A-02 before the 2A exit.

**2A exit:** portable wire/trust/storage contracts are frozen with real proofs, reviewed dependencies and preserved SPEC-002 behavior. Proof failure blocks admission; fixture success is not an installed product collaboration claim.

## 2B: enable, share, join and discuss

SPEC-002 P1/P2 map here. Phase 1 membership/discovery placeholders are not prerequisites; implement real collaboration records only now.

### E2B-01: implement the optional capability lifecycle

- [ ] Complete
- Owner: Rust collaboration settings/lifecycle/storage and Electron/Swift capability controls.
- Depends on: 1B exit, E1C-05 and 2A exit.
- Work: persist off-by-default capability and generation independent of provider settings. Enable makes Share/Join available only; Disable fences admission/callbacks, ends hosting/leaves guests and cancels discovery/streams/retries/Follow/receipt recovery while retaining private work, copies and source recovery.
- Verify: missing provider, persistence failure, concurrent instances, disable during each state, late callbacks and restart/re-enable never auto-start sessions or falsely cancel an admitted source write. Actual settings/help controls work in both shells.

### E2B-02: implement secure share/join and verified guest replicas

- [ ] Complete
- Owner: Rust session/admission/replica/transfer/source owners and Electron/Swift session surfaces.
- Depends on: E2B-01, E2A-02, E2A-03.
- Work: explicit Share with disclosure/fresh-baseline review, manual invitations and host approval/roles, then optional untrusted discovery. Gate sharing on settled private source operations/Keep/Undo/recovery. Transfer bounded authorized objects and activate only a complete verified snapshot; guests need no project folder or provider.
- Verify: installed share/join/verified-copy journeys for every E2D-02 matrix pair with either machine hosting, including macOS↔macOS and macOS↔Windows immediately. No pre-admission disclosure, incomplete replica activation, automatic listener/reconnect after restart or fallback host election. Show contextual firewall/interface help without changing settings implicitly.

### E2B-03: implement durable shared discussions and private conversations

- [ ] Complete
- Owner: Rust shared conversation/event/receipt/replica state and Electron/Swift discussion presentations.
- Depends on: E2B-02, E1D-01, E1D-02.
- Work: host-order global/inline comments/corrections/resolution, pending local comments and replay-safe receipts; preserve private drafts and owner-only private conversations. Keep privacy separate from placement and activity/mentions/read state local; shared identities do not need fake project paths or provider runs.
- Verify: reconnect/catch-up, duplicates, revoked roles, private metadata/object exclusion, all-window identity and offline verified reading/drafts. Peer messages never start agents. Shared source citations bind revision/byte evidence without disclosing host absolute paths.

**2B exit:** every matrix pairing directly shares verified source and exchanges durable comments over LAN, including macOS↔macOS, macOS↔Windows and Windows↔Windows. Human discussion works without agents or guest project folders; disabled/restarted apps stay idle. All peer behavior uses the same Rust core.

## 2C: personal agents, reviewed publication and host source review

SPEC-002 P3 maps here; preserve personal agents, private/public boundaries and the 1E source owner.

### E2C-01: connect personal agents to shared-only context and reviewed results

- [ ] Complete
- Owner: Rust agent capture/provenance/publication and Electron/Swift local agent/result controls.
- Depends on: 2B exit, E1D-04, E1E-05.
- Work: let each participant explicitly run their own agent against permitted verified evidence. Preview answers/proposals and audience before publication; capture eligible shared human messages once, preserve private continuation/transcripts and distinguish submitter/provider provenance/acceptor.
- Verify: role changes, stale source/message versions, unavailable local provider, private context leakage and publication retry. No host command can launch/steer a guest provider; receiving shared results never invokes local agents.

### E2C-02: implement reviewed private-conversation publication

- [ ] Complete
- Owner: Rust publication import/receipt/conversation state and both shells' Make public workflow.
- Depends on: E2B-03, E2C-01.
- Work: preview/freeze the full posted private conversation, required evidence and current/future-member audience. Exclude drafts/credentials/provider internals; preserve editable unsent drafts and stage later results outside frozen history. Bind the same presentation to the shared identity after commitment; no mixed/private continuation toggle afterward.
- Verify: changed preview, role/proposal grants, bounded atomic import, retry/lost reply, owner exclusivity and pending/unknown publication states. Never promise recall of downloaded content or continued privacy after an unknown committed outcome; preserve SCN-139–143/150/151.

### E2C-03: integrate host-only acceptance, iteration and Keep/Undo

- [ ] Complete
- Owner: shared review/source publication, existing Rust writer/journals and Electron/Swift host/guest controls.
- Depends on: E2C-01, E2C-02, E1E-06.
- Work: host locally reviews/accepts current proposals and runs explicit global iterations/Keep/Undo through the existing source owner. Commit ordered publication obligations with settled source evidence; guests receive complete verified revisions and cannot accept/restore canonical source.
- Verify: changed role/epoch/source, private source reservation, duplicate acceptance, disk failure and crash-before/after-write publish one settled outcome. A guest disconnect/reconnect never authorizes a writer or promotes a guest; shared copies activate only verified complete revisions.

### E2C-04: implement lost-outcome and ended-session receipt recovery

- [ ] Complete
- Owner: Rust operation receipts/security grants/session recovery and Electron/Swift recovery surfaces.
- Depends on: E2C-02, E2C-03, E2A-03.
- Work: reconcile original operation identities after lost replies without replaying consequential actions. For explicitly ended sessions, require fresh user-started, host-approved receipt-only recovery with scoped ephemeral grants; retain unknown outcomes when evidence/proof is unavailable.
- Verify: recovery credentials cannot read content/history, mutate source/membership or invoke agents; they expire/disappear on restart/disable. Stop/revocation/security-fence interruption retain original evidence and never silently reopen the session; cover SCN-147/148.

**2C exit:** either participant can run their personal agent and publish reviewed content; only the current host person applies/iterates canonical source. Privacy, provenance, journal settlement and unknown outcomes pass on all adapters.

## 2D: presence and the complete two-person pilot

### E2D-01: implement same-revision presence and explicit Follow

- [ ] Complete
- Owner: Rust ephemeral presence and Electron/Swift source-location presentation.
- Depends on: 2C exit, E1C-03, E1D-02.
- Work: named cursors/locations bound to the same verified revision, bounded latest-value updates, expiry and explicit Follow. Map source evidence separately in WebKit/Chromium at different wrapping/zoom; end Follow on disconnect/disable/navigation as defined by the retained scenarios.
- Verify: stale generations/revisions, bulk transfer, layout/zoom differences, privacy and timeout/reconnect cannot misplace a cursor or move a reader unexpectedly. Presence is never durable replay and cannot start an agent or source action.

### E2D-02: accept every two-person client pairing

- [ ] Complete
- Owner: installed-app interoperability matrix and end-to-end collaboration evidence.
- Depends on: E2D-01, E2C-04.
- Work: extend the full matrix already exercised by E2A-02/E2B-02 into complete installed journeys on independent machines. Run share/join→comments→personal agent→reviewed proposal→host accept→verified revision→iteration/Keep/Undo→Follow→disconnect/reconnect→disable/restart with either side hosting. macOS paths are part of V1 throughout.
- Verify: every pair preserves drafts, source anchors, privacy and authoritative outcomes; host unavailable remains a retained-copy state. Actual Swift macOS workflows remain functional with the same Rust protocol/core. A two-person pilot is not the five-person release.

| Pair | Required host coverage |
|---|---|
| Electron Windows ↔ Electron Windows | Each of two independent Windows machines hosts; no other-OS relay |
| Electron Windows ↔ Electron Linux | Both directions |
| Electron Windows ↔ Electron macOS | Both directions |
| Electron Windows ↔ Swift macOS | Both directions |
| Electron Linux ↔ Electron Linux | Each of two independent Linux machines hosts |
| Electron Linux ↔ Electron macOS | Both directions |
| Electron Linux ↔ Swift macOS | Both directions |
| Electron macOS ↔ Electron macOS | Each of two independent Macs hosts |
| Electron macOS ↔ Swift macOS | Both directions on independent Macs |
| Swift macOS ↔ Swift macOS | Each of two independent Macs hosts; preserve existing collaboration scenarios |

**2D exit:** all same-client and cross-client pairings pass the complete two-person V1 workflow in both host directions. This gate completes feature journeys over the already required/proven matrix; same-backend detached windows do not count as LAN evidence.

## 2E: shared history and checked guest copies

### E2E-01: implement shared history and host-only Restore

- [ ] Complete
- Owner: Rust shared revision/history/object authorization and Electron/Swift history surfaces.
- Depends on: 2D exit, E1E-04.
- Work: browse authorized historical revisions and decision/provenance records; expose host-only checked Restore through the current source reservation/journal and publish the resulting verified revision. Keep private pre-session history out of export unless explicitly disclosed under the reviewed contract.
- Verify: stale host state, missing/unauthorized objects, partial transfer, role change, lost reply and disk divergence preserve current source and history. Guests can read retained verified revisions, not restore canonical files.

### E2E-02: implement opt-in checked project materialization

- [ ] Complete
- Owner: Rust guest materialization/file owners and Electron/Swift destination/recovery controls.
- Depends on: E2E-01, E1B-03.
- Work: explicitly copy verified app files to a chosen guest project destination with path/identity validation and recorded materialization base. Keep app replica progress independent of an externally diverged project; copying never becomes two-way upload.
- Verify: existing files, changed base, cross-platform name/case collisions, interrupted copy, binary assets and restart cannot overwrite uncaptured local work. Retained app copies stay readable offline without successor authority or offline shared edits.

**2E exit:** shared history/host Restore and safe optional guest project copies pass across supported filesystems/shells, preserving offline verified reading and private drafts.

## 2F: accept the five-person collaboration release

### E2F-01: validate failure, privacy and performance bounds

- [ ] Complete
- Owner: Rust protocol/security/recovery fault fixtures and real installed-network measurements.
- Depends on: 2E exit.
- Work: execute retained SPEC-002 negative/failure cases and latency budgets with one host/four guests, bulk transfers, slow/malicious peers, unauthorized object references, packet loss, sleep/wake, IPv4/IPv6/multiple interfaces and discovery-disabled/firewall environments.
- Verify: control/event/presence isolation, contiguous verified checkpoints, bounded queues, role/revocation/privacy enforcement and database/security-store restore recovery. No networking wait occurs inside a database transaction and a slow guest cannot stall the host/other guests. Preserve private logs/secrets and Swift behavior.

### E2F-02: accept all host types and mixed/same-platform guests

- [ ] Complete
- Owner: release matrix, package compatibility and complete evidence/behavior ledger.
- Depends on: E2F-01, E2D-02, E1F-05.
- Work: run five-person sessions with Electron Windows, Electron Linux, Electron macOS and Swift macOS each hosting. For every host type, include one guest of each of those four client types, exercising same-platform participants as well as mixed guests. Verify package upgrade/compatibility refusals, retained state and OS help/permissions.
- Verify: local foundation and full comments/proposals/revisions/history/presence workflow, disable/Stop/restart, private publication and receipt recovery pass against the immediate V1 requirements. Record compatible core/schema/peer versions and all remaining limitations; require signing/integrity and accessibility gates for release. macOS↔macOS/macOS↔Windows/Windows↔Windows and preserved Swift macOS operation are mandatory V1 evidence.

**2F / V1 release exit:** both local foundation and full same-/cross-client LAN workflows pass, including the plan's one-host/four-guest scope with each client type hosting. macOS↔macOS, macOS↔Windows, Windows↔Windows and maintained Swift macOS behavior are explicit V1 release gates.

## 3: optional additional desktop targets

These are scoped follow-on tasks requiring a target-specific support decision. Existing Windows/Linux/Electron macOS support is delivered in Phase 1; Phase 3 does not block Phase 4.

### E3-01: qualify additional Linux distributions and desktops

- [ ] Complete
- Owner: reviewed Linux support/package matrix and affected OS adapters.
- Depends on: Phase 1/2 release contracts and explicit selected-target authorization.
- Work: add each distribution/desktop, including any selected KDE/keyring variant, only with actual package/sandbox, file identity, provider, dialogs/clipboard, accessibility and protected-store evidence. Share the existing Electron UI/core/protocol; specify any unsupported capabilities.
- Verify: full relevant local/LAN journeys on the added target, including protected-store denial and filesystem safety. No success is inferred from Ubuntu or another desktop; existing targets and Swift remain verified after shared changes.

### E3-02: qualify additional architectures and package formats

- [ ] Complete
- Owner: architecture/package build matrix, binary manifests and compatibility evidence.
- Depends on: Phase 1/2 contracts, E1A-04 and explicit selected-target authorization.
- Work: review Windows/Linux ARM64, Intel macOS or additional formats when requested. Prove a compatible Rust/Electron/provider/installer/signing combination and maintain generated contracts plus resource/architecture checks.
- Verify: install/upgrade, real filesystem/process/provider, accessibility and LAN interoperability on actual target hardware. Unsupported combinations are visible; new adapters/builds do not change current macOS state, policy or Swift packaging.

## 4: offline contributions and external review

Retain SPEC-003 REQ-027, SCN-059–065/074–076 and the deferred REQ-030 bridge boundary. These tasks are a future phase breakdown; E4-01 must resolve the detailed implementation contracts before E4-02–04 begin. They add no cloud, relay, mesh or automatic merge/write authority.

### E4-01: review the offline and external-review implementation contracts

- [ ] Complete
- Owner: reconciled SPEC-003 requirements/design/tasks, Rust ancestry/reconciliation/storage and bridge contracts.
- Depends on: Phase 2 exit, E1A-02; Phase 3 is optional.
- Work: specify private R/L/H revision ownership, manifests/binary assets, source/path/case conflicts, candidate publication and migration/recovery. Define the separately enabled capture-scoped bridge with exact lifecycle/authorization/errors. Preserve host-only canonical acceptance and personal-agent privacy.
- Verify: design review resolves schema/adapter/UI changes and maps retained scenarios to concrete cases for every supported shell. Windows stack selection is already resolved by Phase 1, not a new WinUI gate; new dependencies still require approval.

### E4-02: implement private offline branches and human conflict review

- [ ] Complete
- Owner: Rust branch/revision/reconciliation owners and Electron/Swift offline review surfaces.
- Depends on: E4-01.
- Work: start private L from complete verified R, retain exact ordered revisions/ancestry through restart, obtain current verified H and present compatible changes or structured text/delete/rename/binary/path-case conflicts. Preserve private chats and uncaptured project work.
- Verify: missing R/H/artifacts, host offline, changed local head, clock differences, crash/restart and every retained conflict type preserve evidence and block unresolved publication. Time never chooses a winner; no successor host or shared write is created.

### E4-03: implement checked contribution publication and integration receipts

- [ ] Complete
- Owner: Rust candidate/publication/receipt and existing shared proposal/source owners.
- Depends on: E4-02, E2C-03, E2C-04.
- Work: freeze the exact human-reviewed candidate against current H and selected L, recheck membership/role/path/artifact/source constraints, then publish an ordinary proposal requiring fresh host acceptance. Acknowledge only the submitted revision, retaining newer private L2 and separate project-copy checks.
- Verify: stale H/L, revoked/downgraded role, unavailable host, binary/collision decisions and lost receipt never overwrite local/shared source or broaden authority. Agent results remain staged review content, separate from inherited explicit host global iterations.

### E4-04: implement the separately enabled external review bridge

- [ ] Complete
- Owner: Rust capture-scoped loopback/authorization/staging and Electron/Swift review controls.
- Depends on: E4-01, E4-03; explicit bridge implementation/dependency authorization.
- Work: expose bounded frozen-capture reads/private result staging only after Enable connection; bind `127.0.0.1` at the first free port in 4173–4175 without replacement or silent alternate ports. Use a boot/participant/capture/kind-bound 256-bit token with one-hour expiry, store only its hash, and invalidate on restart/disable/expiry/role/session revocation.
- Verify: all ports occupied, wrong/expired token, cross-spec reads, replay/lost reply, oversized results and publication after changed permissions/capture/source. No source apply/accept/resolve/membership/arbitrary-path/peer-proxy endpoint, LAN mounting or reuse of the desktop dispatcher. Tokens/descriptors stay outside source/logs/backups/shared history; staged results require review and ordinary acceptance.

## Coverage of the source plan

| Plan feature or completion gate | Primary tasks |
|---|---|
| Immediate V1 local/LAN requirements, full parity and scope reconciliation | E1A-01, E1A-02, E1F-05, E2F-02 |
| Windows/Linux/Electron macOS packages and independent shell builds | E1A-03–05, E1B-02, E1F-01 |
| Focused core platform interfaces and preserved Swift/macOS behavior | E1A-08, E1B-01–07, E1E-06, E1F-02; per-change execution rule |
| Identity, source bytes, checked writes, settings, cleanup and owned processes | E1A-06–09, E1B-03–06, E1E-02–06 |
| Catalog and repository workflows | E1C-01, E1C-02 |
| Reader, shared assets, source references and external applications | E1C-03, E1C-04 |
| Global/inline/detached conversations, drafts, layout and reading continuity | E1D-01–03, E1B-09, E1F-03 |
| Personal agents, composer/skills, questions, steering and notifications | E1B-05, E1D-04, E1D-05 |
| Prompt/refinement/diagram repair and approval preferences | E1D-04, E1D-06, E1E-02 |
| Proposals, direct iterations, Keep/Undo, history/Restore and recovery | E1E-01–06 |
| IPC isolation, snapshots, event resync, outcomes and one data-root owner | E1A-05, E1A-10, E1B-04, E1B-08–10 |
| State upgrades, installed security/accessibility and measured performance | E1F-01–04 |
| V1 macOS↔macOS/macOS↔Windows/Windows↔Windows and every client pair | E2A-02, E2B-02, E2D-02, E2F-02 |
| One reusable core-owned communication runtime and thin shell adapters | E1B-01, E2A-01, E2A-02, E2B-01–03 |
| Trust/protected state, private publication and receipt recovery | E2A-01–03, E2C-01, E2C-02, E2C-04 |
| Host authority, verified replicas, presence, history and checked copies | E2B-02, E2C-03, E2D-01, E2E-01, E2E-02 |
| Full five-person failure/privacy/performance release | E2F-01, E2F-02 |
| Additional Linux/architecture/package targets | E3-01, E3-02 |
| Offline R/L/H contributions and restricted external review | E4-01–04 |

Validation of this checklist is document consistency, task/dependency coverage and link checking only. Product, filesystem, provider, LAN, security and GUI acceptance remain open until the corresponding tasks execute and record real evidence.
