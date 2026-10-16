# Evidence: SPEC-001

Pruned on 2026-10-16. About 4 MB of milestone reports, mounted-app screenshots, JSON probe output, SQLite and Rust dependency reviews and the M0 preflight log were removed; the behavior they proved lives in the code, its tests and [docs/features](../../../docs/features/README.md).

## M0 summary (2026-09, macOS, Apple Silicon)

The native tree and WebKit rendering, UTF-16/UTF-8 anchor mapping, SQLite durability configuration, app-bundle packaging with ad-hoc signing, the UniFFI bridge and both Codex execution profiles (restricted read-only Ask, specification-only writes) were proved. Pinned official Codex 0.154.0 with its matching host passed with a shell-preserving temporary-path configuration.

## Files kept only because other documents link to them

These reports are described in `docs/features/*.md`, `desktop/DESIGN.md`, `desktop/design/swift-reference/*` and the root `README.md`. Delete each one when the linking document drops its link.

- `reports/`: `activity-performance-audit`, `appearance-and-discussion-deletion`, `discussion-activity`, `global-discussion-submission`, `inline-transcript-scrolling`, `message-citations-and-scrolling`, `project-controls-identity`, `reader-discussions-ask`, `streaming-discussion-answers`.
- `screenshots/error-presentation/`: the reference screenshots cited by `desktop/design/swift-reference`.
- `prototypes/InlineReviewStudy.swift`: built by `scripts/build-inline-review-study.sh`.
