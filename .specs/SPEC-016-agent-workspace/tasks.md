# Implementation Tasks — SPEC-016 Agent workspace

## Status, scope and inputs

- Status: **T1–T15 implemented on branch `feature/SPEC-016-agent-workspace`, 2026-10-14**, with the amendments in
  "Scope trim" below; what ran and what did not (macOS items with their commands) is in
  [evidence/README.md](evidence/README.md). Task bodies below are the original worklist (fifth draft 2026-10-12,
  reviewed "ready with conditions"); each task's Status note records what was done. Inputs: [requirements](requirements.md),
  [design](design.md), [analysis](analysis.md), [ADR-001](adrs/001-agent-workspace-replaces-structured-edits.md).
- Sizes: S (under half a day), M (about a day), L (two to three days), XL (split before starting; the splits are
  given).
- Each task ends with its focused checks; UI tasks also capture the real window at 1200×800 in light and dark.

### Gating rule (one rule, used everywhere)

The work is done on a feature branch and **nothing merges to `codex/v1` until T1–T13 and T15 are in**: the schema
rebuild, the removal of the structured edit contract (which refinement and reconciliation use today), the new grants,
the review surfaces for the new entry kinds and Revert with its button (D1 presents auto-accept "with Revert") cannot
sit behind a runtime switch, so the branch is the switch. T14 may follow the merge.

### Gates

- **G1 Requirements review.** Closed 2026-10-12: the user approved the requirements including D20; Q2–Q4 take their
  proposed defaults. Design approval and per-task authorization are still open.
- **G2 Provider confinement proof.** T6 and T7 must show, with the real binaries on the host, that writes outside
  the workspace are refused (and, for the Windows elevated sandbox, that files it creates are readable and removable by
  the core under the owner-only DACL), before any contract version is fixed.
- **G3 Schema number.** The single upgrade (T2) takes the next version after SPEC-012's pending increment, if that
  lands first.

### Validation commands (Windows host)

| Purpose | Command |
|---|---|
| Focused core tests (one filter per command) | `pwsh scripts/test-core.ps1 -p peer-spec-core <filter>` |
| Tauri host crate and bindings | `pwsh scripts/test-core.ps1 -p peer-spec-desktop <filter>`; regenerate with `PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1` |
| Platform boundary | `python scripts/check-platform-boundary.py` |
| Interface (in `desktop/`) | `npm run typecheck`, `npm run lint`, `npx vitest run` |
| End-to-end on the real window | `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs <scenario>` |
| macOS (written here, run there) | `./scripts/test-core.sh -p peer-spec-core <filter>`, `CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh`, `./scripts/test-native-proposals.sh` |

## Scope trim (2026-10-14, user: "do not implement bloat that won't have any value")

- **Claude Code commands setting kept, changed** (user, 2026-10-14; replaces REQ-105.4/D13/D19 where they differ):
  "Allow Claude Code to run commands" in Settings › Agent is **on by default** and offered on **every platform**.
  macOS: Bash runs in Claude Code's sandbox confined to the workspace and temporary folders. Windows: no sandbox exists,
  so Bash runs unconfined (the user accepts that it can change the real repository outside review); the switch's info
  popover and the containment matrix say so. With it off, Claude Code has the confined edit tools only and is told it
  cannot delete or rename. The setting applies from the next turn when continuity allows; otherwise to new contexts
  (D19) without a composer notice.
- **T12 without backwards compatibility** (user, 2026-10-14: "Peer Spec must support LAN" and "you don't need to
  worry about backwards compatibility"): guest edits over LAN gain the entry kinds; the wire format simply changes
  (no negotiated capability, no decoding by older peers, no drain-time refusal). Generally, no new compatibility work
  for older builds or peers; the already-built schema 28 upgrade stays because it keeps the user's own data readable.
- **T15 trimmed**: no `gwt.yaml`; evidence is one `evidence/README.md` noting what ran and what did not (macOS items
  with their commands); the feature docs are still updated.
- **One e2e scenario** covers review of added/deleted files and Revert (T11 and T13 share it).

## Tasks

### T1 — Workspace module: record, reset, re-apply, derivation walk (L)

Owner: `agent/workspace.rs` (new) and `workspace_tests.rs`, `files.rs` (derivation walk beside the inventory walk),
`storage_maintenance.rs` (category, REFERENCE_QUERIES, budget), the `StorageCategory` type.

- DD-01 record (settled state, running turn, `carried`); DD-02 expected-files check with the size-and-identity fast
  path, reset with no-follow, link-count and rename-replace rules, the trash folder beside `specification/`,
  all-or-nothing re-apply of entries (shared with refinement), `carried` false on every non-`Collected` reset; a
  `Synced` continue requires the specification unchanged since base; base objects installed and referenced; DD-03
  derivation walk with excluded reasons.
- Maintenance never deletes a workspace with `running_run_id`, `Collected` or `NeedsSync`; test a deletion attempt
  during preparation.
- Tests: reset from empty; reset after external edits (changed, added, removed); `.peer-spec`/`.git` never copied; a
  workspace symlink or hard link refused and reported; discard of a stopped turn's edits with the pending entries kept
  (SCN-330); drift of a `Collected` workspace detected (SCN-324); re-apply with a moved target reported (SCN-331);
  `Unverifiable` recreation (SCN-319); crash before the record write; derivation of modified/added/deleted/rename;
  excluded non-text, oversized and skipped-folder entries (SCN-310); bounds (`ProposalTooLarge`); maintenance budget
  and retention.

Steps:
1. Make `review::SourceEntry` (`review/types.rs:216`) `pub(crate)`; add `agent/workspace.rs` with the A1 types
   (`WorkspaceRecord`, `SettledState`, `WorkspaceOwner`, `Entry`, `EntryKind`, `Excluded`, `ExcludedReason`, `Note`)
   and their serde shapes (A2, A7 JSON).
2. Add `files::derivation_walk` beside `inventory_with_cancellation` (`files.rs:333`) per A1 (report instead of
   skip; `link_count` check; resource limits kept).
3. Add the record load/store helpers over `agent_workspaces` (the table itself lands in T2; T1 tests create it from
   the T2 DDL constant).
4. Implement `prepare`: expected files (base, or base plus pending entries), fast path on size and identity, reset
   (copy via fresh file + `rename_replace`, workspace-only paths to `trash-<sync id>/`), all-or-nothing re-apply,
   `Recreated` for a missing or unverifiable root, base objects installed.
5. Implement `derive` (entries, excluded, `ProposalTooLarge` bounds) and `forget`/`remove_files`.
6. `storage_maintenance.rs`: `StorageCategory::AgentWorkspaces` (`:30-37`), size row in `inventory` (`:347`),
   `REFERENCE_QUERIES` entry (`:157`), Q3 budget for `Synced` records without `running_run_id`.
7. Tests in `agent/workspace_tests.rs` for each listed case.

Done when:
- `pwsh scripts/test-core.ps1 -p peer-spec-core workspace` passes, with tests named
  `reset_from_empty_copies_the_complete_inventory`, `reset_reports_changed_added_and_removed_files_as_discarded`,
  `peer_spec_and_git_folders_are_never_copied`, `workspace_links_and_hard_links_are_refused_and_reported`,
  `stopped_turn_edits_are_discarded_and_pending_entries_kept` (SCN-330), `collected_drift_is_detected` (SCN-324),
  `a_moved_target_blocks_every_reapply` (SCN-331), `a_missing_workspace_is_recreated` (SCN-319),
  `a_crash_before_the_record_write_leaves_the_previous_record`, `derivation_reports_each_kind_and_rename`,
  `derivation_excludes_non_text_oversized_and_skipped_folders` (SCN-310), `derivation_over_bounds_is_too_large`,
  `maintenance_keeps_running_collected_and_needs_sync_workspaces`.
- `python scripts/check-platform-boundary.py` passes (no `cfg` in `agent/workspace.rs`).

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core workspace`.

Status (T1), 2026-10-13: implemented. Ran on Windows: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib workspace`
(16 passed, every test named above plus `the_workspace_budget_keeps_the_newest_within_count_and_bytes`,
`forgetting_a_closed_context_removes_its_workspace_record_and_files`, `workspace_notes_keep_their_json_shape`),
`--lib files::` (8 passed) and `--lib storage_maintenance` (15 passed); the core library builds without warnings and
the FFI crate compiles. Not done in T1, for T2: the `SELECT base FROM agent_workspaces` entry in
`storage_maintenance::REFERENCE_QUERIES` (the table does not exist in stores before T2, so the sweep would fail);
`reserve`, `record_preparation`, `release`, `note_decision`, `record_derivation` belong to T3/T8. Not run: macOS
(`./scripts/test-core.sh -p peer-spec-core workspace`); `python scripts/check-platform-boundary.py` reports only the
pre-existing `test_support/fake_provider.rs` lines, none in the files T1 changed. The desktop bindings
(`StorageCategory::AgentWorkspaces`) are regenerated in T11.

### T2 — One schema upgrade and evidence shape (L) — gate G3

Owner: `storage.rs` (UPGRADES; upgrade before recovery), `review/persistence.rs` (proposals rebuild: origin `revert`,
`reverted_proposal_id`, actor; evidence reader for both shapes; digest domains incl. peer), `review/types.rs`
(`entries`, `kind`, `SourceApplication` kind), `digest.rs` (domains), `agent/persistence.rs` (`closed_reason`),
`continuity.rs`, `agent/scheduling/state.rs` (`Superseded` in every job-state list, including `UNSETTLED_STATES` and
the presentation states; jobs across the upgrade), `agent_workspaces` DDL including `carried`. (No `discussion_follow_ups` or `agent_steering` column: D20 as amended
2026-10-13.)

- DD-09. Old evidence reads as `Modified`; old group digests verify; every context closed with `PolicyUpgrade`;
  queued jobs kept; SCN-320.
- Tests: upgrade from a fixture store with local, peer and block-accepted proposals, queued and waiting jobs, waiting
  follow-ups and a crashed `Running` row; closed contexts show the notice; recovery after the upgrade interrupts the
  crashed row.

Steps:
1. Settle G3: read `UPGRADES` (`storage.rs:45-118`); take the next version.
2. `review/types.rs`: `Entry` evidence, `StoredEvidence` reader for `replacements` | `entries` (A2), the same for
   `SourceApplication` and `SourceOperation.remaining`; `ProposalOrigin::Revert` (A3).
3. `review.rs`: `encode_entries`, `group_digest` choosing the A2 domain by evidence shape and origin; keep the old
   encoders byte for byte.
4. `review/persistence.rs`: `upgrade_to_28` proposals rebuild (A3 SQL), `StoredOrigin` columns for `revert`.
5. `agent/workspace.rs`: `SCHEMA` for `agent_workspaces` (DD-01) and the top-level `upgrade_to_28` calling every step
   in A3 order; one `UPGRADES` entry with `rebuilds_tables: true`.
6. `agent/persistence.rs`: `closed_reason` column and the admission change at `agent.rs:1031-1040` (A3).
7. `agent/scheduling/types.rs` and `state.rs`: `EditingJobState::Superseded` and the settled lists (A3).
8. `agent/follow_ups.rs`, `agent/steering.rs`: the columns (A3), `WAITING_FOLLOW_UP` unchanged until T14 (the default
   keeps today's behaviour).
9. `storage/tests.rs`: `populated_schema_27` fixture and the upgrade tests; move the literal `27` (`:1746`).

Done when:
- `storage::tests::schema_27_upgrade_preserves_proposals_operations_and_receipts` (local, peer, block-accepted
  proposals; operations; receipts unchanged; `user_version` 28; older build sees `StoreGeneration::Newer`),
  `schema_27_upgrade_closes_every_agent_context` (SCN-320), `schema_27_upgrade_keeps_queued_and_waiting_jobs`,
  `schema_27_upgrade_keeps_waiting_follow_ups_as_after_turn`, `a_failed_schema_27_upgrade_leaves_the_store_unmodified`,
  and `recovery_after_the_upgrade_interrupts_a_crashed_running_row` pass.
- `review::persistence` tests read old evidence as `Modified` and verify old group digests unchanged.

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core storage::upgrade`; `pwsh scripts/test-core.ps1 -p peer-spec-core review::persistence`.

Depends on T1 (record type).

Status (T2), 2026-10-13: implemented; schema 28 (main and this branch were at 27). The review pipeline now
carries `Entry` lists (`Entry`/`EntryKind` moved from `agent::workspace` to `review::types`); new proposals record
`entries` under `proposal-entries-group`/`peer-proposal-entries-group`; retained rows keep `replacements` and their
digests (checked against digests recorded from the unchanged encoder). Until T4, review and application refuse
`Added`/`Deleted` entries and the acceptance digest keeps the replacements encoding. Old operation journals read in
both shapes and are written back as `entries`. Ran on Windows: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib --
storage:: review:: workspace storage_maintenance scheduling collaboration:: action_tests agent::usage continuity
conversations:: creation files::` (519 passed, every test named above, the `review::persistence` tests and
`a_closed_context_is_replaced_by_a_fresh_one_at_the_next_turn`; 2 failed that also fail without T2:
`three_files_are_verified_pending_and_never_automatic_with_review_attention` and
`the_replica_upgrade_adds_its_tables_and_keeps_existing_rows`, which reruns the non-repeatable step 27);
`--test agent_runs --test baseline_store` passed; the FFI crate compiles; `python scripts/check-platform-boundary.py`
passes. Not run: the desktop crate (its CEF build files were locked by a running desktop app); macOS
(`./scripts/test-core.sh -p peer-spec-core storage::`, `build-app.sh`). Not done: the notice data for the closed
context beyond the row's `closed_reason` (T11), desktop bindings (T11).

### T3 — Derivation, publication, predecessor, structured output (L)

Owner: `review.rs` (`publish_derived`; the "only Request edit publishes" guard kept), `review/presentation.rs` (rename
pairing, `ProposalFile.kind`, `MayContainRejected` note), `agent/output.rs` (schema without edits; receipt domain v2;
`excluded_files` on the run; Ask runs skip derivation), `agent/text_edits.rs` (keep `StagedFile`/`read_staged` for
creation; remove replacements), `agent/providers.rs` (`stages_files` removed), `agent/runner.rs` (derive after
completion), `agent/persistence.rs` (terminal save clears `running_run_id`, covering recovery and owner-loss paths),
the in-process `providers/fake.rs` and the `fake-codex` script language (write, delete, rename in the workspace).

- DD-03 steps 1–7; off-contract `edits` refused; predecessor rules (D17: same discussion, still pending, carried;
  decided-meanwhile → none, rejected-meanwhile → note); settled state after derivation: `Collected` only when the
  record's proposal is still pending, else `NeedsSync`; no duplicate when entries are unchanged; SCN-307, SCN-326.
- Tests: fake-provider turns producing each kind; predecessor set by the core in each case; predecessor rejected
  during the turn with nothing new published → `NeedsSync`; Ask turn that edited publishes nothing and the settled
  state survives its failure; no entries → no proposal; unchanged entries → no duplicate; receipt domain selection by
  policy version.

Steps:
1. `agent/output.rs`: schema `{answer, proposal: {rationale} | null, reconciliation_decision?}` (`schema()` at
   `:318-345`; `Suggestion` at `:275-282` loses `predecessor_id` and `edits`); `receipt_digest` (`:352`) selects
   `agent-result` or `agent-result-v2` by the run's policy version.
2. `review.rs`: `publish_derived(core, run_id, entries, rationale, predecessor)` replacing `prepare_publication`
   (`:378`) for agent runs; keep the Request edit guard (`:416-420`) and the same-discussion rule (`:858-865`).
3. `agent/output.rs` commit path (`:515`, `:610-682`): Ask runs skip; others call `workspace::derive`, decide the
   predecessor (DD-03 step 5), publish, `record_derivation`, attach `excluded_files` to the run snapshot.
4. `agent/persistence.rs::save` (`:657-689`): `workspace::release` when the run leaves the active set.
5. `review/presentation.rs` and `review/types.rs`: `ProposalFile.kind`, optional sources, rename pairing,
   `MayContainRejected`; `AgentRun` gains `excluded_files`, `discarded_files`, `workspace_notes` (A9).
6. Remove `TextReplacement`, `materialize` and `stages_files` (`agent/providers.rs:214`); move `StagedFile`,
   `read_staged` next to `review/creation`.
7. Fakes per A11 (in-process `write`/`delete`/`rename`; fake-codex `delete`, `rename` steps).

Done when:
- `review::derive` tests: `each_kind_is_published_from_workspace_bytes` (SCN-307), `predecessor_is_set_only_when_carried`,
  `a_predecessor_rejected_during_the_turn_is_not_named_and_leaves_a_note`,
  `nothing_published_after_a_rejected_predecessor_leaves_needs_sync`, `unchanged_entries_publish_no_duplicate`,
  `no_entries_publish_no_proposal`, `an_ask_turn_that_edited_publishes_nothing` (SCN-326).
- `output` tests: `edits_in_the_result_are_off_contract`, `receipt_domain_follows_the_policy_version`.
- Bindings test fails until T11 regenerates (expected; T11 owns the file).

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core review::derive`; `pwsh scripts/test-core.ps1 -p peer-spec-core output`.

Depends on T1, T2.

Status (T3), 2026-10-13: implemented. The result schema is `{answer, proposal: {rationale} | null}`; `edits` or
`predecessor_id` are refused as off-contract; receipts use `agent-result-v2` from policy 3. The output commit derives
from the workspace held by the run (`derive` checks `running_run_id`, not a base revision), the core decides the
predecessor (`workspace::plan`), `review::publish_derived` publishes Entries-shape proposals (Request edit guard and
same-discussion rule kept; `prepare_publication` remains only for `publish_run_proposal`), and `record_derivation`
settles the record. The reconciliation scope check now runs on derived entries. `MayContainRejected` is kept in
`AgentRun.workspace_notes` and shown as `ProposalPresentation.may_contain_rejected`; `TooLarge` derivations fail the
run with a message. `ProposalFile` has `kind`, optional sides and `renamed_from` (one-to-one digest pairing). The FFI
maps absent sides to empty strings until T11. `text_edits.rs` is gone (`StagedFile`/`read_staged` in
`review/creation/staged.rs`); `stages_files` stays because the creation and Request edit instruction texts still use it
(T6). T8 seams: nothing reserves or prepares the workspace at run start yet, so a Request edit turn without a held
workspace derives nothing; tests prepare it with `workspace::prepare_held_for_test`, and the in-process fake writes only
when the workspace exists. Ran on Windows: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent:: review::
conversations:: storage collaboration:: creation` (761 passed; failures fixed and rerun, except the two that also fail
without T3: `three_files_are_verified_pending_and_never_automatic_with_review_attention`,
`the_replica_upgrade_adds_its_tables_and_keeps_existing_rows`), `--test agent_runs` (5 passed, 6 ignored real-account
tests compile but still prompt for edits), the FFI crate compiles, `python scripts/check-platform-boundary.py` passes.
Not run: the desktop crate and bindings (T11), the e2e scenarios that drive Request edit (need T8's workspace),
macOS.

Fixes after the T1/T2 review, 2026-10-14: a copy that cannot be walked (over 20 levels or 10,000 entries, an
unlistable folder) or changed in place (a folder without owner write permission, a held file) is replaced whole and
noted `Recreated`; a target file that differs moves into the trash before the stage takes its free name
(`rename_no_replace`; read-only files on Windows); trash removal restores owner access first
(`platform::allow_owner_removal`, `files::remove_owned_tree`, also used by storage maintenance) and leftover trash
that still cannot be removed no longer fails preparation; base files below an excluded folder are not derived as
`Deleted`; re-apply blocks an entry whose path conflicts with a file or folder of the result; legacy replacements in
`SourceOperation.remaining` are read only without a `kind`. `agent_workspaces` (schema 28, unreleased, so its DDL
changed in place) gains `copy_files` (per-file digest and stamp: size, modification time, file index; only files
whose stamp changed are hashed at turn start and derivation) and `last_used_at` (set on every record write; orders
the Q3 budget). Discussion deletion, Start fresh and the replacement of a closed context at admission forget the
context's workspace record (`workspace::forget_conversation_context`, `forget`); maintenance removes a record whose
context is no longer its owner's current one and has no live run, with its folder. Ran on Windows: `pwsh
scripts/test-core.ps1 -p peer-spec-core --lib -- agent::workspace:: ...` (26 passed, the Unix permission test ignored
on Windows: written, runs on macOS), `python scripts/check-platform-boundary.py` passes. Not run: macOS.

### T4 — Preview and installation per kind (L)

Owner: `review/preview.rs`, `review/relocation.rs`, `review/blocks.rs`, `review/source_changes.rs` (steps),
`review/staging.rs`, `journal.rs` (payload kind on existing step kinds).

- DD-06 steps on both platforms using existing step kinds and `platform::rename_no_replace`; order Deleted →
  Modified → Added; folder intents; verification per kind; acceptance digest with kind and absence; case-only rename
  exemption at preview; rename-pair blocks.
- Tests: install/verify/settle per kind on the Windows path (run) and the macOS path (written); SCN-317 before
  admission; case-only rename on NTFS.

Steps:
1. `review/types.rs`: `Exchange` gains `kind`, optional `parent_identity` and `stage_name` with serde defaults (A4).
2. `review/preview.rs`: `prepare_checked` per kind, `target_inventory` skips `Added`, `acceptance_digest` over
   entries and `Added` absence (A2), `select` with whole-file and rename-pair blocks; `review/blocks.rs` adds
   `proposal-entry-block` ids.
3. `review/source_changes.rs`: `apply` builds exchanges per kind in Deleted → Modified → Added order; `admit`
   records `Reserved {}` for `Added`; `apply_prepared` adds folder intents (pattern `creation.rs:495-516`), the
   `Added` install and the `Deleted` move-aside on both `SOURCE_REPLACEMENT` arms; `finalize` records `Verified`
   per kind.
4. `review/staging.rs`: `cleanup` and `reclaim` accept stage-less `Deleted` exchanges.
5. `review/relocation.rs`: unchanged; called for `Modified` only.

Done when:
- `source_changes` tests: `added_files_are_installed_with_new_parent_folders`, `deleted_files_are_moved_aside_and_settled`,
  `deleted_before_added_allows_a_case_only_rename` (NTFS), `verification_judges_each_kind`; macOS twins written under
  the exchange arm and listed in `evidence/macos-not-run.md`.
- `preview` tests: `an_added_target_that_exists_is_a_conflict` (SCN-317, before admission),
  `a_changed_deleted_target_is_a_conflict_under_every_policy`, `half_a_rename_cannot_be_selected`,
  `acceptance_digest_covers_kind_and_absence`.
- `python scripts/check-platform-boundary.py` passes.

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core source_changes`; `pwsh scripts/test-core.ps1 -p peer-spec-core preview`;
`python scripts/check-platform-boundary.py`.

Depends on T2.

### T5 — Recovery classification per kind and crash matrix (M)

Owner: `review/source_changes.rs` (`replacement_attempted`, `replacement_state`, `original_entry`, `observe`,
`restore_original`), `review/recovery_tests.rs`.

- Per-kind expected end states (DD-06); recovery Revert per kind; SCN-317 after admission as a blocker.
- Crash injection at every step for both platforms (Windows run here, SCN-316; macOS written, SCN-321).

Steps:
1. `review/source_changes.rs`: `replacement_attempted` (`:618`), `replacement_state` (`:627`), `original_entry`
   (`:643`), `observe` (`:666`) and `verify_installed` (`:829`) take the exchange kind and apply the A4 end-state table.
2. `complete` (`:1458`) finishes `Added` installs and `Deleted` move-asides; `revert` (`:1581`) and
   `restore_original` (`:491`) move an installed `Added` file back to its stage slot and a `Deleted` original back.
3. `review/recovery_tests.rs`: crash tables for a mixed proposal (`Deleted`, `Modified`, `Added` with a new folder)
   beside `MOVE_ASIDE_CRASH_POINTS` (`:110`) and `EXCHANGE_CRASH_POINTS` (`:88`), using `crash_and_restart` (`:257`).

Done when:
- `recovery` tests `a_crash_at_every_journaled_step_of_each_kind_is_classified_after_restart`,
  `revert_after_a_crash_between_move_aside_and_settle_restores_a_deleted_file` (SCN-316),
  `a_target_created_after_admission_blocks_an_added_install` (SCN-317 after admission),
  `complete_finishes_added_and_deleted_files` pass on Windows.
- `evidence/recovery-crash-matrix.md` lists every crash point, its expected and observed classification on Windows,
  and the macOS rows as written, not run (SCN-321).

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core recovery`.

Depends on T4.

Status (T4/T5), 2026-10-14: implemented; the T2 interim refusal is gone (`Entry::modified_digests` remains only for
sending an edit to a host, T12, and refinement capture, T9). `Exchange` gains `kind` (absent in old journals: `Modified`),
optional `parent_identity` (`Added` under a missing folder: its `FolderCreated` row) and optional `stage_name` (none for
`Deleted`). Order Deleted → Modified → Added; Revert undoes in the opposite order so a case-only rename frees the old
name first. `preview::target_inventory` also refuses an existing `Added` target (case-only rename partner exempt), so
review, the pre-admission check and the post-staging check all cover SCN-317. Whole-file blocks use
`proposal-entry-block`; a rename pair shares one id. Differences from A4: a `Deleted` file whose original slot is empty is
"not changed" (our rename never ran) rather than Partial; a `Deleted`-only proposal killed after its move is complete and
settles `Applied` (SCN-316's blocker needs another file still to change; the test uses Deleted + Modified); a folder left
by an interrupted `FolderIntent` gets its `FolderCreated` row when Complete reaches it; an accepted deletion is announced
as `Resync`. Ran on Windows: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- review::source_changes
review::preview review::recovery_tests review::derive_tests review::blocks review::staging_tests recovery` (58 passed,
every test named in T4/T5 "Done when"; 1 failed outside this change:
`agent::scheduling::tests::scheduling_cancel_settled_request_refuses_active_review_recovery_and_parallel_work`), the FFI
crate compiles, `python scripts/check-platform-boundary.py` passes. Written, not run (macOS): the exchange-path rows of
`a_crash_at_every_journaled_step_of_each_kind_is_classified_after_restart` (`MIXED_EXCHANGE_CRASH_POINTS`) and the kind
tests on APFS: `./scripts/test-core.sh -p peer-spec-core review::recovery_tests review::source_changes review::preview`.
No separate crash-matrix evidence file (scope trim); the tables in `review/recovery_tests.rs` are the record.

### T6 — Codex grant, probe, boundary, instructions (L) — gate G2

Owner: `agent/providers/codex/policy.rs`, `codex/thread.rs` and `opening.rs` (cwd), `codex/boundary.rs`,
`agent/policy.rs` (version, matrix property "writes only to its workspace"), `continuity.rs` (v3 developer
instructions), `agent/probe.rs`, `agent/capture.rs`, `prompts.rs` and `agent/steering.rs` (DD-07 text, instruction
files, template variables resolving to the workspace, REQ-110.6).

- DD-08 Codex column; probe rewritten; instruction files appended unless Codex already loads them from the read grant
  (verified and recorded).
- Proof with the real Codex on this host (elevated sandbox): workspace write allowed; live specification, repository
  and data-directory writes refused; DACL readability (G2). SCN-308 recorded; macOS Seatbelt proof written as a native
  check and recorded as not run.

Steps:
1. `agent/policy.rs`: version 3, `ContainmentPolicy::Workspace`, `WorkspaceOnlyWrites` property (A6).
2. `agent/continuity.rs`: `WORKSPACE_INSTRUCTIONS` and its selection in `instructions` (`:48-53`).
3. `agent/providers/codex/policy.rs`: `filesystem_entries` and `run_overrides` with the workspace write entry;
   `boundary.rs` symbolic `/peer-workspace`; `thread.rs:199-201` and `opening.rs:92-99` cwd = workspace.
4. `agent/probe.rs`: fixtures, plan and `verify_writes` for policy 3 (A6).
5. `agent/capture.rs`: A7 Request edit and Ask texts for Codex (`ConfinedCommands`), instruction files appended;
   `agent/prompts.rs` and `agent/steering.rs`: `{{specification_path}}` resolves to the workspace (today
   `repository.working_directory`, `capture.rs:709-714`, `steering.rs:234-253`).
6. Check with the real Codex whether it already loads `AGENTS.md` from the read grant; record the answer and skip
   the duplicate if so.
7. Real proof on this host (elevated sandbox); write the macOS Seatbelt check and do not run it.

Done when:
- `codex::policy` tests show the exact v3 override string (pattern `policy.rs:744-750`) and the v2 string unchanged;
  `probe` tests cover the v3 plan.
- `cargo test -p peer-spec-core --lib -- --ignored real_windows_probe_passes_on_fixtures` (policy 3) passes on this
  host and SCN-308 is run once with the real Codex.
- `evidence/provider-confinement.md` Codex section filled (see `evidence/README.md`).

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core codex::policy`; `pwsh scripts/test-core.ps1 -p peer-spec-core probe`;
`evidence/provider-confinement.md`.

Depends on T1 (paths), T2 (contexts closed).

Status (T6), 2026-10-14: implemented without compatibility (user): policy version 3 is the only one that runs
(`ContainmentPolicy` is one struct with the denied reads; v1/v2, their instructions and tests are deleted; older
contexts are refused with "Start a new agent context explicitly"). `ScratchOnlyWrites` stays only so stored run records
decode. The workspace is the only non-temporary write entry; cwd and `runtimeWorkspaceRoots` use it; the boundary names
it `/peer-workspace`. The prompt template is frozen at admission (`PromptInput`) and rendered at capture build, where
`{{specification_path}}` becomes the workspace. Seam for T8: `workspace::held_working_directory` gives a run its
workspace only when the record's `running_run_id` is that run, so until T8 holds workspaces no app run has one and a
specification Request edit turn ends with "holds no agent workspace. Ask the agent again." Differences from the design:
repository instruction files go in a separate context entry `peerspec_repository_instructions` (root down to the
specification's parent; the specification folder's own files are already in the workspace copy) rather than appended
to the action; no `workspace.notes` sentence (T8); the desktop label for `WorkspaceOnlyWrites` comes with T11's
bindings; Codex `apply_patch` inside the workspace is not separately proven (the probe uses shell writes). Ran on
Windows: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- codex:: probe policy capture continuity repository
steering claude review_comments scheduling action_tests stop_tests persistence workspace` (301 passed), the two real
probes in `evidence/README.md` (passed, run one at a time), the FFI crate compiles (`--no-run`),
`python scripts/check-platform-boundary.py` passes. Written, not run (macOS): `./scripts/test-core.sh -p
peer-spec-core -- --ignored real_workspace_thread_writes_only_its_workspace`. SCN-308's full flow waits for T8.

### T7 — Claude Code grant and the commands setting (L) — gate G2

Owner: `agent/providers/claude/invocation.rs` (contract 2), `claude/stream.rs` (`verify_init` both forms; capability
list recorded), `claude/turn.rs` (boundary incl. the commands form), `claude/tests.rs` and the fake Claude Code,
`platform::command_sandbox()`, the setting in the core's agent preferences and its FFI/desktop exposure, the composer
notice (D19).

- DD-08 Claude column: edit tools confined (runtime proof decides `dontAsk`+allow or `acceptEdits`+deny; Windows path
  matching proven); commands setting with sandbox settings on macOS/Linux, hidden on Windows; toggle applies to new
  contexts; SCN-309.
- Proof with the real Claude Code on this host for the edit-tools form; SCN-322 written, run on macOS.

Steps:
1. Runtime proof first: run the installed `claude` with forms A and B (A6) in a disposable folder; record which keeps
   Edit/Write inside the workspace and refuses the repository and capture, including Windows path spellings (case,
   8.3 short names, a junction). Choose the form; delete the other.
2. `platform/mod.rs`: `command_sandbox()` (macOS `Some`, Windows `None`; Linux reports nothing until a Linux module
   exists).
3. `agent/providers/claude/invocation.rs`: `CONTRACT_VERSION = 2`, chosen form, commands form, cwd = workspace,
   `--add-dir` repository and capture.
4. `claude/stream.rs::verify_init`: per-form checks, capabilities kept; `claude/turn.rs::boundary` gains `commands`
   and `workspace`.
5. Preferences: `claude_code_commands` setting in the core's agent preferences, the form recorded at context start,
   FFI and desktop commands (A9); composer notice data (D19).
6. `tools/fake-claude/main.rs`: `edits` key (A11); `claude/tests.rs` per form.

Done when:
- `claude` tests: `contract_2_argv_for_edit_tools`, `contract_2_argv_for_commands`, `verify_init_refuses_bash_without_the_setting`,
  `the_commands_form_is_fixed_for_an_open_context`, `deletion_is_unavailable_without_commands` (SCN-309) pass.
- `evidence/provider-confinement.md` Claude Code section filled; SCN-322 written as a macOS check and listed in
  `evidence/macos-not-run.md`. If neither form confines on Windows, the fallback is recorded there and in the
  feature doc.

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core claude`; `evidence/provider-confinement.md`.

Depends on T1, T2. Fallback if neither form confines on Windows: Claude Code keeps read-only tools on Windows and
this file and the feature doc record it.

Status (T7), 2026-10-14: implemented without compatibility (contract 1 code and tests replaced). Runtime proof with
Claude Code 2.1.296 on Windows (`evidence/README.md` "T7"): forms A and B both confined Edit/Write (case, 8.3,
forward-slash and junction spellings refused); **form A** (`dontAsk` + one `Edit(<workspace>/**)` allow rule, which
also covers Write) is the only one implemented. `invocation::Grant` per turn: no workspace → read-only tools (project
discussions; until T8 every app run); workspace → `EditTools`; with the setting on → `Commands` with Bash.
`--restricted` is kept in every grant (2.1.296 keeps a command tool `--tools` names), so the user's settings, hooks
and MCP servers never apply and the D13 matrix rows are not needed; `--strict-mcp-config`, telemetry and
error-reporting opt-outs kept; never `--bare` or `--dangerously-skip-permissions`. Process cwd = the workspace
(`Capture::working_directory()`), `--add-dir` repository root and capture. Commands: macOS (`platform::command_sandbox()`
= Seatbelt) adds `sandbox` settings (required, sandboxed commands only, `denyWrite` repository and capture unless
the workspace lies inside them); Windows allows `Bash` outright, unconfined (proven: it wrote to the repository),
told so in the instructions (`EditingMeans::UnconfinedCommands`) and labelled `NotSandboxed` in the matrix; the
macOS rows are `Unverified` until SCN-322 runs. The setting is `[provider.claude] commands` (absent = on), core
`claude_code_commands()` → `ClaudeCodeCommands { enabled, sandboxed }` and `save_claude_code_commands(enabled)`, FFI
(additive) and Tauri host commands `claude_code_commands`/`save_claude_code_commands` (registered, granted). It
applies from the next turn: the grant is not in the boundary, and resuming a session with another tool set was
proven; no composer notice (D19 dropped). `verify_init` requires exactly the grant's tools; `Init.capabilities`
keeps the raw list. Minimum Claude Code version raised to 2.1.296. Tests (named differently from "Done when" where
the decision changed): `invocation::tests::contract_2_argv_for_edit_tools`, `contract_2_argv_for_commands`,
`stream::tests::verify_init_refuses_bash_without_the_setting`, `claude::tests::deletion_is_unavailable_without_commands`
(SCN-309; also the setting applying from the next turn on a resumed session, replacing
`the_commands_form_is_fixed_for_an_open_context`), the means texts in
`capture::prompt_tests::a_request_edit_turn_works_in_its_workspace`, the settings round trip in
`persistence::tests::the_claude_code_section_is_optional_and_kept_by_every_writer`. Ran on Windows: `pwsh
scripts/test-core.ps1 -p peer-spec-core --lib -- claude persistence::tests::the_claude_code_section
a_request_edit_turn_works_in_its_workspace` (two test expectations failed, were fixed and rerun; all pass), the real
`--ignored real_claude_commands_write_only_the_workspace` (passed, unconfined here), the FFI crate compiles
(`--no-run`), `python scripts/check-platform-boundary.py` passes. Not run: the desktop crate (its build script failed
in this environment; the running desktop app holds CEF files) and its bindings (`ClaudeCodeCommands` registered;
regenerated in T11/T13); the TypeScript wrapper and the Settings switch (T13); macOS
(`./scripts/test-core.sh -p peer-spec-core -- --ignored real_claude_commands_write_only_the_workspace`, SCN-322);
the full Claude Request edit flow, which waits for T8 to hold workspaces.

### T8 — Turn lifecycle: expected-files check, decision marks, posting, revision jobs (L)

Owner: `agent.rs` (`prepare_run` around `capture::build`; capture-publication transaction), `agent/capture.rs`
(manifest, notes), `review/source_changes.rs` (`finalize`, `settle` call `note_decision`), `review.rs` (reject,
already-satisfied, `record_conflict`, `settle_host_decision`), `conversations.rs` (remove implicit rejection, D11),
`agent/scheduling/dispatch.rs` (both head sites admit the revision job), `agent/scheduling/commands.rs` and `state.rs`
(revision job with `supersedes_job_id` at the head ordinal; `Superseded`), `agent/runner.rs`.

- DD-02 and DD-04; `running_run_id` set at admission (`freeze_prepared`); `note_decision` always sets `NeedsSync`
  (no running-turn branch); after block acceptance no predecessor and the remaining blocks stay reviewable (D21); the
  revision job ordered ahead of the waiting job at both dispatch sites; SCN-311, 312, 313, 323, 325, 330, 331, 332;
  recovery outcomes mark; closing contexts.
- Tests at the runner level with the fake provider for each scenario; dispatch tests for the revision job with and
  without a published proposal.

Steps:
1. `agent.rs`: `workspace::reserve` in the admission transaction (`:1061-1073`) and the dispatcher's reservation
   (A0.2); in `prepare_run` read the record and pending entries, call `workspace::prepare` before `capture::build`
   (`:1522-1523`), `record_preparation` in the capture-publication transaction (`:1525-1552`),
   `finish_preparation` after commit; the provider cwd becomes the workspace.
2. `agent/capture.rs`: `Manifest.workspace` (A7) filled from the preparation's notes.
3. `review/source_changes.rs` `finalize` (`:864`), `settle` (`:929`); `review.rs` reject (`:256-305`),
   already-satisfied (`:1109-1155`), `record_conflict` (`source_changes.rs:1739`), `settle_host_decision`
   (`:1337`): call `workspace::note_decision`.
4. `conversations.rs:1713-1721`: remove the implicit rejection; replace the comment with a pointer to DD-04.
5. `agent/scheduling/commands.rs` and `dispatch.rs`: admit a follow-up of a `WaitingForReview` job's discussion as
   a revision job (`supersedes_job_id`, the head ordinal); let it pass the loop site (`dispatch.rs:649-673`) and the
   head SQL (`dispatch.rs:772`); mark the waiting job `Superseded` when the revision publishes.
6. Context closing paths call `workspace::forget` and `remove_files` (A1).

Done when:
- `workspace::lifecycle` tests for SCN-311, 312, 313, 323, 330, 331 and `recovery_outcomes_mark_the_context`,
  `closing_a_context_removes_its_workspace` pass with the fake provider.
- `conversations::post` test `posting_keeps_the_pending_proposal` passes.
- `dispatch` tests `a_revision_job_runs_ahead_of_its_waiting_job` (SCN-325) and
  `a_revision_that_publishes_nothing_keeps_the_queue_waiting` (SCN-332) pass.

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core workspace::lifecycle`; `pwsh scripts/test-core.ps1 -p peer-spec-core conversations::post`;
`pwsh scripts/test-core.ps1 -p peer-spec-core dispatch`.

Depends on T3, T4, T5, T6, T7 (or T7's recorded fallback).

Status note (T8), from the T1/T2 review 2026-10-13: dispatch admits a dependent job only when its prerequisite is
`Applied` or `AlreadySatisfied`; a `Superseded` prerequisite must be redirected the way a `Skipped` one is.

Status (T8), 2026-10-14: implemented. Admission (`admit_captured`, the one site for direct turns and queued dispatch)
reserves the record after the run row exists (`workspace::reserve`; no record = first turn, nothing to reserve);
`prepare_run` runs `workspace::prepare_turn` (record and pending entries in one read, `prepare` outside the writer),
then `capture::build`, `record_preparation` in the capture-publication transaction (also the run's
`workspace_notes`/`discarded_files`) and `finish_preparation` after commit. Every specification turn (Ask included)
works in the workspace; project discussions have none; reconciliation passes `Reconciliation(run_id)` without a
reservation (fresh context). The manifest's `workspace` holds `path` and `notes` only (the means stays in the action
text). `derive_turn` refuses a Request edit turn that holds no workspace (`RecoveryRequired`). `note_decision`
(always `NeedsSync`) from accept (`Accepted`/`PartlyAccepted`), recovery Complete/Revert/Abandon and
`abandon_unreadable` (`RecoveryResolved`), conflicts (`Conflicted`, `record_conflict` now in its own transaction),
reject, already-satisfied and host decisions. Posting no longer rejects (D11); the obsolete concurrent-review tests
were deleted and the feature doc updated. Revision jobs: `enqueue_queued` gives a follow-up of a discussion whose job
waits for review `supersedes_job_id` and that job's ordinal; both dispatch sites let it pass (loop and head SQL), and a
revision that settled without publishing hands the head back (post-loop check); the output commit marks the waiting
job `Superseded` and redirects `requires_job_id` to the revision (`scheduling::settle_superseded`). No worker receipt is
written for the superseded job. Reset and discussion deletion remove the folder after commit
(`remove_closed_files`); admission replacement, worker rotation and mode transitions rely on maintenance. Tests:
`agent::workspace::lifecycle` (SCN-311, 312, 313, 323, 330, 331, `recovery_outcomes_mark_the_context`,
`closing_a_context_removes_its_workspace`), `conversations::post::posting_keeps_the_pending_proposal`,
`agent::scheduling::tests::revision_dispatch` (SCN-325, SCN-332). Also fixed the flaky
`scheduling_cancel_settled_request_refuses_active_review_recovery_and_parallel_work` (a background dispatcher woken
by enqueue raced the test's activity reads; the test now joins it). Ran on Windows: `pwsh scripts/test-core.ps1 -p
peer-spec-core --lib -- agent::workspace conversations:: agent::scheduling agent::output agent::capture
agent::providers::fake agent::action_tests agent::reconciliation agent::review_comments review:: storage_maintenance`
(first run: 12 failures, fixed: reservation before the run row, the SCN-332 head hand-back, a test helper's owner, a
test committing without a held workspace; the agent modules then rerun, all pass), FFI `--no-run`,
`check-platform-boundary.py`. Not run: macOS; real providers; the desktop crate (CEF files held by the running app).

### T9 — Refinement and reconciliation on the workspace (M)

Owner: `agent/refinement.rs` (REQ-102.9, using T1's re-apply), `agent/reconciliation.rs` and `output.rs` scope check
(REQ-102.10), `agent/capture.rs` (selected refinement into the workspace).

- Tests: refine a non-pending proposal (applied, refused when a target moved, predecessor named); reconciliation
  with an out-of-scope entry → Conflict.

Steps:
1. `agent/refinement.rs`: build `PendingEntries` for the selected proposal and pass it as `refine` to
   `workspace::prepare`; refuse the turn with the named files when an entry is not re-applied.
2. `agent/reconciliation.rs` (`prepare_run` call at `:107`): owner `reconciliation:<run_id>`, fresh sync.
3. `agent/output.rs`: the out-of-scope check runs on derived entries against the original proposal's paths and keeps
   today's `Conflict` outcome.

Done when:
- `refinement` tests `refining_applies_entries_into_the_workspace`, `refining_is_refused_when_a_target_moved`,
  `refinement_names_the_refined_proposal_as_predecessor` pass.
- `reconciliation` test `an_out_of_scope_entry_is_a_conflict` passes.

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core refinement`; `pwsh scripts/test-core.ps1 -p peer-spec-core reconciliation`.

Depends on T8.

Status (fix pass 2 + T9), 2026-10-14: implemented. The owner above was wrong: `agent/refinement.rs` is prompt
refinement. The work is in `capture.rs`, `workspace.rs` and `output.rs`. The capture records every entry kind of the
selected proposal (`RefinementSource` gains `kind` and optional revisions; old evidence reads as `Modified`).
`FrozenInput::refinement_entries` passes those entries as `refine` to `workspace::prepare_turn`, which resets the copy
to the specification with them applied, or refuses the turn with "The proposal cannot be refined because these files
changed: …". `workspace::plan` names the selected proposal as predecessor whatever its state, and never notes a
selected proposal as `MayContainRejected`. This restores the explicit-refinement predecessor rule. Reconciliation
already had its own workspace (owner `Reconciliation(run_id)`, fresh sync) and the scope check on derived entries (T3,
T8). Its Done-when test is the existing `scheduling_reconciliation_is_one_fresh_attempt_and_rejects_scope_expansion`
(`agent/scheduling/tests.rs`); no separately named test was added. The refinement tests are in
`agent/workspace_lifecycle_tests.rs`.

The same pass fixed the T3–T8 review findings:
- Derivation never deletes a non-text or oversized base file.
- A file replaced by a folder is excluded (`FileFolderSwap`), and preview refuses it with a named Conflict.
- Claude Code commands are withheld when a command sandbox could not confine a workspace inside a read-only folder.
  `denyWrite` always names both folders.
- Instruction files are read without following links, and denied reads are skipped.
- Claude rule paths escape glob characters.
- Unchanged live files are not read again: the base records a stamp per file.
- Derivation runs only after the replay and stop checks.
- Over-budget removal re-checks `!context_run_live`.
- `note_decision` marks only the record's own proposal.

Legacy code removed:
- `publish_run_proposal`, `PreparedProposal` and `prepare_publication` (review), and `RunManifest.sources`.
- The capture's specification copy. Sources come from the workspace base.
- `RESULT_V2_POLICY_VERSION` and the v1 receipt.

Kept for display of stored data: the `Exchange` serde defaults, `StoredEntry::Replacement` and `ScratchOnlyWrites`.

Validation (Windows):
- `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent:: review:: conversations::deletion storage_maintenance repository`
  ran: 545 passed, 7 failed. Six of the failures were fixture fallout and were fixed, then re-run: they pass.
  - The fixture's run folder is restored.
  - The capture test that read the specification moved to `workspace_tests` as
    `an_unreadable_specification_entry_fails_preparation`.
  - A review test's second proposal now names the current revisions.
- The seventh failure, `a_claude_turn_follows_the_contract_and_the_next_turn_resumes_its_session`, already failed at
  HEAD on Windows and was not fixed. It expects `ProviderEnforced` as the weakest label. With the commands setting on
  by default (T7), Windows Bash is `NotSandboxed`.
- Passed:
  - `--test agent_runs`: 5 passed, 6 ignored.
  - `-p peer-spec-ffi --lib --no-run`: built.
  - `python scripts/check-platform-boundary.py`.
- Not run: the macOS Claude sandbox case, which is unit-tested only through `Grant::with_sandbox`. The desktop crate
  was not built.

### T10 — Revert (M)

Owner: `review.rs` (`revert_proposal`, `proposal_revertibility`, per-path composition), `review/persistence.rs`
(provenance), desktop host commands in `crates/peer-spec-desktop/src/commands`, FFI mapping in `crates/peer-spec-ffi`
(additive).

- DD-05; SCN-314, SCN-315; inverse of an inverse; `AlreadySatisfied` → `NotApplied`; replica → `NotAvailableHere`;
  block-accepted twice on the same file composes correctly; the reverted proposal's context is marked.

Steps:
1. `review.rs`: `proposal_revertibility` and per-path composition (A5), reading `SourceApplication` and the
   `Installed`/`Swapped` steps (`journal::steps`, `journal.rs:283`).
2. `review.rs`: `revert_proposal` (two transactions, A5) with `ProposalOrigin::Revert`; `Workbench` methods.
3. `crates/peer-spec-desktop/src/commands/review.rs`: `revert_proposal`, `proposal_revertibility`; register in
   `lib.rs:303-313` and `commands/names.rs`.
4. `crates/peer-spec-ffi/src/review.rs`: `Revertibility` and the two calls (additive).

Done when:
- `review::revert` tests: `reverting_an_auto_accepted_proposal_restores_before_bytes` (SCN-314),
  `revert_is_refused_when_a_target_changed` (SCN-315), `an_inverse_can_be_reverted`,
  `already_satisfied_has_nothing_to_revert`, `a_replica_cannot_revert`, `two_block_acceptances_compose`,
  `revert_marks_the_reverted_proposals_context` pass.
- `pwsh scripts/test-core.ps1 -p peer-spec-desktop commands` passes (command list).

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core review::revert`; `pwsh scripts/test-core.ps1 -p peer-spec-desktop commands`.

Depends on T5, T8.

Status (T10), 2026-10-14: implemented in `review/revert.rs`. `Workbench::proposal_revertibility` and
`revert_proposal` compose the proposal's `Applied` operations per path in operation order (first
operation's before digest; last operation's after digest and the identity of its `Installed`/`Swapped`
step), check every target (written bytes and identity, or absent for a deleted file) and every object,
then publish the inverse (`ProposalOrigin::Revert`, actor `self`, no predecessor, rationale "Revert: ‹first
line›") in one immediate transaction that re-checks the operations, and accept it through
`Workbench::accept_review`. `Revertibility` order: replica → `NotAvailableHere`; an operation `Preparing`
or `RecoveryRequired`, or nothing applied (already satisfied) → `NotApplied`; changed targets → `Changed`
(named); a missing object or written identity → `MissingEvidence`; a composition that changed nothing in
sum → `NotApplied`. `Revertibility::reason()` gives the A12 text; `revert_proposal` refuses with it as
`Conflict`. Decision marks: `finalize` notes `Reverted {proposal_id, inverse_id}` for an inverse, and
`workspace::note_decision` follows `reverted_proposal_id` (through inverses of inverses) to the proposal a
run published, marking that context (`NeedsSync` only when it is the record's own proposal). Host
commands `proposal_revertibility` (interactive) and `revert_proposal` (mutation) are registered (lib,
names, capability, `Revertibility` in the bindings types); FFI adds `Revertibility` and both calls. Ran on
Windows: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- review:: collaboration::hosting
collaboration::replica agent::workspace` (191 passed, every test named above plus
`added_and_deleted_files_are_reverted`); desktop `cargo test -p peer-spec-desktop commands` with the
`windows-build-environment.ps1` CEF environment (11 passed; `test-core.ps1` cannot build the desktop
crate: it does not set `CEF_PATH`, and the cef-dll-sys cmake build fails on a reparse point);
`bindings::tests::checked_in_bindings_match_the_rust_definitions` fails as expected until T11
regenerates; FFI `--no-run` builds; `check-platform-boundary.py` passes. Not done: no revert timestamp is
stored (history "at {time}" has no source in `ProposalSummary`), no query lists the inverses of a
proposal (the `proposals_reverted` index exists) — both for T13. Not run: macOS.

### T11 — Desktop review of kinds, excluded list, storage category (M)

Owner: `desktop/src/generated/bindings.ts` (regenerated), `desktop/src/ipc/`, `desktop/src/features/review/*`,
`features/editing/JobChanges.tsx`, reader tab handling, the work line, Storage page, `docs/features/settings-and-storage.md`.

- DD-11 except Revert; keyboard review covers the new blocks; rename pair as one block; the `MayContainRejected`
  note; the `Superseded` job state in the job DTO, bindings and the editing views; SCN-310 presentation.
- Tests: model tests per kind; e2e `review-added-deleted` with the fake provider; captures in `.build/e2e/`.

Steps:
1. Register the new types in `crates/peer-spec-desktop/src/bindings.rs::types()` (`:77`); regenerate
   `desktop/src/generated/bindings.ts` (A9).
2. `desktop/src/ipc/review.ts`, `followUps.ts`, `agentSettings.ts`: wrappers (A9).
3. `features/review`: `reviewModel.ts`, `inlineReviewModel.ts`, `SuggestionFile.tsx`, `FullReviewDialog.tsx`,
   `ReviewBar.tsx` render kinds and rename pairs; keyboard review steps over whole-file blocks.
4. Reader tabs: an `Added` file reviewable without a tab, Accept offers to open it; a `Deleted` file's tab shows the
   removal and closes on acceptance.
5. `features/editing/JobChanges.tsx` and job views: `Superseded`.
6. Work line: excluded and discarded files (A12); the "Start new agent context" notice after the upgrade (A0.6).
7. Storage page: "Agent workspaces" row; `docs/features/settings-and-storage.md`.
8. `scripts/e2e/scenarios/review-added-deleted.scenario.mjs` with a fake-codex script that writes, deletes and
   renames (A11); README row.

Done when:
- `npm run typecheck`, `npm run lint`, `npx vitest run` pass in `desktop/`, including new model tests per kind,
  rename pair and `Superseded`.
- `node scripts/e2e/run.mjs review-added-deleted` passes; captures at 1200×800 light and dark in
  `.build/e2e/review-added-deleted/` are copied to `evidence/e2e/review-added-deleted/`.

Validation: `npm run typecheck && npm run lint && npx vitest run` in `desktop/`; `node scripts/e2e/run.mjs review-added-deleted`.

Depends on T3 (bindings), T8 (end to end).

Status (T11), 2026-10-14: implemented (T11 and T13 together; one commit each). Bindings regenerated
(`PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1 pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings`; `test-core.ps1`
now prepares the CEF environment through `windows-build-environment.ps1` when the arguments name
`peer-spec-desktop`). `features/review/reviewEntries.ts` groups the core's files into review entries (modified,
added, deleted, and a rename pair as one entry named by its new path with `renamed_from`; labels "New file",
"Deleted file", "Renamed from {old}"; counts count a whole file or rename once). `inlineReviewModel` has
whole-file steps (`ReviewWholeFile`) that the reader bar and the review keys step over after the placed
passages, in path order, and decide as `acceptBlock` with the entry's block id (a rename under its new name);
`unplacedSuggestions` no longer lists them. The bar shows the focused block's kind, path and **Review exact
source** (Full review). `SuggestionFile`, `FullReviewDialog` (file list names a rename with both names; Before and
After only where the side exists) and `JobChanges` render each kind; a deleted or renamed file's open document
shows "Accepting the pending suggestion removes this document." / "renames this document to …", and the
document leaves the reader when the core no longer lists it. Accepting added or renamed files announces them in
`ReviewStore.createdFiles` and `NewFileOffer` (rendered by `ReaderPlaceholder`, with or without an open document)
offers **Open {file}**. `MayContainRejected` is shown in the notices and on the card. The run result lists excluded
and discarded files with the A12 reasons under "Not included in the suggestion" and warns about `Recreated` and
`NotReapplied` notes (`features/agent/WorkspaceResult.tsx`, `workspaceFiles.ts`); `Superseded` reads "Replaced by
a newer request" (information); `WorkspaceOnlyWrites` and the Storage row "Agent workspaces" are named. Not done:
the "Start new agent context" notice after the upgrade (A0.6): the scope trim dropped the composer notices.
Core fix found by the e2e: `inline_placement` read a document for an added file (not there yet) and reported
`DocumentUnavailable`; added, deleted and renamed files are now `Unplaced(WholeFileChange)` without a read
(`review::presentation` test `added_and_deleted_files_are_whole_file_changes_not_missing_documents`). The e2e
fake provider (`fake-provider.mjs`) takes `workspaceSteps` and simulates the policy-3 probe (two succeeding
writes and two reads); the `review` scenario now changes files in the workspace instead of returning edits.
Ran on Windows: desktop `npm run typecheck`, `npm run lint`, `npx vitest run` (145 files, 736 tests);
`pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- review::presentation review::revert review::persistence`;
FFI `--no-run`; `check-platform-boundary.py`; real window `node scripts/e2e/run.mjs review-added-deleted review
one-session discussions settings-page settings` (all passed; captures at 1200 x 800 in
`.build/e2e/review-added-deleted/`, light and dark). Not run: macOS; the other e2e scenarios.

### T12 — Guest edits with kinds (M)

Owner: `collaboration/share.rs` (`RemoteEdit`), `collaboration/protocol/hello.rs` (capability),
`collaboration/replica/runtime.rs` or `guest.rs` (negotiated set kept on the guest's link), the drain pass over
`replica/outbox.rs` (per-edit check; whole refusal in its own writer transaction), `review.rs`
(`PreparedPeerProposal`, `write_source` mapping), hosting tests, `docs/features/collaboration.md`.

- DD-10; SCN-318; whole refusal with notice for a host without the capability (guest→host is the only direction
  that carries edits).

Steps:
1. `collaboration/share.rs`: `RemoteEditKind` and `RemoteEdit` per A10; host-side per-kind field validation.
2. `collaboration/protocol/hello.rs`: `PROPOSAL_ENTRY_KINDS` constant and `Hello::local()` optional list (`:187`).
3. `ReplicaSink::refuse_unsupported` (`share.rs:147`), implemented in `replica/sink.rs` with its own writer
   transaction; `guest.rs::control_loop` (`:1286`) checks `connection.negotiated()` per `PublishProposal` command.
4. `review.rs`: `write_source` (`:1274`) builds kinds; `prepare_peer_publication` (`:613`) and
   `PreparedPeerProposal` (`:593-599`) map entries with the `Added`-absent and `Deleted` base checks.
5. Hosting tests; `docs/features/collaboration.md`.

Done when:
- `collaboration::proposal` tests `a_guest_added_file_reaches_the_host_for_review` (SCN-318),
  `a_modified_only_edit_encodes_as_before`, `an_edit_with_added_files_is_refused_whole_for_an_old_host`,
  `a_stale_added_or_deleted_entry_refuses_the_whole_edit` pass.

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core collaboration::proposal`.

Depends on T3, T4. Part of the merge set (gating rule).

Status (T12), 2026-10-14: implemented without capability negotiation (scope trim): no `hello.rs`
capability, no drain-time refusal, no `PeerLacksEntryKinds`. `RemoteEdit` gains `kind`
(`RemoteEditKind`, omitted for `Modified`, default `Modified` so queued outbox rows keep decoding) and
optional `base_digest`/`after_source`. The guest's `write_source` sends every kind (the interim refusal
through `Entry::modified_digests` is gone; that method now serves only `Modified` callers). The host's
`prepare_peer_publication` takes the wire edits directly (`ProposedEdit` is now a test-support type; the
mapping in `hosting/authority.rs` is gone), validates the fields per kind (`InvalidInput` →
`InvalidFrame`), and returns `Stale` for the whole edit when a base differs or an `Added` path exists
(except the other letter case of a file the same edit deletes). Tests (in `collaboration::hosting` and
`collaboration::replica`, there is no `collaboration::proposal` module):
`a_guest_added_file_reaches_the_host_for_review` (SCN-318), `a_guest_deleted_file_is_removed_on_the_host`,
`a_stale_added_or_deleted_entry_refuses_the_whole_edit` (also a malformed edit),
`a_modified_edit_encodes_without_a_kind`, `a_replica_agent_edit_sends_added_and_deleted_files_with_their_kinds`;
the existing modified-only hosting and replica tests pass unchanged. `docs/features/collaboration.md`
gains "Agent edits". Ran on Windows together with T10: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib --
review:: collaboration::hosting collaboration::replica agent::workspace` (191 passed). Not run: macOS; a
real two-device LAN session.

### T13 — Desktop Revert and history; commands setting UI (S)

Owner: `DecisionButtons.tsx`, thread and edit-history views, Settings › Agent › Safety.

- Revert with the core's reason; the commands switch shown only where the core reports availability; the D19 notice.
- Tests: model test per revertibility state; e2e `revert-applied`.

Steps:
1. `DecisionButtons.tsx`: Revert for applied proposals, disabled with the A12 reason from `proposal_revertibility`.
2. Thread and edit-history views: Revert, "Reverted by {person} at {time}".
3. Settings › Agent › Safety: the commands switch shown only when `claude_code_commands().available`, info popover
   (A12); composer D19 notice.
4. `scripts/e2e/scenarios/revert-applied.scenario.mjs`.

Done when:
- vitest model tests per `Revertibility` state and for the settings switch visibility pass.
- `node scripts/e2e/run.mjs revert-applied` passes; captures copied to `evidence/e2e/revert-applied/`.

Validation: as T11; `node scripts/e2e/run.mjs revert-applied`.

Depends on T10, T11. Part of the merge set (gating rule).

Status (T13), 2026-10-14: implemented. `Revert` is `RevertButton` (reads `proposal_revertibility` when the
suggestion's recorded state changes; disabled with the A12 reason as the tooltip per state, enabled only for
`Revertible`; `DiscussionReview.revert` runs `revert_proposal`, reads the suggestion again and shows a refusal as
its failure). It sits in `DecisionButtons` (Full review's footer) for an accepted, not reverted suggestion, in
the thread's record (`SuggestionCard`) and in the Activity changes (`JobChanges`). Core addition for the mark:
`ProposalSummary.reverted_by` (the latest accepted `Revert` that was not itself reverted, set by
`persistence::load` from the `proposals_reverted` index, `serde(default)`, never evidence; test in
`an_inverse_can_be_reverted`); the card and Full review read "Reverted" (`proposalStateLabel`), a revert's own
record reads "Reverted {n} changes in {m} files". No time or person is shown (no revert time exists; single
user). Settings › Agent › Safety has **Allow Claude Code to run commands** (`ClaudeCommandsRow`: on by default on
every platform, saves at once, "Not sandboxed" tag and popover text where the core reports `sandboxed: false`;
wrappers `claudeCodeCommands`/`saveClaudeCodeCommands`); no composer notice. One e2e scenario covers T11 and T13
(`review-added-deleted`: Accept all of the four blocks, then Revert on the thread restores every file byte for
byte and the suggestion reads Reverted; `settings` checks the switch); a separate `revert-applied` scenario was
dropped by the scope trim. Docs: `agent-and-proposals.md`, `settings-and-storage.md`. Same validation as T11.
Known gap: the revertibility read is not repeated when a file changes after the suggestion was applied; the
core refuses the click with its reason.

### T14 — Steer now for every provider: Claude Code in-turn delivery and Codex steering fix (L)

Added 2026-10-13 (user): also align the running turn's progress flow (`desktop/src/features/agent/WorkLine.tsx`,
`workLineModel.ts`, `workLine.css`, and how the agent's interim messages sit beside it) with Claude Code and Codex:
one chronological stream where the agent's reasoning, its interim messages and its commands/reads/edits interleave
with the same visual weight, instead of reasoning reading as a separate block from the commands. Small change only:
capture the current look with a fake-provider run first, keep the fold-when-settled behaviour, no new controls.

Owner: `agent/steering.rs` (admit and claim from the follow-up row's body, `message_id` = the row's id, post on
evidence, provider-neutral `finish` wording, hold the row on `Uncertain`), `agent/follow_ups.rs` (`send_follow_up_now`
and `post_and_act` no longer post when steering, `WAITING_FOLLOW_UP` excludes sending rows, `has_turn` counts the
worker's run of this discussion's job, D22; the follow-up list read model reports sending and the reason Steer now is
disabled), `agent/providers.rs` (`steer_turn` per session, not per provider), `agent/persistence.rs` and
`providers/codex/session.rs` (terminal-save order, Codex steering fix), `agent/providers/claude/turn.rs` and
`stream.rs` (streamed-input delivery with uuid and `priority: "next"`, `started` lifecycle as evidence, cancel-queued
at `result`, `Uncertain` rules, capability gate), `claude/tests.rs` and the fake Claude Code (mid-turn user message,
lifecycle events, cancel-queued), `desktop/src/features/composer/FollowUps.tsx` (Steer now enabled for Claude Code
sessions, disabled with the reason as tooltip, "Sending" row state),
`docs/features/agent-and-proposals.md` "Follow-ups" and "Queued messages". No new composer controls, keys, labels,
row kinds or menus; no schema change (DD-09).

- DD-13a; SCN-327, SCN-328, SCN-329, SCN-333, SCN-334; no provider-side "later" priority; proof with the real Claude
  Code on this host under contract 2's flags (`--restricted`, permission mode, `--json-schema`, `--resume`; the first
  probe on 2.1.293 is in analysis §7). The SPEC-010 E7 interrupt-then-queue path is removed.
- Codex: the user reported unspecified problems steering Codex. Reproduce them first with a short real probe (the
  installed Codex, a turn that runs several tool calls, Steer now on a queued row; record what happened in
  `evidence/queued-messages-probe.md`), then fix the cause. The fix gets a regression test; if the cause cannot be
  reproduced, say so in the evidence and keep the session-protocol tests green.
- Tests: Steer now on one of two rows delivers only that row, posted only on evidence, the other row stays; a row
  being steered cannot be edited, removed or steered again; a rejected steering row makes its row waiting again;
  leftovers at turn end start the next turn as today after derivation; stopped turn holds rows; One session worker run
  counts as the discussion's turn; session without `msg_lifecycle_v1` has Steer now disabled with the reason and the
  row starts the next turn; a message only `queued` at `result` → cancelled and the row returned to the list;
  unconfirmed cancel or lifecycle after `result` → `Uncertain`, row held, not re-sent; list model test for the
  enabled, disabled-with-reason and sending states.

Steps:
1. Probe first: with the installed Claude Code under contract 2's flags, record raw `system/init` capabilities, the
   `command_lifecycle` JSON and the cancel-queued control request and response into
   `evidence/queued-messages-probe.md` (A8 unverified items). With the installed Codex, reproduce the reported Steer
   now problems and record the cause.
2. `agent/steering.rs` and `agent/follow_ups.rs`: Steer now admits a steering row for the follow-up row without
   posting or deleting it; evidence posts the message with the row's id and deletes the row; `WAITING_FOLLOW_UP`,
   `has_turn` (D22), provider-neutral `finish` wording and the `Uncertain` hold (A8). `agent/providers.rs`
   `steer_turn` per session.
3. `agent/providers/codex/session.rs`: fix the reproduced Codex steering cause; its RPC response stays the evidence.
4. `agent/providers/claude/turn.rs` and `stream.rs`: keep stdin open, write the message (A8), parse lifecycle and
   `result.user_message_uuids`, cancel-queued at `result`, `Uncertain` rules, capability gate; stop draining the
   command channel (`turn.rs:266-267`).
5. `tools/fake-claude/main.rs` keys `read_messages`, `lifecycle`, `cancel_queued` (A11).
6. `desktop/src/features/composer/FollowUps.tsx`: Steer now enabled for Claude Code sessions, disabled with the
   reason as tooltip where the core reports it missing; "Sending" row state. Check it in the real window at 1200×800
   in light and dark with the existing e2e harness (fake Claude Code with and without `msg_lifecycle_v1`), and
   capture both into `evidence/e2e/`.
7. Remove the SPEC-010 E7 interrupt-then-queue path.

Done when:
- `follow_ups`, `steering` and `claude::turn` tests for each listed case pass (names start with the SCN where one
  applies: `scn_327_…`, `scn_328_…`, `scn_329_…`, `scn_333_…`, `scn_334_…`).
- `npx vitest run src/features/composer` passes.
- `evidence/queued-messages-probe.md` complete, including the Codex reproduction and cause.
- The e2e captures of the follow-up list with Steer now enabled and disabled exist for light and dark at 1200×800.

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core follow_ups`; `pwsh scripts/test-core.ps1 -p peer-spec-core steering`;
`pwsh scripts/test-core.ps1 -p peer-spec-core claude::turn`; `npx vitest run src/features/composer` in `desktop/`;
`pwsh scripts/run-desktop.ps1 -BuildOnly`, then the e2e scenario for the follow-up list.

Depends on T7 (Claude contract), T8. Not part of the merge set. (T2 adds nothing for it; the 2026-10-13 amendment of D20 removed its columns.)

Status (T14), 2026-10-14: implemented. Steer now admits a steering row whose message id is the follow-up row's id
(`SteeringSource::FollowUp`); the row reads **Sending** (`FollowUpState::Sending`) and is posted and removed only on
evidence (Codex's `turn/steer` acknowledgement, Claude Code's `started` event); Rejected returns it, Uncertain holds
it (never re-sent). `steer_turn` is decided per session (Claude Code needs `msg_lifecycle_v1`); the reason is the
run snapshot key `$.steering_unavailable`, reported as `FollowUpList.steer_unavailable`. Claude delivery writes the
message with its uuid and `priority: "next"`, cancels anything not started at the answer line and at `result` (5 s
grace). The discussion's turn is `DISCUSSION_TURN` (D22), exposed as `ComposerState.turn_run_id`, which replaced
`has_active_personal_run`; the desktop routes Enter and Steer now on it. Removed: the SPEC-010 E7 drained-channel
path in `claude/turn.rs` and the per-provider steering refusal (`ProviderKind::steer_turn`), and the desktop's run-status check for Steer now.
Codex: cause and fix in `evidence/queued-messages-probe.md`. Also in this task: the progress flow (interim message
as the newest row of the work line; the provisional box only for a run that is no longer active; separate commit)
and the full review of a rename showing its unchanged text. Ran on Windows: `pwsh scripts/test-core.ps1 -p
peer-spec-core --lib -- follow_ups steering claude composer` (70 passed), `… --lib -- codex submission persistence
wire run_summaries` (126 passed, 6 ignored), the two ignored Codex sandbox tests concurrently (3 of 3), desktop
`npm run typecheck`, `npm run lint`, `npx vitest run` (744 passed), `pwsh scripts/run-desktop.ps1 -BuildOnly`, e2e
`steer-now`, `review-added-deleted`, `one-session`, `creation-review` (passed). Not run: the macOS FFI/Swift build
(`CARGO_BIN="$(command -v cargo)" ./scripts/build-app.sh`; the FFI mapping of `Sending`, `steer_unavailable` and
`turn_run_id` is best effort), a real provider turn through the app after the change.

### T15 — Documentation, evidence, GWT (S)

- `docs/features/agent-and-proposals.md`: replace "Agent file access", "Proposal staging and cleanup", "Proposal
  production", "Proposal diff limits", "Suggestion history" (posting rule) with the workspace model; add "Revert" and
  "Claude Code commands"; each with its focused validation command.
- `AGENTS.md` repository map: `agent::workspace`.
- `evidence/`: provider confinement (T6, T7), recovery crash matrix (T5), e2e captures (T11, T13), the mid-turn
  message probe (analysis §7), and the list of macOS items written and not run (REQ-109.3). `gwt.yaml` through
  `/sdd-gwt` for SCN-307–334.

Steps:
1. `docs/features/agent-and-proposals.md`: rewrite "Claude Code provider" (`:30`, read-only tools and steering
   refused), "Agent file access" (`:34-38`), "Proposal staging and cleanup", "Proposal production", "Proposal diff
   limits", "Suggestion history"; update the steering bullet of "Agent runs in the desktop app" (`:160`) and "Follow-ups: send after this turn"
   (`:182-190`) for D20: the keys and the follow-up list stay as they are; Steer now works for Codex and Claude Code
   and is disabled with a reason where a Claude Code session cannot take messages; add "Revert", "Claude Code
   commands", "Queued messages", each with its focused validation command.
2. `docs/features/settings-and-storage.md` (T11 entry checked), `docs/features/collaboration.md` (T12 entry checked).
3. `AGENTS.md` repository map: `agent::workspace`.
4. `evidence/`: check every file listed in `evidence/README.md` exists and says what ran and what did not.
5. `gwt.yaml` through `/sdd-gwt`.

Done when:
- Every file in `evidence/README.md` exists with its required content; `evidence/macos-not-run.md` lists each
  macOS item with its exact command.
- `gwt.yaml` validates; the feature docs name a focused command per section.

Depends on T1–T13.

## Dependency summary

T1 → T2 → {T3, T4, T6, T7}; T4 → T5; {T3, T5, T6, T7} → T8 → {T9, T10, T11}; T3, T4 → T12; T10, T11 → T13;
T7, T8 → T14; T1–T13 → T15. Merge set: T1–T13 and T15 (gating rule). T6 and T7 are independent of each other
and of T3–T5.

## What is written here but can only run on macOS

The atomic-exchange steps and their crash matrix (T4, T5), the Seatbelt proof (T6), Claude Code's Bash confinement
(T7) and the Swift binding regeneration (T10) are written and compiled on this host where the toolchain allows and
recorded as "written, not run" otherwise, with the macOS commands above (REQ-109.3).
