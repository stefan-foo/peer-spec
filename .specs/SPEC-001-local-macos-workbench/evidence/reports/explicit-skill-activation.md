# Explicit skill activation

Date: 2026-09-17.

## Provider research and contract

Two subagents investigated the native composer and Codex protocol. [Codex skills](https://developers.openai.com/codex/skills) documents project/personal discovery and distinct same-name skills. [App-server skills](https://developers.openai.com/codex/app-server#skills) documents `skills/list` and structured `{type:"skill",name,path}` input. Local generated schemas confirm this input for both `turn/start` and `turn/steer`. Peer Spec delegates discovery to the configured provider at the originating specification directory; it does not implement another frontmatter/root scanner.

The native composer presents compact `$name` selections. Its existing saved body stores path-qualified Markdown with a package digest. This is Peer Spec's serialization, not an assumed Codex Markdown activation contract. The core reads only active selected links from the original posted comment, before applying personal prompt templates; quoted/code examples and other messages do not produce structured activations. Plain typed `$name` remains ordinary provider text until a menu entry is selected.

Provider input uses the selected original catalog path. Copied packages retain audit evidence; arbitrary copied paths have not been proven to participate in Codex activation. Preflight rejects changed package bytes and rechecks before a new turn. Concurrent external edits after preflight and dependencies outside the selected package are not snapshot-isolated. Packages outside the current repository/personal read roots appear as unavailable diagnostics instead of implying broader access. No selected skill grants source writes or begins a model turn merely by being displayed or selected.

Selected resources share a limit of 16 selections, 256 files and 8 MiB. Provider metadata and filesystem reads are cancellable. Steering preparation has one owned cancellable worker per active run, so metadata/schema discovery cannot block provider events, questions or acknowledgement deadlines. The worker is canceled and joined when the turn ends. Existing database/draft formats remain compatible; capture manifests gain optional skill evidence and the generated FFI gains catalog/validation/cancellation APIs.

## Validation

- Rust agent suite: 81 passed, 4 opt-in probes ignored by the normal suite.
- Explicit opt-in real Codex metadata probe passed with disposable personal/project roots and duplicate names; no model turn.
- Explicit opt-in installed Codex schema probe passed for separate context and skill inputs on start/steer; no model turn.
- Focused tests cover duplicate origins, disabled/missing/changed packages, encoded paths, code/quote exclusion, prompt-template wrapping, bounds, symlink scope, cancellation, resource evidence and exact original provider paths.
- A stalled metadata-child regression verifies preparation leaves the caller responsive and cancels/reaps its owned process on drop. Existing acknowledgement/terminal-race regression passes with asynchronous steering preparation.

- The complete desktop-enabled native conversation driver passed after the inline and teardown refinements. It verified project-first filtering, same-window placement, keyboard selection, compact identity preservation, actual copy/cut/paste, undo/redo, Escape precedence and malformed-selection draft retention, together with every existing native conversation check.
- The mounted production composer with observable SwiftUI state retains `spec-new` while typing `$spec-` → `$spec-n` → `$spec-new`, including a Unicode prefix. It performs one catalog load, retains editor focus, and creates no child window. Name matches precede description matches within each source group. `$` does not appear in suggestion rows.
- The complete offline release app build regenerated bindings and passed resource, formatting and ad-hoc signature validation.

A live model's interpretation of a selected skill is not claimed by metadata/schema or fake-provider tests.


The skill suggestion overlay was visually inspected in the composer: the project label sits beside the skill name, same-name personal rows remain distinct, and descriptions occupy one line with trailing truncation. The list floats above the field in the same window, aligns horizontally with the active token where space permits, and does not change the composer or chat layout. Integrated native validation also caught a teardown publication conflict; closing now cancels discovery synchronously and defers observed UI-state dismissal until outside SwiftUI graph destruction. The original disappearing-row report was not independently reproduced, so no specific prior root cause is asserted; the incremental native regression verifies the resulting behavior. Existing contexts can require explicit reset if a newly present personal skill root changes their retained provider permission boundary.

An early native clipboard regression aborted before its cleanup ran and may have left a fixture skill mention on the system clipboard. The driver now throws on failed assertions so its clipboard-restoration cleanup runs on failures as well as success; subsequent checks avoid printing clipboard contents.
