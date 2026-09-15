# Comment prompts and direct comment actions — 2026-09-15

## Delivered behavior

- Native Provider Settings → Edit Comment Prompts edits Ask, Request edit and Steer wording. Preview and Restore All Defaults work without provider discovery.
- Versioned `prompts.json` in the selected data directory owns configuration. `{{comment}}` must occur exactly once; optional `{{repository_path}}` and `{{specification_path}}` expand once. Invalid templates or files fail explicitly. Atomic saves preserve the prior file on validation failure.
- Admitted actions and steering retain rendered wording even if settings change. Rendered input remains immutable run/delivery evidence; template configuration is not stored in SQLite.
- Native actions beside each human comment replace the Agent target picker. Ask agent and Request edit use that exact posted version; Steer agent appears during an active run. Posting alone does not start an agent.
- Rendered user input contains the selected comment once. Action rules, unseen discussion and inline evidence use App Server additionalContext. Existing permissions, runtime paths and structured output remain separate protocol settings.

## Protocol evidence and limits

Installed codex-cli 0.152.0 advertises the tested additionalContext schema. A bounded schema probe rejects unsupported providers before starting a turn. This field is experimental.

[OpenAI implementation](https://github.com/openai/codex/blob/main/codex-rs/core/src/state/additional_context.rs) emits changed application entries as developer context and untrusted entries as user context. Moving content into this field does not remove it from model context or its token cost. Existing history retains emitted content.

## Validation

- Focused Rust agent suite: 55 passed, 3 ignored. Installed-provider schema test run separately: 1 passed.
- Final deterministic overlapping-question/steering protocol regression: 1 passed. Covers actual separate context payload and exact steering input.
- Native conversation driver passed, including template lifecycle, exact row targeting, paging and existing async-question behavior.
- Complete offline Apple Silicon app build passed: Rust formatting, generated UniFFI bindings, Swift release build, packaging and ad-hoc signature verification.
- Isolated native UI pilot passed: offline template edit, sample preview and save; saved JSON inspected. A disposable inline comment rendered bold text and a list with native Ask agent and Request edit buttons beneath it. Provider-dependent controls remained disabled without a model.
- git diff --check passed.

No live model turn was performed for this increment. Active Steer visibility is covered programmatically; the visual pilot used no provider. Transcript navigation retains the visible message anchor, not an exact pixel offset within a long message. Large transcript layout and scrolling were not exhaustively piloted. Existing working-tree edits were preserved; no dependencies were added and nothing was pushed.
