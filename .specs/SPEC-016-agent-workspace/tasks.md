# Implementation Tasks — SPEC-016 Agent workspace

## Status

**T1–T15 implemented and merged to main (2026-10-13 to 2026-10-15); condensed 2026-10-16.** The original task bodies
(file-by-file steps, per-task command transcripts, design sketches) and the stale gating rule were removed: the code,
its tests and `git log --grep "SPEC-016"` are the record. What ran and what did not (provider probes, macOS items):
[evidence/README.md](evidence/README.md). Inputs: [requirements](requirements.md), [design](design.md),
[ADR-001](adrs/001-agent-workspace-replaces-structured-edits.md).

## Scope trim (2026-10-14, user: "do not implement bloat that won't have any value")

- **Claude Code commands setting kept, changed** (replaces REQ-105.4/D13/D19 where they differed): "Allow Claude Code
  to run commands" in Settings › Agent is **on by default** and offered on **every platform**. macOS: Bash runs in
  Claude Code's sandbox confined to the workspace and temporary folders. Windows: no sandbox exists, so Bash runs
  unconfined (the user accepts that it can change the real repository outside review); the switch's info popover and
  the containment matrix say so. With it off, Claude Code has the confined edit tools only and is told it cannot
  delete or rename. The setting applies from the next turn when continuity allows (D19) without a composer notice.
- **T12 without backwards compatibility**: guest edits over LAN gain the entry kinds; the wire format simply changed
  (no negotiated capability, no decoding by older peers, no drain-time refusal). No compatibility work for older
  builds or peers; the schema upgrade stays because it keeps the user's own data readable.
- **T15 trimmed**: no `gwt.yaml`; evidence is one `evidence/README.md`; the feature docs are updated.
- **One e2e scenario** (`review-added-deleted`) covers review of added/deleted files and Revert (T11 and T13).
- Dropped: the "Start new agent context" composer notice after the upgrade and a separate `revert-applied` scenario.

## Tasks and as-built notes

| Task | Delivered (differences from the design are in bold) |
|---|---|
| T1 Workspace module | `agent/workspace.rs`: record, reset, re-apply, the derivation walk beside the inventory walk in `files.rs`. |
| T2 One schema upgrade | Schema 28 at the time: entries with kinds on proposals, `agent_workspaces`, `closed_reason`, `EditingJobState::Superseded`, `ProposalOrigin::Revert`; old `replacements` evidence reads as `Modified`. |
| T3 Derivation and publication | Result schema is `{answer, proposal: {rationale} \| null}`; the core derives the proposal from the held workspace (`derive`, `review::publish_derived`) and decides the predecessor (`workspace::plan`); `MayContainRejected` is kept in `AgentRun.workspace_notes`; `text_edits.rs` removed. |
| T4/T5 Preview, installation, recovery per kind | `Exchange` gains `kind`, `parent_identity`, `stage_name`; order Deleted, Modified, Added (Revert reverses it); recovery classifies every crash point per kind (tables in `review/recovery_tests.rs`). **A `Deleted` file whose original slot is empty counts as "not changed"; a `Deleted`-only proposal killed after its move settles `Applied`.** |
| T6 Codex grant | **Policy version 3 is the only one that runs** (older contexts are refused with "Start a new agent context explicitly"). The workspace is the only non-temporary write entry (cwd and `runtimeWorkspaceRoots`). Repository instruction files go in the context entry `peerspec_repository_instructions`. Real probe passed on codex-cli 0.160.0. |
| T7 Claude Code grant | Contract 2: **form A** (`dontAsk` plus one `Edit(<workspace>/**)` allow rule, which covers Write) proven to confine on Windows; `--restricted` kept in every grant; per-turn `Grant` (read-only, edit tools, commands); minimum Claude Code 2.1.296; setting `[provider.claude] commands` (absent = on). |
| T8 Turn lifecycle | Admission reserves the record; `prepare_run` prepares the workspace before `capture::build`; decision marks (`note_decision`) from accept, recovery, conflict and reject; **posting no longer rejects a pending proposal (D11)**; revision jobs supersede waiting jobs (`supersedes_job_id`). |
| T9 Refinement and reconciliation | Capture records every entry kind of the refined proposal; `workspace::prepare_turn` resets the copy with them applied or refuses with the changed files; the refined proposal is always the predecessor. |
| T10 Revert | `review/revert.rs`: `proposal_revertibility` and `revert_proposal` compose applied operations per path, check targets and evidence, publish the inverse (`ProposalOrigin::Revert`) and accept it; host only, `NotAvailableHere` on a replica. |
| T11 Desktop review of kinds | Review entries (modified, added, deleted, rename pairs), whole-file steps in the reader bar, Full review per kind, `NewFileOffer`, excluded/discarded list with reasons, Storage row "Agent workspaces". |
| T12 Guest edits with kinds | `RemoteEdit` gains `kind`; the host validates per kind and returns `Stale` for the whole edit when a base differs or an `Added` path exists; documented in `docs/features/collaboration.md`. |
| T13 Desktop Revert and settings | `RevertButton` in Full review, the thread record and Activity changes; "Reverted" mark from `ProposalSummary.reverted_by`; the commands switch in Settings › Agent › Safety. **Known gap:** the revertibility read is not repeated when a file changes after the suggestion was applied; the core refuses with its reason. |
| T14 Steer now for every provider | Steer now admits a steering row whose message id is the follow-up row's id; the row reads Sending and is posted only on evidence (Codex `turn/steer` acknowledgement, Claude Code `started`); `steer_turn` is decided per session (`msg_lifecycle_v1`); the discussion's turn is `DISCUSSION_TURN` (D22, `ComposerState.turn_run_id`). The SPEC-010 drained-channel path was removed. Probes: [queued-messages-probe.md](evidence/queued-messages-probe.md). |
| T15 Documentation and evidence | `docs/features/agent-and-proposals.md`, `settings-and-storage.md`, `collaboration.md`; [evidence/README.md](evidence/README.md). |

## Order that was followed

T1 → T2 → {T3, T4, T6, T7}; T4 → T5; {T3, T5, T6, T7} → T8 → {T9, T10, T11}; T3, T4 → T12; T10, T11 → T13;
T7, T8 → T14; T1–T13 → T15.

## Validation commands (Windows host)

| Purpose | Command |
|---|---|
| Focused core tests (one filter per command) | `pwsh scripts/test-core.ps1 -p peer-spec-core <filter>` |
| Tauri host crate and bindings | `pwsh scripts/test-core.ps1 -p peer-spec-desktop <filter>`; regenerate with `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1` |
| Platform boundary | `python scripts/check-platform-boundary.py` |
| Interface (in `desktop/`) | `npm run typecheck`, `npm run lint`, `npx vitest run` |
| End-to-end on the real window | `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs review-added-deleted steer-now one-session review` |

## Written but only runnable on macOS

The atomic-exchange steps and their crash matrix (T4, T5), the Seatbelt proof (T6) and Claude Code's Bash confinement
(T7) are written and compiled where the toolchain allows and recorded as "written, not run"; the commands are in
[evidence/README.md](evidence/README.md).
