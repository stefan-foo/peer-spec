# SPEC-035 validation, 2026-11-03

Single validation session on branch `feature/SPEC-035-agent-access-and-tools` (HEAD 53370fb2 at the start), Windows 11,
private target `%LOCALAPPDATA%\pst-spec035` (core and desktop cleaned first). Nothing else built
or ran during the session.

## Rust

| Command | Result |
|---|---|
| `pwsh scripts/test-core.ps1 -p peer-spec-core --no-fail-fast` (first run, before the fixes) | lib 1975 passed, 1 failed, 24 ignored; every integration target passed. The one failure, `agent::scheduling::tests::revision_dispatch::a_revision_job_runs_ahead_of_its_waiting_job` ("run did not finish", 5 s limit), ran while the interface checks used the machine and passed alone and in the later full run |
| `pwsh scripts/test-core.ps1 -p peer-spec-core --no-fail-fast` (after the fixes) | lib 1980 passed, 0 failed, 24 ignored; all 15 integration targets passed (exit 0) |
| `pwsh scripts/test-core.ps1 -p peer-spec-desktop` | 96 passed |
| `cargo check --workspace --locked --all-targets` (MSVC, CEF and SQLite environment) | passed. There is no FFI crate in this checkout (`peer-spec-ffi`), so the T5 note about it does not apply |
| `pwsh scripts/run-desktop.ps1 -BuildOnly` (twice: after the review fixes, after the interface fix) | passed |

## Interface and add-ons

| Command | Result |
|---|---|
| `npm run typecheck` (desktop) | passed |
| `npx vitest run` (desktop) | 186 files, 1232 tests passed (the two `ProvidersPage.test.ts` failures of T1 no longer occur) |
| `npx eslint src` (desktop) | 11 errors at the start. New: 3 `react-hooks/refs` in `FullReviewDialog.tsx` and `RevertButton.tsx` (fixed, see below). Left, all pre-existing and in files this branch does not touch: 5 `react-hooks/refs` in `SideChatLayout.tsx`, 1 `no-unnecessary-condition` in `usePageExport.tsx`, 2 in `SelectionDialog.test.ts` |
| `node --test sdk/plugins/package.test.mjs` | 3 of 3 passed |

## End-to-end scenarios

Run one at a time through `node scripts/e2e/run.mjs <name>`, logs in `.build/e2e/_logs/`.

Passed: `settings-page`, `home`, `toolbar`, `settings`, `agent-instructions`, `opencode-approval`, `model-menu-frame`,
`repository`, `visible-specifications`, `navigator`, `change-card-auto-accept`, `design-result`, `extensions`,
`design-options`, `options`, `review-extension-preview`,
`design-look`, `design-variations`, `design-actions`, `web-steps`, `review`, `review-added-deleted`, `design-review`,
`design-create`, `change-card-refresh`, `people-change-card`, `stop-keeps-edits`, `context-refusal`, `failed-run`,
`design-view`, `design-select`, `design-area`, `design-request`, `design-edit`, `canvas-select`, `comment-anywhere`,
`page-export`, `streaming-answer`, `stop-turn`, `suggested-replies`, `providers-page`, `agent-providers`,
`discussions-panel`, `one-session`, `composer-recipient`, `share`, `share-join`, `people-design`,
`people-agent-requests`, `people-popout`, `claude-cost`, `usage`, `codex-api-key`, `claude-api-key`, `opencode2-edit`,
and the two new scenarios `access-chip` and `real-look` (real Claude Code and real Codex, see below).

Failed: `design-screenshot`, as on main: the colour sampled in the picture is `[0,0,0]` against the window's
`[27,28,31]` (picture 592 x 688, size correct). Not touched by SPEC-035; still open.

`design-options` hung once (a `Runtime.evaluate` was not answered for 30 s while Enter waited for the next answer) and
passed three times afterwards; recorded as flaky, not diagnosed. `agent-edit` is not a scenario (a helper module).
OpenCode 2 is available as a fake server (`fake-opencode.exe`), so `opencode2-edit` ran.

## Real providers

`node scripts/e2e/run.mjs real-look` (new, opt-in): the app's own launch of real Claude Code (Haiku) and real Codex
(its smallest listed model) in a design's specification discussion. Each was asked to call `look_at_design` once for
`designs/select.html` at 800 x 600; both settled with a "Viewed an image" row whose stored picture is 800 x 600, and
Codex described the page. Passed in 136 s. No credential was read or stored; neither CLI ran with `--bare`.

## Fixes made during validation (cause, fix)

Product:

- **Review findings applied** (commit `cd9004b6`), each with a focused core test:
  1. An in-place turn whose change could not be recorded stayed Completed with the edits and no turn change. The run
     now carries the error "The agent's changes could not be recorded, so they cannot be undone here; use Version
     history" (`in_place::record_or_flag`; test `a_turn_whose_change_cannot_be_recorded_says_so_on_its_run`).
  2. A chunked body with a huge hex size overflowed `body.len() + size` (a panic in release builds, before the token
     check). Now compared as `size > MAXIMUM - len`, answered 413 (test
     `a_chunk_size_too_large_to_add_is_refused_without_panicking`).
  8. The tool server's connections have a whole-request deadline of 30 s on top of the 10 s read timeout
     (`http::DeadlineStream`); no test, a trickling client needs 30 s.
  9. `look_at_design`: the picture is recorded only while the call still waits (`Looks::complete` holds the registry
     while it writes the `agent_looks` row and ends the look), so a call that gave up never leaves a picture (test
     `a_picture_is_recorded_only_while_its_call_still_waits_for_it`).
  10. The existence check of the look's screen opens it by name below the held folder (`C:x.html` replaced the base
      folder in a joined path; test case `C:home.html` in `a_look_names_a_design_of_the_working_folder_at_a_bounded_size`).
  11a. Restoring a file that grew past `TEXT_LIMIT` returned a raw `Limit` error; it is now the same `Changed` question
       as other files (test `restoring_a_file_that_grew_too_large_to_read_asks_again_instead_of_failing`).
- **ESLint** `react-hooks/refs` in `FullReviewDialog.tsx` and `RevertButton.tsx`: `useRef(Symbol()).current` replaced
  by a lazy `useState`.
- **Git popover focus** (`RepositoryPopover.tsx`): after the New worktree sheet closed, the focus stayed on the page body, so
  Escape did not reach the popover and a keyboard user could not close it. The popover now takes the focus back (the search
  field) when a sheet closes. Found by `repository`.
- **Unused import** `AgentConfiguration` in the Claude provider tests removed.

Harness and scenarios (stale or never run before; no product cause):

- `toolbar`: the View menu now also lists Find in document... Export as PDF and Print (SPEC-034).
- `settings-page`: search term "conflict" no longer exists (T3); uses "talk"; Settings has 7 sections after the Prompts page left.
- `providers-page`: the Claude Code commands switch left with T3 (D3); the scenario now checks it is gone.
- `repository`: Escape in the new-branch form returns to the search with its Create branch offer (the typed name has no match, so no list).
- `design-options`: `End` key added to the harness.
- `design-look`: the scenario never opened the design before looking for the Discussions panel.
- `review-extension-preview`: Settings cannot open over the review, so the appearance changes with the review closed; screenshot waits for the viewers to draw.
- `change-card-auto-accept`: the Undo of a deletion adds its own accepted card (as in `review-added-deleted`); the scenario expects two cards.
- `context-refusal`: the refused run's error reads "Conversation continuity could not be resumed" (the retry in a new session
  still answers); the scenario accepts either wording.
- `fake-codex` (`${pid}` template) and `fake-provider.mjs`: the thread id was request id plus cwd, so two in-place discussions of one
  specification (same cwd) collided on `agent_continuity.provider_thread_id`; the id now holds the process id.
- New scenarios `access-chip` and `real-look`; README rows added and the toolbar row updated.

## Screenshot review

Looked at: change card (`review/00`), the review page (`review-added-deleted/05` light), Git popover (`repository/00`, `04`, `05`, `10`),
Access menu (`opencode-approval/05`), Settings > Agent (`settings/04`), narrow composer row (`model-menu-frame/narrow-trio`), Full
access chip (`access-chip`, dark 420, light 1200), design options at 420 px, "Viewed an image"
row (`design-look/01`, `real-look/codex-01`), extension Preview (`review-extension-preview/03`).

- No helper text, clipping or overflow found in these; the Access chip wraps cleanly at 420 px and Full access stays inside the composer.
- Observation: in the light appearance the Full access tint (`--color-warning`, #885e29) is brown on a grey chip and only mildly different from the plain chips; the dark tint (#d9b06e) is clear. Not changed.
- Observation: at 420 px, in a design discussion the title bar's search field and the document tabs crowd each other; pre-existing layout, not in this branch's scope.

## Remaining

- `design-screenshot` colour sample (pre-existing). Command: `node scripts/e2e/run.mjs design-screenshot`.
- 5 + 1 + 2 ESLint errors in files outside this branch (listed above).
- Not run: macOS builds and scripts (no Apple Silicon host), `real-agents`, scenarios not named in the hand-offs or the task (for example the `canvas-*` scenarios other than `canvas-select`, `design-hostile`, `design-history`, `people-private`, `people-activity`, `people-references`, `match-version`, `updates`).
- Not tested: the 30 s request deadline of the tool server (finding 8) has no test.
- Known limits recorded by the lanes are unchanged (see tasks.md).
