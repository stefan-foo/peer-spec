# Upstream provenance

- Source: Anthropic's official code-review plugin, `plugins/code-review/commands/code-review.md`.
- Repository: https://github.com/anthropics/claude-plugins-official
- Revision downloaded on 2026-10-29: `f8c5e7a1dcb71b10cb74586224b5401f3de5db28`.
- Pinned source: https://github.com/anthropics/claude-plugins-official/blob/f8c5e7a1dcb71b10cb74586224b5401f3de5db28/plugins/code-review/commands/code-review.md
- License: Apache-2.0; the upstream plugin license is retained in `../LICENSE`.

This project modified the workflow to remove provider-specific model names, tool names,
configuration filenames, comment signatures and assumptions about tool availability. It supports
local task diffs as well as pull requests, sizes delegation to the work and checks applicable
repository instructions. It adds `-fix` and `--fix` for verified local corrections, focused
validation and bounded re-review. The published source has no fix option; fix mode is a project
extension. Publication and external comments require authorization from the caller or user.
