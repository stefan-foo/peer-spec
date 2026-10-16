# Evidence — SPEC-015 Desktop app redesign

Condensed 2026-10-16. The per-pass evidence notes (design alignment 2 and 3, Settings model contracts, agent UI,
core hot paths, Settings/composer reviews) were removed: their decisions are in [requirements](../requirements.md) and
[design](../design.md), and the passes are in `git log --grep "SPEC-015"`. What still matters:

## Validated

- Desktop `npm run typecheck`, `npm run lint`, `npx vitest run`; core filters for work steps, scheduling, composer,
  preferences, `renderer_protocol` and the model-picker contract; generated bindings equal the Rust definitions.
- The 20 end-to-end scenarios of the time passed on a clean rebuild after the 2026-10-12 review
  (`node scripts/e2e/run.mjs`); the current scenarios are in `scripts/e2e/scenarios/`.

## Known gaps against the prototype (user decisions were kept over the prototype where they differed)

- Not built: "Done today" and the footer (concurrency limit, notifications) in Agent work; element-level comment
  target names (paragraph, heading, list item, cell, code block, quote); prose-level inline change diffs; pin author
  initials; the bold-weight icon geometry (approximated with a stroke); a theme segmented control (the footer has a
  Theme menu).
- Collaboration avatars can still move the title bar search field on shared specifications.
- Kept over the prototype: scalable centred page column, single-column Home below 1100 px content width, "Nothing
  needs your attention", the accent tab underline, no explanatory text, a fourth line width **Full width**
  (`ReaderMeasure::Full`, saved as `full`; a build older than this cannot read a `presentation.json` that holds it).
- Contributor auto-accept (Q3) needs a SPEC-009 amendment and is not built.
- The rebuilt-window verification of the Settings model contract (`settings-page`, `settings`, 1200x800 and
  1440x900, light and dark) was never recorded; unit checks do not prove layout or focus.

## Compatibility

Per-model reasoning visibility and the `ModelDefault` (`Inherit` or `Explicit`) preference shape are read by typed
upgrades of the old preference files; older builds reject the new shape. No database schema change came from these
passes (the per-specification **Auto-accept edits** column landed with schema 27).
