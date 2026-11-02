# SPEC-034 validation, 2026-11-03

One session ran all of this on Windows, with nothing else building at the same time, in worktree `peer-spec-spec034`
(target `%LOCALAPPDATA%\pst-spec034`).

## Fixes found during validation

| Commit | Fix |
|---|---|
| 871e8193 | Thought and commentary rows render Markdown (`RunWorkStep.html`); protocol and bindings regenerated. |
| e6de0dc4 | Live work rows accept the display tags. |
| 975b2a50 | The `send_option_choice` capability is granted; option previews follow the appearance. |
| 06ab94f6 | `canvas-select` waits for the probe. |

## Results

**Generated files:** the `renderer_protocol` and `bindings` regeneration both pass.

**Core tests** (`pwsh scripts/test-core.ps1 -p peer-spec-core <filter>`) all pass:

| Filter | Passed |
|---|---|
| `options_block` | 8 |
| an option choice | 1 |
| `a_point_` | 2 |
| diagram place | 1 |
| `schema_46` | 1 |
| instruction budget | 1 |
| `renderer_protocol` | 27 |
| `design_protocol` | 18 |
| `design::` | 180 |
| `anchors` | 30 |
| `segments` | 6 |
| `work_steps` | 14 |
| `acp` | 43 |
| `opencode` | 48 |
| `codex` | 117 |
| `reader` | 14 |
| new Markdown test | 1 |

`claude` passed 90 of 91. The one failure was a Windows file lock on the fake program in `model_cache`, and it passed when
rerun alone.

**Desktop** (`peer-spec-desktop`): `page_` 4, `design_capture` 21, `bindings` 2 and the capability grants test all pass.

**Interface:**

- `npm run typecheck` passes.
- `npx vitest run src/features/discussions src/features/design src/features/agent src/components` passes 339, plus
  `SkillInput`, `commentTarget` and `reader`.

**E2e** (`node scripts/e2e/run.mjs <scenario>`): all of these pass.

- design-view, design-select, design-actions, design-area, design-result, design-variations, design-request
- design-edit (3 runs)
- canvas-select (4 of 4)
- people-design, comment-anywhere, page-export
- streaming-answer, stop-turn, options, suggested-replies, agent-instructions

`design-screenshot` fails as it already did before this work.
