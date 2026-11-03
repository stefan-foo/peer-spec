# SPEC-035 tasks

The branch is `feature/SPEC-035-agent-access-and-tools`. It was cut from the SPEC-034 feature branch; SPEC-034 will be
merged into it again once its validation finishes.

## Lane rules

- Every lane works in its own worktree, with its own `npm ci --ignore-scripts` and its own
  `PEER_SPEC_TARGET_DIR=%LOCALAPPDATA%\pst-<lane>`. Never use junctions.
- Interface lanes run only `npm run typecheck`.
- Only one lane at a time builds Rust or runs cargo or e2e.
- All other validation happens in one session after the implementation.

## Tasks

| ID | Task | Decisions | Lane | State |
|---|---|---|---|---|
| T1 | Interface simplifications that need no core change | D9 (except A3 and A8's Access parts) | ui-simplify | done (typecheck only) |
| T2 | Change card and review page redesign, with preview for designs and extension files; failure row (A11) | D8, D9 A11 | ui-changes | done (typecheck only) |
| T3 | Core Access: type, settings, discussion preferences, migration and schema, provider mapping, commands allowance, approval cards, removals; bindings | D1–D4, D6 | core-access | pending (after SPEC-034 validation) |
| T4 | Core in-place turns: snapshot, turn change, Undo for a turn and a file, validators after the turn, one in-place edit turn per specification | D5, D10 | core-inplace | pending (after T3) |
| T5 | Access interface: composer chip, Settings › Agent, removal of the approval interface and conflict handling, Undo wiring into T2's card and page | D1–D3, D5, D6, D9 A3 and A8 | ui-access | pending (after T3, T4) |
| T6 | MCP server, probes, `look_at_design`, "Viewed an image" row, removal of the look-again machinery | D7 | core-tools | pending (after T4) |
| T7 | Add-on notes and scenarios | D10 | with T4 and T5 | pending |
| T10 | Instructions in place of prompt templates (core and Settings) | D11 | with T5 | pending |
| T9 | Git branches in one popover (no separate dialog) | user request 2026-11-03 | ui-git | done (typecheck only) |
| T13 | Inline design recommendations: option previews rendered in the design's context; choosing one applies it | D12 | design-options | done (typecheck only) |
| T8 | Validation, docs, review, merge | all | main session | pending |

## Hand-offs between lanes

**From T2** (`spec035/ui-changes` dac9f646, typecheck only):

- **For T4 (core):**
  - Per-file Undo and per-file Reject commands. `FullReviewDialog` already has an `onUndoFile` hook for them.
  - Extension preview needs a core command that returns the viewer for a path, and a way for `plugin_request` to answer
    with a proposal's before and after content.
- **For T5:** wire `onUndoFile` to the per-file Undo command.
- **For T8:** check that the transcript still covers the "Applying changes" and "Waiting for approval" states, now that the
  run-area status line is gone. Also check `CreationReviewDialog` and `JobChanges` visually.

**From T9** (`spec035/ui-git` 06c1c195, typecheck only):

- **For T8:**
  - Run `repository`, `visible-specifications` and `navigator`.
  - Run vitest on `src/features/repositories` and `src/features/palette`.
  - Check the popover in screenshots `00`, `04`, `05`, `09` and `10`.
  - Check that the ContextMenu key doesn't open a native menu.
  - Check where the popover lands when the navigator is hidden.

**Second opinion on the removals** (Fable, 2026-11-03, while the owner was away). Items 1–11 stay removed, and conflict
handling goes ahead.

- **Restored:**
  - the "Applying" heading on the work line;
  - the "Read only" tooltip;
  - "Nothing needs your attention" in the agent status popover.
- **For T8:** check that the composer still says when no provider can answer, since the "No provider is on" notice is gone.
- **For the owner, optional:** a small after-thumbnail on design file rows of the change card. It is not needed, because
  Design mode shows the result in place.

**From T13** (`spec035/design-options`, typecheck only):

- **For T8:**
  - Regenerate `renderer/protocol.json` (new `data-ps-option-context` and `maximumOptionContextBytes`): set
    `PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1`, then `pwsh scripts/test-core.ps1 -p peer-spec-core renderer_protocol`.
    The renderer needs it before previews get their design context.
  - Run `pwsh scripts/test-core.ps1 -p peer-spec-core option_previews`, `options_block`,
    `an_option_choice_is_sent_once`, `a_design_discussions_option_previews_show_in_the_designs_context`,
    `an_open_ended_request_may_be_answered_with_options`, `peer_tokens` and `reader::`.
  - Run e2e `design-options` (new) and `options`; check screenshots `01`–`04` of both.

