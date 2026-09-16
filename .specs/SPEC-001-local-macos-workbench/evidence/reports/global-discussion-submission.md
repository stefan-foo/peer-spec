# Global discussion submission — 2026-09-16

## Change

A new discussion no longer requires a manually entered title. Rust derives a provisional title from the first message by collapsing whitespace and retaining up to 80 Unicode characters. The existing transaction commits that title with the message and clears the submitted draft. Existing Codex thread-name adoption can replace the provisional title; an explicit Rename keeps precedence. No database migration, provider schema change, extra naming turn or dependency is introduced.

## Validation

- Core conversation integration suite: 14 passed, including unnamed submission, Unicode bounds, exact message preservation, idempotent retry and restart persistence.
- Existing provider-title adoption/manual-rename precedence test: passed.
- Full offline application build, regenerated FFI bindings and ad-hoc signature verification: passed.
- Mounted full-workbench dialog: first submission without a title rendered successfully, including long formatted text in Note mode.
- Opt-in real Codex Ask in a disposable Git repository, with the reader behind the discussion sheet and composer focused: completed successfully. Provider settings were copied to disposable local state; existing user discussions were not changed.
- Existing mounted renderer retention, scroll-position restoration and explicit navigation checks: passed. Scrolling emitted no shared-session updates.

Native test processes required macOS window access outside the filesystem sandbox. Initial sandboxed launches aborted before UI validation; the explicit native runs above passed. Separate edits were arriving in this checkout during validation and were preserved.

## Remaining reported defect

The user reported the entire app freezing after sending Ask in a global discussion. Neither the standalone discussion sheet nor the full-workbench reproduction hung. A sampled successful run showed a responsive main run loop. These results do not prove that the reported hang is fixed. The affected specification/message and whether the discussion was new or existing remain needed for a targeted reproduction or a stack sample of the hanging app.
